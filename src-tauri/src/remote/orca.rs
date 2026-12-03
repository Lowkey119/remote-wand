//! orca 深灶（计划 §三 必做 6）：走 orca-agent 守护模式的 ACP 协议。
//!
//! 协议事实核对自 `~/myllm/orca-upstream/`（`docs/acp-daemon.md`）与
//! `agent-client-protocol-schema` 1.10 源码，详见
//! `docs/plans/2026-12-04-orca-深灶调研笔记.md`：
//! - 守护进程默认 socket：`$ORCA_HOME/acp/daemon.sock`，未设 `ORCA_HOME` 时 `~/.orca/acp/daemon.sock`。
//! - 传输：本地 Unix socket 上的换行分隔 JSON-RPC 2.0（ACP v1）。
//! - 先 `initialize`，再发真正的方法：`session/list` 列会话、`session/prompt` 发话、
//!   `session/cancel` 取消（这是条通知，没有回应）、`session/load` 续会话。
//! - 回应按 `id` 对上；中间夹着的 `session/update` 之类通知一律跳过。
//! - 守护进程不因连接断开停下手上的活，所以超时只是「不等了」，不是「没送到」。
//!
//! 每次动作一条短连接（同 herdr：低频动作不值常驻连接的复杂度）。
//! shortcut: 只做 macOS/Unix socket；orca-agent 自己在非 Unix 平台也明说不支持本地 socket。

use std::io::{BufRead, BufReader, Write};
use std::os::unix::net::UnixStream;
use std::path::{Path, PathBuf};
use std::time::Duration;

/// 本地 socket 正常是毫秒级；超时即视为守护进程不在线，交给调用方回落。
const TIMEOUT: Duration = Duration::from_millis(1500);

/// ACP 协议版本（v1）。
const PROTOCOL_VERSION: u8 = 1;

/// socket 路径解析（纯函数，env 取值由调用方给，单测不碰进程环境）。
fn socket_path_in(env: impl Fn(&str) -> Option<String>) -> Option<PathBuf> {
    match env("ORCA_HOME") {
        Some(home) => Some(PathBuf::from(home).join("acp/daemon.sock")),
        None => env("HOME").map(|home| PathBuf::from(home).join(".orca/acp/daemon.sock")),
    }
}

pub fn socket_path() -> Option<PathBuf> {
    socket_path_in(|key| std::env::var(key).ok())
}

/// 调一条 ACP 方法，成功返回 `result`。连不上、超时、对端报错都是 `Err`。
pub fn call(method: &str, params: serde_json::Value) -> Result<serde_json::Value, String> {
    let path = socket_path().ok_or("拿不到用户目录，定位不了 orca 守护 socket")?;
    call_at(&path, method, params)
}

/// 指定 socket 的调用（测试与将来的多实例用）。
pub fn call_at(
    path: &Path,
    method: &str,
    params: serde_json::Value,
) -> Result<serde_json::Value, String> {
    let mut stream = UnixStream::connect(path)
        .map_err(|e| format!("orca 守护不在线（{}）：{e}", path.display()))?;
    stream
        .set_read_timeout(Some(TIMEOUT))
        .and_then(|()| stream.set_write_timeout(Some(TIMEOUT)))
        .map_err(|e| e.to_string())?;

    // ACP 要求先握手，否则守护进程会拒掉后面的请求。
    rpc(
        &mut stream,
        Some(1),
        "initialize",
        serde_json::json!({
            "protocolVersion": PROTOCOL_VERSION,
            "clientCapabilities": {},
            "clientInfo": { "name": "remote-wand", "version": env!("CARGO_PKG_VERSION") },
        }),
    )?;
    // session/cancel 在 ACP 里是通知：发出去就完事，没有回应可等。
    let id = if method == "session/cancel" {
        None
    } else {
        Some(2)
    };
    rpc(&mut stream, id, method, params)
}

/// 发一条 JSON-RPC 并等 `id` 对应的回应；`id` 为 `None` 表示通知，发完即返回。
fn rpc(
    stream: &mut UnixStream,
    id: Option<u8>,
    method: &str,
    params: serde_json::Value,
) -> Result<serde_json::Value, String> {
    let mut request = serde_json::Map::new();
    request.insert("jsonrpc".into(), serde_json::json!("2.0"));
    if let Some(id) = id {
        request.insert("id".into(), serde_json::json!(id));
    }
    request.insert("method".into(), serde_json::json!(method));
    request.insert(
        "params".into(),
        if params.is_null() {
            serde_json::json!({})
        } else {
            params
        },
    );

    let mut line =
        serde_json::to_vec(&serde_json::Value::Object(request)).map_err(|e| e.to_string())?;
    line.push(b'\n');
    stream
        .write_all(&line)
        .and_then(|()| stream.flush())
        .map_err(|e| format!("请求发不出去：{e}"))?;
    let Some(id) = id else {
        return Ok(serde_json::Value::Null);
    };

    let mut reader = BufReader::new(&*stream);
    loop {
        let mut raw = String::new();
        let read = reader
            .read_line(&mut raw)
            .map_err(|e| format!("读不到 orca 回应：{e}"))?;
        if read == 0 {
            return Err("orca 守护断了连接".into());
        }
        let Ok(value) = serde_json::from_str::<serde_json::Value>(&raw) else {
            continue; // 不是 JSON 的行直接忽略
        };
        if value.get("id").and_then(|v| v.as_u64()) != Some(id as u64) {
            continue; // 通知或别人的回应
        }
        if let Some(error) = value.get("error") {
            let code = error
                .get("code")
                .and_then(|c| c.as_i64())
                .unwrap_or_default();
            let message = error
                .get("message")
                .and_then(|m| m.as_str())
                .unwrap_or("未知错误");
            return Err(format!("orca 拒绝（{code}）：{message}"));
        }
        return Ok(value
            .get("result")
            .cloned()
            .unwrap_or(serde_json::Value::Null));
    }
}

/// 结果落日志。`session/list` 把会话逐条点出来——「列会话」就是靠这个键按出来的。
pub fn log_result(method: &str, result: &serde_json::Value) {
    if method != "session/list" {
        tracing::debug!(target: "remote::orca", method, "小灶指令已执行");
        return;
    }
    let sessions: Vec<String> = result
        .get("sessions")
        .and_then(|s| s.as_array())
        .map(|list| {
            list.iter()
                .map(|s| {
                    let title = s
                        .get("title")
                        .and_then(|t| t.as_str())
                        .unwrap_or("无题会话");
                    let id = s.get("sessionId").and_then(|i| i.as_str()).unwrap_or("?");
                    format!("{title}（{id}）")
                })
                .collect()
        })
        .unwrap_or_default();
    if sessions.is_empty() {
        tracing::info!(target: "remote::orca", "orca 上现在没有会话");
    } else {
        tracing::info!(target: "remote::orca", count = sessions.len(),
            sessions = %sessions.join("、"), "orca 会话列表");
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn socket_path_follows_orca_resolution_order() {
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
            Some(PathBuf::from("/home/u/.orca/acp/daemon.sock"))
        );
        assert_eq!(
            socket_path_in(env(&[("HOME", "/home/u"), ("ORCA_HOME", "/tmp/orca")])),
            Some(PathBuf::from("/tmp/orca/acp/daemon.sock"))
        );
        assert_eq!(socket_path_in(env(&[])), None);
    }

    /// 假守护：按脚本逐行回应。收到的请求行都塞回通道，供断言。
    fn fake_daemon(
        name: &str,
        replies: Vec<&'static str>,
    ) -> (PathBuf, std::sync::mpsc::Receiver<String>) {
        // 每个测试一个独立目录：socket 路径撞车会让并行测试互相抢连接。
        let dir = std::env::temp_dir().join(format!("remote-wand-orca-{name}"));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        let sock = dir.join("daemon.sock");
        let _ = std::fs::remove_file(&sock);
        let listener = std::os::unix::net::UnixListener::bind(&sock).unwrap();
        let (tx, rx) = std::sync::mpsc::channel();
        std::thread::spawn(move || {
            if let Ok((stream, _)) = listener.accept() {
                let mut writer = stream.try_clone().unwrap();
                let mut reader = BufReader::new(&stream);
                for reply in replies {
                    let mut line = String::new();
                    if reader.read_line(&mut line).is_err() {
                        break;
                    }
                    let _ = tx.send(line);
                    let _ = writer.write_all(reply.as_bytes());
                    let _ = writer.write_all(b"\n");
                }
                // 脚本跑完别立刻关：继续把余下的请求行转出去，等客户端自己收摊
                // （session/cancel 是通知，就是靠这条路看见）。
                let mut extra = String::new();
                while reader.read_line(&mut extra).is_ok_and(|n| n > 0) {
                    let _ = tx.send(extra.clone());
                    extra.clear();
                }
            }
        });
        (sock, rx)
    }

    #[test]
    fn call_initializes_then_sends_the_real_method() {
        let (sock, rx) = fake_daemon(
            "list",
            vec![
                // 先塞一条通知再回握手：客户端要跳过它，继续等自己那条回应
                r#"{"jsonrpc":"2.0","method":"session/update","params":{"sessionId":"s1"}}
{"jsonrpc":"2.0","id":1,"result":{"protocolVersion":1}}"#,
                r#"{"jsonrpc":"2.0","id":2,"result":{"sessions":[{"sessionId":"s1","title":"修测试"}]}}"#,
            ],
        );
        let result = call_at(&sock, "session/list", serde_json::json!({})).expect("应成功");
        assert_eq!(result["sessions"][0]["title"], "修测试");
        let first = rx.recv().unwrap();
        assert!(
            first.contains("\"initialize\""),
            "第一行必须是握手：{first}"
        );
        assert!(
            first.contains("\"jsonrpc\":\"2.0\""),
            "要带 jsonrpc 版本：{first}"
        );
        let second = rx.recv().unwrap();
        assert!(
            second.contains("session/list"),
            "第二行才是真方法：{second}"
        );
        log_result("session/list", &result);
    }

    #[test]
    fn jsonrpc_error_becomes_err() {
        let (sock, _) = fake_daemon(
            "err",
            vec![
                r#"{"jsonrpc":"2.0","id":1,"result":{"protocolVersion":1}}"#,
                r#"{"jsonrpc":"2.0","id":2,"error":{"code":-32602,"message":"Invalid params"}}"#,
            ],
        );
        let err =
            call_at(&sock, "session/load", serde_json::json!({"sessionId": "x"})).unwrap_err();
        assert!(err.contains("-32602"), "要带上 JSON-RPC 错误码：{err}");
    }

    #[test]
    fn cancel_is_a_notification_and_waits_for_nothing() {
        let (sock, rx) = fake_daemon(
            "cancel",
            vec![r#"{"jsonrpc":"2.0","id":1,"result":{"protocolVersion":1}}"#],
        );
        // 守护只回了握手；session/cancel 没有回应，客户端不该等到超时
        call_at(
            &sock,
            "session/cancel",
            serde_json::json!({"sessionId": "s1"}),
        )
        .expect("通知发出去就算成");
        rx.recv().expect("握手");
        let second = rx.recv().unwrap();
        assert!(second.contains("session/cancel"), "{second}");
        assert!(!second.contains("\"id\""), "通知不该带 id：{second}");
    }

    #[test]
    fn unreachable_socket_is_an_err() {
        let err = call_at(
            Path::new("/tmp/does-not-exist-orca.sock"),
            "session/list",
            serde_json::json!({}),
        )
        .unwrap_err();
        assert!(err.contains("不在线"), "连不上要说清是连不上：{err}");
    }
}
