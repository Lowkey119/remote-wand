# HANDOFF — remote-wand

> 给下一个会话的你：这是唯一状态入口。计划见 `docs/plans/`，队列见 `docs/plans/队列.md`，提交历史见 `git log`。

- 更新时间：2026-12-25
- 当前版本：**v0.1.35**（对账缺口复核：修三项真缺陷 + 缺口补录 + 路径/文案更正）；**移植计划收口**（2026-12-24 覆盖审计「计划必做项 → 队列行」干净），但**队列未清空**——新增 `F2` 行承接 20 项未修缺口。**推送已完成**：origin（gitee）、github、hub 三远端 main + 全 tag（逐个 ls-remote 复核）。
  - **github 推不动的真根因不是凭证**：`~/.gitconfig` 里全局 `http.version=HTTP/1.1` 让 git 连 github.com 卡在 TLS/HTTP 协商上 75 秒超时（curl 直连同一 URL 0.42 秒返 200，DNS 与 443 端口都通）。解法：`git -c http.version=HTTP/2 push github main --tags`。该配置对 gitee 无影响，**别为了 github 去改全局配置**，按次覆盖即可。历史记载的「168 token 对 github 401」是另一件事，与本次推送无关。
  - **⚠️ 2026-12-25 独立复核推翻了「对账漏折项清零」**：同日两份独立对账（UI 面 + 后端命令面）逐文件重核，查出 23 项源仓有、本仓无、且 docs 无拍板依据的缺口。明细见 `docs/迁移对账台账-缺口补录.md`（已修 3 项、未修 20 项、原台账笔误 3 处）。队列已加 `F2` 行承接。
  - 2026-12-25 已修三项真缺陷：① 删宏的引用守卫漏扫 `quickpanel.json` 且判据不认面板侧形状（`macros.rs::referenced()`，配端到端测试 + 变异验证）；② 增益滑杆上限 1000 与后端校验 3000 打架（`VoiceDock.tsx` 提 `GAIN_MAX`）；③ 快捷键文案「三个」实为四个（S28b 加了 typing，4 处统一）。
  - `AGENTS.md` 的 `~/myllm/*` 源仓路径本机全不存在，已改为实际位置并标明 herdr/t3code 本机无源码。
- 门禁 `bash scripts/gates.sh` 全绿（fmt / clippy / cargo test 108 / ui build / ui lint）。**注意**：`ui/node_modules` 缺失时 `tsc: command not found` 会断在 ui build 但脚本照样往下走——门禁对「依赖没装」是静默半绿的，跑前先确认 `ui/node_modules` 在。
- 2026-12-05 补记：**S17 已落地**——独占优先（先过输入监控权限门）/共享回退（powermap 动态禁绑键）+ 未绑键 kVK/系统键回注 + RepeatGate 连发 + 被占说破。本机 BLE 遥控器 seize 报 0xE00002C1 privilege violation，实际走共享主路；真机手感/连发/电源键仍待用户按一次确认。语音键在 S12 前无原生等价，独占下不动作并日志说破。
- 2026-12-22 补记（**mygoal 口径：每切片仅本地提交，计划完成后统一提交推送**）：收敛了 12-09 遗留的 S21/S22/S23/S12 主体代码（`e5828b1`，门禁全绿，未推）；补齐 S21「可搜索动作列表弹层」（`KeyMapPanel.tsx` 槽位搜索按钮 + portal 弹层 + Enter 绑首条 + 自定义动作入口，impeccable detect 零告警，门禁全绿）。S16 因本机缺 `~/myllm/herdr`、`~/myllm/t3code` 源码标 `blocked` 沉底。
- 2026-12-22 补记二：**S22 已落地**（`41efd0e`，本地未推）——设置态/运行态切换 + Esc 退出、槽位冲突纪律（占用/同宏/同快捷键红闪 900ms，前端预检 + `mapping::find_conflict` 落盘整份拒绝，新增回归测试）；混合协议下「直存动作自动迁移」无对象可迁，已在计划文档就地标注口径。S23 进行中：浮窗位置尺寸记忆 + 全局快捷键 Alt+Shift+P 唤起（口径对齐 llm-switch promptfloat 默认值）。
- 2026-12-22 补记三：**S23 已落地**（`bfc106d` + `ee3b200`，本地未推）——位置尺寸记忆、Alt+Shift+P 全局唤起（注册失败只 warn 不挡启动）、贴边圆钮（collapse/expand，`plausible()` 保记忆几何不被 44×44 污染）、`set_visible` 四态收口；「面板专用键位表」按本仓单表架构适配为运行期八键接管（计划文档已标注）。**S12 转 `blocked`（Q7）**：路1 已落地待真机复核，路2 需引 `cpal`（BlackHole 2ch 本机已装）、ATVV/mSBC 与 Q6 HID-only 口径冲突、路3 上游退役——等用户拍板再动依赖。队列同步清掉两条过期 skipped 行（S12/S16 旧「未拍板」记录已被 12-05 拍板取代）。**至此可自主推进的切片全部落地，剩余全是待拍板/缺料项：S16（缺 herdr/t3code 源码）、S12（Q7）、S3b（Q4）、S14/S15（Q5）、Q2（orca 指哪个）。按口径不推送，等拍板收口后统一提交推送。**
- 2026-12-22 用户拍板五条（Q2/Q4/Q5/Q7 全收口，详见 `docs/plans/待用户确认.md` 尾部）：①**完整对齐 llm-switch code**（Q7=C：引 `btleplug + tokio + cpal`，ATVV/mSBC/路2/电量一起落，S3b 复活）②S16 暂不管 t3 表 ③orca 不管（S11 维持 orca-agent 现状）④先做 macOS（S14/S15 无限期搁置）⑤**真机复核留到最后**统一做。据此队列重排：S24（BLE 地基）/S25（语音全量对齐）/S26（预置表缩范围：herdr+ghostty）。
- 2026-12-22 补记四：**S24 已落地**（`27c92bc`，v0.1.26，本地未推）——`remote/ble`（macOS btleplug + 非 macOS stub）：扫描白名单、连接读 DIS 型号、绑定落 `ble-bind.json`、电量 60s 轮询（>100 坏值弃、每台一把 GATT 锁、连着不再广播走 `retrieve_peripherals`）、`remote://ble` 事件；Info.plist 补 `NSBluetoothAlwaysUsageDescription`；设备页加电量/绑定行与扫描/连接/断开入口。Q4（电量）随之落地。**真机复核清单（拍板⑤，收尾统一做）**：S17 回注手感/连发/电源键、S23 焦点归还/圆钮外观、S12 路1 端到端、S24 扫描/绑定/电量读数、S25 语音三路（落地后补）。
- 2026-12-23 补记五（S25a 回写，此前漏记）：**S25a 已落地**（`e358fcd`+`f40d97b`，v0.1.26，本地未推）——`remote/atvv.rs` 纯协议层（caps/控制/ADPCM/帧拼装/平滑/增益/电平/完整性/重采样，11 测全绿；门禁 75 测全绿）+ 档案 `AtvvSpec`（小米两代，1 代松键不主动 MIC_CLOSE 的真机事实）+ gen1 广播名「小米语音遥控器」对齐；`f40d97b` 补 smooth 三点平滑（灌出口前压 ADPCM 台阶噪声，首尾沿用原值不引入边界毛刺，含公式核对单测）。**mSBC 不引**：源仓 6 档案全走 ATVV、`MsbcHid` 声明未用——按实对齐不背死代码。**S25b 待做**：BLE 侧通知订阅与 PCM 流、speech 设备音管道（run_piped 口径）、voice 路2 cpal→BlackHole、VoiceDock 出口/增益 UI。
- 2026-12-23 补记六（**遥控器模块迁移对比检查**，只读对照未改代码）：逐文件对照 `src-tauri/src/remote/` 与 `~/myllm/llm-switch-code/src-tauri/src/services/remote/`。结论——
  **鼠标模式（S13）是简化版**，与源仓 8 处差异（按手感影响排序）：①无按住连续移动——源 `spawn_mouse_mover` 按住 180ms 后 10px/帧起步、600ms 翻倍封顶，步长 `remote.mouseStep` 可配（1…100 默认 10）；本仓只在按下边沿注固定 24px（`mode.rs` STEP）②无多方向键/斜向（源 `mouse_dirs` 位掩码，可同时按两个方向）③无 10s 无操作自动回退导航模式（源看门狗）④切入鼠标模式无光标归位主屏中央（源 `mouse_center`）⑤无切模式大字 HUD（源 `modehud`）⑥OK 键：源**松键**左键点（带长按检测 `mouse_ok_long`），本仓按下即点⑦鼠标模式下音量键：源映射为滚轮 ±1，本仓放行走常规映射⑧源按档案持久化鼠标模式（`remote.mouseMode.<id>`），本仓进程级布尔（架构差异，S13 已注明，不算缺陷）。
  **顺带发现**：⑨本仓 `atvv.rs` 缺 `to_wav`——源 `voice.rs` 的 ATVV 路靠它转 WAV 送转写，S25b 接 PCM 流时要一并补⑩源有 `applist.rs`（已安装应用清单+图标+原生「浏览…」，命令 `remote_apps/remote_app_icon/remote_app_pick`），本仓无对应且任何切片未覆盖⑪源有 `ime.rs`（输入法枚举/切换，语音路2 用），S25b 做路2 时会需要。
  **核对无问题**：`atvv.rs` 协议层两侧函数集几乎一致（S25a 口径成立，仅缺 `to_wav`）；`msbc.rs`（源 6 档案未用）与 `platform.rs`（拍板④ macOS-only）属合理不迁；其余源文件在本仓均有对应实现（hid/profile/perms/powermap/voice/speech/macros/quickpanel/front/axfocus/ble 等）。
  **待用户拍板**：鼠标模式 ①–⑦ 是否对齐（建议新切片 S13b）；⑩⑪ 归 S25b 顺带或另起切片。
- 2026-12-23 用户拍板「全部都要对齐，ui界面也要对齐」→ 对比检查的差异全部入队：S13b（鼠标模式）/S27（App 绑定+聚焦策略）/S28（虚拟键盘+功能预设）/S29（遥控器设置卡），S25b 补 to_wav/ime 记进 S25 行。
- 2026-12-23 补记七：**S13b 已落地**（`2e97789`，v0.1.27，本地未推）——鼠标模式全量对齐源仓：按住连发（16ms 线程、180ms 起步 base、600ms 到 2×base 封顶；源仓代码无封顶到不了自己注释的 2 倍，按文档口径实现）、步长 `mouseStep` 1…100 可配落盘、方向位掩码斜向、10s 闲置自动回退、切入光标归位、切换大字 HUD（`modehud.html` 入口、鼠标穿透修活源仓吃点击的坑）、OK 松键点（长按触发过不点，源仓 `mouse_ok_long` 死闸修活）、音量→滚轮、读线程退出清瞬态账、模式/步长 `mouse.json` 跨重启记忆（单模式架构记全局一份）。设备页加步长字段。**真机复核清单加一条：S13b 按住连发手感/斜向/闲置回退/HUD/归位**（拍板⑤收尾统一做）。门禁全绿（83 测）+ impeccable 零告警 + HUD 无头实截核对。
- 2026-12-24 补记八：**S25b 已落地**（`f57cb6a`，v0.1.28，本地未推；顺手补打 v0.1.26/v0.1.27 两个漏 tag）——语音全量对齐收口：① speech 补 `run_piped`（16 kHz i16 mono 设备麦直灌识别器，尾包靠通道断开收尾、兜底静默窗 400ms）；② voice 三路出口：System（绑定带 ATVV 走设备麦，无 ATVV 回落 Mac 麦，绑定未连接报真因不静默回落）、Soundcard（cpal 灌虚拟声卡，环形缓冲 2s 丢旧、重采样、CoreAudio 建流挂死报准确出路）、Off；③ ATVV 会话：订阅失败重试一次、能力协商（拿不到 0B 用档案兜底）、MIC_OPEN/保活 5s/迟到窗 300ms/排空 750ms、1 代不主动 MIC_CLOSE、GATT 锁全程持有与探针互斥；④ 路2 配输入法时会话切输入法/收尾还原（Carbon TIS 主线程铁律），powermap 语音键路2+输入法→硬件 Fn（表在位就地重写；本仓读线程照常看原始报告，改写只挡系统不挡会话，两不冲突）；⑤ `ime.rs` Carbon TIS 枚举/切换 + 非 macOS 占位；⑥ VoiceDock 三出口 + 设备/输入法/增益 UI（增益按档案 gain_by_profile、1 代缺省 1000% 与后端同口径；remote_voice_get/set 回整份快照、设备枚举挪 blocking 线程防 CoreAudio 挂主线程）。**裁决记录**：路3 网关不引（上游退役且本仓无网关模块，`to_wav` 无消费方，与 mSBC 不引同口径）；会话实测指标 UI 不显（无消费面）。门禁全绿（88 测，+5：voice 旧档兼容/路由往返/增益按档案/语音键规则 + powermap 语音键去向）+ impeccable 零告警 + 无头 Chrome 两档实截核对（声卡块/设备/输入法/增益 350% 取自 gainByProfile 全对）。**真机复核清单加四条（拍板⑤收尾统一做）：S25b ATVV 开麦/尾字/波形、路2 声卡出声+输入法收流、语音键 Fn 改写、增益听感**。
- 2026-12-24 补记九：**S26 已落地**（`4c95d80`，v0.1.29，本地未推）——预置映射表两张：① `presets.rs` herdr 专用表（方向键移焦点 `pane.focus_direction`、单击/双击分屏 `pane.split` 右/下、菜单键查 `agent.list`；RPC 连不上保底快捷键抄 herdr-app `defaults/keys.macos.json`）+ ghostty 兜底表（方向键/回车/esc 按什么送什么）；② 预置表作前台应用基底（取代默认表），用户专属表 `tables/<bundle>.json` 仍盖其上（S5 机制不变）；③ 二级识别：终端前台（ghostty/Terminal/iTerm2）旁路探活 herdr（`agent.list`，代际+在飞标志防堆线程、不在主线程堵 800ms），探到才按 herdr 算；④ power/音量/语音不进预置表。**关键调研发现**：本机有活 herdr 0.9.5（homebrew + Herdr.app + `~/.config/herdr/herdr.sock`），活 socket 上验过 `agent.list`/`pane.split`/`pane.focus_direction`/`ping` 全部存在；`llm-switch-code/.refs` 快照是 preview 通道（terminal.*/machine.* 新 API）与活稳定通道不同——**以活 socket 为准**，S9 客户端口径成立，队列里「键位从 .refs 读」的指引相应修正为「从活 herdr + herdr-app 默认键表读」。门禁全绿（93 测，+5 预置表测试）。**顺手修正**：`tauri.conf.json`/`ui/package-lock.json` 版本自 S25 起停在 0.1.26 没跟同步（handoff 口径提醒明写三处同步但前两轮漏了），本次拉齐 0.1.29。**真机复核清单加三条（拍板⑤收尾统一做）：herdr 前台换表/分屏移焦点/菜单查 agent、ghostty 方向键穿透、终端里 herdr 在跑的二级识别**。
- 2026-12-24 补记十：**S27 已落地**（`63b6fb4`，v0.1.30，本地未推）——App 绑定：① `applist.rs`（mac+stub）扫常见目录读 Info.plist（进程内缓存+手动刷新+启动预热）、NSWorkspace 出图标 PNG、NSOpenPanel 原生浏览；② `appfocus.rs`（纯逻辑）聚焦策略三值（不聚焦/辅助功能/快捷键）+延迟，**落全局 `appfocus.json` 不按档案分仓**（本仓配置一律全局，与源仓口径差已注释）；③ `OpenApp` 动作加 `bundleId`（老表无此字段照常，serde 向后兼容有测试钉住）；打开成功后延迟补聚焦：领号→睡延迟→仍是最新号且目标仍在前台才动手（claim 闸门防从用户手里抢光标，Shortcut 注入/Ax 辅助功能两策略）；④ 五命令 remote_apps/remote_app_icon/remote_app_pick/remote_app_focus_get/set + 启动预热；⑤ UI：AppPicker「浏览…」按钮进 OpenApp 表单、AppFocusEditor 改动即存、ShortcutRec 与快捷键动作共用录制组件（impeccable 零告警）。门禁全绿（101 测，+8：applist 3 + appfocus 5）。**真机复核清单加一条（拍板⑤收尾统一做）：S27 浏览选 App/打开后聚焦（Ax 与快捷键）/连开两个 App 旧聚焦作废**。
- 2026-12-24 补记十一：**S28a 已落地**（`b6f57be`，v0.1.31，本地未推）——虚拟键盘上半：① `VirtualKeyboard.tsx` 104 全配列 96 子列网格受控组件（源仓同口径移植；本仓 macOS 先行：底部修饰行无 fn 键、Space 加宽填满不留死键）+ `useVirtualKeyboard.ts` 状态机（本仓动作无 hold/fn 位——修饰键两态切换，不做源仓的按住三态，口径差已注释）；② `fnPresets.ts`/`FnChips.tsx` macOS 五类系统功能预设（窗口/媒体/应用/系统/缩放，键码抄源仓 + Apple 官方文档），芯片点一下直填槽位；③ `ShortcutEditor.tsx` 真键录制与虚拟键盘/Fn 预设双路并进同一槽位表单，宏编辑快捷键步骤经 ActionEditor 一并接入；④ 后端 `inject_key` 媒体特判：kVK 72/73/74 走 systemDefined 通道（与 SystemKey 同路，CGEvent 直发不可靠），`shortcut.ts` 补媒体键物理码（展示与录制受益）。**裁决记录**：源仓「独立打字面板」只有注释无实现——拆给 S28b（需设计不抢焦点窗口 + 遥控器八键导航分流）。两档主题无头实截核对网格/选中态/落盘钮（临时预览 main.tsx 已撤）+ impeccable 零告警。**真机复核清单加一条（拍板⑤收尾统一做）：S28a 音量/静音芯片真出声、物理键盘录媒体键**。
- 2026-12-24 补记十二：**S29 已落地**（`cddc458`，v0.1.32，本地未推）——遥控器设置：① `remote/hotkeys.rs`：`hotkeys.json` 三键 accelerator（面板 Alt+Shift+P / 鼠标 Alt+Shift+M / 语音 Alt+Shift+V）+ autohideSec（0…300，默认 10）；注册半套失败原路解掉；占用回退旧键原位装回 + 文件还原（源仓同口径）。② **第三键裁决**：源仓第三键是「注入目标组合框」——本仓无该功能，换语音按住说话（`VoiceChannel` 现成 press/release：Pressed 开麦、Released 收尾；tauri 全局快捷键有 Released 态，hold 语义成立）。③ quickpanel `show` 挂自动隐藏看门狗（代际号防旧定时器藏掉刚重显的面板）。④ lib.rs setup 改读 hotkeys.json 注册三键（替换 S23 硬编码 Alt+Shift+P）；新增 `remote_hotkeys_get/set` 命令；设置页新增「遥控器设置」卡片。**裁决记录**：与 S28b 换序（S28b 需不抢焦点窗口设计且无源码参照；CGEvent 跟焦点窗走，S23 面板显窗即抢焦点——设计片留后续）。impeccable 零告警 + 实截核对卡片。**真机复核清单加一条（拍板⑤收尾统一做）：S29 三键真触发（含语音按住说话）、占用回退、自动隐藏真藏**。
- 2026-12-24 补记十三：**S28b 已落地**（`33224be`，v0.1.33，本地未推）——打字模式按拍板 B 复用快速面板浮窗：进入时把焦点交还唤起前 App（`front::FrontApp` 加 pid 判自己），八键改走事件路由（hid 分流 up/down/left/right/ok，Back/Menu 退出），OK 注入高亮键、每次注入前按 pid 重新激活目标（防本地点击抢回焦点，objc2-app-kit 加 libc 特性）；hotkeys 第四键 typing（默认 Alt+Shift+K）进入；VirtualKeyboard 加 cursor 导航环 + 导出布局；修饰键先按先挂住、单字符走 IME 上屏、带 ctrl/alt/cmd 走键码+修饰位。**收口**：队列零 pending、计划覆盖审计无漏折项、统一推撞凭证墙待用户。**真机复核清单加一条（拍板⑤收尾统一做）：S28b 八键导航/OK 落字/修饰挂住/退出收焦/本地点击不抢焦**。
- 2026-12-24 补记十四：**S30 已落地**（`4e46364`，v0.1.34，已推）——对账台账漏折项清零：① 注入方式 insert/replace（prompt.json，replace 先 ⌘A 全选再注）；② 提示词最近历史（去重前移截 10，prompts 页签运行期回显）；③ **顺带修真实缺陷**：面板文字注入原先在面板持焦时注（注进面板自己），改源仓口径：记历史→收窗→交还焦点目标→等回前台（800ms）→注入；目标缓存移进 show()。**对账台账销账**：源仓遥控器模块现在只剩「有拍板的不迁」（msbc/路3/orca表/Win-Linux/面板键位表等价/独立打字面板无实现）与结构差异项，无漏折项——用户删 llm-switch 遥控器代码无信息损失（git 历史兼可回滚）。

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

- **S3a 断线自动重连加固**：`remote/hid.rs` 的已打开路径表从 `HashSet` 换成 `HashMap<路径, 接管代数>`。
  设备消失时 `read_timeout` 可能永远返回 `Ok(0)` 而不是报错，读线程就此变僵尸、路径永远占位、页面还停在 `connected`。
  现在死亡判定交给扫描节拍：每轮把 `device_list` 实际列出的路径与已打开表交叉核对，消失的剔除
  （纯函数 `prune_stale`，带单测）；读线程在 50ms 空读节拍发现路径被剔除就自己退出释放句柄，
  退出时**只摘自己那一代**，避免老读线程把新读线程踢下线。首次接管与重连在日志里分开
  （`已接管设备` / `已重新接管设备`）。

- **S9 herdr 深灶**（计划第一条小灶）：`remote/herdr.rs` = herdr 自己的 socket API 客户端
  （本地 Unix socket + 换行分隔 JSON，路径 `HERDR_SOCKET_PATH` > `HERDR_SESSION` 会话 socket >
  `~/.config/herdr/herdr.sock`）。新动作类型 `{"kind":"herdr","method":"pane.split","params":{...},"fallback":{...}}`：
  `params` 原样透传，`fallback` 复用现有动作，**口子连不上就回落保底**（计划的统一回落规则）。
  四个需求全靠 herdr 现成方法覆盖：`pane.split` 切分屏、`pane.focus_direction` 移焦点、
  `agent.prompt` 送提示词（target 可以是 pane id 或 agent 名）、`agent.list` 查谁卡住（卡住的点名进日志）。
  `pane_id` 省略时 herdr 自己用「当前聚焦 pane」，遥控器在 herdr 外面按正好。
  协议逐条核对自 `~/myllm/herdr/`，笔记 `docs/plans/2026-12-04-herdr-深灶调研笔记.md`。

- **S10 t3 code 深灶**：`remote/cli.rs` = 外部命令底座（`find_binary` 探 PATH + `~/.local/bin`、
  `/usr/local/bin`、`/opt/homebrew/bin`；`run` 有界等待、非零退出把 stderr 摘要带出来）。
  新动作 `{"kind":"t3","args":["thread","send","<id>","继续"],"fallback":{...}}`：`args` 原样透传不过 shell。
  回落规则从 S9 的 `run_herdr` 里抽成了 `actions::with_fallback`，两家小灶共用。
  真机验过：Finder 级 PATH（`/usr/bin:/bin:/usr/sbin:/sbin`）下仍找到 `~/.local/bin/t3` 并跑通 `--version`。

- **S11 orca 深灶**：`remote/orca.rs` = orca-agent 守护模式的 ACP v1 客户端
  （Unix socket 上的换行分隔 JSON-RPC 2.0，默认 `~/.orca/acp/daemon.sock`，`ORCA_HOME` 可改）。
  新动作 `{"kind":"orca","method":"session/prompt","params":{...},"fallback":{...}}`：
  `session/list` 列会话（结果逐条点名进日志）、`session/prompt` 发话、`session/cancel` 取消
  （ACP 里是通知，不等回应）、`session/load` 续会话。先 `initialize` 握手，再发真方法，
  中间夹的 `session/update` 通知按 `id` 跳过。
  **注意同名坑**：本机 PATH 上的 `orca` 是另一个产品（1.4.287），本条路不调可执行文件、不受影响，
  但「计划里的 orca 到底指哪个」已记进 `docs/plans/待用户确认.md` 的 Q2。

- **S13 键鼠切换**：`remote/mode.rs`（进程级布尔 + 说明为什么不走手势判定）+ 新动作
  `{"kind":"pointerMode","to":"toggle"|"mouse"|"nav"}`。鼠标模式下方向键在**按下边沿**直接推指针
  （一次 24px，不等 300ms 双击窗）、确认键当左键点一下；导航模式下本模块什么都不改。
  分流点在 `hid.rs` 读线程的按下/释放两处，被模式接管的键不进手势判定。
  真机验了 `mouse_move_rel` 注入通路（挪 0 像素的自检 `--ignored`）。

- **S5b 专属表的编辑入口**（S5 的配套）：S5 落地后专属表只能手改文件，普通用户根本用不上换表。
  命令 `remote_mapping` / `remote_mapping_save` 加了可选 `bundle` 参数（**不另开一对平行命令**），
  `mapping.rs` 的读写收成按路径的一份实现（`read_at` / `save_at`，默认表与专属表共用）；
  专属表落盘后走 `RemoteState::reload_front()` 重算生效表（走 `set_map` 会把默认表冲掉）。
  页面在编辑器上方加了「默认表 / <前台> 专属表」切换，**有未保存改动时拦住切表**（切表会重读文件，
  不拦就是吞用户的编辑）。底部两行分开：正在编辑的表（已存在/尚未创建 + 路径）与生效中的表（前台 + 文件名）。
  实截核对：临时给 `main.tsx` 挂 invoke mock + 无头 Chrome，按窗口 `minWidth: 720` 那一档看过，无溢出无重叠。
  边界补一刀（0.1.14）：编辑中的专属表以 `table` 为准，前台一换不会把分段控件的标签换成新 App
  （否则编辑器里那张表就没名字了），底部「生效中」那行始终说真话。

- **S6b `focusInput` 动作**（S6 欠账③）：`remote/axfocus.rs` 手写 Accessibility 绑定
  （AX 是 ApplicationServices 的 C 函数 + 不透明指针，objc2 没有它；`core-foundation` 只给容器）。
  找法两条路：前台 App 自己报的 `AXFocusedUIElement` 已经是输入区就直接确认（零遍历，多数 App 走这条），
  否则从 App 元素广度优先找第一个文本输入角色（`AXTextField/AXTextArea/AXComboBox/AXSearchField`）。
  AX 调用是**跨进程同步往返**，所以三条硬预算封了顶：250 节点 / 6 层 / 单元素消息超时 0.2s。
  两个必踩的坑写进了注释：`then_some(El(out))` 条件为假时也会先造 El → `CFRelease(NULL)` 直接 abort，
  必须惰性 `then`；数组借出的元素要各自 `CFRetain` 才敢带出作用域。
  新动作 `{"kind":"focusInput"}`，找不到输入框就报错、不猜目标。非 macOS 如实报错。

- **S5 前台换表**（计划必做 2）：`remote/front.rs` = 前台 App 监听。走 `NSWorkspace` 的
  `NSWorkspaceDidActivateApplicationNotification`（objc2 + `RcBlock`，观察者 `mem::forget` 常驻，
  观察者一丢通知就静默停掉），系统切前台时同步回调，**不轮询**。新依赖 `objc2` / `objc2-foundation` /
  `objc2-app-kit` / `block2`（本就在依赖树里，编译只多 15s）。
  换表规则在 `remote/hid.rs::apply_front`：**默认表打底 + 专属表按键整体覆盖**
  （`tables/<bundle-id>.json`，bundle id 进文件名前过 `sanitize`，专属表读坏了回默认表并 error 说破），
  所以专属表通常只有几行。页面新增 `remote_front` 命令 + `remote://front` 事件，映射表区底部显示
  「前台 · XX · 默认表/专属表生效」。非 macOS 侧 `frontmost()` 如实回 `None`，不装成功。
  **口径按 Q1 推荐的 A 路**：只认前台 App 的 bundle id；终端里跑 orca/t3/herdr 的二级识别等 Q1 拍板再补。

- **S7 授权体检**：`remote/perms.rs`（辅助功能 `AXIsProcessTrusted` + 输入监控 `IOHIDCheckAccess`，
  各带「缺了会怎样」）+ 命令 `remote_perms` / `remote_perm_open`；启动缺项直接 warn 到日志。
- **S6 手势→动作链路**：读线程读超时节拍驱动 `GestureTracker`，命中槽走 `actions::exec`。

- **S8 设置界面骨架**：`ui/src/App.tsx` + `ui/src/styles.css`（语义色跟系统明暗，滚动条/选区/焦点环都从调色板取）。
  新命令 `remote_mapping` / `remote_mapping_save`；映射表存进 `RemoteState`（`RemoteState::startup()` 读文件），
  页面保存后热加载，**不必重连遥控器**。截图核对法：临时给 `main.tsx` 挂一份 `__TAURI_INTERNALS__.invoke` mock，
  `npx vite` + 无头 Chrome `--screenshot`（vite 只监听 localhost 的 IPv6，Chrome 要用 `localhost` 不能用 `127.0.0.1`），看完撤 mock。

- **过程发现的文档/日志缺陷（0.1.19）**：`hid.rs` 模块文档写着共享模式下电源键直通系统
  「要在日志里说清楚」，代码里却一行都没有——电源键（usage `0x66`）不管绑没绑槽都会直接睡掉机器，
  全程零说明；现在按下边沿会 warn 一句。同一段文档称「不抢独占是因为注入层（S4）还没落地」，
  而 S4 早在 0.1.2 就落地了，真正的卡点是 **Q6 待用户拍板**，口径已照实改写（绑槽键双份的事实也写进文档）。

- **S8c 设置界面重做（v0.1.22）**：深浅主题 + 四个页签（按键映射 / 预存方案 / 键时序 / 设备与授权），
  把 llm-switch 遥控器页的定制深度搬过来，只接后端真有的能力。
  - **主题**：偏好（跟随系统 / 浅色 / 深色）存 `localStorage`，`styles.css` 的暗色档改挂 `:root[data-theme="dark"]`，
    `index.html` 内联脚本在首帧前写好 `data-theme`（否则深色档先白一下）。
  - **逐键三槽表单编辑**（补 S6 欠账②）：`ui/src/KeyMapPanel.tsx` 画遥控器本体 + 左右键卡（每键三槽），
    实时按键点亮对应的键；`KeyEdge.button` 从中文 label 改成稳定 id，新增 `remote_keys` 命令按档案给键表
    （`keys.rs::id()` 手写的，配了单测断言它与 serde 名一致）。
  - **动作编辑器** `ui/src/ActionEditor.tsx`：9 种动作全覆盖，深灶带 params JSON + 保底动作递归位；
    快捷键走录制（`shortcut.ts` 自带 kVK 表与 ⌃⌥⇧⌘ 位图，与 `inject::mods` 同源）。
  - 表单与 JSON 两个视图共用一份草稿（`action.ts` 的 `parseMap`/`serializeMap`，写回时清掉空槽空键）。
  - **预存方案**：`schemes/<name>.json` 整表快照，新命令 `remote_schemes` / `_save` / `_load` / `_delete`
    （复用 `mapping::read_at`/`save_at`，方案名过 `scheme_slug` 挡路径穿越，中文名单独放行）。
  - **键时序**：双击窗 / 长按阈值从编译期常量改成运行值（`AtomicU64` + `timing.json` 落盘 + 启动 `load_timing`），
    页面滑杆只给 120–800 / 300–1500ms；实时按键流带相邻间隔，用来标定窗口。
  - **键鼠模式**：`RemoteStatus` 加 `pointer` 字段 + `remote_pointer_mode` 命令（S13 第一次有界面入口）。
  - **没做**（后端没有对应能力，界面不造假状态）：语音坞/转写（S12 等 Q3）、电量（S3b 等 Q4）、
    宏与动作序列、快速面板（都是计划里的再做项）。
  - 核对法：临时给 `main.tsx` 挂 invoke mock + 无头 Chrome，四个页签 × 明暗 × 760/1180 宽都截过，无溢出无重叠。
  - **v0.1.22 已 CI 复核（run 47268382521）**：三条腿（macOS ARM / Intel / 同步 Gitee）全绿，
    Release 出包 `remote-wand_0.1.22_aarch64.dmg`（3.53 MB）+ `_x64.dmg`（3.62 MB）+ 两份 SHA256SUMS。
    推送后约 15 分钟排上队，别以为没触发。

## 待用户拍板

`docs/plans/待用户确认.md` **Q1**：orca / t3 / herdr 的 TUI 形态跑在终端里，前台 bundle id 是终端的，
「前台是 orca」认不出来。**换表机制已按推荐的 A 路落地（S5 / 0.1.11）**，还差的是 B 级识别
（终端标签页里跑的是哪家）与四张预置表的具体键位——那要 Q1 拍板口径，不猜。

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

S3 已拆成 S3a（done，0.1.6）/ S3b（电量，pending）。
三家深灶（S9 herdr socket / S10 t3 命令行 / S11 orca ACP socket）全部落地，S6 欠账里的 `focusInput` 也补上了，
`Action` 现有 9 种动作（`shortcut/text/openApp/runCommand/focusInput/herdr/t3/orca/pointerMode`）。
**队列里 5 条 blocked 全部卡在需要用户拍板的口径上**（`docs/plans/待用户确认.md`）——
Q1 前台身份的 B 级识别与预置表键位（S5 机制已落地）、Q2 计划里的 orca 指哪个产品（S11 已按 orca-agent 落地，可能要补 CLI 路）、
Q3 语音触发口径（S12，推荐长按 Mic = 注入「按住 Fn」，要先给 `inject` 加按下/松开分离、给映射加按住/松开时机）、
Q4 电量要不要新引 BLE 中心依赖（S3b）、Q5 Windows/Linux 注入要不要盲写 + 跨编译门禁（S14/S15）。
拍板后把队列行改回 pending 插回原优先级位即可。
**本轮结论：队列里已无可自主推进的片**（S5 / S5b / S6b 已落地，剩下全等拍板）→ 交回 myplan 向用户发起新一轮需求问答。
新冒出一条 **Q6：绑了槽的键要不要吞掉原生按键**——共享打开（`open_shared` 里 `set_open_exclusive(false)`）
导致绑槽的键「原生事件 + 动作」双份，S13 鼠标模式同样中招。它**卡住计划必做 2 的四张预置表**
（预置表一上就到处双份），已立成队列 S16 blocked。推荐 A：独占接管 + 未绑键回注（注入层已带 `EVENT_MARKER` 指纹），
兜底是「辅助功能没授权就不抢独占」。
另外按 AGENTS.md 待定项建了 `docs/UI-ALIGNMENT.md`（UI 法条，只写代码里已有的口径）。
Q6 已补**旧仓核实口径**：`llm-switch-code/.../remote/hid.rs::open_device` 就是**独占优先 + 共享回退**，
且独占必须先过输入监控权限门（否则 seize 成功 = 死设备）；选 A 还得一起带上四条：
未绑键回注原生等价事件（要键→kVK 表）、独占下没有系统自动重复要自己驱动（旧仓 `RepeatGate`）、
鼠标类档案永不独占、独占与共享都打不开要说破「被 Karabiner/SayAll 占用」。
**A 是旧仓在跑的主路，不是新发明**，但这一片比之前任何一片都大且手感要真机复核。

**修了一个真锁序缺陷（0.1.15）**：`hid.rs::fire` 原来握着映射表锁跑 `actions::exec`，
而深灶动作最慢要等 5s（t3 有界等待）——前台切换回调在主线程里 `apply_front` 要拿同一把锁，
存表也要拿，注入又是投主线程执行的，主线程一卡整个通道跟着停。改成只把动作 clone 出来、锁当场还。
顺手扫了其余 `.lock()`：都是短临界区，没有第二处。

**真机自检首次成批跑通（0.1.16 前，遥控器在线）**：`cargo test --lib -- --ignored` 9 条里过 8 条——
`claims_the_paired_remote`（S2 认领）、`live_device_survives_prune_across_refresh`（S3a 不误杀在跑的读线程）、
`injected_key_reaches_the_session`（S4 CGEvent 注入进会话）、`relative_mouse_move_is_accepted`（S13）、
`real_t3_answers_within_the_timeout`（S10 找得到 t3）、`reads_the_frontmost_app` + `reads_a_real_element_tree`（S5/AX）。
唯一红的是 `hands_focus_to_the_frontmost_input`：锁屏没有可交互前台，`AXFocusedApplication` 取不到，
属环境不是缺陷（顺手把那条报错改成说破「锁屏/没有可交互前台，或辅助功能未授权」两种可能）。
**S5 换表也做了端到端**：临时放一份 `tables/com.apple.loginwindow.json`（前台正是 loginwindow），
起 app 后日志按顺序出「已加载映射表 keys=1 → 已加载前台专属表 keys=1 → 换表 table=.../tables/....json keys=2」，
撤掉临时表后回到默认表。app 冒烟跑（`target/debug/remote-wand`，14s）零 panic 零 error。
S3b 电量：旧仓走 BLE GATT 读电池服务 0x2A19（tokio + 中心栈），macOS 的 HID 侧读不到这只遥控器的电量
（`ioreg -c IOHIDDevice -r` 里没有任何 battery 键），要新引 BLE 中心依赖（btleplug + tokio），开工前先确认口径。

t3 深灶验到的是「命令找得到、参数透传、超时与非零退出如实上报、回落生效」；
本机没跑着 t3 server（`t3 status` 里 `service.installed=false`），**线程真的动起来那段没验**。
orca 深灶**没有守护进程可连**：`~/.orca/acp/daemon.sock` 不存在，且本机 PATH 上的 `orca` 是同名另一个产品。
客户端用 std `UnixListener` 假守护验过：握手先行、跳过 `session/update` 通知、JSON-RPC 错误码进错误、
`session/cancel` 不等回应、连不上说清「不在线」。协议形状核对自 orca-agent 文档 +
`agent-client-protocol-schema` 1.10 源码（方法名与 params 都取自源码常量与结构体）。

herdr 深灶**没能对真 herdr 发过一次请求**：本机没装 `herdr` CLI、没有 `~/.config/herdr`（没跑着的 server），
`/Applications/Herdr.app` 是桌面启动器、不认 `api` 子命令。协议形状全部来自 herdr 自己的文档与源码，
客户端用 std `UnixListener` 假服务端做了往返测试（请求行格式、result/error 两条路、连不上）。
复核法写在调研笔记第 4 节。

断线重连**没能物理复核**（要拔电池或关蓝牙；关蓝牙会把用户的键鼠一起断，没敢动）。
代偿验证：真机跑 46s（约 9 个扫描节拍）一次接管、零误判掉线；`--ignored` 新增
`live_device_survives_prune_across_refresh`（refresh 前后路径必须稳定，否则 prune 会误杀在跑的读线程）。

欠账两笔：① 独占模式 + 事件抑制账本（现在一直共享打开，绑了槽的键会「原生 + 动作」双份）；
② 映射表 UI 只做了 JSON 编辑器，逐键三槽的表单式编辑没做。

`focusInput` 的端到端**没能真机验**：这台机器**屏幕是锁的**（前台是 `loginwindow`，
`AXFocusedApplication` 回 kAXErrorCannotComplete -25204，新起的 TextEdit 连窗口都没有、AppleScript 直接挂住）。
代偿验证（`--ignored`）：`reads_a_real_element_tree` 读到 `AXSystemWide` 角色、对前台元素树按预算遍历不超数；
探针期间还确认了 `AXUIElementCreateApplication(pid)` 能读到真 App（角色 `AXApplication`、标题「文本编辑」、
菜单栏子树按预算数到 250 个节点）——FFI、CFString 读取、`CFRetain` 生命周期、BFS 预算都是真跑过的。
**要人解锁屏幕、前台换成有输入框的 App 再跑一次** `cargo test --lib -- --ignored`。

**跨平台前置修了两处真潜伏缺陷（0.1.17）**：`inject/mod.rs` 的 `pub mod macos;` 没上 cfg 门
（`core-graphics`/`enigo` 只在 macOS 依赖里，非 macOS 目标必编译失败），`axfocus.rs` 的 macOS 内部实现
（FFI、`El`、BFS 全套）也裸在门外——非 macOS 上要么链接失败要么 `dead_code` 撞 `-D warnings`。
门上都之后，非 macOS 的注入回退「该平台注入尚未落地」才第一次是可达代码。
**跨编译实测**：`cargo check --target x86_64-pc-windows-msvc` 挂 hidapi 的 build.rs（缺 Windows SDK 头），
`x86_64-unknown-linux-gnu` 挂 tauri 的 GTK 栈（缺系统库）——本机搭不起跨编译门禁，细节见 Q5。
还欠一条：`mapping::dir()` 写死 `~/Library/Application Support`，跨平台要按平台走 APPDATA / XDG。

**发布流水线一直是坏的（0.1.18 修）**：GitHub 上**一个 Release 都没有**，`release.yml` 从第一个 tag 起
每个 tag 都在「构建安装包」这步红。本地复现出两个根因：
① `beforeBuildCommand: "npm run build"` 的工作目录被 CLI 解析到**仓库根**（那里没有 package.json）→ npm ENOENT；
   现在写成 `{ "script": "npm run build", "cwd": "../ui" }`（`beforeDevCommand` 同改）。
② `bundle.active` 是 `false`，就算钩子修好也出不了包，而 workflow 的「收集产物」明确拒绝空产物。
   现在 `active: true`，本地 `tauri build` 实测出 `remote-wand.app`（12.96 MiB）+
   `remote-wand_0.1.17_aarch64.dmg`（3.45 MiB）。
还有一处只能用户处理：`sync-gitee` 作业缺仓库 secret `GITEE_TOKEN` 会 exit 2（设计如此，不重试），
所以整条 run 仍会红——GitHub Release 有包，Gitee 那边要用户去加 secret。
**v0.1.18 已 CI 复核**：GitHub Release 首次建出来，带 `remote-wand_0.1.18_aarch64.dmg`（3.44 MiB）
+ `remote-wand_0.1.18_x64.dmg`（3.52 MiB）+ 两份 SHA256SUMS；macOS 两条腿（ARM/Intel）都绿。
Windows 与 Linux 两条腿仍红在 `tauri build`（这两平台本就未落地，见 Q5），
`同步 Gitee Release` 缺 secret 红。GitHub API 匿名可读运行状态，但**读不到日志正文**（要登录），
所以 Win/Linux 那两条的具体报错得用户登录了再看。

**v0.1.19 之后：队列 14 done / 5 blocked，连续多轮无可自主推进的片**，已交回 myplan。
待拍板按影响排序：**Q6**（独占接管，卡住高优先级的四张预置表）> **Q3**（语音触发）> **Q1**（预置表键位口径）
> **Q4**（电量依赖）> **Q2**（orca 指哪个）> **Q5**（Win/Linux，低优先级）。
另有两件只有用户能推：给仓库加 `GITEE_TOKEN` secret（Gitee Release 同步）、`gh` 登录（读 Win/Linux 的 CI 日志正文）。

**用户指示「跳过」待拍板五条（0.1.20）**：S16 四张预置表 / S12 语音 / S3b 电量 / S14 Windows 注入 /
S15 Linux 注入 全部改 `skipped`，理由与复活方式记在队列备注与 `docs/plans/切片跳过台账.md`
（都不是做砸，是等 Q3~Q6 拍板；拍板后改回 pending 插回原位）。
**跳过的直接后果已修**：`release.yml` 矩阵还挂着 Windows / Linux 两条腿，注入层没落地就是
每个 tag 必红一次的假失败——矩阵已只留 macOS（ARM + Intel 交叉编译），Linux 依赖步骤随之删掉。
`同步 Gitee Release` 此前缺 secret 就 exit 2 把整条 run 弄红；可选集成没配应当是「跳过」不是红，
所以加了 `gitee-token-present` 探测作业把 secret 有无导成 output 再 gate（job 级 `if` 读不到
`secrets` 的内容，只能这么绕），探测表达式本地验过（空→no、有值→yes）。
**v0.1.20 已 CI 复核（run 47242306490）**：GitHub Actions 只是排队排了会儿（推送后十几分钟才排上，
别以为没触发），跑完是——两条 macOS 腿**都绿**，Release 出包 `remote-wand_0.1.20_aarch64.dmg`（3.61 MB）
+ `_x64.dmg`（3.70 MB）+ 两份 SHA256SUMS；新加的「探测 Gitee 凭证」作业也绿。整条 run 仍红，
**唯一红点只剩「同步 Gitee Release」**，也就是红现在都是真失败，不再是已知未落地平台的噪音。

**Gitee 同步那条腿的真相（v0.1.21 定案）**：v0.1.20 复核时两条 macOS 腿绿、Release 出包，
唯一红点还是它。它的 **annotation 匿名可读**（`GET /repos/{o}/{r}/check-runs/{job_id}/annotations`），
里面明写「缺仓库 secret `GITEE_TOKEN`」——所以 secret 真没配，我上一版为它加的跨 job 探测门
（`needs.gitee-token-present.outputs.present`）**没按预期放行**，本机既读不到日志正文、
也验证不了表达式语义，留着就是段猜出来的机制，撤了。
改成能验证的简单做法：缺 token 就在作业内 `::warning::` 说破并 `exit 0`——配置没到位是状态不是失败，
红留给真失败（rc=1/2 照旧红）。**v0.1.21 整条 release 首次全绿**（run 47251826985：
macOS ARM + Intel + 同步 Gitee 三条腿都 success），产物 `remote-wand_0.1.21_aarch64.dmg`（3.61 MB）
+ `_x64.dmg`（3.70 MB）+ 两份 SHA256SUMS，那条 warning annotation 也在。

**可复用的招**：GitHub Actions 的**日志正文**匿名读不到（要登录），但 **annotations 匿名可读**。
所以关键诊断别只 `echo`，要走 `echo "::error::…"` / `"::warning::…"`，它同时成为 annotation，
代理不登录也能查到原因。本仓的 Gitee 守卫已照此改。

## 口径提醒

- `docs/` 只留本地、不入库；队列唯一真相是 `docs/plans/队列.md`。
- 版本号三处同步：`src-tauri/tauri.conf.json` + `src-tauri/Cargo.toml` + `ui/package.json`（另 `Cargo.lock`、`ui/package-lock.json` 根版本）。
- **发布 tag 要单独推**：`git push <remote> main --follow-tags` **不推轻量 tag**（`--follow-tags` 只管附注 tag），
  之前 v0.1.6~v0.1.10 就是这么漏在双仓外的，本轮已补推。收尾一律 `git push <remote> --tags` 再 `git ls-remote --tags` 复核。
