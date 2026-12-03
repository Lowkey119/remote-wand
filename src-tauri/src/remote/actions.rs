//! 动作类型（计划 §三 必做 3）：手势判出来之后到底做什么。
//!
//! 发快捷键与注入文本走 [`crate::remote::inject`]（保底路，任何应用通用）；
//! 打开应用与运行命令直接起进程；小灶指令走目标应用自己的口子（第一家是 [`crate::remote::herdr`]），
//! 并按计划的统一回落规则：口子连不上就退回保底动作，用户无感知。t3 / orca 随 S10-S11 进。

use crate::remote::herdr;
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
    /// 执行小灶指令（计划 §三 必做 6）：走 herdr 的 socket API。
    /// `method` 是 herdr 的点号方法名，`params` 原样透传（省略即 `{}`）；
    /// `fallback` 是口子连不上时的保底动作，通常是一条快捷键。
    Herdr {
        method: String,
        #[serde(default)]
        params: serde_json::Value,
        #[serde(default)]
        fallback: Option<Box<Action>>,
    },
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
        Action::Herdr {
            method,
            params,
            fallback,
        } => {
            let path = herdr::socket_path().ok_or("拿不到用户目录，定位不了 herdr socket")?;
            run_herdr(&path, method, params, fallback.as_deref(), &mut emit)?
        }
    }
    Ok(())
}

/// 小灶指令 + 统一回落：连不上（或 herdr 拒绝）就跑保底动作，没配保底才报错。
fn run_herdr(
    path: &std::path::Path,
    method: &str,
    params: &serde_json::Value,
    fallback: Option<&Action>,
    emit: &mut dyn FnMut(Injection),
) -> Result<(), String> {
    let result = herdr::call_at(path, method, params.clone());
    match result {
        Ok(value) => {
            herdr::log_result(method, &value);
            Ok(())
        }
        Err(e) => match fallback {
            Some(fb) => {
                tracing::warn!(target: "remote::herdr", method, "口子不通，回落保底动作：{e}");
                exec(fb, emit)
            }
            None => Err(e),
        },
    }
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
    fn herdr_action_falls_back_when_the_socket_is_dead() {
        let dead = std::path::Path::new("/tmp/no-such-herdr.sock");
        let mut got = Vec::new();
        let fallback = Action::Shortcut {
            key: 4,
            mods: mods::CMD,
        };
        run_herdr(
            dead,
            "pane.split",
            &serde_json::json!({"direction": "right"}),
            Some(&fallback),
            &mut |i| got.push(i),
        )
        .expect("有保底就不该报错");
        assert!(
            matches!(got[0], Injection::Key { key: 4, mods: 8 }),
            "口子不通要回落成保底动作"
        );
        // 没配保底才把错误交出去
        let mut none = Vec::new();
        let err = run_herdr(dead, "ping", &serde_json::Value::Null, None, &mut |i| {
            none.push(i)
        })
        .unwrap_err();
        assert!(err.contains("不在线"), "{err}");
        assert!(none.is_empty());
    }

    #[test]
    fn herdr_action_reaches_the_socket() {
        use std::io::Write;
        let dir = std::env::temp_dir().join(format!("rw-herdr-ok-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        let sock = dir.join("herdr.sock");
        let listener = std::os::unix::net::UnixListener::bind(&sock).unwrap();
        std::thread::spawn(move || {
            let (mut stream, _) = listener.accept().unwrap();
            let mut line = String::new();
            let _ = std::io::BufRead::read_line(&mut std::io::BufReader::new(&stream), &mut line);
            assert!(line.contains("pane.split"), "请求行要带上方法名：{line}");
            let _ = stream
                .write_all(b"{\"id\":\"remote-wand\",\"result\":{\"type\":\"pane_split\"}}\n");
        });
        let mut got = Vec::new();
        run_herdr(
            &sock,
            "pane.split",
            &serde_json::json!({"direction": "right"}),
            Some(&Action::Text {
                text: "不该出现".into(),
            }),
            &mut |i| got.push(i),
        )
        .expect("口子通就走小灶");
        assert!(got.is_empty(), "口子通了就不该再注入保底动作");
    }

    #[test]
    fn json_shape_is_the_mapping_file_shape() {
        let a: Action = serde_json::from_str(r#"{"kind":"shortcut","key":4,"mods":8}"#).unwrap();
        assert_eq!(a, Action::Shortcut { key: 4, mods: 8 });
        let deep: Action = serde_json::from_str(
            r#"{"kind":"herdr","method":"pane.split","params":{"direction":"right"},
               "fallback":{"kind":"shortcut","key":4,"mods":8}}"#,
        )
        .unwrap();
        assert_eq!(
            deep,
            Action::Herdr {
                method: "pane.split".into(),
                params: serde_json::json!({"direction": "right"}),
                fallback: Some(Box::new(Action::Shortcut {
                    key: 4,
                    mods: mods::CMD
                })),
            }
        );
        // params / fallback 都可省略
        let bare: Action =
            serde_json::from_str(r#"{"kind":"herdr","method":"agent.list"}"#).unwrap();
        assert_eq!(
            bare,
            Action::Herdr {
                method: "agent.list".into(),
                params: serde_json::Value::Null,
                fallback: None,
            }
        );
    }
}
