// @vitest-environment jsdom
import { act, createElement } from "react";
import { createRoot, type Root } from "react-dom/client";
import { afterEach, beforeEach, expect, it, vi } from "vitest";
import { vi as viLocale } from "../../i18n/vi";
import { tauriApi } from "../../services/tauriApi";
import { useSettingsStore } from "../../store/useSettingsStore";
import { useStorageStore } from "../../store/useStorageStore";
import type { HudSnapshot, Settings } from "../../types/meeting";
import { RecordingHud } from "../RecordingHud";
import { meeting } from "./meetingFixture";

const eventHandlers = new Map<string, Set<(event: { event: string; payload: unknown }) => void>>();

vi.mock("@tauri-apps/api/event", () => ({
  listen: vi.fn(async (event: string, handler: (event: { event: string; payload: unknown }) => void) => {
    let set = eventHandlers.get(event);
    if (!set) {
      set = new Set();
      eventHandlers.set(event, set);
    }
    set.add(handler);
    return () => {
      eventHandlers.get(event)?.delete(handler);
    };
  }),
}));

function emitMockEvent(event: string, payload: unknown) {
  const set = eventHandlers.get(event);
  if (!set) return;
  for (const handler of set) {
    handler({ event, payload });
  }
}

const baseSettings: Settings = {
  theme: "light",
  uiLanguage: "vi",
  spokenLanguage: "vi-VN",
  whisperLanguage: "auto",
  summaryLanguage: "match_ui",
  summaryEndpoint: null,
  summaryModel: null,
  aiProvider: "gemini",
  whisperProvider: "gemini",
};

function makeSnapshot(overrides: Partial<HudSnapshot> = {}): HudSnapshot {
  return {
    visible: true,
    forceShow: false,
    meetingId: meeting.card.id,
    meetingTitle: meeting.card.title,
    sessionId: "00000000-0000-4000-8000-000000000099",
    mode: "screen",
    status: "paused",
    elapsedMs: 65_000,
    syncedAtMs: Date.now(),
    micMuted: false,
    micGain: 1,
    micLevel: 0.2,
    systemMuted: false,
    systemGain: 1,
    systemLevel: 0.1,
    hasSystemAudio: true,
    sourceLabel: "Zoom",
    pendingTransport: false,
    expanded: false,
    ...overrides,
  };
}

let container: HTMLDivElement;
let root: Root;

beforeEach(() => {
  vi.stubGlobal("IS_REACT_ACT_ENVIRONMENT", true);
  eventHandlers.clear();
  container = document.createElement("div");
  document.body.append(container);
  root = createRoot(container);
  vi.spyOn(tauriApi, "get_settings").mockResolvedValue(baseSettings);
  vi.spyOn(tauriApi, "getStorageInfo").mockResolvedValue({
    dataDir: "C:/LoopIn",
    recordingsDir: "C:/LoopIn/recordings",
    imagesDir: "C:/LoopIn/images",
  });
});

afterEach(async () => {
  await act(async () => root.unmount());
  container.remove();
  useSettingsStore.setState(useSettingsStore.getInitialState());
  useStorageStore.setState(useStorageStore.getInitialState());
  vi.restoreAllMocks();
  vi.unstubAllGlobals();
});

async function flushMicrotasks() {
  await act(async () => {
    await Promise.resolve();
    await Promise.resolve();
  });
}

it("renders timer, mode badge, mic/system controls, and toggles compact NoteEditor popup", async () => {
  vi.spyOn(tauriApi, "hudReady").mockResolvedValue(makeSnapshot({ mode: "screen", elapsedMs: 65_000 }));
  vi.spyOn(tauriApi, "hudSetExpanded").mockImplementation(async ({ expanded }) => expanded);
  vi.spyOn(tauriApi, "get_meeting").mockResolvedValue({ ...meeting, notesMarkdown: "Nội dung ban đầu" });
  vi.spyOn(tauriApi, "update_meeting").mockImplementation(async ({ change }) => ({
    ...meeting,
    card: { ...meeting.card, updatedAt: 10 },
    notesMarkdown: change.field === "notes_markdown" ? change.value : meeting.notesMarkdown,
  }));

  await act(async () => root.render(createElement(RecordingHud)));
  await flushMicrotasks();

  expect(container.querySelector(".hud-clock")?.textContent).toBe("00:01:05");
  expect(container.querySelector(".hud-mode-badge")?.textContent).toContain(viLocale.recorder.hudScreen);
  expect(container.querySelector("#hud-notes-popup")).toBeNull();

  // Switch mode to audio and check badge
  await act(async () => emitMockEvent("hud:state", makeSnapshot({ mode: "wasapi", elapsedMs: 65_000 })));
  expect(container.querySelector(".hud-mode-badge")?.textContent).toContain(viLocale.recorder.hudAudio);

  // Open popup editor
  const notesBtn = container.querySelector<HTMLButtonElement>(".hud-notes-btn")!;
  await act(async () => notesBtn.click());
  await flushMicrotasks();

  expect(tauriApi.hudSetExpanded).toHaveBeenCalledWith({ expanded: true });
  expect(tauriApi.get_meeting).toHaveBeenCalledWith({ meetingId: meeting.card.id });
  const compactEditor = container.querySelector('.notes-document[data-compact="true"]');
  expect(compactEditor).not.toBeNull();
  expect(compactEditor!.querySelector(".title-input")).toBeNull();
  expect(compactEditor!.querySelector(".page-properties")).toBeNull();
  const modeButtons = [...compactEditor!.querySelectorAll(".segments button")].map((b) => b.textContent);
  expect(modeButtons).not.toContain(viLocale.noteEditor.split);

  // Click Insert Timestamp in compact editor -> inserts live HUD elapsed time [01:05]
  const insertTimeBtn = compactEditor!.querySelector<HTMLButtonElement>(
    `button[title="${viLocale.noteEditor.timestampShortcut}"]`,
  )!;
  await act(async () => insertTimeBtn.click());
  await flushMicrotasks();
  expect(tauriApi.update_meeting).toHaveBeenCalledWith({
    meetingId: meeting.card.id,
    change: { field: "notes_markdown", value: expect.stringContaining("[01:05]") },
  });

  // Toggle popup closed
  await act(async () => notesBtn.click());
  await flushMicrotasks();
  expect(tauriApi.hudSetExpanded).toHaveBeenLastCalledWith({ expanded: false });
  expect(container.querySelector("#hud-notes-popup")).toBeNull();
});

it("guards Escape collapse during IME composition and collapses when not composing", async () => {
  vi.spyOn(tauriApi, "hudReady").mockResolvedValue(makeSnapshot());
  const setExpanded = vi.spyOn(tauriApi, "hudSetExpanded").mockImplementation(async ({ expanded }) => expanded);
  vi.spyOn(tauriApi, "get_meeting").mockResolvedValue(meeting);

  await act(async () => root.render(createElement(RecordingHud)));
  await flushMicrotasks();

  await act(async () => container.querySelector<HTMLButtonElement>(".hud-notes-btn")!.click());
  await flushMicrotasks();
  expect(container.querySelector("#hud-notes-popup")).not.toBeNull();
  setExpanded.mockClear();

  const composingEscape = new KeyboardEvent("keydown", { key: "Escape", isComposing: true, bubbles: true, cancelable: true });
  await act(async () => { window.dispatchEvent(composingEscape); });
  expect(setExpanded).not.toHaveBeenCalled();

  const ime229Escape = new KeyboardEvent("keydown", { key: "Escape", bubbles: true, cancelable: true });
  Object.defineProperty(ime229Escape, "keyCode", { value: 229 });
  await act(async () => { window.dispatchEvent(ime229Escape); });
  expect(setExpanded).not.toHaveBeenCalled();

  const normalEscape = new KeyboardEvent("keydown", { key: "Escape", bubbles: true, cancelable: true });
  await act(async () => { window.dispatchEvent(normalEscape); });
  await flushMicrotasks();
  expect(setExpanded).toHaveBeenCalledWith({ expanded: false });
  expect(container.querySelector("#hud-notes-popup")).toBeNull();
});

it("dispatches mic/system mute, pause, and stop actions via hudAction", async () => {
  vi.spyOn(tauriApi, "hudReady").mockResolvedValue(makeSnapshot({ status: "recording" }));
  const hudAction = vi.spyOn(tauriApi, "hudAction").mockResolvedValue(null);

  await act(async () => root.render(createElement(RecordingHud)));
  await flushMicrotasks();

  await act(async () => {
    container.querySelector<HTMLButtonElement>(`button[aria-label="${viLocale.recorder.mute} · ${viLocale.recorder.mic}"]`)!.click();
    container.querySelector<HTMLButtonElement>(`button[aria-label="${viLocale.recorder.mute} · ${viLocale.recorder.systemAudio}"]`)!.click();
    container.querySelector<HTMLButtonElement>(`button[aria-label="${viLocale.recorder.pause}"]`)!.click();
  });
  await act(async () => {
    container.querySelector<HTMLButtonElement>(`button[aria-label="${viLocale.recorder.stop}"]`)!.click();
  });
  await flushMicrotasks();

  expect(hudAction).toHaveBeenCalledWith({ type: "set_gain", channel: "mic", muted: true });
  expect(hudAction).toHaveBeenCalledWith({ type: "set_gain", channel: "system", muted: true });
  expect(hudAction).toHaveBeenCalledWith({ type: "toggle_pause" });
  expect(hudAction).toHaveBeenCalledWith({ type: "stop" });
});

it("syncs meeting:updated notes when idle without clobbering active typing", async () => {
  vi.spyOn(tauriApi, "hudReady").mockResolvedValue(makeSnapshot());
  vi.spyOn(tauriApi, "hudSetExpanded").mockImplementation(async ({ expanded }) => expanded);
  vi.spyOn(tauriApi, "get_meeting").mockResolvedValue({ ...meeting, notesMarkdown: "Dòng ban đầu" });
  let resolveSave!: (value: typeof meeting) => void;
  vi.spyOn(tauriApi, "update_meeting").mockReturnValue(new Promise((resolve) => { resolveSave = resolve; }));

  await act(async () => root.render(createElement(RecordingHud)));
  await flushMicrotasks();

  await act(async () => container.querySelector<HTMLButtonElement>(".hud-notes-btn")!.click());
  await flushMicrotasks();

  // Switch to edit mode textarea for clean value inspection
  const editModeBtn = [...container.querySelectorAll<HTMLButtonElement>(".segments button")]
    .find((btn) => btn.textContent === viLocale.noteEditor.edit)!;
  await act(async () => editModeBtn.click());
  const textarea = container.querySelector<HTMLTextAreaElement>(".note-textarea")!;
  expect(textarea.value).toBe("Dòng ban đầu");

  // Idle external update applies cleanly
  await act(async () => {
    emitMockEvent("meeting:updated", {
      ...meeting,
      card: { ...meeting.card, updatedAt: 5 },
      notesMarkdown: "Đồng bộ từ cửa sổ chính",
    });
  });
  expect(textarea.value).toBe("Đồng bộ từ cửa sổ chính");

  // Simulate active user edit while a save is pending
  await act(async () => {
    Object.getOwnPropertyDescriptor(HTMLTextAreaElement.prototype, "value")!.set!.call(textarea, "Đang gõ trên HUD");
    textarea.dispatchEvent(new Event("input", { bubbles: true }));
  });
  // Incoming meeting:updated while save is in flight must NOT overwrite local text
  await act(async () => {
    emitMockEvent("meeting:updated", {
      ...meeting,
      card: { ...meeting.card, updatedAt: 8 },
      notesMarkdown: "Bản cũ ghi đè",
    });
  });
  expect(textarea.value).toBe("Đang gõ trên HUD");

  // Settle pending save so unmount cleanup finishes cleanly
  await act(async () => {
    resolveSave({ ...meeting, card: { ...meeting.card, updatedAt: 10 }, notesMarkdown: "Đang gõ trên HUD" });
  });
});

function tauriIsDragRegion(target: Element): boolean {
  const CLICKABLE_TAGS = new Set(["A", "BUTTON", "INPUT", "SELECT", "TEXTAREA", "LABEL", "SUMMARY"]);
  const INTERACTIVE_ROLES = new Set(["button", "link", "menuitem", "tab", "checkbox", "radio", "switch", "option"]);
  const path: EventTarget[] = [];
  let node: Node | null = target;
  while (node) {
    path.push(node);
    node = node.parentNode;
  }
  for (const el of path) {
    if (!(el instanceof HTMLElement)) continue;
    const attr = el.getAttribute("data-tauri-drag-region");
    const clickable = CLICKABLE_TAGS.has(el.tagName)
      || (el.hasAttribute("contenteditable") && el.getAttribute("contenteditable") !== "false")
      || (el.hasAttribute("tabindex") && el.getAttribute("tabindex") !== "-1")
      || INTERACTIVE_ROLES.has(el.getAttribute("role") ?? "");
    if (clickable && attr === null) return false;
    if (attr === null) continue;
    if (attr === "false") return false;
    if (attr === "deep") return true;
    if (attr === "" || attr === "true") return el === path[0];
  }
  return false;
}

it("marks deep drag region on .hud-bar and blocks drag on interactive groups", async () => {
  vi.spyOn(tauriApi, "hudReady").mockResolvedValue(makeSnapshot({ mode: "screen" }));
  await act(async () => root.render(createElement(RecordingHud)));
  await flushMicrotasks();

  const bar = container.querySelector<HTMLElement>(".hud-bar")!;
  expect(bar.getAttribute("data-tauri-drag-region")).toBe("deep");

  const channels = [...container.querySelectorAll<HTMLElement>(".hud-channel")];
  expect(channels).toHaveLength(2);
  for (const ch of channels) {
    expect(ch.getAttribute("data-tauri-drag-region")).toBe("false");
  }
  const actions = container.querySelector<HTMLElement>(".hud-actions")!;
  expect(actions.getAttribute("data-tauri-drag-region")).toBe("false");

  const bareDragChildren = [...bar.querySelectorAll("[data-tauri-drag-region]")]
    .filter((el) => {
      const val = el.getAttribute("data-tauri-drag-region");
      return val === "" || val === "true";
    });
  expect(bareDragChildren).toHaveLength(0);

  expect(tauriIsDragRegion(bar)).toBe(true);
  expect(tauriIsDragRegion(bar.querySelector(".hud-drag-handle svg")!)).toBe(true);
  expect(tauriIsDragRegion(bar.querySelector(".hud-mode-badge span")!)).toBe(true);
  expect(tauriIsDragRegion(bar.querySelector(".hud-clock")!)).toBe(true);

  expect(tauriIsDragRegion(bar.querySelector(`button[aria-label="${viLocale.recorder.mute} · ${viLocale.recorder.mic}"]`)!)).toBe(false);
  expect(tauriIsDragRegion(bar.querySelector(`input[aria-label="${viLocale.recorder.mic} · ${viLocale.recorder.volume}"]`)!)).toBe(false);
  expect(tauriIsDragRegion(bar.querySelector(".hud-notes-btn")!)).toBe(false);
  expect(tauriIsDragRegion(bar.querySelector(".hud-stop-btn")!)).toBe(false);
});

it("refreshes meeting notes from SQLite each time the Notes popup is reopened", async () => {
  vi.spyOn(tauriApi, "hudReady").mockResolvedValue(makeSnapshot());
  vi.spyOn(tauriApi, "hudSetExpanded").mockImplementation(async ({ expanded }) => expanded);
  const getMeeting = vi.spyOn(tauriApi, "get_meeting")
    .mockResolvedValueOnce({ ...meeting, notesMarkdown: "Bản 1" })
    .mockResolvedValueOnce({ ...meeting, card: { ...meeting.card, updatedAt: 20 }, notesMarkdown: "Bản 2 từ main" });

  await act(async () => root.render(createElement(RecordingHud)));
  await flushMicrotasks();

  const notesBtn = container.querySelector<HTMLButtonElement>(".hud-notes-btn")!;
  await act(async () => notesBtn.click());
  await flushMicrotasks();
  expect(getMeeting).toHaveBeenCalledTimes(1);
  expect(container.querySelector(".hud-popup-body")?.textContent).toContain("Bản 1");

  await act(async () => notesBtn.click());
  await flushMicrotasks();
  expect(container.querySelector("#hud-notes-popup")).toBeNull();

  await act(async () => notesBtn.click());
  await flushMicrotasks();
  expect(getMeeting).toHaveBeenCalledTimes(2);
  expect(container.querySelector(".hud-popup-body")?.textContent).toContain("Bản 2 từ main");
});

it("dispatches open-main, hide, volume slider, and clean partial set_gain payloads", async () => {
  vi.spyOn(tauriApi, "hudReady").mockResolvedValue(makeSnapshot({ status: "recording" }));
  vi.spyOn(tauriApi, "hudSetExpanded").mockImplementation(async ({ expanded }) => expanded);
  vi.spyOn(tauriApi, "get_meeting").mockResolvedValue(meeting);
  const hudAction = vi.spyOn(tauriApi, "hudAction").mockResolvedValue(null);

  await act(async () => root.render(createElement(RecordingHud)));
  await flushMicrotasks();

  // Open popup first so we verify Hide collapses it too
  await act(async () => container.querySelector<HTMLButtonElement>(".hud-notes-btn")!.click());
  await flushMicrotasks();
  expect(container.querySelector("#hud-notes-popup")).not.toBeNull();

  const micMuteBtn = container.querySelector<HTMLButtonElement>(`button[aria-label="${viLocale.recorder.mute} · ${viLocale.recorder.mic}"]`)!;
  const micRange = container.querySelector<HTMLInputElement>(`input[aria-label="${viLocale.recorder.mic} · ${viLocale.recorder.volume}"]`)!;
  const sysRange = container.querySelector<HTMLInputElement>(`input[aria-label="${viLocale.recorder.systemAudio} · ${viLocale.recorder.volume}"]`)!;
  const openMainBtn = container.querySelector<HTMLButtonElement>(`button[aria-label="${viLocale.recorder.hudOpenMain}"]`)!;
  const hideBtn = container.querySelector<HTMLButtonElement>(`button[aria-label="${viLocale.recorder.hudHide}"]`)!;

  await act(async () => {
    micMuteBtn.click();
    Object.getOwnPropertyDescriptor(HTMLInputElement.prototype, "value")!.set!.call(micRange, "0.4");
    micRange.dispatchEvent(new Event("input", { bubbles: true }));
    Object.getOwnPropertyDescriptor(HTMLInputElement.prototype, "value")!.set!.call(sysRange, "0.75");
    sysRange.dispatchEvent(new Event("input", { bubbles: true }));
  });
  await act(async () => {
    openMainBtn.click();
    await Promise.resolve();
  });
  await act(async () => {
    hideBtn.click();
    await Promise.resolve();
  });
  await flushMicrotasks();

  const calls = hudAction.mock.calls.map(([arg]) => arg);
  const muteCall = calls.find((a) => a.type === "set_gain" && a.channel === "mic" && "muted" in a);
  expect(muteCall).toEqual({ type: "set_gain", channel: "mic", muted: true });
  expect(muteCall).not.toHaveProperty("value");

  const micSliderCall = calls.find((a) => a.type === "set_gain" && a.channel === "mic" && "value" in a);
  expect(micSliderCall).toEqual({ type: "set_gain", channel: "mic", value: 0.4 });
  expect(micSliderCall).not.toHaveProperty("muted");

  const sysSliderCall = calls.find((a) => a.type === "set_gain" && a.channel === "system" && "value" in a);
  expect(sysSliderCall).toEqual({ type: "set_gain", channel: "system", value: 0.75 });
  expect(sysSliderCall).not.toHaveProperty("muted");

  expect(calls).toContainEqual({ type: "focus_main" });
  expect(calls).toContainEqual({ type: "hide" });
  expect(container.querySelector("#hud-notes-popup")).toBeNull();
});

it("advances live timer while recording and applies WASAPI level updates", async () => {
  vi.useFakeTimers();
  try {
    const start = new Date("2026-12-17T10:00:00Z").getTime();
    vi.setSystemTime(start);
    const sessionId = "00000000-0000-4000-8000-000000000123";
    vi.spyOn(tauriApi, "hudReady").mockResolvedValue(makeSnapshot({
      mode: "wasapi",
      status: "recording",
      sessionId,
      elapsedMs: 5_000,
      syncedAtMs: start,
      micLevel: 0.1,
      systemLevel: 0.1,
    }));

    await act(async () => root.render(createElement(RecordingHud)));
    await act(async () => {
      await Promise.resolve();
      await Promise.resolve();
    });
    expect(container.querySelector(".hud-clock")?.textContent).toBe("00:00:05");

    await act(async () => {
      vi.advanceTimersByTime(1000);
    });
    expect(container.querySelector(".hud-clock")?.textContent).toBe("00:00:06");

    await act(async () => {
      emitMockEvent("recording:wasapi-level", {
        sessionId,
        activeMs: 12_000,
        micRms: 0.65,
        loopbackRms: 0.42,
      });
    });
    expect(container.querySelector(".hud-clock")?.textContent).toBe("00:00:12");
    const meters = [...container.querySelectorAll<HTMLMeterElement>("meter.hud-meter")];
    expect(meters[0].value).toBeCloseTo(0.65, 2);
    expect(meters[1].value).toBeCloseTo(0.42, 2);
  } finally {
    vi.useRealTimers();
  }
});

it("handles visible:false collapse, expandPending race, and hudSetExpanded error recovery", async () => {
  const warnSpy = vi.spyOn(console, "warn").mockImplementation(() => {});
  vi.spyOn(tauriApi, "hudReady").mockResolvedValue(makeSnapshot());
  vi.spyOn(tauriApi, "get_meeting").mockResolvedValue(meeting);

  let resolveExpand!: (value: boolean) => void;
  const setExpanded = vi.spyOn(tauriApi, "hudSetExpanded")
    .mockReturnValueOnce(new Promise<boolean>((resolve) => { resolveExpand = resolve; }))
    .mockRejectedValueOnce(new Error("permission denied"));

  await act(async () => root.render(createElement(RecordingHud)));
  await flushMicrotasks();

  const notesBtn = container.querySelector<HTMLButtonElement>(".hud-notes-btn")!;
  await act(async () => notesBtn.click());
  expect(notesBtn.disabled).toBe(true);

  // Incoming hud:state while expand is pending must not leave popup collapsed when expand resolves true
  await act(async () => emitMockEvent("hud:state", makeSnapshot({ expanded: false })));
  await act(async () => { resolveExpand(true); });
  await flushMicrotasks();
  expect(container.querySelector("#hud-notes-popup")).not.toBeNull();
  expect(notesBtn.disabled).toBe(false);

  // Emitting visible:false collapses open popup
  await act(async () => emitMockEvent("hud:state", makeSnapshot({ visible: false, meetingId: null })));
  expect(container.querySelector("#hud-notes-popup")).toBeNull();

  // Bring HUD back and verify hudSetExpanded failure recovers button state without throwing
  await act(async () => emitMockEvent("hud:state", makeSnapshot({ visible: true, expanded: false })));
  expect(notesBtn.disabled).toBe(false);
  await act(async () => notesBtn.click());
  await flushMicrotasks();
  expect(setExpanded).toHaveBeenCalledTimes(2);
  expect(notesBtn.disabled).toBe(false);
  expect(container.querySelector("#hud-notes-popup")).toBeNull();
  warnSpy.mockRestore();
});
