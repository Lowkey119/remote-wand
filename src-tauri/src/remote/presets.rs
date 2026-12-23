//! 内置预置表（S26）：计划里「四张预置表」按 2026-12-22 拍板②③缩到两张——
//! herdr 专用 + ghostty 兜底（t3 code / orca 的表暂不管）。
//!
//! 口径全部有出处，不猜：
//! - herdr 动作走它自己的 socket API（`pane.split` / `pane.focus_direction` /
//!   `agent.list`），三个方法都在真 herdr 0.9.5 活 socket 上验过存在性
//!   （缺参回 invalid_request = 方法在；`agent.list` 回 agent_list）；
//!   连不上时的保底快捷键读 herdr-app `defaults/keys.macos.json`
//!   （⌘D=分右、⌘⇧D=分下、⌥⌘+方向=移焦点），照抄不发明。
//! - ghostty 是通用兜底：按什么送什么——方向键送方向键、确认送回车、返回送 esc。
//! - 两张表的 bundle id 都在本机 Info.plist 验过：dev.herdr.app / com.mitchellh.ghostty。
//!
//! 预置表是那个应用的**基底**（取代默认表），用户自己的 `tables/<bundle-id>.json`
//! 仍盖在预置表上（S5 的换表机制不变）。预置表不绑 power（设备级改写的事）、
//! 不绑音量/语音（媒体与语音通道的事）。

use crate::remote::mapping::KeyMap;

/// herdr 桌面版（本机 Herdr.app 验过）。
pub const HERDR_BUNDLE: &str = "dev.herdr.app";
/// ghostty（本机 Ghostty.app 验过）。
pub const GHOSTTY_BUNDLE: &str = "com.mitchellh.ghostty";
/// herdr 的 TUI 只能跑在终端里，而系统身份只读得到终端——这几个终端 bundle
/// 就是「二级识别」的候选（ghostty 本机确认装着；另两个是常见终端）。
pub const TERMINAL_BUNDLES: [&str; 3] = [
    GHOSTTY_BUNDLE,
    "com.apple.Terminal",
    "com.googlecode.iterm2",
];

/// 前台是不是「可能跑着 herdr TUI」的终端。
pub fn is_terminal_bundle(bundle: Option<&str>) -> bool {
    bundle.is_some_and(|b| TERMINAL_BUNDLES.contains(&b))
}

/// herdr 专用表：方向键移焦点、确认分屏、菜单键查 agent 状态。
/// 键码/修饰出处：kVK——126↑ 125↓ 123← 124→ 36 回车 53 esc 2 D；
/// 修饰位图——⌘=8 ⌥=4 ⇧=2（12=⌥⌘、10=⌘⇧）。保底快捷键抄 herdr-app
/// `defaults/keys.macos.json`：⌘D 分右、⌘⇧D 分下、⌥⌘+方向 移焦点。
const HERDR_JSON: &str = r#"{
  "up":    { "click": { "kind": "herdr", "method": "pane.focus_direction", "params": { "direction": "up" },    "fallback": { "kind": "shortcut", "key": 126, "mods": 12 } } },
  "down":  { "click": { "kind": "herdr", "method": "pane.focus_direction", "params": { "direction": "down" },  "fallback": { "kind": "shortcut", "key": 125, "mods": 12 } } },
  "left":  { "click": { "kind": "herdr", "method": "pane.focus_direction", "params": { "direction": "left" },  "fallback": { "kind": "shortcut", "key": 123, "mods": 12 } } },
  "right": { "click": { "kind": "herdr", "method": "pane.focus_direction", "params": { "direction": "right" }, "fallback": { "kind": "shortcut", "key": 124, "mods": 12 } } },
  "ok":    {
    "click":  { "kind": "herdr", "method": "pane.split", "params": { "direction": "right" }, "fallback": { "kind": "shortcut", "key": 2, "mods": 8 } },
    "double": { "kind": "herdr", "method": "pane.split", "params": { "direction": "down" },  "fallback": { "kind": "shortcut", "key": 2, "mods": 10 } }
  },
  "menu":  { "click": { "kind": "herdr", "method": "agent.list" } }
}"#;

/// ghostty 兜底表：按什么送什么。
const GHOSTTY_JSON: &str = r#"{
  "up":    { "click": { "kind": "shortcut", "key": 126, "mods": 0 } },
  "down":  { "click": { "kind": "shortcut", "key": 125, "mods": 0 } },
  "left":  { "click": { "kind": "shortcut", "key": 123, "mods": 0 } },
  "right": { "click": { "kind": "shortcut", "key": 124, "mods": 0 } },
  "ok":    { "click": { "kind": "shortcut", "key": 36,  "mods": 0 } },
  "back":  { "click": { "kind": "shortcut", "key": 53,  "mods": 0 } }
}"#;

/// 一张预置表：名字（页面显示用）+ 解好的表。
#[derive(Debug, Clone)]
pub struct Preset {
    pub name: &'static str,
    pub map: KeyMap,
}

fn parse(json: &str) -> KeyMap {
    // 与用户表同一条解析路：坏了就空表 + 落日志，绝不拿半张表生效。
    serde_json::from_str(json).unwrap_or_else(|e| {
        tracing::error!(target: "remote::presets", "预置表读坏了，本轮当没有：{e}");
        KeyMap::new()
    })
}

pub fn herdr() -> Preset {
    Preset {
        name: "herdr",
        map: parse(HERDR_JSON),
    }
}

pub fn ghostty() -> Preset {
    Preset {
        name: "ghostty",
        map: parse(GHOSTTY_JSON),
    }
}

/// 前台该用哪张预置表：herdr 桌面版直接命中；终端前台看二级识别结果
/// （herdr TUI 在跑就按 herdr 算，否则 ghostty 前台吃兜底表）。
pub fn for_bundle(bundle: Option<&str>, herdr_in_terminal: bool) -> Option<Preset> {
    let bundle = bundle?;
    if bundle == HERDR_BUNDLE || (herdr_in_terminal && is_terminal_bundle(Some(bundle))) {
        return Some(herdr());
    }
    if bundle == GHOSTTY_BUNDLE {
        return Some(ghostty());
    }
    None
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::remote::actions::Action;
    use crate::remote::keys::RemoteButton;

    /// kVK 键码与修饰位图（与 HERDR_JSON/GHOSTTY_JSON 里的数字同源）。
    const VK_RETURN: u16 = 36;
    const VK_ESCAPE: u16 = 53;
    const VK_D: u16 = 2;
    const VK_UP: u16 = 126;
    const VK_DOWN: u16 = 125;
    const VK_LEFT: u16 = 123;
    const VK_RIGHT: u16 = 124;
    const M_CMD: u8 = 8;
    const M_ALT_CMD: u8 = 8 | 4;
    const M_CMD_SHIFT: u8 = 8 | 2;

    #[test]
    fn both_presets_parse_with_the_user_table_reader() {
        // 与用户表同一条 serde 路：坏一处这里就红，不会拿半张表去生效。
        let herdr = herdr();
        let ghostty = ghostty();
        assert!(!herdr.map.is_empty() && !ghostty.map.is_empty());
        assert!(ghostty.map.values().all(|s| s.click.is_some()));
    }

    #[test]
    fn herdr_preset_binds_verified_methods_with_source_chords() {
        let map = herdr().map;
        let up = map[&RemoteButton::Up].click.as_ref().expect("up 有绑定");
        assert_eq!(
            up,
            &Action::Herdr {
                method: "pane.focus_direction".into(),
                params: serde_json::json!({ "direction": "up" }),
                fallback: Some(Box::new(Action::Shortcut {
                    key: VK_UP,
                    mods: M_ALT_CMD
                })),
            },
            "方向键移焦点：RPC 在前，保底快捷键抄 herdr-app 的 ⌥⌘+方向"
        );
        let ok = &map[&RemoteButton::Ok];
        assert_eq!(
            ok.click,
            Some(Action::Herdr {
                method: "pane.split".into(),
                params: serde_json::json!({ "direction": "right" }),
                fallback: Some(Box::new(Action::Shortcut {
                    key: VK_D,
                    mods: M_CMD
                })),
            }),
            "单击分右屏：RPC 在前，保底抄 herdr-app 的 ⌘D"
        );
        assert_eq!(
            ok.double,
            Some(Action::Herdr {
                method: "pane.split".into(),
                params: serde_json::json!({ "direction": "down" }),
                fallback: Some(Box::new(Action::Shortcut {
                    key: VK_D,
                    mods: M_CMD_SHIFT
                })),
            }),
            "双击分下屏：保底抄 herdr-app 的 ⌘⇧D"
        );
        // 菜单键只查状态：agent.list 没有对应快捷键，herdr 不在线时这个键就是没动作。
        assert_eq!(
            map[&RemoteButton::Menu].click,
            Some(Action::Herdr {
                method: "agent.list".into(),
                params: serde_json::Value::Null,
                fallback: None
            })
        );
        // power / 音量 / 语音不进预置表。
        for btn in [
            RemoteButton::Power,
            RemoteButton::VolumeUp,
            RemoteButton::VolumeDown,
            RemoteButton::Mic,
        ] {
            assert!(!map.contains_key(&btn), "{btn:?} 不该被预置表绑走");
        }
    }

    #[test]
    fn ghostty_preset_sends_what_was_pressed() {
        // 通用兜底：方向键送方向键、确认送回车、返回送 esc，不带修饰。
        let map = ghostty().map;
        for (btn, vk) in [
            (RemoteButton::Up, VK_UP),
            (RemoteButton::Down, VK_DOWN),
            (RemoteButton::Left, VK_LEFT),
            (RemoteButton::Right, VK_RIGHT),
            (RemoteButton::Ok, VK_RETURN),
            (RemoteButton::Back, VK_ESCAPE),
        ] {
            assert_eq!(
                map[&btn].click,
                Some(Action::Shortcut { key: vk, mods: 0 }),
                "{btn:?} 应按什么送什么"
            );
        }
        // power / 音量 / 语音 / 菜单 / 主页不进兜底表。
        for btn in [
            RemoteButton::Power,
            RemoteButton::VolumeUp,
            RemoteButton::VolumeDown,
            RemoteButton::Mic,
            RemoteButton::Menu,
            RemoteButton::Home,
            RemoteButton::Tv,
        ] {
            assert!(!map.contains_key(&btn), "{btn:?} 不该被兜底表绑走");
        }
    }

    #[test]
    fn routing_follows_front_and_secondary_detection() {
        assert_eq!(
            for_bundle(Some(HERDR_BUNDLE), false).map(|p| p.name),
            Some("herdr")
        );
        assert_eq!(
            for_bundle(Some(GHOSTTY_BUNDLE), false).map(|p| p.name),
            Some("ghostty")
        );
        // 二级识别：终端前台 + herdr TUI 在跑 → 按 herdr 算。
        assert_eq!(
            for_bundle(Some(GHOSTTY_BUNDLE), true).map(|p| p.name),
            Some("herdr")
        );
        assert_eq!(
            for_bundle(Some("com.apple.Terminal"), true).map(|p| p.name),
            Some("herdr")
        );
        // 终端前台但 herdr 没跑：只有 ghostty 吃兜底表。
        assert!(for_bundle(Some("com.apple.Terminal"), false).is_none());
        assert!(for_bundle(Some("com.other.app"), true).is_none());
        assert!(for_bundle(None, true).is_none());
    }

    #[test]
    fn user_table_overrides_the_preset_base() {
        // S5 的换表机制不变：用户专属表盖在预置表基底上。
        let base = herdr().map;
        let user: KeyMap =
            serde_json::from_str(r#"{ "up": { "click": { "kind": "text", "text": "x" } } }"#)
                .unwrap();
        let merged = crate::remote::mapping::overlay(&base, &user);
        assert_eq!(
            merged[&RemoteButton::Up].click,
            Some(Action::Text { text: "x".into() }),
            "用户表赢"
        );
        // 用户没碰的键保留预置表。
        assert!(merged[&RemoteButton::Right].click.is_some());
    }
}
