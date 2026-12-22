// 动作库（我的动作）：一条宏 = 名称 + 遇错即停 + 步骤清单（动作 / 延时）。
// 落盘与删除的权威闸门都在后端 `remote::macros`：这里只管编辑，脏了静置 800ms 自动保存，
// 删被引用的宏由后端拒绝并把原因带回来（引用计数跨映射表与方案）。
import { useCallback, useEffect, useMemo, useRef, useState } from "react";
import { invoke } from "@tauri-apps/api/core";
import { ArrowDown, ArrowUp, Clock, Plus, Trash2 } from "lucide-react";
import { ActionEditor } from "./ActionEditor";
import { KINDS, emptyAction, fmtAction, type Action } from "./action";
import { MAX_DELAY_MS, delayStep, emptyMacro, fmtMacro, type Macro, type Step } from "./macros";

export type Notice = { kind: "ok" | "bad"; text: string };

/** 步骤可选的动作类型：宏与快速面板不允许进宏（防套娃，后端 normalize 同口径拒绝）。 */
const STEP_KINDS = KINDS.filter((k) => k.id !== "macro" && k.id !== "quickPanel");

export function MacroBoard({ onNotice, onChanged }: { onNotice: (n: Notice) => void; onChanged?: () => void }) {
  const [list, setList] = useState<Macro[]>([]);
  const [draft, setDraft] = useState<Macro | null>(null);
  const [dirty, setDirty] = useState(false);
  const [busy, setBusy] = useState(false);
  const [selStep, setSelStep] = useState<number | null>(null);

  const reload = useCallback(() => {
    invoke<Macro[]>("remote_macros_get").then(setList).catch((e) => onNotice({ kind: "bad", text: `动作库读取失败：${e}` }));
  }, [onNotice]);
  useEffect(() => { reload(); }, [reload]);

  // 列表 = 已存动作 + 未保存草稿置顶（新建必须立刻看得见）。
  const shown = useMemo(() => (draft && draft.id === "" ? [draft, ...list] : list), [draft, list]);
  const nameOf = useCallback((id: string) => list.find((m) => m.id === id)?.name ?? id, [list]);

  const save = useCallback(async () => {
    if (!draft) return;
    setBusy(true);
    try {
      const saved = await invoke<Macro>("remote_macro_save", { def: draft });
      setDraft(saved);
      setDirty(false);
      reload();
      onChanged?.();
      onNotice({ kind: "ok", text: `动作「${saved.name}」已保存` });
    } catch (e) {
      onNotice({ kind: "bad", text: `保存失败：${e}` });
    } finally { setBusy(false); }
  }, [draft, reload, onNotice, onChanged]);

  // 防抖自动落盘：够格（有名字、有步骤）才触发，新建没起名时不弹红条。
  const saveRef = useRef(save);
  saveRef.current = save;
  const eligible = !!draft && dirty && draft.name.trim() !== "" && draft.steps.length > 0;
  useEffect(() => {
    if (!eligible) return;
    const t = window.setTimeout(() => void saveRef.current(), 800);
    return () => window.clearTimeout(t);
  }, [eligible, draft]);

  const del = useCallback(async (m: Macro) => {
    try {
      await invoke("remote_macro_delete", { id: m.id });
      if (draft?.id === m.id) { setDraft(null); setDirty(false); }
      reload();
      onChanged?.();
      onNotice({ kind: "ok", text: `动作「${m.name}」已删除` });
    } catch (e) {
      onNotice({ kind: "bad", text: `删除被拒：${e}` });
    }
  }, [draft, reload, onNotice, onChanged]);

  const move = useCallback(async (i: number, d: number) => {
    const ids = shown.filter((m) => m.id).map((m) => m.id);
    const to = i + d;
    if (to < 0 || to >= ids.length) return;
    [ids[i], ids[to]] = [ids[to], ids[i]];
    try { await invoke("remote_macro_reorder", { ids }); reload(); onChanged?.(); }
    catch (e) { onNotice({ kind: "bad", text: `排序失败：${e}` }); }
  }, [shown, reload, onNotice, onChanged]);

  const patch = (p: Partial<Macro>) => { setDraft((d) => (d ? { ...d, ...p } : d)); setDirty(true); };
  const patchStep = (i: number, step: Step) => {
    if (!draft) return;
    patch({ steps: draft.steps.map((s, j) => (j === i ? step : s)) });
  };
  const addStep = (kind: string) => {
    if (!draft) return;
    const step: Step = kind === "delay" ? delayStep(300) : { type: "action", action: emptyAction(kind as Action["kind"]) };
    patch({ steps: [...draft.steps, step] });
    setSelStep(draft.steps.length);
  };

  return (
    <div className="grid gap-3 md:grid-cols-[240px_minmax(0,1fr)]">
      <div className="min-w-0">
        <div className="mb-2 flex items-center justify-between gap-2">
          <h3 className="text-[12px] font-semibold">动作清单</h3>
          <button
            onClick={() => { setDraft({ ...emptyMacro(), id: "" }); setDirty(true); setSelStep(null); }}
            className="flex items-center gap-1 rounded-[6px] border border-line px-2 py-0.5 text-[12px] hover:bg-raised"
          >
            <Plus className="h-3.5 w-3.5" aria-hidden />新建
          </button>
        </div>
        {shown.length === 0 ? (
          <p className="text-[12px] text-muted">还没有动作。新建一条，把常用组合步骤存进来，按键槽就能直接引用。</p>
        ) : (
          <ul className="max-h-[320px] divide-y divide-line overflow-y-auto rounded-[6px] border border-line">
            {shown.map((m, i) => {
              const active = draft?.id === m.id && dirty;
              return (
                <li key={m.id || "draft"} className={`group flex items-center gap-1 px-2 py-1.5 text-[12px] ${active ? "bg-raised" : "hover:bg-raised/60"}`}>
                  <button className="min-w-0 flex-1 text-left" onClick={() => { setDraft({ ...m, steps: [...m.steps] }); setDirty(false); setSelStep(null); }}>
                    <span className="block truncate font-medium">{m.name || "（未命名）"}</span>
                    <span className="block truncate text-[11px] text-faint" title={fmtMacro(m)}>{fmtMacro(m)}</span>
                  </button>
                  <span className="tnum shrink-0 text-[11px] text-faint">{m.steps.length} 步</span>
                  <button onClick={() => move(i, -1)} title="上移" className="shrink-0 rounded p-0.5 text-muted hover:bg-surface"><ArrowUp className="h-3 w-3" aria-hidden /></button>
                  <button onClick={() => move(i, 1)} title="下移" className="shrink-0 rounded p-0.5 text-muted hover:bg-surface"><ArrowDown className="h-3 w-3" aria-hidden /></button>
                  {m.id && (
                    <button onClick={() => void del(m)} title={`删除 ${m.name}`} className="shrink-0 rounded p-0.5 text-muted hover:text-bad"><Trash2 className="h-3 w-3" aria-hidden /></button>
                  )}
                </li>
              );
            })}
          </ul>
        )}
      </div>

      <div className="min-w-0 rounded-[8px] border border-line bg-surface p-3">
        {!draft ? (
          <p className="text-[12px] text-muted">选一条动作开始编辑，或点「新建」。</p>
        ) : (
          <div className="space-y-3">
            <div className="flex flex-wrap items-center gap-2">
              <input
                aria-label="动作名"
                className="min-w-0 flex-1 rounded-[6px] border border-line bg-canvas px-2 py-1 text-[13px] focus:border-accent"
                placeholder="动作名（如 分屏并聚焦）"
                value={draft.name}
                onChange={(e) => patch({ name: e.target.value })}
              />
              <label className="flex items-center gap-1.5 text-[12px] text-muted">
                <input type="checkbox" checked={draft.stop_on_error} onChange={(e) => patch({ stop_on_error: e.target.checked })} />
                遇错即停
              </label>
              {dirty && <span className="text-[12px] text-warn">未保存</span>}
              <button onClick={() => void save()} disabled={busy || !eligible} className="rounded-[6px] border border-line px-2 py-0.5 text-[12px] hover:bg-raised disabled:text-faint">保存</button>
            </div>

            {draft.steps.length === 0 ? (
              <p className="text-[12px] text-muted">这条动作还没有步骤。用下面的入口加一步动作或一段等待。</p>
            ) : (
              <ol className="space-y-1">
                {draft.steps.map((s, i) => (
                  <li key={i} className="flex items-start gap-2 rounded-[6px] border border-line bg-canvas px-2 py-1.5 text-[12px]">
                    <span className="tnum shrink-0 text-faint">{i + 1}.</span>
                    <button className="min-w-0 flex-1 text-left" onClick={() => setSelStep(selStep === i ? null : i)}>
                      {s.type === "delay" ? (
                        <span className="flex items-center gap-1 text-muted"><Clock className="h-3.5 w-3.5" aria-hidden />等待 {s.ms}ms</span>
                      ) : (
                        <span className="truncate">{fmtAction(s.action, nameOf)}</span>
                      )}
                    </button>
                    <button onClick={() => { patch({ steps: draft.steps.filter((_, j) => j !== i) }); if (selStep === i) setSelStep(null); }} title="删除这一步" className="shrink-0 rounded p-0.5 text-muted hover:text-bad"><Trash2 className="h-3 w-3" aria-hidden /></button>
                    {selStep === i && (
                      <div className="w-full border-t border-line pt-2">
                        {s.type === "delay" ? (
                          <label className="block text-[12px] text-muted">
                            延时毫秒（上限 {MAX_DELAY_MS}）
                            <input type="number" min={0} max={MAX_DELAY_MS} step={50} className="mt-1 w-32 rounded-[6px] border border-line bg-canvas px-2 py-1 focus:border-accent" value={s.ms} onChange={(e) => patchStep(i, delayStep(Number(e.target.value)))} />
                          </label>
                        ) : (
                          <ActionEditor value={s.action} compact onChange={(a) => patchStep(i, { type: "action", action: a })} macros={list.map((m) => ({ id: m.id, name: m.name }))} />
                        )}
                      </div>
                    )}
                  </li>
                ))}
              </ol>
            )}

            <div className="flex flex-wrap items-center gap-2 border-t border-line pt-2">
              <span className="text-[12px] text-muted">加一步</span>
              <select
                aria-label="添加步骤"
                className="rounded-[6px] border border-line bg-canvas px-2 py-1 text-[12px] focus:border-accent"
                value=""
                onChange={(e) => { if (e.target.value) addStep(e.target.value); }}
              >
                <option value="">选一个动作类型…</option>
                {STEP_KINDS.map((k) => <option key={k.id} value={k.id}>{k.label}</option>)}
                <option value="delay">等待</option>
              </select>
              <span className="text-[11px] text-faint">点步骤行可就地编辑；宏步骤不允许再套宏。</span>
            </div>
          </div>
        )}
      </div>
    </div>
  );
}
