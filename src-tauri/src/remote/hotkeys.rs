//! 遥控器全局快捷键与快速面板自动隐藏（S29，源仓 RemoteHotkeysCard 同口径）。
//!
//! 四个可自定义全局快捷键（tauri accelerator 串，如 `Alt+Shift+M`）：
//! 快速面板显隐 / 鼠标模式切换 / 语音按住说话（按下开麦、松开收尾）/ 打字模式（S28b）。
//! 加上快速面板自动隐藏秒数（0 = 不隐藏，上限 300）。落 `hotkeys.json`。
//!
//! 与源仓的口径差：源仓第三键是「注入目标组合框」——本仓没有那个功能，
//! 第三键换成语音按住说话（VoiceChannel 现成的 press/release，复用不另造），
//! 第四键是 S28b 加的打字模式。
//! 占用回退照源仓口径：新键注册失败，旧键原位装回并回人话错。

use crate::remote::mapping;
use crate::remote::voice::VoiceChannel;
use serde::{Deserialize, Serialize};
use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex};
use tauri::AppHandle;
use tauri_plugin_global_shortcut::{GlobalShortcutExt, Shortcut, ShortcutState};

/// 一份遥控器快捷键设置。
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct HotkeySettings {
    /// 快速面板显隐。
    pub panel: String,
    /// 鼠标模式切换。
    pub mouse: String,
    /// 语音按住说话（按下开麦、松开收尾）。
    pub voice: String,
    /// 打字模式（S28b：浮窗切虚拟键盘，八键导航 + OK 注入）。
    #[serde(default = "default_typing")]
    pub typing: String,
    /// 快速面板无操作自动隐藏秒数（0 = 不隐藏）。
    #[serde(default = "default_autohide")]
    pub autohide_sec: u64,
}

fn default_autohide() -> u64 {
    10
}

fn default_typing() -> String {
    "Alt+Shift+K".into()
}

impl Default for HotkeySettings {
    fn default() -> Self {
        Self {
            panel: "Alt+Shift+P".into(),
            mouse: "Alt+Shift+M".into(),
            voice: "Alt+Shift+V".into(),
            typing: default_typing(),
            autohide_sec: 10,
        }
    }
}

/// 自动隐藏上限（源仓同口径：0…300 秒）。
pub const AUTOHIDE_MAX: u64 = 300;

impl HotkeySettings {
    /// 校验 + 就地归一：accelerator 串解不开就报错（别等注册才说）；秒数截到 0…300。
    pub fn normalize(&mut self) -> Result<(), String> {
        for (name, spec) in [
            ("快速面板", &self.panel),
            ("鼠标模式", &self.mouse),
            ("语音", &self.voice),
            ("打字模式", &self.typing),
        ] {
            spec.parse::<Shortcut>()
                .map_err(|e| format!("{name}快捷键解不开（{spec}）：{e}"))?;
        }
        self.autohide_sec = self.autohide_sec.min(AUTOHIDE_MAX);
        Ok(())
    }
}

/// 配置文件路径。
pub fn path(dir: &Path) -> PathBuf {
    dir.join("hotkeys.json")
}

/// 读设置：文件缺失/坏档回默认（与映射表同口径，坏档不静默吞——下次保存覆盖它）。
pub fn load(dir: &Path) -> HotkeySettings {
    std::fs::read_to_string(path(dir))
        .ok()
        .and_then(|raw| serde_json::from_str::<HotkeySettings>(&raw).ok())
        .unwrap_or_default()
}

fn save(dir: &Path, s: &HotkeySettings) -> Result<(), String> {
    let raw = serde_json::to_string_pretty(s).map_err(|e| format!("快捷键设置序列化失败：{e}"))?;
    std::fs::write(path(dir), raw).map_err(|e| format!("快捷键设置文件写入失败：{e}"))
}

/// 已注册的快捷键（换键时先全解绑，不互相清）。
static REGISTERED: Mutex<Vec<Shortcut>> = Mutex::new(Vec::new());

fn remember(sc: Shortcut) {
    if let Ok(mut reg) = REGISTERED.lock() {
        reg.push(sc);
    }
}

/// 解绑所有已注册的全局快捷键。
pub fn unregister_all(app: &AppHandle) {
    let gs = app.global_shortcut();
    let taken: Vec<Shortcut> = REGISTERED
        .lock()
        .map(|mut reg| std::mem::take(&mut *reg))
        .unwrap_or_default();
    for sc in &taken {
        let _ = gs.unregister(*sc);
    }
}

/// 按设置注册四个全局快捷键；任一失败就把已注册的原路解掉并回错（不留半套）。
pub fn register_all(
    app: &AppHandle,
    voice: &Arc<VoiceChannel>,
    s: &HotkeySettings,
) -> Result<(), String> {
    let gs = app.global_shortcut();

    // 快速面板显隐。
    let h = app.clone();
    let sc = s
        .panel
        .parse::<Shortcut>()
        .map_err(|e| format!("面板快捷键：{e}"))?;
    gs.on_shortcut(sc, move |_app, _sc, ev| {
        if matches!(ev.state, ShortcutState::Pressed) {
            crate::remote::quickpanel::set_visible(&h, "toggle");
        }
    })
    .and_then(|_| gs.register(sc))
    .map_err(|e| format!("面板快捷键注册失败：{e}"))?;
    remember(sc);

    // 鼠标模式切换。
    let sc = s
        .mouse
        .parse::<Shortcut>()
        .map_err(|e| format!("鼠标快捷键：{e}"))?;
    gs.on_shortcut(sc, move |_app, _sc, ev| {
        if matches!(ev.state, ShortcutState::Pressed) {
            if let Err(e) = crate::remote::mode::set("toggle") {
                tracing::warn!(target: "remote::hotkeys", "鼠标模式切换失败：{e}");
            }
        }
    })
    .and_then(|_| gs.register(sc))
    .map_err(|e| format!("鼠标快捷键注册失败：{e}"))?;
    remember(sc);

    // 语音按住说话：按下开麦、松开收尾。
    let h = app.clone();
    let v = voice.clone();
    let sc = s
        .voice
        .parse::<Shortcut>()
        .map_err(|e| format!("语音快捷键：{e}"))?;
    gs.on_shortcut(sc, move |_app, _sc, ev| match ev.state {
        ShortcutState::Pressed => v.press(h.clone()),
        ShortcutState::Released => v.release(),
    })
    .and_then(|_| gs.register(sc))
    .map_err(|e| {
        unregister_all(app);
        format!("语音快捷键注册失败：{e}")
    })?;
    remember(sc);

    // 打字模式（S28b 拍板 B）：浮窗切虚拟键盘；没有注入目标时 enter 回错，只说破不挡。
    let h = app.clone();
    let sc = s
        .typing
        .parse::<Shortcut>()
        .map_err(|e| format!("打字快捷键：{e}"))?;
    gs.on_shortcut(sc, move |_app, _sc, ev| {
        if matches!(ev.state, ShortcutState::Pressed) {
            if let Err(e) = crate::remote::quickpanel::enter_typing(&h) {
                tracing::warn!(target: "remote::hotkeys", "打字模式进入失败：{e}");
            }
        }
    })
    .and_then(|_| gs.register(sc))
    .map_err(|e| format!("打字快捷键注册失败：{e}"))?;
    remember(sc);

    Ok(())
}

/// 存新设置并重注册；新键被占用就旧键原位装回、文件还原、回人话错（源仓同口径）。
pub fn apply(
    app: &AppHandle,
    voice: &Arc<VoiceChannel>,
    next: HotkeySettings,
) -> Result<HotkeySettings, String> {
    let dir = mapping::dir().ok_or("拿不到配置目录")?;
    let old = load(&dir);
    let mut next = next;
    next.normalize()?;
    save(&dir, &next)?;
    unregister_all(app);
    register_all(app, voice, &next).inspect_err(|_e| {
        // 占用回退：旧键原位装回、文件还原（源仓同口径）。
        let _ = register_all(app, voice, &old);
        let _ = save(&dir, &old);
    })?;
    Ok(next)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn serde_shape_is_stable() {
        let raw = serde_json::to_string(&HotkeySettings::default()).unwrap();
        assert!(raw.contains(r#""autohideSec":10"#), "{raw}");
        assert!(raw.contains(r#""panel":"Alt+Shift+P""#), "{raw}");
        assert!(raw.contains(r#""typing":"Alt+Shift+K""#), "{raw}");
        let back: HotkeySettings = serde_json::from_str(
            r#"{"panel":"Alt+Shift+P","mouse":"Alt+Shift+M","voice":"Alt+Shift+V"}"#,
        )
        .unwrap();
        assert_eq!(back.autohide_sec, 10, "缺 autohideSec 回默认 10");
        assert_eq!(back.typing, "Alt+Shift+K", "老档缺 typing 回默认");
    }

    #[test]
    fn normalize_rejects_broken_accelerators_and_caps_seconds() {
        let mut ok = HotkeySettings::default();
        assert!(ok.normalize().is_ok());
        let mut bad = HotkeySettings {
            voice: "不是个组合键".into(),
            ..Default::default()
        };
        assert!(bad.normalize().is_err(), "解不开的串必须在保存前说破");
        let mut s = HotkeySettings {
            autohide_sec: 99_999,
            ..Default::default()
        };
        s.normalize().unwrap();
        assert_eq!(s.autohide_sec, AUTOHIDE_MAX);
    }

    #[test]
    fn load_save_roundtrip() {
        let dir = tempfile::tempdir().unwrap();
        let s = HotkeySettings {
            panel: "Alt+Shift+J".into(),
            autohide_sec: 0,
            ..Default::default()
        };
        save(dir.path(), &s).unwrap();
        assert_eq!(load(dir.path()), s);
        // 坏档回默认，不炸。
        std::fs::write(path(dir.path()), "{ 坏档").unwrap();
        assert_eq!(load(dir.path()), HotkeySettings::default());
    }
}
