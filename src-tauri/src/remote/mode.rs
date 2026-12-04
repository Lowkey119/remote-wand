//! 键鼠模式（计划 §三 必做 8）：方向键在「导航模式」与「鼠标模式」之间一键切换。
//!
//! 模式是进程级开关：一个应用一台遥控器，值就一个布尔，不值得为它把状态穿过
//! [`crate::remote::actions::exec`] 的回调签名。
//!
//! 鼠标模式下方向键**在按下边沿直接推指针**，不参与手势判定——手势要等满双击窗，
//! 拿它挪指针会一顿一顿的。确认键（Ok）在鼠标模式下当左键点一下；导航模式下本模块什么都不改。

use std::sync::atomic::{AtomicBool, Ordering};

use crate::remote::inject::{Injection, MouseButton};
use crate::remote::keys::RemoteButton;

/// 鼠标模式下一次按方向键推多少像素。
const STEP: i32 = 24;

static MOUSE: AtomicBool = AtomicBool::new(false);

pub fn is_mouse() -> bool {
    MOUSE.load(Ordering::Relaxed)
}

/// 稳定 id（页面直读，`nav` 导航模式 / `mouse` 鼠标模式）。
pub fn id() -> &'static str {
    if is_mouse() {
        "mouse"
    } else {
        "nav"
    }
}

pub fn label() -> &'static str {
    if is_mouse() {
        "鼠标模式"
    } else {
        "导航模式"
    }
}

/// 切模式。`to` 取 `mouse` / `nav` / `toggle`（映射表里就写这三个词）。
pub fn set(to: &str) -> Result<&'static str, String> {
    let mouse = match to {
        "mouse" => true,
        "nav" => false,
        "toggle" => !is_mouse(),
        other => return Err(format!("未知的模式：{other}（可用 mouse / nav / toggle）")),
    };
    MOUSE.store(mouse, Ordering::Relaxed);
    tracing::info!(target: "remote::mode", mode = label(), "方向键换模式");
    Ok(label())
}

/// 鼠标模式下这个键直接干什么；`None` = 交回正常手势判定。
pub fn key_action(button: RemoteButton) -> Option<Injection> {
    if !is_mouse() {
        return None;
    }
    Some(match button {
        RemoteButton::Up => Injection::MouseMove { dx: 0, dy: -STEP },
        RemoteButton::Down => Injection::MouseMove { dx: 0, dy: STEP },
        RemoteButton::Left => Injection::MouseMove { dx: -STEP, dy: 0 },
        RemoteButton::Right => Injection::MouseMove { dx: STEP, dy: 0 },
        RemoteButton::Ok => Injection::MouseClick(MouseButton::Left),
        _ => return None,
    })
}

/// 模式是进程级状态，改它的测试串行跑，别互相抢。
pub fn test_lock() -> std::sync::MutexGuard<'static, ()> {
    LOCK.lock().unwrap_or_else(|e| e.into_inner())
}

static LOCK: std::sync::Mutex<()> = std::sync::Mutex::new(());

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn nav_mode_leaves_every_key_alone() {
        let _guard = LOCK.lock().unwrap();
        set("nav").unwrap();
        assert!(!is_mouse());
        assert_eq!(label(), "导航模式");
        assert!(key_action(RemoteButton::Up).is_none());
        assert!(key_action(RemoteButton::Ok).is_none());
    }

    #[test]
    fn mouse_mode_drives_pointer_and_click() {
        let _guard = LOCK.lock().unwrap();
        set("mouse").unwrap();
        assert!(matches!(
            key_action(RemoteButton::Up),
            Some(Injection::MouseMove { dx: 0, dy }) if dy < 0
        ));
        assert!(matches!(
            key_action(RemoteButton::Right),
            Some(Injection::MouseMove { dx, dy: 0 }) if dx > 0
        ));
        assert!(matches!(
            key_action(RemoteButton::Ok),
            Some(Injection::MouseClick(MouseButton::Left))
        ));
        // 别的键（菜单、音量）还归映射表管
        assert!(key_action(RemoteButton::Menu).is_none());
        set("nav").unwrap();
    }

    #[test]
    fn toggle_flips_and_unknown_mode_is_an_error() {
        let _guard = LOCK.lock().unwrap();
        set("nav").unwrap();
        set("toggle").unwrap();
        assert!(is_mouse());
        set("toggle").unwrap();
        assert!(!is_mouse());
        assert!(set("飞起来").is_err());
    }
}
