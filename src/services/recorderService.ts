import { isTauri } from "@tauri-apps/api/core";
import { listen, type UnlistenFn } from "@tauri-apps/api/event";
import { create } from "zustand";
import { useMeetingStore } from "../store/useMeetingStore";
import type {
  IpcError, LiveSegmentInput, Meeting, RecordingErrorEvent, RecoveryEntry, SavedRecording,
  SpokenLanguage, TranscriptSegment, UiLanguage, WasapiLevelEvent,
} from "../types/meeting";
import { recordingError, ScreenCapture, type ScreenSource } from "./screenCapture";
import { speechService } from "./speechService";
import { normalizeIpcError, tauriApi } from "./tauriApi";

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
  meetingId: null, sessionId: null, mode: "screen", status: "idle", elapsedMs: 0,
  micLevel: 0, systemLevel: 0, source: null, systemHint: false, switching: false, pendingTransport: false,
  gains: { mic: { value: 1, muted: false }, system: { value: 1, muted: false } },
  error: null, speechError: null, speechEnabled: false, interim: "", recovery: [],
}));
const get = useRecorder.getState;
const set = useRecorder.setState;
const apply = (saved: SavedRecording) => useMeetingStore.getState().applyRecording(saved);

class RecorderService {
  private screen?: ScreenCapture;
  private language: SpokenLanguage = "vi-VN";
  private timer?: ReturnType<typeof setInterval>;
  private listeners?: Promise<void>;
  private unsubscribe: UnlistenFn[] = [];
  private recovering?: Promise<RecoveryEntry[]>;
  private startup?: Promise<void>;
  private speechWrites = Promise.resolve();
  private speechGen = 0;
  private abortSpeech?: () => void;
  private liveQueue = Promise.resolve();
  private livePending = 0;
  private liveBackoffMs = 0;
  private stopTask?: Promise<void>;
  private gainTimer?: ReturnType<typeof setTimeout>;

  initialize() {
    this.startup ??= this.recover().then(() => {}, (error) => { set({ error: normalizeIpcError(error) }); });
    return this.startup;
  }

  recover() {
    if (!this.recovering) {
      this.recovering = tauriApi.recoverIncompleteRecordings().then((entries) => {
        const previous = new Set(get().recovery.filter((entry) => entry.status === "recovered")
          .map((entry) => entry.sessionId));
        for (const entry of entries) {
          if (entry.status === "recovered" && !previous.has(entry.sessionId)) apply(entry.saved);
        }
        set({ recovery: entries });
        return entries;
      }).finally(() => { this.recovering = undefined; });
    }
    return this.recovering;
  }

  private prepareListeners() {
    this.listeners ??= this.attachListeners().catch((error) => {
      for (const unsubscribe of this.unsubscribe.splice(0)) unsubscribe();
      this.listeners = undefined;
      throw error;
    });
    return this.listeners;
  }

  private async attachListeners() {
    this.unsubscribe.push(await listen<WasapiLevelEvent>("recording:wasapi-level", ({ payload }) => {
      const state = get();
      if (payload.sessionId !== state.sessionId || state.status !== "recording") return;
      set({ elapsedMs: Math.max(payload.activeMs, state.elapsedMs), micLevel: payload.micRms ?? 0,
        systemLevel: payload.loopbackRms ?? 0 });
    }));
    this.unsubscribe.push(await listen<RecordingErrorEvent>("recording:error", ({ payload }) => {
      const state = get();
      if (payload.sessionId !== state.sessionId || state.status === "idle") return;
      set({ error: normalizeIpcError(payload.error) });
      if (payload.error.messageKey !== "capture_degraded" && state.status !== "starting") void this.stop();
    }));
  }

  get isSupported() {
    return isTauri() || speechService.isSupported;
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
    set({
      meetingId, sessionId, status: "starting", elapsedMs: 0, error: null,
      micLevel: 0, systemLevel: 0, systemHint: false, source: null, interim: "", speechError: null,
    });
    try {
      if (mode === "import") {
        apply(await tauriApi.importAudio({ meetingId }));
        set({ status: "idle", sessionId: null });
        return;
      }
      if (mode === "screen") {
        this.screen = new ScreenCapture(meetingId, sessionId, {
          source: (source) => {
            const state = get();
            set({ source, systemHint: !source.ended && !source.hasSystemAudio
              && (state.source?.stream !== source.stream || state.systemHint || Boolean(state.source?.hasSystemAudio)) });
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
        await this.prepareListeners();
        const started = await tauriApi.startWasapi({ meetingId, sessionId, mic: true, loopback: true });
        if (!started.loopback || !started.mic) set({ error: recordingError("capture_degraded") });
        this.pushNativeGains();
      }
      set({ status: "recording" });
      this.startSpeech();
      const failure = get().error;
      if (failure && failure.messageKey !== "capture_degraded") void this.stop();
    } catch (error) {
      this.screen = undefined;
      const failure = normalizeIpcError(error);
      set({ status: "idle", sessionId: null, source: null, systemHint: false,
        error: failure.messageKey === "cancelled" ? null : failure });
    }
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
    return this.screen?.elapsed() ?? state.elapsedMs;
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
      } else {
        const session = await (pause ? tauriApi.pauseWasapi({ sessionId }) : tauriApi.resumeWasapi({ sessionId }));
        if (get().sessionId !== sessionId || get().status === "saving") return;
        if (pause) this.onPause(session.activeMs);
        else {
          set({ status: "recording", elapsedMs: session.activeMs });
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

  private async finalize(sessionId: string) {
    set({ status: "saving", interim: "", switching: false });
    this.stopSpeech();
    clearInterval(this.timer);
    clearTimeout(this.gainTimer);
    try {
      const saved = await (this.screen ? this.screen.stop() : tauriApi.stopWasapi({ sessionId }));
      apply(saved);
    } catch (error) {
      const failure = normalizeIpcError(error);
      set({ error: get().error ?? failure });
      if (failure.messageKey !== "empty_recording") {
        await this.recover().catch(() => {});
      }
    } finally {
      await this.speechWrites;
      this.screen = undefined;
      set({ status: "idle", sessionId: null, source: null, systemHint: false, pendingTransport: false,
        micLevel: 0, systemLevel: 0 });
    }
  }

  setGain(channel: Channel, change: Partial<Gain>) {
    const gains = { ...get().gains, [channel]: { ...get().gains[channel], ...change } };
    set({ gains });
    this.screen?.setGains(...this.effectiveGains());
    if (get().mode === "wasapi" && (get().status === "recording" || get().status === "paused")) {
      clearTimeout(this.gainTimer);
      this.gainTimer = setTimeout(() => this.pushNativeGains(), 60);
    }
  }

  private effectiveGains(): [number, number] {
    const { mic, system } = get().gains;
    return [mic.muted ? 0 : mic.value, system.muted ? 0 : system.value];
  }

  private pushNativeGains() {
    const sessionId = get().sessionId;
    if (!sessionId) return;
    const [mic, system] = this.effectiveGains();
    void tauriApi.setWasapiGains({ sessionId, mic, system }).catch((error) => {
      if (get().sessionId === sessionId && get().status !== "saving") set({ error: normalizeIpcError(error) });
    });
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
    speechService.stop();
  }

  private startSpeech() {
    this.abortSpeech?.();
    this.abortSpeech = undefined;
    speechService.stop();
    const gen = ++this.speechGen;
    this.liveBackoffMs = 0;
    const { meetingId, sessionId, status, speechEnabled } = get();
    if (!meetingId || !sessionId || status !== "recording" || !speechEnabled) return;
    if (!isTauri()) {
      void speechService.start({
        language: this.language,
        elapsed: () => this.elapsed(meetingId) ?? 0,
        onInterim: (interim) => set({ interim }),
        onUnavailable: () => set({ speechError: recordingError("capture_unavailable"), interim: "" }),
        onSegment: (segment) => this.saveSpeech(meetingId, sessionId, segment),
      });
      return;
    }
    if (this.screen) {
      void this.runScreenLiveLoop(gen, meetingId, sessionId, this.screen);
    } else {
      const startMs = Math.floor((this.elapsed(meetingId) ?? 0) / 1000) * 1000;
      void this.runWasapiLiveLoop(gen, meetingId, sessionId, startMs);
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
        ...(segment.translatedText ? { translatedText: segment.translatedText } : {}),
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

  private async runWasapiLiveLoop(gen: number, meetingId: string, sessionId: string, startMs: number) {
    let cursorMs = startMs;
    let failures = 0;
    while (gen === this.speechGen && get().status === "recording" && get().speechEnabled) {
      if (!await this.waitLive(gen, 2_000 + this.liveBackoffMs)) break;
      if (gen !== this.speechGen || get().status !== "recording" || !get().speechEnabled) break;
      try {
        const result = await tauriApi.transcribeLiveWasapi({
          meetingId, sessionId, fromMs: cursorMs, minMs: 4_500, language: this.language,
        });
        if (gen !== this.speechGen) break;
        failures = 0;
        this.liveBackoffMs = 0;
        cursorMs = Math.max(cursorMs, result.nextMs);
        if (result.segments.length > 0) {
          set({ speechError: null });
          this.applyLiveResult(meetingId, sessionId, result.segments);
        }
      } catch (error) {
        const kind = this.handleLiveError(gen, error);
        if (kind === "fatal") break;
        if (kind === "retry") {
          failures++;
          if (failures >= 4) {
            set({ speechError: normalizeIpcError(error), interim: "" });
            break;
          }
        }
      }
    }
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
          try { rec.stop(); } catch { /* Ignore teardown race on stop. */ }
        }
      });
      clearInterval(meter);
      if (rec.state === "recording") {
        try {
          rec.stop();
          await stopped;
        } catch { /* Ignore teardown race on stop. */ }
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
      let segments;
      try {
        segments = await tauriApi.save_transcript_segments(input);
      } catch (error) {
        if (!normalizeIpcError(error).retryable) throw error;
        segments = await tauriApi.save_transcript_segments(input);
      }
      useMeetingStore.getState().applySegments(meetingId, segments);
    }).catch((error) => { set({ error: normalizeIpcError(error) }); });
  }
}

export const recorderService = new RecorderService();

