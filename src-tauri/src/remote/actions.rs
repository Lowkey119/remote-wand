//! 动作类型（计划 §三 必做 3）：手势判出来之后到底做什么。
//!
//! 发快捷键与注入文本走 [`crate::remote::inject`]（保底路，任何应用通用）；
//! 打开应用与运行命令直接起进程。小灶指令（herdr / t3 / orca）随 S9-S11 进，
//! 届时按计划的统一回落规则：口子连不上就退回注入，用户无感知。

use crate::remote::inject::Injection;
use serde::{Deserialize, Serialize};

/// 一个可执行动作。JSON 形态即映射表文件里的写法：`{"kind":"shortcut","key":4,"mods":8}`。
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(tag = "kind", rename_all = "camelCase", deny_unknown_fields)]
pub enum Action {
    /// 发快捷键：kVK 键码 + 修饰位图（见 `inject::mods`）。
    Shortcut { key: u16, mods: u8 },
    /// 注入文本（输入法上屏，不碰剪贴板）。
    Text { text: String },
    /// 打开应用（`open -a`）。
    OpenApp { name: String },
    /// 运行命令。命令来自用户自己的映射表文件，与用户手敲等价，不再另设沙箱。
    RunCommand { command: String },
}

/// 执行动作。`emit` 决定注入事件往哪儿投递（生产是 `inject::send`，测试是收集起来断言）。
pub fn exec(action: &Action, mut emit: impl FnMut(Injection)) -> Result<(), String> {
    match action {
        Action::Shortcut { key, mods } => emit(Injection::Key {
            key: *key,
            mods: *mods,
        }),
        Action::Text { text } => emit(Injection::Text(text.clone())),
        Action::OpenApp { name } => spawn("open", &["-a", name])?,
        Action::RunCommand { command } => spawn("/bin/sh", &["-c", command])?,
    }
    Ok(())
}

fn spawn(program: &str, args: &[&str]) -> Result<(), String> {
    std::process::Command::new(program)
        .args(args)
        .spawn()
        .map(|_| ())
        .map_err(|e| format!("{program} 起不来：{e}"))
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::remote::inject::mods;

    #[test]
    fn shortcut_and_text_become_injections() {
        let mut got = Vec::new();
        exec(
            &Action::Shortcut {
                key: 4,
                mods: mods::CMD,
            },
            |i| got.push(i),
        )
        .unwrap();
        exec(
            &Action::Text {
                text: "你好".into(),
            },
            |i| got.push(i),
        )
        .unwrap();
        assert!(matches!(got[0], Injection::Key { key: 4, mods: 8 }));
        assert!(matches!(&got[1], Injection::Text(t) if t == "你好"));
    }

    #[test]
    fn run_command_actually_runs() {
        let marker = std::env::temp_dir().join(format!("rw-action-{}", std::process::id()));
        let _ = std::fs::remove_file(&marker);
        let cmd = format!("touch {}", marker.display());
        exec(&Action::RunCommand { command: cmd }, |_| {}).unwrap();
        for _ in 0..50 {
            if marker.exists() {
                break;
            }
            std::thread::sleep(std::time::Duration::from_millis(20));
        }
        assert!(marker.exists(), "命令动作没落地");
        let _ = std::fs::remove_file(&marker);
    }

    #[test]
    fn json_shape_is_the_mapping_file_shape() {
        let a: Action = serde_json::from_str(r#"{"kind":"shortcut","key":4,"mods":8}"#).unwrap();
        assert_eq!(a, Action::Shortcut { key: 4, mods: 8 });
    }
}
