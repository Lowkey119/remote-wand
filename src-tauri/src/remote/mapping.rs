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
use std::time::{Duration, Instant};

/// 双击窗：松开后再等这么久，没有第二次按下就结算成单击。
pub const DOUBLE_WINDOW: Duration = Duration::from_millis(300);
/// 长按阈值：按住到点即判长按（不等松开）。
pub const LONG_HOLD: Duration = Duration::from_millis(550);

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
fn dir() -> Option<std::path::PathBuf> {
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

/// 校验并落盘到指定路径（默认表与专属表同一套写法）。
pub fn save_at(path: std::path::PathBuf, raw: &str) -> Result<KeyMap, String> {
    let map: KeyMap = serde_json::from_str(raw).map_err(|e| format!("映射表格式不对：{e}"))?;
    if let Some(dir) = path.parent() {
        std::fs::create_dir_all(dir).map_err(|e| format!("建目录失败：{e}"))?;
    }
    // 先写临时文件再改名：写一半断电不会把在用的表变成半截 JSON。
    let tmp = path.with_extension("json.tmp");
    std::fs::write(&tmp, raw).map_err(|e| format!("写入失败：{e}"))?;
    std::fs::rename(&tmp, &path).map_err(|e| format!("替换失败：{e}"))?;
    tracing::info!(target: "remote::mapping", path = %path.display(), keys = map.len(), "映射表已保存并热加载");
    Ok(map)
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
                    if !*long_fired && now.duration_since(*t0) >= LONG_HOLD {
                        *long_fired = true;
                        fired.push((*button, Gesture::Long));
                    }
                }
                State::AwaitSecond { released_at } => {
                    if now.duration_since(*released_at) >= DOUBLE_WINDOW {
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

#[cfg(test)]
mod tests {
    use super::*;
    use std::time::Duration;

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
                click: Some(Action::OpenApp { name: "A".into() }),
                double: Some(Action::OpenApp { name: "B".into() }),
                long: None,
            },
        );
        default.insert(
            RemoteButton::Ok,
            Slots {
                click: Some(Action::OpenApp { name: "C".into() }),
                ..Default::default()
            },
        );
        let mut app: KeyMap = BTreeMap::new();
        // 专属表只写 Up，且把 double 显式清空
        app.insert(
            RemoteButton::Up,
            Slots {
                click: Some(Action::OpenApp { name: "D".into() }),
                ..Default::default()
            },
        );
        let merged = overlay(&default, &app);
        assert_eq!(merged.len(), 2, "没写到的键要原样留着");
        assert_eq!(
            merged[&RemoteButton::Up].click,
            Some(Action::OpenApp { name: "D".into() })
        );
        assert_eq!(
            merged[&RemoteButton::Up].double,
            None,
            "专属表写了这个键就整体覆盖"
        );
        assert_eq!(
            merged[&RemoteButton::Ok].click,
            Some(Action::OpenApp { name: "C".into() })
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
                name: "TextEdit".into()
            })
        );
        assert_eq!(lookup(&map, RemoteButton::Ok, Gesture::Double), None);
    }
}
