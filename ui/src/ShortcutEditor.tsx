// 快捷键动作编辑器（S28）：真键录制（ShortcutRec）与虚拟键盘/Fn 预设双路——
// 源仓同款口径（FnPicker 页签坞 + 虚拟键盘页），本仓并排进同一个槽位表单。
// 宏编辑的快捷键步骤走的就是这里（MacroBoard 用 ActionEditor），拼组合键一处接入。
import { Keyboard } from "lucide-react";
import { useState } from "react";
import type { Action } from "./action";
import { FnChips } from "./FnChips";
import { ShortcutRec } from "./ShortcutRec";
import { VirtualKeyboard } from "./VirtualKeyboard";
import { useVirtualKeyboard } from "./useVirtualKeyboard";

export function ShortcutEditor({
  value,
  onChange,
}: {
  value: Extract<Action, { kind: "shortcut" }>;
  onChange: (a: Action) => void;
}) {
  const [kbd, setKbd] = useState(false);
  const kb = useVirtualKeyboard((a) => {
    onChange(a);
    setKbd(false);
  });

  return (
    <div className="flex flex-col gap-2">
      <div className="flex flex-wrap items-center gap-2">
        <ShortcutRec
          value={{ key: value.key, mods: value.mods }}
          onChange={(v) => onChange({ kind: "shortcut", ...v })}
        />
        <button
          type="button"
          aria-pressed={kbd}
          onClick={() => (kbd ? kb.close() : setKbd(true))}
          className={`flex items-center gap-1 rounded-[6px] border px-2 py-1.5 text-[13px] ${
            kbd ? "border-accent bg-surface text-ink" : "border-line text-muted hover:bg-raised"
          }`}
        >
          <Keyboard className="h-3.5 w-3.5" aria-hidden />
          虚拟键盘
        </button>
      </div>
      {kbd && (
        <div className="flex flex-col gap-2 overflow-x-auto rounded-[6px] border border-line bg-canvas p-2">
          <VirtualKeyboard
            mods={kb.mods}
            main={kb.main}
            onMod={kb.modClick}
            onMain={kb.stageMain}
            onCommit={kb.commit}
            className="min-w-[1000px]"
          />
          <FnChips onPick={(sc) => onChange({ kind: "shortcut", key: sc.key, mods: sc.mods })} />
        </div>
      )}
    </div>
  );
}