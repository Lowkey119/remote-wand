// 快速面板浮窗入口：独立页面，不带主窗口的导航与主题开关。
import { createRoot } from "react-dom/client";
import "./styles.css";
import { PanelWindow } from "./PanelWindow";

createRoot(document.getElementById("root")!).render(<PanelWindow />);
