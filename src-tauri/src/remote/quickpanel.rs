//! 快速面板配置（`<data_dir>/quickpanel.json`）：tab + 四类条目，校验与原子写盘。
//!
//! 形状与 llm-switch 的 quickpanel 口径一致（只读参考）：tab 的 `type` 决定导航语义，
//! item 按 `macro > action > cmd > t` 优先级判执行种类；写盘一律整份校验后临时文件 rename，
//! 半份配置会让面板整个空掉，比不保存糟得多。

use crate::remote::actions::Action;
use crate::remote::front;
use crate::remote::inject::{self, Injection};
use crate::remote::mapping;
use serde::{Deserialize, Serialize};
use std::sync::atomic::{AtomicBool, AtomicU64, Ordering};
use std::sync::Mutex;
use std::time::Duration;
use tauri::{
    AppHandle, Emitter, Manager, PhysicalPosition, PhysicalSize, Position, Size, WebviewUrl,
    WebviewWindowBuilder,
};

pub const TYPES: [&str; 5] = ["chars", "actions", "prompts", "skills", "config"];
pub const EDITABLE_TYPES: [&str; 2] = ["chars", "actions"];
pub const MAX_TABS: usize = 64;
pub const MAX_ITEMS: usize = 512;

#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
pub struct QpItem {
    #[serde(default, skip_serializing_if = "String::is_empty")]
    pub t: String,
    #[serde(default, skip_serializing_if = "String::is_empty")]
    pub n: String,
    #[serde(default, rename = "macro", skip_serializing_if = "Option::is_none")]
    pub macro_ref: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub action: Option<Action>,
    #[serde(default, skip_serializing_if = "String::is_empty")]
    pub cmd: String,
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub confirm: bool,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ItemKind {
    Macro,
    Action,
    Command,
    Text,
    Empty,
}

impl QpItem {
    pub fn kind(&self) -> ItemKind {
        if self
            .macro_ref
            .as_deref()
            .is_some_and(|s| !s.trim().is_empty())
        {
            return ItemKind::Macro;
        }
        if self.action.is_some() {
            return ItemKind::Action;
        }
        if !self.cmd.trim().is_empty() {
            return ItemKind::Command;
        }
        if !self.t.trim().is_empty() {
            return ItemKind::Text;
        }
        ItemKind::Empty
    }
    pub fn title(&self) -> String {
        match self.kind() {
            ItemKind::Macro => format!("动作 {}", self.macro_ref.as_deref().unwrap_or("")),
            ItemKind::Action => "动作".into(),
            ItemKind::Command | ItemKind::Text => self.t.clone(),
            ItemKind::Empty => String::new(),
        }
    }
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct QpTab {
    pub key: String,
    pub label: String,
    #[serde(rename = "type")]
    pub tab_type: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub dynamic: Option<String>,
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub sep: bool,
    #[serde(default)]
    pub items: Vec<QpItem>,
}

impl QpTab {
    pub fn editable(&self) -> bool {
        EDITABLE_TYPES.contains(&self.tab_type.as_str())
    }
}

#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
pub struct QpConfig {
    #[serde(default)]
    pub tabs: Vec<QpTab>,
}

/// 出厂内容：两个空 tab。llm-switch 口径是「文件不存在 = 空面板」，但我们第一次进
/// 编辑器得有两张能改的表，否则用户看见空列表不知道下一步做什么。
pub fn builtin() -> QpConfig {
    QpConfig {
        tabs: vec![
            QpTab {
                key: "chars".into(),
                label: "常用".into(),
                tab_type: "chars".into(),
                dynamic: None,
                sep: false,
                items: vec![],
            },
            QpTab {
                key: "actions".into(),
                label: "动作".into(),
                tab_type: "actions".into(),
                dynamic: None,
                sep: false,
                items: vec![],
            },
        ],
    }
}

fn file() -> Option<std::path::PathBuf> {
    mapping::dir().map(|d| d.join("quickpanel.json"))
}

pub fn load() -> QpConfig {
    let Some(path) = file() else { return builtin() };
    let Ok(raw) = std::fs::read_to_string(path) else {
        return builtin();
    };
    serde_json::from_str::<QpConfig>(&raw).unwrap_or_else(|e| {
        tracing::error!(target: "remote::quickpanel", "快速面板配置读坏了，本轮用出厂表：{e}");
        builtin()
    })
}

/// 校验 + 归一（去空白、空条目不落盘）。错误文案直接给人看。
pub fn validate(config: &mut QpConfig) -> Result<(), String> {
    if config.tabs.len() > MAX_TABS {
        return Err(format!("tab 太多（上限 {MAX_TABS} 个）"));
    }
    let mut keys: Vec<String> = Vec::with_capacity(config.tabs.len());
    for (i, tab) in config.tabs.iter_mut().enumerate() {
        tab.key = tab.key.trim().to_string();
        tab.label = tab.label.trim().to_string();
        if tab.key.is_empty() {
            return Err(format!("第 {} 个 tab 缺 key", i + 1));
        }
        if keys.contains(&tab.key) {
            return Err(format!("tab key「{}」重复", tab.key));
        }
        keys.push(tab.key.clone());
        if tab.label.is_empty() {
            return Err(format!("tab「{}」缺名称", tab.key));
        }
        if !TYPES.contains(&tab.tab_type.as_str()) {
            return Err(format!(
                "tab「{}」类型「{}」不认识（可用：{}）",
                tab.key,
                tab.tab_type,
                TYPES.join(" / ")
            ));
        }
        if tab.items.len() > MAX_ITEMS {
            return Err(format!("tab「{}」条目太多（上限 {MAX_ITEMS} 条）", tab.key));
        }
        tab.items.retain(|it| it.kind() != ItemKind::Empty);
        for it in &tab.items {
            if let Some(id) = it.macro_ref.as_deref() {
                if id.trim().is_empty() {
                    return Err("动作引用是空的".into());
                }
            }
            if it.confirm && it.kind() != ItemKind::Command {
                return Err("两步确认只能给命令条目用".into());
            }
        }
    }
    Ok(())
}

/// 整份写盘：先用同一份校验再原子替换，失败原文件一个字节都不动。
pub fn save(mut config: QpConfig) -> Result<QpConfig, String> {
    validate(&mut config)?;
    let path = file().ok_or("拿不到用户目录，存不了快速面板")?;
    let raw = serde_json::to_string_pretty(&config).map_err(|e| e.to_string())?;
    mapping::atomic_write(&path, &raw)?;
    tracing::info!(target: "remote::quickpanel", path = %path.display(), tabs = config.tabs.len(), "快速面板已保存");
    Ok(config)
}

pub fn find<'a>(config: &'a QpConfig, tab: &str, index: usize) -> Option<&'a QpItem> {
    config.tabs.iter().find(|t| t.key == tab)?.items.get(index)
}

// ── 浮窗：首次唤起才建，之后只 show/hide。窗口操作必须回主线程（IPC 线程直接
// show 在 macOS 上会静默失效），焦点归还给主窗口，不让面板偷走键盘。
pub const WINDOW_LABEL: &str = "quickpanel";

/// 浮窗位置尺寸记忆（S23）：物理像素，拖拽/改尺寸即落盘，下次唤起还原。
#[derive(Debug, Clone, Copy, PartialEq, Serialize, Deserialize)]
pub struct Geom {
    pub x: f64,
    pub y: f64,
    pub w: f64,
    pub h: f64,
}

impl Geom {
    fn plausible(&self) -> bool {
        self.x.is_finite() && self.y.is_finite() && self.w >= 260.0 && self.h >= 300.0
    }
}

fn geom_file() -> Option<std::path::PathBuf> {
    mapping::dir().map(|d| d.join("quickpanel-geom.json"))
}

pub fn load_geom() -> Option<Geom> {
    let path = geom_file()?;
    let raw = std::fs::read_to_string(path).ok()?;
    let g: Geom = serde_json::from_str(&raw).ok()?;
    g.plausible().then_some(g)
}

fn save_geom(g: &Geom) {
    let Some(path) = geom_file() else { return };
    if let Ok(raw) = serde_json::to_string(g) {
        if let Err(e) = mapping::atomic_write(&path, &raw) {
            tracing::warn!(target: "remote::quickpanel", "浮窗几何落盘失败：{e}");
        }
    }
}

/// 把当前窗口几何记下来；读不到就什么都不做（记忆是增强，不该挡唤起）。
fn remember(win: &tauri::WebviewWindow) {
    let (Ok(pos), Ok(size)) = (win.outer_position(), win.inner_size()) else {
        return;
    };
    let g = Geom {
        x: pos.x as f64,
        y: pos.y as f64,
        w: size.width as f64,
        h: size.height as f64,
    };
    if g.plausible() {
        save_geom(&g);
    }
}

pub fn visible(app: &AppHandle) -> bool {
    app.get_webview_window(WINDOW_LABEL)
        .and_then(|w| w.is_visible().ok())
        .unwrap_or(false)
}

/* ── 打字模式（S28b，拍板 B：复用快速面板浮窗）────────────────────────────
 * 面板显窗即抢焦点（S23 口径），而 CGEvent/IME 上屏跟焦点窗走——所以打字模式里
 * 面板必须让出焦点：进入时把焦点交还给唤起前的 App，八键改走事件路由（hid 不再
 * 注原键），OK 注入高亮键；退出时收回焦点恢复板面导航。
 * 注入目标 = 进入时（面板未抢焦点前）的前台 App；本地点击浮窗会抢回焦点，
 * 故每次注入前重新激活目标。
 */
static TYPING: AtomicBool = AtomicBool::new(false);
static TARGET: Mutex<Option<(String, i32)>> = Mutex::new(None);

/// 打字模式是否开着。
pub fn typing() -> bool {
    TYPING.load(Ordering::SeqCst)
}

/// 一次注入载荷：文字走 IME 上屏；带 ctrl/alt/cmd 的组合走键码+修饰位。
#[derive(Clone, Debug, Deserialize)]
#[serde(tag = "kind", rename_all = "camelCase")]
pub enum TypeIn {
    Text { text: String },
    Key { key: u16, mods: u8 },
}

/// 进入打字模式：先记注入目标（此刻前台还是调用方 App），再显窗、让焦点、切视图。
pub fn enter_typing(app: &AppHandle) -> Result<(), String> {
    if let Some(f) = front::frontmost() {
        if f.pid != std::process::id() as i32 {
            if let Ok(mut t) = TARGET.lock() {
                *t = Some((f.bundle_id, f.pid));
            }
        }
    }
    if TARGET.lock().map(|t| t.is_none()).unwrap_or(true) {
        return Err("没有可注入的目标 App（从别的 App 里按快捷键进入）".into());
    }
    TYPING.store(true, Ordering::SeqCst);
    show(app);
    activate_target();
    emit_typing(app, "on");
    Ok(())
}

/// 退出打字模式：收回焦点恢复板面导航。
pub fn exit_typing(app: &AppHandle) {
    TYPING.store(false, Ordering::SeqCst);
    emit_typing(app, "off");
    if let Some(w) = app.get_webview_window(WINDOW_LABEL) {
        let _ = w.set_focus();
    }
}

/// 打字模式下 hid 的八键分流入口（方向/确认转事件给浮窗）。
pub fn typing_key(app: &AppHandle, key: &str) {
    emit_typing(app, key);
}

fn emit_typing(app: &AppHandle, key: &str) {
    if let Some(w) = app.get_webview_window(WINDOW_LABEL) {
        let _ = w.emit("remote://typing", key);
    }
}

/// 面板文字注入（S30 补迁）：先记历史、收窗、把焦点交还目标、等回前台再注——
/// 源仓口径：不收窗粘贴会落进面板自己；replace 先全选再注（整段替换）。
pub fn run_text(app: &AppHandle, text: &str) -> Result<(), String> {
    let dir = mapping::dir().ok_or("拿不到配置目录")?;
    crate::remote::prompt::note_recent(&dir, text);
    let mode = crate::remote::prompt::load(&dir).mode;
    hide(app);
    let pid = TARGET
        .lock()
        .map(|t| t.as_ref().map(|(_, p)| *p))
        .ok()
        .flatten();
    let Some(pid) = pid else {
        return Err("没有可注入的目标 App（从别的 App 里唤起面板）".into());
    };
    activate_target();
    if !wait_front(pid, 800) {
        return Err("目标 App 没在时限内回到前台，注入中止".into());
    }
    if mode == "replace" {
        inject::send(app, Injection::Key { key: 0, mods: 8 }); // ⌘A 全选
    }
    inject::send(app, Injection::Text(text.into()));
    Ok(())
}

/// 等目标 App 回前台（源仓等满 1200ms 才注；本仓 800ms 够交还焦点）。
fn wait_front(pid: i32, timeout_ms: u64) -> bool {
    let mut waited = 0;
    loop {
        if front::frontmost().map(|f| f.pid) == Some(pid) {
            return true;
        }
        if waited >= timeout_ms {
            return false;
        }
        std::thread::sleep(Duration::from_millis(50));
        waited += 50;
    }
}

/// 注入一个字符/组合到目标 App：先激活（防本地点击抢回焦点），等切焦落定再发。
pub fn type_inject(app: &AppHandle, input: TypeIn) {
    activate_target();
    std::thread::sleep(Duration::from_millis(30));
    let injection = match input {
        TypeIn::Text { text } => Injection::Text(text),
        TypeIn::Key { key, mods } => Injection::Key { key, mods },
    };
    inject::send(app, injection);
}

/// 重新激活注入目标（macOS）：按进入时记下的 pid 找活着的进程。
#[cfg(target_os = "macos")]
fn activate_target() {
    let Ok(t) = TARGET.lock() else { return };
    let Some((_, pid)) = t.as_ref() else { return };
    let Some(app) =
        objc2_app_kit::NSRunningApplication::runningApplicationWithProcessIdentifier(*pid)
    else {
        return;
    };
    app.activateWithOptions(objc2_app_kit::NSApplicationActivationOptions(0));
}

#[cfg(not(target_os = "macos"))]
fn activate_target() {}

/// 自动隐藏看门狗代际：每次 show 加一，旧定时器发现代际变了就不动刚重显的面板。
static HIDE_GEN: AtomicU64 = AtomicU64::new(0);

pub fn show(app: &AppHandle) {
    // 注入目标缓存（S30）：显窗时前台还是调用方 App（set_focus 在主线程延后），
    // 记下来供 run/打字归还焦点注入；前台已经是自己（面板正开着）就保留旧值。
    if let Some(f) = front::frontmost() {
        if f.pid != std::process::id() as i32 {
            if let Ok(mut t) = TARGET.lock() {
                *t = Some((f.bundle_id, f.pid));
            }
        }
    }
    // 自动隐藏看门狗（S29）：0 = 不自动隐藏；秒数读 hotkeys.json。
    if let Some(dir) = mapping::dir() {
        let sec = crate::remote::hotkeys::load(&dir).autohide_sec;
        if sec > 0 {
            let gen = HIDE_GEN.fetch_add(1, Ordering::SeqCst) + 1;
            let app = app.clone();
            std::thread::spawn(move || {
                std::thread::sleep(Duration::from_secs(sec));
                if HIDE_GEN.load(Ordering::SeqCst) == gen && visible(&app) {
                    hide(&app);
                }
            });
        }
    }
    let app = app.clone();
    // 只认合理几何：坏档当没有记忆，用默认尺寸起窗。
    let saved = load_geom().filter(|g| g.plausible());
    let _ = app.clone().run_on_main_thread(move || {
        let win = match app.get_webview_window(WINDOW_LABEL) {
            Some(w) => w,
            None => {
                let builder = WebviewWindowBuilder::new(
                    &app,
                    WINDOW_LABEL,
                    WebviewUrl::App("quickpanel.html".into()),
                )
                .title("快速面板")
                .inner_size(380.0, 520.0)
                // 下限放到圆钮尺寸：collapse 要能缩到 44×44（记忆几何另有 plausible() 把关）。
                .min_inner_size(40.0, 40.0)
                .resizable(true)
                .always_on_top(true)
                .decorations(false);
                match builder.build() {
                    Ok(w) => {
                        // 位置尺寸还原走显式 Physical：记忆存的是 outer_position 物理像素，同单位还原。
                        apply_geom(&w, saved);
                        // 几何记忆只在建窗时挂一次：每次唤起都注册会堆积监听器。
                        let app_for_event = app.clone();
                        w.on_window_event(move |event| {
                            if !matches!(
                                event,
                                tauri::WindowEvent::Moved(_) | tauri::WindowEvent::Resized(_)
                            ) {
                                return;
                            }
                            if let Some(win) = app_for_event.get_webview_window(WINDOW_LABEL) {
                                remember(&win);
                            }
                        });
                        w
                    }
                    Err(e) => {
                        tracing::error!(target: "remote::quickpanel", "浮窗创建失败：{e}");
                        return;
                    }
                }
            }
        };
        if let Err(e) = win.show() {
            tracing::error!(target: "remote::quickpanel", "浮窗显示失败：{e}");
        }
        let _ = win.set_focus();
    });
}

pub fn hide(app: &AppHandle) {
    let app = app.clone();
    let _ = app.clone().run_on_main_thread(move || {
        if let Some(w) = app.get_webview_window(WINDOW_LABEL) {
            remember(&w);
            let _ = w.hide();
        }
        if let Some(main) = app.get_webview_window("main") {
            let _ = main.set_focus();
        }
    });
}

/// 贴边圆钮（S23）：把浮窗缩成 44×44 钉在所在显示器右缘、垂直居中。
/// 记忆几何不会被 44×44 污染——`plausible()` 拒收小于 260×300 的形状，展开时还原原几何。
pub const PILL: f64 = 44.0;

fn apply_geom(win: &tauri::WebviewWindow, g: Option<Geom>) {
    let Some(g) = g.filter(|g| g.plausible()) else {
        return;
    };
    let _ = win.set_position(Position::Physical(PhysicalPosition {
        x: g.x as i32,
        y: g.y as i32,
    }));
    let _ = win.set_size(Size::Physical(PhysicalSize {
        width: g.w as u32,
        height: g.h as u32,
    }));
}

pub fn collapse(app: &AppHandle) {
    let app = app.clone();
    let _ = app.clone().run_on_main_thread(move || {
        let Some(w) = app.get_webview_window(WINDOW_LABEL) else {
            return;
        };
        let Some(mon) = w
            .current_monitor()
            .ok()
            .flatten()
            .or_else(|| app.primary_monitor().ok().flatten())
        else {
            tracing::warn!(target: "remote::quickpanel", "拿不到显示器几何，贴边跳过");
            return;
        };
        let x = mon.position().x + mon.size().width as i32 - PILL as i32 - 8;
        let y = mon.position().y + (mon.size().height as i32 - PILL as i32) / 2;
        let _ = w.set_size(Size::Physical(PhysicalSize {
            width: PILL as u32,
            height: PILL as u32,
        }));
        let _ = w.set_position(Position::Physical(PhysicalPosition { x, y }));
    });
}

/// 展开：已建窗则还原记忆几何再显示（collapse 后窗口还在，只是缩成圆钮）；没建过走 show。
pub fn expand(app: &AppHandle) {
    let app = app.clone();
    let saved = load_geom().filter(|g| g.plausible());
    let _ = app
        .clone()
        .run_on_main_thread(move || match app.get_webview_window(WINDOW_LABEL) {
            Some(w) => {
                apply_geom(&w, saved);
                let _ = w.show();
                let _ = w.set_focus();
            }
            None => show(&app),
        });
}

pub fn set_visible(app: &AppHandle, to: &str) {
    match to {
        "show" => show(app),
        "hide" => hide(app),
        "snap" => collapse(app),
        _ if visible(app) => hide(app),
        _ => show(app),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn item_kind_priority_and_validate() {
        let it = QpItem {
            t: "名字".into(),
            cmd: "echo hi".into(),
            ..Default::default()
        };
        assert_eq!(it.kind(), ItemKind::Command);
        assert_eq!(it.title(), "名字");
        let mut cfg = builtin();
        cfg.tabs[0].label = " ".into();
        assert!(validate(&mut cfg).is_err());
        let mut cfg = builtin();
        cfg.tabs[0].items.push(QpItem::default());
        validate(&mut cfg).unwrap();
        assert!(cfg.tabs[0].items.is_empty());
    }

    #[test]
    fn geom_rejects_implausible_values() {
        let ok = Geom {
            x: 100.0,
            y: 50.0,
            w: 380.0,
            h: 520.0,
        };
        assert!(ok.plausible());
        assert!(!Geom {
            x: f64::NAN,
            y: 0.0,
            w: 380.0,
            h: 520.0
        }
        .plausible());
        assert!(!Geom {
            x: 0.0,
            y: 0.0,
            w: 10.0,
            h: 520.0
        }
        .plausible());
        // 序列化往返：形状坏了 load_geom 会当没有记忆处理，不会崩。
        let raw = serde_json::to_string(&ok).unwrap();
        assert_eq!(serde_json::from_str::<Geom>(&raw).unwrap(), ok);
        assert!(serde_json::from_str::<Geom>("{\"x\":1}").is_err());
    }
}
