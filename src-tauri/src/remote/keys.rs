//! 报告解码与边沿检测：HID 报告 → usage 集 → 逻辑键的按下/释放。
//!
//! 口径来自旧仓真机实测（只读参考，不复制代码）：小米这类 BLE 遥控器把按键塞进
//! 键盘接口，报告是 `report_id` + 小端 u16 usage 对，`0` 是空槽；音量/返回走的是
//! 设备自定义 usage，不是标准 Consumer 页。

use std::time::Duration;

use serde::{Deserialize, Serialize};

/// 逻辑键（键表值域）。新增键在这里加，档案键表里给 usage。
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, PartialOrd, Ord, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub enum RemoteButton {
    Up,
    Down,
    Left,
    Right,
    Ok,
    Back,
    Home,
    Menu,
    Power,
    VolumeUp,
    VolumeDown,
    Tv,
    /// 语音键（麦克风）。第一版语音走系统转写，本切片只保证收得到。
    Mic,
}

impl RemoteButton {
    /// 稳定 id（与 serde 名一致：映射表文件里就是这个串）。页面拿它当键表主键。
    pub fn id(self) -> &'static str {
        match self {
            Self::Up => "up",
            Self::Down => "down",
            Self::Left => "left",
            Self::Right => "right",
            Self::Ok => "ok",
            Self::Back => "back",
            Self::Home => "home",
            Self::Menu => "menu",
            Self::Power => "power",
            Self::VolumeUp => "volumeUp",
            Self::VolumeDown => "volumeDown",
            Self::Tv => "tv",
            Self::Mic => "mic",
        }
    }

    /// 全部逻辑键（页面键表的兜底全集：还没连上设备时按这份画）。
    pub const ALL: [Self; 13] = [
        Self::Power,
        Self::Up,
        Self::Left,
        Self::Ok,
        Self::Right,
        Self::Down,
        Self::Back,
        Self::Home,
        Self::Menu,
        Self::VolumeUp,
        Self::VolumeDown,
        Self::Tv,
        Self::Mic,
    ];

    /// 日志用的中文名。页面 i18n 随设置界面切片进，这里先服务日志。
    pub fn label(self) -> &'static str {
        match self {
            Self::Up => "上",
            Self::Down => "下",
            Self::Left => "左",
            Self::Right => "右",
            Self::Ok => "确认",
            Self::Back => "返回",
            Self::Home => "主页",
            Self::Menu => "菜单",
            Self::Power => "电源",
            Self::VolumeUp => "音量+",
            Self::VolumeDown => "音量-",
            Self::Tv => "TV",
            Self::Mic => "语音",
        }
    }
}

/// 页面键表的一项：`id` 即映射表里的键名，`label` 是人话名。
#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
pub struct KeyInfo {
    pub id: &'static str,
    pub label: &'static str,
}

/// 某份档案的键表（页面据此只画这台设备真有的键）。
pub fn infos(keys: &[(u16, RemoteButton)]) -> Vec<KeyInfo> {
    keys.iter()
        .map(|(_, b)| KeyInfo {
            id: b.id(),
            label: b.label(),
        })
        .collect()
}

/// 全部逻辑键（未连设备时的兜底键表）。
pub fn all_infos() -> Vec<KeyInfo> {
    RemoteButton::ALL
        .iter()
        .map(|b| KeyInfo {
            id: b.id(),
            label: b.label(),
        })
        .collect()
}

/// 一条按键边沿事件：`button` 为 `None` = 键表里还没有这个 usage（未知键，照实上报）。
#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct KeyEdge {
    /// `press` / `release`
    pub edge: &'static str,
    pub usage: String,
    pub button: Option<&'static str>,
    pub profile: &'static str,
    /// 毫秒级 Unix 时间戳，页面按它排序。
    pub at: u64,
}

/// 解一条键盘报告：报告号不对或长度不是整对就返回 `None`（可能是语音帧，交给别的通道）。
pub fn parse_usages(want_report: u8, report_id: u8, payload: &[u8]) -> Option<Vec<u16>> {
    if report_id != want_report || !payload.len().is_multiple_of(2) {
        return None;
    }
    let mut out: Vec<u16> = Vec::with_capacity(payload.len() / 2);
    for pair in payload.as_chunks::<2>().0 {
        let usage = u16::from_le_bytes(*pair);
        if usage != 0 && !out.contains(&usage) {
            out.push(usage);
        }
    }
    Some(out)
}

/// 把「当前按住的 usage 快照」差分成 (新按下, 释放)。
/// 按 usage 而非逻辑键记账：两个 usage 映到同一键时不会互相吞边沿。
#[derive(Default)]
pub struct EdgeTracker {
    active: Vec<u16>,
}

impl EdgeTracker {
    pub fn apply(&mut self, pressed: &[u16]) -> (Vec<u16>, Vec<u16>) {
        let down: Vec<u16> = pressed
            .iter()
            .copied()
            .filter(|u| !self.active.contains(u))
            .collect();
        let up: Vec<u16> = self
            .active
            .iter()
            .copied()
            .filter(|u| !pressed.contains(u))
            .collect();
        self.active = pressed.to_vec();
        (down, up)
    }

    /// 断连/重开时清空，不留残影按键。
    pub fn clear(&mut self) {
        self.active.clear();
    }
}

pub(crate) fn now_millis() -> u64 {
    std::time::UNIX_EPOCH
        .elapsed()
        .map(|d| d.as_millis() as u64)
        .unwrap_or_default()
}

/// 键的原生事件形状（旧仓真机实测口径）。
///
/// 独占模式下系统收不到任何事件，未绑键按它回注等价事件；
/// 共享模式下它是设备级改写表（powermap）中和与否的判定依据。
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum NativeEvent {
    /// CGEvent 虚拟键码（Return/arrows/home/menu/F20…）。
    Keyboard(u16),
    /// NSEvent systemDefined（媒体键）：0=音量+ 1=音量- 2=静音。
    SystemKey(u8),
    /// 没有原生事件：back 键（usage 0xF1）在系统侧本就不出事件，回注 = 无动作。
    None,
}

/// 键 → 原生事件（kVK 表与旧仓同源，别凭键名猜）。
///
/// power 记 90（F20）：共享模式设备级改写（0x66→F20）生效后系统侧就是 F20；
/// 独占模式同样注 F20（无害占位，绝不注电源事件）。
pub fn native_event(button: RemoteButton) -> NativeEvent {
    match button {
        RemoteButton::Ok => NativeEvent::Keyboard(36),
        RemoteButton::Tv => NativeEvent::Keyboard(10),
        RemoteButton::Home => NativeEvent::Keyboard(115),
        RemoteButton::Right => NativeEvent::Keyboard(124),
        RemoteButton::Left => NativeEvent::Keyboard(123),
        RemoteButton::Down => NativeEvent::Keyboard(125),
        RemoteButton::Up => NativeEvent::Keyboard(126),
        RemoteButton::Menu => NativeEvent::Keyboard(110),
        RemoteButton::Power => NativeEvent::Keyboard(90),
        RemoteButton::VolumeUp => NativeEvent::SystemKey(0),
        RemoteButton::VolumeDown => NativeEvent::SystemKey(1),
        // mic 没有可回注的系统键——它的语义在语音会话里，不在按键上（归宿随 S12 进）。
        RemoteButton::Back | RemoteButton::Mic => NativeEvent::None,
    }
}

/// 连发首发延迟：按住 350 ms 后才开始重复（旧仓 HIDRemoteTiming.repeatStart）。
pub const REPEAT_START: Duration = Duration::from_millis(350);

/// 该键的连发间隔；None = 不连发。方向/音量 100 ms，back 50 ms（旧仓口径）。
pub fn repeat_interval(button: RemoteButton) -> Option<Duration> {
    match button {
        RemoteButton::Up
        | RemoteButton::Down
        | RemoteButton::Left
        | RemoteButton::Right
        | RemoteButton::VolumeUp
        | RemoteButton::VolumeDown => Some(Duration::from_millis(100)),
        RemoteButton::Back => Some(Duration::from_millis(50)),
        _ => None,
    }
}

/// 长按连发状态机（只在独占模式有意义：独占后系统不会替我们重复注入）。
///
/// 调用方负责按下瞬间的首发注入；本闸门只排后续：首发在 press + 350 ms，
/// 之后每 repeat_interval 一发。`tick` 由读线程按节拍驱动，每 tick 每键至多一发，
/// 防止卡顿后事件风暴。
#[derive(Default)]
pub struct RepeatGate {
    holding: Vec<(RemoteButton, std::time::Instant)>,
}

impl RepeatGate {
    /// 记录按下（首发由调用方注入，这里只排首发到期时间）。
    pub fn press(&mut self, button: RemoteButton, now: std::time::Instant) {
        if repeat_interval(button).is_some() && !self.holding.iter().any(|(b, _)| *b == button) {
            self.holding.push((button, now + REPEAT_START));
        }
    }

    pub fn release(&mut self, button: RemoteButton) {
        self.holding.retain(|(b, _)| *b != button);
    }

    /// 断连/重开整体取消在途连发。
    pub fn clear(&mut self) {
        self.holding.clear();
    }

    /// 此刻到期的连发键（调用方逐键回注一发）。
    pub fn tick(&mut self, now: std::time::Instant) -> Vec<RemoteButton> {
        let mut out = Vec::new();
        for (b, next_due) in self.holding.iter_mut() {
            if *next_due <= now {
                out.push(*b);
                if let Some(iv) = repeat_interval(*b) {
                    *next_due = now + iv;
                }
            }
        }
        out
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn parses_le_usage_pairs_and_drops_empty_slots() {
        // report 1: [上 0x52, 空槽, 音量+ 0x0080]
        let got = parse_usages(1, 1, &[0x52, 0x00, 0x00, 0x00, 0x80, 0x00]).unwrap();
        assert_eq!(got, vec![0x52, 0x80]);
    }

    #[test]
    fn rejects_wrong_report_id_and_odd_length() {
        assert_eq!(parse_usages(1, 2, &[0x52, 0x00]), None);
        assert_eq!(parse_usages(1, 1, &[0x52]), None);
    }

    #[test]
    fn empty_report_releases_everything() {
        let mut t = EdgeTracker::default();
        assert_eq!(t.apply(&[0x28]), (vec![0x28], vec![]));
        assert_eq!(t.apply(&[0x28]), (vec![], vec![]));
        assert_eq!(t.apply(&[]), (vec![], vec![0x28]));
    }

    /// `id()` 是手写的、serde 名是派生的，两者必须一致——页面与映射表文件靠同一个串。
    #[test]
    fn id_matches_serde_name() {
        for b in RemoteButton::ALL {
            let got = serde_json::to_value(b)
                .unwrap()
                .as_str()
                .unwrap()
                .to_string();
            assert_eq!(got, b.id(), "键 {b:?} 的 id 与 serde 名不一致");
        }
    }

    #[test]
    fn clear_forgets_active_usages() {
        let mut t = EdgeTracker::default();
        t.apply(&[0x28]);
        t.clear();
        assert_eq!(t.apply(&[]), (vec![], vec![]));
    }

    /// 回注表逐键核对（旧仓实测口径）：音量走系统键、back/语音没有原生等价。
    /// 方向/确认/主页/菜单的 kVK 一旦改动，独占模式下手感直接错，所以钉死。
    #[test]
    fn native_event_table_matches_hardware() {
        assert_eq!(native_event(RemoteButton::Up), NativeEvent::Keyboard(126));
        assert_eq!(native_event(RemoteButton::Ok), NativeEvent::Keyboard(36));
        assert_eq!(
            native_event(RemoteButton::VolumeUp),
            NativeEvent::SystemKey(0)
        );
        assert_eq!(
            native_event(RemoteButton::VolumeDown),
            NativeEvent::SystemKey(1)
        );
        assert_eq!(native_event(RemoteButton::Back), NativeEvent::None);
        assert_eq!(native_event(RemoteButton::Mic), NativeEvent::None);
        // 电源注 F20 占位，绝不注电源事件
        assert_eq!(native_event(RemoteButton::Power), NativeEvent::Keyboard(90));
    }

    #[test]
    fn repeat_gate_starts_after_initial_delay_then_ticks() {
        use std::time::Instant;
        let mut gate = RepeatGate::default();
        let t0 = Instant::now();
        gate.press(RemoteButton::Up, t0);
        // 首发延迟内不到期
        assert!(gate.tick(t0 + Duration::from_millis(300)).is_empty());
        // 350ms 后到期一发
        assert_eq!(
            gate.tick(t0 + Duration::from_millis(360)),
            vec![RemoteButton::Up]
        );
        // 之后每 100ms 一发
        assert!(gate.tick(t0 + Duration::from_millis(400)).is_empty());
        assert_eq!(
            gate.tick(t0 + Duration::from_millis(470)),
            vec![RemoteButton::Up]
        );
        // 松开后不再连发
        gate.release(RemoteButton::Up);
        assert!(gate.tick(t0 + Duration::from_millis(600)).is_empty());
    }

    #[test]
    fn repeat_only_for_repeatable_keys() {
        assert!(repeat_interval(RemoteButton::Ok).is_none());
        assert!(repeat_interval(RemoteButton::Mic).is_none());
        assert!(repeat_interval(RemoteButton::Back).is_some());
    }
}
