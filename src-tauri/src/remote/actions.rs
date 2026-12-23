//! 动作类型（计划 §三 必做 3）：手势判出来之后到底做什么。
//!
//! 发快捷键与注入文本走 [`crate::remote::inject`]（保底路，任何应用通用）；
//! 打开应用与运行命令直接起进程；小灶指令走目标应用自己的口子——herdr 走 socket API
//! （[`crate::remote::herdr`]）、t3 code 走官方命令行（[`crate::remote::cli`]），
//! orca 走守护模式的 ACP 协议（[`crate::remote::orca`]）。三家都按计划的统一回落规则：
//! 口子连不上就退回保底动作，用户无感知。

use crate::remote::axfocus;
use crate::remote::cli;
use crate::remote::herdr;
use crate::remote::inject::Injection;
use crate::remote::macros;
use crate::remote::mode;
use crate::remote::orca;
use serde::{Deserialize, Serialize};
use std::time::Duration;

/// t3 指令的等待上限：本地命令正常秒回，超时就当它不在线（带 `--wait` 的长命令别绑遥控器键）。
const T3_TIMEOUT: Duration = Duration::from_secs(5);

/// 一个可执行动作。JSON 形态即映射表文件里的写法：`{"kind":"shortcut","key":4,"mods":8}`。
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(tag = "kind", rename_all = "camelCase", deny_unknown_fields)]
pub enum Action {
    /// 发快捷键：kVK 键码 + 修饰位图（见 `inject::mods`）。
    Shortcut { key: u16, mods: u8 },
    /// 注入文本（输入法上屏，不碰剪贴板）。
    Text { text: String },
    /// 打开应用（`open -a`）。S27：`bundleId` 是选择器给的 bundle id，
    /// 打开成功后按该 App 的聚焦策略补一次聚焦（没有就不聚焦，老表行为不变）。
    OpenApp {
        name: String,
        #[serde(default, rename = "bundleId", skip_serializing_if = "Option::is_none")]
        bundle_id: Option<String>,
    },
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
    /// t3 code 小灶（计划 §三 必做 6）：走它自己的官方命令行。
    /// `args` 原样传给 `t3`（不过 shell，提示词里带引号也不怕），如
    /// `{"kind":"t3","args":["thread","send","<id>","继续"],"fallback":{"kind":"text","text":"继续"}}`。
    T3 {
        args: Vec<String>,
        #[serde(default)]
        fallback: Option<Box<Action>>,
    },
    /// orca 小灶（计划 §三 必做 6）：走 orca-agent 守护模式的 ACP 协议。
    /// `method` 是 ACP 方法名（`session/list` 列会话、`session/prompt` 发话、
    /// `session/cancel` 取消、`session/load` 续会话），`params` 原样透传。
    Orca {
        method: String,
        #[serde(default)]
        params: serde_json::Value,
        #[serde(default)]
        fallback: Option<Box<Action>>,
    },
    /// 聚焦前台 App 的输入框（计划 §三 必做 3）：语音上屏前把光标送进输入区。
    /// 找不到输入框就报错、不猜目标，找法见 [`crate::remote::axfocus`]。
    FocusInput,
    /// 键鼠模式切换（计划 §三 必做 8）：`to` 取 `toggle` / `mouse` / `nav`。
    /// 鼠标模式下方向键推指针、确认键当左键，见 [`crate::remote::mode`]。
    PointerMode { to: String },
    /// 动作库引用（S21）：`id` 指向 `macros.json` 里的一条宏。
    Macro { id: String },
    /// 快速面板显隐（S23）：`to` 取 `show` / `hide` / `toggle`。
    /// 需要窗口句柄，由 HID 通道在 `fire()` 里直接处理，不进通用 `exec()`。
    QuickPanel { to: String },
}

/// 执行动作。`emit` 决定注入事件往哪儿投递（生产是 `inject::send`，测试是收集起来断言）。
pub fn exec(action: &Action, mut emit: impl FnMut(Injection)) -> Result<(), String> {
    match action {
        Action::Shortcut { key, mods } => emit(Injection::Key {
            key: *key,
            mods: *mods,
        }),
        Action::Text { text } => emit(Injection::Text(text.clone())),
        Action::OpenApp { name, bundle_id } => {
            if !name.trim().is_empty() {
                spawn("open", &["-a", name])?
            } else {
                // 只填了 bundle id 也认（`open -b` 收 bundle id）；两个都空才报错。
                match bundle_id.as_deref().map(str::trim) {
                    Some(b) if !b.is_empty() => spawn("open", &["-b", b])?,
                    _ => return Err("打开应用：名字与 bundle id 至少填一个".into()),
                }
            }
        }
        Action::RunCommand { command } => spawn("/bin/sh", &["-c", command])?,
        Action::FocusInput => axfocus::focus_input()?,
        Action::Herdr {
            method,
            params,
            fallback,
        } => {
            let path = herdr::socket_path().ok_or("拿不到用户目录，定位不了 herdr socket")?;
            run_herdr(&path, method, params, fallback.as_deref(), &mut emit)?
        }
        Action::T3 { args, fallback } => run_cli("t3", args, fallback.as_deref(), &mut emit)?,
        Action::PointerMode { to } => {
            mode::set(to)?;
        }
        // 这里不能写 `&mut emit`：exec/exec_by_id 的 emit 是泛型 FnMut，
        // 引用再引用会把 trait 解析撑爆（rustc E0275），只能包一层闭包。
        #[allow(clippy::redundant_closure)]
        Action::Macro { id } => macros::exec_by_id(id, &mut emit)?,
        Action::QuickPanel { .. } => {
            return Err("快速面板动作要在设备通道里执行".into());
        }
        Action::Orca {
            method,
            params,
            fallback,
        } => {
            let path = orca::socket_path().ok_or("拿不到用户目录，定位不了 orca 守护 socket")?;
            run_orca(&path, method, params, fallback.as_deref(), &mut emit)?
        }
    }
    Ok(())
}

/// herdr 小灶：socket 调用 + 统一回落。
fn run_herdr(
    path: &std::path::Path,
    method: &str,
    params: &serde_json::Value,
    fallback: Option<&Action>,
    emit: &mut dyn FnMut(Injection),
) -> Result<(), String> {
    let call =
        herdr::call_at(path, method, params.clone()).map(|value| herdr::log_result(method, &value));
    with_fallback("herdr", call, fallback, emit)
}

/// orca 小灶：ACP 调用 + 统一回落。
fn run_orca(
    path: &std::path::Path,
    method: &str,
    params: &serde_json::Value,
    fallback: Option<&Action>,
    emit: &mut dyn FnMut(Injection),
) -> Result<(), String> {
    let call =
        orca::call_at(path, method, params.clone()).map(|value| orca::log_result(method, &value));
    with_fallback("orca", call, fallback, emit)
}

/// 命令行小灶（t3 这类）：找到命令、有界等它跑完，非零退出也算口子不通。
fn run_cli(
    program: &str,
    args: &[String],
    fallback: Option<&Action>,
    emit: &mut dyn FnMut(Injection),
) -> Result<(), String> {
    let run = cli::find_binary(program)
        .ok_or_else(|| format!("没找到 {program} 命令（装了吗？不在 PATH 或常见安装目录）"))
        .and_then(|binary| cli::run(&binary, args, T3_TIMEOUT))
        .map(|out| tracing::debug!(target: "remote::cli", program, out = %out, "小灶指令已执行"));
    with_fallback(program, run, fallback, emit)
}

/// 计划的统一回落规则（§三 必做 6）：小灶口子不通就跑保底动作，没配保底才把错误交出去。
fn with_fallback<T>(
    deep: &str,
    result: Result<T, String>,
    fallback: Option<&Action>,
    emit: &mut dyn FnMut(Injection),
) -> Result<(), String> {
    match result {
        Ok(_) => Ok(()),
        Err(e) => match fallback {
            Some(fb) => {
                tracing::warn!(target: "remote::actions", deep, "小灶口子不通，回落保底动作：{e}");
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
    fn cli_deep_dive_falls_back_when_the_binary_is_missing() {
        let mut got = Vec::new();
        run_cli(
            "definitely-not-a-command-xyz",
            &["thread".to_string(), "list".to_string()],
            Some(&Action::Text {
                text: "保底上屏".into(),
            }),
            &mut |i| got.push(i),
        )
        .expect("有保底就不该报错");
        assert!(
            matches!(&got[0], Injection::Text(t) if t == "保底上屏"),
            "找不到命令要回落保底"
        );
    }

    /// 真机自检：本机装了 t3 code 时验「命令找得到、能在超时内跑完」。
    #[test]
    #[ignore = "需要本机装了 t3 code"]
    fn real_t3_answers_within_the_timeout() {
        let binary = cli::find_binary("t3").expect("本机没找到 t3");
        let out =
            cli::run(&binary, &["--version".to_string()], T3_TIMEOUT).expect("t3 --version 该秒回");
        println!("{} --version → {out}", binary.display());
    }

    #[test]
    fn orca_action_falls_back_when_the_daemon_is_down() {
        let dead = std::path::Path::new("/tmp/no-such-orca.sock");
        let mut got = Vec::new();
        run_orca(
            dead,
            "session/prompt",
            &serde_json::json!({"sessionId": "s1", "prompt": [{"type": "text", "text": "继续"}]}),
            Some(&Action::Shortcut {
                key: 4,
                mods: mods::CMD,
            }),
            &mut |i| got.push(i),
        )
        .expect("守护不在线就该回落保底");
        assert!(
            matches!(got[0], Injection::Key { key: 4, mods: 8 }),
            "回落要真的发出保底快捷键"
        );
    }

    #[test]
    fn pointer_mode_action_switches_the_mode() {
        let _guard = crate::remote::mode::test_lock();
        mode::set("nav").unwrap();
        exec(
            &Action::PointerMode {
                to: "toggle".into(),
            },
            |_| {},
        )
        .unwrap();
        assert!(mode::is_mouse(), "toggle 要真的切过去");
        exec(&Action::PointerMode { to: "nav".into() }, |_| {}).unwrap();
        assert!(!mode::is_mouse());
        assert!(exec(
            &Action::PointerMode {
                to: "瞎写".into()
            },
            |_| {}
        )
        .is_err());
    }

    #[test]
    fn focus_input_action_needs_no_arguments() {
        let a: Action = serde_json::from_str(r#"{"kind":"focusInput"}"#).unwrap();
        assert_eq!(a, Action::FocusInput);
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
        let t3: Action = serde_json::from_str(
            r#"{"kind":"t3","args":["thread","list"],"fallback":{"kind":"text","text":"x"}}"#,
        )
        .unwrap();
        assert_eq!(
            t3,
            Action::T3 {
                args: vec!["thread".into(), "list".into()],
                fallback: Some(Box::new(Action::Text { text: "x".into() })),
            }
        );
        let orca: Action = serde_json::from_str(
            r#"{"kind":"orca","method":"session/list","params":{"cwd":null}}"#,
        )
        .unwrap();
        assert_eq!(
            orca,
            Action::Orca {
                method: "session/list".into(),
                params: serde_json::json!({"cwd": null}),
                fallback: None,
            }
        );
        let mode: Action = serde_json::from_str(r#"{"kind":"pointerMode","to":"toggle"}"#).unwrap();
        assert_eq!(
            mode,
            Action::PointerMode {
                to: "toggle".into()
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
