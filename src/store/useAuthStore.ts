import { create } from "zustand";
import { normalizeIpcError, tauriApi } from "../services/tauriApi";
import { flushDrafts } from "../lib/useDraft";
import { useMeetingStore } from "./useMeetingStore";
import type { AuthState, DriveProgressEvent, DrivePullResult, IpcError, MeetLiteEvents, SyncStatus, UiLanguage } from "../types/meeting";

type AuthStore = {
  auth: AuthState | null;
  error: IpcError | null;
  pending: boolean;
  pulling: boolean;
  syncId: string | null;
  progress: DriveProgressEvent | null;
  download: MeetLiteEvents["drive:download-progress"] | null;
  pullResult: DrivePullResult | null;
  load: () => Promise<void>;
  login: (language: UiLanguage) => Promise<void>;
  cancelLogin: () => Promise<void>;
  logout: () => Promise<void>;
  pull: () => Promise<void>;
  sync: (id: string) => Promise<void>;
};

export const useAuthStore = create<AuthStore>((set, get) => ({
  auth: null, error: null, pending: false, pulling: false, syncId: null, progress: null, download: null, pullResult: null,
  async load() {
    set({ pending: true });
    try {
      set({ auth: await tauriApi.googleAuthState(), error: null });
    } catch (error) {
      set({ error: normalizeIpcError(error) });
    } finally {
      set({ pending: false });
    }
  },
  async login(language) {
    if (get().pending || get().pulling || get().syncId) return;
    set({ pending: true, error: null, pullResult: null });
    try {
      set({ auth: await tauriApi.googleLogin(language) });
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
      set({ auth: await tauriApi.googleLogout() });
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
  async sync(id) {
    if (get().pending || get().pulling || get().syncId) return;
    set({ syncId: id, progress: null, error: null });
    try {
      if (!await flushDrafts()) return;
      const result = await tauriApi.driveSync({ meetingId: id });
      applySyncStatus(id, result.status, result.lastSyncedAt);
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
