// App 聚焦策略（S27）：形状与后端 `remote::appfocus` 一一对应（serde camelCase）。
export type FocusStrategy =
  | { type: "none" }
  | { type: "ax" }
  | { type: "shortcut"; key: number; mods: number };

export interface AppFocusProfile {
  bundleId: string;
  strategy: FocusStrategy;
  delayMs: number;
}

/** 延迟上限（与后端 `MAX_DELAY_MS` 同源）：超了后端按上限截。 */
export const MAX_DELAY_MS = 5000;
/** 缺省延迟：给 App 一点时间把窗口和光标状态弄好，再抢焦点。 */
export const DEFAULT_DELAY_MS = 600;

/** 已安装应用清单的一行 / 选择器回值（后端 AppEntry 是 snake_case）。 */
export interface AppEntry {
  name: string;
  bundle_id: string;
  path: string;
}