//! macOS 注入实现：CGEvent 发键、enigo 发文本与鼠标。
//!
//! 合成事件统一打 [`EVENT_MARKER`] 指纹：将来事件抑制器（S6）见标记即放行，
//! 否则自己注入的事件会被自己的账本吞掉（旧仓同款坑）。

use super::MouseButton;
use core_graphics::event::{CGEvent, CGEventFlags, CGEventTapLocation, CGEventType, EventField};
use core_graphics::event_source::{CGEventSource, CGEventSourceStateID};
use enigo::{
    Button as EnigoButton, Coordinate, Direction, Enigo, Keyboard as _, Mouse as _, Settings,
};

/// 合成事件指纹（"RWK1"）。注入与抑制两侧共用，别和别的工具撞值。
pub const EVENT_MARKER: i64 = 0x5257_4B31;

#[link(name = "ApplicationServices", kind = "framework")]
extern "C" {
    /// 辅助功能（按键注入所需）。只查询，不弹提示窗。
    fn AXIsProcessTrusted() -> bool;
    /// SecureInput 是否开启：密码框等会静默吃掉文本注入，注入前先问一句。
    fn IsSecureEventInputEnabled() -> bool;
}

/// 辅助功能未授权时注入会**静默失败**（不报错、事件凭空消失），所以每个入口先问一句。
fn require_trusted() -> Result<(), String> {
    if accessibility_granted() {
        Ok(())
    } else {
        Err("辅助功能未授权：系统设置 → 隐私与安全性 → 辅助功能".to_string())
    }
}

pub fn accessibility_granted() -> bool {
    // SAFETY: 纯查询，无副作用。
    unsafe { AXIsProcessTrusted() }
}

/// 修饰位图 → CGEventFlags。
fn mods_to_flags(mods: u8) -> CGEventFlags {
    let mut flags = CGEventFlags::empty();
    if mods & super::mods::CTRL != 0 {
        flags.insert(CGEventFlags::CGEventFlagControl);
    }
    if mods & super::mods::SHIFT != 0 {
        flags.insert(CGEventFlags::CGEventFlagShift);
    }
    if mods & super::mods::ALT != 0 {
        flags.insert(CGEventFlags::CGEventFlagAlternate);
    }
    if mods & super::mods::CMD != 0 {
        flags.insert(CGEventFlags::CGEventFlagCommand);
    }
    flags
}

/// 修饰键键码（kVK_* 码表）→ 对应 flag。这类键必须走 FlagsChanged：
/// 普通 KeyDown/Up 发出去系统不认这是一次修饰键。
fn modifier_flag(key: u16) -> Option<CGEventFlags> {
    match key {
        54 => Some(CGEventFlags::CGEventFlagShift),   // 右 Shift
        55 => Some(CGEventFlags::CGEventFlagCommand), // 左 ⌘
        56 => Some(CGEventFlags::CGEventFlagShift),   // 左 Shift
        58 => Some(CGEventFlags::CGEventFlagAlternate), // 左 ⌥
        59 => Some(CGEventFlags::CGEventFlagControl), // 左 ⌃
        60 => Some(CGEventFlags::CGEventFlagShift),   // 右 Shift
        61 => Some(CGEventFlags::CGEventFlagAlternate), // 右 ⌥
        62 => Some(CGEventFlags::CGEventFlagControl), // 右 ⌃
        63 => Some(CGEventFlags::CGEventFlagSecondaryFn), // Fn
        _ => None,
    }
}

/// 发一条键盘事件。`modifier` = true 表示这是修饰键边沿，事件类型换成 FlagsChanged。
fn post(key: u16, down: bool, flags: CGEventFlags, modifier: bool) -> Result<(), String> {
    let src = CGEventSource::new(CGEventSourceStateID::CombinedSessionState)
        .map_err(|_| "事件源创建失败".to_string())?;
    let event =
        CGEvent::new_keyboard_event(src, key, down).map_err(|_| "键盘事件创建失败".to_string())?;
    if modifier {
        event.set_type(CGEventType::FlagsChanged);
    }
    event.set_flags(flags);
    event.set_integer_value_field(EventField::EVENT_SOURCE_USER_DATA, EVENT_MARKER);
    event.post(CGEventTapLocation::Session);
    Ok(())
}

/// 发一个键（可带修饰）。**必须在主线程调用**（见 `inject/mod.rs` 主线程铁律）。
pub fn inject_key(key: u16, mods: u8) -> Result<(), String> {
    require_trusted()?;
    // 媒体键（音量±/静音，kVK 72/73/74）：CGEvent 直接发不可靠，走 systemDefined 通道
    // （与 `Injection::SystemKey` 同一条路，S13b 音量键已在用）。修饰位对系统媒体键无效，忽略。
    if let Some(kind) = match key {
        72 => Some(0u8),
        73 => Some(1),
        74 => Some(2),
        _ => None,
    } {
        return system_key(kind);
    }
    let flags = mods_to_flags(mods);
    if let Some(modifier) = modifier_flag(key) {
        // 单修饰键 = FlagsChanged 按下再松开，flag 只带它自己。
        post(key, true, modifier, true)?;
        return post(key, false, CGEventFlags::empty(), true);
    }
    post(key, true, flags, false)?;
    post(key, false, flags, false)
}

/// 输入法上屏。**必须在主线程调用**。
pub fn inject_text(text: &str) -> Result<(), String> {
    require_trusted()?;
    if text.is_empty() {
        return Ok(());
    }
    // SAFETY: 纯查询。
    if unsafe { IsSecureEventInputEnabled() } {
        // 密码框之类别指望：静默失败不如明确报错。
        return Err("系统处于 SecureInput 状态（密码框等），文本注入会被吞掉".to_string());
    }
    enigo()?
        .text(text)
        .map_err(|e| format!("文本注入失败：{e}"))
}

/// enigo 每次用完即弃：它只是个 CGEvent/CGWarp 的薄封装，没有需要长养的会话状态。
fn enigo() -> Result<Enigo, String> {
    Enigo::new(&Settings::default()).map_err(|e| e.to_string())
}

/// 相对位移（键鼠切换的鼠标模式用）。**必须在主线程调用**。
pub fn mouse_move_rel(dx: i32, dy: i32) -> Result<(), String> {
    require_trusted()?;
    enigo()?
        .move_mouse(dx, dy, Coordinate::Rel)
        .map_err(|e| e.to_string())
}

/// 光标归位到主屏中央（S13b 切入鼠标模式用）：远距离操作时光标常停在角落/屏幕外，
/// 切进来先看得见。**必须在主线程调用**。
pub fn mouse_center() -> Result<(), String> {
    require_trusted()?;
    use objc2::MainThreadMarker;
    use objc2_app_kit::NSScreen;
    let Some(mtm) = MainThreadMarker::new() else {
        return Err("不在主线程，光标没归位".to_string());
    };
    let (w, h) = match NSScreen::mainScreen(mtm) {
        Some(screen) => {
            let f = screen.frame();
            (f.size.width, f.size.height)
        }
        None => (0.0, 0.0),
    };
    if w <= 0.0 || h <= 0.0 {
        return Err("拿不到主屏尺寸，光标没归位".to_string());
    }
    enigo()?
        .move_mouse((w / 2.0) as i32, (h / 2.0) as i32, Coordinate::Abs)
        .map_err(|e| e.to_string())
}

/// 滚轮（S13b 鼠标模式音量键→滚轮用）：负数向上、正数向下。**必须在主线程调用**。
pub fn mouse_scroll(lines: i32) -> Result<(), String> {
    require_trusted()?;
    enigo()?
        .scroll(lines, enigo::Axis::Vertical)
        .map_err(|e| e.to_string())
}

/// 鼠标点击。**必须在主线程调用**。
pub fn mouse_click(button: MouseButton) -> Result<(), String> {
    require_trusted()?;
    let btn = match button {
        MouseButton::Left => EnigoButton::Left,
        MouseButton::Right => EnigoButton::Right,
    };
    enigo()?
        .button(btn, Direction::Click)
        .map_err(|e| e.to_string())
}

/// 媒体系统键（音量±/静音）：没有 kVK，走 enigo 的 systemDefined 通道。
/// 注入路径永远不许弹系统授权框（授权引导归授权页）。**必须在主线程调用**。
pub fn system_key(kind: u8) -> Result<(), String> {
    require_trusted()?;
    let key = match kind {
        0 => enigo::Key::VolumeUp,
        1 => enigo::Key::VolumeDown,
        2 => enigo::Key::VolumeMute,
        _ => return Err(format!("暂不支持的系统键类型 {kind}")),
    };
    let mut e = Enigo::new(&Settings {
        event_source_user_data: Some(EVENT_MARKER),
        open_prompt_to_get_permissions: false,
        ..Default::default()
    })
    .map_err(|e| format!("辅助功能不可用：{e}"))?;
    e.key(key, Direction::Click)
        .map_err(|e| format!("系统键注入失败：{e}"))
}

#[cfg(test)]
mod tests {
    use super::*;
    use core_foundation::base::TCFType;
    use core_foundation::runloop::CFRunLoop;
    use core_foundation::string::CFString;
    use core_graphics::event::{
        CGEventTap, CGEventTapOptions, CGEventTapPlacement, CallbackResult,
    };
    use std::sync::mpsc::{channel, RecvTimeoutError};
    use std::thread;
    use std::time::Duration;

    /// kVK_F13：系统里没有任何默认行为，拿来做注入自检最安全。
    const PROBE_KEY: u16 = 110;

    #[test]
    fn mods_map_to_the_documented_bitmap() {
        assert!(mods_to_flags(0).is_empty());
        assert!(
            mods_to_flags(super::super::mods::CMD | super::super::mods::SHIFT)
                .contains(CGEventFlags::CGEventFlagCommand | CGEventFlags::CGEventFlagShift)
        );
    }

    #[test]
    fn modifier_keycodes_take_the_flags_changed_path() {
        assert_eq!(
            modifier_flag(55),
            Some(CGEventFlags::CGEventFlagCommand),
            "左 ⌘ 必须走 FlagsChanged"
        );
        assert_eq!(modifier_flag(0x28), None, "普通键不该被当修饰键");
    }

    /// 真机自检：相对移动指针（挪 0 像素，不会真动到鼠标）。键鼠模式（S13）全靠这条路。
    #[test]
    #[ignore = "需要辅助功能授权：鼠标注入自检"]
    fn relative_mouse_move_is_accepted() {
        assert!(accessibility_granted(), "辅助功能未授权，注入会静默失败");
        mouse_move_rel(0, 0).expect("相对移动应被接受");
    }

    /// 端到端自检：注入的键要真出现在会话事件流里，并带上我们的合成标记。
    /// 需要辅助功能授权，故 `#[ignore]`；生产路径一律经 `send()` 在主线程注入，
    /// 这里在测试线程直投只为验通路（旧仓口径：`CGEventPost` 挑主线程）。
    #[test]
    #[ignore = "需要辅助功能授权：注入通路自检"]
    fn injected_key_reaches_the_session() {
        assert!(accessibility_granted(), "辅助功能未授权，注入会静默失败");

        let (tx, rx) = channel::<(u16, i64)>();
        thread::spawn(move || {
            let tap = CGEventTap::new(
                CGEventTapLocation::Session,
                CGEventTapPlacement::HeadInsertEventTap,
                CGEventTapOptions::ListenOnly,
                vec![CGEventType::KeyDown],
                move |_proxy, _etype, event| {
                    let key =
                        event.get_integer_value_field(EventField::KEYBOARD_EVENT_KEYCODE) as u16;
                    let marker = event.get_integer_value_field(EventField::EVENT_SOURCE_USER_DATA);
                    let _ = tx.send((key, marker));
                    CallbackResult::Keep
                },
            );
            let tap = tap.expect("建 tap 失败（辅助功能未授权？）");
            // tap 不挂 runloop 就永远收不到事件（旧仓两轮才查出的病根）。
            // 模式串必须是真实字符串：kCFRunLoopCommonModes 是哨兵常量，CF 按指针
            // 同一性判断，挂上去等于挂进一个没人进入的模式，source 永远不被服务。
            let source = tap
                .mach_port()
                .create_runloop_source(0)
                .expect("tap 挂不上 runloop");
            let rl = CFRunLoop::get_current();
            for mode in ["kCFRunLoopDefaultMode", "NSTrackingRunLoopMode"] {
                rl.add_source(&source, CFString::new(mode).as_concrete_TypeRef());
            }
            // 挂上 source 才 enable：无人承接的 tap 会把事件堆在端口里堵死系统输入。
            tap.enable();
            std::mem::forget(source);
            CFRunLoop::run_current();
        });

        inject_key(PROBE_KEY, 0).expect("注入失败");
        let seen = rx.recv_timeout(Duration::from_secs(3));
        match seen {
            Ok((key, marker)) => {
                assert_eq!(key, PROBE_KEY);
                assert_eq!(marker, EVENT_MARKER, "注入事件没带合成标记，抑制器会吞掉它");
            }
            Err(RecvTimeoutError::Timeout) => panic!("3s 内会话流里没看到注入的键"),
            Err(RecvTimeoutError::Disconnected) => panic!("tap 线程掉了"),
        }
    }
}
