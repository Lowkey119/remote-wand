//! HID 按键通道：扫描认领 → 打开 → 读线程 → 边沿事件（日志 + 前端事件）。
//!
//! 为什么是 hidapi：macOS 后端就是 IOHIDManager，是安全 Rust 里唯一的入口
//! （直调 IOHIDManager 的报告回调注册是 unsafe）。
//!
//! 当前**只共享打开、不抢独占**：共享 = 系统照常收到每一个按键，于是绑了槽的键会双份
//! （原生事件 + 我们的动作）。独占优先/共享回退是既定方向，但要先给未绑的键配回注、
//! 自己驱动长按连发，且手感必须真机复核——口径待用户拍板（`docs/plans/待用户确认.md` Q6）。
//! shortcut: 共享模式待 Q6 拍板后改独占优先；在那之前绑槽键双份。
//!
//! 共享模式下电源键仍会直通系统（旧仓靠设备级按键改写表中和，那是 powermap 切片的事），
//! 行为与本模块存在时一致，不算回归，但要在日志里说清楚。
//!
//! 断线重连：设备消失时 `read_timeout` 可能永远返回 0 而不是报错，读线程靠不住，
//! 死亡判定交给扫描节拍——路径从 `device_list` 里消失就剔除，读线程据此自己退出。

use std::collections::{HashMap, HashSet};
use std::ffi::CString;
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

use hidapi::{HidApi, HidDevice};
use serde::Serialize;
use tauri::{AppHandle, Emitter};

use crate::remote::front::FrontApp;
use crate::remote::inject;
use crate::remote::keys::{now_millis, parse_usages, EdgeTracker, KeyEdge, RemoteButton};
use crate::remote::profile::{self, DeviceProfile};
use crate::remote::{actions, mapping, mode};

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
/// 前台 App 变了 / 生效表换了。
pub const EVENT_FRONT: &str = "remote://front";

/// 当前前台与生效表（页面直读，也随 [`EVENT_FRONT`] 推）。
#[derive(Debug, Clone, Default, PartialEq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct FrontTable {
    /// 前台 App 的人话名；读不到为 None
    pub front: Option<String>,
    /// 前台 App 的 bundle id（专属表就是按它找的）
    pub bundle: Option<String>,
    /// 当前生效的表：默认表或专属表的路径
    pub table: String,
}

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
    /// 方向键当前模式：`nav` 导航 / `mouse` 鼠标（S13，页面据此显示与切换）
    pub pointer: &'static str,
    pub detail: Option<String>,
}

impl Default for RemoteStatus {
    fn default() -> Self {
        Self {
            state: "scanning",
            profile: None,
            display: None,
            mode: "none",
            pointer: "nav",
            detail: None,
        }
    }
}

/// Tauri 托管的通道状态：状态由读线程写、命令读；映射表由页面写、手势判定读，
/// 存这里而不是让读线程各自加载，改完表才不必重连遥控器就生效。
#[derive(Clone, Default)]
pub struct RemoteState {
    status: Arc<Mutex<RemoteStatus>>,
    /// 页面编辑的默认表
    default_map: Arc<Mutex<mapping::KeyMap>>,
    /// 当前生效表 = 默认表打底 + 前台专属表覆盖
    map: Arc<Mutex<mapping::KeyMap>>,
    /// 最近一次读到的前台 App（页面存表后要按它重算生效表）
    last_front: Arc<Mutex<Option<FrontApp>>>,
    front: Arc<Mutex<FrontTable>>,
}

impl RemoteState {
    /// 起进程时建一次：把默认表读进共享状态。
    pub fn startup() -> Self {
        let default_map = mapping::load();
        Self {
            status: Arc::new(Mutex::new(RemoteStatus::default())),
            default_map: Arc::new(Mutex::new(default_map.clone())),
            map: Arc::new(Mutex::new(default_map)),
            last_front: Arc::new(Mutex::new(None)),
            front: Arc::new(Mutex::new(FrontTable {
                front: None,
                bundle: None,
                table: mapping::default_label(),
            })),
        }
    }

    /// 页面保存默认表后热加载：按当前前台重算生效表。
    pub fn set_map(&self, map: mapping::KeyMap) {
        *self
            .default_map
            .lock()
            .expect("remote default map poisoned") = map;
        self.reload_front();
    }

    /// 按当前前台重算生效表：默认表或某张专属表刚落盘后都要调一次
    /// （专属表不进 `default_map`，走 `set_map` 会把默认表冲掉）。
    pub fn reload_front(&self) {
        let front = self
            .last_front
            .lock()
            .expect("remote front poisoned")
            .clone();
        self.apply_front(front, None);
    }

    /// 换表（计划 §三 必做 2）：前台是谁就把它那份专属表盖在默认表上，没有就退回默认表。
    pub fn apply_front(&self, app: Option<FrontApp>, handle: Option<&AppHandle>) {
        let bundle = app.as_ref().map(|f| f.bundle_id.clone());
        let default = self
            .default_map
            .lock()
            .expect("remote default map poisoned")
            .clone();
        let app_table = bundle.as_deref().and_then(mapping::load_app_table);
        let (map, table) = match &app_table {
            Some(table) => (
                mapping::overlay(&default, table),
                bundle
                    .as_deref()
                    .and_then(mapping::table_file)
                    .map(|p| p.display().to_string())
                    .unwrap_or_else(|| "专属表".into()),
            ),
            None => (default, mapping::default_label()),
        };
        *self.map.lock().expect("remote map poisoned") = map;
        *self.last_front.lock().expect("remote front poisoned") = app.clone();
        let next = FrontTable {
            front: app.map(|f| f.name),
            bundle,
            table,
        };
        let changed = {
            let mut cur = self.front.lock().expect("remote front poisoned");
            let changed = *cur != next;
            *cur = next.clone();
            changed
        };
        if changed {
            tracing::info!(target: "remote::front", front = next.front.as_deref().unwrap_or("读不到"),
                table = %next.table, keys = self.keys(), "换表");
            if let Some(handle) = handle {
                let _ = handle.emit(EVENT_FRONT, &next);
            }
        }
    }

    /// 当前前台与生效表（页面初始值）。
    pub fn front_table(&self) -> FrontTable {
        self.front.lock().expect("remote front poisoned").clone()
    }

    fn keys(&self) -> usize {
        self.map.lock().expect("remote map poisoned").len()
    }

    pub fn get(&self) -> RemoteStatus {
        RemoteStatus {
            pointer: mode::id(),
            ..self.status.lock().expect("remote status poisoned").clone()
        }
    }

    /// 只在状态真的变了才推事件：扫描节拍每 5s 跑一次，照发就是刷屏。
    fn set(&self, next: RemoteStatus, app: Option<&AppHandle>) {
        let next = RemoteStatus {
            pointer: mode::id(),
            ..next
        };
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

/// 已打开路径 → 接管代数。同一路径被新读线程接管时代数递增，
/// 老读线程据此认出自己已经过期（僵尸句柄会把同一份报告再投一遍）。
type OpenPaths = HashMap<String, u64>;

/// 统一取锁：同一句 poisoned 提示散落五处迟早写串。
fn paths(open: &Arc<Mutex<OpenPaths>>) -> std::sync::MutexGuard<'_, OpenPaths> {
    open.lock().expect("remote open paths poisoned")
}

/// 剔除本轮 `device_list` 里已消失的路径（掉线、关蓝牙、拔电池）。
/// 纯函数，便于单测；返回被剔除的路径，调用方据此重开或把状态打回 scanning。
fn prune_stale(open: &mut OpenPaths, present: &HashSet<String>) -> Vec<String> {
    let stale: Vec<String> = open
        .keys()
        .filter(|path| !present.contains(path.as_str()))
        .cloned()
        .collect();
    for path in &stale {
        open.remove(path);
    }
    stale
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
    // 已打开的设备路径：读线程退出或设备消失时摘掉，扫描线程据此重开。
    let open: Arc<Mutex<OpenPaths>> = Arc::new(Mutex::new(OpenPaths::new()));
    let mut generation: u64 = 0;
    // 是否曾成功接管过：据此区分「首次接管」和「重连成功」。
    let mut had_connected = false;
    loop {
        if let Err(e) = api.refresh_devices() {
            tracing::warn!(target: "remote::hid", "设备刷新失败：{e}");
        }
        scan_once(
            &api,
            &app,
            &state,
            &open,
            &mut generation,
            &mut had_connected,
        );
        std::thread::sleep(SCAN_INTERVAL);
    }
}

fn scan_once(
    api: &HidApi,
    app: &AppHandle,
    state: &RemoteState,
    open: &Arc<Mutex<OpenPaths>>,
    generation: &mut u64,
    had_connected: &mut bool,
) {
    let mut preferred: Vec<(String, CString, &'static DeviceProfile)> = Vec::new();
    let mut fallback: Vec<(String, CString, &'static DeviceProfile)> = Vec::new();
    // 本轮系统实际列出的全部路径：判定「已打开的设备还在不在」的唯一依据。
    let mut present: HashSet<String> = HashSet::new();
    for info in api.device_list() {
        let path = info.path().to_string_lossy().into_owned();
        present.insert(path.clone());
        let product = info.product_string().map(str::to_owned);
        let Some(prof) = profile::by_pnp(info.vendor_id(), info.product_id(), product.as_deref())
        else {
            continue;
        };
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

    let stale = prune_stale(&mut paths(open), &present);
    for path in &stale {
        tracing::warn!(target: "remote::hid", path = %path,
            "设备已从系统消失，读线程将退出，等待重连");
    }
    let mut opened_now: Option<&'static DeviceProfile> = None;
    let mut last_err: Option<String> = None;
    let mut found = false;
    for (path, cpath, prof) in preferred {
        found = true;
        // 先抢占路径再打开：BLE 设备的多个 HID 集合在 hidapi 里塌成同一路径，
        // 一个路径开多个句柄 = 同一份报告投递多次（真机实测一次按键三条日志）。
        {
            let mut guard = paths(open);
            if guard.contains_key(&path) {
                continue;
            }
            *generation += 1;
            guard.insert(path.clone(), *generation);
        }
        match open_shared(api, &cpath) {
            Ok(dev) => {
                let verb = if *had_connected {
                    "已重新接管设备"
                } else {
                    "已接管设备"
                };
                *had_connected = true;
                tracing::info!(target: "remote::hid", profile = prof.id, path = %path,
                    "{verb}（共享模式：系统照常收到事件，本模块只做旁路监听）");
                opened_now = Some(prof);
                let app = app.clone();
                let paths = Arc::clone(open);
                let map = state.map.clone();
                let gen = *generation;
                std::thread::spawn(move || reader_thread(app, dev, prof, path, gen, paths, map));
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
                    pointer: mode::id(),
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
    generation: u64,
    open: Arc<Mutex<OpenPaths>>,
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
                // 设备消失时 read 可能永远返回 0 而不是报错，所以由扫描节拍判死：
                // 路径被剔除（或被新读线程接管）就说明自己过期了，退出并释放句柄。
                if !paths(&open).contains_key(&path) {
                    tracing::warn!(target: "remote::hid", profile = prof.id,
                        "读线程退出（设备已从系统消失）");
                    break;
                }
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
                        if button == RemoteButton::Power {
                            tracing::warn!(target: "remote::hid", profile = prof.id,
                                "共享模式下电源键直通系统（多半直接睡眠），槽里的动作只是额外一份");
                        }
                        // 鼠标模式下方向键/确认键就地推指针，不进手势判定——
                        // 手势要等满双击窗，拿它挪指针会一顿一顿的。
                        if let Some(injection) = mode::key_action(button) {
                            inject::send(&app, injection);
                            continue;
                        }
                        if let Some(gesture) = gestures.press(button, now) {
                            fire(&app, &map, prof, button, gesture);
                        }
                    }
                }
                for usage in up {
                    emit_key(&app, prof, "release", usage);
                    if let Some(button) = prof.key_of(usage) {
                        if mode::key_action(button).is_some() {
                            continue; // 按下时已就地处理过
                        }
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
    // 只摘自己那一代：路径可能已被剔除并被新读线程接管，摘错会把在跑的读线程踢下线。
    let mut guard = paths(&open);
    if guard.get(&path) == Some(&generation) {
        guard.remove(&path);
    }
}

/// 一条边沿：先落日志（本切片的验收面），再推给前端。
fn emit_key(app: &AppHandle, prof: &'static DeviceProfile, edge: &'static str, usage: u16) {
    let button = prof.key_of(usage);
    tracing::info!(target: "remote::key", profile = prof.id, edge,
        usage = format!("{usage:#04x}"),
        key = button.map(RemoteButton::label).unwrap_or("未知键"),
        "遥控器按键");
    let _ = app.emit(
        EVENT_KEY,
        KeyEdge {
            edge,
            usage: format!("{usage:#04x}"),
            button: button.map(RemoteButton::id),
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
    // 只把动作取出来，锁当场还：动作里最慢的要等 5s（t3 命令行有界等待），
    // 握着锁跑它，换表（前台切换回调在主线程）和存表就一起卡在锁上——
    // 而注入是投主线程执行的，主线程一卡，整个通道跟着停。
    let bound = {
        let map = map.lock().expect("remote map poisoned");
        mapping::lookup(&map, button, gesture).cloned()
    };
    let Some(action) = bound else {
        tracing::debug!(target: "remote::mapping", key = button.label(),
            gesture = gesture_label(gesture), "该槽未绑动作，不接管");
        return;
    };
    tracing::info!(target: "remote::mapping", profile = prof.id, key = button.label(),
        gesture = gesture_label(gesture), ?action,
        "手势命中映射表，执行动作");
    if let Err(e) = actions::exec(&action, |injection| inject::send(app, injection)) {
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

    #[test]
    fn prunes_paths_that_vanished_from_device_list() {
        let mut open: OpenPaths = [("a", 1u64), ("b", 2)]
            .into_iter()
            .map(|(k, v)| (k.to_owned(), v))
            .collect();
        let present: HashSet<String> = ["a", "c"].into_iter().map(str::to_owned).collect();
        assert_eq!(prune_stale(&mut open, &present), vec!["b".to_string()]);
        assert_eq!(
            open.keys().cloned().collect::<Vec<_>>(),
            vec!["a".to_string()]
        );
        // 设备都还在时一个都不该剔
        let all: HashSet<String> = ["a", "b"].into_iter().map(str::to_owned).collect();
        assert!(prune_stale(&mut open, &all).is_empty());
    }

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

    /// 真机自检：重连判定的前提是路径字符串在 `refresh_devices` 前后稳定。
    /// 变了就会把在跑的读线程误杀成掉线，所以这条必须在真机上跑一次。
    #[test]
    #[ignore = "需要真机：遥控器已开机且已配对"]
    fn live_device_survives_prune_across_refresh() {
        let claimed = |api: &HidApi| -> HashSet<String> {
            api.device_list()
                .filter(|info| {
                    let product = info.product_string().map(str::to_owned);
                    profile::by_pnp(info.vendor_id(), info.product_id(), product.as_deref())
                        .is_some()
                })
                .map(|info| info.path().to_string_lossy().into_owned())
                .collect()
        };
        let all = |api: &HidApi| -> HashSet<String> {
            api.device_list()
                .map(|info| info.path().to_string_lossy().into_owned())
                .collect()
        };
        let mut api = HidApi::new().expect("HID 子系统");
        let mut open: OpenPaths = claimed(&api).into_iter().map(|path| (path, 1u64)).collect();
        assert!(!open.is_empty(), "没有已认领的设备：遥控器没开机/没配对？");
        api.refresh_devices().expect("设备刷新");
        let dropped = prune_stale(&mut open, &all(&api));
        assert!(dropped.is_empty(), "在跑的设备被误判为掉线：{dropped:?}");
    }
}
