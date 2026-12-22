// 语音坞：hold-to-talk 的现场面板——状态、实时电平波形、定稿文本与出口选择。
// 对齐 llm-switch 语音坞的事件口径（`remote://voice`）：按下开麦、松手定稿、
// 文本注入当前输入框；本机只核实了路 1（系统转写），其余出口不画假开关。
import { useCallback, useEffect, useState } from "react";
import { invoke } from "@tauri-apps/api/core";
import { listen } from "@tauri-apps/api/event";
import { Mic, MicOff } from "lucide-react";
import type { Notice } from "./MacroBoard";

type Route = "system" | "off";
interface Snapshot {
  state: "idle" | "listening" | "transcribing" | "injected";
  settings: { route: Route };
  note: string | null;
  text: string;
  authorized: boolean;
}
interface VoiceEvent { state?: Snapshot["state"]; error?: string; text?: string; partial?: string; level?: number }

const LEVELS = 96;
const STATE_TEXT: Record<Snapshot["state"], string> = {
  idle: "待命",
  listening: "聆听中",
  transcribing: "转写中",
  injected: "已上屏",
};

export function VoiceDock({ onNotice }: { onNotice: (n: Notice) => void }) {
  const [snap, setSnap] = useState<Snapshot | null>(null);
  const [live, setLive] = useState<Snapshot["state"]>("idle");
  const [note, setNote] = useState<string | null>(null);
  const [partial, setPartial] = useState("");
  const [levels, setLevels] = useState<number[]>([]);

  const reload = useCallback(() => {
    invoke<Snapshot>("remote_voice_get").then(setSnap).catch((e) => onNotice({ kind: "bad", text: `语音状态读取失败：${e}` }));
  }, [onNotice]);
  useEffect(() => { reload(); }, [reload]);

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

  const route = snap?.settings.route ?? "system";
  const patch = (next: Route) => {
    setSnap((s) => (s ? { ...s, settings: { ...s.settings, route: next } } : s));
    invoke<Snapshot>("remote_voice_set", { settings: { route: next } })
      .then((saved) => setSnap(saved))
      .catch((e) => { reload(); onNotice({ kind: "bad", text: `语音设置保存失败：${e}` }); });
  };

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
      {!snap?.authorized && route !== "off" && (
        <p className="text-[12px] text-warn">还没授权语音识别（系统设置 → 隐私与安全性 → 语音识别），第一次按住会弹授权窗。</p>
      )}

      <div className="mt-auto flex items-center gap-2">
        <div role="radiogroup" aria-label="语音出口" className="flex gap-1">
          {(["system", "off"] as const).map((r) => (
            <button
              key={r}
              role="radio"
              aria-checked={route === r}
              onClick={() => patch(r)}
              className={`rounded-[6px] border px-2 py-0.5 text-[12px] ${route === r ? "border-accent bg-surface text-accent" : "border-line text-muted hover:bg-raised"}`}
            >
              {r === "system" ? "系统转写" : "关闭"}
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
