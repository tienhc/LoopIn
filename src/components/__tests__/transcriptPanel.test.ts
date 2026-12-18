// @vitest-environment jsdom
import { act, createElement } from "react";
import { createRoot, type Root } from "react-dom/client";
import { afterEach, beforeEach, expect, it, vi } from "vitest";
import { vi as viLocale } from "../../i18n/vi";
import { tauriApi } from "../../services/tauriApi";
import { useRecorder } from "../../services/recorderService";
import { useSettingsStore } from "../../store/useSettingsStore";
import { TranscriptPanel } from "../TranscriptPanel";
import { RecorderBar } from "../RecorderBar";
import { NoteEditor } from "../NoteEditor";
import { meeting } from "./meetingFixture";
import type { Meeting } from "../../types/meeting";

let container: HTMLDivElement;
let root: Root;

beforeEach(() => {
  vi.stubGlobal("IS_REACT_ACT_ENVIRONMENT", true);
  useSettingsStore.setState({
    settings: {
      theme: "light",
      uiLanguage: "vi",
      spokenLanguage: "vi-VN",
      whisperLanguage: "auto",
      summaryLanguage: "match_ui",
      summaryEndpoint: null,
      summaryModel: null,
      aiProvider: "gemini",
      whisperProvider: "gemini",
    },
  });
  container = document.createElement("div");
  document.body.append(container);
  root = createRoot(container);
});

afterEach(async () => {
  await act(async () => root.unmount());
  container.remove();
  useRecorder.setState(useRecorder.getInitialState());
  useSettingsStore.setState(useSettingsStore.getInitialState());
  vi.restoreAllMocks();
  vi.unstubAllGlobals();
});

const bilingualMeeting: Meeting = {
  ...meeting,
  transcriptSegments: [
    {
      id: "00000000-0000-4000-8000-000000000101",
      meetingId: meeting.card.id,
      recordingId: null,
      startMs: 1_000,
      endMs: 3_000,
      text: "おはようございます。",
      translatedText: "Chào buổi sáng.",
      source: "whisper",
      language: "ja",
    },
    {
      id: "00000000-0000-4000-8000-000000000102",
      meetingId: meeting.card.id,
      recordingId: null,
      startMs: 4_000,
      endMs: 6_000,
      text: "Hôm nay chúng ta chốt tiến độ nhé.",
      source: "whisper",
      language: "vi",
    },
  ],
};

it("renders bilingual segments, omits bookmark tab, and provides Full text tab with language modes and copy", async () => {
  const writeText = vi.fn().mockResolvedValue(undefined);
  Object.defineProperty(navigator, "clipboard", {
    configurable: true,
    value: { writeText },
  });

  await act(async () => root.render(createElement(TranscriptPanel, { meeting: bilingualMeeting })));

  const tabs = [...container.querySelectorAll<HTMLButtonElement>('[role="tab"]')].map((b) => b.textContent);
  expect(tabs[0]).toContain(viLocale.transcript.title);
  expect(tabs[1]).toContain(viLocale.transcript.fullText);
  expect(tabs.join(" ")).not.toContain(viLocale.bookmarks.title);

  const translations = [...container.querySelectorAll(".segment-translation")];
  expect(translations.map((el) => el.textContent)).toEqual(["Chào buổi sáng."]);

  const fullTab = [...container.querySelectorAll<HTMLButtonElement>('[role="tab"]')][1];
  await act(async () => fullTab.click());

  const fullBox = () => container.querySelector(".transcript-fulltext")?.textContent ?? "";
  expect(fullBox()).toBe("Chào buổi sáng.\nHôm nay chúng ta chốt tiến độ nhé.");

  const buttons = [...container.querySelectorAll<HTMLButtonElement>(".transcript-fulltext-toolbar button")];
  const bilingualBtn = buttons.find((b) => b.textContent === viLocale.transcript.viewBilingual)!;
  await act(async () => bilingualBtn.click());
  expect(fullBox()).toBe("おはようございます。\nChào buổi sáng.\n\nHôm nay chúng ta chốt tiến độ nhé.");

  const originalBtn = buttons.find((b) => b.textContent === viLocale.transcript.viewOriginal)!;
  await act(async () => originalBtn.click());
  expect(fullBox()).toBe("おはようございます。\nHôm nay chúng ta chốt tiến độ nhé.");

  const copyBtn = buttons.find((b) => b.textContent?.includes(viLocale.transcript.copy))!;
  await act(async () => copyBtn.click());
  expect(writeText).toHaveBeenCalledWith("おはようございます。\nHôm nay chúng ta chốt tiến độ nhé.");
});

it("always shows audio & live transcription options in RecorderBar without a toggle button", async () => {
  await act(async () => root.render(createElement(RecorderBar, { meeting })));

  expect(container.querySelector(".recorder-audio")).not.toBeNull();
  const buttonTexts = [...container.querySelectorAll("button")].map((b) => b.textContent);
  expect(buttonTexts.join(" ")).not.toContain(viLocale.recorder.audioOptions);
});

it("places save status after editor mode segments and removes the bookmark button", async () => {
  vi.spyOn(tauriApi, "update_meeting").mockResolvedValue(meeting);
  await act(async () => root.render(createElement(NoteEditor, { meeting })));

  const toolbarRight = container.querySelector(".notes-toolbar-right")!;
  const children = [...toolbarRight.children];
  expect(children[0].classList.contains("segments")).toBe(true);
  expect(children[1].classList.contains("save-status")).toBe(true);

  const labels = [...container.querySelectorAll("button")].map((b) => `${b.textContent} ${b.getAttribute("title") ?? ""}`);
  expect(labels.join(" ")).not.toContain(viLocale.bookmarks.add);
});

it("groups full text into recording cards, keeps controls outside the scroll area, and scrolls to the selected recording", async () => {
  const writeText = vi.fn().mockResolvedValue(undefined);
  Object.defineProperty(navigator, "clipboard", {
    configurable: true,
    value: { writeText },
  });

  const rec1Id = "00000000-0000-4000-8000-000000000201";
  const rec2Id = "00000000-0000-4000-8000-000000000202";
  const multiRecordingMeeting: Meeting = {
    ...meeting,
    recordings: [
      {
        id: rec1Id,
        meetingId: meeting.card.id,
        sortOrder: 0,
        recordingMode: "wasapi",
        media: { playbackPath: `${rec1Id}.wav`, mime: "audio/wav" },
        durationMs: 65_000,
        createdAt: 100,
      },
      {
        id: rec2Id,
        meetingId: meeting.card.id,
        sortOrder: 1,
        recordingMode: "screen",
        media: { playbackPath: `${rec2Id}.webm`, mime: "video/webm" },
        durationMs: 120_000,
        createdAt: 200,
      },
    ],
    transcriptSegments: [
      {
        id: "00000000-0000-4000-8000-000000000301",
        meetingId: meeting.card.id,
        recordingId: rec1Id,
        startMs: 0,
        endMs: 2_000,
        text: "Nội dung bản ghi một.",
        source: "whisper",
        language: "vi",
      },
      {
        id: "00000000-0000-4000-8000-000000000302",
        meetingId: meeting.card.id,
        recordingId: rec2Id,
        startMs: 0,
        endMs: 3_000,
        text: "これは二番目の録音です。",
        translatedText: "Đây là bản ghi số hai.",
        source: "whisper",
        language: "ja",
      },
      {
        id: "00000000-0000-4000-8000-000000000303",
        meetingId: meeting.card.id,
        recordingId: null,
        startMs: 5_000,
        endMs: 7_000,
        text: "Đoạn ghi chú trực tiếp.",
        source: "live",
        language: "vi",
      },
    ],
  };

  await act(async () => root.render(createElement(TranscriptPanel, { meeting: multiRecordingMeeting, tab: "fullText" })));

  const sticky = container.querySelector<HTMLElement>(".transcript-fulltext-sticky")!;
  const scrollContainer = container.querySelector<HTMLDivElement>(".transcript-fulltext-scroll")!;
  expect(sticky).not.toBeNull();
  expect(scrollContainer).not.toBeNull();
  expect(sticky.querySelector(".transcript-fulltext-toolbar")).not.toBeNull();
  expect(sticky.querySelector(".transcript-fulltext-nav")).not.toBeNull();
  expect(scrollContainer.querySelector(".transcript-fulltext-toolbar")).toBeNull();
  expect(scrollContainer.querySelector(".transcript-fulltext-nav")).toBeNull();

  const cards = [...scrollContainer.querySelectorAll<HTMLElement>(".transcript-fulltext-card")];
  expect(cards).toHaveLength(3);
  expect(cards[0].querySelector(".transcript-fulltext-card-title")?.textContent).toBe("Bản ghi #1");
  expect(cards[0].querySelector(".transcript-fulltext-duration")?.textContent).toBe("01:05");
  expect(cards[1].querySelector(".transcript-fulltext-card-title")?.textContent).toBe("Bản ghi #2");
  expect(cards[1].querySelector(".transcript-fulltext-duration")?.textContent).toBe("02:00");
  expect(cards[2].querySelector(".transcript-fulltext-card-title")?.textContent).toBe(viLocale.transcript.otherRecording);

  const pills = [...sticky.querySelectorAll<HTMLButtonElement>(".transcript-jump-pill")];
  expect(pills.map((p) => p.textContent)).toEqual(["Bản ghi #1", "Bản ghi #2", viLocale.transcript.otherRecording]);
  expect(pills[0].getAttribute("aria-current")).toBe("true");
  expect(pills[1].getAttribute("aria-current")).toBeNull();

  const scrollToSpy = vi.fn();
  scrollContainer.scrollTo = scrollToSpy;
  vi.spyOn(scrollContainer, "getBoundingClientRect").mockReturnValue({
    top: 100, bottom: 500, left: 0, right: 360, width: 360, height: 400, x: 0, y: 100, toJSON: () => ({}),
  });
  vi.spyOn(cards[1], "getBoundingClientRect").mockReturnValue({
    top: 420, bottom: 600, left: 0, right: 340, width: 340, height: 180, x: 0, y: 420, toJSON: () => ({}),
  });

  await act(async () => pills[1].click());
  expect(scrollToSpy).toHaveBeenCalledWith({ top: 320, behavior: "smooth" });
  expect(pills[1].getAttribute("aria-current")).toBe("true");

  const copyBtn = [...sticky.querySelectorAll<HTMLButtonElement>("button")].find((b) =>
    b.textContent?.includes(viLocale.transcript.copy),
  )!;
  await act(async () => copyBtn.click());
  expect(writeText).toHaveBeenCalledWith(
    "Bản ghi #1\nNội dung bản ghi một.\n\nBản ghi #2\nĐây là bản ghi số hai.\n\nKhác\nĐoạn ghi chú trực tiếp.",
  );
});
