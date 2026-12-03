//! herdr 深灶（计划 §三 必做 6）：走 herdr 自己的 socket API，不是模拟键盘。
//!
//! 协议事实全部核对自 `~/myllm/herdr/`（2026-12-04，详见
//! `docs/plans/2026-12-04-herdr-深灶调研笔记.md`）：
//! - 传输：本地 Unix socket，换行分隔 JSON，一行一个请求、一行一个响应。
//! - 路径：`HERDR_SOCKET_PATH` > `HERDR_SESSION=<名>` 的会话 socket > 默认 `~/.config/herdr/herdr.sock`。
//! - 请求 `{"id":..,"method":"pane.split","params":{..}}`；成功 `{"id":..,"result":{..}}`，
//!   失败 `{"id":..,"error":{"code":..,"message":..}}`。
//! - `pane_id` 省略时 herdr 用「服务器当前聚焦的 pane」，遥控器在 herdr 外面按正好用得上。
//!
//! 每次动作一条短连接：遥控器动作低频，常驻连接换来的重连复杂度不值。
//! shortcut: 只做 macOS Unix socket；Windows 是命名管道，随平台片（S14）再议。

use std::io::{BufRead, BufReader, Write};
use std::os::unix::net::UnixStream;
use std::path::{Path, PathBuf};
use std::time::Duration;

/// 本地 socket 正常是毫秒级；超时就当 herdr 不在线，交给调用方回落保底动作。
const TIMEOUT: Duration = Duration::from_millis(800);

/// socket 路径解析（照 herdr 自己的口径）。纯函数：env 取值由调用方给，单测不必碰进程环境。
fn socket_path_in(env: impl Fn(&str) -> Option<String>) -> Option<PathBuf> {
    if let Some(path) = env("HERDR_SOCKET_PATH") {
        return Some(PathBuf::from(path));
    }
    let home = env("HOME")?;
    let base = PathBuf::from(home).join(".config/herdr");
    let session = match env("HERDR_SESSION") {
        Some(name) => base.join("sessions").join(name),
        None => base,
    };
    Some(session.join("herdr.sock"))
}

pub fn socket_path() -> Option<PathBuf> {
    socket_path_in(|key| std::env::var(key).ok())
}

/// 调一条 herdr 方法，成功返回 `result`。连不上、超时、herdr 拒绝都是 `Err`，
/// 由调用方按计划的统一回落规则决定怎么办（见 `actions::exec`）。
/// 同步阻塞：跑在读线程上，最坏堵 `TIMEOUT`，遥控器低频动作可接受。
pub fn call(method: &str, params: serde_json::Value) -> Result<serde_json::Value, String> {
    let path = socket_path().ok_or("拿不到用户目录，定位不了 herdr socket")?;
    call_at(&path, method, params)
}

/// 指定 socket 路径的调用（`call` 走环境变量解析，这条给测试和将来的多实例用）。
pub fn call_at(
    path: &Path,
    method: &str,
    params: serde_json::Value,
) -> Result<serde_json::Value, String> {
    let mut stream = UnixStream::connect(path)
        .map_err(|e| format!("herdr 不在线（{}）：{e}", path.display()))?;
    stream
        .set_read_timeout(Some(TIMEOUT))
        .and_then(|()| stream.set_write_timeout(Some(TIMEOUT)))
        .map_err(|e| e.to_string())?;

    let params = if params.is_null() {
        serde_json::json!({})
    } else {
        params
    };
    let request = serde_json::json!({ "id": "remote-wand", "method": method, "params": params });
    let mut line = serde_json::to_vec(&request).map_err(|e| e.to_string())?;
    line.push(b'\n');
    stream
        .write_all(&line)
        .and_then(|()| stream.flush())
        .map_err(|e| format!("请求发不出去：{e}"))?;

    let mut raw = String::new();
    BufReader::new(&stream)
        .read_line(&mut raw)
        .map_err(|e| format!("读不到 herdr 回应：{e}"))?;
    if raw.trim().is_empty() {
        return Err("herdr 没回应".into());
    }
    let value: serde_json::Value =
        serde_json::from_str(&raw).map_err(|e| format!("回应看不懂：{e}"))?;
    if let Some(error) = value.get("error") {
        return Err(format!("herdr 拒绝：{}", error_text(error)));
    }
    Ok(value
        .get("result")
        .cloned()
        .unwrap_or(serde_json::Value::Null))
}

fn error_text(error: &serde_json::Value) -> String {
    let code = error
        .get("code")
        .and_then(|c| c.as_str())
        .unwrap_or("unknown");
    let message = error.get("message").and_then(|m| m.as_str()).unwrap_or("");
    format!("{code} {message}").trim().to_string()
}

/// 结果落日志。`agent.list` 单独点名卡住的 agent——「查谁卡住」就是靠这个键按出来的。
pub fn log_result(method: &str, result: &serde_json::Value) {
    if method != "agent.list" {
        tracing::debug!(target: "remote::herdr", method, "小灶指令已执行");
        return;
    }
    let blocked: Vec<String> = result
        .get("agents")
        .and_then(|a| a.as_array())
        .map(|agents| {
            agents
                .iter()
                .filter(|a| a.get("agent_status").and_then(|s| s.as_str()) == Some("blocked"))
                .map(agent_label)
                .collect()
        })
        .unwrap_or_default();
    if blocked.is_empty() {
        tracing::info!(target: "remote::herdr", "查了一圈，没有 agent 在等人");
    } else {
        tracing::info!(target: "remote::herdr", blocked = %blocked.join("、"), "这些 agent 卡住等人");
    }
}

/// agent 的人话名：优先展示名，退到 agent 类型，再退到 pane id。
fn agent_label(agent: &serde_json::Value) -> String {
    ["display_agent", "name", "agent"]
        .iter()
        .find_map(|key| agent.get(*key).and_then(|v| v.as_str()))
        .unwrap_or_else(|| {
            agent
                .get("pane_id")
                .and_then(|v| v.as_str())
                .unwrap_or("未知 agent")
        })
        .to_string()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn socket_path_follows_herdr_resolution_order() {
        // 环境变量取值器：测试不碰真实环境，免得并行测试互相踩。
        fn env<'a>(pairs: &'a [(&'a str, &'a str)]) -> impl Fn(&str) -> Option<String> + 'a {
            move |key| {
                pairs
                    .iter()
                    .find(|(k, _)| *k == key)
                    .map(|(_, v)| (*v).to_string())
            }
        }
        assert_eq!(
            socket_path_in(env(&[("HOME", "/home/u")])),
            Some(PathBuf::from("/home/u/.config/herdr/herdr.sock"))
        );
        assert_eq!(
            socket_path_in(env(&[("HOME", "/home/u"), ("HERDR_SESSION", "work")])),
            Some(PathBuf::from(
                "/home/u/.config/herdr/sessions/work/herdr.sock"
            ))
        );
        assert_eq!(
            socket_path_in(env(&[
                ("HOME", "/home/u"),
                ("HERDR_SOCKET_PATH", "/tmp/s.sock")
            ])),
            Some(PathBuf::from("/tmp/s.sock"))
        );
        assert_eq!(socket_path_in(env(&[])), None);
    }

    /// 假 herdr：接一条连接，读一行请求，回一行 `reply`。返回收到的请求行。
    fn fake_herdr(reply: &'static str) -> (PathBuf, std::sync::mpsc::Receiver<String>) {
        let dir = std::env::temp_dir().join(format!(
            "remote-wand-herdr-{}-{}",
            std::process::id(),
            std::thread::current().name().unwrap_or("t").len()
        ));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        let sock = dir.join("herdr.sock");
        let listener = std::os::unix::net::UnixListener::bind(&sock).unwrap();
        let (tx, rx) = std::sync::mpsc::channel();
        std::thread::spawn(move || {
            if let Ok((mut stream, _)) = listener.accept() {
                let mut line = String::new();
                if BufReader::new(&stream).read_line(&mut line).is_ok() {
                    let _ = tx.send(line);
                }
                let _ = stream.write_all(reply.as_bytes());
                let _ = stream.write_all(b"\n");
            }
        });
        (sock, rx)
    }

    #[test]
    fn call_sends_one_json_line_and_returns_result() {
        let (sock, rx) = fake_herdr(r#"{"id":"remote-wand","result":{"type":"pong"}}"#);
        let result = call_at(&sock, "ping", serde_json::Value::Null).expect("调用应成功");
        assert_eq!(result["type"], "pong");
        let sent = rx.recv().unwrap();
        assert!(sent.ends_with('\n'), "请求行必须以换行结尾：{sent}");
        let parsed: serde_json::Value = serde_json::from_str(&sent).unwrap();
        assert_eq!(parsed["method"], "ping");
        assert_eq!(
            parsed["params"],
            serde_json::json!({}),
            "空 params 要发成空对象"
        );
    }

    #[test]
    fn herdr_error_becomes_err() {
        let (sock, _) = fake_herdr(
            r#"{"id":"remote-wand","error":{"code":"agent_blocked","message":"在等人"}}"#,
        );
        let err = call_at(
            &sock,
            "agent.prompt",
            serde_json::json!({"target": "codex", "text": "继续"}),
        )
        .unwrap_err();
        assert!(
            err.contains("agent_blocked"),
            "错误要带上 herdr 的 code：{err}"
        );
    }

    #[test]
    fn unreachable_socket_is_an_err() {
        let err = call_at(
            Path::new("/tmp/does-not-exist-remote-wand.sock"),
            "ping",
            serde_json::Value::Null,
        )
        .unwrap_err();
        assert!(err.contains("不在线"), "连不上要说清是连不上：{err}");
    }

    #[test]
    fn blocked_agents_get_named() {
        let result = serde_json::json!({"type":"agent_list","agents":[
            {"pane_id":"w1:p1","display_agent":"codex","agent_status":"blocked"},
            {"pane_id":"w1:p2","agent":"claude","agent_status":"working"}
        ]});
        assert_eq!(agent_label(&result["agents"][0]), "codex");
        assert_eq!(agent_label(&result["agents"][1]), "claude");
        log_result("agent.list", &result);
    }
}
