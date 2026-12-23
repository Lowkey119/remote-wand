//! 设备级按键改写表（仅共享回退需要，共享打开前整表落定，失败关闭）。
//!
//! 为什么共享模式必须做在设备级：系统同时收到遥控器的原生 HID 键，绑了槽的键会双份、
//! 没绑的键（返回/主页/菜单/TV）原生行为乱入。UserKeyMapping 直接在 HID 层改写：
//! destination=0 = 系统确定性收不到，而原始报告不受影响——我们的读线程照常看到按下。
//! 电源键 0x66 不置 0 而是改写为 F20：不映射则一按整机睡眠（旧仓教训）。
//! 语音键 0x3E 去向随语音偏好（S25b）：默认置 0（无可回注系统键）；路 2 且配了
//! 输入法时改写为硬件 Fn（0x00FF_0000_0003，源仓真机事实：微信输入法语音只认硬件 Fn，
//! 合成 CGEvent 不认）——物理按下即触发输入法语音，本仓读线程照常看到原始报告（上条），
//! 两不冲突。
//! 方向键（0x4F-0x52）与 OK(0x28)、音量 0x80/0x81 **不改**：导航与音量保持原生透传
//! （旧仓用户口径「原神手感」，2026-11-27）。
//!
//! 本仓不引 IOHIDServiceClient SPI，用 Apple 官方 `hidutil`（同一 UserKeyMapping 机制，
//! `--matching` 按 VID/PID 设备级作用域，匹配串从档案表生成，不硬编码）。
//!
//! 失败关闭：设置后回读校验全部条目，不通过则调用方不得开共享通道。
//! 崩溃残留提示：映射残留期间被禁键对系统失效（设备重连即恢复），正常退出路径会清除。

use std::process::Command;
use std::sync::atomic::{AtomicBool, Ordering};

use crate::remote::profile;

/// HID usage 合成值：page << 32 | usage（Apple hidutil 官方示例与 SayAll 同款编码）。
/// 曾用 page << 16：hidutil 回读在位但驱动不认——旧仓实测驱动只认 page<<32。
const KEYBOARD_PAGE: u64 = 0x0007;
const USAGE_POWER: u64 = 0x0066;
const USAGE_F20: u64 = 0x006F;
const SRC_POWER: u64 = (KEYBOARD_PAGE << 32) | USAGE_POWER;
const DST_F20: u64 = (KEYBOARD_PAGE << 32) | USAGE_F20;
/// 语音键（mic，键盘页 0x3E，旧仓真机捕获）：默认禁用，路 2+输入法时改写为硬件 Fn。
const USAGE_VOICE: u64 = 0x003E;
const SRC_VOICE: u64 = (KEYBOARD_PAGE << 32) | USAGE_VOICE;
/// 硬件 Fn/🌐 键（源仓真机事实编码，2026-11-21 实测：输入法语音只认它）。
const DST_FN: u64 = 0x00FF_0000_0003;

/// 路 2 在位且配了输入法时语音键改写为硬件 Fn；false = 禁用置 0（voice 模块随语音偏好置）。
static VOICE_TO_FN: AtomicBool = AtomicBool::new(false);
/// 最近一次 apply 的动态禁用清单：语音键换向就地重写时原样复用（不重查映射表）。
static LAST_EXTRA: std::sync::Mutex<Vec<u64>> = std::sync::Mutex::new(Vec::new());

/// 共享模式设备级禁用清单（键盘页 usage，本仓档案键表实测值）：
/// 0x35=TV、0x4A=主页、0x65=菜单、0xF1=返回（非标准值，SayAll 清单不含本设备返回键，照抄会漏）。
const DISABLE_USAGES: [u64; 4] = [0x35, 0x4A, 0x65, 0xF1];

/// 改写表当前是否在位（apply 成功置位、clear 撤位）：不在位就不碰清除逻辑。
static APPLIED: AtomicBool = AtomicBool::new(false);

/// 本仓全部档案的 VID/PID 匹配串（设备级作用域，不碰别的键盘）。
fn matching() -> String {
    let items: Vec<String> = profile::PROFILES
        .iter()
        .map(|p| format!(r#"{{"VendorID":{},"ProductID":{}}}"#, p.pnp.0, p.pnp.1))
        .collect();
    format!("[{}]", items.join(","))
}

fn hidutil(args: &[&str]) -> Result<String, String> {
    let out = Command::new("/usr/bin/hidutil")
        .args(args)
        .output()
        .map_err(|e| format!("hidutil 启动失败：{e}"))?;
    if !out.status.success() {
        return Err(format!(
            "hidutil 失败：{}",
            String::from_utf8_lossy(&out.stderr).trim()
        ));
    }
    Ok(String::from_utf8_lossy(&out.stdout).into_owned())
}

fn entry(src: u64, dst: u64) -> String {
    format!(r#"{{"HIDKeyboardModifierMappingSrc":{src},"HIDKeyboardModifierMappingDst":{dst}}}"#)
}

/// 期望全表：静态禁用键 → 0，语音键 → 0，电源键 → F20，外加动态禁用（有绑定的键）。
///
/// 动态项是共享模式的「按键独占」：绑了槽的键在 HID 层禁掉（系统收不到，双份没了），
/// 读线程照常看到原始报告，手势与未绑手势的回注由 hid.rs 负责——
/// 用确定性的设备级改写替代旧仓会静默失效的 tap 抑制账本。
fn desired(extra: &[u64], voice_to_fn: bool) -> Vec<(u64, u64)> {
    let mut v: Vec<(u64, u64)> = DISABLE_USAGES
        .iter()
        .chain(extra)
        .map(|u| ((KEYBOARD_PAGE << 32) | u, 0))
        .collect();
    v.sort_unstable();
    v.dedup();
    v.push((SRC_VOICE, if voice_to_fn { DST_FN } else { 0 }));
    v.push((SRC_POWER, DST_F20));
    v
}

/// 设定语音键去向；调用方随后 [`reapply_if_active`]，表在位即就地跟上。
pub fn set_voice_to_fn(on: bool) {
    VOICE_TO_FN.store(on, Ordering::SeqCst);
}

/// 改写表在位时按当前口径重写（语音键换向的即时通道）；不在位什么都不做，
/// 共享通道开启或看门狗补表时自然按新口径落定。
pub fn reapply_if_active() {
    if APPLIED.load(Ordering::SeqCst) {
        // 先拷后写：apply 内部还要写 LAST_EXTRA，同一把 std::Mutex 不能重入。
        let extra = LAST_EXTRA.lock().unwrap_or_else(|e| e.into_inner()).clone();
        if let Err(e) = apply_share_key_map(&extra) {
            tracing::warn!(target: "remote::powermap", "语音键换向重写改写表失败：{e}");
        }
    }
}

/// 回读解析：hidutil 打印为每条目一对 `MappingSrc = N;` / `MappingDst = N;`
/// （实测十进制；十六进制 `0x…` 一并认）。RegistryID 等杂行按 key 名过滤，不数错对。
fn parse_pairs(out: &str) -> Vec<(u64, u64)> {
    fn val(s: &str) -> Option<u64> {
        let s = s
            .trim()
            .trim_start_matches('=')
            .trim()
            .trim_end_matches(';');
        match s.strip_prefix("0x").or(s.strip_prefix("0X")) {
            Some(h) => u64::from_str_radix(h, 16).ok(),
            None => s.parse().ok(),
        }
    }
    let mut pairs = Vec::new();
    let mut src = None;
    let mut dst = None;
    for line in out.lines() {
        if let Some((_, v)) = line.split_once("HIDKeyboardModifierMappingSrc") {
            src = val(v);
        } else if let Some((_, v)) = line.split_once("HIDKeyboardModifierMappingDst") {
            dst = val(v);
        }
        if let (Some(s), Some(d)) = (src, dst) {
            pairs.push((s, d));
            src = None;
            dst = None;
        }
    }
    pairs
}

/// 应用共享模式按键改写表并回读校验全部条目（设备必须在场，否则 matching 落空 → 校验不过）。
/// `extra` = 动态禁用清单（有绑定的键的 usage，见 [`desired`]）。
pub fn apply_share_key_map(extra: &[u64]) -> Result<(), String> {
    let want = desired(extra, VOICE_TO_FN.load(Ordering::SeqCst));
    let items: Vec<String> = want.iter().map(|(s, d)| entry(*s, *d)).collect();
    let set = format!(r#"{{"UserKeyMapping":[{}]}}"#, items.join(","));
    let matching = matching();
    hidutil(&["property", "--matching", &matching, "--set", &set])?;
    let got = hidutil(&[
        "property",
        "--matching",
        &matching,
        "--get",
        "UserKeyMapping",
    ])?;
    let have = parse_pairs(&got);
    if let Some((s, _)) = want.iter().find(|p| !have.contains(p)) {
        let e = format!(
            "按键改写回读校验未通过（{:X} 未生效，遥控器是否已连接？）",
            s & 0xFFFF
        );
        tracing::warn!(target: "remote::powermap", "{e}");
        return Err(e);
    }
    tracing::info!(target: "remote::powermap", n = want.len(), "按键改写表已落定并回读校验通过");
    *LAST_EXTRA.lock().unwrap_or_else(|e| e.into_inner()) = extra.to_vec();
    APPLIED.store(true, Ordering::SeqCst);
    Ok(())
}

/// 改写表是否缺失（共享模式看门狗用）：任一条目不在位即算缺。
/// 表可被外部抹掉（设备重连丢属性、其他 app 整表覆盖），丢了电源键就直通关机。
pub fn share_key_map_missing(extra: &[u64]) -> bool {
    let matching = matching();
    let got = match hidutil(&[
        "property",
        "--matching",
        &matching,
        "--get",
        "UserKeyMapping",
    ]) {
        Ok(g) => g,
        Err(_) => return true,
    };
    let have = parse_pairs(&got);
    desired(extra, VOICE_TO_FN.load(Ordering::SeqCst))
        .iter()
        .any(|p| !have.contains(p))
}

/// 清除映射（共享通道收尾尽力而为；进程异常退出时映射会残留——
/// 后果是遥控器被禁键对系统失效，设备重连或重启即消失，本机键盘不受影响）。
pub fn clear_share_key_map() {
    let matching = matching();
    let _ = hidutil(&[
        "property",
        "--matching",
        &matching,
        "--set",
        r#"{"UserKeyMapping":[]}"#,
    ]);
    APPLIED.store(false, Ordering::SeqCst);
    LAST_EXTRA.lock().unwrap_or_else(|e| e.into_inner()).clear();
    tracing::info!(target: "remote::powermap", "按键改写表已清除");
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn usage_constants_match_old_repo() {
        // 旧仓 RemoteVoiceFunctionMapper：0x0000_0007_0000_0066 → F20（page<<32 编码逐位一致）。
        assert_eq!(SRC_POWER, 0x0000_0007_0000_0066);
        assert_eq!(DST_F20, 0x0000_0007_0000_006F);
    }

    #[test]
    fn desired_matches_xiaomi_keytable_policy() {
        // 方向键（0x4F-0x52）与 OK(0x28)、音量（0x80/0x81）默认保持原生透传，
        // 其余（TV/主页/菜单/返回/语音）禁用，电源键改写 F20。
        let want = desired(&[], false);
        let usages: Vec<u64> = want.iter().map(|(s, _)| s & 0xFFFF).collect();
        for u in [0x35u64, 0x3E, 0x4A, 0x65, 0x66, 0xF1] {
            assert!(usages.contains(&u), "缺 {u:X}");
        }
        assert!(!usages.contains(&0x28));
        assert!(!usages.iter().any(|u| (0x4F..=0x52).contains(u)));
        assert!(!usages.contains(&0x80) && !usages.contains(&0x81));
        // 只有电源键改写为 F20，其余全部置 0。
        assert_eq!(want.iter().filter(|(_, d)| *d != 0).count(), 1);
    }

    /// 动态禁用（有绑定的键）并进表且去重；电源键仍是唯一非 0 改写。
    #[test]
    fn desired_includes_dynamic_disables() {
        let want = desired(&[0x52, 0x28, 0x35], false); // 上、OK、TV（TV 与静态清单重复）
        let usages: Vec<u64> = want.iter().map(|(s, _)| s & 0xFFFF).collect();
        assert!(usages.contains(&0x52) && usages.contains(&0x28));
        assert_eq!(
            usages.iter().filter(|u| **u == 0x35).count(),
            1,
            "重复项必须去重"
        );
        assert_eq!(want.iter().filter(|(_, d)| *d != 0).count(), 1);
    }

    /// 路 2+输入法在位时语音键改写为硬件 Fn（非 0 条目变两条）；关掉回禁用。
    #[test]
    fn voice_key_follows_voice_to_fn() {
        let want = desired(&[], true);
        assert!(want.contains(&(SRC_VOICE, DST_FN)));
        assert_eq!(want.iter().filter(|(_, d)| *d != 0).count(), 2);
        let want = desired(&[], false);
        assert!(want.contains(&(SRC_VOICE, 0)));
        assert_eq!(want.iter().filter(|(_, d)| *d != 0).count(), 1);
    }

    #[test]
    fn parse_pairs_reads_hidutil_output() {
        // 旧仓实测回读样本（十进制，Dst 在 Src 前）。
        let sample = "RegistryID  Key                   Value\n100ac0409   UserKeyMapping   (\n        {\n        HIDKeyboardModifierMappingDst = 458863;\n        HIDKeyboardModifierMappingSrc = 458854;\n    }\n)";
        assert_eq!(parse_pairs(sample), vec![(0x0007_0066, 0x0007_006F)]);
        // 空表 / 无输出 → 空集（校验会判缺失，失败关闭）。
        assert!(parse_pairs("UserKeyMapping : ( )").is_empty());
    }

    #[test]
    fn matching_covers_all_profiles() {
        let m = matching();
        for p in profile::PROFILES {
            assert!(
                m.contains(&format!(
                    r#""VendorID":{},"ProductID":{}"#,
                    p.pnp.0, p.pnp.1
                )),
                "匹配串漏了档案 {}",
                p.id
            );
        }
    }
}
