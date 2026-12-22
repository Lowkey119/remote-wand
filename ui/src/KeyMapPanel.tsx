// 按键映射区：实拍遥控器 + 热点圈 + 连线 + 左右键卡（每键三槽）+ 下方动作编辑器。
//
// 键卡按实物左右列排，与图上的热点一一对应：实时按键点亮对应圆圈，
// 选中/悬停键卡与热点互相牵引，连线把两者的关系画出来（已绑槽常显虚线，
// 悬停/选中走高亮实线）。动作仍然只在下方编辑器里改，不在图上造假入口。
import { useCallback, useEffect, useMemo, useRef, useState } from "react";
import { createPortal } from "react-dom";
import {
  ArrowDown,
  ArrowLeft,
  ArrowRight,
  ArrowUp,
  Circle,
  CornerUpLeft,
  Home,
  Menu,
  Minus,
  Mic,
  Plus,
  Power,
  Search,
  Tv,
} from "lucide-react";
import { ActionEditor } from "./ActionEditor";
import { SLOTS, fmtAction, type Action, type KeyMap, type Slot } from "./action";
import { fmtMacro, type Macro } from "./macros";
import { RemoteImage } from "./RemoteImage";

export type KeyInfo = { id: string; label: string };
export type Sel = { key: string; slot: Slot } | null;

const LAYOUT: Record<string, { icon: typeof Circle; col: "l" | "r" }> = {
  power: { icon: Power, col: "l" },
  up: { icon: ArrowUp, col: "l" },
  left: { icon: ArrowLeft, col: "l" },
  back: { icon: CornerUpLeft, col: "l" },
  home: { icon: Home, col: "l" },
  menu: { icon: Menu, col: "l" },
  mic: { icon: Mic, col: "r" },
  ok: { icon: Circle, col: "r" },
  right: { icon: ArrowRight, col: "r" },
  down: { icon: ArrowDown, col: "r" },
  volumeUp: { icon: Plus, col: "r" },
  volumeDown: { icon: Minus, col: "r" },
  tv: { icon: Tv, col: "r" },
};
const iconOf = (id: string) => (LAYOUT[id] ?? { icon: Circle, col: "l" as const }).icon;
const sideOf = (id: string): "l" | "r" => LAYOUT[id]?.col ?? "l";

type Wire = { id: string; d: string; arrow: string; mapped: boolean };

export function KeyMapPanel({
  keys,
  map,
  live,
  held,
  after,
  sel,
  hover,
  onSelect,
  onHover,
  onSlot,
  edit,
  onToggleEdit,
  flashSlot,
  macros,
}: {
  keys: KeyInfo[];
  map: KeyMap;
  live: string | null;
  held: string | null;
  after: string | null;
  sel: Sel;
  hover: string | null;
  onSelect: (s: Sel) => void;
  onHover: (id: string | null) => void;
  onSlot: (key: string, slot: Slot, action: Action | null) => void;
  /** 设置态可编槽，运行态只读展示（Esc 也可退出设置态）。 */
  edit: boolean;
  onToggleEdit: () => void;
  /** 冲突红闪槽 `key:slot`，900ms 后由上层清除。 */
  flashSlot: string | null;
  /** 动作库清单：槽位上的宏引用要显示宏名，弹层里可模糊检索并一键绑定。 */
  macros?: Macro[];
}) {
  const nameOf = (id: string) => macros?.find((m) => m.id === id)?.name ?? id;
  const band = useRef<HTMLDivElement>(null);
  const canvasRef = useRef<HTMLDivElement>(null);
  const svgRef = useRef<SVGSVGElement>(null);
  const cardRefs = useRef(new Map<string, HTMLDivElement>());
  const hotRefs = useRef(new Map<string, HTMLButtonElement>());
  const wireSig = useRef("");
  const [wires, setWires] = useState<Wire[]>([]);
  const [imgTick, setImgTick] = useState(0);
  // 选了槽就把编辑器带进视野：键卡在页面上半屏，编辑器在下方，不滚就看不见改动。
  useEffect(() => {
    if (sel) band.current?.scrollIntoView({ block: "nearest" });
  }, [sel]);

  // 连线几何：两端取键卡/热点的实际框，画布坐标与 SVG 的 viewBox 同源，缩放免疫。
  const draw = useCallback(() => {
    const cv = canvasRef.current;
    const svg = svgRef.current;
    if (!cv || !svg) return;
    const cr = cv.getBoundingClientRect();
    const vb = `0 0 ${cr.width} ${cr.height}`;
    if (svg.getAttribute("viewBox") !== vb) svg.setAttribute("viewBox", vb);
    const out: Wire[] = [];
    for (const k of keys) {
      const card = cardRefs.current.get(k.id);
      const hot = hotRefs.current.get(k.id);
      if (!card || !hot) continue;
      const kr = card.getBoundingClientRect();
      const hr = hot.getBoundingClientRect();
      const slots = map[k.id];
      const left = sideOf(k.id) === "l";
      const y1 = kr.top + kr.height / 2 - cr.top;
      const y2 = hr.top + hr.height / 2 - cr.top;
      const x1 = left ? kr.right - cr.left : kr.left - cr.left;
      const x2 = left ? hr.left - cr.left - 3 : hr.right - cr.left + 3;
      const bend = Math.max(18, Math.abs(x2 - x1) * 0.45);
      const c1 = x1 + (left ? bend : -bend);
      const c2 = x2 - (left ? bend : -bend);
      const tail = x2 - (left ? 8 : -8);
      out.push({
        id: k.id,
        d: `M ${x1} ${y1} C ${c1} ${y1}, ${c2} ${y2}, ${x2} ${y2}`,
        arrow: `M ${tail} ${y2 - 5} L ${x2} ${y2} L ${tail} ${y2 + 5}`,
        mapped: !!slots && SLOTS.some((s) => !!slots[s.id]),
      });
    }
    // 指纹等值就不 setState：这条 effect 挂在 ResizeObserver 上，
    // 每次都给新数组会自激（改布局→RO→setState→再改布局），把窗口点死。
    const sig = JSON.stringify(out);
    if (sig !== wireSig.current) {
      wireSig.current = sig;
      setWires(out);
    }
  }, [keys, map]);

  useEffect(() => {
    const cv = canvasRef.current;
    if (!cv) return;
    let raf = 0;
    const redraw = () => {
      if (raf) return;
      raf = requestAnimationFrame(() => {
        raf = 0;
        draw();
      });
    };
    redraw();
    const ro = new ResizeObserver(redraw);
    ro.observe(cv);
    return () => {
      if (raf) cancelAnimationFrame(raf);
      ro.disconnect();
    };
  }, [draw, imgTick]);

  const lit = (id: string) => held === id || after === id || live === id;
  const col = (side: "l" | "r") => keys.filter((k) => sideOf(k.id) === side);
  const selAction = sel ? (map[sel.key]?.[sel.slot] ?? null) : null;
  const selLabel = sel
    ? `${keys.find((k) => k.id === sel.key)?.label ?? sel.key} · ${SLOTS.find((s) => s.id === sel.slot)?.label}`
    : "";
  const active = hover ?? sel?.key ?? null;

  return (
    <div>
      <div className="mb-3 flex items-center justify-between gap-2">
        <span className="text-[12px] text-muted">
          {edit ? "设置态：点槽改动作，Esc 退出" : "运行态：只跟手高亮，不编辑"}
        </span>
        <button
          type="button"
          onClick={onToggleEdit}
          aria-pressed={edit}
          className={`rounded-[6px] border px-2.5 py-1 text-[12px] transition-colors ${
            edit ? "border-accent bg-surface text-ink" : "border-line text-muted hover:bg-raised"
          }`}
        >
          {edit ? "设置态 · 切运行态" : "运行态 · 切设置态"}
        </button>
      </div>
      <div
        ref={canvasRef}
        className="relative grid items-start gap-4 md:grid-cols-[minmax(0,1fr)_200px_minmax(0,1fr)]"
      >
        <svg ref={svgRef} aria-hidden="true" className="pointer-events-none absolute inset-0 z-0 h-full w-full">
          {wires.map(
            (w) =>
              w.id !== active && w.mapped && (
                <path key={w.id} d={w.d} fill="none" className="stroke-accent/40" strokeWidth={2} strokeDasharray="6 5" />
              ),
          )}
          {wires.map(
            (w) =>
              w.id === active && (
                <g key={w.id} className="stroke-accent">
                  <path d={w.d} fill="none" strokeWidth={3} />
                  <path d={w.arrow} fill="none" strokeWidth={2.5} />
                </g>
              ),
          )}
        </svg>
        <div className="relative z-10 space-y-2">
          {col("l").map((k) => (
            <KeyCard
              key={k.id}
              k={k}
              map={map}
              lit={lit(k.id)}
              sel={sel}
              onSelect={onSelect}
              onHover={onHover}
              regCard={(el) => {
                if (el) cardRefs.current.set(k.id, el);
                else cardRefs.current.delete(k.id);
              }}
              onSlot={onSlot}
              edit={edit}
              flashSlot={flashSlot}
              macroList={macros ?? []}
              nameOf={nameOf}
            />
          ))}
        </div>

        <div className="relative z-10">
          <RemoteImage
            keys={keys}
            sel={sel?.key ?? null}
            hover={hover}
            live={live}
            held={held}
            after={after}
            onSelect={edit ? (id) => onSelect({ key: id, slot: "click" }) : () => {}}
            onHover={onHover}
            regHot={(id, el) => {
              if (el) hotRefs.current.set(id, el);
              else hotRefs.current.delete(id);
            }}
            onMeasure={() => setImgTick((v) => v + 1)}
          />
        </div>

        <div className="relative z-10 space-y-2">
          {col("r").map((k) => (
            <KeyCard
              key={k.id}
              k={k}
              map={map}
              lit={lit(k.id)}
              sel={sel}
              onSelect={onSelect}
              onHover={onHover}
              regCard={(el) => {
                if (el) cardRefs.current.set(k.id, el);
                else cardRefs.current.delete(k.id);
              }}
              onSlot={onSlot}
              edit={edit}
              flashSlot={flashSlot}
              macroList={macros ?? []}
              nameOf={nameOf}
            />
          ))}
        </div>
      </div>

      <div ref={band} className="mt-4 rounded-[8px] border border-line bg-surface p-3">
        {sel && edit ? (
          <ActionEditor
            head={selLabel}
            value={selAction}
            onChange={(a) => onSlot(sel.key, sel.slot, a)}
            onClear={() => onSlot(sel.key, sel.slot, null)}
            macros={macros}
          />
        ) : (
          <p className="text-[12px] text-muted">
            {edit
              ? "点左边或右边的槽位格（或直接点遥控器上的键）选一个槽，这里就能编它的动作。"
              : "运行态只读；点上方「运行态 · 切设置态」即可编辑动作。"}
          </p>
        )}
      </div>
    </div>
  );
}

function KeyCard({
  k,
  map,
  lit,
  sel,
  onSelect,
  onHover,
  regCard,
  onSlot,
  edit,
  flashSlot,
  macroList,
  nameOf,
}: {
  k: KeyInfo;
  map: KeyMap;
  lit: boolean;
  sel: Sel;
  onSelect: (s: Sel) => void;
  onHover: (id: string | null) => void;
  regCard: (el: HTMLDivElement | null) => void;
  onSlot: (key: string, slot: Slot, action: Action | null) => void;
  edit: boolean;
  flashSlot: string | null;
  macroList: Macro[];
  nameOf: (id: string) => string;
}) {
  const Icon = iconOf(k.id);
  const slots = map[k.id] ?? {};
  // 动作库弹层 portal 到 body：键列是层叠上下文，内联浮层会被实物图盖住。
  const [picker, setPicker] = useState<{ slot: Slot; x: number; y: number } | null>(null);
  const [q, setQ] = useState("");
  const searchRef = useRef<HTMLInputElement>(null);
  const kw = q.trim().toLowerCase();
  const hits = useMemo(
    () =>
      kw
        ? macroList.filter(
            (m) => m.name.toLowerCase().includes(kw) || fmtMacro(m).toLowerCase().includes(kw),
          )
        : macroList,
    [macroList, kw],
  );
  const close = useCallback(() => setPicker(null), []);
  useEffect(() => {
    if (!picker) return;
    searchRef.current?.focus();
    const onDown = (e: MouseEvent) => {
      const el = e.target as HTMLElement;
      if (el.closest("[data-macro-picker]") || el.closest("[data-macro-trigger]")) return;
      close();
    };
    const onKey = (e: KeyboardEvent) => {
      if (e.key === "Escape") close();
    };
    document.addEventListener("mousedown", onDown);
    document.addEventListener("keydown", onKey);
    return () => {
      document.removeEventListener("mousedown", onDown);
      document.removeEventListener("keydown", onKey);
    };
  }, [picker, close]);

  const bind = (id: string) => {
    if (!picker) return;
    onSlot(k.id, picker.slot, { kind: "macro", id });
    onSelect(null);
    close();
  };

  return (
    <div
      ref={regCard}
      onMouseEnter={() => onHover(k.id)}
      onMouseLeave={() => onHover(null)}
      className={`rounded-[8px] border bg-canvas p-2 transition-colors ${
        lit ? "border-accent bg-raised" : "border-line"
      }`}
    >
      <div className="mb-1.5 flex items-center gap-1.5 text-[12px] font-medium">
        <Icon className="h-3.5 w-3.5 text-muted" aria-hidden />
        {k.label}
      </div>
      <div className="grid grid-cols-3 gap-1">
        {SLOTS.map((s) => {
          const action = slots[s.id];
          const active = sel?.key === k.id && sel.slot === s.id;
          // 冲突红闪：占用/撞宏/撞快捷键时整格变红 900ms（S22 冲突纪律）。
          const flashing = flashSlot === `${k.id}:${s.id}`;
          return (
            <div
              key={s.id}
              className={`min-w-0 rounded-[6px] border px-1.5 py-1 text-left transition-colors ${
                flashing
                  ? "border-bad bg-surface ring-1 ring-bad"
                  : active
                    ? "border-accent bg-surface ring-1 ring-accent"
                    : action
                      ? "border-line bg-surface hover:bg-raised"
                      : "border-transparent text-faint hover:bg-raised"
              }`}
            >
              <div className="flex items-center justify-between gap-0.5">
                <span className="text-[10px] text-faint">{s.label}</span>
                <button
                  type="button"
                  data-macro-trigger
                  disabled={!edit}
                  aria-label={`从动作库选择 · ${k.label} ${s.label}`}
                  title="从动作库选择"
                  onClick={(e) => {
                    if (picker?.slot === s.id) return close();
                    const r = e.currentTarget.getBoundingClientRect();
                    setQ("");
                    setPicker({
                      slot: s.id,
                      x: Math.max(8, Math.min(r.left, window.innerWidth - 308)),
                      y: Math.max(8, Math.min(r.bottom + 6, window.innerHeight - 280)),
                    });
                  }}
                  className="rounded px-0.5 text-faint hover:bg-canvas hover:text-ink"
                >
                  <Search className="h-3 w-3" aria-hidden />
                </button>
              </div>
              <button
                type="button"
                disabled={!edit}
                onClick={() => onSelect({ key: k.id, slot: s.id })}
                aria-pressed={active}
                title={action ? fmtAction(action, nameOf) : `未绑定 · ${s.label}`}
                className="block w-full truncate text-left text-[11px] text-ink disabled:cursor-default"
              >
                {action ? fmtAction(action, nameOf) : "—"}
              </button>
            </div>
          );
        })}
      </div>
      {picker &&
        createPortal(
          <div
            data-macro-picker
            style={{ left: picker.x, top: picker.y }}
            className="fixed z-50 w-[300px] rounded-[8px] border border-line bg-surface p-2 shadow-lg"
          >
            <label className="relative mb-1.5 block">
              <Search
                className="pointer-events-none absolute left-2 top-1/2 h-3.5 w-3.5 -translate-y-1/2 text-faint"
                aria-hidden
              />
              <input
                ref={searchRef}
                value={q}
                onChange={(e) => setQ(e.target.value)}
                onKeyDown={(e) => {
                  e.stopPropagation();
                  if (e.key === "Enter" && hits[0]) bind(hits[0].id);
                }}
                placeholder="搜动作名或步骤…"
                aria-label="搜索动作库"
                className="w-full rounded-[6px] border border-line bg-canvas py-1 pl-7 pr-2 text-[12px] text-ink focus:border-accent"
              />
            </label>
            <ul className="max-h-44 overflow-y-auto">
              {hits.map((m) => (
                <li key={m.id}>
                  <button
                    type="button"
                    onClick={() => bind(m.id)}
                    className="flex w-full items-baseline gap-2 border-b border-line px-1.5 py-1.5 text-left last:border-b-0 hover:bg-raised"
                  >
                    <span className="shrink-0 text-[12px] text-ink">{m.name}</span>
                    <span className="min-w-0 flex-1 truncate text-[10px] text-faint">{fmtMacro(m)}</span>
                  </button>
                </li>
              ))}
            </ul>
            {hits.length === 0 && <p className="px-1.5 py-2 text-[12px] text-faint">没有匹配的动作</p>}
            <button
              type="button"
              onClick={() => {
                const slot = picker.slot;
                close();
                onSelect({ key: k.id, slot });
              }}
              className="mt-1.5 w-full rounded-[6px] border border-line px-2 py-1 text-[11px] text-muted hover:bg-raised"
            >
              自定义动作…
            </button>
          </div>,
          document.body,
        )}
    </div>
  );
}
