// @vitest-environment jsdom
import { afterEach, beforeEach, expect, it, vi } from "vitest";
import { meeting } from "../components/__tests__/meetingFixture";
import { recorderService, useRecorder } from "./recorderService";
import { tauriApi } from "./tauriApi";

function track(kind: "audio" | "video") {
  return {
    kind, readyState: "live", label: "Window", onended: null,
    getSettings: () => ({ displaySurface: "window" }),
    stop: vi.fn(),
  };
}

class Stream {
  constructor(private tracks: ReturnType<typeof track>[]) {}
  getTracks = () => this.tracks;
  getVideoTracks = () => this.tracks.filter(({ kind }) => kind === "video");
  getAudioTracks = () => this.tracks.filter(({ kind }) => kind === "audio");
}

class Recorder {
  static isTypeSupported = () => true;
  state = "inactive";
  onstop: (() => void) | null = null;
  start = vi.fn(() => { this.state = "recording"; });
  stop = vi.fn(() => { this.state = "inactive"; this.onstop?.(); });
}

const display = vi.fn();
const connect = vi.fn();
const audioSource = vi.fn(() => ({ connect, disconnect: vi.fn() }));
let original: ReturnType<typeof track>;

beforeEach(() => {
  useRecorder.setState(useRecorder.getInitialState());
  original = track("video");
  display.mockReset().mockResolvedValueOnce(new Stream([original]));
  audioSource.mockClear();
  Object.defineProperty(navigator, "mediaDevices", {
    configurable: true,
    value: {
      getDisplayMedia: display,
      getUserMedia: vi.fn().mockRejectedValue(new DOMException("Denied", "NotAllowedError")),
    },
  });
  vi.spyOn(HTMLMediaElement.prototype, "play").mockResolvedValue();
  vi.spyOn(HTMLMediaElement.prototype, "pause").mockImplementation(() => {});
  vi.spyOn(HTMLVideoElement.prototype, "videoWidth", "get").mockReturnValue(1280);
  vi.spyOn(HTMLVideoElement.prototype, "videoHeight", "get").mockReturnValue(720);
  vi.spyOn(HTMLCanvasElement.prototype, "getContext").mockReturnValue({
    fillRect: vi.fn(), drawImage: vi.fn(),
  } as unknown as CanvasRenderingContext2D);
  Object.defineProperty(HTMLCanvasElement.prototype, "captureStream", {
    configurable: true,
    value: () => new Stream([track("video")]),
  });
  vi.stubGlobal("MediaStream", Stream);
  vi.stubGlobal("MediaRecorder", Recorder);
  vi.stubGlobal("AudioContext", class {
    state = "running";
    resume = vi.fn().mockResolvedValue(undefined);
    close = vi.fn().mockResolvedValue(undefined);
    createMediaStreamDestination = () => ({ stream: new Stream([track("audio")]) });
    createMediaStreamSource = audioSource;
    createGain = () => ({ gain: { setTargetAtTime: vi.fn() }, connect });
    createAnalyser = () => ({ fftSize: 1024, connect, getFloatTimeDomainData: vi.fn() });
    createConstantSource = () => ({ offset: {}, connect, start: vi.fn() });
    createDynamicsCompressor = () => ({ threshold: {}, knee: {}, ratio: {}, attack: {}, release: {}, connect });
  });
  vi.spyOn(tauriApi, "startRecordingSession").mockImplementation(async ({ sessionId, meetingId }) => ({
    sessionId, meetingId, activeMs: 0, state: "recording",
  }));
  vi.spyOn(tauriApi, "finalizeRecordingSession").mockResolvedValue({
    meeting: meeting.card,
    media: { mime: "video/webm", playbackPath: null },
    recording: {
      id: "00000000-0000-4000-8000-000000000099",
      meetingId: meeting.card.id,
      sortOrder: 0,
      recordingMode: "screen",
      media: { mime: "video/webm", playbackPath: null },
      durationMs: 1000,
      createdAt: 1,
    },
  });
  vi.spyOn(tauriApi, "list_meetings").mockResolvedValue({ items: [], nextCursor: null });
});

afterEach(async () => {
  await recorderService.stop();
  Reflect.deleteProperty(navigator, "mediaDevices");
  Reflect.deleteProperty(HTMLCanvasElement.prototype, "captureStream");
  vi.restoreAllMocks();
  vi.unstubAllGlobals();
  vi.useRealTimers();
});

it("keeps video recording when audio permissions are denied and a window switch is cancelled", async () => {
  await Promise.all([recorderService.start(meeting), recorderService.start(meeting)]);
  const source = useRecorder.getState().source;
  expect(source).toMatchObject({ hasSystemAudio: false, micIssue: "micDenied" });
  expect(tauriApi.startRecordingSession).toHaveBeenCalledTimes(1);
  display.mockRejectedValueOnce(new DOMException("Cancelled", "NotAllowedError"));
  await recorderService.switchAppWindow();

  expect(useRecorder.getState()).toMatchObject({ status: "recording", switching: false, source, error: null });
  expect(original.stop).not.toHaveBeenCalled();
  expect(tauriApi.finalizeRecordingSession).not.toHaveBeenCalled();
  await Promise.all([recorderService.stop(), recorderService.stop()]);
  expect(tauriApi.finalizeRecordingSession).toHaveBeenCalledTimes(1);
  expect(original.stop).toHaveBeenCalledTimes(1);
});

it("disposes a candidate if its audio graph cannot be connected", async () => {
  await recorderService.start(meeting);
  const source = useRecorder.getState().source;
  const video = track("video");
  const sound = track("audio");
  display.mockResolvedValueOnce(new Stream([video, sound]));
  audioSource.mockImplementationOnce(() => { throw new DOMException("Device unavailable", "InvalidStateError"); });
  await recorderService.switchAppWindow();

  expect(useRecorder.getState()).toMatchObject({
    status: "recording", switching: false, source, error: { messageKey: "capture_unavailable" },
  });
  expect(original.stop).not.toHaveBeenCalled();
  expect(video.stop).toHaveBeenCalledTimes(1);
  expect(sound.stop).toHaveBeenCalledTimes(1);
});

it("stops a newly picked track if recording ended while the picker was open", async () => {
  await recorderService.start(meeting);
  let select!: (stream: Stream) => void;
  display.mockReturnValueOnce(new Promise<Stream>((resolve) => { select = resolve; }));
  const candidate = track("video");
  const switching = recorderService.switchAppWindow();
  await recorderService.stop();
  select(new Stream([candidate]));
  await switching;

  expect(useRecorder.getState()).toMatchObject({ status: "idle", source: null, switching: false });
  expect(original.stop).toHaveBeenCalledTimes(1);
  expect(candidate.stop).toHaveBeenCalledTimes(1);
});

it("starts without a microphone when the permission prompt stays pending", async () => {
  vi.useFakeTimers();
  let allow!: (stream: Stream) => void;
  vi.mocked(navigator.mediaDevices.getUserMedia).mockReturnValueOnce(
    new Promise<Stream>((resolve) => { allow = resolve; }) as unknown as Promise<MediaStream>,
  );
  const start = recorderService.start(meeting);
  await vi.advanceTimersByTimeAsync(15_000);
  await start;
  expect(useRecorder.getState()).toMatchObject({ status: "recording", source: { micIssue: "micUnavailable" } });

  const lateMicrophone = track("audio");
  allow(new Stream([lateMicrophone]));
  await Promise.resolve();
  expect(lateMicrophone.stop).toHaveBeenCalledTimes(1);
  expect(original.stop).not.toHaveBeenCalled();
});
