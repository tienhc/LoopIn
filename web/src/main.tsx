import { StrictMode } from "react";
import { createRoot } from "react-dom/client";
import "./mobile.css";
import { WebShell } from "./WebShell";

if (import.meta.env.PROD && "serviceWorker" in navigator) {
  window.addEventListener("load", () => {
    void navigator.serviceWorker.register("./sw.js").catch(() => {});
  });
}

const root = document.getElementById("root");
if (root) createRoot(root).render(<StrictMode><WebShell /></StrictMode>);
