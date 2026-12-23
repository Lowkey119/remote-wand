//! 非 macOS 的语音占位：没有 Apple Speech，明说不支持，不假装有能力。

use std::sync::atomic::AtomicBool;
use std::sync::Arc;

pub fn authorized() -> bool {
    false
}

pub fn run(
    _stop: Arc<AtomicBool>,
    _on_text: impl Fn(String, bool) + Send + Sync + 'static,
    _on_level: impl Fn(f32) + Send + Sync + 'static,
) -> Result<(), String> {
    Err("系统转写只在 macOS 落地".into())
}

pub fn run_piped(
    _stop: Arc<AtomicBool>,
    _rx: std::sync::mpsc::Receiver<Vec<i16>>,
    _on_text: impl Fn(String, bool) + Send + Sync + 'static,
) -> Result<(), String> {
    Err("系统转写只在 macOS 落地".into())
}
