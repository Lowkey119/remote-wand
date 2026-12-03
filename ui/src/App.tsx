import { useEffect, useState } from "react";
import { invoke } from "@tauri-apps/api/core";

/** 脚手架占位页：验证 UI ↔ Rust IPC 通路（ping/pong）。真实页面按计划切片进。 */
export default function App() {
  const [pong, setPong] = useState<string>("…");

  useEffect(() => {
    invoke<string>("ping").then(setPong).catch((e) => setPong(`IPC 失败: ${e}`));
  }, []);

  return (
    <main className="p-8">
      <h1 className="text-lg font-semibold">remote-wand</h1>
      <p className="text-sm text-neutral-500">IPC ping → {pong}</p>
    </main>
  );
}
