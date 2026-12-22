import { getVersion } from "@tauri-apps/api/app";
import { relaunch } from "@tauri-apps/plugin-process";
import { check } from "@tauri-apps/plugin-updater";
import { isIosBuild } from "../lib/platform";

export type UpdateProgress =
  | { phase: "downloading"; percent: number | null }
  | { phase: "installing"; percent: 100 };

export interface PendingUpdate {
  version: string;
  downloadAndInstall: (onProgress: (progress: UpdateProgress) => void) => Promise<void>;
  close: () => Promise<void>;
}

export interface UpdaterService {
  isSupported: () => boolean;
  getVersion: () => Promise<string>;
  check: () => Promise<PendingUpdate | null>;
  relaunch: () => Promise<void>;
}

export function isUpdaterSupported(): boolean {
  return !isIosBuild && typeof window !== "undefined" && "__TAURI_INTERNALS__" in window;
}

export const updaterService: UpdaterService = {
  isSupported: isUpdaterSupported,
  async getVersion() {
    if (!isUpdaterSupported()) return "";
    return await getVersion();
  },
  async check() {
    if (!isUpdaterSupported()) return null;
    const update = await check();
    if (!update) return null;
    return {
      version: update.version,
      async downloadAndInstall(onProgress) {
        let total: number | null = null;
        let downloaded = 0;
        await update.downloadAndInstall((event) => {
          if (event.event === "Started") {
            total = typeof event.data.contentLength === "number" && event.data.contentLength > 0
              ? event.data.contentLength
              : null;
            downloaded = 0;
            onProgress({ phase: "downloading", percent: total !== null ? 0 : null });
          } else if (event.event === "Progress") {
            downloaded += event.data.chunkLength;
            const percent = total !== null
              ? Math.max(0, Math.min(100, Math.round((downloaded / total) * 100)))
              : null;
            onProgress({ phase: "downloading", percent });
          } else if (event.event === "Finished") {
            onProgress({ phase: "installing", percent: 100 });
          }
        });
      },
      close: () => update.close(),
    };
  },
  async relaunch() {
    if (!isUpdaterSupported()) return;
    await relaunch();
  },
};
