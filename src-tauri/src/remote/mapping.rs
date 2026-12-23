//! 按键三槽映射（计划 §三 必做 3）：每个键的单击 / 双击 / 长按各做什么。
//!
//! 手势判定的时序代价（旧仓口径）：绑了槽的键，单击最多要等一个双击窗才能结算——
//! 这是双击判定绕不开的物理代价；长按**到点即判**，不等松开。
//!
//! 表从 `~/Library/Application Support/remote-wand/mapping.json` 读（有则覆盖内置表），
//! 编辑界面（S8）落地后由页面写这份文件。
//!
//! 按应用换表（计划 §三 必做 2）：前台 App 可以在 `tables/<bundle-id>.json` 放一份专属表，
//! **默认表打底、专属表按键整体覆盖**——专属表里写了某个键就以它为准（含显式清空），
//! 没写的键沿用默认表，所以专属表通常只有几行。

use crate::remote::actions::Action;
use crate::remote::keys::RemoteButton;
use serde::{Deserialize, Serialize};
use std::collections::BTreeMap;
use std::sync::atomic::{AtomicU64, Ordering};
use std::time::{Duration, Instant};

/// 双击窗：松开后再等这么久，没有第二次按下就结算成单击。
pub const DOUBLE_WINDOW_MS: u64 = 300;
/// 长按阈值：按住到点即判长按（不等松开）。
pub const LONG_HOLD_MS: u64 = 550;
pub const DOUBLE_WINDOW: Duration = Duration::from_millis(DOUBLE_WINDOW_MS);
pub const LONG_HOLD: Duration = Duration::from_millis(LONG_HOLD_MS);

/// 判定窗的运行值（毫秒）：页面可改并落盘 `timing.json`，默认就是上面的常量。
static DOUBLE_MS: AtomicU64 = AtomicU64::new(DOUBLE_WINDOW_MS);
static LONG_MS: AtomicU64 = AtomicU64::new(LONG_HOLD_MS);

/// 判定窗只给区间，越界一律截到边界：手速是身体差异，但自由数只会让人把判定调到不可理喻。
const DOUBLE_MIN: u64 = 120;
const DOUBLE_MAX: u64 = 800;
const LONG_MIN: u64 = 300;
const LONG_MAX: u64 = 1500;

/// 手势判定窗（页面直读/直写）。
#[derive(Debug, Clone, Copy, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", default)]
pub struct Timing {
    pub double_ms: u64,
    pub long_ms: u64,
}

impl Default for Timing {
    fn default() -> Self {
        Self {
            double_ms: DOUBLE_WINDOW_MS,
            long_ms: LONG_HOLD_MS,
        }
    }
}

/// 截到合法区间（页面与后端同口径：越界不报错，截到边界）。
fn clamp_timing(t: Timing) -> Timing {
    Timing {
        double_ms: t.double_ms.clamp(DOUBLE_MIN, DOUBLE_MAX),
        long_ms: t.long_ms.clamp(LONG_MIN, LONG_MAX),
    }
}

/// 当前判定窗。
pub fn timing() -> Timing {
    Timing {
        double_ms: DOUBLE_MS.load(Ordering::Relaxed),
        long_ms: LONG_MS.load(Ordering::Relaxed),
    }
}

/// 改判定窗：先截再落盘再生效（落盘失败也照样生效本轮，错误照实交出去）。
pub fn set_timing(next: Timing) -> Result<Timing, String> {
    let t = clamp_timing(next);
    DOUBLE_MS.store(t.double_ms, Ordering::Relaxed);
    LONG_MS.store(t.long_ms, Ordering::Relaxed);
    let raw = serde_json::to_string_pretty(&t).map_err(|e| e.to_string())?;
    let path = timing_file().ok_or("拿不到用户目录")?;
    if let Some(dir) = path.parent() {
        std::fs::create_dir_all(dir).map_err(|e| format!("建目录失败：{e}"))?;
    }
    std::fs::write(&path, raw).map_err(|e| format!("写入失败：{e}"))?;
    tracing::info!(target: "remote::mapping", double_ms = t.double_ms, long_ms = t.long_ms, "手势判定窗已更新");
    Ok(t)
}

/// 起进程时读回上次的判定窗；读不到或读坏了都用默认值，不因此报错。
pub fn load_timing() {
    let Some(path) = timing_file() else { return };
    let Ok(raw) = std::fs::read_to_string(&path) else {
        return;
    };
    match serde_json::from_str::<Timing>(&raw) {
        Ok(t) => {
            let t = clamp_timing(t);
            DOUBLE_MS.store(t.double_ms, Ordering::Relaxed);
            LONG_MS.store(t.long_ms, Ordering::Relaxed);
        }
        Err(e) => tracing::error!(target: "remote::mapping", path = %path.display(),
            "判定窗配置读坏了，本轮用默认值：{e}"),
    }
}

fn timing_file() -> Option<std::path::PathBuf> {
    Some(dir()?.join("timing.json"))
}

/// 一个键的三槽绑定。全空 = 该键不接管（共享模式下原样透传给系统）。
#[derive(Debug, Default, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", default)]
pub struct Slots {
    pub click: Option<Action>,
    pub double: Option<Action>,
    pub long: Option<Action>,
}

impl Slots {
    fn slot(&self, gesture: Gesture) -> Option<&Action> {
        match gesture {
            Gesture::Click => self.click.as_ref(),
            Gesture::Double => self.double.as_ref(),
            Gesture::Long => self.long.as_ref(),
        }
    }

    fn is_empty(&self) -> bool {
        self.click.is_none() && self.double.is_none() && self.long.is_none()
    }
}

/// 一张映射表。按应用各一张（前台换表随 S5 进）。
pub type KeyMap = BTreeMap<RemoteButton, Slots>;

/// 内置默认表：全空。真正有用的默认绑定是三家小灶（S9-S11），在那之前
/// 内置表不该替用户决定任何一个键的含义——共享模式下多绑一个就多一次重复动作。
pub fn builtin() -> KeyMap {
    KeyMap::new()
}

/// 配置目录（集中定义，别处不拼路径）。
pub(crate) fn dir() -> Option<std::path::PathBuf> {
    std::env::var_os("HOME")
        .map(|home| std::path::PathBuf::from(home).join("Library/Application Support/remote-wand"))
}

/// 映射表文件路径（默认表）。
pub fn file() -> Option<std::path::PathBuf> {
    Some(dir()?.join("mapping.json"))
}

/// 默认表的人话标签（页面显示「当前生效表」用）。
pub fn default_label() -> String {
    file()
        .map(|p| p.display().to_string())
        .unwrap_or_else(|| "内置默认表".into())
}

/// 某个前台 App 的专属表路径：`tables/<bundle-id>.json`。
pub fn table_file(bundle: &str) -> Option<std::path::PathBuf> {
    Some(
        dir()?
            .join("tables")
            .join(format!("{}.json", sanitize(bundle)?)),
    )
}

/// bundle id 要进文件名，只留安全字符（bundle id 本来就是字母数字加 `._-`）。
fn sanitize(bundle: &str) -> Option<String> {
    let kept: String = bundle
        .chars()
        .filter(|c| c.is_ascii_alphanumeric() || matches!(c, '.' | '_' | '-'))
        .collect();
    // 首尾的点一律去掉：文件名里就不可能出现 `..` 这类穿越，中间保留点（bundle id 本来就带点）。
    let clean = kept.trim_matches('.').to_string();
    (!clean.is_empty()).then_some(clean)
}

/// 生效表 = 默认表打底 + 专属表按键整体覆盖。
pub fn overlay(default: &KeyMap, app: &KeyMap) -> KeyMap {
    let mut merged = default.clone();
    for (button, slots) in app {
        merged.insert(*button, slots.clone());
    }
    merged
}

/// 读某个前台 App 的专属表；没有该文件回 `None`（不是错误，就是没配）。读坏了也回 `None`
/// 并说破——宁可退回默认表，也不让一个写坏的专属表把遥控器变成没反应。
pub fn load_app_table(bundle: &str) -> Option<KeyMap> {
    let path = table_file(bundle)?;
    let raw = std::fs::read_to_string(&path).ok()?;
    match serde_json::from_str::<KeyMap>(&raw) {
        Ok(map) => {
            tracing::info!(target: "remote::mapping", path = %path.display(), keys = map.len(),
                "已加载前台专属表");
            Some(map)
        }
        Err(e) => {
            tracing::error!(target: "remote::mapping", path = %path.display(),
                "专属表读坏了，本轮用默认表：{e}");
            None
        }
    }
}

/// 生效表 = 内置表 + 文件覆盖。文件读不到就用内置表，读坏了要明说而不是静默用旧的。
pub fn load() -> KeyMap {
    let file = read_file();
    if !file.exists {
        return builtin();
    }
    match serde_json::from_str::<KeyMap>(&file.raw) {
        Ok(map) => {
            tracing::info!(target: "remote::mapping", path = %file.path, keys = map.len(), "已加载映射表");
            map
        }
        Err(e) => {
            tracing::error!(target: "remote::mapping", path = %file.path, "映射表读坏了，本轮用内置表：{e}");
            builtin()
        }
    }
}

/// 映射表文件：原文 + 路径 + 是否已存在（页面据此区分「空表」与「还没配过」）。
#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
pub struct MappingFile {
    pub raw: String,
    pub path: String,
    pub exists: bool,
}

/// 读默认表原文（页面编辑器直读）。
pub fn read_file() -> MappingFile {
    read_at(file().unwrap_or_default())
}

/// 读指定路径的表原文：默认表与专属表同一套读法，不存在就回一份内置表的漂亮 JSON 当骨架。
pub fn read_at(path: std::path::PathBuf) -> MappingFile {
    match std::fs::read_to_string(&path) {
        Ok(raw) => MappingFile {
            raw,
            path: path.display().to_string(),
            exists: true,
        },
        Err(_) => MappingFile {
            raw: serde_json::to_string_pretty(&builtin()).unwrap_or_else(|_| "{}".into()),
            path: path.display().to_string(),
            exists: false,
        },
    }
}

/// 校验并落盘默认表：先解析再写，坏 JSON 绝不覆盖在用的好表。返回解析结果供调用方热加载。
pub fn save_file(raw: &str) -> Result<KeyMap, String> {
    let path = file().ok_or_else(|| "拿不到用户目录".to_string())?;
    save_at(path, raw)
}

/// 先写临时文件再改名：写一半断电不会把在用的文件变成半截 JSON。动作库共用。
pub(crate) fn atomic_write(path: &std::path::Path, raw: &str) -> Result<(), String> {
    if let Some(dir) = path.parent() {
        std::fs::create_dir_all(dir).map_err(|e| format!("建目录失败：{e}"))?;
    }
    let tmp = path.with_extension("json.tmp");
    std::fs::write(&tmp, raw).map_err(|e| format!("写入失败：{e}"))?;
    std::fs::rename(&tmp, path).map_err(|e| format!("替换失败：{e}"))?;
    Ok(())
}

/// 槽位冲突兜底（S22）：同一条宏或同一快捷键不许占两个槽，与前端预检同口径。
/// 文本/命令/小灶这类非唯一动作允许重复绑定。
pub fn find_conflict(map: &KeyMap) -> Option<String> {
    let mut macros: std::collections::HashMap<&str, String> = std::collections::HashMap::new();
    let mut shortcuts: std::collections::HashMap<(u16, u8), String> =
        std::collections::HashMap::new();
    for (kid, slots) in map {
        for (label, action) in [
            ("单击", &slots.click),
            ("双击", &slots.double),
            ("长按", &slots.long),
        ] {
            match action {
                Some(crate::remote::actions::Action::Macro { id }) => {
                    if let Some(prev) = macros.insert(id.as_str(), format!("{}·{label}", kid.id()))
                    {
                        return Some(format!("动作「{id}」已绑在 {prev}，先解开再绑"));
                    }
                }
                Some(crate::remote::actions::Action::Shortcut { key, mods }) => {
                    if let Some(prev) =
                        shortcuts.insert((*key, *mods), format!("{}·{label}", kid.id()))
                    {
                        return Some(format!("同一快捷键已绑在 {prev}，不能重复绑定"));
                    }
                }
                _ => {}
            }
        }
    }
    None
}

/// 校验并落盘到指定路径（默认表与专属表同一套写法）。
pub fn save_at(path: std::path::PathBuf, raw: &str) -> Result<KeyMap, String> {
    let map: KeyMap = serde_json::from_str(raw).map_err(|e| format!("映射表格式不对：{e}"))?;
    if let Some(err) = find_conflict(&map) {
        return Err(err);
    }
    atomic_write(&path, raw)?;
    tracing::info!(target: "remote::mapping", path = %path.display(), keys = map.len(), "映射表已保存并热加载");
    Ok(map)
}

/// 一份预存方案：名字 + 路径 + 键数（`None` = 这份文件读坏了，页面照实说）。
#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Scheme {
    pub name: String,
    pub path: String,
    pub keys: Option<usize>,
}

/// 预存方案目录（与映射表同一个配置目录）。
fn scheme_dir() -> Option<std::path::PathBuf> {
    Some(dir()?.join("schemes"))
}

/// 某个预存方案的文件路径。
pub fn scheme_file(name: &str) -> Option<std::path::PathBuf> {
    Some(scheme_dir()?.join(format!("{}.json", scheme_slug(name)?)))
}

/// 方案名要进文件名：挡掉路径分隔、`..`、隐藏文件与首尾空白，其余（含中文）照留。
fn scheme_slug(name: &str) -> Option<String> {
    let clean = name.trim();
    let ok = !clean.is_empty()
        && !clean.starts_with('.')
        && !clean.contains('/')
        && !clean.contains('\\')
        && !clean.contains("..")
        && clean
            .chars()
            .all(|c| c.is_alphanumeric() || matches!(c, '.' | '_' | '-' | ' '));
    ok.then(|| clean.to_string())
}

/// 列出全部预存方案（按名字排序；目录不存在就是空列表，不是错误）。
pub fn list_schemes() -> Vec<Scheme> {
    let Some(dir) = scheme_dir() else {
        return Vec::new();
    };
    let Ok(entries) = std::fs::read_dir(&dir) else {
        return Vec::new();
    };
    let mut out: Vec<Scheme> = entries
        .flatten()
        .filter_map(|e| {
            let path = e.path();
            if path.extension().and_then(|s| s.to_str()) != Some("json") {
                return None;
            }
            let name = path.file_stem()?.to_string_lossy().to_string();
            let keys = std::fs::read_to_string(&path)
                .ok()
                .and_then(|raw| serde_json::from_str::<KeyMap>(&raw).ok())
                .map(|map| map.len());
            Some(Scheme {
                path: path.display().to_string(),
                name,
                keys,
            })
        })
        .collect();
    out.sort_by(|a, b| a.name.cmp(&b.name));
    out
}

/// 删掉一个预存方案。
pub fn delete_scheme(name: &str) -> Result<(), String> {
    let path = scheme_file(name).ok_or("方案名不合法")?;
    std::fs::remove_file(&path).map_err(|e| format!("删除失败：{e}"))
}

/// 判出的手势。
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Gesture {
    Click,
    Double,
    Long,
}

/// 单个键在手势机里的状态。
#[derive(Debug)]
enum State {
    /// 按住中；`long_fired` = 长按已到点判出，松开时不再补单击。
    Down { t0: Instant, long_fired: bool },
    /// 已松开，等可能的第二次按下。
    AwaitSecond { released_at: Instant },
}

/// 三槽手势判定器。由读线程按读超时节拍驱动（[`tick`]），长按到点与单击窗到期都靠它。
#[derive(Default)]
pub struct GestureTracker {
    keys: BTreeMap<RemoteButton, State>,
}

impl GestureTracker {
    /// 按下。双击的第二次按下当场判出双击；其余情况只记状态。
    pub fn press(&mut self, button: RemoteButton, now: Instant) -> Option<Gesture> {
        if matches!(self.keys.get(&button), Some(State::AwaitSecond { .. })) {
            self.keys.remove(&button);
            return Some(Gesture::Double);
        }
        self.keys.insert(
            button,
            State::Down {
                t0: now,
                long_fired: false,
            },
        );
        None
    }

    /// 松开。长按已判出就到此为止；否则开双击窗等第二次。
    pub fn release(&mut self, button: RemoteButton, now: Instant) -> Option<Gesture> {
        match self.keys.get(&button) {
            Some(State::Down {
                long_fired: true, ..
            }) => {
                self.keys.remove(&button);
            }
            Some(State::Down { .. }) => {
                self.keys
                    .insert(button, State::AwaitSecond { released_at: now });
            }
            _ => {}
        }
        None
    }

    /// 节拍：长按到点判长按，双击窗到期判单击。
    pub fn tick(&mut self, now: Instant) -> Vec<(RemoteButton, Gesture)> {
        let mut fired = Vec::new();
        for (button, state) in self.keys.iter_mut() {
            match state {
                State::Down { t0, long_fired } => {
                    let hold = Duration::from_millis(LONG_MS.load(Ordering::Relaxed));
                    if !*long_fired && now.duration_since(*t0) >= hold {
                        *long_fired = true;
                        fired.push((*button, Gesture::Long));
                    }
                }
                State::AwaitSecond { released_at } => {
                    let window = Duration::from_millis(DOUBLE_MS.load(Ordering::Relaxed));
                    if now.duration_since(*released_at) >= window {
                        fired.push((*button, Gesture::Click));
                    }
                }
            }
        }
        for (button, _) in &fired {
            self.keys.remove(button);
        }
        fired
    }

    /// 断连/重开时清空，不留半截手势。
    pub fn clear(&mut self) {
        self.keys.clear();
    }
}

/// 查该手势槽绑了什么。没绑槽的键一律不接管。
pub fn lookup(map: &KeyMap, button: RemoteButton, gesture: Gesture) -> Option<&Action> {
    map.get(&button)
        .filter(|s| !s.is_empty())
        .and_then(|s| s.slot(gesture))
}

/// 该键是否任一槽有绑定（独占模式据此分流：有绑定走手势驱动，无绑定按原生回注）。
pub fn has_bindings(map: &KeyMap, button: RemoteButton) -> bool {
    map.get(&button).is_some_and(|s| !s.is_empty())
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::time::Duration;

    #[test]
    fn timing_clamps_to_the_allowed_range() {
        assert_eq!(
            clamp_timing(Timing {
                double_ms: 1,
                long_ms: 99_999,
            }),
            Timing {
                double_ms: DOUBLE_MIN,
                long_ms: LONG_MAX,
            }
        );
        assert_eq!(clamp_timing(Timing::default()), Timing::default());
    }

    #[test]
    fn scheme_names_that_would_escape_the_dir_are_rejected() {
        assert_eq!(scheme_slug(" 我的方案 ").as_deref(), Some("我的方案"));
        assert_eq!(scheme_slug("../evil").as_deref(), None);
        assert_eq!(scheme_slug("a/b").as_deref(), None);
        assert_eq!(scheme_slug(".hidden").as_deref(), None);
        assert_eq!(scheme_slug("   ").as_deref(), None);
    }

    fn esc() -> Action {
        Action::Shortcut { key: 53, mods: 0 }
    }

    fn map_with(click: Action, double: Action, long: Action) -> KeyMap {
        [(
            RemoteButton::Ok,
            Slots {
                click: Some(click),
                double: Some(double),
                long: Some(long),
            },
        )]
        .into_iter()
        .collect()
    }

    #[test]
    fn single_click_settles_after_the_double_window() {
        let mut t = GestureTracker::default();
        let t0 = Instant::now();
        assert_eq!(t.press(RemoteButton::Ok, t0), None);
        assert_eq!(
            t.release(RemoteButton::Ok, t0 + Duration::from_millis(80)),
            None
        );
        // 窗内没等到第二次 → 结算单击
        assert_eq!(
            t.tick(t0 + Duration::from_millis(400)),
            vec![(RemoteButton::Ok, Gesture::Click)]
        );
    }

    #[test]
    fn second_press_inside_the_window_is_a_double() {
        let mut t = GestureTracker::default();
        let t0 = Instant::now();
        t.press(RemoteButton::Ok, t0);
        t.release(RemoteButton::Ok, t0 + Duration::from_millis(60));
        assert_eq!(
            t.press(RemoteButton::Ok, t0 + Duration::from_millis(150)),
            Some(Gesture::Double)
        );
        // 双击已判出，之后的节拍不该再补一次单击
        assert!(t.tick(t0 + Duration::from_millis(900)).is_empty());
    }

    #[test]
    fn long_hold_fires_at_the_threshold_without_waiting_for_release() {
        let mut t = GestureTracker::default();
        let t0 = Instant::now();
        t.press(RemoteButton::Ok, t0);
        assert_eq!(
            t.tick(t0 + Duration::from_millis(600)),
            vec![(RemoteButton::Ok, Gesture::Long)]
        );
        // 长按判出后松开，不再补单击
        assert_eq!(
            t.release(RemoteButton::Ok, t0 + Duration::from_millis(900)),
            None
        );
        assert!(t.tick(t0 + Duration::from_millis(1500)).is_empty());
    }

    #[test]
    fn only_bound_slots_fire() {
        let map = map_with(esc(), esc(), esc());
        assert!(lookup(&map, RemoteButton::Ok, Gesture::Click).is_some());
        assert!(lookup(&map, RemoteButton::Up, Gesture::Click).is_none());
        let empty: KeyMap = [(RemoteButton::Back, Slots::default())]
            .into_iter()
            .collect();
        assert!(lookup(&empty, RemoteButton::Back, Gesture::Click).is_none());
    }

    #[test]
    fn app_table_paths_are_sanitized_and_overlay_replaces_per_key() {
        assert_eq!(
            sanitize("com.mitchellh.ghostty").as_deref(),
            Some("com.mitchellh.ghostty")
        );
        assert_eq!(sanitize("../evil").as_deref(), Some("evil"));
        assert_eq!(sanitize(""), None);
        assert_eq!(sanitize(".."), None);
        let path = table_file("com.apple.Terminal").unwrap();
        assert!(path.ends_with("tables/com.apple.Terminal.json"), "{path:?}");

        let mut default: KeyMap = BTreeMap::new();
        default.insert(
            RemoteButton::Up,
            Slots {
                click: Some(Action::OpenApp {
                    name: "A".into(),
                    bundle_id: None,
                }),
                double: Some(Action::OpenApp {
                    name: "B".into(),
                    bundle_id: None,
                }),
                long: None,
            },
        );
        default.insert(
            RemoteButton::Ok,
            Slots {
                click: Some(Action::OpenApp {
                    name: "C".into(),
                    bundle_id: None,
                }),
                ..Default::default()
            },
        );
        let mut app: KeyMap = BTreeMap::new();
        // 专属表只写 Up，且把 double 显式清空
        app.insert(
            RemoteButton::Up,
            Slots {
                click: Some(Action::OpenApp {
                    name: "D".into(),
                    bundle_id: None,
                }),
                ..Default::default()
            },
        );
        let merged = overlay(&default, &app);
        assert_eq!(merged.len(), 2, "没写到的键要原样留着");
        assert_eq!(
            merged[&RemoteButton::Up].click,
            Some(Action::OpenApp {
                name: "D".into(),
                bundle_id: None
            })
        );
        assert_eq!(
            merged[&RemoteButton::Up].double,
            None,
            "专属表写了这个键就整体覆盖"
        );
        assert_eq!(
            merged[&RemoteButton::Ok].click,
            Some(Action::OpenApp {
                name: "C".into(),
                bundle_id: None
            })
        );
    }

    #[test]
    fn a_table_writes_and_reads_back_by_path() {
        let dir = std::env::temp_dir().join(format!("rw-table-{}", std::process::id()));
        let path = dir.join("tables").join("com.example.app.json");
        let raw = r#"{"ok":{"click":{"kind":"text","text":"继续"}}}"#;
        // 专属表可能还没目录：落盘要顺手把 tables/ 建出来
        let map = save_at(path.clone(), raw).expect("按路径落盘");
        assert_eq!(map.len(), 1);
        let file = read_at(path.clone());
        assert!(file.exists);
        assert_eq!(file.raw, raw);
        // 坏 JSON 只报错，不许把在用的好表盖掉
        assert!(save_at(path.clone(), "{ 坏 }").is_err());
        assert_eq!(read_at(path.clone()).raw, raw);
        // 没建过的表回一份骨架，页面据此从空表开始写
        let missing = read_at(dir.join("nope.json"));
        assert!(!missing.exists);
        assert_eq!(missing.raw, "{}");
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn mapping_file_shape_round_trips() {
        let json = r#"{"ok":{"click":{"kind":"text","text":"hi"},"long":{"kind":"openApp","name":"TextEdit"}}}"#;
        let map: KeyMap = serde_json::from_str(json).unwrap();
        assert_eq!(
            lookup(&map, RemoteButton::Ok, Gesture::Long),
            Some(&Action::OpenApp {
                name: "TextEdit".into(),
                bundle_id: None,
            })
        );
        assert_eq!(lookup(&map, RemoteButton::Ok, Gesture::Double), None);
        // S27 新形状：带 bundleId 的 openApp 照常解（老表没这个字段也不炸）。
        let map: KeyMap =
            serde_json::from_str(r#"{"ok":{"click":{"kind":"openApp","name":"TextEdit","bundleId":"com.apple.TextEdit"}}}"#)
                .unwrap();
        assert_eq!(
            lookup(&map, RemoteButton::Ok, Gesture::Click),
            Some(&Action::OpenApp {
                name: "TextEdit".into(),
                bundle_id: Some("com.apple.TextEdit".into()),
            })
        );
    }

    #[test]
    fn duplicate_macro_or_shortcut_is_rejected() {
        let dup_macro = r#"{"ok":{"click":{"kind":"macro","id":"m1"}},"up":{"double":{"kind":"macro","id":"m1"}}}"#;
        assert!(find_conflict(&serde_json::from_str::<KeyMap>(dup_macro).unwrap()).is_some());
        let dup_sc = r#"{"ok":{"click":{"kind":"shortcut","key":4,"mods":8}},"up":{"long":{"kind":"shortcut","key":4,"mods":8}}}"#;
        assert!(find_conflict(&serde_json::from_str::<KeyMap>(dup_sc).unwrap()).is_some());
        // 非唯一动作重复是合法配置
        let ok = r#"{"ok":{"click":{"kind":"text","text":"hi"}},"up":{"click":{"kind":"text","text":"hi"}}}"#;
        assert_eq!(
            find_conflict(&serde_json::from_str::<KeyMap>(ok).unwrap()),
            None
        );

        // 落盘兜底：冲突表整份拒绝，好表原样保留（后端最后一道闸）。
        let dir = std::env::temp_dir().join(format!("rw-conflict-{}", std::process::id()));
        let path = dir.join("mapping.json");
        let good = r#"{"ok":{"click":{"kind":"text","text":"hi"}}}"#;
        save_at(path.clone(), good).expect("无冲突表应落盘");
        assert!(save_at(path.clone(), dup_macro).is_err());
        assert_eq!(read_at(path.clone()).raw, good);
        let _ = std::fs::remove_dir_all(&dir);
    }
}
