//! 键鼠模式（计划 §三 必做 8 + S13b 全量对齐源仓）：方向键在「导航模式」与「鼠标模式」之间一键切换。
//!
//! 模式是进程级开关：一个应用一台遥控器，值就一个布尔。源仓按档案分仓持久化
//! （`remote.mouseMode.<id>`），本仓单模式架构不背——落盘只记全局一份（跨重启记忆）。
//!
//! 鼠标模式下（S13b 对齐源仓 `hid.rs` 的口径）：
//! - 方向键**按下边沿**先推一步（步长 = `mouseStep`），按住 180ms 后由自驱线程连续移动，
//!   越按住越快，封顶 2 倍步长；方向键位掩码支持斜向（同时按两个方向）。
//! - 确认键（Ok）**松键**时当左键点一下；按住到点先触发映射的长按动作（绑了才动），
//!   触发过松键就不再点——源仓 `mouse_ok_long` 闸门从没被置真（死闸），这里修活。
//! - 音量键当滚轮（上 = 向上滚一格）。
//! - 切入时光标归位主屏中央 + 大字 HUD 提示 2s；**10s 无操作自动回退导航模式**
//!   （任何遥控按键都算有操作）。
//! - 导航模式下本模块什么都不改。
//!
//! 渐快公式按源仓**文档口径**实现（注释与 i18n 都说「按住渐快到 2 倍封顶」）：
//! 180ms 起步 = base，600ms 到达 2×base，中间线性。源仓代码 `base+(held-180)/60`
//! 无封顶且到不了自己注释的 2 倍（base=10 时 600ms 才 17），按文档修。

use std::sync::atomic::{AtomicBool, AtomicI32, AtomicU64, AtomicU8, Ordering};
use std::sync::{Mutex, OnceLock};
use std::time::{Duration, SystemTime, UNIX_EPOCH};

use serde::{Deserialize, Serialize};
use tauri::{AppHandle, Manager, WebviewUrl, WebviewWindowBuilder};

use crate::remote::inject::{self, Injection, MouseButton};
use crate::remote::keys::RemoteButton;
use crate::remote::mapping;

/// 按住多久后开始连续移动（毫秒，源仓口径）。
const RAMP_START_MS: u64 = 180;
/// 从起步到封顶的时长（毫秒）：600−180。到点步长 = 2×base。
const RAMP_FULL_MS: u64 = 420;
/// 无操作多久自动回退导航模式（毫秒，源仓看门狗口径）。
const IDLE_MS: u64 = 10_000;
/// 连续移动线程的节拍（毫秒）：约 60fps，源仓同款。
const MOVER_TICK_MS: u64 = 16;

/// 方向键位（源仓同序）：上/下/左/右各一位。
const BIT_UP: u8 = 1;
const BIT_DOWN: u8 = 2;
const BIT_LEFT: u8 = 4;
const BIT_RIGHT: u8 = 8;

/// 基础步长区间与默认值（源仓 `remote.mouseStep` 口径：1…100，默认 10）。
pub const STEP_MIN: i32 = 1;
pub const STEP_MAX: i32 = 100;
pub const STEP_DEFAULT: i32 = 10;

/// HUD 窗标签与几何（源仓 `gui/modehud.rs` 口径）：大字置顶窗，2s 自动隐。
pub const HUD_LABEL: &str = "mode-hud";
const HUD_HOLD_MS: u64 = 2000;
const HUD_W: f64 = 1280.0;
const HUD_H: f64 = 820.0;

static MOUSE: AtomicBool = AtomicBool::new(false);
static STEP: AtomicI32 = AtomicI32::new(STEP_DEFAULT);
/// 按住的方向键位掩码（斜向 = 两位同置）。
static DIRS: AtomicU8 = AtomicU8::new(0);
/// 方向键首次按下的时刻（epoch 毫秒；0 = 没按）。
static SINCE: AtomicU64 = AtomicU64::new(0);
/// 最近一次遥控按键的时刻（epoch 毫秒）：看门狗据此判闲置。
static ACTIVITY: AtomicU64 = AtomicU64::new(0);
/// OK 按下的时刻（epoch 毫秒；0 = 没按）。
static OK_SINCE: AtomicU64 = AtomicU64::new(0);
/// OK 长按动作是否已触发（触发过松键不再点，源仓 `mouse_ok_long` 的本意）。
static OK_FIRED: AtomicBool = AtomicBool::new(false);
/// HUD 代数：连按切换时旧的自动隐藏线程认代数作废，别误藏新的。
static HUD_GEN: AtomicU64 = AtomicU64::new(0);
/// 应用句柄：`init` 在 setup 里种一次；连续移动线程与 HUD 都靠它投主线程。
static APP: OnceLock<AppHandle> = OnceLock::new();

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
/// 切换的副作用全在这里收口：停移动、清 OK 账、光标归位、HUD、落盘——
/// 映射动作、页面命令、看门狗三条路都只经这一个门。
pub fn set(to: &str) -> Result<&'static str, String> {
    let mouse = match to {
        "mouse" => true,
        "nav" => false,
        "toggle" => !is_mouse(),
        other => return Err(format!("未知的模式：{other}（可用 mouse / nav / toggle）")),
    };
    let changed = mouse != is_mouse();
    MOUSE.store(mouse, Ordering::Relaxed);
    if changed {
        // 方向键掩码必须随模式停：按住方向键切走，不留「鼠标自己飘」（源仓口径）。
        // OK 的按下账也一起清：模式切走时按着的 OK 不再算鼠标模式的按下。
        DIRS.store(0, Ordering::SeqCst);
        SINCE.store(0, Ordering::SeqCst);
        OK_SINCE.store(0, Ordering::SeqCst);
        OK_FIRED.store(false, Ordering::SeqCst);
    }
    if mouse && changed {
        ACTIVITY.store(now_ms(), Ordering::Relaxed);
        if let Some(app) = APP.get() {
            // 光标归位主屏中央：远距离操作时光标常停在角落/屏幕外，切进来先看得见。
            inject::send(app, Injection::MouseCenter);
            hud_show(app);
        }
    } else if changed {
        if let Some(app) = APP.get() {
            hud_show(app);
        }
    }
    persist();
    tracing::info!(target: "remote::mode", mode = label(), "方向键换模式");
    Ok(label())
}

/// 鼠标模式接管的事件：调用方（读线程）据此分流。
#[derive(Debug, Clone)]
pub enum ModeEvent {
    /// 注入这个事件即完（方向键首推 / 音量→滚轮）。
    Inject(Injection),
    /// 吞掉这个键：已记账、无注入（OK 按下——松键才点）。
    Swallow,
    /// 这个键不在鼠标模式接管组里，走常规映射/手势路。
    Pass,
}

/// 方向键的位掩码；非方向键 = `None`。
pub fn dir_bit(button: RemoteButton) -> Option<u8> {
    match button {
        RemoteButton::Up => Some(BIT_UP),
        RemoteButton::Down => Some(BIT_DOWN),
        RemoteButton::Left => Some(BIT_LEFT),
        RemoteButton::Right => Some(BIT_RIGHT),
        _ => None,
    }
}

/// 方向键抬起时无条件清位：模式可能刚切走、面板可能正盖着，掩码都不能留。
pub fn clear_dir(bit: u8) {
    DIRS.fetch_and(!bit, Ordering::SeqCst);
    if DIRS.load(Ordering::SeqCst) == 0 {
        SINCE.store(0, Ordering::SeqCst);
    }
}

/// 鼠标模式下按下这个键干什么（调用方先判 [`is_mouse`]）。
pub fn on_down(button: RemoteButton) -> ModeEvent {
    match button {
        RemoteButton::Up | RemoteButton::Down | RemoteButton::Left | RemoteButton::Right => {
            let bit = dir_bit(button).expect("方向键必有位");
            if DIRS.load(Ordering::SeqCst) & bit == 0 {
                // 首按：记时刻 + 就地推一步。重复报告（位已置）只记账不再推——源仓同款防双份。
                SINCE.store(now_ms(), Ordering::Relaxed);
                DIRS.fetch_or(bit, Ordering::SeqCst);
                let (dx, dy) = dir_delta(bit, step());
                ModeEvent::Inject(Injection::MouseMove { dx, dy })
            } else {
                ModeEvent::Swallow
            }
        }
        RemoteButton::Ok => {
            OK_SINCE.store(now_ms(), Ordering::Relaxed);
            OK_FIRED.store(false, Ordering::Relaxed);
            ModeEvent::Swallow
        }
        RemoteButton::VolumeUp => ModeEvent::Inject(Injection::MouseScroll(-1)),
        RemoteButton::VolumeDown => ModeEvent::Inject(Injection::MouseScroll(1)),
        _ => ModeEvent::Pass,
    }
}

/// 鼠标模式下抬起这个键干什么（调用方先判 [`is_mouse`]；方向键的掩码清理在调用方无条件做）。
pub fn on_up(button: RemoteButton) -> ModeEvent {
    match button {
        RemoteButton::Up | RemoteButton::Down | RemoteButton::Left | RemoteButton::Right => {
            if let Some(bit) = dir_bit(button) {
                clear_dir(bit);
            }
            ModeEvent::Swallow
        }
        RemoteButton::Ok => {
            if OK_SINCE.load(Ordering::Relaxed) == 0 {
                // 不是鼠标模式按下的 OK（如按着切了模式），交回常规路结算。
                return ModeEvent::Pass;
            }
            OK_SINCE.store(0, Ordering::Relaxed);
            if OK_FIRED.swap(false, Ordering::Relaxed) {
                // 长按动作已经触发过，松键不再点（源仓 mouse_ok_long 的本意，死闸修活）。
                ModeEvent::Swallow
            } else {
                ModeEvent::Inject(Injection::MouseClick(MouseButton::Left))
            }
        }
        RemoteButton::VolumeUp | RemoteButton::VolumeDown => ModeEvent::Swallow,
        _ => ModeEvent::Pass,
    }
}

/// OK 长按是否到点（鼠标模式专用；到点后由读线程触发映射的长按动作）。
pub fn ok_long_due(long_ms: u64) -> bool {
    let since = OK_SINCE.load(Ordering::Relaxed);
    since != 0 && !OK_FIRED.load(Ordering::Relaxed) && now_ms().saturating_sub(since) >= long_ms
}

/// 标记 OK 长按动作已触发：松键时据此跳过左键点。
pub fn mark_ok_long() {
    OK_FIRED.store(true, Ordering::Relaxed);
}

/// 任何遥控按键都算「有操作」：刷新闲置看门狗（源仓 `emit_key` 同款口径）。
pub fn touch() {
    ACTIVITY.store(now_ms(), Ordering::Relaxed);
}

/// 读线程退出（设备断开）时清瞬态账：方向键按着掉线，松键事件永远不来，
/// 不清掩码指针会一直飘。模式本身与步长不动。
pub fn reset_transient() {
    DIRS.store(0, Ordering::SeqCst);
    SINCE.store(0, Ordering::SeqCst);
    OK_SINCE.store(0, Ordering::SeqCst);
    OK_FIRED.store(false, Ordering::SeqCst);
}

/// 基础步长（用户可配，1…100，默认 10）。
pub fn step() -> i32 {
    STEP.load(Ordering::Relaxed)
}

/// 设基础步长：越界截到边界（本仓 timing 同款口径），落盘并回有效值。
pub fn set_step(value: i32) -> i32 {
    let clamped = value.clamp(STEP_MIN, STEP_MAX);
    STEP.store(clamped, Ordering::Relaxed);
    persist();
    clamped
}

/// 按住渐快：180ms 起步 = base，600ms 到 2×base，中间线性，封顶不回落。
/// 纯函数，单测钉住公式。
fn ramp_step(held_ms: u64, base: i32) -> i32 {
    if held_ms <= RAMP_START_MS {
        return base;
    }
    let extra = ((held_ms - RAMP_START_MS) as i32) * base / RAMP_FULL_MS as i32;
    (base + extra).min(base * 2)
}

/// 掩码 + 步长 → 位移量：右正左负、下正上负（源仓 `spawn_mouse_mover` 同款）。
fn dir_delta(mask: u8, step: i32) -> (i32, i32) {
    let dx = (if mask & BIT_RIGHT != 0 { step } else { 0 })
        - (if mask & BIT_LEFT != 0 { step } else { 0 });
    let dy =
        (if mask & BIT_DOWN != 0 { step } else { 0 }) - (if mask & BIT_UP != 0 { step } else { 0 });
    (dx, dy)
}

fn now_ms() -> u64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|d| d.as_millis() as u64)
        .unwrap_or(0)
}

/// 启动入口（lib.rs setup 调一次）：种句柄、还原落盘的模式与步长、起连续移动线程。
/// 还原不走 [`set`]——重启不弹 HUD、不动光标，只把状态摆回去。
pub fn init(app: AppHandle) {
    let _ = APP.set(app);
    let s = load_settings();
    MOUSE.store(s.mouse, Ordering::Relaxed);
    STEP.store(s.step.clamp(STEP_MIN, STEP_MAX), Ordering::Relaxed);
    if is_mouse() {
        ACTIVITY.store(now_ms(), Ordering::Relaxed);
    }
    spawn_mover();
}

/// 连续移动 + 闲置看门狗：一条线程全包（源仓是 mover 线程 + 看门狗线程两条，
/// 节拍同为毫秒级，合一条省一个线程，行为不变）。
fn spawn_mover() {
    std::thread::spawn(|| loop {
        std::thread::sleep(Duration::from_millis(MOVER_TICK_MS));
        let Some(app) = APP.get() else { continue };
        let mask = DIRS.load(Ordering::SeqCst);
        if mask == 0 {
            SINCE.store(0, Ordering::SeqCst);
        } else if is_mouse() {
            let since = SINCE.load(Ordering::SeqCst);
            if since != 0 {
                let held = now_ms().saturating_sub(since);
                if held >= RAMP_START_MS {
                    let (dx, dy) = dir_delta(mask, ramp_step(held, step()));
                    if dx != 0 || dy != 0 {
                        inject::send(app, Injection::MouseMove { dx, dy });
                    }
                }
            }
        } else {
            // 不该到这：set() 切走时清过掩码。兜底清，别拿旧掩码空转。
            DIRS.store(0, Ordering::SeqCst);
        }
        if is_mouse() && now_ms().saturating_sub(ACTIVITY.load(Ordering::Relaxed)) >= IDLE_MS {
            tracing::info!(target: "remote::mode", "鼠标模式 10s 无操作，自动回退键盘模式");
            let _ = set("nav");
        }
    });
}

/// HUD：置顶大字窗显示当前模式图标，2s 自动隐。动态窗收不到 emit 广播，
/// 页面挂载后轮询 [`hud_state`]（源仓同款口径）。连按切换靠代数作废旧隐藏线程。
fn hud_show(app: &AppHandle) {
    let gen = HUD_GEN.fetch_add(1, Ordering::SeqCst) + 1;
    let app = app.clone();
    let _ = app.clone().run_on_main_thread(move || {
        let win = match app.get_webview_window(HUD_LABEL) {
            Some(w) => w,
            None => {
                let Ok(w) = WebviewWindowBuilder::new(
                    &app,
                    HUD_LABEL,
                    WebviewUrl::App("modehud.html".into()),
                )
                .title("模式提示")
                .decorations(false)
                .transparent(true)
                .always_on_top(true)
                .skip_taskbar(true)
                .resizable(false)
                .shadow(false)
                .visible(false)
                .inner_size(HUD_W, HUD_H)
                .center()
                .build() else {
                    tracing::error!(target: "remote::mode", "HUD 窗创建失败");
                    return;
                };
                // HUD 纯提示：鼠标穿透，别在自动隐藏的 2s 里吃掉用户点击（源仓没设，修活）。
                let _ = w.set_ignore_cursor_events(true);
                w
            }
        };
        if let Err(e) = win.show() {
            tracing::error!(target: "remote::mode", "HUD 显示失败：{e}");
            return;
        }
        std::thread::spawn(move || {
            std::thread::sleep(Duration::from_millis(HUD_HOLD_MS));
            if HUD_GEN.load(Ordering::SeqCst) != gen {
                return; // 期间又切了一次：新的隐藏线程负责，旧的作废。
            }
            let handle = app.clone();
            let _ = handle.run_on_main_thread(move || {
                if let Some(w) = app.get_webview_window(HUD_LABEL) {
                    let _ = w.hide();
                }
            });
        });
    });
}

/// HUD 窗轮询的只读状态：当前是否鼠标模式。
pub fn hud_state() -> bool {
    is_mouse()
}

// ---------------------------------------------------------------- 落盘

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
struct MouseSettings {
    /// 跨重启记忆鼠标模式（源仓按档案分仓；本仓单模式架构记全局一份）。
    #[serde(default)]
    mouse: bool,
    /// 基础步长（1…100，默认 10）。
    #[serde(default = "default_step")]
    step: i32,
}

fn default_step() -> i32 {
    STEP_DEFAULT
}

impl Default for MouseSettings {
    fn default() -> Self {
        Self {
            mouse: false,
            step: STEP_DEFAULT,
        }
    }
}

fn mouse_file() -> Option<std::path::PathBuf> {
    #[cfg(test)]
    if let Some(dir) = TEST_DIR.lock().unwrap_or_else(|e| e.into_inner()).clone() {
        return Some(dir.join("mouse.json"));
    }
    Some(mapping::dir()?.join("mouse.json"))
}

/// 测试隔离：把 mouse.json 指到临时目录（仓库惯例 temp_dir + 进程 id，不写真 HOME）。
#[cfg(test)]
static TEST_DIR: Mutex<Option<std::path::PathBuf>> = Mutex::new(None);

fn load_settings() -> MouseSettings {
    let Some(path) = mouse_file() else {
        return MouseSettings::default();
    };
    std::fs::read_to_string(&path)
        .ok()
        .and_then(|raw| serde_json::from_str::<MouseSettings>(&raw).ok())
        .unwrap_or_default()
}

/// 落盘失败只说破不挡动作（模式切换/步长调整不该因磁盘问题失败）。
fn persist() {
    let Some(path) = mouse_file() else { return };
    let settings = MouseSettings {
        mouse: is_mouse(),
        step: step(),
    };
    let Ok(raw) = serde_json::to_string_pretty(&settings) else {
        return;
    };
    let tmp = path.with_extension("json.tmp");
    if std::fs::write(&tmp, raw).is_err() || std::fs::rename(&tmp, &path).is_err() {
        tracing::warn!(target: "remote::mode", "mouse.json 落盘失败，模式/步长跨重启记忆会丢");
    }
}

/// 模式是进程级状态，改它的测试串行跑，别互相抢。
pub fn test_lock() -> std::sync::MutexGuard<'static, ()> {
    LOCK.lock().unwrap_or_else(|e| e.into_inner())
}

static LOCK: Mutex<()> = Mutex::new(());

#[cfg(test)]
mod tests {
    use super::*;

    /// 测试用：不种 APP 句柄（注入/HUD 都走 `APP.get()` 为 None 的静默路），
    /// 只摆状态。落盘测试另用 [`isolate_test_dir`] 换目录。
    fn reset_state(mouse: bool) {
        MOUSE.store(mouse, Ordering::Relaxed);
        STEP.store(STEP_DEFAULT, Ordering::Relaxed);
        DIRS.store(0, Ordering::SeqCst);
        SINCE.store(0, Ordering::SeqCst);
        ACTIVITY.store(0, Ordering::Relaxed);
        OK_SINCE.store(0, Ordering::Relaxed);
        OK_FIRED.store(false, Ordering::SeqCst);
    }

    /// 把 mouse.json 指到临时目录并清干净；返回该目录供断言用。
    #[cfg(test)]
    fn isolate_test_dir() -> std::path::PathBuf {
        let dir = std::env::temp_dir().join(format!("rw-mouse-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        *TEST_DIR.lock().unwrap_or_else(|e| e.into_inner()) = Some(dir.clone());
        dir
    }

    #[test]
    fn nav_mode_is_the_default_and_label_flips() {
        let _guard = LOCK.lock().unwrap_or_else(|e| e.into_inner());
        isolate_test_dir();
        reset_state(false);
        assert!(!is_mouse());
        assert_eq!(id(), "nav");
        assert_eq!(label(), "导航模式");
        // 导航模式下读线程根本不会问 mode（is_mouse 门在外层），这里只钉状态与文案。
        set("mouse").unwrap();
        assert_eq!(id(), "mouse");
        assert_eq!(label(), "鼠标模式");
        set("nav").unwrap();
        reset_state(false);
    }

    #[test]
    fn mouse_mode_dir_press_moves_and_holds_mask() {
        let _guard = LOCK.lock().unwrap_or_else(|e| e.into_inner());
        reset_state(true);
        // 首按：推一步 + 置位 + 记时刻。
        assert!(matches!(
            on_down(RemoteButton::Up),
            ModeEvent::Inject(Injection::MouseMove { dy, .. }) if dy < 0
        ));
        assert_eq!(DIRS.load(Ordering::SeqCst), BIT_UP);
        assert_ne!(SINCE.load(Ordering::SeqCst), 0);
        // 重复报告（同键再 down）：吞掉，不再推。
        assert!(matches!(on_down(RemoteButton::Up), ModeEvent::Swallow));
        // 斜向：再按右键。源仓口径：第二个方向键首按只推它自己这一步（dy=0），
        // 同时重置按住时刻（渐快重新起步）；合成斜向位移由连续移动线程负责。
        assert!(matches!(
            on_down(RemoteButton::Right),
            ModeEvent::Inject(Injection::MouseMove { dx, dy }) if dx > 0 && dy == 0
        ));
        assert_eq!(DIRS.load(Ordering::SeqCst), BIT_UP | BIT_RIGHT);
        // 抬起清位；全抬完时刻归零。
        assert!(matches!(on_up(RemoteButton::Up), ModeEvent::Swallow));
        assert!(matches!(on_up(RemoteButton::Right), ModeEvent::Swallow));
        assert_eq!(DIRS.load(Ordering::SeqCst), 0);
        assert_eq!(SINCE.load(Ordering::SeqCst), 0);
        reset_state(false);
    }

    #[test]
    fn mouse_mode_ok_clicks_on_release_unless_long_fired() {
        let _guard = LOCK.lock().unwrap_or_else(|e| e.into_inner());
        reset_state(true);
        // 按下：吞掉记账，不注入。
        assert!(matches!(on_down(RemoteButton::Ok), ModeEvent::Swallow));
        assert_ne!(OK_SINCE.load(Ordering::SeqCst), 0);
        // 没到长按窗：松键 = 左键点。
        assert!(matches!(
            on_up(RemoteButton::Ok),
            ModeEvent::Inject(Injection::MouseClick(MouseButton::Left))
        ));
        // 再来一次：长按触发过 → 松键不点（源仓 mouse_ok_long 的本意）。
        assert!(matches!(on_down(RemoteButton::Ok), ModeEvent::Swallow));
        assert!(ok_long_due(0), "按下即 due（long_ms=0）");
        mark_ok_long();
        assert!(!ok_long_due(u64::MAX), "触发过就不再 due");
        assert!(matches!(on_up(RemoteButton::Ok), ModeEvent::Swallow));
        // 导航模式按下的 OK 在鼠标模式松键：交回常规路（Pass），不误点。
        reset_state(false);
        assert!(matches!(on_down(RemoteButton::Ok), ModeEvent::Swallow));
        reset_state(true);
        assert!(matches!(on_up(RemoteButton::Ok), ModeEvent::Pass));
        reset_state(false);
    }

    #[test]
    fn mouse_mode_volume_is_scroll_and_others_pass() {
        let _guard = LOCK.lock().unwrap_or_else(|e| e.into_inner());
        reset_state(true);
        assert!(matches!(
            on_down(RemoteButton::VolumeUp),
            ModeEvent::Inject(Injection::MouseScroll(-1))
        ));
        assert!(matches!(
            on_down(RemoteButton::VolumeDown),
            ModeEvent::Inject(Injection::MouseScroll(1))
        ));
        assert!(matches!(on_up(RemoteButton::VolumeUp), ModeEvent::Swallow));
        // 菜单/语音等不在接管组：放行走常规路。
        assert!(matches!(on_down(RemoteButton::Menu), ModeEvent::Pass));
        assert!(matches!(on_down(RemoteButton::Mic), ModeEvent::Pass));
        assert!(matches!(on_up(RemoteButton::Menu), ModeEvent::Pass));
        reset_state(false);
    }

    #[test]
    fn ramp_step_starts_at_base_and_caps_at_double() {
        // 180ms 内不加速；600ms 到达 2×base（文档口径）；封顶不回落。
        assert_eq!(ramp_step(0, 10), 10);
        assert_eq!(ramp_step(180, 10), 10);
        assert_eq!(ramp_step(390, 10), 15);
        assert_eq!(ramp_step(600, 10), 20);
        assert_eq!(ramp_step(10_000, 10), 20);
        // 自定义步长同样 2 倍封顶。
        assert_eq!(ramp_step(600, 24), 48);
        assert_eq!(ramp_step(10_000, 24), 48);
    }

    #[test]
    fn dir_delta_composes_diagonals() {
        assert_eq!(dir_delta(BIT_UP, 10), (0, -10));
        assert_eq!(dir_delta(BIT_RIGHT, 10), (10, 0));
        assert_eq!(dir_delta(BIT_UP | BIT_RIGHT, 10), (10, -10));
        // 对角同向键相抵（上+下同时按 = 竖直方向不动）。
        assert_eq!(dir_delta(BIT_UP | BIT_DOWN, 10), (0, 0));
    }

    #[test]
    fn toggle_flips_and_unknown_mode_is_an_error() {
        let _guard = LOCK.lock().unwrap_or_else(|e| e.into_inner());
        isolate_test_dir();
        reset_state(false);
        set("toggle").unwrap();
        assert!(is_mouse());
        set("toggle").unwrap();
        assert!(!is_mouse());
        assert!(set("飞起来").is_err());
        reset_state(false);
    }

    #[test]
    fn switching_mode_stops_held_directions() {
        let _guard = LOCK.lock().unwrap_or_else(|e| e.into_inner());
        isolate_test_dir();
        reset_state(true);
        let _ = on_down(RemoteButton::Left);
        assert_ne!(DIRS.load(Ordering::SeqCst), 0);
        // 按住方向键切到导航：掩码必须清（不留「鼠标自己飘」）。
        set("nav").unwrap();
        assert_eq!(DIRS.load(Ordering::SeqCst), 0);
        assert_eq!(SINCE.load(Ordering::SeqCst), 0);
        reset_state(false);
    }

    #[test]
    fn step_clamps_and_roundtrips_through_file() {
        let _guard = LOCK.lock().unwrap_or_else(|e| e.into_inner());
        let dir = isolate_test_dir();
        reset_state(false);
        assert_eq!(set_step(0), STEP_MIN); // 越界截到边界
        assert_eq!(set_step(999), STEP_MAX);
        assert_eq!(set_step(24), 24);
        assert!(dir.join("mouse.json").exists());
        let s = load_settings();
        assert_eq!(s.step, 24);
        assert!(!s.mouse);
        set("mouse").unwrap();
        let s = load_settings();
        assert!(s.mouse, "模式切换要落盘（跨重启记忆）");
        // 坏档当默认：写一坨垃圾，读出来应是默认值不 panic。
        std::fs::write(dir.join("mouse.json"), b"not json").unwrap();
        let s = load_settings();
        assert_eq!(s.step, STEP_DEFAULT);
        assert!(!s.mouse);
        set("nav").unwrap();
        let _ = std::fs::remove_dir_all(&dir);
        reset_state(false);
    }

    #[test]
    fn reset_transient_clears_masks_but_keeps_mode() {
        let _guard = LOCK.lock().unwrap_or_else(|e| e.into_inner());
        reset_state(true);
        let _ = on_down(RemoteButton::Down);
        let _ = on_down(RemoteButton::Ok);
        reset_transient();
        assert_eq!(DIRS.load(Ordering::SeqCst), 0);
        assert_eq!(OK_SINCE.load(Ordering::SeqCst), 0);
        assert!(is_mouse(), "模式本身不动");
        reset_state(false);
    }
}
