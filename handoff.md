# HANDOFF — remote-wand

> 给下一个会话的你：这是唯一状态入口。计划见 `docs/plans/`，队列见 `docs/plans/队列.md`，提交历史见 `git log`。

- 更新时间：2026-12-03
- 当前版本：**v0.1.4**（`0fc71e7`），双仓已推（Gitee `origin` / GitHub `github`，含 tag）。
- 门禁 `bash scripts/gates.sh` 全绿（fmt / clippy / cargo test / ui build / ui lint）。

## 已落地

- **S1 脚手架**：Tauri 2 空壳 + React/Tailwind 前端 + 门禁 + AGENTS.md + CI 双仓工作流。
- **S2 遥控器 HID 按键通道**（计划第一条竖切片）：
  - `src-tauri/src/remote/`：`profile`（设备档案：小米 RC001/RC003 `0x2717:0x32B8`、1 代 `0x32B0`，VID/PID 认领 + usage 键表）、
    `keys`（报告解码 `report_id` + 小端 u16 usage 对、按下/释放边沿差分成环）、
    `hid`（5s 扫描节拍认领 → 共享打开 → 读线程 → 按键落日志 + `remote://key` / `remote://status` 事件）。
  - `remote_status` 命令给页面读初始状态；`tracing` 已接（默认 `remote=info`，`RUST_LOG` 可覆盖）。
  - **只共享打开、不抢独占**：独占 = 系统收不到任何事件，注入层（S4）没落地前抢过来只会把遥控器变成死设备。

- **S4 macOS 系统注入保底**：`remote/inject/`（`mod` 平台无关 API + `macos` 实现）。
  对外只有 `Injection`（Key/Text/MouseMove/MouseClick）与 `send()`；`send` 一律经
  `run_on_main_thread` 投递。键走 CGEvent（修饰键走 FlagsChanged），文本/鼠标走 enigo。
  注入事件带 `EVENT_MARKER` 指纹，供后续抑制器放行自己的事件。

- **S6 按键三槽映射**：`remote/mapping.rs`（三槽表 + 手势判定器：双击窗 300ms、长按 550ms 到点即判，
  由读线程读超时节拍驱动）+ `remote/actions.rs`（发快捷键 / 注入文本 / 打开应用 / 运行命令）。
  映射表文件：`~/Library/Application Support/remote-wand/mapping.json`（内置表**全空**，
  共享模式下多绑一键就多一次重复动作）。现存一份示例：`{"ok":{"double":{"kind":"openApp","name":"TextEdit"}}}`
  ——双击确认开 TextEdit，就是 S6 的物理复核入口。**这一段我没能亲验**（要人按一次遥控器）。

- **S7 授权体检**：`remote/perms.rs`（辅助功能 `AXIsProcessTrusted` + 输入监控 `IOHIDCheckAccess`，
  各带「缺了会怎样」）+ 命令 `remote_perms` / `remote_perm_open`；启动缺项直接 warn 到日志。
- **S6 手势→动作链路**：读线程读超时节拍驱动 `GestureTracker`，命中槽走 `actions::exec`。

## 待用户拍板

`docs/plans/待用户确认.md` **Q1**：orca / t3 / herdr 的 TUI 形态跑在终端里，前台 bundle id 是终端的，
「前台是 orca」认不出来 → S5 已挪表尾 blocked。推荐先按终端 bundle id 落地换表机制，
会话级识别随深灶片再补。

- 本机已配对「小米蓝牙语音遥控器」= `0x2717:0x32B8`，固件 2671，走 BLE。
- 一次按键实测会**三条重复日志**，根因是 BLE 设备的多个 HID 集合在 hidapi 里塌成同一路径；
  已改为「先抢占路径再打开」，现在一次按键一条 press + 一条 release。
- 真机自检：`cd src-tauri && cargo test --lib -- --ignored`（需遥控器开机在线，CI 不跑）。
- Tauri CLI 以「最近的 package.json 所在目录」为工作目录跑 `beforeDevCommand`，本仓就是 `ui/`；
  跑 dev 用仓库根：`PATH="$PWD/ui/node_modules/.bin:$PATH" tauri dev`。

- 注入通路自检：`cargo test --lib -- --ignored`（需辅助功能授权；本机终端已授权）。
  会话级 `CGEventTap` 探针收到注入的 F13 + 标记即算通。
  两个坑记在测试注释里：tap 不挂 runloop 永远收不到事件；模式串必须是真实字符串，
  `kCFRunLoopCommonModes` 是哨兵常量（CF 按指针同一性判断），挂上去等于没挂。

## 下一步

S5 被 Q1 卡住（表尾 blocked），下一条可自主推进的是 **S8 设置界面骨架**：
连接状态 + 实时按键流 + 授权体检 + 映射表编辑（含写盘）。它同时把 S2/S6/S7 已落地但
只能看日志的部分变成用户能自己验的东西。开工前按 AGENTS.md 先过 impeccable 审查再进门禁。
旧仓页面只读参考：`~/myllm/llm-switch-code/ui/src/pages/remote`。

欠账两笔：① 独占模式 + 事件抑制账本（现在一直共享打开，绑了槽的键会「原生 + 动作」双份）；
② 映射表编辑与写盘归 S8。

## 口径提醒

- `docs/` 只留本地、不入库；队列唯一真相是 `docs/plans/队列.md`。
- 版本号三处同步：`src-tauri/tauri.conf.json` + `src-tauri/Cargo.toml` + `ui/package.json`（另 `Cargo.lock`）。
