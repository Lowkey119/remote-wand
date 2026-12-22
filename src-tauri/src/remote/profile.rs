//! 设备档案：认领（VID/PID + 广播名）、报告格式、键表。
//!
//! 一款遥控器一条档案，键表与报告格式都由档案给——不跨档案查 usage，
//! 否则第二台设备接进来就会互相污染（旧仓踩过的口径）。

use crate::remote::keys::RemoteButton;

/// 报告格式：`KeyboardLe16` = `report_id` + 小端 u16 usage 对（小米系）。
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ReportFormat {
    KeyboardLe16 { report_id: u8 },
}

/// 型号判定源（S24 对齐 llm-switch 口径）：档案声明 DIS `0x2A24` 才去读型号
/// （小米 2 报 `RC001`、2 Pro 报 `RC003`，llm-switch 真机实测）；
/// 没声明的档案读不到才是诚实的——返回 None，不猜。
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ModelSource {
    Dis2A24,
}

/// 标准 BLE 服务/特征 16-bit UUID（S24）：设备信息（DIS）与电池服务。
pub const DIS_SERVICE: u16 = 0x180A;
pub const DIS_MODEL: u16 = 0x2A24;
pub const BATTERY_SERVICE: u16 = 0x180F;
pub const BATTERY_LEVEL: u16 = 0x2A19;
/// 电量合法性上限：0x2A19 是 uint8 百分比，>100 是坏值，宁缺毋滥（llm-switch 口径）。
pub const BATTERY_MAX: u8 = 100;

/// ATVV 语音通道参数（S25）：协议事实来自 llm-switch 真机台账（只读参考），逐档案登记。
/// 小米两代都是无头帧 + 高半字节在前 + HID 语音键会话信号；MIC_EXTEND 保活
/// 运行时按 `Capabilities::supports_extend` 约束（v<1.0 回落重发 MIC_OPEN）。
/// nibble 序目前所有已登记档案一致（高半字节先），出现不同的再扩字段——不预留空转。
#[derive(Debug)]
pub struct AtvvSpec {
    /// GET_CAPS 请求模板（各家字节串不一致，各自发各自的）。
    pub caps_request: &'static [u8],
    /// 帧长兜底值（GET_CAPS 响应声明优先）：小米 120。
    pub frame_bytes: u16,
    /// 松键时是否主动发 MIC_CLOSE：1 代实机首轮后不推流，须等设备侧 AUDIO_STOP。
    pub close_on_stop: bool,
}

/// 小米两代共用的 GET_CAPS 请求模板（llm-switch 台账 2026-11 实测字节串）。
static ATVV_CAPS_XIAOMI: &[u8] = &[0x0A, 0x01, 0x00, 0x00, 0x03, 0x03];
static ATVV_RC00X: AtvvSpec = AtvvSpec {
    caps_request: ATVV_CAPS_XIAOMI,
    frame_bytes: 120,
    close_on_stop: true,
};
static ATVV_GEN1: AtvvSpec = AtvvSpec {
    caps_request: ATVV_CAPS_XIAOMI,
    frame_bytes: 120,
    // 1 代真机：松键主动 MIC_CLOSE 会导致首轮之后不再推流（源仓 P7 台账）。
    close_on_stop: false,
};

#[derive(Debug)]
pub struct DeviceProfile {
    /// 稳定 id，进持久化与 IPC。
    pub id: &'static str,
    /// 人话名（日志直读；页面 i18n 随设置界面切片进）。
    pub display: &'static str,
    /// 广播名白名单（大小写不敏感），PnP 缺失时的兜底认领依据。
    pub names: &'static [&'static str],
    /// HID 认领用 VID/PID。
    pub pnp: (u16, u16),
    pub report: ReportFormat,
    /// 该档案的键表（usage → 键）。
    pub keys: &'static [(u16, RemoteButton)],
    /// 抢占策略：独占优先还是永不独占。
    pub seize: SeizePolicy,
    /// 共享回退前是否必须先落设备级按键改写表（powermap，失败关闭）。
    pub power_map: bool,
    /// 型号判定源；None = 该档案不读 DIS 型号。
    pub model_source: Option<ModelSource>,
    /// ATVV 语音通道参数（S25）；None = 该档案没有设备侧语音通道（只有本地麦路1）。
    pub atvv: Option<&'static AtvvSpec>,
}

/// 抢占策略。鼠标类档案必须 `SharedOnly`——抢走光标等于废了用户的鼠标。
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum SeizePolicy {
    /// 独占优先、共享回退（独占先过输入监控权限门）。
    ExclusiveFirst,
    /// 永不独占，只共享监听。
    SharedOnly,
}

impl DeviceProfile {
    pub fn key_of(&self, usage: u16) -> Option<RemoteButton> {
        self.keys.iter().find(|(u, _)| *u == usage).map(|(_, b)| *b)
    }

    pub fn report_id(&self) -> u8 {
        match self.report {
            ReportFormat::KeyboardLe16 { report_id } => report_id,
        }
    }
}

/// 小米 RC001/RC003（蓝牙遥控器 2 / 2 Pro）键表。
/// usage 事实来自旧仓真机实测；音量/返回是设备塞进键盘接口的非标准值，照实记。
const XIAOMI_RC00X_KEYS: &[(u16, RemoteButton)] = &[
    (0x66, RemoteButton::Power),
    (0x52, RemoteButton::Up),
    (0x50, RemoteButton::Left),
    (0x28, RemoteButton::Ok),
    (0x4F, RemoteButton::Right),
    (0x51, RemoteButton::Down),
    (0xF1, RemoteButton::Back),
    (0x80, RemoteButton::VolumeUp),
    (0x4A, RemoteButton::Home),
    (0x81, RemoteButton::VolumeDown),
    (0x65, RemoteButton::Menu),
    (0x35, RemoteButton::Tv),
    (0x3E, RemoteButton::Mic),
];

/// 小米 1 代：真机无 TV 键，其余与 RC001/RC003 一致。
const XIAOMI_GEN1_KEYS: &[(u16, RemoteButton)] = &[
    (0x66, RemoteButton::Power),
    (0x52, RemoteButton::Up),
    (0x50, RemoteButton::Left),
    (0x28, RemoteButton::Ok),
    (0x4F, RemoteButton::Right),
    (0x51, RemoteButton::Down),
    (0xF1, RemoteButton::Back),
    (0x80, RemoteButton::VolumeUp),
    (0x4A, RemoteButton::Home),
    (0x81, RemoteButton::VolumeDown),
    (0x65, RemoteButton::Menu),
    (0x3E, RemoteButton::Mic),
];

static XIAOMI_RC00X: DeviceProfile = DeviceProfile {
    id: "xiaomi_rc00x",
    display: "小米蓝牙遥控器 2 / 2 Pro",
    names: &[
        "mi rc",
        "小米蓝牙语音遥控器",
        "小米蓝牙遥控器2",
        "小米蓝牙遥控器2 pro",
        "xiaomi bluetooth remote 2",
        "xiaomi bluetooth remote 2 pro",
    ],
    pnp: (0x2717, 0x32B8),
    report: ReportFormat::KeyboardLe16 { report_id: 1 },
    keys: XIAOMI_RC00X_KEYS,
    seize: SeizePolicy::ExclusiveFirst,
    power_map: true,
    model_source: Some(ModelSource::Dis2A24),
    atvv: Some(&ATVV_RC00X),
};

static XIAOMI_GEN1: DeviceProfile = DeviceProfile {
    id: "xiaomi_gen1",
    display: "小米蓝牙遥控器 1 代",
    // 「小米语音遥控器」是 1 代真机广播名（llm-switch P7a 2026-11-27 取证）；
    // 「小米蓝牙语音遥控器」实测归 2 代档案，不进这里。
    names: &["小米语音遥控器", "小米蓝牙遥控器", "mi bluetooth remote"],
    pnp: (0x2717, 0x32B0),
    report: ReportFormat::KeyboardLe16 { report_id: 1 },
    keys: XIAOMI_GEN1_KEYS,
    seize: SeizePolicy::ExclusiveFirst,
    power_map: true,
    model_source: Some(ModelSource::Dis2A24),
    atvv: Some(&ATVV_GEN1),
};

/// 全部已知档案（顺序即页面候选的稳定排序依据）。
pub static PROFILES: &[&DeviceProfile] = &[&XIAOMI_RC00X, &XIAOMI_GEN1];

/// 认领：先 VID/PID，同 VID/PID 下再按广播名细分；都对不上 = 不认领。
pub fn by_pnp(vid: u16, pid: u16, product: Option<&str>) -> Option<&'static DeviceProfile> {
    let same_pnp: Vec<&DeviceProfile> = PROFILES
        .iter()
        .copied()
        .filter(|p| p.pnp == (vid, pid))
        .collect();
    match same_pnp.len() {
        0 => None,
        1 => Some(same_pnp[0]),
        _ => {
            let name = product.unwrap_or_default().to_lowercase();
            same_pnp
                .into_iter()
                .find(|p| p.names.iter().any(|n| name.contains(n)))
        }
    }
}

/// 按广播名认领档案（S24 BLE 扫描用）：大小写不敏感的**包含**匹配，
/// 与 `by_pnp` 的名字细分同口径。PROFILES 顺序即优先级——2 代的白名单名
/// 是 1 代名字的超集，1 代排后面保证「小米蓝牙遥控器2」先命中 2 代档案。
pub fn by_name(name: Option<&str>) -> Option<&'static DeviceProfile> {
    let n = name?.to_lowercase();
    PROFILES
        .iter()
        .copied()
        .find(|p| p.names.iter().any(|x| n.contains(x)))
}

/// 按稳定 id 取档案（绑定记录里存的就是这个 id）。
pub fn by_id(id: &str) -> Option<&'static DeviceProfile> {
    PROFILES.iter().copied().find(|p| p.id == id)
}

impl DeviceProfile {
    /// 本仓是否可用：键表非空即落地；未真机验证的档案页面挂「未验证」徽标
    /// （llm-switch 口径：字段缺失一律照实，不拿别的档案冒充）。
    pub fn supported(&self) -> bool {
        !self.keys.is_empty()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn claims_xiaomi_by_pnp() {
        assert_eq!(
            by_pnp(0x2717, 0x32B8, None).map(|p| p.id),
            Some("xiaomi_rc00x")
        );
        assert_eq!(
            by_pnp(0x2717, 0x32B0, None).map(|p| p.id),
            Some("xiaomi_gen1")
        );
        assert_eq!(
            by_pnp(0x046D, 0xC52B, Some("MX Master")).map(|p| p.id),
            None
        );
    }

    #[test]
    fn key_tables_match_hardware() {
        let rc = by_pnp(0x2717, 0x32B8, None).unwrap();
        assert_eq!(rc.key_of(0x28), Some(RemoteButton::Ok));
        assert_eq!(rc.key_of(0xF1), Some(RemoteButton::Back));
        assert_eq!(rc.key_of(0x3E), Some(RemoteButton::Mic));
        assert_eq!(rc.key_of(0x99), None);
        // 1 代真机无 TV 键，不得映射 usage 0x35。
        assert_eq!(by_pnp(0x2717, 0x32B0, None).unwrap().key_of(0x35), None);
    }

    #[test]
    fn profile_ids_are_unique() {
        let mut ids: Vec<&str> = PROFILES.iter().map(|p| p.id).collect();
        let n = ids.len();
        ids.sort_unstable();
        ids.dedup();
        assert_eq!(ids.len(), n);
    }

    #[test]
    fn name_and_id_claims_follow_profile_order() {
        // 2 代广播名是 1 代名字的超集：PROFILES 顺序（RC00X 在前）保证先命中 2 代。
        assert_eq!(
            by_name(Some("小米蓝牙遥控器2 Pro")).map(|p| p.id),
            Some("xiaomi_rc00x")
        );
        assert_eq!(
            by_name(Some("XIAOMI BLUETOOTH REMOTE 2")).map(|p| p.id),
            Some("xiaomi_rc00x")
        );
        assert_eq!(
            by_name(Some("小米蓝牙遥控器")).map(|p| p.id),
            Some("xiaomi_gen1")
        );
        assert!(by_name(Some("MX Master 3S")).is_none());
        assert!(by_name(None).is_none());
        // 1 代真机广播名（llm-switch P7a 取证）归 gen1，不被 2 代白名单截胡。
        assert_eq!(
            by_name(Some("小米语音遥控器")).map(|p| p.id),
            Some("xiaomi_gen1")
        );
        assert_eq!(
            by_id("xiaomi_gen1").map(|p| p.display),
            Some("小米蓝牙遥控器 1 代")
        );
        assert!(by_id("nope").is_none());
    }

    #[test]
    fn xiaomi_profiles_declare_dis_model_and_support() {
        for p in PROFILES {
            assert_eq!(p.model_source, Some(ModelSource::Dis2A24));
            assert!(p.supported(), "{} 键表为空?", p.id);
        }
    }

    #[test]
    fn voice_specs_follow_real_hardware_facts() {
        let rc = profile_atvv("xiaomi_rc00x").expect("2 代应有 ATVV 通道");
        assert_eq!(rc.caps_request, &[0x0A, 0x01, 0x00, 0x00, 0x03, 0x03]);
        assert_eq!(rc.frame_bytes, 120);
        assert!(rc.close_on_stop, "2 代松键主动 MIC_CLOSE");
        // 1 代真机：松键主动关麦会导致首轮后不再推流，必须等设备 AUDIO_STOP。
        let g1 = profile_atvv("xiaomi_gen1").expect("1 代应有 ATVV 通道");
        assert!(!g1.close_on_stop, "1 代松键不主动 MIC_CLOSE");
    }

    fn profile_atvv(id: &str) -> Option<&'static AtvvSpec> {
        by_id(id).and_then(|p| p.atvv)
    }
}
