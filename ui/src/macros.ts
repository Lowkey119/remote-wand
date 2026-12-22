// 动作库：形状与后端 `remote::macros` 一一对应（snake_case，步骤 tagged union）。
// 槽位只存 `{kind:"macro",id}` 引用；改一次所有绑点同步生效，删宏由后端查引用拒绝。
import { fmtAction, type Action } from "./action";

export type Step = { type: "action"; action: Action } | { type: "delay"; ms: number };

export interface Macro {
  id: string;
  name: string;
  /** true = 某步失败即中断；false = 记错继续跑完。 */
  stop_on_error: boolean;
  steps: Step[];
  order?: number;
}

export const MAX_DELAY_MS = 5000;

export const emptyMacro = (): Macro => ({ id: "", name: "", stop_on_error: true, steps: [] });

export const delayStep = (ms: number): Step => ({
  type: "delay",
  ms: Math.min(MAX_DELAY_MS, Math.max(0, Math.round(ms))),
});

export function fmtStep(s: Step): string {
  return s.type === "delay" ? `等待 ${s.ms}ms` : fmtAction(s.action);
}

/** 一行读数（列表用）：`⌘⇧4 → 等待 500ms`；没步骤显示「—」。 */
export function fmtMacro(m: Macro): string {
  if (!m.steps.length) return "—";
  return m.steps.map(fmtStep).join(" → ");
}
