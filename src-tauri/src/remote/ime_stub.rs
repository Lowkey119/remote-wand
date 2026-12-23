//! 非 macOS 的输入法占位：没有 Carbon TIS，明说不支持，不假装有能力（与 speech_stub 同例）。

#[derive(Clone, serde::Serialize)]
pub struct ImeSource {
    pub id: String,
    pub name: String,
}

pub fn list() -> Vec<ImeSource> {
    Vec::new()
}

pub fn current_id() -> Option<String> {
    None
}

pub fn select(_id: &str) -> bool {
    false
}

pub fn switch_to(_id: &str) -> Option<String> {
    None
}

pub fn open_settings() {}
