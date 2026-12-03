//! HID 按键通道：扫描认领 → 打开 → 读线程 → 边沿事件（日志 + 前端事件）。
//!
//! 为什么是 hidapi：macOS 后端就是 IOHIDManager，是安全 Rust 里唯一的入口
//! （直调 IOHIDManager 的报告回调注册是 unsafe）。
//!
//! 本切片**只共享打开、不抢独占**：独占 = 系统收不到任何事件，全部动作得由我们注入，
//! 而注入层（S4）还没落地，现在抢过来只会把遥控器变成一台死设备。
//! shortcut: 独占优先/共享回退等 S4 注入层进来再开。
//!
//! 共享模式下电源键仍会直通系统（旧仓靠设备级按键改写表中和，那是 powermap 切片的事），
//! 行为与本模块存在时一致，不算回归，但要在日志里说清楚。

use std::collections::HashSet;
use std::ffi::CString;
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

use hidapi::{HidApi, HidDevice};
use serde::Serialize;
use tauri::{AppHandle, Emitter};

use crate::remote::inject;
use crate::remote::keys::{now_millis, parse_usages, EdgeTracker, KeyEdge, RemoteButton};
use crate::remote::profile::{self, DeviceProfile};
use crate::remote::{actions, mapping};

/// hidapi 没有热插拔回调，靠 refresh 轮询收敛设备的出现与消失。
const SCAN_INTERVAL: Duration = Duration::from_secs(5);
/// 读节拍 50 ms：让读线程能周期性退出，不必死等一条永不到来的报告。
const READ_TIMEOUT_MS: i32 = 50;
/// 键盘接口（Generic Desktop / Keyboard）优先认领，别的接口留作回退。
const USAGE_PAGE_GENERIC_DESKTOP: u16 = 0x01;
const USAGE_KEYBOARD: u16 = 0x06;

/// 前端订阅的事件名。
pub const EVENT_STATUS: &str = "remote://status";
pub const EVENT_KEY: &str = "remote://key";

/// 通道状态，页面直读。
#[derive(Debug, Clone, PartialEq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct RemoteStatus {
    /// `scanning` 未发现设备 / `connected` 已接管 / `blocked` 发现了但打不开
    pub state: &'static str,
    pub profile: Option<&'static str>,
    pub display: Option<&'static str>,
    /// `shared` 共享打开 / `none` 未打开
    pub mode: &'static str,
    pub detail: Option<String>,
}

impl Default for RemoteStatus {
    fn default() -> Self {
        Self {
            state: "scanning",
            profile: None,
            display: None,
            mode: "none",
            detail: None,
        }
    }
}

/// Tauri 托管的通道状态：状态由读线程写、命令读；映射表由页面写、手势判定读，
/// 存这里而不是让读线程各自加载，改完表才不必重连遥控器就生效。
#[derive(Clone, Default)]
pub struct RemoteState {
    status: Arc<Mutex<RemoteStatus>>,
    map: Arc<Mutex<mapping::KeyMap>>,
}

impl RemoteState {
    /// 起进程时建一次：把映射表文件读进共享状态。
    pub fn startup() -> Self {
        Self {
            status: Arc::new(Mutex::new(RemoteStatus::default())),
            map: Arc::new(Mutex::new(mapping::load())),
        }
    }

    /// 页面保存映射表后热加载。
    pub fn set_map(&self, map: mapping::KeyMap) {
        *self.map.lock().expect("remote map poisoned") = map;
    }

    pub fn get(&self) -> RemoteStatus {
        self.status.lock().expect("remote status poisoned").clone()
    }

    /// 只在状态真的变了才推事件：扫描节拍每 5s 跑一次，照发就是刷屏。
    fn set(&self, next: RemoteStatus, app: Option<&AppHandle>) {
        let changed = {
            let mut cur = self.status.lock().expect("remote status poisoned");
            let changed = *cur != next;
            *cur = next.clone();
            changed
        };
        if changed {
            if let Some(app) = app {
                let _ = app.emit(EVENT_STATUS, &next);
            }
        }
    }
}

/// 统一取锁：同一句 poisoned 提示散落五处迟早写串。
fn paths(open: &Arc<Mutex<HashSet<String>>>) -> std::sync::MutexGuard<'_, HashSet<String>> {
    open.lock().expect("remote open paths poisoned")
}

/// 起一条常驻扫描线程（`setup` 里调一次）。
pub fn spawn(app: AppHandle, state: RemoteState) {
    std::thread::spawn(move || scan_loop(app, state));
}

fn scan_loop(app: AppHandle, state: RemoteState) {
    let mut api = match HidApi::new() {
        Ok(api) => api,
        Err(e) => {
            tracing::error!(target: "remote::hid", "HID 子系统起不来：{e}");
            state.set(
                RemoteStatus {
                    state: "blocked",
                    detail: Some(format!("HID 子系统初始化失败：{e}")),
                    ..Default::default()
                },
                Some(&app),
            );
            return;
        }
    };
    // 已打开的设备路径：读线程退出时摘掉，扫描线程据此重开。
    let open: Arc<Mutex<HashSet<String>>> = Arc::new(Mutex::new(HashSet::new()));
    loop {
        if let Err(e) = api.refresh_devices() {
            tracing::warn!(target: "remote::hid", "设备刷新失败：{e}");
        }
        scan_once(&api, &app, &state, &open);
        std::thread::sleep(SCAN_INTERVAL);
    }
}

fn scan_once(
    api: &HidApi,
    app: &AppHandle,
    state: &RemoteState,
    open: &Arc<Mutex<HashSet<String>>>,
) {
    let mut preferred: Vec<(String, CString, &'static DeviceProfile)> = Vec::new();
    let mut fallback: Vec<(String, CString, &'static DeviceProfile)> = Vec::new();
    for info in api.device_list() {
        let product = info.product_string().map(str::to_owned);
        let Some(prof) = profile::by_pnp(info.vendor_id(), info.product_id(), product.as_deref())
        else {
            continue;
        };
        let path = info.path().to_string_lossy().into_owned();
        let entry = (path, info.path().to_owned(), prof);
        let is_keyboard =
            info.usage_page() == USAGE_PAGE_GENERIC_DESKTOP && info.usage() == USAGE_KEYBOARD;
        if is_keyboard {
            preferred.push(entry);
        } else {
            fallback.push(entry);
        }
    }
    preferred.append(&mut fallback);

    let mut opened_now: Option<&'static DeviceProfile> = None;
    let mut last_err: Option<String> = None;
    let mut found = false;
    for (path, cpath, prof) in preferred {
        found = true;
        // 先抢占路径再打开：BLE 设备的多个 HID 集合在 hidapi 里塌成同一路径，
        // 一个路径开多个句柄 = 同一份报告投递多次（真机实测一次按键三条日志）。
        if !paths(open).insert(path.clone()) {
            continue;
        }
        match open_shared(api, &cpath) {
            Ok(dev) => {
                tracing::info!(target: "remote::hid", profile = prof.id, path = %path,
                    "已接管设备（共享模式：系统照常收到事件，本模块只做旁路监听）");
                opened_now = Some(prof);
                let app = app.clone();
                let paths = Arc::clone(open);
                let map = state.map.clone();
                std::thread::spawn(move || reader_thread(app, dev, prof, path, paths, map));
            }
            Err(e) => {
                // 没开成就把路径还回去，下一轮扫描还能重试。
                paths(open).remove(&path);
                let id = prof.id;
                last_err = Some(format!("{id} 打不开：{e}"))
            }
        }
    }

    let still_open = paths(open).len();
    if still_open > 0 {
        // 本轮没新开设备时沿用当前在跑的档案，别把状态打回 scanning。
        if let Some(prof) = opened_now.or_else(|| state.get().profile_id()) {
            state.set(
                RemoteStatus {
                    state: "connected",
                    profile: Some(prof.id),
                    display: Some(prof.display),
                    mode: "shared",
                    detail: None,
                },
                Some(app),
            );
        }
    } else if found {
        state.set(
            RemoteStatus {
                state: "blocked",
                detail: Some(last_err.unwrap_or_else(|| "设备打不开".into())),
                ..Default::default()
            },
            Some(app),
        );
    } else {
        state.set(RemoteStatus::default(), Some(app));
    }
}

impl RemoteStatus {
    /// 反查当前档案（本轮没新开设备时保持状态不跳变）。
    fn profile_id(&self) -> Option<&'static DeviceProfile> {
        self.profile
            .and_then(|id| profile::PROFILES.iter().copied().find(|p| p.id == id))
    }
}

/// 共享打开：本切片只监听不抢设备（见模块头）。
fn open_shared(api: &HidApi, path: &CString) -> Result<HidDevice, String> {
    api.set_open_exclusive(false);
    api.open_path(path).map_err(|e| e.to_string())
}

fn reader_thread(
    app: AppHandle,
    dev: HidDevice,
    prof: &'static DeviceProfile,
    path: String,
    open: Arc<Mutex<HashSet<String>>>,
    map: Arc<Mutex<mapping::KeyMap>>,
) {
    let mut buf = [0u8; 128];
    let mut edges = EdgeTracker::default();
    let mut gestures = mapping::GestureTracker::default();
    // 未知 usage 首次出现各报一次：语音键的真实来源要靠这行日志定，不猜。
    let mut seen_unknown: HashSet<u16> = HashSet::new();
    loop {
        match dev.read_timeout(&mut buf, READ_TIMEOUT_MS) {
            // 读节拍也驱动手势判定：长按到点、单击窗到期都可能正落在没有报告的间隙里。
            Ok(0) => {
                let now = Instant::now();
                for (button, gesture) in gestures.tick(now) {
                    fire(&app, &map, prof, button, gesture);
                }
            }
            Ok(n) => {
                let report_id = buf[0];
                let Some(usages) = parse_usages(prof.report_id(), report_id, &buf[1..n]) else {
                    // 不是按键报告（语音帧等）：本切片只记一笔，解码随语音切片进。
                    tracing::debug!(target: "remote::hid", profile = prof.id,
                        report_id, bytes = n, "非按键报告，本切片不解码");
                    continue;
                };
                for usage in &usages {
                    if prof.key_of(*usage).is_none() && seen_unknown.insert(*usage) {
                        tracing::info!(target: "remote::hid", profile = prof.id,
                            usage = format!("{usage:#04x}"), "未映射 usage（可能是语音键或新键）");
                    }
                }
                let (down, up) = edges.apply(&usages);
                let now = Instant::now();
                for usage in down {
                    emit_key(&app, prof, "press", usage);
                    if let Some(button) = prof.key_of(usage) {
                        if let Some(gesture) = gestures.press(button, now) {
                            fire(&app, &map, prof, button, gesture);
                        }
                    }
                }
                for usage in up {
                    emit_key(&app, prof, "release", usage);
                    if let Some(button) = prof.key_of(usage) {
                        if let Some(gesture) = gestures.release(button, now) {
                            fire(&app, &map, prof, button, gesture);
                        }
                    }
                }
            }
            Err(e) => {
                tracing::warn!(target: "remote::hid", profile = prof.id,
                    "读线程退出（设备断开或被别的程序抢走）：{e}");
                break;
            }
        }
    }
    edges.clear();
    gestures.clear();
    // 摘掉路径，扫描节拍（≤5s）会把它重开或把状态打回 scanning。
    open.lock()
        .expect("remote open paths poisoned")
        .remove(&path);
}

/// 一条边沿：先落日志（本切片的验收面），再推给前端。
fn emit_key(app: &AppHandle, prof: &'static DeviceProfile, edge: &'static str, usage: u16) {
    let button = prof.key_of(usage).map(|b| b.label());
    tracing::info!(target: "remote::key", profile = prof.id, edge,
        usage = format!("{usage:#04x}"),
        key = button.unwrap_or("未知键"),
        "遥控器按键");
    let _ = app.emit(
        EVENT_KEY,
        KeyEdge {
            edge,
            usage: format!("{usage:#04x}"),
            button,
            profile: prof.id,
            at: now_millis(),
        },
    );
}

/// 手势落地：查到绑定动作就执行，没绑槽就什么都不做（共享模式下原生事件本就该透传）。
fn fire(
    app: &AppHandle,
    map: &Arc<Mutex<mapping::KeyMap>>,
    prof: &'static DeviceProfile,
    button: RemoteButton,
    gesture: mapping::Gesture,
) {
    let bound = map.lock().expect("remote map poisoned");
    let Some(action) = mapping::lookup(&bound, button, gesture) else {
        tracing::debug!(target: "remote::mapping", key = button.label(),
            gesture = gesture_label(gesture), "该槽未绑动作，不接管");
        return;
    };
    tracing::info!(target: "remote::mapping", profile = prof.id, key = button.label(),
        gesture = gesture_label(gesture), ?action,
        "手势命中映射表，执行动作");
    if let Err(e) = actions::exec(action, |injection| inject::send(app, injection)) {
        tracing::error!(target: "remote::mapping", key = button.label(), "动作执行失败：{e}");
    }
}

/// 手势的人话名（日志用；页面文案随设置界面切片走 i18n）。
fn gesture_label(gesture: mapping::Gesture) -> &'static str {
    match gesture {
        mapping::Gesture::Click => "单击",
        mapping::Gesture::Double => "双击",
        mapping::Gesture::Long => "长按",
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// 真机自检：需要遥控器已开机并与本机配对。
    /// `cargo test -- --ignored` 手动跑，CI 上没有实体设备，不进常规门禁。
    #[test]
    #[ignore = "需要真机：遥控器已开机且已配对"]
    fn claims_the_paired_remote() {
        let api = HidApi::new().expect("HID 子系统");
        let hit = api.device_list().find_map(|info| {
            let product = info.product_string().map(str::to_owned);
            profile::by_pnp(info.vendor_id(), info.product_id(), product.as_deref())
                .map(|prof| (info.path().to_string_lossy().into_owned(), prof))
        });
        let (path, prof) = hit.expect("没认领到任何已登记档案的设备：遥控器没开机/没配对？");
        let cpath = CString::new(path).unwrap();
        let dev = open_shared(&api, &cpath).expect("共享打开失败");
        // 能打开就算链路通；按键事件得人手按，由页面实时流或日志复核。
        assert!(dev.read_timeout(&mut [0u8; 8], 10).is_ok());
        println!("已认领 {}（{}）", prof.display, prof.id);
    }
}
