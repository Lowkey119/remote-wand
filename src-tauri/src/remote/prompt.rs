//! 提示词注入方式与最近历史（S30 补迁，源仓 promptfloat `inject_mode`/`recent` 同口径）。
//!
//! - mode：insert = 光标处插入（本仓默认，IME 上屏不碰剪贴板）；replace = 先全选再注入（整段替换）。
//! - recent：用过的提示词记历史（去重前移、截到 10 条），面板 prompts 页签运行期回显。
//!
//! 落 `prompt.json`，与其余配置同口径全局一份。

use serde::{Deserialize, Serialize};
use std::path::{Path, PathBuf};

/// 注入方式可选值。
pub const MODES: [&str; 2] = ["insert", "replace"];
/// 最近历史条数上限（源仓 recent 同量级）。
pub const RECENT_MAX: usize = 10;

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct PromptStore {
    /// 注入方式：insert / replace。
    #[serde(default = "default_mode")]
    pub mode: String,
    /// 最近用过的提示词（新的在前）。
    #[serde(default)]
    pub recent: Vec<String>,
}

fn default_mode() -> String {
    "insert".into()
}

impl Default for PromptStore {
    fn default() -> Self {
        Self {
            mode: default_mode(),
            recent: vec![],
        }
    }
}

impl PromptStore {
    /// 校验 + 就地归一：非法 mode 说破；recent 去重（留首次出现）+ 截到上限。
    pub fn normalize(&mut self) -> Result<(), String> {
        if !MODES.contains(&self.mode.as_str()) {
            return Err(format!(
                "未知的注入方式：{}（可用 insert / replace）",
                self.mode
            ));
        }
        let mut seen: Vec<String> = Vec::with_capacity(self.recent.len());
        for t in &self.recent {
            let t = t.trim();
            if t.is_empty() || seen.iter().any(|s| s == t) {
                continue;
            }
            seen.push(t.to_string());
        }
        seen.truncate(RECENT_MAX);
        self.recent = seen;
        Ok(())
    }
}

pub fn path(dir: &Path) -> PathBuf {
    dir.join("prompt.json")
}

pub fn load(dir: &Path) -> PromptStore {
    std::fs::read_to_string(path(dir))
        .ok()
        .and_then(|raw| serde_json::from_str::<PromptStore>(&raw).ok())
        .unwrap_or_default()
}

pub fn save(dir: &Path, s: &PromptStore) -> Result<(), String> {
    let raw = serde_json::to_string_pretty(s).map_err(|e| format!("提示词设置序列化失败：{e}"))?;
    std::fs::write(path(dir), raw).map_err(|e| format!("提示词设置文件写入失败：{e}"))
}

/// 记一条最近历史：去重前移 + 截断后落盘（坏档当没有，下次保存覆盖）。
pub fn note_recent(dir: &Path, text: &str) {
    let text = text.trim().to_string();
    if text.is_empty() {
        return;
    }
    let mut s = load(dir);
    s.recent.retain(|t| t != &text);
    s.recent.insert(0, text);
    let _ = s.normalize();
    let _ = save(dir, &s);
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn serde_shape_and_defaults() {
        let raw = serde_json::to_string(&PromptStore::default()).unwrap();
        assert!(raw.contains(r#""mode":"insert""#), "{raw}");
        let back: PromptStore = serde_json::from_str(r#"{"recent":["a"]}"#).unwrap();
        assert_eq!(back.mode, "insert", "老档缺 mode 回默认");
        assert_eq!(back.recent, vec!["a".to_string()]);
    }

    #[test]
    fn normalize_rejects_bad_mode_and_dedupes_recent() {
        let bad = PromptStore {
            mode: "paste".into(),
            ..Default::default()
        };
        assert!(bad.clone().normalize().is_err(), "非法注入方式必须说破");
        let mut s = PromptStore {
            mode: "replace".into(),
            recent: vec!["a".into(), "b".into(), "a".into(), "  ".into()],
        };
        s.normalize().unwrap();
        assert_eq!(
            s.recent,
            vec!["a".to_string(), "b".to_string()],
            "去重留首次出现、空串丢掉"
        );
        let mut s = PromptStore {
            mode: "insert".into(),
            recent: (0..30).map(|i| i.to_string()).collect(),
        };
        s.normalize().unwrap();
        assert_eq!(s.recent.len(), RECENT_MAX);
    }

    #[test]
    fn note_recent_moves_front_and_caps() {
        let dir = tempfile::tempdir().unwrap();
        note_recent(dir.path(), "第一句");
        note_recent(dir.path(), "第二句");
        note_recent(dir.path(), "第一句");
        let s = load(dir.path());
        assert_eq!(s.recent[0], "第一句", "重复使用要前移");
        assert_eq!(s.recent.len(), 2);
    }
}
