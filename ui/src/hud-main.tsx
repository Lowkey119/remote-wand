// 鼠标模式全局 HUD 入口（S13b）：屏幕正中央一个大图标示当前模式，无文字。
// 远距离操作看不见托盘，切换瞬间弹大字置顶窗，2s 自动隐（Rust 侧 mode.rs 收口）。
// 动态窗收不到事件广播，挂载后轮询 remote_mouse_hud_state（源仓同款口径）。
import { createRoot } from "react-dom/client";
import { useEffect, useState } from "react";
import { invoke } from "@tauri-apps/api/core";
import { Keyboard, Mouse } from "lucide-react";
import "./styles.css";

function HudWindow() {
  const [on, setOn] = useState<boolean | null>(null);
  useEffect(() => {
    const poll = () =>
      void invoke<boolean>("remote_mouse_hud_state")
        .then(setOn)
        .catch(() => {});
    poll();
    const id = window.setInterval(poll, 300);
    return () => window.clearInterval(id);
  }, []);
  const Icon = on === true ? Mouse : Keyboard;
  return (
    <div className="flex h-full w-full items-center justify-center">
      <Icon className="h-[26rem] w-[26rem] text-key-hl" aria-hidden="true" />
    </div>
  );
}

createRoot(document.getElementById("root")!).render(<HudWindow />);