// 快捷键录制按钮：点一下进入待录，按下的组合键即结果；Esc 取消。
// 「快捷键」动作与聚焦策略的快捷键共用（键码/修饰位图口径与 shortcut.ts 同源）。
import { useEffect, useState } from "react";
import { CornerDownLeft } from "lucide-react";
import { MODS, capture, fmtShortcut } from "./shortcut";

export interface ShortcutValue {
  key: number;
  mods: number;
}

export function ShortcutRec({
  value,
  onChange,
}: {
  value: ShortcutValue | null;
  onChange: (v: ShortcutValue) => void;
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
      onChange({ key: hit.key, mods });
      setRec(false);
    };
    window.addEventListener("keydown", onKey, true);
    return () => window.removeEventListener("keydown", onKey, true);
  }, [rec, onChange]);

  const mods = value?.mods ?? 0;
  return (
    <div className="flex flex-wrap items-center gap-2">
      <button
        type="button"
        onClick={() => setRec((v) => !v)}
        className={`flex items-center gap-1.5 rounded-[6px] border px-3 py-1.5 text-[13px] ${
          rec ? "border-accent bg-surface text-accent" : "border-line hover:bg-raised"
        }`}
      >
        <CornerDownLeft className="h-3.5 w-3.5" aria-hidden />
        {rec ? "按下组合键…（Esc 取消）" : value ? fmtShortcut(value.key, mods) : "录制快捷键"}
      </button>
      <div className="flex gap-1">
        {MODS.map((m) => (
          <button
            key={m.bit}
            type="button"
            aria-pressed={!!(mods & m.bit)}
            title={m.label}
            onClick={() => value && onChange({ ...value, mods: value.mods ^ m.bit })}
            className={`h-7 w-8 rounded-[6px] border text-[13px] ${
              mods & m.bit ? "border-accent bg-surface text-ink" : "border-line text-muted hover:bg-raised"
            }`}
          >
            {m.sym}
          </button>
        ))}
      </div>
    </div>
  );
}