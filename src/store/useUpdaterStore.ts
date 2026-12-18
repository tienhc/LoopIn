import { create } from "zustand";
import { flushDrafts } from "../lib/useDraft";
import { useRecorder } from "../services/recorderService";
import { updaterService, type PendingUpdate, type UpdaterService } from "../services/updaterService";

export type UpdaterStatus =
  | "idle"
  | "checking"
  | "available"
  | "up_to_date"
  | "downloading"
  | "installing"
  | "error";

export type UpdaterErrorKey = "busyRecording" | "noRelease" | "failed";

export interface UpdaterDeps {
  service: UpdaterService;
  isRecordingBusy: () => boolean;
  flushDrafts: () => Promise<boolean>;
}

export interface UpdaterState {
  currentVersion: string | null;
  status: UpdaterStatus;
  availableVersion: string | null;
  progress: number | null;
  dismissedVersion: string | null;
  errorKey: UpdaterErrorKey | null;
  loadVersion: () => Promise<void>;
  check: (options?: { silent?: boolean }) => Promise<void>;
  install: (options?: { busy?: boolean }) => Promise<void>;
  dismiss: () => void;
}

function classifyCheckError(error: unknown): UpdaterErrorKey {
  const raw = error instanceof Error ? error.message : String(error);
  const lower = raw.toLowerCase();
  if (lower.includes("404") || lower.includes("valid release json")) {
    return "noRelease";
  }
  return "failed";
}

export function createUpdaterStore(deps: UpdaterDeps = {
  service: updaterService,
  isRecordingBusy: () => useRecorder.getState().status !== "idle",
  flushDrafts,
}) {
  let pending: PendingUpdate | null = null;
  let checkingInFlight = false;

  const closePending = (target: PendingUpdate | null) => {
    if (!target) return;
    void target.close().catch(() => {});
  };

  return create<UpdaterState>((set, get) => ({
    currentVersion: null,
    status: "idle",
    availableVersion: null,
    progress: null,
    dismissedVersion: null,
    errorKey: null,

    async loadVersion() {
      if (!deps.service.isSupported()) return;
      try {
        const version = await deps.service.getVersion();
        if (version) set({ currentVersion: version });
      } catch {
        // Ignore version lookup failures; update checks still operate independently.
      }
    },

    async check(options) {
      if (!deps.service.isSupported()) return;
      const silent = Boolean(options?.silent);
      const current = get().status;
      if (checkingInFlight || current === "downloading" || current === "installing") return;
      checkingInFlight = true;
      if (!silent) {
        set({ status: "checking", errorKey: null });
      }
      try {
        const nextUpdate = await deps.service.check();
        const prev = pending;
        if (nextUpdate) {
          if (prev && prev !== nextUpdate) closePending(prev);
          pending = nextUpdate;
          set((state) => ({
            status: "available",
            availableVersion: nextUpdate.version,
            progress: null,
            errorKey: null,
            dismissedVersion: silent ? state.dismissedVersion : null,
          }));
        } else {
          pending = null;
          closePending(prev);
          set({
            status: silent ? "idle" : "up_to_date",
            availableVersion: null,
            progress: null,
            errorKey: null,
          });
        }
      } catch (error) {
        if (silent) {
          const fallbackStatus = get().status === "available" ? "available" : "idle";
          set({ status: fallbackStatus });
        } else {
          set({
            status: "error",
            errorKey: classifyCheckError(error),
            progress: null,
          });
        }
      } finally {
        checkingInFlight = false;
      }
    },

    async install(options) {
      const state = get();
      if (!pending || state.status === "downloading" || state.status === "installing") return;
      if (options?.busy || deps.isRecordingBusy()) {
        set({ errorKey: "busyRecording" });
        return;
      }
      if (!(await deps.flushDrafts())) return;
      if (options?.busy || deps.isRecordingBusy()) {
        set({ errorKey: "busyRecording" });
        return;
      }
      const target = pending;
      set({ status: "downloading", progress: null, errorKey: null });
      try {
        await target.downloadAndInstall(({ phase, percent }) => {
          set({ status: phase, progress: percent });
        });
        set({ status: "installing", progress: 100 });
        await deps.service.relaunch();
      } catch {
        set({ status: "available", progress: null, errorKey: "failed" });
      }
    },

    dismiss() {
      set((state) => ({
        dismissedVersion: state.availableVersion,
        errorKey: null,
      }));
    },
  }));
}

export const useUpdaterStore = createUpdaterStore();

export function formatUpdaterStatus(
  status: UpdaterStatus,
  availableVersion: string | null,
  progress: number | null,
  updaterCopy: {
    checking: string;
    upToDate: string;
    available: string;
    downloading: string;
    downloadingProgress: string;
    installing: string;
  },
): string | null {
  if (status === "checking") return updaterCopy.checking;
  if (status === "up_to_date") return updaterCopy.upToDate;
  if (status === "available" && availableVersion) {
    return updaterCopy.available.replace("{version}", () => availableVersion);
  }
  if (status === "downloading") {
    return progress !== null
      ? updaterCopy.downloadingProgress.replace("{percent}", () => String(progress))
      : updaterCopy.downloading;
  }
  if (status === "installing") return updaterCopy.installing;
  return null;
}
