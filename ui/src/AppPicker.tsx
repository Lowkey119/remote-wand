// 「打开应用」选择器（S27）：点按钮弹系统 .app 选择框（NSOpenPanel，默认定位
// /Applications），装在别处的也能绑。选完由父层写入槽位；取消 = 静默回到按钮。
import { invoke } from "@tauri-apps/api/core";
import { useState } from "react";
import { AppWindow } from "lucide-react";
import type { AppEntry } from "./appfocus";

export function AppPicker({ onPick }: { onPick: (entry: AppEntry) => void }) {
  const [busy, setBusy] = useState(false);
  const [err, setErr] = useState<string | null>(null);

  const browse = async () => {
    setBusy(true);
    setErr(null);
    try {
      const entry = await invoke<AppEntry | null>("remote_app_pick");
      if (entry) onPick(entry);
    } catch (e) {
      setErr(String(e));
    } finally {
      setBusy(false);
    }
  };

  return (
    <div className="flex flex-col gap-1.5">
      <button
        type="button"
        disabled={busy}
        onClick={() => void browse()}
        className="flex items-center justify-center gap-1.5 rounded-[6px] border border-line px-2 py-1.5 text-[13px] text-ink hover:border-accent hover:bg-raised disabled:cursor-wait disabled:text-muted"
      >
        <AppWindow className="h-3.5 w-3.5" aria-hidden />
        {busy ? "等待选择…" : "浏览…"}
      </button>
      {err && <p className="text-[12px] text-bad">{err}</p>}
    </div>
  );
}