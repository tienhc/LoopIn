// @vitest-environment jsdom
import { afterEach, expect, it, vi } from "vitest";
import type { LiveSegmentInput } from "../types/meeting";

afterEach(() => {
  vi.restoreAllMocks();
  vi.unstubAllGlobals();
  vi.resetModules();
});

it("does not lock startMs to 00:00 on empty interim results before speech begins at 10s", async () => {
  let instance: {
    lang: string;
    continuous: boolean;
    interimResults: boolean;
    onresult: ((event: { resultIndex: number; results: ArrayLike<{ isFinal: boolean; 0: { transcript: string } }> }) => void) | null;
    onerror: ((event: { error: string }) => void) | null;
    onend: (() => void) | null;
    start: () => void;
    stop: () => void;
    abort: () => void;
  } | null = null;

  class MockRecognition {
    lang = "";
    continuous = false;
    interimResults = false;
    onresult = null;
    onerror = null;
    onend = null;
    start = vi.fn();
    stop = vi.fn();
    abort = vi.fn();
    constructor() {
      instance = this;
    }
  }

  vi.stubGlobal("SpeechRecognition", MockRecognition);
  vi.resetModules();
  const { speechService } = await import("./speechService");

  let now = 0;
  const segments: LiveSegmentInput[] = [];
  await speechService.start({
    language: "vi-VN",
    elapsed: () => now,
    onInterim: vi.fn(),
    onSegment: (segment) => segments.push(segment),
    onUnavailable: vi.fn(),
  });

  expect(instance).not.toBeNull();
  // Engine fires empty interim at 0ms while listening during 10s silence
  instance!.onresult?.({
    resultIndex: 0,
    results: [{ isFinal: false, 0: { transcript: "   " } }],
  });

  // User starts speaking at 10_000ms
  now = 10_000;
  instance!.onresult?.({
    resultIndex: 0,
    results: [{ isFinal: false, 0: { transcript: "Xin chào" } }],
  });

  // Final result arrives at 11_500ms
  now = 11_500;
  instance!.onresult?.({
    resultIndex: 0,
    results: [{ isFinal: true, 0: { transcript: "Xin chào mọi người" } }],
  });

  speechService.stop();
  expect(segments).toHaveLength(1);
  expect(segments[0].startMs).toBe(10_000);
  expect(segments[0].endMs).toBe(11_500);
});
