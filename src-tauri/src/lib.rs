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

/// 当前前台 App 与生效的映射表（页面初始值；后续变化走 `remote://front` 事件）。
#[tauri::command]
fn remote_front(state: tauri::State<'_, RemoteState>) -> remote::FrontTable {
    state.front_table()
}

/// 授权体检（页面「一键检测」直读；缺项引导由 [`remote_perm_open`] 开对应面板）。
#[tauri::command]
fn remote_perms() -> Vec<remote::perms::Perm> {
    remote::perms::check()
}

#[tauri::command]
fn remote_perm_open(id: &str) -> Result<(), String> {
    remote::perms::open_settings(id)
}

/// 映射表原文 + 落盘位置（页面编辑器直读）。
#[tauri::command]
fn remote_mapping() -> remote::mapping::MappingFile {
    remote::mapping::read_file()
}

/// 保存映射表：先校验再落盘，成功后热加载到运行中的通道。
#[tauri::command]
fn remote_mapping_save(raw: String, state: tauri::State<'_, RemoteState>) -> Result<usize, String> {
    let map = remote::mapping::save_file(&raw)?;
    let n = map.len();
    (*state.inner()).set_map(map);
    Ok(n)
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

    // 权限缺了不会报错、只会静默失灵，所以启动就先读一遍并在日志里说破。
    for label in remote::perms::missing() {
        tracing::warn!(target: "remote::perms", "未授权：{label}（相关功能会静默失灵）");
    }

    tauri::Builder::default()
        .manage(RemoteState::startup())
        .invoke_handler(tauri::generate_handler![
            ping,
            remote_status,
            remote_perms,
            remote_perm_open,
            remote_mapping,
            remote_mapping_save,
            remote_front,
        ])
        .setup(|app| {
            let handle = app.handle().clone();
            let state: RemoteState = (*handle.state::<RemoteState>()).clone();
            remote::hid::spawn(handle.clone(), state.clone());
            // 前台一换就换表（计划必做 2）：先读一次当前前台，别让页面开局空白。
            state.apply_front(remote::front::frontmost(), Some(&handle));
            remote::front::watch(move |front| state.apply_front(front, Some(&handle)));
            Ok(())
        })
        .run(tauri::generate_context!())
        .expect("error while running remote-wand");
}
