import type { LiveSegmentInput, SpokenLanguage, UiLanguage } from "../types/meeting";

type SpeechResult = { readonly isFinal: boolean; readonly 0: { transcript: string } };
interface Recognition {
  lang: string;
  continuous: boolean;
  interimResults: boolean;
  processLocally?: boolean;
  onresult: ((event: { resultIndex: number; results: ArrayLike<SpeechResult> }) => void) | null;
  onerror: ((event: { error: string }) => void) | null;
  onend: (() => void) | null;
  start(): void;
  stop(): void;
  abort(): void;
}
type RecognitionClass = {
  new(): Recognition;
  available?(options: { langs: string[]; processLocally: true }): Promise<string>;
};
const speechWindow = window as Window & { SpeechRecognition?: RecognitionClass; webkitSpeechRecognition?: RecognitionClass };
const BrowserRecognition = speechWindow.SpeechRecognition ?? speechWindow.webkitSpeechRecognition;

interface SpeechOptions {
  language: SpokenLanguage;
  elapsed: () => number;
  onInterim: (text: string) => void;
  onSegment: (segment: LiveSegmentInput) => void;
  onUnavailable: () => void;
}

export class SpeechService {
  readonly isSupported = Boolean(BrowserRecognition);
  private current?: Recognition;
  private retryTimer?: ReturnType<typeof setTimeout>;
  private generation = 0;

  async start(options: SpeechOptions) {
    this.stop();
    if (!BrowserRecognition) return;
    const Recognition = BrowserRecognition;
    const generation = this.generation;
    const local = await Recognition.available?.({ langs: [options.language], processLocally: true })
      .then((status) => status === "available", () => false);
    if (generation !== this.generation) return;
    let failures = 0;

    const restart = () => {
      if (this.generation !== generation) return;
      if (failures >= 3) {
        options.onUnavailable();
        return;
      }
      this.retryTimer = setTimeout(open, Math.min(4_000, 350 * 2 ** failures));
    };

    const open = () => {
      if (this.generation !== generation) return;
      try {
        const recognition = new Recognition();
        const pending = new Map<number, number>();
        let lastFinal = -1;
        this.current = recognition;
        recognition.lang = options.language;
        recognition.continuous = true;
        recognition.interimResults = true;
        if (local && "processLocally" in recognition) recognition.processLocally = true;
        recognition.onresult = ({ resultIndex, results }) => {
          if (this.current !== recognition) return;
          failures = 0;
          const now = options.elapsed();
          for (let i = resultIndex; i < results.length; i++) {
            const result = results[i];
            const text = result[0].transcript.trim();
            if (result.isFinal && i > lastFinal) {
              lastFinal = i;
              const startMs = pending.get(i) ?? now;
              pending.delete(i);
              if (text) options.onSegment({
                id: crypto.randomUUID(), startMs, endMs: Math.max(startMs, now),
                text: Array.from(text).slice(0, 16384).join(""),
                language: options.language.slice(0, 2) as UiLanguage,
              });
            } else if (!result.isFinal) {
              if (text && !pending.has(i)) {
                pending.set(i, now);
              } else if (!text) {
                pending.delete(i);
              }
            }
          }
          const interim = Array.from(results).filter((result) => !result.isFinal)
            .map((result) => result[0].transcript).join(" ").trim();
          options.onInterim(interim);
        };
        recognition.onerror = ({ error }) => {
          if (this.current !== recognition) return;
          if ((import.meta as ImportMeta & { env?: { DEV?: boolean } }).env?.DEV) {
            console.warn("loopin_speech_error", error);
          }
          if (["not-allowed", "service-not-allowed", "language-not-supported"].includes(error)) {
            failures = 3;
          } else if (error !== "aborted") {
            failures++;
          }
        };
        recognition.onend = () => {
          if (this.current !== recognition) return;
          this.current = undefined;
          options.onInterim("");
          restart();
        };
        recognition.start();
      } catch {
        this.current = undefined;
        failures++;
        restart();
      }
    };

    open();
  }

  stop() {
    this.generation++;
    clearTimeout(this.retryTimer);
    const recognition = this.current;
    this.current = undefined;
    if (recognition) {
      recognition.onresult = recognition.onerror = recognition.onend = null;
      try {
        recognition.abort();
      } catch {
        // The runtime may already have torn down the recognition session.
      }
    }
  }
}

export const speechService = new SpeechService();

