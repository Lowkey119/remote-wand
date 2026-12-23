//! 语音坞：hold-to-talk 的会话闸门 + 偏好 + 事件。
//!
//! 对齐 llm-switch 的语音坞与事件口径（`remote://voice`）：按下开麦、松手定稿、
//! 文本注入当前输入框。三路出口（S25b 全量对齐，Q7=C 拍板）：
//! - `System`（路 1，缺省）：绑定且带 ATVV 通道 → 设备麦音频直灌识别器（用户对着
//!   遥控器说话，Mac 麦听不到，源仓 2026-11-21 拍板）；没有 ATVV → 回落 Mac 本机麦
//!   （语音键只当「按住说话」触发器）。
//! - `Soundcard`（路 2）：解码 PCM 灌进用户指定的输出设备（BlackHole 一类虚拟声卡），
//!   用户自己的语音输入法当麦克风收流转写；本 app 不转写、不上传。会话开始切到
//!   配置的输入法、收尾还原；配了输入法时语音键在 HID 层改写为硬件 Fn（powermap）。
//! - `Off`：语音键不做事。
//!
//! 路 3（网关 ASR）不引：上游已退役且本仓无网关模块，`to_wav` 无消费方——
//! 与 mSBC 不引同口径（按实对齐，不背死代码）。
//! 会话线程与按键读线程分开，松手只置停止位，收尾交给识别器/声卡排空。

use crate::remote::inject::{self, Injection};
use crate::remote::{atvv, mapping, speech};
use serde::{Deserialize, Serialize};
use serde_json::json;
use std::collections::HashMap;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::mpsc;
use std::sync::{Arc, Mutex};
use tauri::{AppHandle, Emitter, Manager};

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Route {
    /// 系统转写：ATVV 机型走设备麦，无 ATVV 回落 Mac 本机麦。
    System,
    /// 虚拟声卡透传：PCM 灌进输出设备（BlackHole 类），用户输入法收流转写。
    Soundcard,
    /// 语音键不做事。
    Off,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", default)]
pub struct Settings {
    pub route: Route,
    /// 路 2：输出设备名；None = 默认输出设备（页面据此高亮安装引导）。
    pub device: Option<String>,
    /// 全局兜底增益（百分比，100 = 100%）；按设备单独调过则优先单独值。
    pub gain: u16,
    /// 每台遥控器的输出音量（档案 id → 百分比）：灵敏度按设备单独调、持久化。
    pub gain_by_profile: HashMap<String, u16>,
    /// 路 2：接听的输入法 id（Carbon TIS 输入源）；会话开始切到它、收尾还原。
    pub ime_source: Option<String>,
}

fn default_gain() -> u16 {
    100
}

impl Default for Settings {
    fn default() -> Self {
        Self {
            route: Route::System,
            device: None,
            gain: default_gain(),
            gain_by_profile: HashMap::new(),
            ime_source: None,
        }
    }
}

impl Settings {
    /// 当前档案的有效增益：单独调过就用单独值；1 代真机灵敏度远低于 2 代，
    /// 缺省 1000%（源仓真机实测，旧值 250% 波形几乎看不见）。
    pub fn gain_for(&self, profile_id: &str) -> u16 {
        self.gain_by_profile
            .get(profile_id)
            .copied()
            .unwrap_or_else(|| {
                if profile_id == "xiaomi_gen1" {
                    1000
                } else {
                    self.gain
                }
            })
    }
}

/// 语音键是否应改写为硬件 Fn：路 2 且配了输入法。微信输入法语音是按住说话式、
/// 只认硬件 Fn（合成 CGEvent 不认，源仓 2026-11-21 实测），触发交给 powermap 的
/// HID 层改写，会话里不注入任何按键。本仓读线程照常看到原始报告（S17 台账），
/// 改写只挡系统、不挡本仓会话，两不冲突。
fn voice_key_to_fn(s: &Settings) -> bool {
    s.route == Route::Soundcard && s.ime_source.as_deref().is_some_and(|x| !x.is_empty())
}

fn file() -> Option<std::path::PathBuf> {
    mapping::dir().map(|d| d.join("voice.json"))
}

pub fn load() -> Settings {
    let Some(path) = file() else {
        return Settings::default();
    };
    std::fs::read_to_string(path)
        .ok()
        .and_then(|raw| serde_json::from_str::<Settings>(&raw).ok())
        .unwrap_or_default()
}

fn save(s: &Settings) -> Result<(), String> {
    let path = file().ok_or("拿不到用户目录，存不了语音设置")?;
    mapping::atomic_write(
        &path,
        &serde_json::to_string_pretty(s).map_err(|e| e.to_string())?,
    )
}

#[derive(Default)]
pub struct VoiceChannel {
    settings: Mutex<Settings>,
    state: Mutex<&'static str>,
    note: Mutex<Option<String>>,
    last_text: Mutex<String>,
    stop: Mutex<Option<Arc<AtomicBool>>>,
}

impl VoiceChannel {
    pub fn new() -> Self {
        Self {
            settings: Mutex::new(load()),
            ..Default::default()
        }
    }

    pub fn snapshot(&self) -> serde_json::Value {
        json!({
            "state": *self.state.lock().expect("voice state poisoned"),
            "settings": *self.settings.lock().expect("voice settings poisoned"),
            "note": *self.note.lock().expect("voice note poisoned"),
            "text": *self.last_text.lock().expect("voice text poisoned"),
            "authorized": speech::authorized(),
        })
    }

    pub fn set_settings(&self, next: Settings) -> Result<Settings, String> {
        if next.gain > 3000 || next.gain_by_profile.values().any(|v| *v > 3000) {
            return Err("增益范围是 0…3000%".into());
        }
        save(&next)?;
        // 语音键去向跟着路 2 走：开着且配了输入法 → 硬件 Fn；否则禁用。表在位就地重写。
        crate::remote::powermap::set_voice_to_fn(voice_key_to_fn(&next));
        crate::remote::powermap::reapply_if_active();
        *self.settings.lock().expect("voice settings poisoned") = next.clone();
        Ok(next)
    }

    /// 语音键按下：开一场会话。重复按下（连发/双设备）不另起一场。
    pub fn press(self: &Arc<Self>, app: AppHandle) {
        let settings = self
            .settings
            .lock()
            .expect("voice settings poisoned")
            .clone();
        if settings.route == Route::Off {
            return;
        }
        {
            let mut gate = self.stop.lock().expect("voice stop poisoned");
            if gate.is_some() {
                return;
            }
            *gate = Some(Arc::new(AtomicBool::new(false)));
        }
        *self.state.lock().expect("voice state poisoned") = "listening";
        *self.note.lock().expect("voice note poisoned") = None;
        self.emit(&app, json!({"state": "listening"}));

        let me = Arc::clone(self);
        let gate = self
            .stop
            .lock()
            .expect("voice stop poisoned")
            .clone()
            .expect("gate just set");
        tauri::async_runtime::spawn(async move {
            let r = me.run_session(app.clone(), &settings, gate.clone()).await;
            match r {
                Ok(()) => {
                    // 收尾必须回空闲：路 2 全程停在 Listening，不回一下状态灯就一直亮着。
                    // Injected 保留——页面据此显示这次定稿注入的文本。
                    if me.state_now() != "injected" {
                        me.set_state(&app, "idle");
                    }
                }
                Err(e) => {
                    tracing::warn!(target: "remote::voice", error = %e, "语音会话结束（错误）");
                    me.set_state(&app, "idle");
                    me.emit(&app, json!({"error": e}));
                }
            }
            // 只清自己那一代的闸门，防止误清下一场。
            let mut g = me.stop.lock().expect("voice stop poisoned");
            if g.as_ref().is_some_and(|x| Arc::ptr_eq(x, &gate)) {
                *g = None;
            }
        });
    }

    /// 语音键松开：只置停止位，不抢着收尾（尾字要等识别器定稿/声卡排空）。
    pub fn release(&self) {
        if let Some(gate) = self.stop.lock().expect("voice stop poisoned").as_ref() {
            gate.store(true, Ordering::SeqCst);
        }
        *self.state.lock().expect("voice state poisoned") = "transcribing";
    }

    fn state_now(&self) -> &'static str {
        *self.state.lock().expect("voice state poisoned")
    }

    fn set_state(&self, app: &AppHandle, s: &'static str) {
        *self.state.lock().expect("voice state poisoned") = s;
        self.emit(app, json!({"state": s}));
    }

    /// 按出口分路：路 1 看绑定与 ATVV 通道决定设备麦还是本机麦；路 2 必须设备麦+声卡。
    async fn run_session(
        self: &Arc<Self>,
        app: AppHandle,
        settings: &Settings,
        stop: Arc<AtomicBool>,
    ) -> Result<(), String> {
        match settings.route {
            Route::Off => Ok(()),
            Route::System => self.run_system(app, settings, stop).await,
            Route::Soundcard => self.run_soundcard(app, settings, stop).await,
        }
    }

    /// 路 1：绑定且带 ATVV → 设备麦直灌识别器；否则 Mac 本机麦（语音键只当触发器）。
    async fn run_system(
        self: &Arc<Self>,
        app: AppHandle,
        settings: &Settings,
        stop: Arc<AtomicBool>,
    ) -> Result<(), String> {
        #[cfg(target_os = "macos")]
        {
            use crate::remote::ble::{BleSession, TargetErr};
            enum Src {
                MacMic,
                Device(crate::remote::ble::VoiceTarget),
                Fail(String),
            }
            let src = match app
                .try_state::<Arc<BleSession>>()
                .map(|s| s.inner().clone())
            {
                None => Src::MacMic,
                Some(ble) => match ble.voice_target().await {
                    Ok(t) => Src::Device(t),
                    // 未绑定/档案无 ATVV：回落本机麦不是假话——语音键只是触发器。
                    Err(TargetErr::NoChannel) => Src::MacMic,
                    // 绑定了却没连上：报真因，不静默拿本机麦冒充设备麦。
                    Err(TargetErr::Unavailable(e)) => Src::Fail(e),
                },
            };
            match src {
                Src::Fail(e) => return Err(e),
                Src::Device(target) => {
                    // 识别线程先起（objc2 对象 !Send，专用 std::thread）；ATVV 会话把
                    // 解码 PCM 灌进管道；发送端 drop 后识别端 endAudio 等定稿。
                    let (tx, rx) = mpsc::channel::<Vec<i16>>();
                    let sp_stop = stop.clone();
                    let on_text = self.text_sink(app.clone());
                    std::thread::spawn(move || {
                        if let Err(e) = speech::run_piped(sp_stop, rx, on_text) {
                            tracing::warn!(target: "remote::voice", error = %e, "系统转写（设备音频）结束（错误）");
                        }
                    });
                    return session::run(app, target, settings, stop, Some(tx)).await;
                }
                Src::MacMic => {}
            }
        }
        // Mac 本机麦（无 ATVV 通道，或非 macOS）：语音键只当「按住说话」触发器。
        let (tx, rx) = tokio::sync::oneshot::channel();
        let stop2 = stop.clone();
        let on_text = self.text_sink(app.clone());
        let on_level = {
            let app = app.clone();
            move |lv: f32| {
                let _ = app.emit("remote://voice", json!({"level": lv}));
            }
        };
        std::thread::spawn(move || {
            let _ = tx.send(speech::run(stop2, on_text, on_level));
        });
        // 线程意外退出（panic）时 recv 断链，同样按失败报，不静默。
        rx.await.map_err(|_| "系统转写线程意外结束".to_string())?
    }

    /// 路 2：设备麦 PCM → 虚拟声卡 → 用户输入法收流转写；会话切输入法、收尾还原。
    #[cfg(target_os = "macos")]
    async fn run_soundcard(
        self: &Arc<Self>,
        app: AppHandle,
        settings: &Settings,
        stop: Arc<AtomicBool>,
    ) -> Result<(), String> {
        use crate::remote::ble::{BleSession, TargetErr};
        let ble = app
            .try_state::<Arc<BleSession>>()
            .map(|s| s.inner().clone())
            .ok_or("声卡透传需要 BLE 会话（内部状态错误）")?;
        let target = match ble.voice_target().await {
            Ok(t) => t,
            Err(TargetErr::NoChannel) => {
                return Err("声卡透传需要先绑定带 ATVV 通道的遥控器（设备页）".into())
            }
            Err(TargetErr::Unavailable(e)) => return Err(e),
        };
        // 会话开始切到配置的输入法（SayAll 同款），收尾还原；真切换了才记原输入法，
        // 没配/切失败都不动用户当前状态。
        let prev_ime = match settings.ime_source.as_deref().filter(|s| !s.is_empty()) {
            Some(id) => {
                let id2 = id.to_string();
                match on_main(&app, move || {
                    let before = crate::remote::ime::current_id();
                    let prev = crate::remote::ime::switch_to(&id2);
                    (before, prev, crate::remote::ime::current_id())
                }) {
                    Some((before, prev, after)) => {
                        tracing::info!(
                            target: "remote::voice",
                            before = ?before, after = ?after,
                            "路 2 输入法切换（after≠目标=切换没成）"
                        );
                        prev
                    }
                    None => None,
                }
            }
            None => None,
        };
        let r = session::run(app.clone(), target, settings, stop, None).await;
        // 松手时物理 Fn 已随按键抬起，输入法自己定稿上屏；给输入法留出上屏时间
        // 再还原会话前输入法——切太早会把还没落定的转写掐掉。切了才还原。
        if let Some(p) = prev_ime {
            tokio::time::sleep(std::time::Duration::from_millis(500)).await;
            on_main(&app, move || {
                crate::remote::ime::select(&p);
            });
        }
        r
    }

    #[cfg(not(target_os = "macos"))]
    async fn run_soundcard(
        &self,
        _app: AppHandle,
        _settings: &Settings,
        _stop: Arc<AtomicBool>,
    ) -> Result<(), String> {
        Err("声卡透传只在 macOS 落地".into())
    }

    /// 识别文本出口（路 1 两条音频源同一上屏口径）：partial 回显页面，final 注入焦点框。
    fn text_sink(
        self: &Arc<Self>,
        app: AppHandle,
    ) -> impl Fn(String, bool) + Send + Sync + 'static {
        let me = Arc::clone(self);
        move |text: String, is_final: bool| {
            if is_final {
                me.finish_injected(&app, text);
            } else {
                me.emit(&app, json!({"partial": text}));
            }
        }
    }

    /// 定稿文本：注入当前焦点输入框（等价输入法上屏，不碰剪贴板）+ 上屏事件。
    fn finish_injected(&self, app: &AppHandle, text: String) {
        let app2 = app.clone();
        let t = text.clone();
        // 注入主线程铁律（CGEventPost 非主线程会带走进程）。
        let _ = app.run_on_main_thread(move || inject::send(&app2, Injection::Text(t)));
        *self.state.lock().expect("voice state poisoned") = "injected";
        self.emit(app, json!({"state": "injected", "text": text}));
    }

    fn emit(&self, app: &AppHandle, mut payload: serde_json::Value) {
        if let Some(obj) = payload.as_object_mut() {
            if let Some(e) = obj.remove("error") {
                let text = e.as_str().unwrap_or("语音失败").to_string();
                *self.note.lock().expect("voice note poisoned") = Some(text.clone());
                obj.insert("error".into(), json!(text));
            }
            if let Some(text) = obj.get("text").and_then(|t| t.as_str()) {
                *self.last_text.lock().expect("voice text poisoned") = text.to_string();
            }
            if obj.contains_key("state") {
                obj.insert(
                    "state".into(),
                    json!(*self.state.lock().expect("voice state poisoned")),
                );
            }
        }
        let _ = app.emit("remote://voice", payload);
    }
}

/// Carbon TIS 必须在主线程调用（源仓 2026-11-21 崩溃实锤：`TISCreateInputSourceList`
/// 在非主队列直接 SIGTRAP，与 CGEventPost 同一条 libdispatch 铁律）。投递主线程并
/// 限时等结果——等不到返回 None 降级，绝不挂死事件线程。
#[cfg(target_os = "macos")]
fn on_main<T: Send + 'static>(
    app: &AppHandle,
    f: impl FnOnce() -> T + Send + 'static,
) -> Option<T> {
    let (tx, rx) = mpsc::channel();
    app.run_on_main_thread(move || {
        let _ = tx.send(f());
    })
    .ok()?;
    rx.recv_timeout(std::time::Duration::from_secs(2)).ok()
}

/// 输出设备清单（路 2 选择器）：名字 + 是否默认。CoreAudio 枚举是无超时的跨进程
/// IPC，可能挂死（源仓 2026-12-09 实报挂住主线程），调用方须挪 blocking 线程。
pub fn output_devices() -> serde_json::Value {
    #[cfg(target_os = "macos")]
    {
        session::device_list()
    }
    #[cfg(not(target_os = "macos"))]
    {
        json!({"devices": [], "default": ""})
    }
}

// ---------------------------------------------------------------- ATVV 会话 + 声卡出口（S25b）

#[cfg(target_os = "macos")]
mod session {
    //! BLE 通知订阅 → ADPCM 解码 → 出口（系统转写管道 / 虚拟声卡）。
    //!
    //! 时序口径全部是源仓真机交过学费的常量：松手后留 300 ms 迟到音频窗、
    //! 排空上限 750 ms、保活 5 s（设备侧 Audio Transfer Timeout 实测 15–60 s）、
    //! 订阅失败重试一次（BLE 连接刚建立时偶发 Peripheral no longer available）。

    use super::*;
    use btleplug::api::{Characteristic, Peripheral as _, WriteType};
    use cpal::traits::{DeviceTrait, HostTrait, StreamTrait};
    use futures_util::StreamExt;
    use std::collections::VecDeque;
    use std::time::{Duration, Instant};

    /// 会话保活节拍：设备侧 Audio Transfer Timeout 实测区间 15–60 s，取 5 s 留足余量。
    const KEEPALIVE: Duration = Duration::from_secs(5);
    /// 松手后的迟到音频窗（迟到音频不得丢，尾字完整性靠它）。
    const LATE_AUDIO: Duration = Duration::from_millis(300);
    /// 输出排空上限：超过就判定设备不再收，收尾退出。
    const DRAIN: Duration = Duration::from_millis(750);
    /// 电平上报节流：一帧一报（30 ms），前端波形每帧一个采样点——再稀曲线就成折线了。
    const LEVEL_EMIT: Duration = Duration::from_millis(30);
    /// GET_CAPS 响应等待上限，超时退回档案兜底参数（不因此中止会话）。
    const CAPS_WAIT: Duration = Duration::from_millis(1500);
    /// 声卡环形缓冲上限（帧数）：约 2 s，卡死时丢最旧的，绝不无界增长。
    const RING_FRAMES: usize = 2000;

    /// 跑一场 ATVV 语音会话（阻塞到松手收尾完毕）。`speech_tx` 在位 = 路 1 设备音频
    /// （灌识别管道）；None = 路 2（灌虚拟声卡）。GATT 锁全程持有，与遥测探针互斥。
    pub(super) async fn run(
        app: AppHandle,
        target: crate::remote::ble::VoiceTarget,
        settings: &Settings,
        stop: Arc<AtomicBool>,
        speech_tx: Option<mpsc::Sender<Vec<i16>>>,
    ) -> Result<(), String> {
        let spec = target.profile.atvv.expect("voice_target 保证 ATVV 通道");
        let gain = settings.gain_for(&target.profile_id);
        let _g = target.gatt.lock().await;
        let p = &target.peripheral;
        let (send, audio, status) = discover_atvv(p).await?;
        subscribe_retry(p, &audio, "音频特征").await?;
        subscribe_retry(p, &status, "状态特征").await?;
        let mut stream = p
            .notifications()
            .await
            .map_err(|e| format!("通知流订阅失败：{e}"))?;

        // 能力协商：拿不到 0B 响应就用档案兜底参数（不因此中止会话）。
        let mut caps: Option<atvv::Capabilities> = None;
        let _ = p
            .write(&send, spec.caps_request, WriteType::WithResponse)
            .await;
        let deadline = tokio::time::Instant::now() + CAPS_WAIT;
        while tokio::time::Instant::now() < deadline {
            let left = deadline - tokio::time::Instant::now();
            match tokio::time::timeout(left, stream.next()).await {
                Ok(Some(n)) => {
                    if let Some(c) = atvv::Capabilities::parse(&n.value) {
                        caps = Some(c);
                        break;
                    }
                }
                _ => break,
            }
        }
        let rate = caps.map(|c| c.sample_rate()).unwrap_or(16_000);
        let frame_bytes = caps
            .and_then(|c| (c.frame_bytes > 0).then_some(c.frame_bytes as usize))
            .unwrap_or(spec.frame_bytes as usize);
        // v1.0 起 MIC_OPEN 可省 codec；v0.4 必须带（发错会被 0C 0F 01 拒）。
        let codec = match caps {
            Some(c) if !c.supports_extend() => Some(if rate == 8_000 { 0x0001 } else { 0x0002 }),
            _ => None,
        };

        let mut sink = Sink::open(settings.device.clone(), rate, speech_tx)?;
        p.write(&send, &atvv::mic_open(codec), WriteType::WithResponse)
            .await
            .map_err(|e| format!("开麦失败：{e}（若报权限不足，请删除设备后重新配对）"))?;

        let mut acc = atvv::FrameAccumulator::new(frame_bytes);
        let mut dec = atvv::AdpcmDecoder::new();
        let mut sid = 0u8;
        let mut last_keep = Instant::now();
        let mut last_level = Instant::now();
        // 采集主循环：松手（stop）后进迟到窗。
        loop {
            if let Ok(Some(n)) =
                tokio::time::timeout(Duration::from_millis(50), stream.next()).await
            {
                if n.uuid == audio.uuid {
                    for frame in acc.push(&n.value) {
                        // nibble 序：本仓已登记档案全部高半字节在前（profile.rs 口径）。
                        let pcm = dec.decode(&frame, false);
                        // 页面那条电平曲线的数据源（增益前的原始电平，反映「收到多少声音」）。
                        let lv = atvv::level(&pcm);
                        if last_level.elapsed() >= LEVEL_EMIT {
                            last_level = Instant::now();
                            let _ = app.emit("remote://voice", json!({"level": lv}));
                        }
                        sink.push(&atvv::smooth(&pcm), gain);
                    }
                } else if n.uuid == status.uuid {
                    match atvv::parse_control(&n.value) {
                        Some(atvv::Control::StreamStart { session: s }) => sid = s,
                        Some(atvv::Control::Resync {
                            predictor,
                            step_index,
                        }) => dec.resync(predictor, step_index),
                        _ => {}
                    }
                }
            }
            if stop.load(Ordering::SeqCst) {
                break;
            }
            if last_keep.elapsed() >= KEEPALIVE {
                last_keep = Instant::now();
                let cmd = match caps {
                    Some(c) if c.supports_extend() => atvv::mic_extend(sid),
                    _ => atvv::mic_open(codec),
                };
                let _ = p.write(&send, &cmd, WriteType::WithoutResponse).await;
            }
        }

        // 迟到音频窗：松手后设备还会推 300 ms 内的尾包，这段必须收（源仓坑 5）。
        let late = Instant::now() + LATE_AUDIO;
        while Instant::now() < late {
            let left = late - Instant::now();
            if let Ok(Some(n)) = tokio::time::timeout(left, stream.next()).await {
                if n.uuid == audio.uuid {
                    for frame in acc.push(&n.value) {
                        let pcm = dec.decode(&frame, false);
                        sink.push(&atvv::smooth(&pcm), gain);
                    }
                }
            }
        }
        // 1 代松键不主动 MIC_CLOSE（发了首轮之后不再推流）；2 代必须配对关闭。
        if spec.close_on_stop {
            let _ = p
                .write(&send, &atvv::mic_close(sid), WriteType::WithResponse)
                .await;
        }
        let _ = p.unsubscribe(&audio).await;
        let _ = p.unsubscribe(&status).await;
        // 不足一帧的尾巴也要投递（排空语义，尾音不得静默丢）。
        let tail = acc.take_partial();
        if !tail.is_empty() {
            let pcm = dec.decode(&tail, false);
            sink.push(&atvv::smooth(&pcm), gain);
        }
        sink.wait_drained();
        Ok(())
    }

    /// 在已发现的服务里找齐 ATVV 三特征；找不到就补一次服务发现（持锁，与探针互斥）再试。
    async fn discover_atvv(
        p: &btleplug::platform::Peripheral,
    ) -> Result<(Characteristic, Characteristic, Characteristic), String> {
        if let Some(t) = try_chars(p) {
            return Ok(t);
        }
        p.discover_services()
            .await
            .map_err(|e| format!("服务发现失败：{e}"))?;
        try_chars(p).ok_or_else(|| "遥控器没有 ATVV 特征（请删除设备后重新配对）".to_string())
    }

    fn try_chars(
        p: &btleplug::platform::Peripheral,
    ) -> Option<(Characteristic, Characteristic, Characteristic)> {
        let send = find_char(p, atvv::CH_SEND)?;
        let audio = find_char(p, atvv::CH_AUDIO)?;
        let status = find_char(p, atvv::CH_STATUS)?;
        Some((send, audio, status))
    }

    fn find_char(p: &btleplug::platform::Peripheral, uuid: &str) -> Option<Characteristic> {
        let want = uuid::Uuid::parse_str(uuid).ok()?;
        p.services()
            .into_iter()
            .flat_map(|s| s.characteristics)
            .find(|c| c.uuid == want)
    }

    /// BLE 订阅在连接刚建立时偶发失败（现场实报 Peripheral no longer available），
    /// 失败一次就整场无声。重试一次能救回大部分这类抖动；两次都败才真报错。
    async fn subscribe_retry(
        p: &btleplug::platform::Peripheral,
        ch: &Characteristic,
        what: &str,
    ) -> Result<(), String> {
        match p.subscribe(ch).await {
            Ok(()) => Ok(()),
            Err(first) => {
                tracing::warn!(
                    target: "remote::voice",
                    error = %first, what,
                    "BLE 订阅失败，200ms 后重试一次"
                );
                tokio::time::sleep(Duration::from_millis(200)).await;
                p.subscribe(ch)
                    .await
                    .map_err(|e| format!("订阅{what}失败：{e}"))
            }
        }
    }

    /// 采集到的 PCM 的去向（增益在 push 时统一施加）。
    enum Sink {
        /// 路 1（设备音频）：解码 PCM 直灌系统转写线程，出口不出文本
        /// （文本从识别回调走，与路 1 Mac 麦同一口径）。
        Speech(mpsc::Sender<Vec<i16>>),
        /// 路 2：灌进虚拟声卡，用户输入法当麦克风收流。
        Soundcard(SoundSink),
    }

    impl Sink {
        fn open(
            device: Option<String>,
            rate: u32,
            speech_tx: Option<mpsc::Sender<Vec<i16>>>,
        ) -> Result<Self, String> {
            // 会话由调用方按出口分路：带识别管道 = 路 1，否则 = 路 2 声卡。
            Ok(match speech_tx {
                Some(tx) => Sink::Speech(tx),
                None => Sink::Soundcard(SoundSink::open(device, rate)?),
            })
        }

        fn push(&mut self, pcm: &[i16], gain: u16) {
            let scaled = atvv::apply_gain(pcm, gain);
            match self {
                Sink::Speech(tx) => {
                    let _ = tx.send(scaled);
                }
                Sink::Soundcard(s) => s.push(&scaled),
            }
        }

        fn wait_drained(&mut self) {
            if let Sink::Soundcard(s) = self {
                s.finish();
            }
        }
    }

    /// 路 2：把 PCM 灌进指定输出设备。cpal 的 `Stream` 不是 `Send`，故整条流活在本线程里，
    /// 采集侧只往共享环形缓冲写；松手后排空上限 750 ms 再释放设备。
    struct SoundSink {
        buf: Arc<Mutex<VecDeque<i16>>>,
        src_rate: u32,
        dev_rate: u32,
        stop: Arc<AtomicBool>,
    }

    impl Drop for SoundSink {
        /// 提前退出（开麦失败、没收到音频）也必须停掉播放线程：不设 stop 那个线程
        /// 就永远守着缓冲，线程泄漏且输出设备一直被占着。
        fn drop(&mut self) {
            self.stop.store(true, Ordering::SeqCst);
        }
    }

    impl SoundSink {
        fn open(name: Option<String>, src_rate: u32) -> Result<Self, String> {
            let buf = Arc::new(Mutex::new(VecDeque::new()));
            let stop = Arc::new(AtomicBool::new(false));
            let (tx, rx) = mpsc::channel::<Result<u32, String>>();
            let (buf2, stop2) = (Arc::clone(&buf), Arc::clone(&stop));
            // name 要 move 进播放线程，超时分支还要用它报「哪个设备卡住」，先留一份。
            let name_for_err = name.clone();
            std::thread::spawn(move || {
                // run_soundcard 播起来就立刻把设备采样率回传，再守着 stop 直到收尾。
                // 失败必须把原因回传：否则调用方只能报「打开超时」，把「没装虚拟声卡」
                // 这条可执行出路洗成一句看不懂的话。
                if let Err(e) = run_soundcard(name.as_deref(), &buf2, &stop2, &tx) {
                    let _ = tx.send(Err(e));
                }
            });
            let dev_rate = rx
                .recv_timeout(Duration::from_secs(3))
                .map_err(|_| {
                    // 3 秒内播放线程没回传，多半是建流那步的 CoreAudio mach_msg 挂死
                    //（源仓 2026-12-09 实锤）。报准确原因 + 可执行出路。
                    format!(
                        "输出设备 {} 打开卡住（CoreAudio 建流无响应，多为虚拟声卡驱动状态坏）：\
                         先重启音频服务（终端跑 sudo killall coreaudiod），或改用「系统转写」路绕开虚拟声卡",
                        name_for_err.as_deref().unwrap_or("默认输出设备")
                    )
                })??;
            Ok(Self {
                buf,
                src_rate,
                dev_rate,
                stop,
            })
        }

        fn push(&mut self, pcm: &[i16]) {
            let resampled = atvv::resample(pcm, self.src_rate, self.dev_rate);
            if let Ok(mut b) = self.buf.lock() {
                let keep = RING_FRAMES.saturating_sub(resampled.len());
                while b.len() > keep {
                    b.pop_front();
                }
                b.extend(resampled);
            }
        }

        /// 松手收尾：置停 → 等排空（上限 DRAIN）→ 工作线程随后 drop 流释放设备。
        fn finish(&mut self) {
            self.stop.store(true, Ordering::SeqCst);
            let deadline = Instant::now() + DRAIN;
            while Instant::now() < deadline {
                let empty = self.buf.lock().map(|b| b.is_empty()).unwrap_or(true);
                if empty {
                    break;
                }
                std::thread::sleep(Duration::from_millis(10));
            }
        }
    }

    /// cpal 0.18 把设备名挪进了 `description()`。
    fn device_name(d: &cpal::Device) -> Option<String> {
        d.description().ok().map(|d| d.name().to_string())
    }

    fn run_soundcard(
        name: Option<&str>,
        buf: &Arc<Mutex<VecDeque<i16>>>,
        stop: &Arc<AtomicBool>,
        tx: &mpsc::Sender<Result<u32, String>>,
    ) -> Result<(), String> {
        let host = cpal::default_host();
        let device = match name {
            Some(n) => host
                .output_devices()
                .map_err(|e| e.to_string())?
                .find(|d| device_name(d).as_deref() == Some(n)),
            None => host.default_output_device(),
        }
        .ok_or(
            "没找到输出设备：路 2 需要一个虚拟声卡（BlackHole 2ch 等），请先安装并在设置里选择",
        )?;
        let cfg = device.default_output_config().map_err(|e| e.to_string())?;
        let rate = cfg.sample_rate();
        let channels = cfg.channels().max(1);
        let stream_cfg = cpal::StreamConfig {
            channels,
            ..cfg.config()
        };
        let err = |e: cpal::Error| {
            tracing::warn!(target: "remote::voice", error = %e, "声卡流错误");
        };
        let cb_buf = Arc::clone(buf);
        let stream = match cfg.sample_format() {
            cpal::SampleFormat::F32 => device
                .build_output_stream(
                    stream_cfg,
                    move |data: &mut [f32], _| fill(data, &cb_buf, channels),
                    err,
                    None,
                )
                .map_err(|e| format!("输出流创建失败：{e}"))?,
            cpal::SampleFormat::I16 => device
                .build_output_stream(
                    stream_cfg,
                    move |data: &mut [i16], _| fill(data, &cb_buf, channels),
                    err,
                    None,
                )
                .map_err(|e| format!("输出流创建失败：{e}"))?,
            other => return Err(format!("输出设备采样格式不支持：{other:?}")),
        };
        stream.play().map_err(|e| format!("输出流启动失败：{e}"))?;
        let _ = tx.send(Ok(rate));
        while !stop.load(Ordering::SeqCst) {
            std::thread::sleep(Duration::from_millis(10));
        }
        // 尾音排空后再释放设备（正常松手不等满上限，缓冲空即走）。
        let deadline = Instant::now() + DRAIN;
        while Instant::now() < deadline {
            if buf.lock().map(|b| b.is_empty()).unwrap_or(true) {
                break;
            }
            std::thread::sleep(Duration::from_millis(10));
        }
        drop(stream);
        Ok(())
    }

    /// 环形缓冲 → 交织声道（单声道源复制到每个声道）。回调里不许阻塞，锁忙就丢这一帧。
    fn fill<T>(data: &mut [T], buf: &Arc<Mutex<VecDeque<i16>>>, channels: u16)
    where
        T: cpal::Sample + cpal::FromSample<i16>,
    {
        let Ok(mut b) = buf.try_lock() else {
            return;
        };
        for frame in data.chunks_mut(channels.max(1) as usize) {
            let s = b.pop_front().unwrap_or(0);
            for cell in frame {
                *cell = T::from_sample(s);
            }
        }
    }

    /// 输出设备清单（页面选择器）：名字 + 是否默认。
    pub(super) fn device_list() -> serde_json::Value {
        let host = cpal::default_host();
        let default = host
            .default_output_device()
            .and_then(|d| device_name(&d))
            .unwrap_or_default();
        let list: Vec<String> = host
            .output_devices()
            .map(|ds| ds.filter_map(|d| device_name(&d)).collect())
            .unwrap_or_default();
        json!({ "devices": list, "default": default })
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// 旧档兼容：S12 时代的 voice.json 只有 route，新字段必须全部走缺省。
    #[test]
    fn old_voice_json_loads_with_defaults() {
        let s: Settings = serde_json::from_str(r#"{"route":"system"}"#).unwrap();
        assert_eq!(s.route, Route::System);
        assert_eq!(s.gain, 100);
        assert!(s.device.is_none() && s.ime_source.is_none());
        assert!(s.gain_by_profile.is_empty());
    }

    #[test]
    fn route_round_trips_snake_case() {
        let s = Settings {
            route: Route::Soundcard,
            device: Some("BlackHole 2ch".into()),
            gain: 250,
            gain_by_profile: HashMap::from([("xiaomi_gen1".to_string(), 1000u16)]),
            ime_source: Some("com.tencent.inputmethod.wetype".into()),
        };
        let raw = serde_json::to_string(&s).unwrap();
        assert!(raw.contains("\"soundcard\""), "出口必须 snake_case：{raw}");
        assert_eq!(serde_json::from_str::<Settings>(&raw).unwrap(), s);
    }

    /// 增益按档案：1 代缺省 1000%（真机灵敏度低），2 代缺省全局值；单独调过用单独值。
    #[test]
    fn gain_for_per_profile() {
        let s = Settings {
            gain: 100,
            gain_by_profile: HashMap::from([("xiaomi_rc00x".to_string(), 300u16)]),
            ..Default::default()
        };
        assert_eq!(s.gain_for("xiaomi_gen1"), 1000, "1 代缺省顶格灵敏度");
        assert_eq!(s.gain_for("xiaomi_rc00x"), 300, "单独调过的用单独值");
        assert_eq!(s.gain_for("other"), 100, "没登记的档案用全局兜底");
    }

    /// 语音键改写规则：只有「路 2 且配了输入法」才改写为硬件 Fn。
    #[test]
    fn voice_key_to_fn_rule() {
        let mut s = Settings::default();
        assert!(!voice_key_to_fn(&s), "路 1 不改写");
        s.route = Route::Soundcard;
        assert!(!voice_key_to_fn(&s), "路 2 没配输入法不改写");
        s.ime_source = Some("com.tencent.inputmethod.wetype".into());
        assert!(voice_key_to_fn(&s), "路 2 + 输入法 → 硬件 Fn");
        s.ime_source = Some(String::new());
        assert!(!voice_key_to_fn(&s), "空输入法 id 不算配了");
    }
}
