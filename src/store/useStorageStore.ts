import { create } from "zustand";
import { tauriApi } from "../services/tauriApi";
import type { StorageInfo } from "../types/meeting";

interface StorageState {
  info: StorageInfo | null;
  load: () => Promise<void>;
}

export const useStorageStore = create<StorageState>((set) => ({
  info: null,
  async load() {
    try {
      set({ info: await tauriApi.getStorageInfo() });
    } catch {
      // Ignore outside Tauri or transient errors; openLocalStorage still resolves on demand.
    }
  },
}));
