import { describe, expect, it } from "vitest";
import {
  GEMINI_MODEL_COOLDOWN_MS,
  appendAsrToken,
  createGeminiModelPool,
  parseGeminiAsrTranscription,
  parseGeminiTimestamp,
  pickLatestGeminiModel,
  rankGeminiModels,
  runWithGeminiModelPool,
} from "../webAi";
import { downsampleTo16kInt16, encodeWav16kMono } from "../webAudio";
import { normalizeSearch, sanitizeFolderName } from "../webNames";

describe("webAi pure helpers", () => {
  it("groups Gemini ASR word offsets and keeps CJK spacing clean", () => {
    const output = {
      candidates: [
        {
          content: {
            parts: [
              {
                audioTranscription: {
                  languageCode: "vi-VN",
                  text: "Xin chào. Bạn khỏe không?",
                  words: [
                    { word: "Xin", startOffset: "10.1s", endOffset: "10.4s" },
                    { word: "chào.", startOffset: "10.4s", endOffset: "10.9s" },
                    { word: "Bạn", startOffset: "12.5s", endOffset: "12.8s" },
                    { word: "khỏe?", startOffset: "12.8s", endOffset: "13.3s" },
                  ],
                },
              },
            ],
          },
        },
      ],
    };
    const parsed = parseGeminiAsrTranscription(output);
    expect(parsed).not.toBeNull();
    expect(parsed?.language).toBe("vi-VN");
    expect(parsed?.segments).toEqual([
      { start: 10.1, end: 10.9, text: "Xin chào." },
      { start: 12.5, end: 13.3, text: "Bạn khỏe?" },
    ]);

    expect(appendAsrToken("会議", "です")).toBe("会議です");
    expect(appendAsrToken("Hello", ",")).toBe("Hello,");
    expect(appendAsrToken("Hello", "world")).toBe("Hello world");
  });

  it("throws no_speech_detected on empty ASR transcription and returns null when absent", () => {
    expect(parseGeminiAsrTranscription({ candidates: [{ content: { parts: [{ text: "{}" }] } }] })).toBeNull();
    expect(() =>
      parseGeminiAsrTranscription({
        candidates: [{ content: { parts: [{ audioTranscription: { text: "", words: [] } }] } }],
      }),
    ).toThrow();
  });

  it("parses MM:SS.s, HH:MM:SS.s, and numeric timestamps properly", () => {
    expect(parseGeminiTimestamp("01:21.2")).toBeCloseTo(81.2, 3);
    expect(parseGeminiTimestamp("01:01:01.5")).toBeCloseTo(3661.5, 3);
    expect(parseGeminiTimestamp(12.5)).toBeCloseTo(12.5, 3);
    expect(parseGeminiTimestamp("-2")).toBeNull();
    expect(parseGeminiTimestamp("invalid")).toBeNull();
  });

  it("picks latest Flash model and excludes transcribe/tts/embedding models", () => {
    const modelsPayload = {
      models: [
        { name: "models/gemini-transcribe-1", supportedGenerationMethods: ["generateContent"] },
        { name: "models/gemini-2.5-flash", supportedGenerationMethods: ["generateContent"] },
        { name: "models/gemini-3.5-flash-lite", supportedGenerationMethods: ["generateContent"] },
        { name: "models/gemini-2.5-flash-tts", supportedGenerationMethods: ["generateContent"] },
        { name: "models/text-embedding-004", supportedGenerationMethods: ["embedContent"] },
      ],
    };
    expect(pickLatestGeminiModel(modelsPayload)).toBe("gemini-3.5-flash-lite");
    expect(pickLatestGeminiModel(modelsPayload, "gemini-3.5-flash-lite")).toBe("gemini-2.5-flash");
  });

  it("ranks, deduplicates snapshots, rotates on 429/503, and recovers after 60s cooldown", async () => {
    const modelsPayload = {
      models: [
        { name: "models/gemini-3.5-flash-lite-001", supportedGenerationMethods: ["generateContent"] },
        { name: "models/gemini-3.5-flash-lite", supportedGenerationMethods: ["generateContent"] },
        { name: "models/gemini-3.5-flash-lite-latest", supportedGenerationMethods: ["generateContent"] },
        { name: "models/gemini-3.1-flash-lite", supportedGenerationMethods: ["generateContent"] },
        { name: "models/gemini-3.8-flash", supportedGenerationMethods: ["generateContent"] },
        { name: "models/gemini-2.5-flash-04-17", supportedGenerationMethods: ["generateContent"] },
        { name: "models/gemini-2.5-flash", supportedGenerationMethods: ["generateContent"] },
        { name: "models/gemini-3.0-flash-preview", supportedGenerationMethods: ["generateContent"] },
        { name: "models/gemini-2.5-pro", supportedGenerationMethods: ["generateContent"] },
      ],
    };
    expect(rankGeminiModels(modelsPayload)).toEqual([
      "gemini-3.5-flash-lite",
      "gemini-3.1-flash-lite",
      "gemini-3.8-flash",
      "gemini-2.5-flash",
      "gemini-3.0-flash-preview",
      "gemini-2.5-pro",
    ]);

    let nowMs = 1_000_000;
    const sleeps: number[] = [];
    const trace: string[] = [];
    const pool = createGeminiModelPool();
    pool.setModels(["m1", "m2", "m3"], nowMs);

    const run = async (failCooldown: string[] = [], unavailable: string[] = [], waitForCooldown = true) =>
      await runWithGeminiModelPool(
        pool,
        {
          waitForCooldown,
          now: () => nowMs,
          sleep: async (ms) => {
            sleeps.push(ms);
            nowMs += ms;
          },
        },
        async (model) => {
          trace.push(model);
          if (unavailable.includes(model)) {
            return { kind: "unavailable", error: { messageKey: "provider_rejected", retryable: false, details: null } };
          }
          if (failCooldown.includes(model)) {
            return { kind: "cooldown", error: { messageKey: "rate_limited", retryable: true, details: null } };
          }
          return { kind: "ok", value: model };
        },
      );

    expect(await run(["m1"])).toBe("m2");
    expect(sleeps).toEqual([]);

    nowMs += 30_000;
    expect(await run(["m1"])).toBe("m2");

    nowMs += 30_000; // +60s: tries m1 again -> 429 -> m2 -> 429 -> m3
    expect(await run(["m1", "m2"])).toBe("m3");
    expect(sleeps).toEqual([]);

    // Staggered cooldowns -> waits only for the earliest expiring model (5s), then wraps to m1.
    pool.markCooldown("m1", nowMs, 5_000);
    pool.markCooldown("m2", nowMs, 40_000);
    pool.markCooldown("m3", nowMs, GEMINI_MODEL_COOLDOWN_MS);
    expect(await run([])).toBe("m1");
    expect(sleeps).toEqual([5_000]);

    // Exhausted across all models + 1 wrap-around wait -> rejects after one 60s wait instead of looping forever.
    pool.markCooldown("m1", nowMs, GEMINI_MODEL_COOLDOWN_MS);
    pool.markCooldown("m2", nowMs, GEMINI_MODEL_COOLDOWN_MS);
    pool.markCooldown("m3", nowMs, GEMINI_MODEL_COOLDOWN_MS);
    sleeps.length = 0;
    await expect(run(["m1", "m2", "m3"])).rejects.toMatchObject({ messageKey: "rate_limited" });
    expect(sleeps).toEqual([GEMINI_MODEL_COOLDOWN_MS]);

    // Live mode never sleeps when all active models are cooling.
    sleeps.length = 0;
    await expect(run([], [], false)).rejects.toMatchObject({ messageKey: "rate_limited" });
    expect(sleeps).toEqual([]);

    // 404 permanently disables m1, fatal error stops immediately.
    nowMs += 120_000;
    expect(await run([], ["m1"])).toBe("m2");
    expect(pool.isBlocked("m1", nowMs + 999_000)).toBe(true);

    await expect(
      runWithGeminiModelPool(
        pool,
        { waitForCooldown: true, now: () => nowMs },
        async () => ({ kind: "fatal", error: { messageKey: "reauth_required", retryable: false, details: null } }),
      ),
    ).rejects.toMatchObject({ messageKey: "reauth_required" });
    expect(pool.isBlocked("m2", nowMs)).toBe(false);
    expect(trace.slice(0, 6)).toEqual(["m1", "m2", "m2", "m1", "m2", "m3"]);
  });
});

describe("webNames and webAudio helpers", () => {
  it("sanitizes folder names safely for Windows/Drive compatibility", () => {
    expect(sanitizeFolderName("  Tie\u{302}\u{301}ng  Việt/会議? ")).toBe("Tiếng Việt_会議_");
    expect(sanitizeFolderName("CON")).toBe("_CON");
    expect(sanitizeFolderName("COM¹.txt")).toBe("_COM¹.txt");
    expect(sanitizeFolderName("   ")).toBe("meeting");
    expect(sanitizeFolderName("Họp会議".repeat(30)).length).toBeLessThanOrEqual(80);
  });

  it("normalizes Vietnamese diacritics and đ/Đ in search", () => {
    expect(normalizeSearch("Đánh giá Kế hoạch 会議")).toBe("danh gia ke hoach 会議");
  });

  it("encodes valid 16kHz mono PCM WAV headers", () => {
    const pcm = downsampleTo16kInt16(new Float32Array(480), 48_000);
    expect(pcm.length).toBe(160);
    const wav = encodeWav16kMono(pcm);
    expect(wav.byteLength).toBe(44 + 160 * 2);
    expect(String.fromCharCode(...wav.slice(0, 4))).toBe("RIFF");
    expect(String.fromCharCode(...wav.slice(8, 12))).toBe("WAVE");
  });
});
