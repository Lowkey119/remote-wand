// 实体键实时联动：remote://key 的 press/release → 五态高亮（held > after > live > hover/sel）。
// 按下即选中该键并亮 700ms；运行态按住全程亮、松手余辉 350ms。
// 口径取自 llm-switch 的 useKeyFlash（只读参考），事件形状用本仓的 {edge,button}。
import { useEffect, useRef, useState } from "react";
import { listen } from "@tauri-apps/api/event";

type KeyEdge = { edge: "press" | "release"; usage: string; button: string | null; profile: string; at: number };

export function useKeyFlash(selectKey: (id: string) => void) {
  const [live, setLive] = useState<string | null>(null);
  const [held, setHeld] = useState<string | null>(null);
  const [after, setAfter] = useState<string | null>(null);
  const liveTimer = useRef(0);
  const afterTimer = useRef(0);
  const selectRef = useRef(selectKey);
  selectRef.current = selectKey;

  useEffect(() => {
    let dead = false;
    let un: (() => void) | undefined;
    void listen<KeyEdge>("remote://key", (e) => {
      if (dead || !e.payload.button) return;
      const id = e.payload.button;
      if (e.payload.edge === "press") {
        selectRef.current(id);
        setLive(id);
        setHeld(id);
        window.clearTimeout(liveTimer.current);
        liveTimer.current = window.setTimeout(() => !dead && setLive(null), 700);
      } else {
        setHeld((h) => (h === id ? null : h));
        setAfter(id);
        window.clearTimeout(afterTimer.current);
        afterTimer.current = window.setTimeout(() => !dead && setAfter(null), 350);
      }
    }).then((f) => (dead ? f() : (un = f)));
    return () => {
      dead = true;
      un?.();
      window.clearTimeout(liveTimer.current);
      window.clearTimeout(afterTimer.current);
    };
    // selectKey 每次渲染换新引用但语义稳定（ref 记账 + 首帧闭包即可），只挂一次。
  }, []);

  return { live, held, after };
}
