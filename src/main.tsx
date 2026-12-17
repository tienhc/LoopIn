import { StrictMode } from "react";
import { createRoot } from "react-dom/client";
import { isTauri } from "@tauri-apps/api/core";
import { getCurrentWindow } from "@tauri-apps/api/window";
import { App } from "./App";
import { RecordingHud } from "./components/RecordingHud";
import "./index.css";

const isHudWindow = isTauri() && getCurrentWindow().label === "hud";
const root = document.getElementById("root");
if (root) createRoot(root).render(<StrictMode>{isHudWindow ? <RecordingHud /> : <App />}</StrictMode>);
