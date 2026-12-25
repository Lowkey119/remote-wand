// 语音坞：hold-to-talk 的现场面板——状态、实时电平波形、定稿文本与三路出口。
// 对齐 llm-switch 语音坞的事件口径（`remote://voice`）：按下开麦、松手定稿、
// 文本注入当前输入框。三路出口（S25b 全量对齐）：系统转写（ATVV 机型走设备麦，
// 无 ATVV 回落 Mac 本机麦）/ 声卡透传（PCM 灌虚拟声卡，用户输入法收流转写）/ 关闭。
// 路 3（网关 ASR）上游已退役、本仓无网关模块，不画假开关。
import { useCallback, useEffect, useState } from "react";
import { invoke } from "@tauri-apps/api/core";
import { listen } from "@tauri-apps/api/event";
import { Mic, MicOff, Settings2 } from "lucide-react";
import type { Notice } from "./MacroBoard";

type Route = "system" | "soundcard" | "off";
interface Settings {
  route: Route;
  /** 路 2：输出设备名；空 = 系统默认输出设备。 */
  device: string | null;
  /** 全局兜底增益（百分比）。 */
  gain: number;
  /** 每台遥控器独立增益（档案 id → 百分比），后端持久化。后端 camelCase：gainByProfile。 */
  gainByProfile?: Record<string, number>;
  /** 路 2：接听的输入法 id（会话开始切过去、收尾还原）。后端 camelCase：imeSource。 */
  imeSource: string | null;
}
interface Snapshot {
  state: "idle" | "listening" | "transcribing" | "injected";
  settings: Settings;
  note: string | null;
  text: string;
  authorized: boolean;
  /** 输出设备清单（路 2 选择器数据源）。 */
  devices: { devices: string[]; default: string };
  /** 绑定档案 id（增益按设备单独调的键；未绑定 = null）。 */
  profile: string | null;
}
interface VoiceEvent { state?: Snapshot["state"]; error?: string; text?: string; partial?: string; level?: number }
interface ImeSource { id: string; name: string }

const LEVELS = 96;
// 增益上限与后端同口径（`voice.rs` 校验 0…3000%）：前端卡在 1000 会让后端允许的
// 1000…3000 区间在界面上够不着——1 代遥控器缺省就是 1000%，顶在滑杆末端等于没法再往上调。
const GAIN_MAX = 3000;
const STATE_TEXT: Record<Snapshot["state"], string> = {
  idle: "待命",
  listening: "聆听中",
  transcribing: "转写中",
  injected: "已上屏",
};
const ROUTE_TEXT: Record<Route, string> = {
  system: "系统转写",
  soundcard: "声卡透传",
  off: "关闭",
};

export function VoiceDock({ onNotice }: { onNotice: (n: Notice) => void }) {
  const [snap, setSnap] = useState<Snapshot | null>(null);
  const [live, setLive] = useState<Snapshot["state"]>("idle");
  const [note, setNote] = useState<string | null>(null);
  const [partial, setPartial] = useState("");
  const [levels, setLevels] = useState<number[]>([]);
  const [imes, setImes] = useState<ImeSource[]>([]);

  const reload = useCallback(() => {
    invoke<Snapshot>("remote_voice_get").then(setSnap).catch((e) => onNotice({ kind: "bad", text: `语音状态读取失败：${e}` }));
  }, [onNotice]);
  useEffect(() => { reload(); }, [reload]);

  // 路 2 才用得上输入法清单：选中声卡透传时取一次（失败不挡面板，只说破）。
  const route = snap?.settings.route ?? "system";
  useEffect(() => {
    if (route !== "soundcard") return;
    invoke<ImeSource[]>("remote_ime_list")
      .then(setImes)
      .catch((e) => onNotice({ kind: "bad", text: `输入法清单读取失败：${e}` }));
  }, [route, onNotice]);

  useEffect(() => {
    const stop = listen<VoiceEvent>("remote://voice", (e) => {
      const p = e.payload;
      if (typeof p.level === "number") {
        const lv0 = p.level;
        setLevels((prev) => [...prev.slice(-(LEVELS - 1)), Math.max(0.02, Math.min(1, lv0 * 3))]);
        return;
      }
      if (typeof p.partial === "string") { setPartial(p.partial); return; }
      setLevels([]);
      setPartial("");
      if (p.state) setLive(p.state);
      setNote(p.error ?? null);
      if (p.state === "injected") onNotice({ kind: "ok", text: "语音已上屏" });
    });
    return () => { void stop.then((f) => f()); };
  }, [onNotice]);

  /** 整份保存：只发改动字段会被后端缺省值洗掉，必须带全量 settings。 */
  const patch = (next: Settings) => {
    setSnap((s) => (s ? { ...s, settings: next } : s));
    invoke<Snapshot>("remote_voice_set", { settings: next })
      .then((saved) => setSnap(saved))
      .catch((e) => { reload(); onNotice({ kind: "bad", text: `语音设置保存失败：${e}` }); });
  };

  const settings = snap?.settings;
  // 增益按档案取：单独调过用单独值；1 代缺省 1000%（与后端 gain_for 同口径）。
  const profile = snap?.profile ?? null;
  const gain = settings
    ? profile
      ? settings.gainByProfile?.[profile] ?? (profile === "xiaomi_gen1" ? 1000 : settings.gain)
      : settings.gain
    : 100;
  const setGain = (v: number) => {
    if (!settings) return;
    const clamped = Math.min(GAIN_MAX, Math.max(0, Math.round(v)));
    patch({
      ...settings,
      gain: clamped,
      gainByProfile: profile
        ? { ...(settings.gainByProfile ?? {}), [profile]: clamped }
        : settings.gainByProfile,
    });
  };
  const imeName = imes.find((i) => i.id === settings?.imeSource)?.name ?? null;

  const listening = live === "listening";
  return (
    <div className="flex h-full min-w-0 flex-col gap-2 rounded-[8px] border border-line bg-surface p-3">
      <div className="flex items-center justify-between gap-2">
        <h3 className="flex items-center gap-1.5 text-[12px] font-semibold">
          <Mic className="h-3.5 w-3.5 text-muted" aria-hidden />语音
        </h3>
        <span className={`text-[12px] ${listening ? "text-ok" : "text-muted"}`} aria-live="polite">{STATE_TEXT[live]}</span>
      </div>

      <div className="flex h-12 items-end gap-px rounded-[6px] border border-line bg-canvas px-2 py-1" aria-hidden>
        {levels.length === 0 ? (
          <span className="w-full self-center text-center text-[11px] text-faint">按住语音键说话，波形会在这里动</span>
        ) : (
          levels.map((lv, i) => (
            <span key={i} className="w-1 rounded-sm bg-accent/70" style={{ height: `${Math.round(lv * 100)}%` }} />
          ))
        )}
      </div>

      {(partial || (snap?.text && live !== "idle")) && (
        <p className="max-h-24 overflow-y-auto text-[12px] text-muted">
          {partial || snap?.text}
        </p>
      )}

      {note && <p className="text-[12px] text-bad">{note}</p>}
      {!snap?.authorized && route === "system" && (
        <p className="text-[12px] text-warn">还没授权语音识别（系统设置 → 隐私与安全性 → 语音识别），第一次按住会弹授权窗。</p>
      )}

      {route === "soundcard" && settings && (
        <div className="flex flex-col gap-2 rounded-[6px] border border-line bg-canvas p-2">
          <label className="flex items-center gap-2 text-[12px]">
            <span className="shrink-0 text-muted">输出设备</span>
            <select
              value={settings.device ?? ""}
              onChange={(e) => patch({ ...settings, device: e.target.value || null })}
              className="min-w-0 flex-1 rounded-[6px] border border-line bg-surface px-2 py-1 text-[12px] focus:border-accent"
            >
              <option value="">默认输出设备（虚拟声卡请选 BlackHole 2ch）</option>
              {snap?.devices.devices.map((d) => (
                <option key={d} value={d}>
                  {d}{d === snap.devices.default ? "（系统默认）" : ""}
                </option>
              ))}
            </select>
          </label>
          <label className="flex items-center gap-2 text-[12px]">
            <span className="shrink-0 text-muted">输入法</span>
            <select
              value={settings.imeSource ?? ""}
              onChange={(e) => patch({ ...settings, imeSource: e.target.value || null })}
              className="min-w-0 flex-1 rounded-[6px] border border-line bg-surface px-2 py-1 text-[12px] focus:border-accent"
            >
              <option value="">不指定（音频只进声卡，没人转写）</option>
              {imes.map((i) => (
                <option key={i.id} value={i.id}>{i.name}</option>
              ))}
            </select>
            <button
              onClick={() => void invoke("remote_ime_open_settings").catch(() => {})}
              title="打开系统「键盘 → 输入法」设置（增删与启用入口）"
              aria-label="打开系统输入法设置"
              className="shrink-0 rounded-[6px] border border-line p-1.5 text-muted hover:bg-raised"
            >
              <Settings2 className="h-3.5 w-3.5" aria-hidden />
            </button>
          </label>
          {settings.imeSource && !imeName && (
            <p className="text-[12px] text-warn">配置的输入法不在本机清单里（可能没启用），音频进了声卡也没人接。</p>
          )}
          <label className="flex items-center gap-2 text-[12px]">
            <span className="shrink-0 text-muted">增益</span>
            <input
              type="range" min={0} max={GAIN_MAX} step={10} value={gain}
              onChange={(e) => setGain(Number(e.target.value))}
              aria-label="输出增益（百分比）"
              className="min-w-0 flex-1 accent-accent"
            />
            <span className="w-12 shrink-0 text-right tabular-nums text-muted">{gain}%</span>
          </label>
          <p className="text-[11px] text-faint">
            配了输入法时语音键改写为硬件 Fn：按住即触发输入法语音，松手定稿；遥控器麦克风经声卡透传给输入法。
          </p>
        </div>
      )}

      <div className="mt-auto flex items-center gap-2">
        <div role="radiogroup" aria-label="语音出口" className="flex gap-1">
          {(["system", "soundcard", "off"] as const).map((r) => (
            <button
              key={r}
              role="radio"
              aria-checked={route === r}
              onClick={() => settings && patch({ ...settings, route: r })}
              className={`rounded-[6px] border px-2 py-0.5 text-[12px] ${route === r ? "border-accent bg-surface text-accent" : "border-line text-muted hover:bg-raised"}`}
            >
              {ROUTE_TEXT[r]}
            </button>
          ))}
        </div>
        <span className="ml-auto flex gap-1">
          <button
            onClick={() => void invoke("remote_voice_press").catch((e) => onNotice({ kind: "bad", text: `开麦失败：${e}` }))}
            disabled={route === "off" || listening}
            title="模拟按住语音键（真遥控器按下语音键效果相同）"
            className="rounded-[6px] border border-line p-1.5 text-muted hover:bg-raised disabled:text-faint"
          >
            <Mic className="h-3.5 w-3.5" aria-hidden />
          </button>
          <button
            onClick={() => void invoke("remote_voice_release").catch(() => {})}
            disabled={!listening}
            title="模拟松开语音键"
            className="rounded-[6px] border border-line p-1.5 text-muted hover:bg-raised disabled:text-faint"
          >
            <MicOff className="h-3.5 w-3.5" aria-hidden />
          </button>
        </span>
      </div>
    </div>
  );
}