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

/// 引用计数：默认表、各专属表、全部方案、**快速面板**里引用了这条就返回 true。
/// 两种引用形状判据不同，一处兼容：映射侧是动作本体 `{"kind":"macro","id":…}`，
/// 面板侧是 `{"macro":"<id>"}`（`QpItem` 没有 `kind` 字段，形状由四字段推断）。
fn referenced(id: &str) -> bool {
    fn has(v: &serde_json::Value, id: &str) -> bool {
        match v {
            serde_json::Value::Object(m) => {
                m.get("kind").and_then(|k| k.as_str()) == Some("macro")
                    && m.get("id").and_then(|i| i.as_str()) == Some(id)
                    || m.get("macro").and_then(|i| i.as_str()) == Some(id)
                    || m.values().any(|x| has(x, id))
            }
            serde_json::Value::Array(a) => a.iter().any(|x| has(x, id)),
            _ => false,
        }
    }
    let Some(root) = mapping::dir() else {
        return false;
    };
    // 面板条目也存宏引用：不扫 quickpanel.json，删掉「只被面板引用」的宏会成功，
    // 面板里留个死条目，运行期才报「找不到动作」（源仓 count_references 同口径含面板表）。
    let mut paths = vec![root.join("mapping.json"), root.join("quickpanel.json")];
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
        let Ok(raw) = std::fs::read_to_string(p) else {
            return false;
        };
        let Ok(v) = serde_json::from_str::<serde_json::Value>(&raw) else {
            return false;
        };
        has(&v, id)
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

    /// 端到端：被快速面板引用的宏删不掉（源仓 count_references 同口径含面板表）。
    /// `referenced()` 读真实 `HOME`，无注入口子，故用真 HOME 下的真文件验完整链路：
    /// 建一条宏 → 写一份引用它的 quickpanel.json → delete 必须报错 → 撤掉引用后能删。
    /// 验的是 `delete → referenced → 扫到 quickpanel.json → 认出 {"macro":…}` 整条链，
    /// 不是判据抄本（抄本测试做过变异验证：改掉生产代码它照样绿，等于没有）。
    #[test]
    fn delete_blocked_while_quickpanel_references_it() {
        let Some(root) = mapping::dir() else {
            eprintln!("拿不到配置目录，跳过");
            return;
        };
        let qp_path = root.join("quickpanel.json");
        let backup = std::fs::read(&qp_path).ok();
        let id = new_id();
        let m = Macro {
            id: id.clone(),
            name: "面板引用测试".into(),
            stop_on_error: false,
            steps: vec![Step::Action {
                action: Action::Text { text: "x".into() },
            }],
            order: 0,
        };
        upsert(m).expect("建宏要成功");

        // 造一份只被面板引用的配置：条目形状与 quickpanel::QpItem 一致（只有 macro 字段）。
        std::fs::create_dir_all(&root).ok();
        let qp_with_ref = serde_json::json!({
            "tabs": [{"key": "chars", "label": "常用", "type": "chars",
                      "items": [{"macro": id}]}]
        })
        .to_string();
        std::fs::write(&qp_path, qp_with_ref).expect("写 quickpanel.json 要成功");

        let err = delete(&id).expect_err("被面板引用的宏不该删得掉");
        assert!(err.contains("引用"), "报错要说清是被引用：{err}");

        // 撤掉引用后能删（证明上面拦的是引用、不是别的）。
        let qp_empty = serde_json::json!({
            "tabs": [{"key": "chars", "label": "常用", "type": "chars", "items": []}]
        })
        .to_string();
        std::fs::write(&qp_path, qp_empty).ok();
        delete(&id).expect("没有引用了就该删得掉");

        // 恢复用户原有面板配置（测试不许留痕）。
        match backup {
            Some(raw) => {
                std::fs::write(&qp_path, raw).ok();
            }
            None => {
                std::fs::remove_file(&qp_path).ok();
            }
        }
    }
}
