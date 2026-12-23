//! macOS BLE 会话（S24）：CoreBluetooth 扫描/连接/DIS 型号/绑定持久化/电量轮询。
//!
//! 口径对齐 llm-switch `identity.rs` + `battery.rs`（只读参考，不复制代码）：
//! - 遥控器连着主机时**不再广播**，扫描永远看不见它——已连设备走
//!   `retrieve_peripherals` 按电池服务过滤拿（GATT 与 HID 共享链路）；
//! - 电量 0x2A19 是 uint8 百分比，>100 是坏值，宁缺毋滥；60s 轮询而非订阅通知
//!   （各家 notify 实现参差，小米未证实支持；电量变化以小时计）；
//! - GATT 互斥**每台一把锁**：同一 CBPeripheral 上并发 discover/read 互踩回调
//!   （llm-switch v0.2.90 真机复现过，一台探针把另一台的 connect 整个卡住）；
//! - 对已连接外设重复 connect 的回调行为不可靠（可能挂死或假失败），先查 is_connected。

use std::{
    collections::{BTreeMap, HashMap},
    sync::{Arc, Mutex},
    time::Duration,
};

use serde::{Deserialize, Serialize};
use tauri::{AppHandle, Emitter, Manager};

use super::{BleInfo, RemoteDevice};
use crate::remote::{
    mapping,
    profile::{
        self, DeviceProfile, ModelSource, BATTERY_LEVEL, BATTERY_MAX, BATTERY_SERVICE, DIS_MODEL,
        DIS_SERVICE,
    },
};

/// 绑定持久化文件（配置目录）：重启后按 id 续接，型号只是展示缓存。
const BIND_FILE: &str = "ble-bind.json";
/// 每轮遥测推送的事件名（页面订阅刷新电量/型号）。
pub const EVENT_BLE: &str = "remote://ble";
/// 轮询节奏对齐 llm-switch battery.rs：首轮延迟等适配器上电稳定，60s 一轮。
const FIRST_DELAY: Duration = Duration::from_secs(5);
const POLL: Duration = Duration::from_secs(60);
/// 短扫描给广播的时间（llm-switch 口径 2.5s）。
const SCAN_WAIT: Duration = Duration::from_millis(2500);

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
struct Bind {
    profile: String,
    id: String,
    model: Option<String>,
}

/// 每台最近一轮遥测：整表替换，本轮没探到的台如实消失（不留旧值谎报还连着）。
#[derive(Clone, Debug, Default)]
struct Telemetry {
    battery: Option<u8>,
    model: Option<String>,
}

#[derive(Default)]
pub struct BleSession {
    adapter: Mutex<Option<btleplug::platform::Adapter>>,
    candidates: Mutex<Vec<RemoteDevice>>,
    telemetry: Mutex<BTreeMap<String, Telemetry>>,
    /// 每台外设一把 GATT 锁（首次用到时建，只增不删——设备数是个位数，不值得回收）。
    gatts: Mutex<HashMap<String, Arc<tokio::sync::Mutex<()>>>>,
}

/// 语音会话目标不可用的两类原因（S25b）：调用方据此决定回落还是报错。
pub enum TargetErr {
    /// 未绑定、或绑定档案没有 ATVV 通道 → 调用方可回落 Mac 本机麦。
    NoChannel,
    /// 绑定了但当前不可用（未连接/不在清单/档案缺失）→ 原样报因，不静默回落。
    Unavailable(String),
}

/// 语音会话目标：绑定外设 + 带 ATVV 通道的档案 + 该台 GATT 锁。
///
/// 锁由会话全程持有：语音会话与遥测探针在同一 CBPeripheral 上并发 GATT 操作
/// 会互踩回调（S24 纪律，llm-switch v0.2.90 真机复现过）。
pub struct VoiceTarget {
    pub peripheral: btleplug::platform::Peripheral,
    /// 档案（含 ATVV 参数）。
    pub profile: &'static DeviceProfile,
    /// 档案 id（增益按设备单独查 gain_by_profile 用）。
    pub profile_id: String,
    /// 该台 GATT 锁（会话全程持有）。
    pub gatt: Arc<tokio::sync::Mutex<()>>,
}

/// 绑定持久化文件（配置目录）：重启后按 id 续接，型号只是展示缓存。
fn bind_path() -> Option<std::path::PathBuf> {
    mapping::dir().map(|d| d.join(BIND_FILE))
}

fn read_bind() -> Option<Bind> {
    serde_json::from_str(&std::fs::read_to_string(bind_path()?).ok()?).ok()
}

fn write_bind(b: &Bind) {
    let Some(path) = bind_path() else { return };
    if let Ok(raw) = serde_json::to_string_pretty(b) {
        if let Err(e) = mapping::atomic_write(&path, &raw) {
            tracing::warn!(target: "remote::ble", "绑定落盘失败：{e}");
        }
    }
}

fn clear_bind(id: &str) {
    if read_bind().is_some_and(|b| b.id == id) {
        if let Some(path) = bind_path() {
            let _ = std::fs::remove_file(path);
        }
    }
}

impl BleSession {
    pub fn new() -> Self {
        Self::default()
    }

    fn gatt_for(&self, id: &str) -> Arc<tokio::sync::Mutex<()>> {
        self.gatts
            .lock()
            .expect("ble gatts poisoned")
            .entry(id.to_string())
            .or_insert_with(|| Arc::new(tokio::sync::Mutex::new(())))
            .clone()
    }

    async fn adapter(&self) -> Result<btleplug::platform::Adapter, String> {
        if let Some(a) = self.adapter.lock().expect("ble adapter poisoned").clone() {
            return Ok(a);
        }
        use btleplug::api::Manager as _;
        let manager = btleplug::platform::Manager::new()
            .await
            .map_err(|e| format!("蓝牙管理器不可用：{e}"))?;
        let adapters = manager
            .adapters()
            .await
            .map_err(|e| format!("蓝牙适配器枚举失败：{e}"))?;
        let a = adapters
            .into_iter()
            .next()
            .ok_or_else(|| "没有可用的蓝牙适配器".to_string())?;
        *self.adapter.lock().expect("ble adapter poisoned") = Some(a.clone());
        Ok(a)
    }

    /// 短扫描一轮：start_scan → 等首条发现事件或超时 → stop_scan，按档案广播名白名单筛候选。
    ///
    /// shortcut: 服务过滤留空——llm-switch 按档案声明的 ATVV 服务收窄，本仓档案还没声明
    /// 服务 UUID（S25 补语音通道时再定），空过滤 + 名字白名单等效且不猜。
    pub async fn scan(&self) -> Result<Vec<RemoteDevice>, String> {
        use btleplug::api::{Central, CentralEvent, Peripheral as _, ScanFilter};
        use futures_util::StreamExt;
        let adapter = self.adapter().await?;
        adapter
            .start_scan(ScanFilter { services: vec![] })
            .await
            // 扫描失败不致命但要说破：macOS 蓝牙未授权时 CoreBluetooth 静默无回调。
            .map_err(|e| format!("扫描启动失败（检查系统蓝牙授权）：{e}"))?;
        // 给广播一点时间；事件流只用来等「扫到了」，设备清单从 peripherals() 拿。
        let mut events = adapter
            .events()
            .await
            .map_err(|e| format!("事件流订阅失败：{e}"))?;
        let deadline = tokio::time::Instant::now() + SCAN_WAIT;
        loop {
            match tokio::time::timeout_at(deadline, events.next()).await {
                Ok(Some(CentralEvent::DeviceDiscovered(_))) | Ok(None) | Err(_) => break,
                Ok(_) => continue,
            }
        }
        let _ = adapter.stop_scan().await;
        let mut found = Vec::new();
        for p in adapter
            .peripherals()
            .await
            .map_err(|e| format!("外设清单读取失败：{e}"))?
        {
            let Some(props) = p
                .properties()
                .await
                .map_err(|e| format!("外设属性读取失败：{e}"))?
            else {
                continue;
            };
            let name = props.advertisement_name.or(props.local_name);
            let Some(hit) = profile::by_name(name.as_deref()) else {
                continue;
            };
            found.push(RemoteDevice {
                id: p.id().to_string(),
                name,
                // 型号要连接后才读得到，扫描阶段一律 None 不编。
                model: None,
                connected: p.is_connected().await.unwrap_or(false),
                profile: Some(hit.id.to_string()),
                supported: hit.supported(),
            });
        }
        *self.candidates.lock().expect("ble candidates poisoned") = found.clone();
        Ok(found)
    }

    /// 连接 + 按档案声明的判定源读型号 + 落绑定。
    pub async fn connect(&self, id: &str) -> Result<RemoteDevice, String> {
        use btleplug::api::{Central, Peripheral as _};
        let adapter = self.adapter().await?;
        let target = adapter
            .peripherals()
            .await
            .map_err(|e| e.to_string())?
            .into_iter()
            .find(|p| p.id().to_string() == id)
            .ok_or_else(|| "外设不在扫描结果里，先扫描".to_string())?;
        // 档案从候选里取（扫描时已按广播名归属）；不在候选就落小米 2 代档案兜底。
        let prof = self
            .candidates
            .lock()
            .expect("ble candidates poisoned")
            .iter()
            .find(|c| c.id == id)
            .and_then(|c| c.profile.as_deref())
            .and_then(profile::by_id)
            .or_else(|| profile::PROFILES.first().copied())
            .ok_or_else(|| "档案表为空".to_string())?;
        // 与同台北极探针互斥：同一 CBPeripheral 上并发 discover/read 会互踩回调。
        let gatt = self.gatt_for(id);
        let _g = gatt.lock().await;
        // 系统已连（HID 链路在）就不再重复 connect：对已连接外设重复 connect
        // 的 CoreBluetooth 回调行为不可靠，可能挂死或假失败。
        if !target.is_connected().await.unwrap_or(false) {
            target
                .connect()
                .await
                .map_err(|e| format!("连接失败：{e}"))?;
        }
        target
            .discover_services()
            .await
            .map_err(|e| format!("服务发现失败：{e}"))?;
        let model = Self::read_model(&target, prof).await;
        let name = target
            .properties()
            .await
            .ok()
            .flatten()
            .and_then(|p| p.advertisement_name.or(p.local_name));
        tracing::info!(
            target: "remote::ble",
            profile = prof.id,
            model = model.as_deref().unwrap_or("—"),
            "连接完成，绑定已持久化"
        );
        write_bind(&Bind {
            profile: prof.id.to_string(),
            id: id.to_string(),
            model: model.clone(),
        });
        // 型号立即入遥测仓让页面马上看到；电量交给下一轮轮询（连接当轮不重复读）。
        self.telemetry
            .lock()
            .expect("ble telemetry poisoned")
            .insert(
                id.to_string(),
                Telemetry {
                    battery: None,
                    model: model.clone(),
                },
            );
        Ok(RemoteDevice {
            id: id.to_string(),
            name,
            model,
            connected: true,
            profile: Some(prof.id.to_string()),
            supported: prof.supported(),
        })
    }

    /// 断开：语义是「遥控器离开本机」——会话 GATT 与系统级链路都断，
    /// 绑定与遥测随即清空，状态立刻落回，不等下一轮探针（60s）滞后说谎。
    pub async fn disconnect(&self, id: &str) -> Result<(), String> {
        use btleplug::api::{Central, Peripheral as _};
        let adapter = self.adapter().await?;
        if let Ok(ps) = adapter.peripherals().await {
            if let Some(p) = ps.into_iter().find(|p| p.id().to_string() == id) {
                if p.is_connected().await.unwrap_or(false) {
                    p.disconnect().await.map_err(|e| format!("断开失败：{e}"))?;
                }
            }
        }
        clear_bind(id);
        self.telemetry
            .lock()
            .expect("ble telemetry poisoned")
            .remove(id);
        Ok(())
    }

    /// 语音会话目标：绑定设备 + 带 ATVV 通道的档案 + 该台 GATT 锁。
    ///
    /// 不在这里做服务发现：发现也是 GATT 操作，交给会话持锁后做（与探针互斥）。
    pub async fn voice_target(&self) -> Result<VoiceTarget, TargetErr> {
        use btleplug::api::{Central, Peripheral as _};
        let bind = read_bind().ok_or(TargetErr::NoChannel)?;
        let prof = profile::by_id(&bind.profile).ok_or_else(|| {
            TargetErr::Unavailable(format!("绑定档案 {} 不在档案表里", bind.profile))
        })?;
        if prof.atvv.is_none() {
            return Err(TargetErr::NoChannel);
        }
        let adapter = self.adapter().await.map_err(TargetErr::Unavailable)?;
        let p = adapter
            .peripherals()
            .await
            .map_err(|e| TargetErr::Unavailable(e.to_string()))?
            .into_iter()
            .find(|p| p.id().to_string() == bind.id)
            .ok_or_else(|| {
                TargetErr::Unavailable("绑定的外设不在系统清单里，重新扫描".to_string())
            })?;
        if !p.is_connected().await.unwrap_or(false) {
            return Err(TargetErr::Unavailable(
                "遥控器未连接，先在设备页连接".into(),
            ));
        }
        Ok(VoiceTarget {
            peripheral: p,
            profile: prof,
            profile_id: prof.id.to_string(),
            gatt: self.gatt_for(&bind.id),
        })
    }

    /// 探一轮遥测：已连白名单设备各读电量（0x180F/0x2A19）+ DIS 型号（0x180A/0x2A24）。
    pub async fn probe_telemetry(&self) {
        use btleplug::api::{bleuuid::uuid_from_u16, Central, Peripheral as _};
        let Ok(adapter) = self.adapter().await else {
            return;
        };
        // 连着主机时不再广播、扫描看不见：按电池服务过滤 retrieve 系统已连外设。
        let Ok(ps) = adapter
            .retrieve_peripherals(btleplug::api::RetrievePeripheralsOptions {
                identifiers: None,
                services: Some(vec![uuid_from_u16(BATTERY_SERVICE)]),
            })
            .await
        else {
            return;
        };
        let mut next: BTreeMap<String, Telemetry> = BTreeMap::new();
        for p in ps {
            let name = p
                .properties()
                .await
                .ok()
                .flatten()
                .and_then(|pr| pr.advertisement_name.or(pr.local_name));
            // 只认白名单广播名——鼠标/键盘的电池不串给遥控器。
            let Some(prof) = profile::by_name(name.as_deref()) else {
                continue;
            };
            if !p.is_connected().await.unwrap_or(false) {
                continue;
            }
            let id = p.id().to_string();
            // 锁先绑到变量再 await：临时 Arc 上直接 lock 会被借走后立刻析构（E0716）。
            let gatt = self.gatt_for(&id);
            let _g = gatt.lock().await;
            let _ = p.discover_services().await;
            let battery = Self::read_char(&p, BATTERY_SERVICE, BATTERY_LEVEL)
                .await
                .and_then(|v| v.first().copied())
                // >100 是坏值，宁缺毋滥。
                .filter(|b| *b <= BATTERY_MAX);
            let model = Self::read_model(&p, prof).await;
            next.insert(id, Telemetry { battery, model });
        }
        *self.telemetry.lock().expect("ble telemetry poisoned") = next;
    }

    /// 读一个标准 16-bit UUID 特征（服务 + 特征都精确匹配；失败 = None 不编）。
    async fn read_char(
        p: &btleplug::platform::Peripheral,
        service: u16,
        characteristic: u16,
    ) -> Option<Vec<u8>> {
        use btleplug::api::{bleuuid::uuid_from_u16, Peripheral as _};
        let suuid = uuid_from_u16(service);
        let cuuid = uuid_from_u16(characteristic);
        let ch = p
            .services()
            .into_iter()
            .find(|s| s.uuid == suuid)?
            .characteristics
            .into_iter()
            .find(|c| c.uuid == cuuid)?;
        p.read(&ch).await.ok()
    }

    /// 按档案声明的判定源读型号；没声明或读不到都返回 None（型号未知 ≠ 某个具体型号）。
    async fn read_model(
        p: &btleplug::platform::Peripheral,
        prof: &DeviceProfile,
    ) -> Option<String> {
        if prof.model_source != Some(ModelSource::Dis2A24) {
            return None;
        }
        let bytes = Self::read_char(p, DIS_SERVICE, DIS_MODEL).await?;
        let s: String = bytes.iter().map(|b| *b as char).collect();
        let s = s.trim().to_string();
        (!s.is_empty()).then_some(s)
    }

    /// 页面聚合读数：绑定 + 候选 + 电量。绑定设备的名字只在候选表里有（不落盘不编）。
    pub fn info(&self) -> BleInfo {
        let tel = self.telemetry.lock().expect("ble telemetry poisoned");
        let cands = self.candidates.lock().expect("ble candidates poisoned");
        let bound = read_bind().and_then(|b| {
            let prof = profile::by_id(&b.profile)?;
            let t = tel.get(&b.id);
            Some(RemoteDevice {
                id: b.id.clone(),
                name: cands
                    .iter()
                    .find(|c| c.id == b.id)
                    .and_then(|c| c.name.clone()),
                model: t.and_then(|x| x.model.clone()).or_else(|| b.model.clone()),
                // 本轮探针没探到 = 不连着，如实落回。
                connected: t.is_some(),
                profile: Some(prof.id.to_string()),
                supported: prof.supported(),
            })
        });
        let battery = bound
            .as_ref()
            .and_then(|d| tel.get(&d.id).and_then(|t| t.battery));
        BleInfo {
            bound,
            candidates: cands.clone(),
            battery,
        }
    }
}

/// 电量轮询（对齐 llm-switch battery.rs 节奏）：首轮延迟 5s，之后 60s 一轮；
/// 每轮探完推 `remote://ble`，页面订阅刷新，不靠手动重读。
pub fn start_poll(app: &AppHandle) {
    // State 守卫的借用不跨 spawn：先把 Arc 克隆出来，闭包只拿所有权。
    let Some(session) = app
        .try_state::<Arc<BleSession>>()
        .map(|s| s.inner().clone())
    else {
        return;
    };
    let app = app.clone();
    tauri::async_runtime::spawn(async move {
        tokio::time::sleep(FIRST_DELAY).await;
        loop {
            session.probe_telemetry().await;
            let _ = app.emit(EVENT_BLE, session.info());
            tokio::time::sleep(POLL).await;
        }
    });
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn bind_record_round_trips() {
        let b = Bind {
            profile: "xiaomi_rc00x".into(),
            id: "peripheral-uuid-1".into(),
            model: Some("RC003".into()),
        };
        let raw = serde_json::to_string(&b).unwrap();
        assert_eq!(serde_json::from_str::<Bind>(&raw).unwrap(), b);
        // 型号读不到也落得下（None 不编，绑定不因此失败）。
        let bare = Bind {
            profile: "xiaomi_gen1".into(),
            id: "u2".into(),
            model: None,
        };
        let raw = serde_json::to_string(&bare).unwrap();
        assert_eq!(serde_json::from_str::<Bind>(&raw).unwrap(), bare);
    }

    #[test]
    fn battery_filter_rejects_bad_values() {
        // 与 probe_telemetry 同款过滤（Option<u8> 上 filter）：>100 的 uint8 是坏值。
        assert!(Some(94u8).filter(|b| *b <= BATTERY_MAX).is_some());
        assert!(Some(200u8).filter(|b| *b <= BATTERY_MAX).is_none());
    }
}
