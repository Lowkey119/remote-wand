// 快速面板浮窗：遥控器八键导航的唯一执行面。
// 键位口径与 llm-switch 的 promptKeys 对齐：↑↓ 选条目、←→ 换 tab（环形 + 双发守卫）、
// 确认 = 执行（命令条目两步确认）、Esc 收窗、菜单键（⌥Enter）直送。
// 遥控器按下的键由后端注入成真键盘事件进这个窗口，所以这里只监听 window 键盘。
// S23 贴边圆钮：窗口缩到 44×44 时整面变成一个圆钮，点它展开回记忆几何。
import { useCallback, useEffect, useMemo, useRef, useState } from "react";
import { invoke } from "@tauri-apps/api/core";
import { Magnet, Zap } from "lucide-react";

interface QpItem { t?: string; macro?: string; cmd?: string; confirm?: boolean; action?: unknown }
interface QpTab { key: string; label: string; type: string; sep?: boolean; items?: QpItem[] }

const TAB_DOUBLE_MS = 120;
/** 宽高都不超过它就算贴边圆钮态（圆钮本体 44px，留点余量防舍入）。 */
const PILL_PX = 80;

function title(it: QpItem, nameOf: (id: string) => string): string {
  if (it.macro?.trim()) return `动作 ${nameOf(it.macro)}`;
  if (it.cmd?.trim()) return it.t?.trim() || it.cmd;
  if (it.t?.trim()) return it.t;
  return "—";
}

export function PanelWindow() {
  const [tabs, setTabs] = useState<QpTab[]>([]);
  const [sel, setSel] = useState(0);
  const [hi, setHi] = useState(0);
  const [pending, setPending] = useState<number | null>(null);
  const [status, setStatus] = useState<string | null>(null);
  const [pill, setPill] = useState(false);
  const macroNames = useRef(new Map<string, string>());
  const lastTabAt = useRef(0);

  // 贴边态判定跟窗口尺寸走：后端 collapse 把窗缩到 44×44，这里 resize 一响就换脸。
  useEffect(() => {
    const check = () => setPill(window.innerWidth <= PILL_PX && window.innerHeight <= PILL_PX);
    check();
    window.addEventListener("resize", check);
    return () => window.removeEventListener("resize", check);
  }, []);

  useEffect(() => {
    invoke<{ tabs: QpTab[] }>("remote_quickpanel_get").then((cfg) => setTabs(cfg.tabs ?? [])).catch(() => {});
    invoke<{ id: string; name: string }[]>("remote_macros_get")
      .then((list) => { for (const m of list) macroNames.current.set(m.id, m.name); })
      .catch(() => {});
  }, []);

  const tab = tabs[sel] ?? null;
  const items = useMemo(() => tab?.items ?? [], [tab]);
  const nameOf = useCallback((id: string) => macroNames.current.get(id) ?? id, []);

  const run = useCallback(async (index: number) => {
    if (!tab) return;
    const it = items[index];
    if (!it) return;
    if (it.confirm && pending !== index) {
      setPending(index);
      setStatus("再按一次确认执行这条命令");
      return;
    }
    setPending(null);
    try {
      await invoke("remote_quickpanel_run", { tab: tab.key, index });
      invoke("remote_quickpanel_hide").catch(() => {});
    } catch (e) {
      setStatus(String(e));
    }
  }, [tab, items, pending]);

  useEffect(() => {
    const onKey = (e: KeyboardEvent) => {
      if (e.key === "Escape") { e.preventDefault(); void invoke("remote_quickpanel_hide"); return; }
      if (e.key === "Enter" && e.altKey) { e.preventDefault(); void run(hi); return; }
      if (e.type !== "keydown" || e.repeat === undefined) return;
      switch (e.key) {
        case "ArrowUp": e.preventDefault(); setHi((h) => Math.max(0, h - 1)); setPending(null); break;
        case "ArrowDown": e.preventDefault(); setHi((h) => Math.min(Math.max(items.length - 1, 0), h + 1)); setPending(null); break;
        case "ArrowLeft":
        case "ArrowRight": {
          e.preventDefault();
          if (e.repeat) return;
          const now = Date.now();
          if (now - lastTabAt.current < TAB_DOUBLE_MS) return;
          lastTabAt.current = now;
          const d = e.key === "ArrowRight" ? 1 : -1;
          setSel((s) => (s + d + tabs.length) % Math.max(tabs.length, 1));
          setHi(0);
          setPending(null);
          break;
        }
        case "Enter":
          if (e.repeat) return;
          e.preventDefault();
          void run(hi);
          break;
        default: break;
      }
    };
    window.addEventListener("keydown", onKey);
    return () => window.removeEventListener("keydown", onKey);
  }, [tabs.length, items.length, hi, run]);

  // 贴边态：整面变成一个圆钮，点开还原记忆几何（缩窗由后端 collapse 驱动）。
  if (pill) {
    return (
      <button
        type="button"
        aria-label="展开快速面板"
        title="展开快速面板"
        onClick={() => void invoke("remote_quickpanel_expand").catch(() => {})}
        className="flex h-full w-full items-center justify-center rounded-full bg-accent text-canvas hover:bg-key-hl"
      >
        <Zap className="h-5 w-5" aria-hidden />
      </button>
    );
  }

  return (
    <div className="flex h-full flex-col bg-canvas text-ink">
      <div className="flex shrink-0 items-center gap-1 border-b border-line px-2 py-1.5" role="tablist" aria-label="面板页签">
        {tabs.map((t, i) => (
          <button
            key={t.key}
            role="tab"
            aria-selected={i === sel}
            onClick={() => { setSel(i); setHi(0); setPending(null); }}
            className={`rounded-[6px] px-2 py-0.5 text-[12px] ${i === sel ? "bg-ink text-canvas" : "text-muted hover:bg-raised"}`}
          >
            {t.label || t.key}
          </button>
        ))}
        <span className="ml-auto flex items-center gap-1">
          <button
            type="button"
            aria-label="贴边成圆钮"
            title="贴边"
            onClick={() => void invoke("remote_quickpanel_collapse").catch(() => {})}
            className="rounded p-1 text-faint hover:bg-raised hover:text-ink"
          >
            <Magnet className="h-3.5 w-3.5" aria-hidden />
          </button>
          <span className="text-[11px] text-faint">Esc 收起</span>
        </span>
      </div>
      <ul className="min-h-0 flex-1 overflow-y-auto py-1" aria-label="面板条目">
        {items.length === 0 ? (
          <li className="px-3 py-2 text-[12px] text-faint">这个页签还没有内容，去主窗口「快速面板」里编。</li>
        ) : (
          items.map((it, i) => (
            <li key={i}>
              <button
                onClick={() => void run(i)}
                aria-current={i === hi}
                className={`flex w-full items-center gap-2 px-3 py-1.5 text-left text-[13px] ${i === hi ? "bg-sel-bg text-ink ring-1 ring-sel-ring" : "hover:bg-raised"}`}
              >
                <span className="min-w-0 flex-1 truncate">{title(it, nameOf)}</span>
                {pending === i && <span className="shrink-0 text-[11px] text-warn">待确认</span>}
              </button>
            </li>
          ))
        )}
      </ul>
      {status && <p className="shrink-0 border-t border-line px-3 py-1 text-[11px] text-warn" role="status">{status}</p>}
    </div>
  );
}
