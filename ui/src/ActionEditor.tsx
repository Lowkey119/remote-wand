// 动作编辑器：一个槽位一个动作，类型清单与后端 9 种动作一一对应。
// 深灶动作（herdr / t3 / orca）带「保底动作」递归位——计划的统一回落规则在界面上的落点。
import { invoke } from "@tauri-apps/api/core";
import { useEffect, useState } from "react";
import {
  AppWindow,
  Command,
  CornerDownLeft,
  Columns2,
  Fish,
  MousePointer2,
  PanelLeft,
  Terminal,
  TextCursorInput,
  Trash2,
  Type,
  Waypoints,
  Workflow,
} from "lucide-react";
import { MODS, capture } from "./shortcut";
import {
  DEEP_METHODS,
  KINDS,
  emptyAction,
  fmtAction,
  isDeepAction,
  type Action,
  type ActionKind,
} from "./action";

const ICONS: Record<ActionKind, typeof Command> = {
  shortcut: Command,
  text: Type,
  openApp: AppWindow,
  runCommand: Terminal,
  focusInput: TextCursorInput,
  herdr: Columns2,
  t3: Waypoints,
  orca: Fish,
  pointerMode: MousePointer2,
  macro: Workflow,
  quickPanel: PanelLeft,
};

const fieldCls =
  "w-full rounded-[6px] border border-line bg-canvas px-2 py-1 text-ink focus:border-accent";

export function ActionEditor({
  value,
  onChange,
  onClear,
  head,
  compact,
  macros,
}: {
  value: Action | null;
  onChange: (a: Action) => void;
  onClear?: () => void;
  head?: string;
  /** 嵌套层（保底动作）不再重复整条类型条，只留一行小选单。 */
  compact?: boolean;
  /** 动作库清单（绑宏用）：不传时编辑器自己读一次。 */
  macros?: { id: string; name: string }[];
}) {
  const kind = value?.kind ?? "shortcut";
  const pick = (k: ActionKind) => onChange(emptyAction(k));

  return (
    <div className="space-y-3">
      <div className="flex flex-wrap items-center justify-between gap-2">
        {head && <h3 className="text-[12px] font-semibold text-muted">{head}</h3>}
        {onClear && value && (
          <button
            onClick={onClear}
            className="flex items-center gap-1 rounded-[6px] border border-line px-2 py-0.5 text-[12px] text-muted hover:bg-raised hover:text-bad"
          >
            <Trash2 className="h-3.5 w-3.5" aria-hidden />
            清除该槽
          </button>
        )}
      </div>

      <div className="flex flex-wrap gap-1" role="group" aria-label="动作类型">
        {KINDS.map((k) => {
          const Icon = ICONS[k.id];
          const active = k.id === kind;
          return (
            <button
              key={k.id}
              onClick={() => pick(k.id)}
              aria-pressed={active}
              title={`${k.label}（${k.id}）`}
              className={`flex items-center gap-1.5 rounded-[6px] border px-2 py-1 text-[12px] transition-colors ${
                active
                  ? "border-accent bg-surface text-ink"
                  : "border-line bg-canvas text-muted hover:bg-raised"
              }`}
            >
              <Icon className="h-3.5 w-3.5" aria-hidden />
              {k.label}
            </button>
          );
        })}
      </div>

      {value ? (
        <Fields value={value} onChange={onChange} macros={macros} />
      ) : (
        <p className="text-[12px] text-muted">这个槽还没绑动作，选一个类型开始。</p>
      )}

      {value && isDeepAction(value) && (
        <div className="rounded-[8px] border border-line bg-surface p-3">
          <label className="flex items-center gap-2 text-[12px]">
            <input
              type="checkbox"
              checked={!!value.fallback}
              onChange={(e) =>
                e.target.checked
                  ? onChange({ ...value, fallback: emptyAction("shortcut") })
                  : onChange({ ...value, fallback: undefined })
              }
            />
            口子连不上时回落保底动作
          </label>
          {value.fallback && (
            <div className="mt-2 border-t border-line pt-2">
              <p className="mb-1 text-[12px] text-muted">当前保底：{fmtAction(value.fallback)}</p>
              <ActionEditor value={value.fallback} onChange={(fb) => onChange({ ...value, fallback: fb })} compact />
            </div>
          )}
        </div>
      )}
      {compact && <p className="text-[11px] text-faint">改动即时写回上层动作。</p>}
    </div>
  );
}

function Fields({
  value,
  onChange,
  macros,
}: {
  value: Action;
  onChange: (a: Action) => void;
  macros?: { id: string; name: string }[];
}) {
  switch (value.kind) {
    case "shortcut":
      return <ShortcutFields key={value.key} value={value} onChange={onChange} />;
    case "text":
      return (
        <textarea
          aria-label="注入文本"
          className={`${fieldCls} resize-y`}
          style={{ minHeight: 60 }}
          placeholder="按下这个槽时上屏的文字（走输入法，不碰剪贴板）"
          value={value.text}
          onChange={(e) => onChange({ ...value, text: e.target.value })}
        />
      );
    case "openApp":
      return (
        <input
          aria-label="应用名"
          className={fieldCls}
          placeholder="应用名（open -a 收的那个名字，如 TextEdit）"
          value={value.name}
          onChange={(e) => onChange({ ...value, name: e.target.value })}
        />
      );
    case "runCommand":
      return (
        <textarea
          aria-label="运行命令"
          className={`${fieldCls} mono resize-y`}
          style={{ minHeight: 60 }}
          placeholder="shell 命令（来自你自己的映射表，与手敲等价）"
          value={value.command}
          onChange={(e) => onChange({ ...value, command: e.target.value })}
        />
      );
    case "focusInput":
      return <p className="text-[12px] text-muted">把光标送进前台 App 的输入区，没有额外参数；找不到输入框会报错、不猜目标。</p>;
    case "pointerMode":
      return (
        <div className="flex gap-1">
          {(["toggle", "mouse", "nav"] as const).map((to) => (
            <button
              key={to}
              aria-pressed={value.to === to}
              onClick={() => onChange({ ...value, to })}
              className={`rounded-[6px] border px-2 py-1 text-[12px] ${
                value.to === to ? "border-accent bg-surface text-ink" : "border-line text-muted hover:bg-raised"
              }`}
            >
              {to === "toggle" ? "来回切" : to === "mouse" ? "鼠标模式" : "导航模式"}
            </button>
          ))}
        </div>
      );
    case "macro":
      return <MacroField value={value} onChange={onChange} macros={macros} />;
    case "quickPanel":
      return (
        <div className="flex gap-1">
          {(["toggle", "show", "hide"] as const).map((to) => (
            <button
              key={to}
              aria-pressed={value.to === to}
              onClick={() => onChange({ ...value, to })}
              className={`rounded-[6px] border px-2 py-1 text-[12px] ${
                value.to === to ? "border-accent bg-surface text-ink" : "border-line text-muted hover:bg-raised"
              }`}
            >
              {to === "toggle" ? "切换显隐" : to === "show" ? "打开" : "收起"}
            </button>
          ))}
        </div>
      );
    case "t3":
      return (
        <>
          <label className="block text-[12px] text-muted">
            t3 参数（每行一个，原样透传不过 shell）
            <textarea
              className={`${fieldCls} mono mt-1 resize-y`}
              style={{ minHeight: 72 }}
              value={value.args.join("\n")}
              onChange={(e) => onChange({ ...value, args: e.target.value.split("\n").filter((s) => s.trim() !== "") })}
            />
          </label>
          <p className="mono text-[11px] text-faint">t3 {value.args.join(" ")}</p>
        </>
      );
    case "herdr":
    case "orca":
      return (
        <>
          <label className="block text-[12px] text-muted">
            方法
            <select
              className={`${fieldCls} mt-1`}
              value={value.method}
              onChange={(e) => onChange({ ...value, method: e.target.value })}
            >
              {DEEP_METHODS[value.kind].map((m) => (
                <option key={m.id} value={m.id}>
                  {m.label} · {m.id}
                </option>
              ))}
            </select>
          </label>
          <ParamsField
            kind={value.kind}
            params={value.params}
            onChange={(params) => onChange({ ...value, params })}
          />
        </>
      );
  }
}

/** 绑宏：下拉选一条动作库里的宏（改宏所有绑点同步生效）。 */
function MacroField({
  value,
  onChange,
  macros,
}: {
  value: Extract<Action, { kind: "macro" }>;
  onChange: (a: Action) => void;
  macros?: { id: string; name: string }[];
}) {
  const [list, setList] = useState(macros ?? []);
  useEffect(() => {
    if (macros) { setList(macros); return; }
    void invoke<{ id: string; name: string }[]>("remote_macros_get").then(setList).catch(() => setList([]));
  }, [macros]);
  const current = list.find((m) => m.id === value.id);
  return (
    <div className="space-y-2">
      <label className="block text-[12px] text-muted">
        选择动作
        <select
          className={`${fieldCls} mt-1`}
          value={value.id}
          onChange={(e) => onChange({ ...value, id: e.target.value })}
        >
          <option value="">（还没选）</option>
          {list.map((m) => (
            <option key={m.id} value={m.id}>
              {m.name}
            </option>
          ))}
        </select>
      </label>
      <p className="text-[11px] text-faint">
        {list.length === 0
          ? "动作库还是空的，先在下面「我的动作」里建一条。"
          : current
            ? `已绑「${current.name}」，宏改一次这里同步生效。`
            : "选一条动作；宏库里的动作改了，所有绑它的槽位一起变。"}
      </p>
    </div>
  );
}

/** params 原样透传给上游协议，所以界面只管「这段 JSON 合不合法」。 */
function ParamsField({
  kind,
  params,
  onChange,
}: {
  kind: string;
  params: unknown;
  onChange: (p: unknown) => void;
}) {
  const seed = params === undefined || params === null ? "" : JSON.stringify(params, null, 2);
  const [text, setText] = useState(seed);
  const [bad, setBad] = useState(false);
  // 换了槽 / 换了类型（seed 变了）才重置草稿，否则用户打字会被自己的改动打断。
  useEffect(() => setText(seed), [seed, kind]);

  return (
    <label className="block text-[12px] text-muted">
      params JSON（可留空）
      <textarea
        className={`${fieldCls} mono mt-1 resize-y`}
        style={{ minHeight: 64 }}
        value={text}
        placeholder={'{"direction":"right"}'}
        onChange={(e) => {
          setText(e.target.value);
          const raw = e.target.value.trim();
          if (!raw) {
            setBad(false);
            onChange(null);
            return;
          }
          try {
            onChange(JSON.parse(raw));
            setBad(false);
          } catch {
            setBad(true);
          }
        }}
      />
      {bad && <span className="text-[11px] text-bad">这段 JSON 还不对，保存时后端会拒。</span>}
    </label>
  );
}

/** 快捷键录制：点一下开始，按到的组合当场写回；Esc 取消。 */
function ShortcutFields({
  value,
  onChange,
}: {
  value: Extract<Action, { kind: "shortcut" }>;
  onChange: (a: Action) => void;
}) {
  const [rec, setRec] = useState(false);
  useEffect(() => {
    if (!rec) return;
    const onKey = (e: KeyboardEvent) => {
      e.preventDefault();
      e.stopPropagation();
      if (e.key === "Escape") return setRec(false);
      // 只按修饰键时先不结算，等真正的键。
      if (["Meta", "Control", "Alt", "Shift"].includes(e.key)) return;
      const hit = capture(e);
      if (!hit) return;
      const mods = (e.ctrlKey ? 1 : 0) | (e.shiftKey ? 2 : 0) | (e.altKey ? 4 : 0) | (e.metaKey ? 8 : 0);
      onChange({ kind: "shortcut", key: hit.key, mods });
      setRec(false);
    };
    window.addEventListener("keydown", onKey, true);
    return () => window.removeEventListener("keydown", onKey, true);
  }, [rec, onChange]);

  return (
    <div className="flex flex-wrap items-center gap-2">
      <button
        onClick={() => setRec((v) => !v)}
        className={`flex items-center gap-1.5 rounded-[6px] border px-3 py-1.5 text-[13px] ${
          rec ? "border-accent bg-surface text-accent" : "border-line hover:bg-raised"
        }`}
      >
        <CornerDownLeft className="h-3.5 w-3.5" aria-hidden />
        {rec ? "按下组合键…（Esc 取消）" : fmtAction(value)}
      </button>
      <div className="flex gap-1">
        {MODS.map((m) => (
          <button
            key={m.bit}
            aria-pressed={!!(value.mods & m.bit)}
            title={m.label}
            onClick={() => onChange({ ...value, mods: value.mods ^ m.bit })}
            className={`h-7 w-8 rounded-[6px] border text-[13px] ${
              value.mods & m.bit ? "border-accent bg-surface text-ink" : "border-line text-muted hover:bg-raised"
            }`}
          >
            {m.sym}
          </button>
        ))}
      </div>
    </div>
  );
}
