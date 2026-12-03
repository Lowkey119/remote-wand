# remote-wand

> 手里一块小米蓝牙遥控器，一按指挥电脑上的编码代理（herdr / orca / t3 code / ghostty …）。

独立的系统级常驻外挂：遥控器连上它，它看前台是谁、自动用该应用专属的按键映射表，
把按键翻译成动作——**系统注入保底，有控制接口的应用（herdr / orca / t3 code）走接口开小灶**。

从 llm-switch 的遥控器模块脱胎，但**不复制代码**：Rust 核心从零重构，对照旧仓绕开当年踩过的坑；
llm-switch 本体及其遥控器原样不动，两边各自演化。

## 计划与门禁

- 计划（唯一口径）：`docs/plans/2026-12-03-遥控器驱动产品计划.md`（**本地维护，不入库**）
- 门禁（每片收尾全绿才提交）：

```sh
bash scripts/gates.sh
```

## 结构

```
src-tauri/   Rust 后端（Tauri 2）
ui/          前端（React + Tailwind，Tauri 壳）
scripts/     门禁等脚本
docs/        计划文档（仅本地，不入库）
```
