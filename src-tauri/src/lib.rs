//! remote-wand 后端入口。
//!
//! 常驻的遥控器通道在 `setup` 里起一条扫描线程，页面通过 `remote_status` 读状态、
//! 订阅 `remote://*` 事件。其余能力（注入、映射、深灶、语音）按 docs/plans 的切片逐步进。

pub mod remote;

use remote::{RemoteState, RemoteStatus};
use tauri::{AppHandle, Manager};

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

/// 鼠标基础步长（S13b）：读。
#[tauri::command]
fn remote_mouse_step() -> i32 {
    remote::mode::step()
}

/// 鼠标基础步长（S13b）：写。越界截到 1…100（键时序同款口径），回有效值。
#[tauri::command]
fn remote_mouse_step_set(step: i32) -> i32 {
    remote::mode::set_step(step)
}

/// HUD 窗轮询的只读状态：当前是否鼠标模式（动态窗收不到广播）。
#[tauri::command]
fn remote_mouse_hud_state() -> bool {
    remote::mode::hud_state()
}

/// bundle id → 专属表路径；认不出身份（空 id、拿不到用户目录）就说破，不要写到一个没名字的文件里。
fn table_path(bundle: &str) -> Result<std::path::PathBuf, String> {
    remote::mapping::table_file(bundle)
        .ok_or_else(|| "这个前台 App 认不出身份，建不了专属表".to_string())
}

/* ── 动作库（S21）：宏的增删改查与排序。槽位存引用，执行时按 id 取整条。 ── */
#[tauri::command]
fn remote_macros_get() -> Vec<remote::macros::Macro> {
    remote::macros::list()
}

#[tauri::command]
fn remote_macro_save(def: remote::macros::Macro) -> Result<remote::macros::Macro, String> {
    remote::macros::upsert(def)
}

#[tauri::command]
fn remote_macro_delete(id: &str) -> Result<(), String> {
    remote::macros::delete(id)
}

#[tauri::command]
fn remote_macro_reorder(ids: Vec<String>) -> Result<(), String> {
    remote::macros::reorder(&ids)
}

/* ── 快速面板（S23）：配置整份读写 + 条目执行 + 浮窗显隐。 ── */
#[tauri::command]
fn remote_quickpanel_get() -> remote::quickpanel::QpConfig {
    let mut cfg = remote::quickpanel::load();
    // prompts 页签运行期回显（S30）：内容 = 最近提示词历史（新在前）。
    if let Some(dir) = remote::mapping::dir() {
        let recent = remote::prompt::load(&dir).recent;
        for tab in &mut cfg.tabs {
            if tab.tab_type == "prompts" {
                tab.items = recent
                    .iter()
                    .map(|t| remote::quickpanel::QpItem {
                        t: t.clone(),
                        ..Default::default()
                    })
                    .collect();
            }
        }
    }
    cfg
}

#[tauri::command]
fn remote_quickpanel_set(
    tabs: Vec<remote::quickpanel::QpTab>,
) -> Result<Vec<remote::quickpanel::QpTab>, String> {
    remote::quickpanel::save(remote::quickpanel::QpConfig { tabs }).map(|c| c.tabs)
}

#[tauri::command]
fn remote_quickpanel_show(app: AppHandle) {
    remote::quickpanel::show(&app);
}

#[tauri::command]
fn remote_quickpanel_hide(app: AppHandle) {
    remote::quickpanel::hide(&app);
}

#[tauri::command]
fn remote_quickpanel_toggle(app: AppHandle) {
    if remote::quickpanel::visible(&app) {
        remote::quickpanel::hide(&app);
    } else {
        remote::quickpanel::show(&app);
    }
}

/// 贴边成圆钮（S23）：缩到屏幕右缘，点圆钮或全局快捷键再展开。
#[tauri::command]
fn remote_quickpanel_collapse(app: AppHandle) {
    remote::quickpanel::collapse(&app);
}

#[tauri::command]
fn remote_quickpanel_expand(app: AppHandle) {
    remote::quickpanel::expand(&app);
}

/// 执行一次面板条目：宏/动作走与遥控器按键同一条执行路径，命令走 sh -c 并留审计日志。
#[tauri::command]
fn remote_quickpanel_run(app: AppHandle, tab: String, index: usize) -> Result<(), String> {
    use remote::inject::Injection;
    let cfg = remote::quickpanel::load();
    let item =
        remote::quickpanel::find(&cfg, &tab, index).ok_or("这条面板内容已经不在了，重新选一条")?;
    match item.kind() {
        remote::quickpanel::ItemKind::Text => {
            remote::quickpanel::run_text(&app, &item.t)?;
        }
        remote::quickpanel::ItemKind::Macro => {
            let id = item.macro_ref.clone().ok_or("动作引用丢了")?;
            let mut emit = |i: Injection| remote::inject::send(&app, i);
            remote::macros::exec_by_id(&id, &mut emit)?;
        }
        remote::quickpanel::ItemKind::Action => {
            let action = item.action.clone().ok_or("动作丢了")?;
            remote::actions::exec(&action, |i| remote::inject::send(&app, i))?;
        }
        remote::quickpanel::ItemKind::Command => {
            let cmd = item.cmd.clone();
            let out = std::process::Command::new("sh")
                .args(["-c", &cmd])
                .output()
                .map_err(|e| format!("命令起不来：{e}"))?;
            if !out.status.success() {
                return Err(format!(
                    "命令退出码 {}：{}",
                    out.status.code().unwrap_or(-1),
                    String::from_utf8_lossy(&out.stderr).trim()
                ));
            }
            if let Some(dir) = remote::mapping::dir() {
                use std::io::Write;
                if let Ok(mut f) = std::fs::OpenOptions::new()
                    .create(true)
                    .append(true)
                    .open(dir.join("actions.log"))
                {
                    let _ = writeln!(
                        f,
                        "{}\t{}\t{}",
                        chrono_stamp(),
                        item.t,
                        cmd.replace('\n', " ")
                    );
                }
            }
        }
        remote::quickpanel::ItemKind::Empty => return Err("这条面板内容是空的".into()),
    }
    Ok(())
}

fn chrono_stamp() -> String {
    let ms = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .unwrap_or_default()
        .as_secs();
    ms.to_string()
}

/* ── 语音坞（S12/S25b）：三路出口 hold-to-talk 的偏好与显式开关。 ── */
/// 快照组装：状态 + 偏好 + 输出设备清单 + 绑定档案 id（页面一次拿齐）。
///
/// **设备枚举挪 blocking 线程**：`output_devices()` 走 CoreAudio，那是无超时的
/// 跨进程 IPC，挂主线程就是挂界面（源仓 2026-12-09 实报）；枚举失败不连累
/// 状态读数（给空清单）。
async fn voice_snapshot(
    voice: &std::sync::Arc<remote::voice::VoiceChannel>,
    ble: &std::sync::Arc<remote::ble::BleSession>,
) -> serde_json::Value {
    let mut snap = voice.snapshot();
    let devices = tauri::async_runtime::spawn_blocking(remote::voice::output_devices)
        .await
        .unwrap_or_else(|e| {
            tracing::warn!(target: "remote::voice", error = %e, "输出设备枚举线程失败");
            serde_json::json!({"devices": [], "default": ""})
        });
    if let Some(obj) = snap.as_object_mut() {
        obj.insert("devices".into(), devices);
        // 绑定档案 id：增益按设备单独调、单独存，页面据此选 gain_by_profile 的键。
        obj.insert(
            "profile".into(),
            serde_json::json!(ble.info().bound.and_then(|d| d.profile)),
        );
    }
    snap
}

#[tauri::command]
async fn remote_voice_get(
    state: tauri::State<'_, std::sync::Arc<remote::voice::VoiceChannel>>,
    ble: tauri::State<'_, std::sync::Arc<remote::ble::BleSession>>,
) -> Result<serde_json::Value, String> {
    Ok(voice_snapshot(state.inner(), ble.inner()).await)
}

/// 保存偏好并回整份快照（页面乐观保存后拿它兑现；只回 Settings 会让页面丢设备清单）。
#[tauri::command]
async fn remote_voice_set(
    settings: remote::voice::Settings,
    state: tauri::State<'_, std::sync::Arc<remote::voice::VoiceChannel>>,
    ble: tauri::State<'_, std::sync::Arc<remote::ble::BleSession>>,
) -> Result<serde_json::Value, String> {
    state.set_settings(settings)?;
    Ok(voice_snapshot(state.inner(), ble.inner()).await)
}

#[tauri::command]
fn remote_voice_press(
    app: AppHandle,
    state: tauri::State<'_, std::sync::Arc<remote::voice::VoiceChannel>>,
) {
    let ch = state.inner().clone();
    ch.press(app);
}

#[tauri::command]
fn remote_voice_release(state: tauri::State<'_, std::sync::Arc<remote::voice::VoiceChannel>>) {
    state.release();
}

/// 本机已启用、可选择的输入法清单（路 2 组合框数据源；非 macOS 恒空）。
#[tauri::command]
fn remote_ime_list() -> Vec<remote::ime::ImeSource> {
    remote::ime::list()
}

/// 打开系统「键盘 → 输入法」设置面板（输入法增删与启用入口）。
#[tauri::command]
fn remote_ime_open_settings() {
    remote::ime::open_settings();
}

/* ── App 绑定（S27）：已安装清单 / 图标 / 原生浏览 + 每 App 聚焦策略。 ── */

/// 已安装应用清单：扫描几百毫秒，放阻塞线程；缓存优先，`refresh` 手动作废重扫。
#[tauri::command]
async fn remote_apps(refresh: bool) -> Vec<remote::applist::AppEntry> {
    tauri::async_runtime::spawn_blocking(move || remote::applist::apps(refresh))
        .await
        .unwrap_or_default()
}

/// 应用图标：系统按 LaunchServices 出图，base64 PNG（按需取，整表预取会撑爆 IPC）。
#[tauri::command]
fn remote_app_icon(path: String) -> Result<String, String> {
    remote::applist::icon_png(&path)
}

/// 「浏览…」：原生选择框挑 .app。**必须在主线程**（Tauri 同步命令就在主线程）。
#[tauri::command]
fn remote_app_pick() -> Result<Option<remote::applist::AppEntry>, String> {
    remote::applist::pick_app()
}

/// 某个 App 的聚焦策略（没配回 None = 打开后不补聚焦）。
#[tauri::command]
fn remote_app_focus_get(
    bundle_id: String,
) -> Result<Option<remote::appfocus::AppFocusProfile>, String> {
    let dir = remote::mapping::dir().ok_or("拿不到配置目录")?;
    Ok(remote::appfocus::get(&dir, &bundle_id))
}

/// 存某个 App 的聚焦策略；策略 `None` = 删条目（回 `false` 表示没删到东西）。
#[tauri::command]
fn remote_app_focus_set(def: remote::appfocus::AppFocusProfile) -> Result<bool, String> {
    let dir = remote::mapping::dir().ok_or("拿不到配置目录")?;
    remote::appfocus::set(&dir, def)
}

/// 遥控器全局快捷键与自动隐藏（S29）：读 / 存并重注册。
#[tauri::command]
fn remote_hotkeys_get() -> Result<remote::hotkeys::HotkeySettings, String> {
    let dir = remote::mapping::dir().ok_or("拿不到配置目录")?;
    Ok(remote::hotkeys::load(&dir))
}

#[tauri::command]
fn remote_hotkeys_set(
    settings: remote::hotkeys::HotkeySettings,
    app: tauri::AppHandle,
    voice: tauri::State<'_, std::sync::Arc<remote::voice::VoiceChannel>>,
) -> Result<remote::hotkeys::HotkeySettings, String> {
    remote::hotkeys::apply(&app, voice.inner(), settings)
}

/// 打字模式（S28b 拍板 B）：退出收回焦点 / 注入一个字符或组合。
#[tauri::command]
fn remote_typing_exit(app: tauri::AppHandle) {
    remote::quickpanel::exit_typing(&app);
}

#[tauri::command]
fn remote_type_inject(
    input: remote::quickpanel::TypeIn,
    app: tauri::AppHandle,
) -> Result<(), String> {
    remote::quickpanel::type_inject(&app, input);
    Ok(())
}

/// 提示词注入方式与最近历史（S30）：读 / 改注入方式。
#[tauri::command]
fn remote_prompt_get() -> Result<remote::prompt::PromptStore, String> {
    let dir = remote::mapping::dir().ok_or("拿不到配置目录")?;
    Ok(remote::prompt::load(&dir))
}

#[tauri::command]
fn remote_prompt_set(mode: String) -> Result<remote::prompt::PromptStore, String> {
    let dir = remote::mapping::dir().ok_or("拿不到配置目录")?;
    let mut s = remote::prompt::load(&dir);
    s.mode = mode;
    s.normalize()?;
    remote::prompt::save(&dir, &s)?;
    Ok(s)
}

/* ── BLE 身份与遥测（S24，Q7=C 全量对齐）：型号/电量/绑定；按键主路仍走 hid。 ── */
#[tauri::command]
fn remote_ble_info(
    state: tauri::State<'_, std::sync::Arc<remote::ble::BleSession>>,
) -> remote::ble::BleInfo {
    state.info()
}

#[tauri::command]
async fn remote_scan(
    state: tauri::State<'_, std::sync::Arc<remote::ble::BleSession>>,
) -> Result<Vec<remote::ble::RemoteDevice>, String> {
    state.scan().await
}

#[tauri::command]
async fn remote_connect(
    id: String,
    state: tauri::State<'_, std::sync::Arc<remote::ble::BleSession>>,
) -> Result<remote::ble::RemoteDevice, String> {
    state.connect(&id).await
}

#[tauri::command]
async fn remote_disconnect(
    id: String,
    state: tauri::State<'_, std::sync::Arc<remote::ble::BleSession>>,
) -> Result<(), String> {
    state.disconnect(&id).await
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
        .plugin(tauri_plugin_global_shortcut::Builder::new().build())
        .manage(RemoteState::startup())
        .manage(std::sync::Arc::new(remote::voice::VoiceChannel::new()))
        .manage(std::sync::Arc::new(remote::ble::BleSession::new()))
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
            remote_mouse_step,
            remote_mouse_step_set,
            remote_mouse_hud_state,
            remote_macros_get,
            remote_macro_save,
            remote_macro_delete,
            remote_macro_reorder,
            remote_quickpanel_get,
            remote_quickpanel_set,
            remote_quickpanel_show,
            remote_quickpanel_hide,
            remote_quickpanel_toggle,
            remote_quickpanel_collapse,
            remote_quickpanel_expand,
            remote_quickpanel_run,
            remote_voice_get,
            remote_voice_set,
            remote_voice_press,
            remote_voice_release,
            remote_ime_list,
            remote_ime_open_settings,
            remote_apps,
            remote_app_icon,
            remote_app_pick,
            remote_app_focus_get,
            remote_app_focus_set,
            remote_hotkeys_get,
            remote_hotkeys_set,
            remote_typing_exit,
            remote_type_inject,
            remote_prompt_get,
            remote_prompt_set,
            remote_ble_info,
            remote_scan,
            remote_connect,
            remote_disconnect,
        ])
        .setup(|app| {
            let handle = app.handle().clone();
            let state: RemoteState = (*handle.state::<RemoteState>()).clone();
            remote::hid::spawn(handle.clone(), state.clone());
            // 鼠标模式连续移动线程 + 落盘还原（S13b）：种句柄、还原模式/步长、起看门狗。
            remote::mode::init(app.handle().clone());
            // BLE 遥测轮询（S24）：macOS 首轮延迟 5s、之后 60s 一轮，探完推 remote://ble；
            // 非 macOS 是 no-op stub。放在 front::watch 移走 handle 之前。
            remote::ble::start_poll(&handle);
            // 应用清单预热（S27）：后台线程扫一轮填缓存，开面板/选择器时无感。
            std::thread::spawn(remote::applist::warm);
            // 前台一换就换表（计划必做 2）：先读一次当前前台，别让页面开局空白。
            state.apply_front(remote::front::frontmost(), Some(&handle));
            remote::front::watch(move |front| state.apply_front(front, Some(&handle)));
            // 全局快捷键（S29）：四个可自定义（面板/鼠标/语音/打字），读 hotkeys.json；
            // 注册失败只 warn 不挡启动——组合可能被别的工具占用，遥控器八键照常用。
            let voice = app
                .state::<std::sync::Arc<remote::voice::VoiceChannel>>()
                .inner()
                .clone();
            let hs = remote::hotkeys::load(&remote::mapping::dir().unwrap_or_default());
            if let Err(e) = remote::hotkeys::register_all(app.handle(), &voice, &hs) {
                tracing::warn!(target: "remote::hotkeys", "全局快捷键注册失败（可能被占用）：{e}");
            }
            Ok(())
        })
        .run(tauri::generate_context!())
        .expect("error while running remote-wand");
}
