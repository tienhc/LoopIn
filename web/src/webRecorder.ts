import { create } from "zustand";
import { recordingError, ScreenCapture, type ScreenSource } from "../../src/services/screenCapture";
import { speechService } from "../../src/services/speechService";
import { useMeetingStore } from "../../src/store/useMeetingStore";
import type {
  IpcError, LiveSegmentInput, MediaMime, Meeting, RecoveryEntry, SavedRecording,
  SpokenLanguage, TranscriptSegment, UiLanguage,
} from "../../src/types/meeting";
import { setUnloadGuard } from "./tauriShim";
import { formatLiveSpeechError, normalizeIpcError, tauriApi } from "./webApi";
import { computeRms, downsampleTo16kInt16, encodeWav16kMono, probeBlobDurationMs } from "./webAudio";
import { webDb } from "./webDb";

void formatLiveSpeechError; // Keep import check aligned with desktop boundary when needed.

export type CaptureMode = "screen" | "wasapi" | "import";
type CaptureStatus = "idle" | "starting" | "recording" | "paused" | "saving";
type Channel = "mic" | "system";
type Gain = { value: number; muted: boolean };
type State = {
  meetingId: string | null;
  sessionId: string | null;
  mode: CaptureMode;
  status: CaptureStatus;
  elapsedMs: number;
  source: ScreenSource | null;
  systemHint: boolean;
  switching: boolean;
  pendingTransport: boolean;
  gains: Record<Channel, Gain>;
  micLevel: number;
  systemLevel: number;
  error: IpcError | null;
  speechError: IpcError | null;
  speechEnabled: boolean;
  interim: string;
  recovery: RecoveryEntry[];
};

export const useRecorder = create<State>(() => ({
  meetingId: null,
  sessionId: null,
  mode: "wasapi",
  status: "idle",
  elapsedMs: 0,
  micLevel: 0,
  systemLevel: 0,
  source: null,
  systemHint: false,
  switching: false,
  pendingTransport: false,
  gains: { mic: { value: 1, muted: false }, system: { value: 1, muted: false } },
  error: null,
  speechError: null,
  speechEnabled: false,
  interim: "",
  recovery: [],
}));

const get = useRecorder.getState;
const set = useRecorder.setState;
const apply = (saved: SavedRecording) => useMeetingStore.getState().applyRecording(saved);

setUnloadGuard(() => get().status !== "idle");

function getAudioContextCtor(): typeof AudioContext | null {
  const w = window as unknown as { AudioContext?: typeof AudioContext; webkitAudioContext?: typeof AudioContext };
  return w.AudioContext ?? w.webkitAudioContext ?? null;
}

function pickSupportedAudioMime(): { mimeType: string; mediaMime: MediaMime } | null {
  if (typeof MediaRecorder === "undefined") return null;
  const candidates: Array<{ mimeType: string; mediaMime: MediaMime }> = [
    { mimeType: "audio/mp4;codecs=mp4a.40.2", mediaMime: "audio/mp4" },
    { mimeType: "audio/mp4", mediaMime: "audio/mp4" },
    { mimeType: "audio/webm;codecs=opus", mediaMime: "audio/webm" },
    { mimeType: "audio/webm", mediaMime: "audio/webm" },
  ];
  for (const item of candidates) {
    try {
      if (MediaRecorder.isTypeSupported(item.mimeType)) return item;
    } catch {
      // Ignore probe error on older WebKit builds.
    }
  }
  return null;
}

interface MicSession {
  meetingId: string;
  sessionId: string;
  mediaMime: MediaMime;
  stream: MediaStream;
  recorder: MediaRecorder;
  chunks: Blob[];
  stopped: Promise<void>;
  ctx: AudioContext;
  gainNode: GainNode;
  analyser: AnalyserNode;
  samples: Float32Array<ArrayBuffer>;
  processor: ScriptProcessorNode;
  pcmQueue: Int16Array[];
  pcmSamples: number;
  sliceStartMs: number;
  accumulatedMs: number;
  startedAt: number | null;
  wakeLock: { release: () => Promise<void> } | null;
  visibilityHandler?: () => void;
}

class WebRecorderService {
  private screen?: ScreenCapture;
  private mic?: MicSession;
  private language: SpokenLanguage = "vi-VN";
  private timer?: ReturnType<typeof setInterval>;
  private startup?: Promise<void>;
  private speechWrites = Promise.resolve();
  private speechGen = 0;
  private abortSpeech?: () => void;
  private liveQueue = Promise.resolve();
  private livePending = 0;
  private liveFailures = 0;
  private liveBackoffMs = 0;
  private stopTask?: Promise<void>;

  initialize() {
    this.startup ??= Promise.resolve();
    return this.startup;
  }

  async recover() {
    return [] as RecoveryEntry[];
  }

  get isSupported() {
    return (typeof navigator.mediaDevices?.getUserMedia === "function" && typeof MediaRecorder !== "undefined")
      || speechService.isSupported;
  }

  setMode(mode: CaptureMode) {
    if (get().status === "idle") set({ mode, error: null });
  }

  async start(meeting: Meeting) {
    if (get().status !== "idle") return;
    const { mode } = get();
    const meetingId = meeting.card.id;
    const sessionId = crypto.randomUUID();
    this.language = meeting.card.spokenLanguage;

    if (mode === "import") {
      // Trigger file picker synchronously before awaiting state updates (iOS Safari requirement).
      const importTask = tauriApi.importAudio({ meetingId });
      set({
        meetingId, sessionId, status: "starting", elapsedMs: 0, error: null,
        micLevel: 0, systemLevel: 0, systemHint: false, source: null, interim: "", speechError: null,
      });
      try {
        apply(await importTask);
      } catch (error) {
        const failure = normalizeIpcError(error);
        if (failure.messageKey !== "cancelled") set({ error: failure });
      } finally {
        set({ status: "idle", sessionId: null });
      }
      return;
    }

    set({
      meetingId, sessionId, status: "starting", elapsedMs: 0, error: null,
      micLevel: 0, systemLevel: 0, systemHint: false, source: null, interim: "", speechError: null,
    });

    try {
      if (mode === "screen") {
        this.screen = new ScreenCapture(meetingId, sessionId, {
          source: (source) => {
            const state = get();
            set({
              source,
              systemHint: !source.ended && !source.hasSystemAudio
                && (state.source?.stream !== source.stream || state.systemHint || Boolean(state.source?.hasSystemAudio)),
            });
          },
          failed: (error) => { set({ error }); void this.stop(); },
          paused: () => this.onPause(this.screen?.elapsed() ?? get().elapsedMs),
          interrupted: () => set({ error: recordingError("capture_interrupted") }),
        });
        await this.screen.start(...this.effectiveGains());
        this.screen.setGains(...this.effectiveGains());
        this.timer = setInterval(() => {
          if (get().status !== "recording" || !this.screen) return;
          const [micLevel, systemLevel] = this.screen.levels();
          set({ elapsedMs: this.screen.elapsed(), micLevel, systemLevel });
        }, 100);
      } else {
        await this.startMicrophoneSession(meetingId, sessionId);
      }
      set({ status: "recording" });
      this.startSpeech();
      const failure = get().error;
      if (failure && failure.messageKey !== "capture_degraded") void this.stop();
    } catch (error) {
      this.cleanupMicSession();
      this.screen = undefined;
      clearInterval(this.timer);
      const failure = normalizeIpcError(error);
      set({
        status: "idle", sessionId: null, source: null, systemHint: false,
        error: failure.messageKey === "cancelled" ? null : failure,
      });
    }
  }

  private async startMicrophoneSession(meetingId: string, sessionId: string) {
    if (!navigator.mediaDevices?.getUserMedia || typeof MediaRecorder === "undefined") {
      throw recordingError("capture_unavailable");
    }
    const pickedMime = pickSupportedAudioMime();
    if (!pickedMime) throw recordingError("unsupported_media");
    const Ctor = getAudioContextCtor();
    if (!Ctor) throw recordingError("capture_unavailable");

    const ctx = new Ctor();
    void ctx.resume().catch(() => {});

    let stream: MediaStream;
    try {
      stream = await navigator.mediaDevices.getUserMedia({
        audio: { echoCancellation: true, noiseSuppression: true, autoGainControl: true },
        video: false,
      });
    } catch (error) {
      await ctx.close().catch(() => {});
      const name = error instanceof DOMException ? error.name : "";
      if (name === "NotAllowedError" || name === "SecurityError") throw recordingError("permission_denied");
      throw recordingError("capture_unavailable");
    }

    const track = stream.getAudioTracks()[0];
    if (!track || track.readyState !== "live") {
      stream.getTracks().forEach((t) => t.stop());
      await ctx.close().catch(() => {});
      throw recordingError("capture_unavailable");
    }

    const sourceNode = ctx.createMediaStreamSource(stream);
    const gainNode = ctx.createGain();
    const [micGain] = this.effectiveGains();
    gainNode.gain.value = micGain;
    const analyser = ctx.createAnalyser();
    analyser.fftSize = 1024;
    const samples = new Float32Array(analyser.fftSize);

    const processor = ctx.createScriptProcessor(4096, 1, 1);
    const silentSink = ctx.createGain();
    silentSink.gain.value = 0;

    sourceNode.connect(gainNode);
    gainNode.connect(analyser);
    analyser.connect(processor);
    processor.connect(silentSink);
    silentSink.connect(ctx.destination);

    let recorder: MediaRecorder | undefined;
    try {
      if (typeof ctx.createMediaStreamDestination === "function") {
        const dest = ctx.createMediaStreamDestination();
        gainNode.connect(dest);
        recorder = new MediaRecorder(dest.stream, { mimeType: pickedMime.mimeType });
      }
    } catch {
      recorder = undefined;
    }
    if (!recorder) {
      try {
        recorder = new MediaRecorder(stream, { mimeType: pickedMime.mimeType });
      } catch {
        recorder = new MediaRecorder(stream);
      }
    }

    const chunks: Blob[] = [];
    const stopped = new Promise<void>((resolve) => {
      recorder.onstop = () => resolve();
      recorder.onerror = () => resolve();
    });
    recorder.ondataavailable = ({ data }) => {
      if (data.size > 0) chunks.push(data);
    };

    const micSession: MicSession = {
      meetingId,
      sessionId,
      mediaMime: pickedMime.mediaMime,
      stream,
      recorder,
      chunks,
      stopped,
      ctx,
      gainNode,
      analyser,
      samples,
      processor,
      pcmQueue: [],
      pcmSamples: 0,
      sliceStartMs: 0,
      accumulatedMs: 0,
      startedAt: Date.now(),
      wakeLock: null,
    };

    processor.onaudioprocess = (event) => {
      const state = get();
      if (this.mic !== micSession || state.status !== "recording" || !state.speechEnabled) return;
      const input = event.inputBuffer.getChannelData(0);
      const downsampled = downsampleTo16kInt16(input, ctx.sampleRate);
      if (downsampled.length === 0) return;
      if (micSession.pcmSamples === 0) {
        micSession.sliceStartMs = this.micElapsed(micSession);
      }
      micSession.pcmQueue.push(downsampled);
      micSession.pcmSamples += downsampled.length;

      const targetSamples = Math.round((5_500 + this.liveBackoffMs) * 16);
      if (micSession.pcmSamples >= targetSamples) {
        this.flushMicLiveBuffer(micSession, this.speechGen);
      }
    };

    track.addEventListener("ended", () => {
      if (this.mic === micSession && get().status !== "saving" && get().status !== "idle") {
        set({ error: recordingError("capture_interrupted") });
        void this.stop();
      }
    }, { once: true });

    const requestWakeLock = async () => {
      try {
        const nav = navigator as unknown as { wakeLock?: { request: (type: "screen") => Promise<{ release: () => Promise<void> }> } };
        if (nav.wakeLock && !micSession.wakeLock) {
          micSession.wakeLock = await nav.wakeLock.request("screen");
        }
      } catch {
        // Ignore unsupported wake lock.
      }
    };
    micSession.visibilityHandler = () => {
      if (document.visibilityState === "visible" && this.mic === micSession && get().status === "recording") {
        micSession.wakeLock = null;
        void requestWakeLock();
      }
    };
    document.addEventListener("visibilitychange", micSession.visibilityHandler);
    void requestWakeLock();

    recorder.start(1000);
    this.mic = micSession;

    this.timer = setInterval(() => {
      if (this.mic !== micSession || get().status !== "recording") return;
      micSession.analyser.getFloatTimeDomainData(micSession.samples);
      let peak = 0;
      for (let i = 0; i < micSession.samples.length; i++) {
        const abs = Math.abs(micSession.samples[i]);
        if (abs > peak) peak = abs;
      }
      set({ elapsedMs: this.micElapsed(micSession), micLevel: Math.min(1, peak), systemLevel: 0 });
    }, 100);
  }

  private micElapsed(mic: MicSession): number {
    return mic.accumulatedMs + (mic.startedAt !== null ? Math.max(0, Date.now() - mic.startedAt) : 0);
  }

  private flushMicLiveBuffer(mic: MicSession, gen: number, allowShortFinal = false): void {
    if (mic.pcmSamples === 0) return;
    const minSamples = allowShortFinal ? 24_000 : 80_000;
    if (mic.pcmSamples < minSamples && !allowShortFinal) return;

    const merged = new Int16Array(mic.pcmSamples);
    let offset = 0;
    for (const chunk of mic.pcmQueue) {
      merged.set(chunk, offset);
      offset += chunk.length;
    }
    const sliceStartMs = mic.sliceStartMs;
    const sliceEndMs = Math.max(sliceStartMs + 500, this.micElapsed(mic));
    mic.pcmQueue = [];
    mic.pcmSamples = 0;

    if (merged.length < minSamples || computeRms(merged) < 0.004 || this.livePending >= 2) {
      return;
    }

    const wavBytes = encodeWav16kMono(merged);
    const lang = this.language;
    this.livePending++;
    this.liveQueue = this.liveQueue.then(async () => {
      if (gen !== this.speechGen && !allowShortFinal) return;
      try {
        const segments = await tauriApi.transcribeLiveChunk(wavBytes, {
          meetingId: mic.meetingId,
          sessionId: mic.sessionId,
          startMs: sliceStartMs,
          endMs: sliceEndMs,
          mime: "audio/wav",
          language: lang,
        });
        if (gen !== this.speechGen && !allowShortFinal) return;
        this.liveFailures = 0;
        this.liveBackoffMs = 0;
        if (segments.length > 0) {
          set({ speechError: null });
          this.applyLiveResult(mic.meetingId, mic.sessionId, segments);
        }
      } catch (error) {
        const kind = this.handleLiveError(gen, error);
        if (kind === "retry") {
          this.liveFailures++;
          if (this.liveFailures >= 4) {
            set({ speechError: normalizeIpcError(error), interim: "" });
            this.stopSpeech();
          }
        }
      }
    }).finally(() => {
      this.livePending = Math.max(0, this.livePending - 1);
    });
  }

  private cleanupMicSession(): void {
    const mic = this.mic;
    this.mic = undefined;
    if (!mic) return;
    if (mic.visibilityHandler) {
      document.removeEventListener("visibilitychange", mic.visibilityHandler);
    }
    void mic.wakeLock?.release().catch(() => {});
    mic.processor.onaudioprocess = null;
    try { mic.processor.disconnect(); } catch { /* ignore */ }
    mic.stream.getTracks().forEach((t) => t.stop());
    void mic.ctx.close().catch(() => {});
  }

  async switchAppWindow() {
    const screen = this.screen;
    if (!screen || get().switching || !["recording", "paused"].includes(get().status)) return;
    set({ switching: true });
    try {
      await screen.switchAppWindow();
    } catch (error) {
      const failure = normalizeIpcError(error);
      if (this.screen === screen && failure.messageKey !== "cancelled") set({ error: failure });
    } finally {
      if (this.screen === screen) set({ switching: false });
    }
  }

  elapsed(meetingId: string) {
    const state = get();
    if (state.meetingId !== meetingId || state.status === "idle") return null;
    if (this.screen) return this.screen.elapsed();
    if (this.mic) return this.micElapsed(this.mic);
    return state.elapsedMs;
  }

  private onPause(elapsedMs: number) {
    this.stopSpeech();
    set({ status: "paused", elapsedMs, micLevel: 0, systemLevel: 0, interim: "" });
  }

  async togglePause() {
    const { status, sessionId, pendingTransport } = get();
    if (!sessionId || pendingTransport || (status !== "recording" && status !== "paused")) return;
    const pause = status === "recording";
    set({ pendingTransport: true });
    try {
      if (this.screen) {
        if (pause && this.screen.pause()) this.onPause(this.screen.elapsed());
        if (!pause && this.screen.resume()) {
          set({ status: "recording" });
          this.startSpeech();
        }
      } else if (this.mic) {
        const mic = this.mic;
        if (pause) {
          try { mic.recorder.pause(); } catch { /* Some Safari versions disallow pause */ }
          mic.accumulatedMs = this.micElapsed(mic);
          mic.startedAt = null;
          this.onPause(mic.accumulatedMs);
        } else {
          try { mic.recorder.resume(); } catch { /* ignore */ }
          mic.startedAt = Date.now();
          void mic.ctx.resume().catch(() => {});
          set({ status: "recording", elapsedMs: mic.accumulatedMs });
          this.startSpeech();
        }
      }
    } catch (error) {
      if (get().sessionId === sessionId && get().status !== "saving") set({ error: normalizeIpcError(error) });
    } finally {
      if (get().sessionId === sessionId) set({ pendingTransport: false });
    }
  }

  stop() {
    if (this.stopTask) return this.stopTask;
    const { sessionId, status } = get();
    if (!sessionId || (status !== "recording" && status !== "paused")) return Promise.resolve();
    this.stopTask = this.finalize(sessionId).finally(() => { this.stopTask = undefined; });
    return this.stopTask;
  }

  private async finalize(_sessionId: string) {
    const genAtStop = this.speechGen;
    const hadSpeech = get().speechEnabled;
    set({ status: "saving", interim: "", switching: false });
    this.stopSpeech();
    clearInterval(this.timer);
    try {
      if (this.screen) {
        const saved = await this.screen.stop();
        apply(saved);
      } else if (this.mic) {
        const mic = this.mic;
        if (hadSpeech) this.flushMicLiveBuffer(mic, genAtStop, true);
        if (mic.startedAt !== null) {
          mic.accumulatedMs = this.micElapsed(mic);
          mic.startedAt = null;
        }
        if (mic.recorder.state !== "inactive") {
          try {
            mic.recorder.stop();
          } catch {
            // Ignore teardown race.
          }
          await Promise.race([mic.stopped, new Promise<void>((r) => setTimeout(r, 3_000))]);
        }
        const blob = new Blob(mic.chunks, { type: mic.mediaMime });
        this.cleanupMicSession();
        if (blob.size === 0) throw recordingError("empty_recording");
        const detectedMs = await probeBlobDurationMs(blob, mic.accumulatedMs);
        const durationMs = Math.max(mic.accumulatedMs, detectedMs);
        const saved = await webDb.saveRecordingBlob(
          mic.meetingId,
          mic.sessionId,
          "wasapi",
          mic.mediaMime,
          blob,
          durationMs,
        );
        apply(saved);
      }
    } catch (error) {
      this.cleanupMicSession();
      const failure = normalizeIpcError(error);
      set({ error: get().error ?? failure });
    } finally {
      await Promise.all([this.liveQueue, this.speechWrites]);
      this.screen = undefined;
      this.cleanupMicSession();
      set({
        status: "idle", sessionId: null, source: null, systemHint: false,
        pendingTransport: false, micLevel: 0, systemLevel: 0,
      });
    }
  }

  setGain(channel: Channel, change: Partial<Gain>) {
    const gains = { ...get().gains, [channel]: { ...get().gains[channel], ...change } };
    set({ gains });
    const [mic] = this.effectiveGains();
    this.screen?.setGains(...this.effectiveGains());
    if (this.mic) {
      this.mic.gainNode.gain.value = mic;
    }
  }

  private effectiveGains(): [number, number] {
    const { mic, system } = get().gains;
    return [mic.muted ? 0 : mic.value, system.muted ? 0 : system.value];
  }

  setSpeech(enabled: boolean) {
    this.stopSpeech();
    set({ speechEnabled: enabled, interim: "", speechError: null });
    this.startSpeech();
  }

  setLanguage(meetingId: string, language: SpokenLanguage) {
    if (get().meetingId !== meetingId) return;
    this.language = language;
    this.stopSpeech();
    set({ interim: "", speechError: null });
    this.startSpeech();
  }

  private stopSpeech() {
    this.speechGen++;
    this.abortSpeech?.();
    this.abortSpeech = undefined;
    this.liveBackoffMs = 0;
    this.liveFailures = 0;
    if (this.mic) {
      this.mic.pcmQueue = [];
      this.mic.pcmSamples = 0;
    }
    speechService.stop();
  }

  private startSpeech() {
    this.abortSpeech?.();
    this.abortSpeech = undefined;
    speechService.stop();
    const gen = ++this.speechGen;
    this.liveBackoffMs = 0;
    this.liveFailures = 0;
    const { meetingId, sessionId, status, speechEnabled } = get();
    if (!meetingId || !sessionId || status !== "recording" || !speechEnabled) return;
    if (this.screen) {
      void this.runScreenLiveLoop(gen, meetingId, sessionId, this.screen);
    } else if (this.mic) {
      this.mic.pcmQueue = [];
      this.mic.pcmSamples = 0;
      this.mic.sliceStartMs = this.micElapsed(this.mic);
    }
  }

  private waitLive(gen: number, ms: number, onAbort?: () => void): Promise<boolean> {
    if (gen !== this.speechGen) return Promise.resolve(false);
    return new Promise((resolve) => {
      let settled = false;
      const done = (ok: boolean) => {
        if (settled) return;
        settled = true;
        clearTimeout(timer);
        if (this.abortSpeech === cancel) this.abortSpeech = undefined;
        resolve(ok);
      };
      const cancel = () => {
        onAbort?.();
        done(false);
      };
      this.abortSpeech = cancel;
      const timer = setTimeout(() => done(gen === this.speechGen), ms);
    });
  }

  private applyLiveResult(meetingId: string, sessionId: string, segments: TranscriptSegment[]) {
    for (const segment of segments) {
      const lang = segment.language === "und" ? (this.language.slice(0, 2) as UiLanguage) : segment.language;
      this.saveSpeech(meetingId, sessionId, {
        id: segment.id,
        startMs: segment.startMs,
        endMs: segment.endMs,
        text: segment.text,
        language: lang,
      });
    }
  }

  private handleLiveError(gen: number, failure: unknown): "fatal" | "rate_limited" | "retry" {
    if (gen !== this.speechGen) return "fatal";
    const err = normalizeIpcError(failure);
    if (err.messageKey === "rate_limited") {
      this.liveBackoffMs = Math.min(20_000, Math.max(6_000, this.liveBackoffMs * 2 || 6_000));
      return "rate_limited";
    }
    if (["auth_required", "reauth_required", "key_missing", "gemini_api_disabled"].includes(err.messageKey)) {
      set({ speechError: err, interim: "" });
      this.stopSpeech();
      return "fatal";
    }
    return "retry";
  }

  private async runScreenLiveLoop(gen: number, meetingId: string, sessionId: string, screen: ScreenCapture) {
    const stream = screen.audioStream();
    if (!stream || typeof MediaRecorder === "undefined") {
      set({ speechError: recordingError("capture_unavailable"), interim: "" });
      return;
    }
    const mimeType = ["audio/webm;codecs=opus", "audio/webm"].find((item) => MediaRecorder.isTypeSupported(item));
    if (!mimeType) {
      set({ speechError: recordingError("unsupported_media"), interim: "" });
      return;
    }
    let failures = 0;
    while (gen === this.speechGen && get().status === "recording" && get().speechEnabled && screen.audioStream()) {
      const sliceStartMs = this.elapsed(meetingId) ?? 0;
      let hadAudio = Math.max(...screen.levels()) >= 0.004;
      const meter = setInterval(() => {
        if (Math.max(...screen.levels()) >= 0.004) hadAudio = true;
      }, 250);
      let rec: MediaRecorder;
      const chunks: Blob[] = [];
      let stopped: Promise<void>;
      try {
        rec = new MediaRecorder(stream, { mimeType, audioBitsPerSecond: 32_000 });
        rec.ondataavailable = ({ data }) => {
          if (data.size > 0) chunks.push(data);
        };
        stopped = new Promise<void>((resolve) => {
          rec.onstop = () => resolve();
          rec.onerror = () => resolve();
        });
        rec.start();
      } catch {
        clearInterval(meter);
        set({ speechError: recordingError("unsupported_media"), interim: "" });
        return;
      }

      const proceed = await this.waitLive(gen, 6_000 + this.liveBackoffMs, () => {
        clearInterval(meter);
        if (rec.state === "recording") {
          try { rec.stop(); } catch { /* ignore */ }
        }
      });
      clearInterval(meter);
      if (rec.state === "recording") {
        try {
          rec.stop();
          await stopped;
        } catch { /* ignore */ }
      }
      if (Math.max(...screen.levels()) >= 0.004) hadAudio = true;
      if (!proceed || gen !== this.speechGen || get().status !== "recording" || !get().speechEnabled) break;

      const sliceEndMs = Math.max(sliceStartMs + 1, this.elapsed(meetingId) ?? sliceStartMs + 6_000);
      const blob = new Blob(chunks, { type: "audio/webm" });
      if (!hadAudio || blob.size < 256 || this.livePending >= 2) continue;
      const bytes = new Uint8Array(await blob.arrayBuffer());
      const lang = this.language;
      this.livePending++;
      this.liveQueue = this.liveQueue.then(async () => {
        if (gen !== this.speechGen) return;
        try {
          const segments = await tauriApi.transcribeLiveChunk(bytes, {
            meetingId, sessionId, startMs: sliceStartMs, endMs: sliceEndMs, mime: "audio/webm", language: lang,
          });
          if (gen !== this.speechGen) return;
          failures = 0;
          this.liveBackoffMs = 0;
          if (segments.length > 0) {
            set({ speechError: null });
            this.applyLiveResult(meetingId, sessionId, segments);
          }
        } catch (error) {
          const kind = this.handleLiveError(gen, error);
          if (kind === "retry") {
            failures++;
            if (failures >= 4) {
              set({ speechError: normalizeIpcError(error), interim: "" });
              this.stopSpeech();
            }
          }
        }
      }).finally(() => {
        this.livePending = Math.max(0, this.livePending - 1);
      });
    }
  }

  private saveSpeech(meetingId: string, sessionId: string, segment: LiveSegmentInput) {
    this.speechWrites = this.speechWrites.then(async () => {
      const input = { meetingId, segments: [{ ...segment, recordingId: sessionId }] };
      const segments = await tauriApi.save_transcript_segments(input);
      useMeetingStore.getState().applySegments(meetingId, segments);
    }).catch((error) => { set({ error: normalizeIpcError(error) }); });
  }
}

export const recorderService = new WebRecorderService();
