import { create } from "zustand";
import { normalizeIpcError, tauriApi } from "../services/tauriApi";
import type { IpcError, SettingInput, Settings } from "../types/meeting";

interface SettingsState {
  settings: Settings | null;
  pending: boolean;
  error: IpcError | null;
  load: () => Promise<void>;
  save: (input: SettingInput) => Promise<void>;
}

export const useSettingsStore = create<SettingsState>((set, get) => ({
  settings: null,
  pending: false,
  error: null,
  async load() {
    if (get().pending) return;
    set({ pending: true, error: null });
    try {
      set({ settings: await tauriApi.get_settings() });
    } catch (error) {
      set({ error: normalizeIpcError(error) });
    } finally {
      set({ pending: false });
    }
  },
  async save(input) {
    if (get().pending) return;
    set({ pending: true, error: null });
    try {
      set({ settings: await tauriApi.set_setting(input) });
    } catch (error) {
      set({ error: normalizeIpcError(error) });
    } finally {
      set({ pending: false });
    }
  },
}));
