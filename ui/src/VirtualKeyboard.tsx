// 公用虚拟键盘（S28，源仓 VirtualKeyboard.tsx 同口径移植）：受控组件——mods/main
// 状态归调用方（virtualKeyboard.ts 的状态机），键盘只画键帽、上报点击。
// 标准 104 全配列：F 区分组、导航簇对齐数字行、倒 T 方向簇在其下、小键盘右侧通高。
// 布局 = 96 子列网格（1 键宽 = 4 子列，宽键按真实比例占 6/7/8/9…子列），
// 每键 gridColumn/gridRow 绝对落位，三区块天然逐行对齐。
//
// 与源仓的口径差（本仓 macOS 先行，拍板④）：底部修饰行无 fn 键（本仓动作无 fn 位，
// CGEvent 也注不了 fn 组合）；Space 相应加宽把整行填满，不留死键。
import { Hand } from "lucide-react";

/** ⇧ 双字符键（美区布局）：小字副字符在上、主字符在下。 */
export const SHIFT_LABEL: Record<number, string> = {
  50: "~", 18: "!", 19: "@", 20: "#", 21: "$", 23: "%", 22: "^", 26: "&", 28: "*", 25: "(", 29: ")", 27: "_", 24: "+",
  33: "{", 30: "}", 42: "|", 41: ":", 39: '"', 43: "<", 47: ">", 44: "?",
};

/** 虚拟键盘键位：mod = 修饰键（mods 位）；否则主键（kVK）。 */
export type KKey = { label: string; key: number; mod?: number };

/** 落位键 = 键位 + 网格坐标（子列 c、行 r、宽 span、高 rowspan）。 */
export type Placed = KKey & { c: number; r: number; s?: number; rs?: number };

const P = (label: string, key: number, c: number, r: number, s = 4, rs?: number, mod?: number): Placed => ({
  label, key, c, r, s, rs, mod,
});

/** 数字行 13 键（` 1..0 - =）：c 从 0 起每键 4 子列。 */
const NUM_ROW: Placed[] = [
  ["`", 50], ["1", 18], ["2", 19], ["3", 20], ["4", 21], ["5", 23], ["6", 22], ["7", 26],
  ["8", 28], ["9", 25], ["0", 29], ["-", 27], ["=", 24],
].map(([label, key], i) => P(label as string, key as number, i * 4, 2));

/** 字母 Q 行 12 键（Tab 宽 6 后）：Q 起 c6。 */
const Q_ROW: Placed[] = [
  ["Q", 12], ["W", 13], ["E", 14], ["R", 15], ["T", 17], ["Y", 16], ["U", 32], ["I", 34],
  ["O", 31], ["P", 35], ["[", 33], ["]", 30],
].map(([label, key], i) => P(label as string, key as number, 6 + i * 4, 3));

/** 字母 A 行 11 键（Caps 宽 7 后）：A 起 c8。 */
const A_ROW: Placed[] = [
  ["A", 0], ["S", 1], ["D", 2], ["F", 3], ["G", 5], ["H", 4], ["J", 38], ["K", 40],
  ["L", 37], [";", 41], ["'", 39],
].map(([label, key], i) => P(label as string, key as number, 8 + i * 4, 4));

/** 字母 Z 行 10 键（左 Shift 宽 9 后）：Z 起 c12。 */
const Z_ROW: Placed[] = [
  ["Z", 6], ["X", 7], ["C", 8], ["V", 9], ["B", 11], ["N", 45], ["M", 46], [",", 43],
  [".", 47], ["/", 44],
].map(([label, key], i) => P(label as string, key as number, 12 + i * 4, 5));

/**
 * 底部修饰行（macOS）：⌃⌥⌘ Space ⌘⌥。源仓两端各有一颗 fn——本仓无 fn 位不上，
 * Space 加宽（10 子列宽）把整行 c0..c59 填满，不留死键。
 */
export const BOTTOM_ROW: Placed[] = [
  P("⌃", 59, 0, 6, 4, undefined, 1),
  P("⌥", 58, 4, 6, 4, undefined, 4),
  P("⌘", 55, 8, 6, 4, undefined, 8),
  P("Space", 49, 12, 6, 40),
  P("⌘", 55, 52, 6, 4, undefined, 8),
  P("⌥", 58, 56, 6, 4, undefined, 4),
];

/**
 * 标准 104 全配列（键码与源仓同源，kVK 口径）：
 * 行 1 F 区（Esc | F1-4 | F5-8 | F9-12 ‖ PrtSc·ScrLk·Pause），
 * 行 2-6 主键区 ‖ 导航簇（行 2-3）+ 倒 T（行 5-6）‖ 小键盘（行 2-6 通高，+ 与 ⏎ 跨两行）。
 * 列坐标单位 = 子列（1 键宽 = 4）；主键区 0-59，导航簇 64-75，小键盘 80-95。
 */
export const KEYS: Placed[] = [
  // F 区（组间 gap 半键，F12 右缘对齐退格键右缘 c60）
  P("Esc", 53, 0, 1),
  P("F1", 122, 8, 1), P("F2", 120, 12, 1), P("F3", 99, 16, 1), P("F4", 118, 20, 1),
  P("F5", 96, 26, 1), P("F6", 97, 30, 1), P("F7", 98, 34, 1), P("F8", 100, 38, 1),
  P("F9", 101, 44, 1), P("F10", 109, 48, 1), P("F11", 103, 52, 1), P("F12", 111, 56, 1),
  P("PrtSc", 105, 64, 1), P("ScrLk", 107, 68, 1), P("Pause", 113, 72, 1),
  // 主键区
  ...NUM_ROW, P("⌫", 51, 52, 2, 8),
  P("Tab", 48, 0, 3, 6), ...Q_ROW, P("\\", 42, 54, 3, 6),
  P("⇪", 57, 0, 4, 7), ...A_ROW, P("↵", 36, 52, 4, 8),
  P("⇧", 56, 0, 5, 9, undefined, 2), ...Z_ROW, P("⇧", 56, 52, 5, 8, undefined, 2),
  // 导航簇（对齐数字行/字母行）+ 倒 T 方向簇
  P("Ins", 114, 64, 2), P("Home", 115, 68, 2), P("PgUp", 116, 72, 2),
  P("Del", 117, 64, 3), P("End", 119, 68, 3), P("PgDn", 121, 72, 3),
  P("↑", 126, 68, 5),
  P("←", 123, 64, 6), P("↓", 125, 68, 6), P("→", 124, 72, 6),
  // 数字小键盘（右侧通高）
  P("Num", 71, 80, 2), P("/", 75, 84, 2), P("*", 67, 88, 2), P("-", 78, 92, 2),
  P("7", 89, 80, 3), P("8", 91, 84, 3), P("9", 92, 88, 3), P("+", 69, 92, 3, 4, 2),
  P("4", 86, 80, 4), P("5", 87, 84, 4), P("6", 88, 88, 4),
  P("1", 83, 80, 5), P("2", 84, 84, 5), P("3", 85, 88, 5), P("⏎", 76, 92, 5, 4, 2),
  P("0", 82, 80, 6, 8), P(".", 65, 88, 6),
];

/**
 * 键帽网格（受控）：mods 位图点亮修饰键，main 点亮主键；点击上报后由调用方决定语义。
 * 选中态青描边加粗。96 子列网格绝对落位，容器 min-w 保证键帽不挤形，窄处由外层横滚兜底。
 * onCommit：给则画落盘入口（把摆好的组合写进槽位并收键盘）。
 */
export function VirtualKeyboard({
  mods,
  main,
  onMod,
  onMain,
  onCommit,
  cursor = null,
  className = "",
}: {
  mods: number;
  main: number | null;
  onMod: (bit: number) => void;
  onMain: (kvk: number) => void;
  onCommit?: () => void;
  /** 打字模式导航光标（kVK）：青描边加粗，与点亮态区分。 */
  cursor?: number | null;
  className?: string;
}) {
  const keys = [...KEYS, ...BOTTOM_ROW];
  const canCommit = main !== null;
  return (
    <div className={className}>
      <div
        className="grid grid-cols-[repeat(96,minmax(0,1fr))]"
        style={{ gridTemplateRows: "repeat(6, 46px)" }}
        aria-label="虚拟键盘"
      >
        {keys.map((k, i) => {
          const on = k.mod ? (mods & k.mod) !== 0 : main === k.key;
          return (
            <button
              key={`${k.label}-${i}`}
              type="button"
              onMouseDown={(e) => e.preventDefault()}
              aria-pressed={on}
              onClick={() => (k.mod ? onMod(k.mod) : onMain(k.key))}
              style={{ gridColumn: `${k.c + 1} / span ${k.s ?? 4}`, gridRow: `${k.r} / span ${k.rs ?? 1}` }}
              className={`m-[3px] flex min-w-0 flex-col items-center justify-center rounded border px-1 text-sm leading-none tabular-nums transition-colors ${
                on
                  ? "border-accent bg-accent/15 font-bold text-ink"
                  : cursor === k.key
                    ? "border-accent font-bold text-ink ring-1 ring-accent"
                    : "border-line bg-surface text-muted hover:border-accent hover:text-ink"
              }`}
            >
              {SHIFT_LABEL[k.key] ? (
                <>
                  <span className={`text-[10px] leading-[13px] ${on ? "text-muted" : "text-faint"}`}>
                    {SHIFT_LABEL[k.key]}
                  </span>
                  <span className="leading-[19px]">{k.label}</span>
                </>
              ) : (
                k.label
              )}
            </button>
          );
        })}
      </div>
      {onCommit && (
        <div className="mt-2 flex items-center justify-end gap-2">
          <span className="text-[12px] text-faint">
            {canCommit ? "点落盘把组合写进槽位" : "先点修饰键与主键摆组合"}
          </span>
          <button
            type="button"
            disabled={!canCommit}
            onClick={onCommit}
            aria-label="落盘（写入动作并收起）"
            className={`flex h-11 w-11 items-center justify-center rounded-lg border-2 transition-colors ${
              canCommit
                ? "border-ok text-ok hover:bg-ok/15"
                : "cursor-not-allowed border-line text-faint"
            }`}
          >
            <Hand className="h-6 w-6" aria-hidden />
          </button>
        </div>
      )}
    </div>
  );
}