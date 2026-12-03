//! remote-wand 后端入口。
//!
//! 常驻的遥控器通道在 `setup` 里起一条扫描线程，页面通过 `remote_status` 读状态、
//! 订阅 `remote://*` 事件。其余能力（注入、映射、深灶、语音）按 docs/plans 的切片逐步进。

pub mod remote;

use remote::{RemoteState, RemoteStatus};
use tauri::Manager;

#[tauri::command]
fn ping() -> String {
    "pong".into()
}

/// 通道状态（连接管理页的初始值；后续变化走 `remote://status` 事件）。
#[tauri::command]
fn remote_status(state: tauri::State<'_, RemoteState>) -> RemoteStatus {
    state.get()
}

#[cfg_attr(mobile, tauri::mobile_entry_point)]
pub fn run() {
    tracing_subscriber::fmt()
        .with_env_filter(
            tracing_subscriber::EnvFilter::try_from_default_env()
                .unwrap_or_else(|_| "remote=info".into()),
        )
        .with_target(true)
        .init();

    tauri::Builder::default()
        .manage(RemoteState::default())
        .invoke_handler(tauri::generate_handler![ping, remote_status])
        .setup(|app| {
            let handle = app.handle().clone();
            let state: RemoteState = (*handle.state::<RemoteState>()).clone();
            remote::hid::spawn(handle, state);
            Ok(())
        })
        .run(tauri::generate_context!())
        .expect("error while running remote-wand");
}
