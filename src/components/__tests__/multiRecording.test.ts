// @vitest-environment jsdom
import { act, createElement } from "react";
import { createRoot, type Root } from "react-dom/client";
import { afterEach, beforeEach, expect, it, vi } from "vitest";
import { tauriApi } from "../../services/tauriApi";
import { useMeetingStore } from "../../store/useMeetingStore";
import { usePlaybackStore } from "../../store/usePlaybackStore";
import { useSettingsStore } from "../../store/useSettingsStore";
import type { Meeting, RecordingClip } from "../../types/meeting";
import { AiMinutesPanel } from "../AiMinutesPanel";
import { MediaPlayer } from "../MediaPlayer";
import { TranscriptPanel } from "../TranscriptPanel";
import { meeting as baseMeeting } from "./meetingFixture";

const rec1Id = "00000000-0000-4000-8000-000000000101";
const rec2Id = "00000000-0000-4000-8000-000000000102";

const clip1: RecordingClip = {
  id: rec1Id,
  meetingId: baseMeeting.card.id,
  sortOrder: 0,
  recordingMode: "wasapi",
  media: { playbackPath: `${rec1Id}.wav`, mime: "audio/wav" },
  durationMs: 65_000,
  createdAt: 1,
};

const clip2: RecordingClip = {
  id: rec2Id,
  meetingId: baseMeeting.card.id,
  sortOrder: 1,
  recordingMode: "screen",
  media: { playbackPath: `${rec2Id}.webm`, mime: "video/webm" },
  durationMs: 120_000,
  createdAt: 2,
};

const multiMeeting: Meeting = {
  ...baseMeeting,
  card: {
    ...baseMeeting.card,
    durationMs: 185_000,
    recordingMode: "screen",
  },
  media: clip2.media,
  recordings: [clip1, clip2],
  transcriptSegments: [
    {
      id: "00000000-0000-4000-8000-000000000201",
      meetingId: baseMeeting.card.id,
      recordingId: rec1Id,
      startMs: 5_000,
      endMs: 9_000,
      text: "Segment from recording one",
      source: "whisper",
      language: "en",
    },
    {
      id: "00000000-0000-4000-8000-000000000202",
      meetingId: baseMeeting.card.id,
      recordingId: rec2Id,
      startMs: 12_000,
      endMs: 15_000,
      text: "Segment from recording two",
      source: "live",
      language: "vi",
    },
  ],
};

let container: HTMLDivElement;
let root: Root;

beforeEach(() => {
  vi.stubGlobal("IS_REACT_ACT_ENVIRONMENT", true);
  container = document.createElement("div");
  document.body.append(container);
  root = createRoot(container);
  useSettingsStore.setState({
    settings: {
      theme: "light",
      uiLanguage: "en",
      spokenLanguage: "en-US",
      whisperLanguage: "auto",
      summaryLanguage: "match_ui",
      summaryEndpoint: null,
      summaryModel: null,
      aiProvider: "openai",
      whisperProvider: "openai",
    },
  });
});

afterEach(async () => {
  await act(async () => root.unmount());
  container.remove();
  usePlaybackStore.setState(usePlaybackStore.getInitialState());
  useMeetingStore.setState(useMeetingStore.getInitialState());
  vi.restoreAllMocks();
  vi.unstubAllGlobals();
});

it("renders multiple recording pills, switches active clip on seekTo, and triggers add/delete", async () => {
  const onAddRecording = vi.fn();
  const deleteRec = vi.spyOn(tauriApi, "deleteRecording").mockResolvedValue({
    ...multiMeeting,
    recordings: [clip2],
  });
  vi.spyOn(tauriApi, "list_meetings").mockResolvedValue({ items: [], nextCursor: null });
  vi.spyOn(window, "confirm").mockReturnValue(true);

  await act(async () => root.render(createElement(MediaPlayer, {
    meeting: multiMeeting,
    onAddRecording,
  })));

  const pills = [...container.querySelectorAll<HTMLButtonElement>(".clip-pill")];
  expect(pills).toHaveLength(2);
  expect(pills[0].getAttribute("aria-selected")).toBe("true");
  expect(container.querySelector("audio")).not.toBeNull();

  await act(async () => {
    usePlaybackStore.getState().seekTo(multiMeeting.card.id, 12_000, rec2Id);
  });
  const updatedPills = [...container.querySelectorAll<HTMLButtonElement>(".clip-pill")];
  expect(updatedPills[1].getAttribute("aria-selected")).toBe("true");
  expect(container.querySelector("video")).not.toBeNull();

  const addBtn = container.querySelector<HTMLButtonElement>(".compact-add-recording");
  expect(addBtn).not.toBeNull();
  await act(async () => addBtn!.click());
  expect(onAddRecording).toHaveBeenCalledTimes(1);

  const deleteBtn = container.querySelector<HTMLButtonElement>(".player-clip-actions .delete-meeting");
  expect(deleteBtn).not.toBeNull();
  await act(async () => deleteBtn!.click());
  expect(deleteRec).toHaveBeenCalledExactlyOnceWith({
    meetingId: multiMeeting.card.id,
    id: rec2Id,
  });
});

it("passes recordingId when seeking from TranscriptPanel and transcribes new recordings in AiMinutesPanel", async () => {
  const transcribe = vi.spyOn(tauriApi, "transcribe").mockResolvedValue(multiMeeting.transcriptSegments);
  vi.spyOn(tauriApi, "get_meeting").mockResolvedValue(multiMeeting);
  vi.spyOn(tauriApi, "list_meetings").mockResolvedValue({ items: [], nextCursor: null });

  await act(async () => root.render(createElement("div", null,
    createElement(TranscriptPanel, { meeting: multiMeeting }),
    createElement(AiMinutesPanel, {
      meeting: {
        ...multiMeeting,
        aiSummary: {
          language: "en",
          executiveSummary: "Combined summary",
          keyDecisions: [],
          recordingSummaries: [
            { recordingId: rec1Id, summary: "First clip summary" },
            { recordingId: rec2Id, summary: "Second clip summary" },
          ],
        },
      },
      locked: false,
    }))));

  const groupLabels = [...container.querySelectorAll(".transcript-group-label")];
  expect(groupLabels).toHaveLength(2);

  const segmentButtons = [...container.querySelectorAll<HTMLButtonElement>(".segment-seek")];
  await act(async () => segmentButtons[1].click());
  expect(usePlaybackStore.getState().request).toEqual({
    meetingId: multiMeeting.card.id,
    ms: 12_000,
    recordingId: rec2Id,
  });

  const recordingSummaries = [...container.querySelectorAll(".recording-summary-item")];
  expect(recordingSummaries).toHaveLength(2);

  const transcribeBtn = [...container.querySelectorAll<HTMLButtonElement>(".ai-action-group button")]
    .find((btn) => btn.textContent?.toLowerCase().includes("whisper"));
  expect(transcribeBtn).toBeDefined();
  await act(async () => transcribeBtn!.click());
  expect(transcribe).toHaveBeenCalledExactlyOnceWith({
    meetingId: multiMeeting.card.id,
    provider: "openai",
    language: "auto",
  });
});
