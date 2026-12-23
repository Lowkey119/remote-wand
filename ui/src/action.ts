// 槽位动作：形状与后端 `remote::actions::Action` 一一对应（serde tagged union，`kind` 判别，
// camelCase，`deny_unknown_fields`）——多写一个字段后端就直接报错，所以这里只造合法形状。
import { fmtShortcut } from "./shortcut";

export type Action =
  | { kind: "shortcut"; key: number; mods: number }
  | { kind: "text"; text: string }
  | { kind: "openApp"; name: string; bundleId?: string }
  | { kind: "runCommand"; command: string }
  | { kind: "focusInput" }
  | { kind: "herdr"; method: string; params?: unknown; fallback?: Action }
  | { kind: "t3"; args: string[]; fallback?: Action }
  | { kind: "orca"; method: string; params?: unknown; fallback?: Action }
  | { kind: "pointerMode"; to: string }
  /** 动作库引用（S21）：只存 id，步骤住宏库，改一次所有绑点同步生效。 */
  | { kind: "macro"; id: string }
  /** 快速面板显隐（S23）：`to` 取 show / hide / toggle。 */
  | { kind: "quickPanel"; to: string };

export type ActionKind = Action["kind"];
export type DeepKind = "herdr" | "t3" | "orca";

/** 动作类型清单（顺序即常用度）。 */
export const KINDS: { id: ActionKind; label: string }[] = [
  { id: "shortcut", label: "快捷键" },
  { id: "text", label: "注入文本" },
  { id: "openApp", label: "打开应用" },
  { id: "runCommand", label: "运行命令" },
  { id: "focusInput", label: "聚焦输入框" },
  { id: "herdr", label: "herdr 小灶" },
  { id: "t3", label: "t3 小灶" },
  { id: "orca", label: "orca 小灶" },
  { id: "pointerMode", label: "键鼠模式" },
  { id: "macro", label: "动作库" },
  { id: "quickPanel", label: "快速面板" },
];

/** 深灶方法清单（取自各上游协议，页面只给选得出来的那些）。 */
export const DEEP_METHODS: Record<"herdr" | "orca", { id: string; label: string }[]> = {
  herdr: [
    { id: "pane.split", label: "切分屏" },
    { id: "pane.focus_direction", label: "移焦点" },
    { id: "agent.prompt", label: "送提示词" },
    { id: "agent.list", label: "查谁卡住" },
  ],
  orca: [
    { id: "session/list", label: "列会话" },
    { id: "session/prompt", label: "发话" },
    { id: "session/cancel", label: "取消" },
    { id: "session/load", label: "续会话" },
  ],
};

export const isDeep = (k: ActionKind): k is DeepKind => k === "herdr" || k === "t3" || k === "orca";

/** 深灶动作都带回落位（TS 收窄用）。 */
export type DeepAction = Extract<Action, { kind: DeepKind }>;
export const isDeepAction = (a: Action): a is DeepAction => isDeep(a.kind);

/** 切到某个类型时的初值（能直接跑通的形状，不留空必填项）。 */
export function emptyAction(kind: ActionKind): Action {
  switch (kind) {
    case "shortcut":
      return { kind: "shortcut", key: 53, mods: 0 };
    case "text":
      return { kind: "text", text: "" };
    case "openApp":
      return { kind: "openApp", name: "" };
    case "runCommand":
      return { kind: "runCommand", command: "" };
    case "focusInput":
      return { kind: "focusInput" };
    case "herdr":
      return { kind: "herdr", method: "pane.split" };
    case "orca":
      return { kind: "orca", method: "session/list" };
    case "t3":
      return { kind: "t3", args: ["status"] };
    case "pointerMode":
      return { kind: "pointerMode", to: "toggle" };
    case "macro":
      return { kind: "macro", id: "" };
    case "quickPanel":
      return { kind: "quickPanel", to: "toggle" };
  }
}

const cut = (s: string, n: number) => {
  const t = s.trim().replace(/\s+/g, " ");
  return t.length > n ? `${t.slice(0, n)}…` : t;
};

/** 槽位上的短展示：窄框里要能扫读，长值一律截断（完整值在编辑器里看）。 */
export function fmtAction(a: Action, macroName?: (id: string) => string): string {
  switch (a.kind) {
    case "shortcut":
      return fmtShortcut(a.key, a.mods);
    case "text":
      return `文本 ${cut(a.text, 10) || "（空）"}`;
    case "openApp":
      return `打开 ${cut(a.name || a.bundleId || "", 12) || "（空）"}`;
    case "runCommand":
      return `$ ${cut(a.command, 14) || "（空）"}`;
    case "focusInput":
      return "聚焦输入框";
    case "pointerMode":
      return `键鼠→${a.to}`;
    case "herdr":
      return `herdr ${a.method}`;
    case "orca":
      return `orca ${a.method}`;
    case "t3":
      return `t3 ${cut(a.args.join(" "), 12)}`;
    case "macro":
      // 宏只有 id，名字在宏库里；macroName 由调用方给，查不到宁可露 id。
      return macroName ? macroName(a.id) : `动作 ${cut(a.id, 10)}`;
    case "quickPanel":
      return a.to === "hide" ? "收快速面板" : a.to === "show" ? "开快速面板" : "快速面板切换";
  }
}

/** 深灶动作有没有配保底（槽位上标一个「回落」角标）。 */
export const hasFallback = (a: Action): boolean => isDeepAction(a) && !!a.fallback;

/* ── 映射表（文件形状：{ 键名: { click|double|long: 动作 } }） ───────────────── */

export type Slot = "click" | "double" | "long";
export const SLOTS: { id: Slot; label: string }[] = [
  { id: "click", label: "单击" },
  { id: "double", label: "双击" },
  { id: "long", label: "长按" },
];

export type Slots = Partial<Record<Slot, Action>>;
export type KeyMap = Record<string, Slots>;

/** 宽松解析：界面只保证形状对（键名 + 三槽），动作细节交给后端 `deny_unknown_fields` 把关。 */
export function parseMap(raw: string): { map: KeyMap; error: string | null } {
  let got: unknown;
  try {
    got = JSON.parse(raw);
  } catch (e) {
    return { map: {}, error: `JSON 语法不对：${e}` };
  }
  if (typeof got !== "object" || got === null || Array.isArray(got)) {
    return { map: {}, error: "映射表最外层必须是一个对象" };
  }
  const map: KeyMap = {};
  for (const [key, slots] of Object.entries(got as Record<string, unknown>)) {
    if (typeof slots !== "object" || slots === null) {
      return { map: {}, error: `键「${key}」的值必须是三槽对象` };
    }
    const out: Slots = {};
    for (const [slot, action] of Object.entries(slots as Record<string, unknown>)) {
      if (!SLOTS.some((s) => s.id === slot)) {
        return { map: {}, error: `键「${key}」里有不认识的槽：${slot}` };
      }
      if (action && typeof action === "object") {
        out[slot as Slot] = action as Action;
      }
    }
    map[key] = out;
  }
  return { map, error: null };
}

/** 序列化：丢掉空槽与空键，文件里不留 `"click": null` 这种噪音。 */
export function serializeMap(map: KeyMap): string {
  const clean: KeyMap = {};
  for (const [key, slots] of Object.entries(map)) {
    const kept = Object.fromEntries(Object.entries(slots).filter(([, a]) => a)) as Slots;
    if (Object.keys(kept).length > 0) clean[key] = kept;
  }
  return JSON.stringify(clean, null, 2);
}

export function setSlot(map: KeyMap, key: string, slot: Slot, action: Action | null): KeyMap {
  const slots = { ...map[key] };
  if (action) slots[slot] = action;
  else delete slots[slot];
  const next = { ...map };
  if (Object.keys(slots).length > 0) next[key] = slots;
  else delete next[key];
  return next;
}

export const boundCount = (map: KeyMap): number =>
  Object.values(map).reduce((n, s) => n + Object.values(s).filter(Boolean).length, 0);
