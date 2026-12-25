import { useCallback, useEffect, useMemo, useRef, useState } from "react";
import { invoke } from "@tauri-apps/api/core";
import { listen } from "@tauri-apps/api/event";
import {
  Archive,
  Clock,
  Keyboard,
  Monitor,
  Moon,
  MousePointer2,
  RotateCcw,
  Save,
  ShieldCheck,
  Sparkles,
  Sun,
  Trash2,
} from "lucide-react";
import { KeyMapPanel, type KeyInfo, type Sel } from "./KeyMapPanel";
import { MacroBoard } from "./MacroBoard";
import { QuickPanelBoard } from "./QuickPanelBoard";
import { VoiceDock } from "./VoiceDock";
import type { Macro } from "./macros";
import { useKeyFlash } from "./useKeyFlash";
import { SLOTS, boundCount, parseMap, serializeMap, setSlot, type Action, type Slot } from "./action";

type Status = {
  state: "scanning" | "connected" | "blocked";
  profile: string | null;
  display: string | null;
  mode: string;
  pointer: string;
  detail: string | null;
};
type KeyEdge = { edge: "press" | "release"; usage: string; button: string | null; profile: string; at: number };
type Perm = { id: string; label: string; granted: boolean; impact: string };
type MappingFile = { raw: string; path: string; exists: boolean };
type FrontTable = { front: string | null; bundle: string | null; table: string };
type Timing = { doubleMs: number; longMs: number };
type Scheme = { name: string; path: string; keys: number | null };
/** 遥控器全局快捷键与自动隐藏（S29）：形状与后端 `remote::hotkeys` 一一对应。 */
type RemoteHotkeys = { panel: string; mouse: string; voice: string; typing: string; autohideSec: number };
const HOTKEY_ROWS = [
  ["panel", "快速面板显隐"],
  ["mouse", "鼠标模式切换"],
  ["voice", "语音按住说话"],
  ["typing", "打字模式"],
] as const;
/** BLE 身份与遥测（S24）：形状与后端 `remote::ble` 一一对应。 */
type BleDevice = {
  id: string;
  name: string | null;
  model: string | null;
  connected: boolean;
  profile: string | null;
  supported: boolean;
};
type BleInfo = { bound: BleDevice | null; candidates: BleDevice[]; battery: number | null };
type Notice = { kind: "ok" | "bad"; text: string } | null;

const STATUS_TEXT: Record<Status["state"], string> = {
  scanning: "正在查找遥控器",
  connected: "已接管",
  blocked: "设备打不开",
};
const MAX_KEYS = 80;
const THEME_KEY = "remote-wand.theme";
type ThemePref = "system" | "light" | "dark";
const THEMES: { id: ThemePref; label: string; icon: typeof Sun }[] = [
  { id: "system", label: "跟随系统", icon: Monitor },
  { id: "light", label: "浅色", icon: Sun },
  { id: "dark", label: "深色", icon: Moon },
];
const TABS = [
  { id: "map", label: "按键映射", icon: Keyboard },
  { id: "actions", label: "动作库", icon: Sparkles },
  { id: "schemes", label: "预存方案", icon: Archive },
  { id: "timing", label: "键时序", icon: Clock },
  { id: "device", label: "设备与授权", icon: ShieldCheck },
] as const;
type Tab = (typeof TABS)[number]["id"];

export default function App() {
  const [theme, setTheme] = useState<ThemePref>(
    () => (localStorage.getItem(THEME_KEY) as ThemePref) || "system",
  );
  const [tab, setTab] = useState<Tab>("map");
  const [status, setStatus] = useState<Status | null>(null);
  const [perms, setPerms] = useState<Perm[]>([]);
  const [keyInfos, setKeyInfos] = useState<KeyInfo[]>([]);
  const [edges, setEdges] = useState<KeyEdge[]>([]);
  const [hover, setHover] = useState<string | null>(null);
  const [mapping, setMapping] = useState<MappingFile | null>(null);
  const [front, setFront] = useState<FrontTable | null>(null);
  const [raw, setRaw] = useState("");
  const [table, setTable] = useState<string | null>(null);
  const [view, setView] = useState<"form" | "json">("form");
  const [sel, setSel] = useState<Sel>(null);
  const [edit, setEdit] = useState(true);
  const editRef = useRef(edit);
  editRef.current = edit;
  const [flash, setFlash] = useState<string | null>(null);
  const flashTimer = useRef(0);
  const [timing, setTiming] = useState<Timing | null>(null);
  const [mouseStep, setMouseStep] = useState<number | null>(null);
  const [hotkeys, setHotkeys] = useState<RemoteHotkeys | null>(null);
  const [promptMode, setPromptMode] = useState<string | null>(null);
  const commitHotkeys = useCallback(() => {
    if (!hotkeys) return;
    invoke<RemoteHotkeys>("remote_hotkeys_set", { settings: hotkeys })
      .then(setHotkeys)
      .catch((e) => setNotice({ kind: "bad", text: `快捷键保存失败：${e}` }));
  }, [hotkeys]);
  useEffect(() => {
    invoke<RemoteHotkeys>("remote_hotkeys_get")
      .then(setHotkeys)
      .catch((e) => setNotice({ kind: "bad", text: `快捷键读取失败：${e}` }));
    invoke<{ mode: string }>("remote_prompt_get")
      .then((s) => setPromptMode(s.mode))
      .catch((e) => setNotice({ kind: "bad", text: `注入方式读取失败：${e}` }));
  }, []);
  const [schemes, setSchemes] = useState<Scheme[]>([]);
  const [schemeName, setSchemeName] = useState("");
  const [macros, setMacros] = useState<Macro[]>([]);
  const [dockMode, setDockMode] = useState<"macros" | "panel">("macros");
  const [notice, setNotice] = useState<Notice>(null);
  const [saving, setSaving] = useState(false);
  const [ble, setBle] = useState<BleInfo | null>(null);
  const [scanning, setScanning] = useState(false);
  const { live, held, after } = useKeyFlash(
    useCallback((id: string) => {
      // 运行态只读展示：实体键只走高亮，不把编辑器拽出来。
      if (editRef.current) setSel({ key: id, slot: "click" });
    }, []),
  );
  useEffect(() => {
    const onKey = (e: KeyboardEvent) => {
      if (e.key === "Escape" && !e.defaultPrevented && editRef.current) {
        setEdit(false);
        setSel(null);
      }
    };
    window.addEventListener("keydown", onKey);
    return () => window.removeEventListener("keydown", onKey);
  }, []);
  useEffect(() => () => window.clearTimeout(flashTimer.current), []);

  const parsed = useMemo(() => parseMap(raw), [raw]);
  const dirty = mapping !== null && raw !== mapping.raw;

  /* ── 主题：偏好存本地，系统档跟着系统走 ───────────────────────── */
  useEffect(() => {
    const media = window.matchMedia("(prefers-color-scheme: dark)");
    const paint = () => {
      const dark = theme === "dark" || (theme === "system" && media.matches);
      document.documentElement.dataset.theme = dark ? "dark" : "light";
      document.documentElement.style.colorScheme = dark ? "dark" : "light";
    };
    paint();
    localStorage.setItem(THEME_KEY, theme);
    media.addEventListener("change", paint);
    return () => media.removeEventListener("change", paint);
  }, [theme]);

  /* ── 提示条：三秒自己走，不留在屏幕上积灰 ─────────────────────── */
  useEffect(() => {
    if (!notice) return;
    const t = window.setTimeout(() => setNotice(null), 3000);
    return () => window.clearTimeout(t);
  }, [notice]);

  const loadTable = useCallback((bundle: string | null) => {
    invoke<MappingFile>("remote_mapping", { bundle })
      .then((m) => {
        setMapping(m);
        setRaw(m.raw);
        setSel(null);
      })
      .catch((e) => setNotice({ kind: "bad", text: `读取映射表失败：${e}` }));
  }, []);

  const reloadPerms = useCallback(() => {
    invoke<Perm[]>("remote_perms").then(setPerms).catch(() => setPerms([]));
  }, []);
  const reloadSchemes = useCallback(() => {
    invoke<Scheme[]>("remote_schemes").then(setSchemes).catch(() => setSchemes([]));
  }, []);
  const reloadMacros = useCallback(() => {
    invoke<Macro[]>("remote_macros_get").then(setMacros).catch(() => setMacros([]));
  }, []);
  const reloadBle = useCallback(() => {
    invoke<BleInfo>("remote_ble_info").then(setBle).catch(() => {});
  }, []);

  /* ── BLE 设备管理（S24）：扫描 → 绑定 → 断开；电量/型号靠 remote://ble 事件刷新 ── */
  const scanBle = useCallback(() => {
    setScanning(true);
    invoke<BleDevice[]>("remote_scan")
      .then(reloadBle)
      .catch((e) => setNotice({ kind: "bad", text: `扫描失败：${e}` }))
      .finally(() => setScanning(false));
  }, [reloadBle]);
  const connectBle = useCallback(
    (id: string) => {
      invoke<BleDevice>("remote_connect", { id })
        .then((d) => {
          setNotice({
            kind: "ok",
            text: `已绑定${d.model ? ` ${d.model}` : ""}${d.name ? `（${d.name}）` : ""}，型号与电量随后自动刷新`,
          });
          return reloadBle();
        })
        .catch((e) => setNotice({ kind: "bad", text: `连接失败：${e}` }));
    },
    [reloadBle],
  );
  const disconnectBle = useCallback(() => {
    const id = ble?.bound?.id;
    if (!id) return;
    invoke("remote_disconnect", { id })
      .then(() => {
        setNotice({ kind: "ok", text: "已断开并解绑；按遥控器电源键可重新连接" });
        return reloadBle();
      })
      .catch((e) => setNotice({ kind: "bad", text: `断开失败：${e}` }));
  }, [ble, reloadBle]);

  useEffect(() => {
    invoke<Status>("remote_status").then(setStatus).catch(() => {});
    invoke<KeyInfo[]>("remote_keys").then(setKeyInfos).catch(() => {});
    invoke<Timing>("remote_timing").then(setTiming).catch(() => {});
    invoke<number>("remote_mouse_step").then(setMouseStep).catch(() => {});
    invoke<FrontTable>("remote_front").then(setFront).catch(() => {});
    loadTable(null);
    reloadPerms();
    reloadSchemes();
    reloadMacros();
    reloadBle();
  }, [loadTable, reloadPerms, reloadSchemes, reloadMacros, reloadBle]);

  useEffect(() => {
    const stop = [
      listen<Status>("remote://status", (e) => setStatus(e.payload)),
      listen<FrontTable>("remote://front", (e) => setFront(e.payload)),
      listen<BleInfo>("remote://ble", (e) => setBle(e.payload)),
      listen<KeyEdge>("remote://key", (e) => {
        setEdges((prev) => [e.payload, ...prev].slice(0, MAX_KEYS));
      }),
    ];
    return () => stop.forEach((p) => void p.then((f) => f()));
  }, []);

  /* ── 映射表：表单与 JSON 两个视图共用同一份草稿 ────────────────── */
  const commit = useCallback((next: ReturnType<typeof parseMap>["map"]) => setRaw(serializeMap(next)), []);

  // 槽位冲突预检（S22）：占用/同宏/同快捷键撞了就红闪 900ms 拒绝，后端整份再兜底。
  const blinkSlot = useCallback((at: string) => {
    setFlash(at);
    window.clearTimeout(flashTimer.current);
    flashTimer.current = window.setTimeout(() => setFlash(null), 900);
  }, []);
  const setSlotAction = useCallback(
    (key: string, slot: Slot, action: Action | null) => {
      const map = parsed.map;
      const at = `${key}:${slot}`;
      if (action) {
        if (map[key]?.[slot]) {
          blinkSlot(at);
          setNotice({ kind: "bad", text: "这个槽已绑了动作，先清掉再绑" });
          return;
        }
        for (const [kid, slots] of Object.entries(map)) {
          for (const s of SLOTS) {
            const v = slots[s.id];
            if (!v) continue;
            const hit =
              (action.kind === "macro" && v.kind === "macro" && v.id === action.id) ||
              (action.kind === "shortcut" &&
                v.kind === "shortcut" &&
                v.key === action.key &&
                v.mods === action.mods);
            if (hit) {
              blinkSlot(at);
              const what =
                action.kind === "macro"
                  ? `动作「${macros.find((m) => m.id === action.id)?.name ?? action.id}」`
                  : "同一快捷键";
              const keyLabel = keyInfos.find((k) => k.id === kid)?.label ?? kid;
              setNotice({ kind: "bad", text: `${what}已绑在 ${keyLabel}·${s.label}，先解开再绑` });
              return;
            }
          }
        }
      }
      commit(setSlot(map, key, slot, action));
    },
    [parsed.map, commit, blinkSlot, macros, keyInfos],
  );

  const save = useCallback(async () => {
    if (parsed.error) {
      setNotice({ kind: "bad", text: parsed.error });
      return;
    }
    setSaving(true);
    try {
      const n = await invoke<number>("remote_mapping_save", { raw, bundle: table });
      setMapping({ ...mapping!, raw });
      setNotice({ kind: "ok", text: `已保存并生效，共 ${n} 个键` });
      invoke<FrontTable>("remote_front").then(setFront).catch(() => {});
    } catch (e) {
      setNotice({ kind: "bad", text: `保存失败：${e}` });
    } finally {
      setSaving(false);
    }
  }, [parsed.error, raw, table, mapping]);

  const switchTable = useCallback(
    (bundle: string | null) => {
      if (bundle === table) return;
      // 切表会重读文件，未保存的改动就这么没了——拦住，让用户自己先落盘。
      if (dirty) {
        setNotice({ kind: "bad", text: "当前这张表有未保存的改动，先保存或重新读取再切表" });
        return;
      }
      setTable(bundle);
      loadTable(bundle);
    },
    [table, dirty, loadTable],
  );

  const appBundle = table ?? front?.bundle ?? null;
  const appLabel = table && table !== front?.bundle ? table : (front?.front ?? front?.bundle ?? "");

  /* ── 预存方案 ───────────────────────────────────────────────── */
  const saveScheme = useCallback(async () => {
    const name = schemeName.trim();
    if (!name) return setNotice({ kind: "bad", text: "先给方案起个名字" });
    try {
      await invoke("remote_scheme_save", { name, raw });
      setSchemeName("");
      reloadSchemes();
      setNotice({ kind: "ok", text: `方案「${name}」已存好` });
    } catch (e) {
      setNotice({ kind: "bad", text: `存方案失败：${e}` });
    }
  }, [schemeName, raw, reloadSchemes]);

  const applyScheme = useCallback(
    async (name: string) => {
      try {
        const file = await invoke<MappingFile>("remote_scheme_load", { name });
        const n = await invoke<number>("remote_mapping_save", { raw: file.raw, bundle: table });
        loadTable(table);
        setNotice({ kind: "ok", text: `方案「${name}」已应用到${table ? "专属表" : "默认表"}，共 ${n} 个键` });
      } catch (e) {
        setNotice({ kind: "bad", text: `应用方案失败：${e}` });
      }
    },
    [table, loadTable],
  );

  const saveTiming = useCallback(
    async (t: Timing) => {
      try {
        setTiming(await invoke<Timing>("remote_timing_set", { doubleMs: t.doubleMs, longMs: t.longMs }));
        setNotice({ kind: "ok", text: "判定窗已生效" });
      } catch (e) {
        setNotice({ kind: "bad", text: `保存失败：${e}` });
      }
    },
    [],
  );

  const labelOf = useCallback(
    (id: string | null) => (id ? (keyInfos.find((k) => k.id === id)?.label ?? id) : "未知键"),
    [keyInfos],
  );

  return (
    <div className="min-h-full">
      <header className="sticky top-0 z-10 border-b border-line bg-canvas/95 backdrop-blur">
        <div className="mx-auto flex max-w-[1180px] flex-wrap items-center gap-x-6 gap-y-2 px-6 py-3">
          <h1 className="text-[15px] font-semibold tracking-tight">remote-wand</h1>
          <nav className="flex flex-wrap gap-1" aria-label="页面">
            {TABS.map((t) => {
              const Icon = t.icon;
              return (
                <button
                  key={t.id}
                  onClick={() => setTab(t.id)}
                  aria-current={tab === t.id}
                  className={`flex items-center gap-1.5 rounded-[6px] px-2.5 py-1 text-[12px] transition-colors ${
                    tab === t.id ? "bg-ink text-canvas" : "text-muted hover:bg-raised"
                  }`}
                >
                  <Icon className="h-3.5 w-3.5" aria-hidden />
                  {t.label}
                </button>
              );
            })}
          </nav>
          <div className="ml-auto flex items-center gap-4">
            <div className="flex gap-0.5" role="group" aria-label="主题">
              {THEMES.map((t) => {
                const Icon = t.icon;
                return (
                  <button
                    key={t.id}
                    onClick={() => setTheme(t.id)}
                    aria-pressed={theme === t.id}
                    title={t.label}
                    className={`rounded-[6px] border p-1.5 transition-colors ${
                      theme === t.id ? "border-accent bg-surface text-accent" : "border-line text-muted hover:bg-raised"
                    }`}
                  >
                    <Icon className="h-3.5 w-3.5" aria-hidden />
                  </button>
                );
              })}
            </div>
            <DeviceStatus status={status} />
          </div>
        </div>
      </header>

      <main className="mx-auto max-w-[1180px] px-6 pb-16">
        {tab === "map" && (
          <Section
            title="映射表"
            sub={
              parsed.error
                ? parsed.error
                : `已绑 ${boundCount(parsed.map)} 个槽 · 默认表打底，专属表按键整体覆盖`
            }
            action={
              <div className="flex flex-wrap items-center gap-2">
                {appBundle && (
                  <div className="flex gap-1" role="group" aria-label="编辑哪张映射表">
                    <Seg active={table === null} onClick={() => switchTable(null)}>
                      默认表
                    </Seg>
                    <Seg active={table === appBundle} onClick={() => switchTable(appBundle)}>
                      {appLabel} 专属表
                    </Seg>
                  </div>
                )}
                <div className="flex gap-1" role="group" aria-label="视图">
                  <Seg active={view === "form"} onClick={() => setView("form")}>
                    表单
                  </Seg>
                  <Seg active={view === "json"} onClick={() => setView("json")}>
                    JSON
                  </Seg>
                </div>
                {dirty && <span className="text-[12px] text-warn">未保存</span>}
                <Button onClick={() => loadTable(table)}>
                  <RotateCcw className="h-3.5 w-3.5" aria-hidden />
                  重新读取
                </Button>
                <Button primary disabled={saving || !dirty} onClick={save}>
                  <Save className="h-3.5 w-3.5" aria-hidden />
                  {saving ? "保存中" : "保存"}
                </Button>
              </div>
            }
          >
            {view === "form" ? (
              parsed.error ? (
                <p className="rounded-[6px] border border-bad/40 bg-surface px-3 py-2 text-[12px] text-bad">
                  当前草稿解析不了，先切到 JSON 视图修好，或点「重新读取」放弃改动。
                </p>
              ) : (
                <KeyMapPanel
                  keys={keyInfos}
                  map={parsed.map}
                  live={live}
                  held={held}
                  after={after}
                  sel={sel}
                  hover={hover}
                  onSelect={setSel}
                  onHover={setHover}
                  onSlot={setSlotAction}
                  edit={edit}
                  onToggleEdit={() => {
                    if (edit) setSel(null);
                    setEdit((v) => !v);
                  }}
                  flashSlot={flash}
                  macros={macros}
                />
              )
            ) : (
              <textarea
                aria-label="映射表 JSON"
                spellCheck={false}
                value={raw}
                onChange={(e) => setRaw(e.target.value)}
                className="mono w-full resize-y rounded-[6px] border border-line bg-surface px-3 py-2 text-ink leading-relaxed focus:border-accent"
                style={{ minHeight: 360, tabSize: 2 }}
              />
            )}
            <div className="mt-2 flex flex-wrap gap-x-6 gap-y-1 text-[12px] text-faint">
              {mapping && (
                <span title={mapping.path}>
                  {mapping.exists ? "已存在" : "尚未创建"} · {mapping.path}
                </span>
              )}
              {front && (
                <span title={front.table}>
                  生效中 · 前台 {front.front ?? "读不到"} · {front.table.split("/").pop()}
                </span>
              )}
            </div>
          </Section>
        )}

        {tab === "actions" && (
          <Section
            title="动作库"
            sub="把常用组合步骤存成动作，映射表里按槽引用；快速面板是另一套可唤起的小面板"
            action={
              <div className="flex flex-wrap items-center gap-2">
                <div role="group" aria-label="动作库档位" className="flex gap-1">
                  <Seg active={dockMode === "macros"} onClick={() => setDockMode("macros")}>我的动作</Seg>
                  <Seg active={dockMode === "panel"} onClick={() => setDockMode("panel")}>快速面板</Seg>
                </div>
                <Button onClick={() => void invoke("remote_quickpanel_toggle").catch(() => {})}>
                  浮窗预览
                </Button>
              </div>
            }
          >
            {dockMode === "macros" ? (
              <MacroBoard onNotice={setNotice} onChanged={reloadMacros} />
            ) : (
              <QuickPanelBoard macros={macros} onNotice={setNotice} />
            )}
          </Section>
        )}

        {tab === "schemes" && (
          <Section title="预存方案" sub="整表快照：换场景一键覆盖当前这张表">
            <div className="flex flex-wrap items-center gap-2">
              <input
                className="w-56 rounded-[6px] border border-line bg-canvas px-2 py-1 text-ink focus:border-accent"
                placeholder="方案名（如 herdr 深灶）"
                value={schemeName}
                onChange={(e) => setSchemeName(e.target.value)}
              />
              <Button primary onClick={saveScheme}>
                <Archive className="h-3.5 w-3.5" aria-hidden />
                把当前表存为方案
              </Button>
              <span className="text-[12px] text-faint">
                当前编辑：{table ? `${appLabel} 专属表` : "默认表"}
              </span>
            </div>
            {schemes.length === 0 ? (
              <p className="mt-4 text-[12px] text-muted">还没有方案。把表配好一个场景后存一份，之后随时一键换回来。</p>
            ) : (
              <ul className="mt-4 divide-y divide-line rounded-[6px] border border-line">
                {schemes.map((s) => (
                  <li key={s.path} className="flex flex-wrap items-center gap-3 px-3 py-2 text-[12px]">
                    <span className="font-medium">{s.name}</span>
                    <span className="text-faint">{s.keys === null ? "读坏了" : `${s.keys} 个键`}</span>
                    <span className="mono min-w-0 flex-1 truncate text-faint" title={s.path}>
                      {s.path}
                    </span>
                    <Button onClick={() => applyScheme(s.name)}>应用到当前表</Button>
                    <button
                      onClick={() =>
                        void invoke("remote_scheme_delete", { name: s.name })
                          .then(reloadSchemes)
                          .catch((e) => setNotice({ kind: "bad", text: `删除失败：${e}` }))
                      }
                      title={`删除 ${s.name}`}
                      className="rounded-[6px] border border-line p-1.5 text-muted hover:bg-raised hover:text-bad"
                    >
                      <Trash2 className="h-3.5 w-3.5" aria-hidden />
                    </button>
                  </li>
                ))}
              </ul>
            )}
          </Section>
        )}

        {tab === "timing" && (
          <Section title="键时序" sub="手势判定窗是身体差异：手快的人按出双击，手慢的人按成长按">
            <div className="grid gap-6 md:grid-cols-2">
              <div className="space-y-4">
                {timing && (
                  <>
                    <Slider
                      label="双击窗"
                      hint="松开后再等这么久，没有第二次按下就结算成单击"
                      min={120}
                      max={800}
                      value={timing.doubleMs}
                      onChange={(doubleMs) => setTiming({ ...timing, doubleMs })}
                    />
                    <Slider
                      label="长按阈值"
                      hint="按住到点即判长按，不等松开"
                      min={300}
                      max={1500}
                      value={timing.longMs}
                      onChange={(longMs) => setTiming({ ...timing, longMs })}
                    />
                    <Button primary onClick={() => timing && saveTiming(timing)}>
                      <Save className="h-3.5 w-3.5" aria-hidden />
                      保存判定窗
                    </Button>
                  </>
                )}
              </div>
              <div>
                <div className="mb-2 flex items-center justify-between">
                  <h3 className="text-[12px] font-semibold">实时按键</h3>
                  {edges.length > 0 && <Button onClick={() => setEdges([])}>清空</Button>}
                </div>
                <KeyLog edges={edges} labelOf={labelOf} />
              </div>
            </div>
          </Section>
        )}

        {tab === "device" && (
          <div className="grid gap-x-10 md:grid-cols-2">
            <Section title="授权" action={<Button onClick={reloadPerms}>重新检测</Button>}>
              <ul className="space-y-3">
                {perms.map((p) => (
                  <li key={p.id}>
                    <div className="flex items-center justify-between gap-3">
                      <span className="font-medium">{p.label}</span>
                      {p.granted ? (
                        <span className="text-[12px] text-ok">已授予</span>
                      ) : (
                        <button
                          className="rounded-[6px] border border-line px-2 py-0.5 text-[12px] text-ink hover:bg-raised"
                          onClick={() => void invoke("remote_perm_open", { id: p.id }).catch(() => {})}
                        >
                          打开设置
                        </button>
                      )}
                    </div>
                    {!p.granted && <p className="mt-1 text-[12px] text-muted">{p.impact}</p>}
                  </li>
                ))}
                {perms.length === 0 && <li className="text-[12px] text-muted">读不到授权状态。</li>}
              </ul>
            </Section>

            <Section title="设备">
              <dl className="space-y-2 text-[12px]">
                <Row k="型号" v={status?.display ?? "—"} />
                <Row k="档案" v={status?.profile ?? "—"} />
                <Row
                  k="电量"
                  v={ble?.battery != null ? `${ble.battery}%` : ble?.bound ? "未读到" : "—"}
                />
                <Row
                  k="BLE 绑定"
                  v={
                    ble?.bound
                      ? `${ble.bound.profile ?? "未知档案"}${ble.bound.model ? ` · ${ble.bound.model}` : ""} · ${ble.bound.connected ? "已连接" : "未连接"}`
                      : "未绑定"
                  }
                />
                <Row
                  k="占用方式"
                  v={
                    status?.mode === "exclusive"
                      ? "独占（未绑键由我们回注）"
                      : status?.mode === "shared"
                        ? "共享（未绑键系统照常收，绑了槽的键在 HID 层禁用）"
                        : "未打开"
                  }
                />
                <Row k="接管键数" v={`${boundCount(parsed.map)} 个槽`} />
              </dl>
              <div className="mt-3 rounded-[6px] border border-line bg-surface px-3 py-2">
                <div className="flex items-center justify-between gap-3">
                  <span className="text-[12px] text-muted">BLE 身份与电量（扫描需要系统蓝牙授权）</span>
                  <Button onClick={scanBle} disabled={scanning}>
                    {scanning ? "扫描中…" : "扫描遥控器"}
                  </Button>
                </div>
                {ble && ble.candidates.length > 0 && (
                  <ul className="mt-2 space-y-1">
                    {ble.candidates.map((c) => (
                      <li key={c.id} className="flex items-center gap-2 text-[12px]">
                        <span className="min-w-0 flex-1 truncate">
                          {c.name ?? c.id.slice(0, 8)}
                          {c.model ? ` · ${c.model}` : ""}
                        </span>
                        {!c.supported && (
                          <span className="shrink-0 rounded bg-raised px-1.5 py-0.5 text-[10px] text-warn">未验证</span>
                        )}
                        {c.connected ? (
                          <span className="shrink-0 text-ok">已连接</span>
                        ) : (
                          <button
                            type="button"
                            onClick={() => connectBle(c.id)}
                            className="shrink-0 rounded border border-line px-2 py-0.5 hover:bg-raised"
                          >
                            连接并绑定
                          </button>
                        )}
                      </li>
                    ))}
                  </ul>
                )}
                {ble?.bound && (
                  <div className="mt-2 flex justify-end">
                    <button
                      type="button"
                      onClick={disconnectBle}
                      className="rounded border border-line px-2 py-0.5 text-[12px] text-muted hover:bg-raised hover:text-ink"
                    >
                      断开并解绑
                    </button>
                  </div>
                )}
              </div>
              <div className="mt-4 flex items-center justify-between gap-3 rounded-[6px] border border-line bg-surface px-3 py-2">
                <span className="flex items-center gap-2 text-[12px]">
                  <MousePointer2 className="h-3.5 w-3.5 text-muted" aria-hidden />
                  方向键当前
                  <b>{status?.pointer === "mouse" ? "鼠标模式" : "导航模式"}</b>
                </span>
                <Button
                  onClick={() =>
                    void invoke<string>("remote_pointer_mode", { to: "toggle" })
                      .then((p) => setStatus((s) => (s ? { ...s, pointer: p } : s)))
                      .catch((e) => setNotice({ kind: "bad", text: `切换失败：${e}` }))
                  }
                >
                  切成{status?.pointer === "mouse" ? "导航" : "鼠标"}
                </Button>
              </div>
              <div className="mt-2 flex items-center gap-3 rounded-[6px] border border-line bg-surface px-3 py-2 text-[12px]">
                <span className="flex items-center gap-2">
                  <MousePointer2 className="h-3.5 w-3.5 text-muted" aria-hidden />
                  指针步长
                </span>
                <input
                  type="number"
                  min={1}
                  max={100}
                  className="w-20 rounded-[6px] border border-line bg-canvas px-2 py-1 text-ink focus:border-accent"
                  value={mouseStep ?? ""}
                  onChange={(e) =>
                    setMouseStep(e.target.value === "" ? null : Number(e.target.value))
                  }
                  onBlur={() =>
                    void invoke<number>("remote_mouse_step_set", { step: mouseStep })
                      .then(setMouseStep) // 回有效值：越界被截到 1…100
                      .catch((e) => setNotice({ kind: "bad", text: `步长保存失败：${e}` }))
                  }
                  onKeyDown={(e) => e.key === "Enter" && e.currentTarget.blur()}
                />
                <span className="text-faint">
                  方向键每次移动像素；按住渐快、2 倍封顶（1…100）
                </span>
              </div>
              {status?.detail && (
                <p className="mt-3 rounded-[6px] bg-surface px-3 py-2 text-[12px] text-muted">{status.detail}</p>
              )}
            </Section>
            <div className="md:col-span-2">
              <Section title="语音" sub="按住遥控器语音键开麦：系统转写注入输入框，或经虚拟声卡透传给输入法；语音键是专用键，不参与映射">
                <div className="max-w-[460px]">
                  <VoiceDock onNotice={setNotice} />
                </div>
              </Section>
            </div>
            <div className="md:col-span-2">
              <Section
                title="遥控器设置"
                sub="四个可自定义全局快捷键 + 快速面板自动隐藏；回车或失焦即提交，组合被占用时后端回人话错并保留旧键"
              >
                <div className="flex max-w-[560px] flex-col gap-2">
                  {HOTKEY_ROWS.map(([key, label]) => (
                    <div
                      key={key}
                      className="flex items-center gap-3 rounded-[6px] border border-line bg-surface px-3 py-2 text-[12px]"
                    >
                      <span className="w-28 shrink-0">{label}</span>
                      <input
                        aria-label={label}
                        className="min-w-0 flex-1 rounded-[6px] border border-line bg-canvas px-2 py-1 text-ink focus:border-accent"
                        value={hotkeys?.[key] ?? ""}
                        onChange={(e) =>
                          setHotkeys((h) => (h ? { ...h, [key]: e.target.value } : h))
                        }
                        onBlur={() => void commitHotkeys()}
                        onKeyDown={(e) => e.key === "Enter" && e.currentTarget.blur()}
                      />
                    </div>
                  ))}
                  <div className="flex items-center gap-3 rounded-[6px] border border-line bg-surface px-3 py-2 text-[12px]">
                    <span className="w-28 shrink-0">面板自动隐藏</span>
                    <input
                      type="number"
                      min={0}
                      max={300}
                      aria-label="面板自动隐藏"
                      className="w-20 rounded-[6px] border border-line bg-canvas px-2 py-1 text-ink focus:border-accent"
                      value={hotkeys?.autohideSec ?? ""}
                      onChange={(e) =>
                        setHotkeys((h) =>
                          h
                            ? {
                                ...h,
                                autohideSec: e.target.value === "" ? 0 : Number(e.target.value),
                              }
                            : h,
                        )
                      }
                      onBlur={() => void commitHotkeys()}
                      onKeyDown={(e) => e.key === "Enter" && e.currentTarget.blur()}
                    />
                    <span className="text-faint">秒（0 = 不自动隐藏，上限 300）</span>
                  </div>
                  <div className="flex items-center gap-3 rounded-[6px] border border-line bg-surface px-3 py-2 text-[12px]">
                    <span className="w-28 shrink-0">注入方式</span>
                    <select
                      aria-label="注入方式"
                      className="rounded-[6px] border border-line bg-canvas px-2 py-1 text-[12px] focus:border-accent"
                      value={promptMode ?? "insert"}
                      onChange={(e) =>
                        void invoke<{ mode: string }>("remote_prompt_set", { mode: e.target.value })
                          .then((s) => setPromptMode(s.mode))
                          .catch((e) => setNotice({ kind: "bad", text: `注入方式保存失败：${e}` }))
                      }
                    >
                      <option value="insert">光标处插入</option>
                      <option value="replace">整段替换</option>
                    </select>
                    <span className="text-faint">整段替换 = 先全选再注入；提示词历史在面板 prompts 页签回显</span>
                  </div>
                </div>
              </Section>
            </div>
          </div>
        )}
      </main>

      {notice && (
        <div
          role="status"
          aria-live="polite"
          className={`fixed bottom-4 left-1/2 -translate-x-1/2 rounded-[6px] border px-4 py-2 text-[12px] shadow-sm ${
            notice.kind === "ok" ? "border-ok/40 bg-surface text-ok" : "border-bad/40 bg-surface text-bad"
          }`}
        >
          {notice.text}
        </div>
      )}
    </div>
  );
}

function DeviceStatus({ status }: { status: Status | null }) {
  const state = status?.state ?? "scanning";
  const tone = state === "connected" ? "text-ok" : state === "blocked" ? "text-bad" : "text-muted";
  const dot = state === "connected" ? "bg-ok" : state === "blocked" ? "bg-bad" : "bg-faint";
  return (
    <div aria-live="polite" className="flex min-w-0 items-center gap-2 text-[12px]">
      <span className={`h-2 w-2 shrink-0 rounded-full ${dot}`} />
      <span className={`shrink-0 font-medium ${tone}`}>{STATUS_TEXT[state]}</span>
      {status?.display && <span className="truncate text-muted">{status.display}</span>}
    </div>
  );
}

function KeyLog({ edges, labelOf }: { edges: KeyEdge[]; labelOf: (id: string | null) => string }) {
  if (edges.length === 0) {
    return <p className="text-[12px] text-muted">还没收到按键。按一下遥控器，边沿会立刻出现在这里。</p>;
  }
  return (
    <ul className="tnum max-h-[320px] divide-y divide-line overflow-y-auto rounded-[6px] border border-line">
      {edges.map((k, i) => (
        <li key={`${k.at}-${i}`} className="flex items-baseline gap-3 px-3 py-1.5 text-[12px]">
          <span className="text-faint">{new Date(k.at).toLocaleTimeString("zh-CN", { hour12: false })}</span>
          <span className="w-14 shrink-0 font-medium">{labelOf(k.button)}</span>
          <span className={k.edge === "press" ? "text-ok" : "text-faint"}>{k.edge === "press" ? "按下" : "释放"}</span>
          <span className="ml-auto text-faint">
            {i + 1 < edges.length ? `${k.at - edges[i + 1].at} ms` : "—"}
          </span>
          <span className="mono w-14 text-right text-faint">{k.usage}</span>
        </li>
      ))}
    </ul>
  );
}

function Slider({
  label,
  hint,
  min,
  max,
  value,
  onChange,
}: {
  label: string;
  hint: string;
  min: number;
  max: number;
  value: number;
  onChange: (v: number) => void;
}) {
  return (
    <label className="block text-[12px]">
      <span className="flex items-baseline justify-between">
        <b>{label}</b>
        <span className="tnum text-muted">{value} ms</span>
      </span>
      <input
        type="range"
        min={min}
        max={max}
        step={10}
        value={value}
        onChange={(e) => onChange(Number(e.target.value))}
        className="mt-1 w-full accent-[var(--c-accent)]"
      />
      <span className="text-faint">{hint}</span>
    </label>
  );
}

function Section({
  title,
  sub,
  action,
  children,
}: {
  title: string;
  sub?: string;
  action?: React.ReactNode;
  children: React.ReactNode;
}) {
  return (
    <section className="border-t border-line py-5">
      <div className="mb-3 flex flex-wrap items-end justify-between gap-4">
        <div>
          <h2 className="text-[13px] font-semibold">{title}</h2>
          {sub && <p className="mt-0.5 text-[12px] text-muted">{sub}</p>}
        </div>
        {action}
      </div>
      {children}
    </section>
  );
}

function Seg({ children, active, onClick }: { children: React.ReactNode; active: boolean; onClick: () => void }) {
  return (
    <button
      onClick={onClick}
      aria-pressed={active}
      className={`rounded-[6px] border px-2 py-0.5 text-[12px] transition-colors ${
        active ? "border-transparent bg-ink text-canvas" : "border-line bg-canvas text-muted hover:bg-raised"
      }`}
    >
      {children}
    </button>
  );
}

function Row({ k, v }: { k: string; v: string }) {
  return (
    <div className="flex items-baseline justify-between gap-3">
      <dt className="text-faint">{k}</dt>
      <dd className="truncate text-right">{v}</dd>
    </div>
  );
}

function Button({
  children,
  onClick,
  primary,
  disabled,
}: {
  children: React.ReactNode;
  onClick: () => void;
  primary?: boolean;
  disabled?: boolean;
}) {
  return (
    <button
      onClick={onClick}
      disabled={disabled}
      className={`flex items-center gap-1.5 rounded-[6px] border px-3 py-1 text-[12px] transition-colors disabled:cursor-not-allowed ${
        primary
          ? "border-transparent bg-ink text-canvas hover:opacity-90 disabled:border-line disabled:bg-canvas disabled:text-faint"
          : "border-line bg-canvas text-ink hover:bg-raised disabled:text-faint"
      }`}
    >
      {children}
    </button>
  );
}
