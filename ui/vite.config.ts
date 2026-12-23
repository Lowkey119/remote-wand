import { defineConfig } from "vite";
import react from "@vitejs/plugin-react";
import tailwindcss from "@tailwindcss/vite";

// Tauri expects a fixed dev port (see src-tauri/tauri.conf.json).
export default defineConfig({
  plugins: [react(), tailwindcss()],
  clearScreen: false,
  server: { port: 1431, strictPort: true },
  envPrefix: ["VITE_", "TAURI_ENV_"],
  build: {
    target: "es2021",
    outDir: "dist",
    rollupOptions: {
      // 主窗口 + 快速面板浮窗 + 鼠标模式 HUD 三个入口；Tauri 用 quickpanel.html / modehud.html 建浮窗。
      input: {
        main: "index.html",
        quickpanel: "quickpanel.html",
        modehud: "modehud.html",
      },
    },
  },
});
