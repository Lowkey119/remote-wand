// 快速面板编辑器：tab + 条目四种形状（文字 / 宏引用 / 单动作 / 命令），
// 与后端 `remote::quickpanel` 同一份校验口径；整份原子落盘，脏了静置 800ms 自动保存。
// 条目在浮窗里由遥控器八键导航执行，这里只负责把配置编对。
import { useCallback, useEffect, useMemo, useRef, useState } from "react";
import { invoke } from "@tauri-apps/api/core";
import { ArrowDown, ArrowUp, Plus, Trash2 } from "lucide-react";
import { ActionEditor } from "./ActionEditor";
import { emptyAction, fmtAction, type Action } from "./action";
import type { Macro } from "./macros";
import type { Notice } from "./MacroBoard";

export type QpItem = {
  t?: string;
  macro?: string;
  action?: Action;
  cmd?: string;
  confirm?: boolean;
};
export type QpTab = { key: string; label: string; type: string; sep?: boolean; items?: QpItem[] };

export const QP_TYPES = ["chars", "actions", "prompts", "skills", "config"] as const;
const QP_READONLY = ["prompts", "skills", "config"];

type ItemKind = "text" | "macro" | "action" | "cmd";

function itemKind(it: QpItem): ItemKind | null {
  if (it.macro?.trim()) return "macro";
  if (it.action) return "action";
  if (it.cmd?.trim()) return "cmd";
  if (it.t?.trim()) return "text";
  return null;
}

function title(it: QpItem, nameOf: (id: string) => string): string {
  switch (itemKind(it)) {
    case "macro": return `动作 ${nameOf(it.macro ?? "")}`;
    case "action": return fmtAction(it.action!, nameOf);
    case "cmd": return it.t?.trim() || it.cmd || "—";
    case "text": return it.t || "—";
    default: return "—";
  }
}

export function QuickPanelBoard({ macros, onNotice }: { macros: Macro[]; onNotice: (n: Notice) => void }) {
  const [tabs, setTabs] = useState<QpTab[] | null>(null);
  const [dirty, setDirty] = useState(false);
  const [sel, setSel] = useState(0);
  const [item, setItem] = useState<number | null>(null);
  const nameOf = useCallback((id: string) => macros.find((m) => m.id === id)?.name ?? id, [macros]);

  useEffect(() => {
    invoke<{ tabs: QpTab[] }>("remote_quickpanel_get")
      .then((cfg) => setTabs(cfg.tabs ?? []))
      .catch((e) => onNotice({ kind: "bad", text: `快速面板读取失败：${e}` }));
  }, [onNotice]);

  const list = useMemo(() => tabs ?? [], [tabs]);
  const patch = useCallback((next: QpTab[]) => { setTabs(next); setDirty(true); }, []);

  const save = useCallback(async () => {
    if (!tabs) return;
    try {
      const saved = await invoke<QpTab[]>("remote_quickpanel_set", { tabs });
      setTabs(saved);
      setDirty(false);
      onNotice({ kind: "ok", text: "快速面板已保存" });
    } catch (e) {
      onNotice({ kind: "bad", text: `保存失败：${e}` });
    }
  }, [tabs, onNotice]);

  // 防抖自动落盘：所有 tab 都起了名才够格（新建的空名 tab 不该每 800ms 弹一次红条）。
  const saveRef = useRef(save);
  saveRef.current = save;
  const eligible = dirty && list !== null && list.length > 0 && list.every((x) => x.label.trim() !== "");
  useEffect(() => {
    if (!eligible) return;
    const t = window.setTimeout(() => void saveRef.current(), 800);
    return () => window.clearTimeout(t);
  }, [eligible, list]);

  const tab = list[sel] ?? null;
  const editable = tab ? !QP_READONLY.includes(tab.type) : false;
  const patchTab = (p: Partial<QpTab>) => tab && patch(list.map((x, i) => (i === sel ? { ...x, ...p } : x)));
  const setItems = (next: QpItem[]) => patchTab({ items: next });

  const addItem = (kind: ItemKind) => {
    if (!tab) return;
    const it: QpItem =
      kind === "text" ? { t: "" }
      : kind === "cmd" ? { t: "", cmd: "", confirm: false }
      : kind === "macro" ? { macro: macros[0]?.id ?? "" }
      : { action: emptyAction("shortcut") };
    setItems([...(tab.items ?? []), it]);
    setItem((tab.items?.length ?? 0));
  };

  return (
    <div className="grid gap-3 md:grid-cols-[240px_minmax(0,1fr)]">
      <div className="min-w-0">
        <div className="mb-2 flex items-center justify-between gap-2">
          <h3 className="text-[12px] font-semibold">面板页签</h3>
          <div className="flex gap-1">
            <button
              onClick={() => {
                let i = list.length + 1;
                while (list.some((x) => x.key === `tab${i}`)) i += 1;
                patch([...list, { key: `tab${i}`, label: "", type: "chars", items: [] }]);
                setSel(list.length);
                setItem(null);
              }}
              className="flex items-center gap-1 rounded-[6px] border border-line px-2 py-0.5 text-[12px] hover:bg-raised"
            >
              <Plus className="h-3.5 w-3.5" aria-hidden />新建
            </button>
            {tab && (
              <button
                onClick={() => { patch(list.filter((_, i) => i !== sel)); setSel(0); setItem(null); }}
                title={`删除页签 ${tab.label || tab.key}`}
                className="rounded-[6px] border border-line p-1 text-muted hover:text-bad"
              >
                <Trash2 className="h-3.5 w-3.5" aria-hidden />
              </button>
            )}
          </div>
        </div>
        {list.length === 0 ? (
          <p className="text-[12px] text-muted">还没有页签。新建一个，把常用内容放进快速面板。</p>
        ) : (
          <ul className="max-h-[320px] divide-y divide-line overflow-y-auto rounded-[6px] border border-line">
            {list.map((t, i) => (
              <li key={t.key} className={i === sel ? "bg-raised" : "hover:bg-raised/60"}>
                <button className="flex w-full items-center gap-2 px-2 py-1.5 text-left text-[12px]" onClick={() => { setSel(i); setItem(null); }}>
                  <span className="min-w-0 flex-1 truncate font-medium">{t.label || "（未命名）"}</span>
                  <span className="shrink-0 text-[11px] text-faint">{t.items?.length ?? 0} 条</span>
                  {QP_READONLY.includes(t.type) && <span className="shrink-0 text-[11px] text-warn">只读</span>}
                </button>
              </li>
            ))}
          </ul>
        )}
      </div>

      <div className="min-w-0 rounded-[8px] border border-line bg-surface p-3">
        {!tab ? (
          <p className="text-[12px] text-muted">选一个页签开始编辑内容。</p>
        ) : (
          <div className="space-y-3">
            <div className="flex flex-wrap items-center gap-2">
              <input
                aria-label="页签名"
                className="min-w-0 flex-1 rounded-[6px] border border-line bg-canvas px-2 py-1 text-[13px] focus:border-accent"
                placeholder="页签名（浮窗顶栏显示的就是它）"
                value={tab.label}
                onChange={(e) => patchTab({ label: e.target.value })}
              />
              <select
                aria-label="页签类型"
                className="rounded-[6px] border border-line bg-canvas px-2 py-1 text-[12px] focus:border-accent"
                value={tab.type}
                onChange={(e) => patchTab({ type: e.target.value })}
              >
                {QP_TYPES.map((ty) => <option key={ty} value={ty}>{ty}</option>)}
              </select>
              <label className="flex items-center gap-1.5 text-[12px] text-muted">
                <input type="checkbox" checked={!!tab.sep} onChange={(e) => patchTab({ sep: e.target.checked })} />
                分隔线
              </label>
              {dirty && <span className="text-[12px] text-warn">未保存</span>}
            </div>

            {!editable ? (
              <p className="text-[12px] text-muted">这类页签的内容由程序运行时给出，编辑器不提供落点。</p>
            ) : (
              <>
                <ul className="space-y-1">
                  {(tab.items ?? []).map((it, i) => {
                    const kind = itemKind(it);
                    return (
                      <li key={i} className="rounded-[6px] border border-line bg-canvas px-2 py-1.5 text-[12px]">
                        <div className="flex items-center gap-2">
                          <button className="min-w-0 flex-1 truncate text-left" onClick={() => setItem(item === i ? null : i)}>
                            {kind ? title(it, nameOf) : "（空条目）"}
                          </button>
                          <button onClick={() => { setItems((tab.items ?? []).filter((_, j) => j !== i)); if (item === i) setItem(null); }} title="删除这条" className="shrink-0 rounded p-0.5 text-muted hover:text-bad"><Trash2 className="h-3 w-3" aria-hidden /></button>
                          {item === i && (
                            <>
                              <button onClick={() => { const arr = [...(tab.items ?? [])]; [arr[i], arr[i - 1]] = [arr[i - 1], arr[i]]; setItems(arr); }} disabled={i === 0} title="上移" className="shrink-0 rounded p-0.5 text-muted disabled:text-faint"><ArrowUp className="h-3 w-3" aria-hidden /></button>
                              <button onClick={() => { const arr = [...(tab.items ?? [])]; [arr[i], arr[i + 1]] = [arr[i + 1], arr[i]]; setItems(arr); }} disabled={i === (tab.items?.length ?? 0) - 1} title="下移" className="shrink-0 rounded p-0.5 text-muted disabled:text-faint"><ArrowDown className="h-3 w-3" aria-hidden /></button>
                            </>
                          )}
                        </div>
                        {item === i && kind && (
                          <div className="mt-2 space-y-2 border-t border-line pt-2">
                            <div className="flex gap-1" role="group" aria-label="条目种类">
                              {(["text", "macro", "action", "cmd"] as const).map((k) => (
                                <button
                                  key={k}
                                  aria-pressed={kind === k}
                                  onClick={() => {
                                    const base: QpItem = k === "text" ? { t: it.t ?? "" }
                                      : k === "cmd" ? { t: it.t ?? "", cmd: it.cmd ?? "", confirm: it.confirm ?? false }
                                      : k === "macro" ? { macro: it.macro ?? macros[0]?.id ?? "" }
                                      : { action: it.action ?? emptyAction("shortcut") };
                                    setItems((tab.items ?? []).map((o, j) => (j === i ? base : o)));
                                  }}
                                  className={`rounded-[6px] border px-2 py-0.5 text-[11px] ${kind === k ? "border-accent bg-surface text-ink" : "border-line text-muted hover:bg-raised"}`}
                                >
                                  {k === "text" ? "文字" : k === "macro" ? "宏引用" : k === "action" ? "动作" : "命令"}
                                </button>
                              ))}
                            </div>
                            {kind === "text" && (
                              <input aria-label="条目文字" className="w-full rounded-[6px] border border-line bg-canvas px-2 py-1 focus:border-accent" placeholder="按下确认键时注入的文字" value={it.t ?? ""} onChange={(e) => setItems((tab.items ?? []).map((o, j) => (j === i ? { ...o, t: e.target.value } : o)))} />
                            )}
                            {kind === "macro" && (
                              <select aria-label="引用动作" className="w-full rounded-[6px] border border-line bg-canvas px-2 py-1 focus:border-accent" value={it.macro ?? ""} onChange={(e) => setItems((tab.items ?? []).map((o, j) => (j === i ? { ...o, macro: e.target.value } : o)))}>
                                {macros.length === 0 && <option value="">动作库是空的</option>}
                                {macros.map((m) => <option key={m.id} value={m.id}>{m.name}</option>)}
                              </select>
                            )}
                            {kind === "action" && it.action && (
                              <ActionEditor value={it.action} compact onChange={(a) => setItems((tab.items ?? []).map((o, j) => (j === i ? { ...o, action: a } : o)))} macros={macros.map((m) => ({ id: m.id, name: m.name }))} />
                            )}
                            {kind === "cmd" && (
                              <>
                                <input aria-label="命令显示名" className="w-full rounded-[6px] border border-line bg-canvas px-2 py-1 focus:border-accent" placeholder="显示名（可留空，用命令本身）" value={it.t ?? ""} onChange={(e) => setItems((tab.items ?? []).map((o, j) => (j === i ? { ...o, t: e.target.value } : o)))} />
                                <textarea aria-label="shell 命令" className="mono w-full resize-y rounded-[6px] border border-line bg-canvas px-2 py-1 focus:border-accent" style={{ minHeight: 56 }} placeholder="sh -c 收的命令" value={it.cmd ?? ""} onChange={(e) => setItems((tab.items ?? []).map((o, j) => (j === i ? { ...o, cmd: e.target.value } : o)))} />
                                <label className="flex items-center gap-1.5 text-[12px] text-muted">
                                  <input type="checkbox" checked={!!it.confirm} onChange={(e) => setItems((tab.items ?? []).map((o, j) => (j === i ? { ...o, confirm: e.target.checked } : o)))} />
                                  执行前两步确认（危险命令）
                                </label>
                              </>
                            )}
                          </div>
                        )}
                      </li>
                    );
                  })}
                </ul>
                <div className="flex flex-wrap items-center gap-1 border-t border-line pt-2">
                  <span className="text-[12px] text-muted">加一条</span>
                  {(["text", "macro", "action", "cmd"] as const).map((k) => (
                    <button key={k} onClick={() => addItem(k)} className="rounded-[6px] border border-line px-2 py-0.5 text-[12px] hover:bg-raised">
                      {k === "text" ? "文字" : k === "macro" ? "宏引用" : k === "action" ? "动作" : "命令"}
                    </button>
                  ))}
                </div>
              </>
            )}
          </div>
        )}
      </div>
    </div>
  );
}
