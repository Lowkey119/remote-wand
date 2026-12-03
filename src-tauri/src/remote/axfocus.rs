//! 聚焦前台输入框（计划 §三 必做 3 的 `focusInput`）：语音上屏之前先把光标送进输入区。
//!
//! 为什么手写绑定：Accessibility 是 ApplicationServices 的一组 C 函数 + 不透明指针，
//! 不是 objc 类，objc2 没有它；`core-foundation` 只给 CFString/CFArray 这些容器。
//!
//! 找输入区的口径：前台 App 自己报的 `AXFocusedUIElement` 如果已经是输入区，确认一下就完事
//! （零遍历，多数 App 走这条）；否则从 App 元素广度优先找第一个文本输入角色。
//! AX 调用是**跨进程同步往返**，目标 App 卡住或节点上万（Electron 那种）能把调用方一起拖死，
//! 所以节点数、深度、单元素消息超时三条都封了硬预算。

#[cfg(target_os = "macos")]
use core_foundation::array::CFArray;
#[cfg(target_os = "macos")]
use core_foundation::base::{CFRelease, CFRetain, TCFType};
#[cfg(target_os = "macos")]
use core_foundation::boolean::kCFBooleanTrue;
#[cfg(target_os = "macos")]
use core_foundation::string::CFString;
#[cfg(target_os = "macos")]
use std::os::raw::{c_float, c_int, c_void};

/// AX 元素引用（不透明指针）。
#[cfg(target_os = "macos")]
type Ax = *mut c_void;
#[cfg(target_os = "macos")]
const AX_SUCCESS: c_int = 0;

/// 广度优先的硬预算：最多摸这么多元素、最深这么多层。
#[cfg(target_os = "macos")]
const MAX_NODES: usize = 250;
#[cfg(target_os = "macos")]
const MAX_DEPTH: usize = 6;
/// 单个元素的 AX 往返超时（秒）：目标 App 卡住时不许把调用方一起拖住。
#[cfg(target_os = "macos")]
const MSG_TIMEOUT: c_float = 0.2;

/// 算「可写输入区」的 AX 角色。
#[cfg(target_os = "macos")]
const INPUT_ROLES: [&str; 4] = ["AXTextField", "AXTextArea", "AXComboBox", "AXSearchField"];

#[cfg(target_os = "macos")]
#[link(name = "ApplicationServices", kind = "framework")]
extern "C" {
    fn AXUIElementCreateSystemWide() -> Ax;
    fn AXUIElementCopyAttributeValue(
        element: Ax,
        attribute: *const c_void,
        value: *mut Ax,
    ) -> c_int;
    fn AXUIElementSetAttributeValue(
        element: Ax,
        attribute: *const c_void,
        value: *const c_void,
    ) -> c_int;
    fn AXUIElementSetMessagingTimeout(element: Ax, timeout: c_float) -> c_int;
}

/// AX 元素引用守卫。`AXUIElementCopyAttributeValue` 按 Create 规则回值（调用方持有），
/// 统一由这里释放，免得十几处手工 CFRelease 漏一处。
#[cfg(target_os = "macos")]
struct El(Ax);

#[cfg(target_os = "macos")]
impl Drop for El {
    fn drop(&mut self) {
        // SAFETY: 只在非空时构造（见 copy_attr），该引用由本守卫独占。
        unsafe { CFRelease(self.0 as *const c_void) };
    }
}

/// 读一个元素属性（Create 规则回值）；失败或空回 None。
#[cfg(target_os = "macos")]
fn copy_attr(el: Ax, name: &str) -> Option<El> {
    let key = CFString::new(name);
    let mut out: Ax = std::ptr::null_mut();
    // SAFETY: el 有效、key 是合法 CFString、out 是可写槽；成功时所有权交给返回的 El。
    let err = unsafe {
        AXUIElementCopyAttributeValue(el, key.as_concrete_TypeRef() as *const c_void, &mut out)
    };
    // 必须惰性 `then` 不能 `then_some`：`then_some(El(out))` 条件为假时也会先造出临时 El，
    // 一进 Drop 就是 CFRelease(NULL) → 整个进程当场没（CF 对空指针直接 abort）。
    (err == AX_SUCCESS && !out.is_null()).then(|| El(out))
}

/// 读字符串属性（AXRole 这类）。
#[cfg(target_os = "macos")]
fn copy_string(el: Ax, name: &str) -> Option<String> {
    let raw = copy_attr(el, name)?;
    // SAFETY: 角色这类属性实际类型就是 CFString。用 get_rule 而不是 create_rule：
    // 所有权归 raw（由 El 释放），两处都按 Create 规则释放就是双重释放。
    Some(unsafe { CFString::wrap_under_get_rule(raw.0 as *const _) }.to_string())
}

/// 子元素。数组本身按 Create 规则接管（El 释放），元素是数组借出的，
/// 要带出作用域就得各自 CFRetain，否则数组一释放全是悬空指针。
#[cfg(target_os = "macos")]
fn children(el: Ax) -> Vec<El> {
    let Some(raw) = copy_attr(el, "AXChildren") else {
        return Vec::new();
    };
    // SAFETY: AXChildren 回的是 CFArrayRef；数组所有权归 raw，这里按 Get 规则借用。
    let arr = unsafe { CFArray::<*const c_void>::wrap_under_get_rule(raw.0 as *const _) };
    arr.get_all_values()
        .into_iter()
        .map(|p| {
            // SAFETY: 数组持有的合法 CF 引用；retain 后本元素独立于数组生命周期。
            unsafe { CFRetain(p) };
            El(p as Ax)
        })
        .collect()
}

#[cfg(target_os = "macos")]
fn is_input(el: Ax) -> bool {
    copy_string(el, "AXRole").is_some_and(|r| INPUT_ROLES.contains(&r.as_str()))
}

/// 把布尔属性设成 true（`AXFocused` 吃这一形）。
#[cfg(target_os = "macos")]
fn set_true(el: Ax, name: &str) -> Result<(), String> {
    let key = CFString::new(name);
    // SAFETY: el 有效；kCFBooleanTrue 是 CoreFoundation 常量，正是这类属性要的类型。
    let err = unsafe {
        AXUIElementSetAttributeValue(
            el,
            key.as_concrete_TypeRef() as *const c_void,
            kCFBooleanTrue as *const c_void,
        )
    };
    if err == AX_SUCCESS {
        Ok(())
    } else {
        Err(format!("AX 设置 {name} 失败（错误码 {err}）"))
    }
}

/// 广度优先找第一个输入区并聚焦；返回找没找到。
#[cfg(target_os = "macos")]
fn search(root: Ax) -> bool {
    let mut frontier = children(root);
    let mut seen = 0usize;
    for _depth in 0..MAX_DEPTH {
        if frontier.is_empty() || seen >= MAX_NODES {
            return false;
        }
        let mut next = Vec::new();
        for node in frontier {
            if seen >= MAX_NODES {
                return false;
            }
            seen += 1;
            if is_input(node.0) {
                // 设焦点失败也按「找到了」处理：错误由上层报出去，
                // 再翻同一棵树也只会撞上同一个不配合的 App。
                return set_true(node.0, "AXFocused").is_ok();
            }
            next.extend(children(node.0));
        }
        frontier = next;
    }
    false
}

/// 让前台 App 的输入区拿到键盘焦点。找不到就回 Err，调用方按 no-op 处理（不猜目标）。
#[cfg(target_os = "macos")]
pub fn focus_input() -> Result<(), String> {
    // SAFETY: 纯创建，返回的引用交给下面的 El 释放。
    let sys = El(unsafe { AXUIElementCreateSystemWide() });
    let app = copy_attr(sys.0, "AXFocusedApplication")
        .ok_or("取不到前台应用（锁屏/没有可交互的前台，或辅助功能未授权）")?;
    // SAFETY: app.0 是合法元素，超时值是秒。目标可能是卡住的大 App，
    // 先给它定个消息超时，后面每次 AX 往返都有上限。返回值不影响后续调用。
    unsafe { AXUIElementSetMessagingTimeout(app.0, MSG_TIMEOUT) };
    // 快路径：App 自己报的聚焦元素已经是输入区 → 确认一下就走，零遍历。
    if let Some(el) = copy_attr(app.0, "AXFocusedUIElement") {
        if is_input(el.0) {
            return set_true(el.0, "AXFocused");
        }
    }
    if search(app.0) {
        return Ok(());
    }
    Err("前台 App 里没找到可聚焦的输入框".to_string())
}

/// 其他平台的无障碍接口还没落地（计划必做 5 的跨平台注入之后再说），如实报错而不是装成功。
#[cfg(not(target_os = "macos"))]
pub fn focus_input() -> Result<(), String> {
    Err("该平台还没落地聚焦输入框".to_string())
}

#[cfg(test)]
mod tests {
    /// 真机自检：把焦点交给前台 App 的输入框。
    ///
    /// 前提是有**可交互的前台 App**（锁屏时前台是 loginwindow，`AXFocusedApplication`
    /// 直接回 kAXErrorCannotComplete，这条路本来就不该通）。
    #[test]
    #[ignore = "需要 macOS 桌面会话 + 辅助功能授权，且前台 App 得有输入框"]
    fn hands_focus_to_the_frontmost_input() {
        assert!(
            crate::remote::inject::accessibility_granted(),
            "辅助功能未授权，AX 元素树读不到"
        );
        super::focus_input().expect("聚焦失败");
    }

    /// 真机自检（锁屏也能跑）：AX 通道本身通不通——系统元素读得到角色，
    /// 有界遍历前台 App 的树不会超预算。前台是 loginwindow 时 `AXFocusedApplication`
    /// 本来就取不到，那种情况只验系统元素。
    #[cfg(target_os = "macos")]
    #[test]
    #[ignore = "需要 macOS 桌面会话 + 辅助功能授权"]
    fn reads_a_real_element_tree() {
        assert!(crate::remote::inject::accessibility_granted());
        let sys = super::El(unsafe { super::AXUIElementCreateSystemWide() });
        assert_eq!(
            super::copy_string(sys.0, "AXRole").as_deref(),
            Some("AXSystemWide"),
            "AX 通道没通：连系统元素都读不到角色"
        );
        if let Some(app) = super::copy_attr(sys.0, "AXFocusedApplication") {
            let mut seen = 0usize;
            let mut frontier = super::children(app.0);
            for _depth in 0..super::MAX_DEPTH {
                if frontier.is_empty() || seen >= super::MAX_NODES {
                    break;
                }
                let mut next = Vec::new();
                for node in frontier {
                    seen += 1;
                    next.extend(super::children(node.0));
                }
                frontier = next;
            }
            assert!(seen <= super::MAX_NODES, "遍历超预算：{seen}");
            println!("前台元素树数到 {seen} 个节点");
        } else {
            println!("取不到前台元素（锁屏？），只验了系统元素");
        }
    }
}
