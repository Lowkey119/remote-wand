//! 前台应用监听（计划 §三 必做 2）：谁在前台，就用谁的映射表。
//!
//! 走 `NSWorkspace` 的前台切换通知（objc2 + `RcBlock`）：系统切前台时同步回调，不轮询。
//! 观察者注册一次活到进程结束——观察者对象一丢，通知就静默停掉。
//!
//! 口径（`docs/plans/待用户确认.md` Q1 的 A 路）：只认前台 App 的 bundle id。
//! orca / t3 / herdr 的 TUI 形态跑在终端里，系统读到的是**终端**的身份，认不出
//! 「这个标签页正跑着 orca」——那一级识别要问目标应用自己的接口（三家深灶客户端已就位），
//! 等 Q1 拍板再补第二级，本模块不猜。

use serde::Serialize;

/// 前台 App 读数：页面显示与换表都靠它。
#[derive(Clone, Debug, PartialEq, Eq, Serialize)]
pub struct FrontApp {
    pub bundle_id: String,
    pub name: String,
    /// 进程号：打字模式靠它判「前台是不是自己」与重新激活目标 App。
    pub pid: i32,
}

#[cfg(target_os = "macos")]
pub fn frontmost() -> Option<FrontApp> {
    use objc2_app_kit::NSWorkspace;
    read(
        NSWorkspace::sharedWorkspace()
            .frontmostApplication()
            .as_deref(),
    )
}

/// 当前前台 App；非 macOS 尚未落地（S14/S15 之后再说），如实回 None 而不是装成功。
#[cfg(not(target_os = "macos"))]
pub fn frontmost() -> Option<FrontApp> {
    None
}

/// 注册前台监听：`on_change(None)` = 前台没了可读（罕见），同样上报，调用方按「回默认表」处理。
///
/// 回调在发通知的线程（主线程）同步执行，务必只做轻活：算一次换表 + 推一条事件。
#[cfg(target_os = "macos")]
pub fn watch<F>(on_change: F)
where
    F: Fn(Option<FrontApp>) + Send + Sync + 'static,
{
    use block2::RcBlock;
    use objc2_app_kit::{NSWorkspace, NSWorkspaceDidActivateApplicationNotification};
    use objc2_foundation::NSNotification;
    use std::ptr::NonNull;

    let center = NSWorkspace::sharedWorkspace().notificationCenter();
    // 通知只说「前台变了」，具体是谁再读一次 frontmost：比解 userInfo 少一层类型体操。
    let block = RcBlock::new(move |_note: NonNull<NSNotification>| on_change(frontmost()));
    let token = unsafe {
        // SAFETY: 名字是系统常量；block 与返回的观察者句柄都被下面的 mem::forget 常驻，
        // 不会在别处被提前释放；回调只在发通知的线程同步跑，闭包本身 Send + Sync。
        center.addObserverForName_object_queue_usingBlock(
            Some(NSWorkspaceDidActivateApplicationNotification),
            None,
            None,
            &block,
        )
    };
    std::mem::forget((block, token));
}

#[cfg(not(target_os = "macos"))]
pub fn watch<F>(_: F)
where
    F: Fn(Option<FrontApp>) + Send + Sync + 'static,
{
}

#[cfg(target_os = "macos")]
fn read(app: Option<&objc2_app_kit::NSRunningApplication>) -> Option<FrontApp> {
    let app = app?;
    // 没有 bundle id 的进程（少数命令行壳）不参与换表，直接当「无前台 App」。
    let bundle_id = app.bundleIdentifier()?.to_string();
    let name = app
        .localizedName()
        .map(|n| n.to_string())
        .unwrap_or_else(|| bundle_id.clone());
    Some(FrontApp {
        bundle_id,
        name,
        pid: app.processIdentifier(),
    })
}

#[cfg(test)]
mod tests {
    /// 真机自检：读一次前台 App，页面显示与换表都靠这个读数。
    #[test]
    #[ignore = "需要 macOS 桌面会话：读前台 App"]
    fn reads_the_frontmost_app() {
        let front = super::frontmost().expect("读不到前台 App：没有桌面会话？");
        assert!(!front.bundle_id.is_empty());
        println!("前台是 {}（{}）", front.name, front.bundle_id);
    }
}
