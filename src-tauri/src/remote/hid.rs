//! HID 按键通道：扫描认领 → 打开（独占优先/共享回退）→ 读线程 → 边沿事件 → 映射执行。
//!
//! 为什么是 hidapi：macOS 后端就是 IOHIDManager，是安全 Rust 里唯一的入口
//! （直调 IOHIDManager 的报告回调注册是 unsafe），`set_open_exclusive(true)` 即 SeizeDevice。
//!
//! 两种模式的语义（Q6 拍板 A+，口径与旧仓同源）：
//! - **独占**：系统收不到任何事件。绑了槽的键跑动作；未绑的键按 [`keys::native_event`]
//!   回注原生等价事件（音量走系统键），长按连发由 [`keys::RepeatGate`] 自驱。
//!   语音键没有可回注的系统键——独占下它失灵，直到语音坞片（S12）接管，日志说破。
//! - **共享回退**：打开前落设备级按键改写表（powermap，失败关闭）：电源键改 F20
//!   （不映射则一按整机睡眠）、TV/主页/菜单/返回/语音在 HID 层禁用；
//!   **映射表里有绑定的键也动态进禁用清单**（换表即重落）——系统收不到被绑的键，
//!   双份就地消灭，未绑手势由读线程按独占同款规则回注。方向/OK/音量未绑时保持原生透传。
//!   这条路用确定性的设备级改写替代旧仓会静默失效的 tap 抑制账本。
//!   实测：BLE 遥控器被系统 HID 栈持有，seize 报 privilege violation（0xE00002C1），
//!   本机这类设备实际就跑在共享模式上——共享不是降级，是这类设备的主路。
//!
//! 独占前置：输入监控已授权。未授权抢独占 = 遥控器变成「App 收不到报告、系统也用不了」
//! 的死设备（旧仓实锤），所以权限门不过就不抢。
//! 占用识别：独占与共享都打不开 = 设备被别的程序独占（Karabiner/SayAll 类），状态里说破。
//!
//! 断线重连：设备消失时 `read_timeout` 可能永远返回 0 而不是报错，读线程靠不住，
//! 死亡判定交给扫描节拍——路径从 `device_list` 里消失就剔除，读线程据此自己退出。

use std::collections::{HashMap, HashSet};
use std::ffi::CString;
use std::sync::atomic::{AtomicBool, AtomicU64, AtomicUsize, Ordering};
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

use hidapi::{HidApi, HidDevice};
use serde::Serialize;
use tauri::{AppHandle, Emitter, Manager};

use crate::remote::actions::Action;
use crate::remote::front::FrontApp;
use crate::remote::herdr;
use crate::remote::inject::{self, Injection};
use crate::remote::keys::{
    native_event, now_millis, parse_usages, EdgeTracker, KeyEdge, NativeEvent, RemoteButton,
    RepeatGate,
};
use crate::remote::presets;
use crate::remote::profile::{self, DeviceProfile, SeizePolicy};
use crate::remote::{actions, mapping, mode, perms, powermap, quickpanel};
use crate::remote::{appfocus, axfocus, front};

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
    /// `exclusive` 独占接管（未绑键由我们回注）/ `shared` 共享回退 / `none` 未打开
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
    /// 二级识别结果：前台是终端且 herdr TUI 在跑（agent.list 探活，S26）。
    herdr_in_terminal: Arc<AtomicBool>,
    /// 探针在飞标志：一次只允许一个探活，避免前台抖动时堆线程。
    herdr_probe: Arc<AtomicBool>,
    /// 探针代际：旧探针回来发现代际过期就丢弃结果。
    herdr_gen: Arc<AtomicU64>,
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
            herdr_in_terminal: Arc::new(AtomicBool::new(false)),
            herdr_probe: Arc::new(AtomicBool::new(false)),
            herdr_gen: Arc::new(AtomicU64::new(0)),
        }
    }

    /// 页面保存默认表后热加载：按当前前台重算生效表。
    pub fn set_map(&self, map: mapping::KeyMap) {
        *self
            .default_map
            .lock()
            .expect("remote default map poisoned") = map;
        self.reload_front();
        self.sync_powermap();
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
        // 预置表是那个应用的基底（取代默认表），用户专属表仍盖在其上（S26）。
        let terminal = presets::is_terminal_bundle(bundle.as_deref());
        let preset = presets::for_bundle(
            bundle.as_deref(),
            self.herdr_in_terminal.load(Ordering::Relaxed),
        );
        let (base, base_label) = match &preset {
            Some(p) => (p.map.clone(), p.name.to_string()),
            None => (default.clone(), mapping::default_label()),
        };
        let (map, table) = match &app_table {
            Some(table) => (
                mapping::overlay(&base, table),
                match preset {
                    Some(p) => format!("{} 预置表 + 专属覆盖", p.name),
                    None => bundle
                        .as_deref()
                        .and_then(mapping::table_file)
                        .map(|p| p.display().to_string())
                        .unwrap_or_else(|| "专属表".into()),
                },
            ),
            None => (
                base,
                match preset {
                    Some(p) => format!("{} 预置表", p.name),
                    None => base_label,
                },
            ),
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
            // 生效表换了，共享模式的动态禁用清单跟着换。
            self.sync_powermap();
        }
        // 二级识别（S26）：前台是终端就在旁路探一次 herdr 活没活。探活是同步阻塞的
        // （最坏 800ms），绝不在主线程做；探针回来代际没过期才换表重推。
        if terminal && !self.herdr_probe.swap(true, Ordering::Relaxed) && handle.is_some() {
            let gen = self.herdr_gen.fetch_add(1, Ordering::Relaxed) + 1;
            let state = self.clone();
            let handle = handle.cloned();
            std::thread::spawn(move || {
                let alive = herdr::call("agent.list", serde_json::Value::Null).is_ok();
                if state.herdr_gen.load(Ordering::Relaxed) == gen {
                    state.herdr_in_terminal.store(alive, Ordering::Relaxed);
                    let front = state
                        .last_front
                        .lock()
                        .expect("remote front poisoned")
                        .clone();
                    state.apply_front(front, handle.as_ref());
                }
                state.herdr_probe.store(false, Ordering::Relaxed);
            });
        }
    }

    /// 当前前台与生效表（页面初始值）。
    pub fn front_table(&self) -> FrontTable {
        self.front.lock().expect("remote front poisoned").clone()
    }

    /// 生效表变了：共享模式下把「有绑定的键」同步进设备级改写表（系统收不到它们，
    /// 双份就地消灭）。独占模式与未连接时 no-op——独占下系统本来就什么都收不到。
    fn sync_powermap(&self) {
        if SHARED_OPEN.load(Ordering::SeqCst) == 0 {
            return;
        }
        let Some(prof) = self.get().profile_id() else {
            return;
        };
        let map = self.map.lock().expect("remote map poisoned").clone();
        if let Err(e) = powermap::apply_share_key_map(&bound_usages(prof, &map)) {
            tracing::warn!(target: "remote::hid", "换表后更新按键改写表失败：{e}");
        }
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

/// 当前共享打开的读线程数：powermap 表是设备级共用的，
/// 最后一条共享线程退出才清表（开一台失败就清会把在用的表连坐抹掉，旧仓实锤）。
static SHARED_OPEN: AtomicUsize = AtomicUsize::new(0);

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
    let mut opened_now: Option<(&'static DeviceProfile, &'static str)> = None;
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
        match open_device(
            api,
            &cpath,
            prof,
            &bound_usages(prof, &state.map.lock().expect("remote map poisoned")),
        ) {
            Ok((dev, exclusive)) => {
                let verb = if *had_connected {
                    "已重新接管设备"
                } else {
                    "已接管设备"
                };
                *had_connected = true;
                let open_mode = if exclusive { "exclusive" } else { "shared" };
                if !exclusive {
                    SHARED_OPEN.fetch_add(1, Ordering::SeqCst);
                }
                tracing::info!(target: "remote::hid", profile = prof.id, path = %path,
                    mode = open_mode, "{verb}");
                opened_now = Some((prof, open_mode));
                let app = app.clone();
                let paths = Arc::clone(open);
                let map = state.map.clone();
                let gen = *generation;
                std::thread::spawn(move || {
                    reader_thread(
                        app,
                        dev,
                        prof,
                        Lease {
                            path,
                            generation: gen,
                            open: paths,
                        },
                        map,
                        exclusive,
                    )
                });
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
        // 本轮没新开设备时沿用当前在跑的档案与打开方式，别把状态打回 scanning。
        let prev = state.get();
        if let Some((prof, open_mode)) =
            opened_now.or_else(|| prev.profile_id().map(|p| (p, prev.mode)))
        {
            state.set(
                RemoteStatus {
                    state: "connected",
                    profile: Some(prof.id),
                    display: Some(prof.display),
                    mode: open_mode,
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

/// 映射表里有绑定的键的 usage 清单（共享模式 powermap 动态禁用项）。
fn bound_usages(prof: &DeviceProfile, map: &mapping::KeyMap) -> Vec<u64> {
    prof.keys
        .iter()
        .filter(|(_, b)| mapping::has_bindings(map, *b))
        .map(|(u, _)| u64::from(*u))
        .collect()
}

/// 独占优先、共享回退（Q6 拍板 A+）。独占**必须先过输入监控权限门**：
/// 未授权抢独占 = 遥控器变成「App 收不到报告、系统也用不了」的死设备（旧仓实锤）。
/// 共享回退前先落设备级按键改写表（powermap，失败关闭）。
/// 独占与共享都打不开 = 设备被别的程序独占（Karabiner/SayAll 类），错误里说破。
fn open_device(
    api: &HidApi,
    path: &CString,
    prof: &DeviceProfile,
    extra: &[u64],
) -> Result<(HidDevice, bool), String> {
    let may_seize = matches!(prof.seize, SeizePolicy::ExclusiveFirst);
    if may_seize && perms::input_monitoring_granted() {
        api.set_open_exclusive(true);
        match api.open_path(path) {
            Ok(dev) => return Ok((dev, true)),
            Err(e) => {
                tracing::warn!(target: "remote::hid", profile = prof.id,
                    "独占打开失败（{e}），回退共享");
            }
        }
    } else if may_seize {
        tracing::warn!(target: "remote::hid", profile = prof.id,
            "输入监控未授权，不抢独占（无权限抢独占 = 遥控器变死设备），回退共享");
    }
    if prof.power_map {
        powermap::apply_share_key_map(extra)?;
    }
    api.set_open_exclusive(false);
    match api.open_path(path) {
        Ok(dev) => Ok((dev, false)),
        Err(e) => {
            // 只有没有别的共享设备在场才清表：表是设备级共用的。
            if prof.power_map && SHARED_OPEN.load(Ordering::SeqCst) == 0 {
                powermap::clear_share_key_map();
            }
            Err(format!(
                "设备打不开（独占与共享都失败，可能被 Karabiner/SayAll 类程序占用）：{e}"
            ))
        }
    }
}

/// 读线程对设备路径的所有权凭证：据此认出自己是否过期（被剔除或被新代接管）与收尾摘牌。
struct Lease {
    path: String,
    generation: u64,
    open: Arc<Mutex<OpenPaths>>,
}

fn reader_thread(
    app: AppHandle,
    dev: HidDevice,
    prof: &'static DeviceProfile,
    lease: Lease,
    map: Arc<Mutex<mapping::KeyMap>>,
    exclusive: bool,
) {
    let mut buf = [0u8; 128];
    let mut edges = EdgeTracker::default();
    let mut gestures = mapping::GestureTracker::default();
    let mut repeat = RepeatGate::default();
    // 未知 usage 首次出现各报一次：语音键的真实来源要靠这行日志定，不猜。
    let mut seen_unknown: HashSet<u16> = HashSet::new();
    // 「独占下这键没有原生等价」只说一次，不刷屏。
    let mut uninjectable_noted = false;
    // 共享模式改写表看门狗：读节拍 50ms，200 拍 ≈ 10s 复核一次。
    let mut map_watch: u32 = 0;
    loop {
        match dev.read_timeout(&mut buf, READ_TIMEOUT_MS) {
            // 读节拍也驱动手势判定与连发：长按到点、单击窗到期都可能正落在没有报告的间隙里。
            Ok(0) => {
                // 设备消失时 read 可能永远返回 0 而不是报错，所以由扫描节拍判死：
                // 路径被剔除（或被新读线程接管）就说明自己过期了，退出并释放句柄。
                if !paths(&lease.open).contains_key(&lease.path) {
                    tracing::warn!(target: "remote::hid", profile = prof.id,
                        "读线程退出（设备已从系统消失）");
                    break;
                }
                let now = Instant::now();
                for (button, gesture) in gestures.tick(now) {
                    fire(&app, &map, prof, button, gesture, exclusive);
                }
                // S13b：鼠标模式 OK 长按——到点触发映射的长按动作（绑了才动）；
                // 触发过松键就不再点左键（源仓 mouse_ok_long 的本意，死闸修活）。
                if mode::is_mouse() && mode::ok_long_due(mapping::timing().long_ms) {
                    mode::mark_ok_long();
                    fire(
                        &app,
                        &map,
                        prof,
                        RemoteButton::Ok,
                        mapping::Gesture::Long,
                        exclusive,
                    );
                }
                if exclusive {
                    // 独占后系统不自动重复，未绑键的长按连发由我们自驱。
                    for button in repeat.tick(now) {
                        inject_native(&app, button);
                    }
                } else if prof.power_map {
                    // 改写表可被外部抹掉（设备重连丢属性、其他 app 整表覆盖），
                    // 共享模式丢表 = 电源键直通弹关机框——发现缺失立刻重新落表。
                    map_watch += 1;
                    if map_watch >= 200 {
                        map_watch = 0;
                        let extra = bound_usages(prof, &map.lock().expect("remote map poisoned"));
                        if powermap::share_key_map_missing(&extra) {
                            tracing::warn!(target: "remote::hid",
                                "按键改写表不在位（被外部清除？），重新落表");
                            if let Err(e) = powermap::apply_share_key_map(&extra) {
                                tracing::warn!(target: "remote::hid", "重新落表失败：{e}");
                            }
                        }
                    }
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
                    let Some(button) = prof.key_of(usage) else {
                        continue;
                    };
                    // 鼠标模式下方向/确认/音量就地接管，不进手势判定——
                    // 手势要等满双击窗，拿它挪指针会一顿一顿的（S13b：按住连发/松键点/滚轮归 mode.rs）。
                    // 打字模式（S28b 拍板 B）：八键分流给浮窗虚拟键盘，不注原键——
                    // 面板已让出焦点，注原键会注进目标 App 的编辑框。
                    if quickpanel::typing() {
                        let nav = match button {
                            RemoteButton::Up => Some("up"),
                            RemoteButton::Down => Some("down"),
                            RemoteButton::Left => Some("left"),
                            RemoteButton::Right => Some("right"),
                            RemoteButton::Ok => Some("ok"),
                            RemoteButton::Back | RemoteButton::Menu => {
                                quickpanel::exit_typing(&app);
                                None
                            }
                            _ => None,
                        };
                        if let Some(k) = nav {
                            quickpanel::typing_key(&app, k);
                        }
                        continue;
                    }
                    if quickpanel::visible(&app) {
                        if let Some(injection) = panel_key(button) {
                            inject::send(&app, injection);
                            continue;
                        }
                    }
                    if mode::is_mouse() {
                        match mode::on_down(button) {
                            mode::ModeEvent::Inject(injection) => {
                                inject::send(&app, injection);
                                continue;
                            }
                            mode::ModeEvent::Swallow => continue,
                            mode::ModeEvent::Pass => {}
                        }
                    }
                    if button == RemoteButton::Mic {
                        // 语音键按下即开麦，松手在下面的 up 分支；不再进三槽手势判定。
                        if let Some(voice) =
                            app.try_state::<std::sync::Arc<crate::remote::voice::VoiceChannel>>()
                        {
                            voice.press(app.clone());
                        }
                        continue;
                    }
                    if exclusive {
                        // 独占：任一槽有绑定的键走手势驱动（未绑槽的手势在 fire 里补注）；
                        // 完全没绑的键按下即注原生等价 + 排连发，手感与真原生一致。
                        let bound = mapping::has_bindings(
                            &map.lock().expect("remote map poisoned"),
                            button,
                        );
                        if !bound {
                            if native_event(button) == NativeEvent::None && !uninjectable_noted {
                                uninjectable_noted = true;
                                tracing::warn!(target: "remote::hid", profile = prof.id,
                                    "{}键没有可回注的原生等价，独占下不动作（等语音坞片接管）",
                                    button.label());
                            }
                            inject_native(&app, button);
                            repeat.press(button, now);
                            continue;
                        }
                    }
                    if let Some(gesture) = gestures.press(button, now) {
                        fire(&app, &map, prof, button, gesture, exclusive);
                    }
                }
                for usage in up {
                    emit_key(&app, prof, "release", usage);
                    let Some(button) = prof.key_of(usage) else {
                        continue;
                    };
                    if button == RemoteButton::Mic {
                        if let Some(voice) =
                            app.try_state::<std::sync::Arc<crate::remote::voice::VoiceChannel>>()
                        {
                            voice.release();
                        }
                        continue;
                    }
                    // 方向键抬起必须无条件清掩码位：模式可能刚切走、面板可能正盖着，
                    // 掩码都不能留（源仓口径：不留「鼠标自己飘」）。
                    if let Some(bit) = mode::dir_bit(button) {
                        mode::clear_dir(bit);
                    }
                    if quickpanel::typing() {
                        continue; // 打字模式按下已分流，抬起不参与
                    }
                    if quickpanel::visible(&app) && panel_key(button).is_some() {
                        continue; // 按下时已投给面板
                    }
                    if mode::is_mouse() {
                        match mode::on_up(button) {
                            mode::ModeEvent::Inject(injection) => {
                                inject::send(&app, injection);
                                continue;
                            }
                            mode::ModeEvent::Swallow => continue,
                            mode::ModeEvent::Pass => {}
                        }
                    }
                    if exclusive {
                        repeat.release(button);
                    }
                    if let Some(gesture) = gestures.release(button, now) {
                        fire(&app, &map, prof, button, gesture, exclusive);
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
    repeat.clear();
    // 方向键按着掉线，松键事件永远不来：清掩码，别留指针一直飘。模式与步长不动。
    mode::reset_transient();
    if !exclusive && prof.power_map {
        // 最后一条共享读线程退出才清表（表是设备级共用的，别连坐抹掉在用的）。
        if SHARED_OPEN.fetch_sub(1, Ordering::SeqCst) <= 1 {
            powermap::clear_share_key_map();
        }
    }
    // 只摘自己那一代：路径可能已被剔除并被新读线程接管，摘错会把在跑的读线程踢下线。
    let mut guard = paths(&lease.open);
    if guard.get(&lease.path) == Some(&lease.generation) {
        guard.remove(&lease.path);
    }
}

/// 一条边沿：先落日志（本切片的验收面），再推给前端。
fn emit_key(app: &AppHandle, prof: &'static DeviceProfile, edge: &'static str, usage: u16) {
    let button = prof.key_of(usage);
    // 任何遥控按键都算「有操作」：刷新鼠标模式的闲置看门狗（源仓同款口径）。
    mode::touch();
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

/// 手势落地：查到绑定动作就执行；没绑槽时——独占模式下系统没收到原生键，
/// 该透传的手势在这里补注原生等价（[`unbound_native`]）；共享模式下原生本就该透传，不接管。
fn fire(
    app: &AppHandle,
    map: &Arc<Mutex<mapping::KeyMap>>,
    prof: &'static DeviceProfile,
    button: RemoteButton,
    gesture: mapping::Gesture,
    exclusive: bool,
) {
    // 只把动作取出来，锁当场还：动作里最慢的要等 5s（t3 命令行有界等待），
    // 握着锁跑它，换表（前台切换回调在主线程）和存表就一起卡在锁上——
    // 而注入是投主线程执行的，主线程一卡，整个通道跟着停。
    let (bound, any_bound) = {
        let map = map.lock().expect("remote map poisoned");
        (
            mapping::lookup(&map, button, gesture).cloned(),
            mapping::has_bindings(&map, button),
        )
    };
    let Some(action) = bound else {
        // 未绑手势的回注：独占模式下系统没收到原生键，该透传的在这里补；
        // 共享模式下只有被设备级改写表禁掉的键（有绑定的键）需要补——
        // 没绑定的键原生自己透传，再注一发就是双份。
        if (exclusive || any_bound) && unbound_native(button, gesture, any_bound) {
            inject_native(app, button);
        } else {
            tracing::debug!(target: "remote::mapping", key = button.label(),
                gesture = gesture_label(gesture), "该槽未绑动作，不接管");
        }
        return;
    };
    tracing::info!(target: "remote::mapping", profile = prof.id, key = button.label(),
        gesture = gesture_label(gesture), ?action,
        "手势命中映射表，执行动作");
    if let Action::QuickPanel { to } = &action {
        quickpanel::set_visible(app, to);
        return;
    }
    if let Err(e) = actions::exec(&action, |injection| inject::send(app, injection)) {
        tracing::error!(target: "remote::mapping", key = button.label(), "动作执行失败：{e}");
    } else if let Action::OpenApp {
        bundle_id: Some(bundle),
        ..
    } = &action
    {
        // 「打开应用」成功后按该 App 的策略补一次聚焦（S27）。
        schedule_app_focus(app, bundle);
    }
}

/// 延迟聚焦（S27，源仓 C6 口径）：领号 → 睡延迟 → 还是最新号且目标 App 仍在前台
/// 才补聚焦；期间有人再要焦点或用户自己切走了，旧请求作废，不从用户手里抢光标。
fn schedule_app_focus(app: &AppHandle, bundle_id: &str) {
    let Some(dir) = mapping::dir() else { return };
    let Some(p) = appfocus::get(&dir, bundle_id) else {
        return;
    };
    if p.strategy.is_none() {
        return;
    }
    let token = appfocus::claim();
    let label = p.strategy.label();
    let delay_ms = p.delay_ms;
    let app = app.clone();
    let bundle_id = bundle_id.to_string();
    std::thread::spawn(move || {
        std::thread::sleep(Duration::from_millis(delay_ms));
        if !appfocus::is_current(token) {
            tracing::debug!(target: "remote::mapping", bundle_id = %bundle_id, "延迟聚焦作废：期间有新的聚焦请求");
            return;
        }
        // 目标还在不在前台要问 NSWorkspace，回主线程查（跨线程调用它没有保证）。
        let (tx, rx) = std::sync::mpsc::channel();
        let bid = bundle_id.clone();
        let enqueued = app.run_on_main_thread(move || {
            let still = front::frontmost().is_some_and(|f| f.bundle_id == bid);
            let _ = tx.send(still);
        });
        if enqueued.is_err() || rx.recv().ok() != Some(true) {
            tracing::debug!(target: "remote::mapping", bundle_id = %bundle_id, "延迟聚焦作废：目标 App 已不在前台");
            return;
        }
        let outcome = match p.strategy {
            appfocus::FocusStrategy::Shortcut { key, mods } => {
                inject::send(&app, Injection::Key { key, mods });
                Ok(())
            }
            // AX 是跨进程同步往返，就在本线程跑（同 `FocusInput` 动作口径），别拖主线程。
            appfocus::FocusStrategy::Ax => axfocus::focus_input(),
            appfocus::FocusStrategy::None => Ok(()),
        };
        match outcome {
            Ok(()) => tracing::info!(target: "remote::mapping", bundle_id = %bundle_id,
                strategy = label, delay_ms, "延迟聚焦已投递"),
            Err(e) => {
                tracing::error!(target: "remote::mapping", bundle_id = %bundle_id, "延迟聚焦失败：{e}")
            }
        }
    });
}

/// 面板可见时的专用键位表：上下选条目、左右换 tab、确认执行、返回收窗、
/// 菜单键 = ⌥Enter 直送、主页 = 下一个 tab。与常规三槽映射分流，互不串线。
fn panel_key(button: RemoteButton) -> Option<Injection> {
    let (key, mods) = match button {
        RemoteButton::Up => (126, 0),
        RemoteButton::Down => (125, 0),
        RemoteButton::Left => (123, 0),
        RemoteButton::Right => (124, 0),
        RemoteButton::Ok => (36, 0),
        RemoteButton::Back => (53, 0),
        RemoteButton::Menu => (36, crate::remote::inject::mods::ALT),
        RemoteButton::Home => (48, 0),
        _ => return None,
    };
    Some(Injection::Key { key, mods })
}

/// 未绑手势是否要补注原生等价（仅独占模式调用）。
///
/// 方向键/OK：单击未绑 = 原生透传（导航刚需）；双击/长按未绑 = 什么都不做
/// （旧仓口径：否则「双击没绑」也把原生键注出去，关不掉）。
/// 其余键：按下时没绑定的已就地回注，走到这里的都有绑定——未绑槽补一发原生。
fn unbound_native(button: RemoteButton, gesture: mapping::Gesture, any_bound: bool) -> bool {
    match button {
        RemoteButton::Up
        | RemoteButton::Down
        | RemoteButton::Left
        | RemoteButton::Right
        | RemoteButton::Ok => gesture == mapping::Gesture::Click,
        _ => any_bound,
    }
}

/// 键的原生等价事件回注出口（独占模式）。无原生等价的键（语音/back）静默——
/// 语音键的「没归宿」在首次按下时已警告过一次。
fn inject_native(app: &AppHandle, button: RemoteButton) {
    match native_event(button) {
        NativeEvent::None => {}
        NativeEvent::Keyboard(key) => inject::send(app, Injection::Key { key, mods: 0 }),
        NativeEvent::SystemKey(kind) => inject::send(app, Injection::SystemKey(kind)),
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

    /// 独占回注规则（旧仓口径）：方向/OK 只有单击未绑才补原生，双击/长按未绑不补；
    /// 其余键任一槽有绑定就补。
    #[test]
    fn unbound_native_rules() {
        use mapping::Gesture::*;
        for b in [
            RemoteButton::Up,
            RemoteButton::Down,
            RemoteButton::Left,
            RemoteButton::Right,
            RemoteButton::Ok,
        ] {
            assert!(unbound_native(b, Click, true), "{b:?} 单击未绑该透传");
            assert!(!unbound_native(b, Double, true), "{b:?} 双击未绑不该补注");
            assert!(!unbound_native(b, Long, true), "{b:?} 长按未绑不该补注");
        }
        assert!(unbound_native(RemoteButton::Menu, Double, true));
        assert!(!unbound_native(RemoteButton::Menu, Double, false));
    }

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
        let (dev, exclusive) = open_device(&api, &cpath, prof, &[]).expect("设备打开失败");
        // 能打开就算链路通；按键事件得人手按，由页面实时流或日志复核。
        assert!(dev.read_timeout(&mut [0u8; 8], 10).is_ok());
        println!(
            "已认领 {}（{}，{}模式）",
            prof.display,
            prof.id,
            if exclusive { "独占" } else { "共享" }
        );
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
