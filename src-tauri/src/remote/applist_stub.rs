//! 非 macOS 占位（S27）：应用清单是 macOS 概念（Info.plist / LaunchServices），
//! 别的平台只保证命令不炸——清单为空、图标与浏览报错说破。
#![cfg(not(target_os = "macos"))]

use serde::Serialize;

#[derive(Clone, Debug, PartialEq, Serialize)]
pub struct AppEntry {
    pub name: String,
    pub bundle_id: String,
    pub path: String,
}

pub fn apps(_refresh: bool) -> Vec<AppEntry> {
    Vec::new()
}

pub fn warm() {}

pub fn icon_png(_path: &str) -> Result<String, String> {
    Err("应用图标只在 macOS 上有".into())
}

pub fn pick_app() -> Result<Option<AppEntry>, String> {
    Err("应用选择面板只在 macOS 上有".into())
}
