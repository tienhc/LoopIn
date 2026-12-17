// @vitest-environment jsdom
import { act, createElement } from "react";
import { createRoot } from "react-dom/client";
import { afterEach, beforeEach, expect, it, vi } from "vitest";
import { dictionaries, detectUiLanguage } from "../../i18n";
import { AudioTestPanel } from "../AudioTestPanel";

const labels = dictionaries[detectUiLanguage()].audioTest;
const getUserMedia = vi.fn<MediaDevices["getUserMedia"]>();
const close = vi.fn(async () => {});
const connect = vi.fn();
const toAnalyser = vi.fn();
const oscillator = {
  frequency: { value: 0 },
  start: vi.fn(),
  stop: vi.fn(),
  connect: vi.fn(),
  onended: null as (() => void) | null,
};
const analyser = {
  fftSize: 0,
  getFloatTimeDomainData(samples: Float32Array) { samples[0] = -0.5; },
};

let container: HTMLDivElement;
let root: ReturnType<typeof createRoot>;

beforeEach(async () => {
  vi.useFakeTimers();
  vi.stubGlobal("IS_REACT_ACT_ENVIRONMENT", true);
  vi.stubGlobal("navigator", { language: navigator.language, mediaDevices: { getUserMedia } });
  vi.stubGlobal("AudioContext", class {
    currentTime = 0;
    destination = {};
    close = close;
    async resume() {}
    createAnalyser() { return analyser; }
    createMediaStreamSource() { return { connect: toAnalyser }; }
    createGain() { return { connect, gain: { setValueAtTime: vi.fn(), linearRampToValueAtTime: vi.fn() } }; }
    createOscillator() {
      oscillator.connect.mockImplementation((gain) => gain);
      return oscillator;
    }
  });
  container = document.createElement("div");
  document.body.append(container);
  root = createRoot(container);
  await act(async () => root.render(createElement(AudioTestPanel)));
});

afterEach(async () => {
  await act(async () => root.unmount());
  container.remove();
  vi.useRealTimers();
  vi.unstubAllGlobals();
  vi.clearAllMocks();
});

async function click(label: string) {
  const button = [...container.querySelectorAll("button")].find((item) => item.textContent === label);
  expect(button).toBeDefined();
  await act(async () => button!.click());
}

function microphone() {
  const stop = vi.fn();
  const track = Object.assign(new EventTarget(), { readyState: "live", stop });
  const stream = { getTracks: () => [track], getAudioTracks: () => [track] } as unknown as MediaStream;
  return { stream, stop };
}

it("meters the live microphone and releases it when the user stops", async () => {
  const mic = microphone();
  getUserMedia.mockResolvedValueOnce(mic.stream);
  await click(labels.testMic);
  await act(async () => { vi.advanceTimersByTime(60); });
  expect(container.querySelector("meter")?.value).toBe(0.5);
  expect(toAnalyser).toHaveBeenCalledWith(analyser);
  expect(connect).not.toHaveBeenCalled();
  await click(labels.stop);
  expect(mic.stop).toHaveBeenCalledOnce();
  expect(close).toHaveBeenCalledOnce();
  expect(container.querySelector("meter")?.value).toBe(0);
});

it("stops a microphone stream granted after the test was cancelled", async () => {
  const mic = microphone();
  let allow!: (stream: MediaStream) => void;
  getUserMedia.mockReturnValueOnce(new Promise((resolve) => { allow = resolve; }));
  await click(labels.testMic);
  await click(labels.stop);
  await act(async () => allow(mic.stream));
  expect(mic.stop).toHaveBeenCalledOnce();
  expect(toAnalyser).not.toHaveBeenCalled();
});

it("plays a time-limited test tone without requesting the microphone", async () => {
  await click(labels.testSpeaker);
  expect(getUserMedia).not.toHaveBeenCalled();
  expect(connect).toHaveBeenCalledOnce();
  expect(oscillator.start).toHaveBeenCalledWith(0);
  expect(oscillator.stop).toHaveBeenCalledWith(0.85);
  await act(async () => oscillator.onended?.());
  expect(container.querySelector('[role="status"]')?.textContent).toBe(labels.speakerFinished);
  expect(close).toHaveBeenCalledOnce();
});
