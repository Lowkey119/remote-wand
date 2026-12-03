//! 命令行小灶的公共底座（计划 §三 必做 6）：找到外部命令、有界等它跑完。
//!
//! t3 code 的对外口子就是它的官方命令行（见
//! `docs/plans/2026-12-04-t3code-深灶调研笔记.md`），orca 那条同类口子也走这里。
//! 与 `actions::spawn` 的区别：那条是发完不管，这条要等结果——非零退出就是「口子不通」，
//! 得据此触发计划的统一回落。

use std::os::unix::fs::PermissionsExt;
use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};
use std::sync::mpsc;
use std::time::Duration;

/// 找可执行文件时额外要探的目录：GUI 进程从 Finder 起，PATH 常常只有系统那四个。
const EXTRA_DIRS: &[&str] = &[".local/bin", "/usr/local/bin", "/opt/homebrew/bin"];

/// 按 PATH + 常见安装位置找命令。带斜杠的当作路径直查。
pub fn find_binary(program: &str) -> Option<PathBuf> {
    if program.contains('/') {
        let path = PathBuf::from(program);
        return if executable(&path) { Some(path) } else { None };
    }
    let path = std::env::var_os("PATH").unwrap_or_default();
    let home = std::env::var_os("HOME").map(PathBuf::from);
    std::env::split_paths(&path)
        .chain(EXTRA_DIRS.iter().filter_map(|dir| {
            if dir.starts_with('/') {
                Some(PathBuf::from(dir))
            } else {
                home.as_ref().map(|home| home.join(dir))
            }
        }))
        .map(|dir| dir.join(program))
        .find(|candidate| executable(candidate))
}

fn executable(path: &Path) -> bool {
    std::fs::metadata(path)
        .map(|m| m.is_file() && m.permissions().mode() & 0o111 != 0)
        .unwrap_or(false)
}

/// 跑一条命令并等它跑完（最多 `timeout`）。成功返回 stdout，失败给出可诊断的原因。
/// shortcut: 超时只是不再等它，子进程继续跑完自己那一轮；遥控器场景不需要强杀。
pub fn run(program: &Path, args: &[String], timeout: Duration) -> Result<String, String> {
    let child = Command::new(program)
        .args(args)
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .spawn()
        .map_err(|e| format!("{} 起不来：{e}", program.display()))?;
    let (tx, rx) = mpsc::channel();
    std::thread::spawn(move || {
        let _ = tx.send(child.wait_with_output());
    });
    match rx.recv_timeout(timeout) {
        Ok(Ok(out)) => {
            let stdout = String::from_utf8_lossy(&out.stdout).trim().to_string();
            if out.status.success() {
                Ok(stdout)
            } else {
                let stderr = String::from_utf8_lossy(&out.stderr).trim().to_string();
                let reason = if stderr.is_empty() { stdout } else { stderr };
                let code = out
                    .status
                    .code()
                    .map(|code| code.to_string())
                    .unwrap_or_else(|| "被信号终止".into());
                Err(format!("退出码 {code}：{reason}"))
            }
        }
        Ok(Err(e)) => Err(format!("等它跑完失败：{e}")),
        // RecvTimeoutError 不区分「超时」和「线程没了」，这里只可能是超时。
        Err(_) => Err(format!("{} 秒内没跑完", timeout.as_secs_f32())),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// 临时可执行脚本，测完留在原地（进程退出后由系统清 tmp）。
    fn script(name: &str, body: &str) -> PathBuf {
        let path =
            std::env::temp_dir().join(format!("remote-wand-cli-{}-{}", std::process::id(), name));
        std::fs::write(&path, format!("#!/bin/sh\n{body}\n")).unwrap();
        std::fs::set_permissions(&path, std::fs::Permissions::from_mode(0o755)).unwrap();
        path
    }

    #[test]
    fn finds_binaries_on_path_and_rejects_non_executables() {
        assert!(
            find_binary("sh").is_some(),
            "PATH 上的 sh 都找不到就说不过去了"
        );
        assert!(find_binary("definitely-not-a-command-xyz").is_none());
        let script = script("exec-me", "exit 0");
        assert_eq!(find_binary(script.to_str().unwrap()), Some(script.clone()));
        let not_exec = std::env::temp_dir().join(format!("rw-noexec-{}", std::process::id()));
        std::fs::write(&not_exec, "x").unwrap();
        std::fs::set_permissions(&not_exec, std::fs::Permissions::from_mode(0o644)).unwrap();
        assert_eq!(find_binary(not_exec.to_str().unwrap()), None);
    }

    #[test]
    fn run_reports_stdout_exit_code_and_timeout() {
        let ok = script("ok", "echo 你好");
        assert_eq!(run(&ok, &[], Duration::from_secs(5)).unwrap(), "你好");

        let bad = script("bad", "echo 出事了 >&2\nexit 3");
        let err = run(&bad, &[], Duration::from_secs(5)).unwrap_err();
        assert!(err.contains("退出码 3"), "{err}");
        assert!(err.contains("出事了"), "stderr 要进错误信息：{err}");

        let slow = script("slow", "sleep 5");
        let err = run(&slow, &[], Duration::from_millis(100)).unwrap_err();
        assert!(err.contains("没跑完"), "{err}");
    }

    #[test]
    fn run_passes_args_verbatim() {
        let script = script("args", r#"echo "$1|$2""#);
        let out = run(
            &script,
            &["thread".to_string(), "send \"带 引号 和空格\"".to_string()],
            Duration::from_secs(5),
        )
        .unwrap();
        assert_eq!(out, "thread|send \"带 引号 和空格\"");
    }
}
