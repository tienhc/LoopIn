import { create } from "zustand";
import { normalizeIpcError, tauriApi } from "../services/tauriApi";
import { flushDrafts } from "../lib/useDraft";
import { useMeetingStore } from "./useMeetingStore";
import { useSettingsStore } from "./useSettingsStore";
import type {
  AuthState, DriveFolder, DriveProgressEvent, DrivePullResult, IpcError,
  LoopInEvents, SyncStatus, UiLanguage,
} from "../types/meeting";

type SyncOptions = {
  targetFolderId: string | null;
  targetFolderName: string | null;
  saveAsDefault: boolean;
};

type AuthStore = {
  auth: AuthState | null;
  targetFolder: DriveFolder | null;
  error: IpcError | null;
  pending: boolean;
  pulling: boolean;
  syncId: string | null;
  progress: DriveProgressEvent | null;
  download: LoopInEvents["drive:download-progress"] | null;
  pullResult: DrivePullResult | null;
  load: () => Promise<void>;
  loadTargetFolder: () => Promise<void>;
  setTargetFolder: (folder: DriveFolder | null) => Promise<void>;
  login: (language: UiLanguage) => Promise<void>;
  cancelLogin: () => Promise<void>;
  logout: () => Promise<void>;
  pull: () => Promise<void>;
  sync: (id: string, options?: SyncOptions) => Promise<void>;
};

export const useAuthStore = create<AuthStore>((set, get) => ({
  auth: null, targetFolder: null, error: null, pending: false, pulling: false, syncId: null,
  progress: null, download: null, pullResult: null,
  async load() {
    set({ pending: true });
    try {
      const auth = await tauriApi.googleAuthState();
      set({ auth, error: null });
      if (auth.status === "signed_in") {
        await get().loadTargetFolder();
        if (auth.geminiReady) {
          try {
            const settingsStore = useSettingsStore.getState();
            const current = settingsStore.settings;
            if (current) {
              if (current.aiProvider !== "gemini") {
                const hasAiKey = current.aiProvider === "custom"
                  ? current.summaryEndpoint !== null && await tauriApi.hasApiKey({ provider: "custom" })
                  : await tauriApi.hasApiKey({ provider: current.aiProvider });
                if (!hasAiKey) {
                  await settingsStore.save({ key: "ai_provider", value: "gemini" });
                }
              }
              if (current.whisperProvider !== "gemini") {
                const hasWhisperKey = await tauriApi.hasApiKey({ provider: current.whisperProvider });
                if (!hasWhisperKey) {
                  await settingsStore.save({ key: "whisper_provider", value: "gemini" });
                }
              }
            }
          } catch {
            // Keep Google sign-in successful even if provider auto-switch fails.
          }
        }
      } else {
        set({ targetFolder: null });
      }
    } catch (error) {
      set({ error: normalizeIpcError(error) });
    } finally {
      set({ pending: false });
    }
  },
  async loadTargetFolder() {
    try {
      const targetFolder = await tauriApi.driveGetTargetFolder();
      set({ targetFolder });
    } catch {
      // Ignore if signed out or transient; sync falls back cleanly.
    }
  },
  async setTargetFolder(folder) {
    const saved = await tauriApi.driveSetTargetFolder({
      folderId: folder?.id ?? null,
      folderName: folder?.name ?? null,
    });
    set({ targetFolder: saved });
  },
  async login(language) {
    if (get().pending || get().pulling || get().syncId) return;
    set({ pending: true, error: null, pullResult: null });
    try {
      const auth = await tauriApi.googleLogin(language);
      set({ auth });
      if (auth.status === "signed_in") {
        await get().loadTargetFolder();
        if (auth.geminiReady) {
          try {
            const settingsStore = useSettingsStore.getState();
            const current = settingsStore.settings;
            if (current) {
              if (current.aiProvider !== "gemini") {
                const hasAiKey = current.aiProvider === "custom"
                  ? current.summaryEndpoint !== null && await tauriApi.hasApiKey({ provider: "custom" })
                  : await tauriApi.hasApiKey({ provider: current.aiProvider });
                if (!hasAiKey) {
                  await settingsStore.save({ key: "ai_provider", value: "gemini" });
                }
              }
              if (current.whisperProvider !== "gemini") {
                const hasWhisperKey = await tauriApi.hasApiKey({ provider: current.whisperProvider });
                if (!hasWhisperKey) {
                  await settingsStore.save({ key: "whisper_provider", value: "gemini" });
                }
              }
            }
          } catch {
            // Keep Google sign-in successful even if provider auto-switch fails.
          }
        }
      }
      const { refresh, reloadSelected } = useMeetingStore.getState();
      await Promise.all([refresh(), reloadSelected()]);
    } catch (error) {
      const failure = normalizeIpcError(error);
      if (failure.messageKey !== "cancelled") set({ error: failure });
    } finally {
      set({ pending: false });
    }
  },
  async cancelLogin() {
    try {
      await tauriApi.googleCancelLogin();
    } catch (error) {
      set({ error: normalizeIpcError(error) });
    }
  },
  async logout() {
    if (get().pending || get().pulling || get().syncId) return;
    set({ pending: true, error: null, pullResult: null });
    try {
      set({ auth: await tauriApi.googleLogout(), targetFolder: null });
    } catch (error) {
      set({ error: normalizeIpcError(error) });
    } finally {
      set({ pending: false });
    }
  },
  async pull() {
    if (get().pending || get().pulling || get().syncId) return;
    set({ pulling: true, error: null, pullResult: null, download: null });
    try {
      if (!await flushDrafts()) return;
      set({ pullResult: await tauriApi.drivePull() });
      await useMeetingStore.getState().refresh();
    } catch (error) {
      set({ error: normalizeIpcError(error) });
    } finally {
      set({ pulling: false, download: null });
    }
  },
  async sync(id, options) {
    if (get().pending || get().pulling || get().syncId) return;
    set({ syncId: id, progress: null, error: null });
    try {
      if (!await flushDrafts()) return;
      const result = await tauriApi.driveSync({
        meetingId: id,
        targetFolderId: options?.targetFolderId ?? null,
        targetFolderName: options?.targetFolderName ?? null,
        saveAsDefault: options?.saveAsDefault ?? false,
      });
      applySyncStatus(id, result.status, result.lastSyncedAt);
      if (options?.saveAsDefault) {
        await get().loadTargetFolder();
      }
    } catch (error) {
      set({ error: normalizeIpcError(error) });
    } finally {
      set({ syncId: null, progress: null });
      const { refresh, reloadSelected } = useMeetingStore.getState();
      await Promise.all([refresh(), reloadSelected()]);
    }
  },
}));

export function applySyncStatus(id: string, status: SyncStatus, lastSyncedAt?: number) {
  useMeetingStore.setState(({ items, selected }) => ({
    items: items.map((item) => item.meeting.id === id
      ? { ...item, meeting: { ...item.meeting, syncStatus: status } } : item),
    selected: selected?.card.id === id
      ? { ...selected, card: { ...selected.card, syncStatus: status }, lastSyncedAt: lastSyncedAt ?? selected.lastSyncedAt }
      : selected,
  }));
}
