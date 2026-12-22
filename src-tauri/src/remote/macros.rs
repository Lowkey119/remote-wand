//! 动作库（宏）：一条宏 = 名称 + 遇错即停 + 一串步骤；槽位可引用宏 id。
//! 形状与前端 `ui/src/macros.ts` 一一对应；数据落 `~/Library/Application Support/remote-wand/macros.json`。
//! 口径参考 llm-switch `services/remote/macros.rs`（只读参考，不引用其代码）。

use std::collections::BTreeMap;
use std::time::Duration;

use serde::{Deserialize, Serialize};

use super::actions::{self, Action};
use super::mapping;

/// 单步延时上限：遥控器是交互设备，五秒已经是人能等的极限。
pub const MAX_DELAY_MS: u64 = 5000;

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(tag = "type", rename_all = "snake_case")]
pub enum Step {
    Action { action: Action },
    Delay { ms: u64 },
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct Macro {
    pub id: String,
    pub name: String,
    pub stop_on_error: bool,
    pub steps: Vec<Step>,
    #[serde(default)]
    pub order: usize,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct MacroFile {
    #[serde(default = "default_version", rename = "formatVersion")]
    pub format_version: u8,
    #[serde(default)]
    pub macros: BTreeMap<String, Macro>,
}

fn default_version() -> u8 {
    1
}

impl Default for MacroFile {
    fn default() -> Self {
        Self {
            format_version: 1,
            macros: BTreeMap::new(),
        }
    }
}

fn file() -> Option<std::path::PathBuf> {
    Some(mapping::dir()?.join("macros.json"))
}

pub fn load() -> MacroFile {
    let Some(path) = file() else {
        return MacroFile::default();
    };
    let Ok(raw) = std::fs::read_to_string(path) else {
        return MacroFile::default();
    };
    serde_json::from_str(&raw).unwrap_or_default()
}

fn save(file: &MacroFile) -> Result<(), String> {
    let path = file_path()?;
    let raw = serde_json::to_string_pretty(file).map_err(|e| e.to_string())?;
    mapping::atomic_write(&path, &raw)
}

fn file_path() -> Result<std::path::PathBuf, String> {
    file().ok_or_else(|| "拿不到用户目录，存不了动作库".into())
}

/// 新 id：毫秒时间戳 + 进程号，够本機唯一；宏库不需要全局 UUID。
fn new_id() -> String {
    let ms = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .unwrap_or_default()
        .as_millis();
    format!("m{ms:x}{:x}", std::process::id())
}

fn nested_macro(action: &Action) -> bool {
    match action {
        Action::Macro { .. } => true,
        Action::Herdr { fallback, .. }
        | Action::T3 { fallback, .. }
        | Action::Orca { fallback, .. } => fallback.as_deref().is_some_and(nested_macro),
        _ => false,
    }
}

/// 落库前统一校验：名称非空、至少一步、延时封顶、步骤与保底都不许套宏。
fn normalize(mut m: Macro) -> Result<Macro, String> {
    m.name = m.name.trim().to_string();
    if m.name.is_empty() {
        return Err("给这条动作起个名字".into());
    }
    if m.steps.is_empty() {
        return Err("这条动作至少要有一步".into());
    }
    for step in &m.steps {
        match step {
            Step::Delay { ms } if *ms > MAX_DELAY_MS => {
                return Err(format!("延时最多 {} ms", MAX_DELAY_MS))
            }
            Step::Action { action } if nested_macro(action) => {
                return Err("步骤里不能再套动作库引用（防止递归）".into())
            }
            _ => {}
        }
    }
    Ok(m)
}

/// 重排后按给定的 id 顺序编号，没列出的接在后面（前端拖拽只传可见的那几条）。
pub fn list() -> Vec<Macro> {
    let mut out: Vec<Macro> = load().macros.into_values().collect();
    out.sort_by_key(|m| (m.order, m.id.clone()));
    out
}

pub fn upsert(m: Macro) -> Result<Macro, String> {
    let mut file = load();
    let m = normalize(m)?;
    let id = if m.id.is_empty() {
        new_id()
    } else {
        m.id.clone()
    };
    if !file.macros.contains_key(&id) {
        let order = file.macros.len();
        file.macros.insert(
            id.clone(),
            Macro {
                id: id.clone(),
                order,
                ..m.clone()
            },
        );
    } else {
        let old_order = file.macros.get(&id).map(|x| x.order).unwrap_or(0);
        file.macros.insert(
            id.clone(),
            Macro {
                order: old_order,
                ..m.clone()
            },
        );
    }
    save(&file)?;
    Ok(Macro { id, ..m })
}

pub fn delete(id: &str) -> Result<(), String> {
    let mut file = load();
    // 先查引用再删：原来的顺序让引用检查永远为真，被绑的宏会被悄悄抹掉。
    if referenced(id) {
        return Err("这条动作还被按键或方案引用着，先解开引用再删".into());
    }
    if file.macros.remove(id).is_none() {
        return Err("没有这条动作".into());
    }
    save(&file)
}

pub fn reorder(ids: &[String]) -> Result<(), String> {
    let mut file = load();
    for (i, id) in ids.iter().enumerate() {
        if let Some(m) = file.macros.get_mut(id) {
            m.order = i;
        }
    }
    let mut rest: Vec<String> = file
        .macros
        .values()
        .filter(|m| !ids.contains(&m.id))
        .map(|m| m.id.clone())
        .collect();
    rest.sort();
    for (i, id) in rest.into_iter().enumerate() {
        if let Some(m) = file.macros.get_mut(&id) {
            m.order = ids.len() + i;
        }
    }
    save(&file)
}

/// 引用计数：默认表、各专属表、全部方案里只要有 `{"kind":"macro","id":…}` 就算被引用。
fn referenced(id: &str) -> bool {
    fn has(v: &serde_json::Value, id: &str) -> bool {
        match v {
            serde_json::Value::Object(m) => {
                m.get("kind").and_then(|k| k.as_str()) == Some("macro")
                    && m.get("id").and_then(|i| i.as_str()) == Some(id)
                    || m.values().any(|x| has(x, id))
            }
            serde_json::Value::Array(a) => a.iter().any(|x| has(x, id)),
            _ => false,
        }
    }
    let Some(root) = mapping::dir() else {
        return false;
    };
    let mut paths = vec![root.join("mapping.json")];
    for sub in ["tables", "schemes"] {
        let Ok(rd) = std::fs::read_dir(root.join(sub)) else {
            continue;
        };
        paths.extend(
            rd.filter_map(|e| e.ok().map(|e| e.path()))
                .filter(|p| p.extension().is_some_and(|x| x == "json")),
        );
    }
    paths.iter().any(|p| {
        std::fs::read_to_string(p)
            .ok()
            .and_then(|raw| serde_json::from_str::<serde_json::Value>(&raw).ok())
            .is_some_and(|v| has(&v, id))
    })
}

/// 执行一条宏；`stop_on_error` 为真时任一步失败就停，否则继续下一步。
///
/// emit 收成 `&mut dyn FnMut` 而不是泛型：exec → exec_by_id → exec 的嵌套实例化
/// 会把编译器递归撑爆（E0275），具体化一层就断了这条链。
pub fn exec_by_id(id: &str, mut emit: &mut dyn FnMut(Injection)) -> Result<(), String> {
    let m = load()
        .macros
        .get(id)
        .cloned()
        .ok_or_else(|| format!("找不到动作「{id}」"))?;
    for step in &m.steps {
        let r = match step {
            Step::Action { action } => actions::exec(action, &mut emit),
            Step::Delay { ms } => {
                std::thread::sleep(Duration::from_millis(*ms));
                Ok(())
            }
        };
        if let Err(e) = r {
            if m.stop_on_error {
                return Err(e);
            }
        }
    }
    Ok(())
}

use super::inject::Injection;

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn normalize_rejects_empty_and_nested_macro() {
        assert!(normalize(Macro {
            id: "".into(),
            name: " ".into(),
            stop_on_error: false,
            steps: vec![],
            order: 0
        })
        .is_err());
        let nested = Macro {
            id: "a".into(),
            name: "a".into(),
            stop_on_error: false,
            order: 0,
            steps: vec![Step::Action {
                action: Action::Macro { id: "b".into() },
            }],
        };
        assert!(normalize(nested).is_err());
    }

    #[test]
    fn step_json_shape_matches_frontend() {
        let raw = r#"{"formatVersion":1,"macros":{"m1":{"id":"m1","name":"测试","stop_on_error":true,"steps":[{"type":"delay","ms":300}],"order":0}}}"#;
        let f: MacroFile = serde_json::from_str(raw).expect("形状要能读");
        assert_eq!(f.macros["m1"].steps, vec![Step::Delay { ms: 300 }]);
    }
}
