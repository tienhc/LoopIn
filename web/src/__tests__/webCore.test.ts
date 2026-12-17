import { describe, expect, it } from "vitest";
import {
  appendAsrToken,
  parseGeminiAsrTranscription,
  parseGeminiTimestamp,
  pickLatestGeminiModel,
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
