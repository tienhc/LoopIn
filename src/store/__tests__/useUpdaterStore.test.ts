// @vitest-environment jsdom
import { describe, expect, it, vi } from "vitest";
import { createUpdaterStore, formatUpdaterStatus } from "../useUpdaterStore";
import type { PendingUpdate, UpdaterService } from "../../services/updaterService";
import { vi as viDict } from "../../i18n/vi";

function makeHarness(overrides?: {
  supported?: boolean;
  version?: string;
  isRecordingBusy?: () => boolean;
  flushDrafts?: () => Promise<boolean>;
}) {
  const close = vi.fn(async () => {});
  const relaunch = vi.fn(async () => {});
  const check = vi.fn<() => Promise<PendingUpdate | null>>(async () => null);
  const service: UpdaterService = {
    isSupported: () => overrides?.supported ?? true,
    getVersion: vi.fn(async () => overrides?.version ?? "0.1.0"),
    check,
    relaunch,
  };
  const flushDrafts = vi.fn(overrides?.flushDrafts ?? (async () => true));
  const isRecordingBusy = vi.fn(overrides?.isRecordingBusy ?? (() => false));
  const store = createUpdaterStore({ service, isRecordingBusy, flushDrafts });
  return { store, service, check, relaunch, close, flushDrafts, isRecordingBusy };
}

describe("useUpdaterStore", () => {
  it("handles unsupported runtime as a no-op", async () => {
    const { store, service, check } = makeHarness({ supported: false });
    await store.getState().loadVersion();
    await store.getState().check();
    expect(service.getVersion).not.toHaveBeenCalled();
    expect(check).not.toHaveBeenCalled();
    expect(store.getState().status).toBe("idle");
  });

  it("distinguishes silent and manual up-to-date checks", async () => {
    const { store } = makeHarness();
    await store.getState().check({ silent: true });
    expect(store.getState().status).toBe("idle");

    await store.getState().check();
    expect(store.getState().status).toBe("up_to_date");
    expect(store.getState().errorKey).toBeNull();
  });

  it("tracks available update, closes stale handles on recheck, and supports dismiss", async () => {
    const { store, check } = makeHarness();
    const close1 = vi.fn(async () => {});
    const close2 = vi.fn(async () => {});
    check.mockResolvedValueOnce({
      version: "0.2.0",
      downloadAndInstall: vi.fn(async () => {}),
      close: close1,
    });
    await store.getState().check({ silent: true });
    expect(store.getState().status).toBe("available");
    expect(store.getState().availableVersion).toBe("0.2.0");

    store.getState().dismiss();
    expect(store.getState().dismissedVersion).toBe("0.2.0");

    check.mockResolvedValueOnce({
      version: "0.3.0",
      downloadAndInstall: vi.fn(async () => {}),
      close: close2,
    });
    await store.getState().check();
    expect(close1).toHaveBeenCalledTimes(1);
    expect(store.getState().availableVersion).toBe("0.3.0");
    expect(store.getState().dismissedVersion).toBeNull();
  });

  it("blocks installation while recording or exporting is busy", async () => {
    let recordingBusy = true;
    const { store, check, flushDrafts, relaunch } = makeHarness({
      isRecordingBusy: () => recordingBusy,
    });
    const downloadAndInstall = vi.fn(async () => {});
    check.mockResolvedValueOnce({
      version: "0.2.0",
      downloadAndInstall,
      close: vi.fn(async () => {}),
    });
    await store.getState().check();

    await store.getState().install();
    expect(store.getState().errorKey).toBe("busyRecording");
    expect(flushDrafts).not.toHaveBeenCalled();
    expect(downloadAndInstall).not.toHaveBeenCalled();

    recordingBusy = false;
    await store.getState().install({ busy: true });
    expect(store.getState().errorKey).toBe("busyRecording");
    expect(downloadAndInstall).not.toHaveBeenCalled();
    expect(relaunch).not.toHaveBeenCalled();
  });

  it("aborts install when flushDrafts fails", async () => {
    const { store, check, relaunch } = makeHarness({
      flushDrafts: async () => false,
    });
    const downloadAndInstall = vi.fn(async () => {});
    check.mockResolvedValueOnce({
      version: "0.2.0",
      downloadAndInstall,
      close: vi.fn(async () => {}),
    });
    await store.getState().check();
    await store.getState().install();
    expect(downloadAndInstall).not.toHaveBeenCalled();
    expect(relaunch).not.toHaveBeenCalled();
    expect(store.getState().status).toBe("available");
  });

  it("downloads with progress, installs, and relaunches", async () => {
    const { store, check, flushDrafts, relaunch } = makeHarness();
    const downloadAndInstall = vi.fn(async (onProgress) => {
      onProgress({ phase: "downloading", percent: 0 });
      onProgress({ phase: "downloading", percent: 55 });
      onProgress({ phase: "installing", percent: 100 });
    });
    check.mockResolvedValueOnce({
      version: "0.2.0",
      downloadAndInstall,
      close: vi.fn(async () => {}),
    });

    await store.getState().check();
    await store.getState().install();

    expect(flushDrafts).toHaveBeenCalledTimes(1);
    expect(downloadAndInstall).toHaveBeenCalledTimes(1);
    expect(relaunch).toHaveBeenCalledTimes(1);
    expect(store.getState().status).toBe("installing");
    expect(store.getState().progress).toBe(100);
  });

  it("maps check and install errors to localized error keys without raw text", async () => {
    const { store, check } = makeHarness();

    check.mockRejectedValueOnce(new Error("HTTP 404 Not Found: could not fetch valid release JSON"));
    await store.getState().check({ silent: true });
    expect(store.getState().status).toBe("idle");
    expect(store.getState().errorKey).toBeNull();

    check.mockRejectedValueOnce(new Error("Could not fetch a valid release JSON from the remote"));
    await store.getState().check();
    expect(store.getState().status).toBe("error");
    expect(store.getState().errorKey).toBe("noRelease");

    check.mockRejectedValueOnce(new Error("secret internal stack trace"));
    await store.getState().check();
    expect(store.getState().status).toBe("error");
    expect(store.getState().errorKey).toBe("failed");

    check.mockResolvedValueOnce({
      version: "0.2.0",
      downloadAndInstall: vi.fn(async () => {
        throw new Error("signature mismatch");
      }),
      close: vi.fn(async () => {}),
    });
    await store.getState().check();
    await store.getState().install();
    expect(store.getState().status).toBe("available");
    expect(store.getState().errorKey).toBe("failed");
  });

  it("formats localized status strings", () => {
    expect(formatUpdaterStatus("idle", null, null, viDict.updater)).toBeNull();
    expect(formatUpdaterStatus("available", "0.2.0", null, viDict.updater)).toContain("v0.2.0");
    expect(formatUpdaterStatus("downloading", "0.2.0", 42, viDict.updater)).toContain("42%");
    expect(formatUpdaterStatus("downloading", "0.2.0", null, viDict.updater)).toBe(viDict.updater.downloading);
    expect(formatUpdaterStatus("installing", "0.2.0", 100, viDict.updater)).toBe(viDict.updater.installing);
  });
});
