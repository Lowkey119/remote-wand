//! remote-wand 后端入口。
//!
//! 脚手架阶段只有一条 ping 命令验证 IPC 通路；遥控器模块（蓝牙、注入、
//! 映射、深灶）按 docs/plans/2026-12-03-遥控器驱动产品计划.md 的切片逐步进。

#[tauri::command]
fn ping() -> String {
    "pong".into()
}

#[cfg_attr(mobile, tauri::mobile_entry_point)]
pub fn run() {
    tauri::Builder::default()
        .invoke_handler(tauri::generate_handler![ping])
        .run(tauri::generate_context!())
        .expect("error while running remote-wand");
}
