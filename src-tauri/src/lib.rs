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

/// 映射表原文 + 落盘位置（页面编辑器直读）。`bundle` 给了就读那张前台专属表，不给读默认表。
#[tauri::command]
fn remote_mapping(bundle: Option<String>) -> Result<remote::mapping::MappingFile, String> {
    Ok(match bundle.as_deref() {
        None => remote::mapping::read_file(),
        Some(b) => remote::mapping::read_at(table_path(b)?),
    })
}

/// 保存映射表：先校验再落盘，成功后热加载到运行中的通道。
/// `bundle` 给了就写那张前台专属表（按当前前台重算生效表），否则写默认表。
#[tauri::command]
fn remote_mapping_save(
    raw: String,
    bundle: Option<String>,
    state: tauri::State<'_, RemoteState>,
) -> Result<usize, String> {
    let state = state.inner();
    let map = match bundle.as_deref() {
        None => {
            let map = remote::mapping::save_file(&raw)?;
            state.set_map(map.clone());
            map
        }
        Some(b) => {
            let map = remote::mapping::save_at(table_path(b)?, &raw)?;
            state.reload_front();
            map
        }
    };
    Ok(map.len())
}

/// 键表（页面据此只画这台设备真有的键）：连上了就报该档案的键，没连上给全集兜底。
#[tauri::command]
fn remote_keys(state: tauri::State<'_, RemoteState>) -> Vec<remote::keys::KeyInfo> {
    state
        .get()
        .profile
        .and_then(|id| remote::profile::PROFILES.iter().find(|p| p.id == id))
        .map(|p| remote::keys::infos(p.keys))
        .unwrap_or_else(remote::keys::all_infos)
}

/// 手势判定窗（双击窗 / 长按阈值）。
#[tauri::command]
fn remote_timing() -> remote::mapping::Timing {
    remote::mapping::timing()
}

#[tauri::command]
fn remote_timing_set(double_ms: u64, long_ms: u64) -> Result<remote::mapping::Timing, String> {
    remote::mapping::set_timing(remote::mapping::Timing { double_ms, long_ms })
}

/// 预存方案清单（`schemes/*.json`，内容就是一张映射表）。
#[tauri::command]
fn remote_schemes() -> Vec<remote::mapping::Scheme> {
    remote::mapping::list_schemes()
}

/// 把当前编辑的表另存为方案：先校验再落盘，坏 JSON 不配进方案库。
#[tauri::command]
fn remote_scheme_save(name: String, raw: String) -> Result<remote::mapping::Scheme, String> {
    let path = remote::mapping::scheme_file(&name)
        .ok_or("方案名不合法（别用路径分隔符或点开头的名字）")?;
    let map = remote::mapping::save_at(path.clone(), &raw)?;
    Ok(remote::mapping::Scheme {
        name: name.trim().to_string(),
        path: path.display().to_string(),
        keys: Some(map.len()),
    })
}

/// 读某个方案的原文（页面「载入」时填回编辑器）。
#[tauri::command]
fn remote_scheme_load(name: &str) -> Result<remote::mapping::MappingFile, String> {
    let path = remote::mapping::scheme_file(name).ok_or("方案名不合法")?;
    if !path.exists() {
        return Err("没有这个方案".to_string());
    }
    Ok(remote::mapping::read_at(path))
}

#[tauri::command]
fn remote_scheme_delete(name: &str) -> Result<(), String> {
    remote::mapping::delete_scheme(name)
}

/// 键鼠模式（S13 的页面入口）：`nav` / `mouse` / `toggle`。
#[tauri::command]
fn remote_pointer_mode(to: &str) -> Result<&'static str, String> {
    remote::mode::set(to)
}

/// bundle id → 专属表路径；认不出身份（空 id、拿不到用户目录）就说破，不要写到一个没名字的文件里。
fn table_path(bundle: &str) -> Result<std::path::PathBuf, String> {
    remote::mapping::table_file(bundle)
        .ok_or_else(|| "这个前台 App 认不出身份，建不了专属表".to_string())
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

    remote::mapping::load_timing();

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
            remote_keys,
            remote_timing,
            remote_timing_set,
            remote_schemes,
            remote_scheme_save,
            remote_scheme_load,
            remote_scheme_delete,
            remote_pointer_mode,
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
