// 功能芯片组（S28，源仓 FnChips 同口径）：分类虚线分组框摆在键盘下方，
// 点一下 = 直接把该组合填进当前槽位。键码 kVK，展示走 fmtShortcut（与后端注入同口径）。
import { FN_CATEGORIES, type FnCategory, type FnPreset } from "./fnPresets";
import { fmtShortcut } from "./shortcut";

export function FnChips({
  cats = FN_CATEGORIES,
  onPick,
  className = "",
}: {
  cats?: FnCategory[];
  onPick: (sc: FnPreset) => void;
  className?: string;
}) {
  return (
    <div className={`flex flex-wrap gap-2.5 ${className}`}>
      {cats.map((c) => (
        <div
          key={c.name}
          aria-label={c.name}
          className="flex flex-wrap gap-1.5 rounded-[10px] border border-dashed border-line px-3 py-2"
        >
          {c.items.map((it) => (
            <button
              key={`${c.name}-${it.name}`}
              type="button"
              onMouseDown={(e) => e.preventDefault()}
              onClick={() => onPick(it)}
              aria-label={`${c.name}：${it.name} ${fmtShortcut(it.key, it.mods)}`}
              className="flex items-baseline gap-1.5 rounded-md border border-line px-2.5 py-1 text-sm text-ink transition-colors hover:border-accent hover:bg-accent/10"
            >
              {it.name}
              <span className="text-[10px] tabular-nums text-faint">
                {fmtShortcut(it.key, it.mods)}
              </span>
            </button>
          ))}
        </div>
      ))}
    </div>
  );
}