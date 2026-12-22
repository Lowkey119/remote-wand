//! 非 macOS 占位（拍板④：先做 macOS）：BLE 通道未落地，命令门面照常注册、直报平台不支持。
//! 形状与 [`super::macos`] 一致，前端整块降级不用改调用。

use super::{BleInfo, RemoteDevice};
use tauri::AppHandle;

pub const EVENT_BLE: &str = "remote://ble";

#[derive(Default)]
pub struct BleSession;

impl BleSession {
    pub fn new() -> Self {
        Self
    }

    pub async fn scan(&self) -> Result<Vec<RemoteDevice>, String> {
        Err("该平台 BLE 通道尚未落地（先做 macOS）".into())
    }

    pub async fn connect(&self, _id: &str) -> Result<RemoteDevice, String> {
        Err("该平台 BLE 通道尚未落地（先做 macOS）".into())
    }

    pub async fn disconnect(&self, _id: &str) -> Result<(), String> {
        Err("该平台 BLE 通道尚未落地（先做 macOS）".into())
    }

    pub async fn probe_telemetry(&self) {}

    pub fn info(&self) -> BleInfo {
        BleInfo::default()
    }
}

pub fn start_poll(_app: &AppHandle) {}
