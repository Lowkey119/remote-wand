// App 聚焦策略编辑器（S27）：挂在「打开应用」表单下方，选完 App 顺手配聚焦。
// 改动即存（没有「保存」钮）：策略只有三个互斥值、延迟是一个数；存失败当场说破。
// 切到「快捷键」还没录组合时先本地挂着等按键，不凭空存一条没组合的策略。
import { invoke } from "@tauri-apps/api/core";
import { useEffect, useState } from "react";
import { Ban, Keyboard, TextCursorInput } from "lucide-react";
import {
  DEFAULT_DELAY_MS,
  MAX_DELAY_MS,
  type AppFocusProfile,
  type FocusStrategy,
} from "./appfocus";
import { ShortcutRec } from "./ShortcutRec";

const TABS: {
  id: FocusStrategy["type"];
  label: string;
  tip: string;
  icon: typeof Ban;
}[] = [
  { id: "none", label: "不聚焦", tip: "只打开 App，不动光标。", icon: Ban },
  {
    id: "ax",
    label: "辅助功能聚焦",
    tip: "用辅助功能把光标送进前台 App 的输入区（同「聚焦输入框」动作）。",
    icon: TextCursorInput,
  },
  {
    id: "shortcut",
    label: "快捷键聚焦",
    tip: "注入一组快捷键，让 App 自己把光标送进输入框（多数聊天 App 自带这种键）。",
    icon: Keyboard,
  },
];

export function AppFocusEditor({
  bundleId,
  appName,
}: {
  bundleId: string;
  appName?: string;
}) {
  const [profile, setProfile] = useState<AppFocusProfile | null>(null);
  const [err, setErr] = useState<string | null>(null);
  const [delayRaw, setDelayRaw] = useState(String(DEFAULT_DELAY_MS));
  const [pendingShortcut, setPendingShortcut] = useState(false);

  useEffect(() => {
    setPendingShortcut(false);
    invoke<AppFocusProfile | null>("remote_app_focus_get", { bundleId })
      .then((p) => {
        setProfile(p);
        setDelayRaw(String(p?.delayMs ?? DEFAULT_DELAY_MS));
      })
      .catch((e) => setErr(String(e)));
  }, [bundleId]);

  const curDelay = () => {
    const n = Number(delayRaw);
    return Number.isFinite(n)
      ? Math.min(Math.max(Math.trunc(n), 0), MAX_DELAY_MS)
      : DEFAULT_DELAY_MS;
  };

  const save = (strategy: FocusStrategy) => {
    const next: AppFocusProfile = { bundleId, strategy, delayMs: curDelay() };
    setProfile(next); // 乐观回显；失败保留改动并说破，不假装存上了。
    invoke("remote_app_focus_set", { def: next })
      .then(() => setErr(null))
      .catch((e) => setErr(String(e)));
  };

  const strategy = profile?.strategy ?? { type: "none" as const };
  const activeType = pendingShortcut ? "shortcut" : strategy.type;
  const shortcutValue =
    strategy.type === "shortcut" ? { key: strategy.key, mods: strategy.mods } : null;

  return (
    <div className="flex flex-col gap-2 rounded-[6px] border border-line bg-surface px-2.5 py-2">
      <p className="text-[12px] text-muted">
        {appName ? `${appName}（${bundleId}）` : bundleId} 的聚焦策略：打开后等一等，再按策略补一次聚焦。
      </p>
      <div className="flex gap-1">
        {TABS.map((t) => (
          <button
            key={t.id}
            type="button"
            title={t.tip}
            aria-pressed={activeType === t.id}
            onClick={() => {
              if (t.id === "shortcut") {
                // 还没录过组合：先挂着等按键，别凭空存一条没组合的策略。
                if (strategy.type !== "shortcut") setPendingShortcut(true);
                return;
              }
              setPendingShortcut(false);
              if (t.id === "none") save({ type: "none" });
              else save({ type: "ax" });
            }}
            className={`flex items-center gap-1 rounded-[6px] border px-2 py-1 text-[12px] ${
              activeType === t.id
                ? "border-accent bg-canvas text-ink"
                : "border-line text-muted hover:bg-raised"
            }`}
          >
            <t.icon className="h-3.5 w-3.5" aria-hidden />
            {t.label}
          </button>
        ))}
      </div>
      {activeType === "shortcut" && (
        <ShortcutRec
          value={shortcutValue}
          onChange={(v) => {
            setPendingShortcut(false);
            save({ type: "shortcut", ...v });
          }}
        />
      )}
      <label className="flex items-center gap-2 text-[12px] text-muted">
        延迟
        <input
          aria-label="延迟（毫秒）"
          className="w-20 rounded-[6px] border border-line bg-canvas px-2 py-1 text-ink focus:border-accent"
          inputMode="numeric"
          value={delayRaw}
          onChange={(e) => setDelayRaw(e.target.value)}
          onBlur={() => {
            setDelayRaw(String(curDelay()));
            save(strategy);
          }}
          onKeyDown={(e) => {
            if (e.key === "Enter") (e.target as HTMLInputElement).blur();
          }}
        />
        ms（上限 {MAX_DELAY_MS}）
      </label>
      {err && <p className="text-[12px] text-bad">聚焦策略保存失败：{err}</p>}
    </div>
  );
}