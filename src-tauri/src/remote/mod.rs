//! 遥控器模块（计划 §三 必做 1/2）：设备档案 → HID 按键通道 → 事件分发。
//!
//! 分层：`profile` 认设备与键表，`keys` 解报告与边沿，`hid` 是唯一的 I/O 线程，
//! `mapping` 判手势、`actions` 落地动作、`inject` 是系统注入保底、`axfocus` 走无障碍聚焦，
//! `herdr` 是第一家小灶（走它自己的 socket API）。语音按后续切片进本目录，不开第二套 I/O。
//! `ble` 是 BLE 身份与遥测（S24：型号/电量/绑定；按键主路仍在 `hid`，不开第二套输入通道）。

pub mod actions;
pub mod appfocus;
#[cfg(target_os = "macos")]
pub mod applist;
#[cfg(not(target_os = "macos"))]
#[path = "applist_stub.rs"]
pub mod applist;
pub mod atvv;
pub mod axfocus;
pub mod ble;
pub mod cli;
pub mod front;
pub mod herdr;
pub mod hid;
pub mod hotkeys;
#[cfg(target_os = "macos")]
pub mod ime;
#[cfg(not(target_os = "macos"))]
#[path = "ime_stub.rs"]
pub mod ime;
pub mod inject;
pub mod keys;
pub mod macros;
pub mod mapping;
pub mod mode;
pub mod orca;
pub mod perms;
pub mod powermap;
pub mod presets;
pub mod profile;
pub mod prompt;
pub mod quickpanel;
#[cfg(target_os = "macos")]
pub mod speech;
#[cfg(not(target_os = "macos"))]
#[path = "speech_stub.rs"]
pub mod speech;
pub mod voice;

pub use hid::{FrontTable, RemoteState, RemoteStatus};
