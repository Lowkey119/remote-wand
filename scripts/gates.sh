#!/usr/bin/env bash
# 一条命令跑完本仓库全部门禁（每片收尾必须全绿才能提交）。
# 结构借鉴 llm-switch 的同名脚本；脚手架阶段还没有 gui 特性与遥控器平台层，
# 特性门禁（clippy --features gui、跨编译检查）等对应切片进来时再补。
set -euo pipefail

root="$(cd "$(dirname "${BASH_SOURCE[0]}")/.." && pwd)"
cd "$root/src-tauri"

echo "── rustfmt"
cargo fmt --all -- --check

echo "── clippy"
cargo clippy --all-targets -- -D warnings

echo "── cargo test"
cargo test

echo "── ui build"
(cd "$root/ui" && npm run build)

echo "── ui lint"
(cd "$root/ui" && npm run lint)

echo "── 全部通过"
