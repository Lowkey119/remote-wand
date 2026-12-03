# HANDOFF — remote-wand

> 给下一个会话的你：这是唯一状态入口。计划见 `docs/plans/`，提交历史见 `git log`。

- 更新时间：2026-12-03
- 当前状态：**脚手架已建立并推双仓**（`main` = `17e0d26` 后续提交）。
  - Gitee：`lowkey110/remote-wand`（origin）· GitHub：`Lowkey119/remote-wand`（github）
  - GitHub Actions ci 首跑 success（ui + rust 两 job，8m22s）
  - 门禁 `bash scripts/gates.sh` 全绿（fmt / clippy / cargo test / ui build / ui lint）
- 计划：`docs/plans/2026-12-03-遥控器驱动产品计划.md`（唯一口径，八条关键决策已拍板；**仅本地，不入库**）。
- 脚手架内容：Tauri 2 空壳（Rust ping → UI pong 验证 IPC）+ React/Tailwind 前端 + `scripts/gates.sh` 门禁 + AGENTS.md + CI 双仓工作流（ci.yml / release.yml / gitee-release-sync.sh）。
- **下一步**：按计划第六节走第一条竖切片（蓝牙连接 + 按键打印到日志，打通"遥控器按 → 程序收到"最短链路）。
- 待办明细见计划"功能清单"与 AGENTS.md"待定"节。
