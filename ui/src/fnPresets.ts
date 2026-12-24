// 系统功能预设（S28）：macOS 集（拍板④ macOS 先行；源仓的 Win/Linux 集等跨平台
// 落地再接，出处 llm-switch-code ui/src/pages/remote/fnPresets.ts 与 FnPicker.tsx）。
//
// 键码为 kVK（与后端注入同一口径）；组合键调研自 Apple 官方文档
// （support.apple.com/102650，Mac 键盘快捷键）。媒体键 72/73/74 由后端
// `inject_key` 媒体特判走 systemDefined 通道（与 SystemKey 同一条路）。
export interface FnPreset {
  name: string;
  key: number;
  mods: number;
}

export interface FnCategory {
  name: string;
  items: FnPreset[];
}

const p = (name: string, mods: number, key: number): FnPreset => ({ name, mods, key });

export const FN_CATEGORIES: FnCategory[] = [
  {
    name: "窗口",
    items: [
      p("调度中心", 1, 126),
      p("应用窗口", 1, 125),
      p("上一个桌面", 1, 123),
      p("下一个桌面", 1, 124),
      p("显示桌面", 0, 103),
      p("最小化", 8, 46),
      p("最小化全部", 12, 46),
      p("关闭窗口", 8, 13),
      p("全屏", 9, 3),
    ],
  },
  {
    name: "媒体",
    items: [p("音量加", 0, 72), p("音量减", 0, 73), p("静音", 0, 74)],
  },
  {
    name: "应用",
    items: [
      p("隐藏 App", 8, 4),
      p("隐藏其他", 12, 4),
      p("退出 App", 8, 12),
      p("强制退出", 12, 53),
    ],
  },
  {
    name: "系统",
    items: [
      p("聚焦搜索", 8, 49),
      p("表情符号", 9, 49),
      p("切换输入法", 1, 49),
      p("锁定屏幕", 9, 12),
      p("截图工具栏", 10, 23),
      p("整屏截图", 10, 20),
      p("清倒废纸篓", 10, 51),
      p("显隐隐藏文件", 10, 47),
    ],
  },
  {
    name: "缩放",
    items: [
      // macOS 辅助功能「缩放」原生快捷键（系统设置启用「使用键盘快捷键缩放」后生效）。
      p("放大", 12, 24),
      p("缩小", 12, 27),
      p("缩放开关", 12, 28),
    ],
  },
];