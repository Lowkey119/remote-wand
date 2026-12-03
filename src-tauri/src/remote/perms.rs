//! 授权体检（计划 §三 必做 10）：注入/监听要的权限一次读齐，缺哪样就说清哪样。
//!
//! 全是只读查询，**不抢弹提示窗**——引导弹窗由页面按用户点击触发（S8），
//! 这里只负责「现在到底行不行」和「该开哪个面板」。

use serde::Serialize;

/// 一项授权。`id` 同时是页面文案键与 [`open_settings`] 的入参。
#[derive(Clone, Serialize)]
pub struct Perm {
    pub id: &'static str,
    /// 日志用的人话名（页面文案随 S8 走 i18n）。
    pub label: &'static str,
    pub granted: bool,
    /// 缺了会怎样——体检报告必须说破后果，只报「未授权」用户不知道该干什么。
    pub impact: &'static str,
}

#[cfg(target_os = "macos")]
#[link(name = "IOKit", kind = "framework")]
extern "C" {
    /// 查询某类 HID 访问权（0 = 发事件 / 1 = 监听事件）。0 = 已授予。
    fn IOHIDCheckAccess(request_type: i32) -> i32;
}

/// 输入监控（读 HID 报告所需）。非 macOS 平台没有这一项，恒为已授予。
pub fn input_monitoring_granted() -> bool {
    #[cfg(target_os = "macos")]
    {
        // SAFETY: 纯查询，无副作用。
        unsafe { IOHIDCheckAccess(1) == 0 }
    }
    #[cfg(not(target_os = "macos"))]
    {
        true
    }
}

/// 全部授权项（顺序即页面展示序）。
pub fn check() -> Vec<Perm> {
    let mut perms = vec![Perm {
        id: "a11y",
        label: "辅助功能",
        granted: crate::remote::inject::accessibility_granted(),
        impact: "缺了注入不报错但事件凭空消失（按键/文本全哑）",
    }];
    #[cfg(target_os = "macos")]
    perms.push(Perm {
        id: "input_monitor",
        label: "输入监控",
        granted: input_monitoring_granted(),
        impact: "缺了独占模式打不开设备，共享监听不受影响",
    });
    perms
}

/// 缺项清单（启动自检用：有缺项就在日志里说破，别等用户按了才发现没反应）。
pub fn missing() -> Vec<&'static str> {
    check()
        .into_iter()
        .filter(|p| !p.granted)
        .map(|p| p.label)
        .collect()
}

/// 打开某项对应的系统设置面板；未知 id 报错。
pub fn open_settings(id: &str) -> Result<(), String> {
    let pane = match id {
        "a11y" => "Privacy_Accessibility",
        "input_monitor" => "Privacy_ListenEvent",
        _ => return Err(format!("未知授权项：{id}")),
    };
    std::process::Command::new("open")
        .arg(format!(
            "x-apple.systempreferences:com.apple.preference.security?{pane}"
        ))
        .spawn()
        .map(|_| ())
        .map_err(|e| e.to_string())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn every_perm_names_its_impact() {
        for p in check() {
            assert!(!p.impact.is_empty(), "{} 没说清缺了会怎样", p.id);
        }
    }

    #[test]
    #[ignore = "只读打印本机授权实况，便于人工核对"]
    fn report_current_permissions() {
        for p in check() {
            println!("{}（{}）= {}", p.label, p.id, p.granted);
        }
    }
}
