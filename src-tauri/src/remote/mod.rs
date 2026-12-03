//! 遥控器模块（计划 §三 必做 1/2）：设备档案 → HID 按键通道 → 事件分发。
//!
//! 分层：`profile` 认设备与键表，`keys` 解报告与边沿，`hid` 是唯一的 I/O 线程。
//! 注入、映射表、深灶、语音按后续切片进本目录，不开第二套 I/O。

pub mod hid;
pub mod inject;
pub mod keys;
pub mod profile;

pub use hid::{RemoteState, RemoteStatus};
