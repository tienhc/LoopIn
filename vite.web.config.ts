import { defineConfig, type Plugin } from "vite";
import react from "@vitejs/plugin-react";
import tailwindcss from "@tailwindcss/vite";

function toFsPath(url: URL): string {
  return decodeURIComponent(url.pathname).replace(/^\/([A-Za-z]:)/, "$1");
}

function norm(fsPath: string): string {
  return fsPath.replace(/\\/g, "/").replace(/\/+$/, "");
}

function resolveRelativeFs(importerFile: string, specifier: string): string {
  const cleanImporter = norm(importerFile.split("?")[0]);
  const parts = cleanImporter.split("/");
  parts.pop();
  for (const segment of specifier.split("/")) {
    if (!segment || segment === ".") continue;
    if (segment === "..") parts.pop();
    else parts.push(segment);
  }
  return parts.join("/").replace(/\.(?:tsx?|mts|cts)$/, "");
}

const ROOT_DIR = norm(toFsPath(new URL(".", import.meta.url)));
const WEB_DIR = `${ROOT_DIR}/web`;
const WEB_SRC = `${WEB_DIR}/src`;
const DIST_WEB = `${ROOT_DIR}/dist-web`;

const EXACT_MODULE_ALIASES: Record<string, string> = {
  "@tauri-apps/api/core": `${WEB_SRC}/tauriShim.ts`,
  "@tauri-apps/api/event": `${WEB_SRC}/tauriShim.ts`,
  "@tauri-apps/api/window": `${WEB_SRC}/tauriShim.ts`,
};

const RELATIVE_SRC_ALIASES: Record<string, string> = {
  [`${ROOT_DIR}/src/services/tauriApi`]: `${WEB_SRC}/webApi.ts`,
  [`${ROOT_DIR}/src/services/recorderService`]: `${WEB_SRC}/webRecorder.ts`,
  [`${ROOT_DIR}/src/services/updaterService`]: `${WEB_SRC}/webUpdater.ts`,
  [`${ROOT_DIR}/src/lib/noteImages`]: `${WEB_SRC}/webNoteImages.ts`,
};

function webAliases(): Plugin {
  return {
    name: "loopin-web-aliases",
    enforce: "pre",
    resolveId(source, importer) {
      const exact = EXACT_MODULE_ALIASES[source];
      if (exact) return exact;

      if (importer && source.startsWith(".")) {
        const cleanImporter = norm(importer.split("?")[0]);
        if (!cleanImporter.startsWith(`${WEB_SRC}/`)) {
          const resolved = resolveRelativeFs(cleanImporter, source);
          const mapped = RELATIVE_SRC_ALIASES[resolved];
          if (mapped) return mapped;
        }
      }
      return null;
    },
  };
}

export default defineConfig({
  root: WEB_DIR,
  base: "./",
  envDir: ROOT_DIR,
  publicDir: "public",
  plugins: [webAliases(), react(), tailwindcss()],
  clearScreen: false,
  server: {
    host: true,
    port: 1421,
    strictPort: true,
    fs: { allow: [ROOT_DIR] },
  },
  preview: {
    host: true,
    port: 4173,
  },
  build: {
    outDir: DIST_WEB,
    emptyOutDir: true,
  },
});
