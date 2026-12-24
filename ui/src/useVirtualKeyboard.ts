// 虚拟键盘状态机（S28）：键盘只管「按键状态 + 组合逻辑」，录入结果经 onCommit
// 交给调用方决定落到哪里（动作编辑器落成槽位里的快捷键动作）。
// 点键只摆组合，按落盘入口才写动作并收键盘；没落盘前已摆的键随时可改。
//
// 与源仓（llm-switch-code useVirtualKeyboard.ts）的口径差：本仓动作没有 hold/fn 位——
// 修饰键点击是两态切换（未选 ↔ 已选），不做「按住」三态；fn 键不上键盘
// （CGEvent 也注不了 fn 组合）。宏引擎支持按住语义时再接。
import { useEffect, useRef, useState } from "react";
import type { Action } from "./action";

export function useVirtualKeyboard(onCommit: (action: Action) => void) {
  const [open, setOpen] = useState(false);
  const [mods, setMods] = useState(0);
  const [main, setMain] = useState<number | null>(null);
  // 回调挂 ref：commit 闭包每次渲染重建，用最新回调避免读到旧 state。
  const commitRef = useRef(onCommit);
  commitRef.current = onCommit;

  const close = () => {
    setOpen(false);
    setMods(0);
    setMain(null);
  };
  /** 修饰键点击：两态切换（本仓动作无 hold 位，见文件头）。 */
  const modClick = (bit: number) => setMods((m) => (m & bit ? m & ~bit : m | bit));
  /** 点主键 = 摆上选择（不自动写动作）。 */
  const stageMain = (kvk: number) => setMain(kvk);
  /** 落盘：把摆好的组合写成快捷键动作；没摆主键就不落。写完清状态、收键盘。 */
  const commit = () => {
    if (main === null) return;
    commitRef.current({ kind: "shortcut", key: main, mods });
    close();
  };

  // Esc 收口：捕获阶段先于页面级 Esc，别把收窗也一起触发。
  useEffect(() => {
    if (!open) return;
    const h = (e: KeyboardEvent) => {
      if (e.key !== "Escape") return;
      e.stopPropagation();
      close();
    };
    window.addEventListener("keydown", h, true);
    return () => window.removeEventListener("keydown", h, true);
  }, [open]);

  return { open, mods, main, modClick, stageMain, commit, close, setOpen };
}