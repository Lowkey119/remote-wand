//! BLE 身份与遥测（S24，Q7=C 全量对齐 llm-switch）：扫描 → 连接 → DIS 型号 → 绑定持久化 → 电量轮询。
//!
//! 按键主路仍是 hidapi（S2/S17 不动）；BLE 只补型号/电量，ATVV 语音通道随 S25 在这条会话上叠。
//! 形状对齐 llm-switch `identity.rs`/`battery.rs`（只读参考，不复制代码）：
//! 字段缺失一律 None 不编、电量 >100 是坏值宁缺毋滥、绑定串按 id 续接。

use serde::Serialize;

/// 一台候选/已绑遥控器的对外形状（前端只读；字段缺失一律 None，不编）。
#[derive(Clone, Debug, PartialEq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct RemoteDevice {
    /// CoreBluetooth 外设 id（UUID 串）：跨重启稳定，续接就认它。
    pub id: String,
    /// 广播名（连接前筛选依据）。
    pub name: Option<String>,
    /// 型号（档案声明 DIS `0x2A24` 判定源才有）；未连接/读不到 = None。
    pub model: Option<String>,
    /// 是否已连接（遥测本轮探到 = 连着；探不到如实消失，不留旧值谎报）。
    pub connected: bool,
    /// 命中的设备档案 id；未识别 = None。
    pub profile: Option<String>,
    /// 该档案在本仓是否落地可用；false = 页面显示「未验证」。
    pub supported: bool,
}

/// 页面聚合读数：绑定设备 + 最近一轮候选 + 绑定设备电量。
#[derive(Clone, Debug, Default, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct BleInfo {
    pub bound: Option<RemoteDevice>,
    pub candidates: Vec<RemoteDevice>,
    /// 绑定设备电量 0-100；未连接/读不到 = None（不造假数字）。
    pub battery: Option<u8>,
}

#[cfg(target_os = "macos")]
pub use macos::{start_poll, BleSession, TargetErr, VoiceTarget, EVENT_BLE};
#[cfg(not(target_os = "macos"))]
pub use stub::{start_poll, BleSession, EVENT_BLE};

#[cfg(target_os = "macos")]
mod macos;
#[cfg(not(target_os = "macos"))]
mod stub;
