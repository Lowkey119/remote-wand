//! 系统注入保底（计划 §三 必做 4）：把语义动作变成系统输入，发给当前前台应用。
//!
//! 这是所有应用通用的地基：三家深灶（herdr / t3 / orca）连不上时一律回落到这里。
//! 平台实现在子模块里各写一份（macOS = CGEvent，Windows/Linux 随 S14/S15 进）。
//!
//! **主线程铁律**：macOS 的 `CGEventPost` 在非主线程会撞 libdispatch 断言直接带走进程，
//! 所以对外只暴露 [`send`]——它统一经 `run_on_main_thread` 投递，调用方不必操心线程。

#[cfg(target_os = "macos")]
pub mod macos;

use tauri::AppHandle;

/// 一次注入请求。映射表（S6）把「键 → 动作」解出来后就往这里丢。
#[derive(Debug, Clone)]
pub enum Injection {
    /// kVK 虚拟键码 + 修饰位图（bit0 ctrl · bit1 shift · bit2 alt · bit3 cmd）。
    /// 键码本身是修饰键时按 FlagsChanged 边沿发（否则系统不认这次修饰键）。
    Key {
        key: u16,
        mods: u8,
    },
    /// 以输入法上屏的方式写入文本：不碰剪贴板、不改用户输入法状态。
    Text(String),
    MouseMove {
        dx: i32,
        dy: i32,
    },
    MouseClick(MouseButton),
    /// 光标归位主屏中央（S13b 切入鼠标模式）。
    MouseCenter,
    /// 滚轮（S13b 鼠标模式音量键→滚轮）：负数向上、正数向下。
    MouseScroll(i32),
    /// 媒体系统键（NSEvent systemDefined）：0=音量+ 1=音量- 2=静音。
    /// 独占模式回注音量键走这条路——它们没有 kVK。
    SystemKey(u8),
}

#[derive(Debug, Clone, Copy)]
pub enum MouseButton {
    Left,
    Right,
}

/// 修饰位图（与 [`Injection::Key`] 的约定同源）。
pub mod mods {
    pub const CTRL: u8 = 1 << 0;
    pub const SHIFT: u8 = 1 << 1;
    pub const ALT: u8 = 1 << 2;
    pub const CMD: u8 = 1 << 3;
}

/// 投递到主线程执行；失败只落日志（注入是动作执行的末端，没有更上层能接这个错）。
pub fn send(app: &AppHandle, injection: Injection) {
    if let Err(e) = app.run_on_main_thread(move || {
        if let Err(e) = apply(injection) {
            tracing::error!(target: "remote::inject", "注入失败：{e}");
        }
    }) {
        tracing::error!(target: "remote::inject", "投递主线程失败：{e}");
    }
}

/// 注入权限（辅助功能）是否已授予。只查询、不弹提示窗——弹窗由授权体检片（S7）统一管。
pub fn accessibility_granted() -> bool {
    #[cfg(target_os = "macos")]
    {
        macos::accessibility_granted()
    }
    #[cfg(not(target_os = "macos"))]
    {
        true
    }
}

#[cfg(target_os = "macos")]
fn apply(injection: Injection) -> Result<(), String> {
    match injection {
        Injection::Key { key, mods } => macos::inject_key(key, mods),
        Injection::Text(text) => macos::inject_text(&text),
        Injection::MouseMove { dx, dy } => macos::mouse_move_rel(dx, dy),
        Injection::MouseClick(button) => macos::mouse_click(button),
        Injection::MouseCenter => macos::mouse_center(),
        Injection::MouseScroll(lines) => macos::mouse_scroll(lines),
        Injection::SystemKey(kind) => macos::system_key(kind),
    }
}

#[cfg(not(target_os = "macos"))]
fn apply(_injection: Injection) -> Result<(), String> {
    // 计划关键决策 5：三平台都要，但注入按平台各写一份，没落地就明说不支持，不装成功。
    Err("该平台注入尚未落地".to_string())
}
