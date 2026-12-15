import { listen, type UnlistenFn } from "@tauri-apps/api/event";
import { create } from "zustand";
import { useMeetingStore } from "../store/useMeetingStore";
import type {
  IpcError, LiveSegmentInput, Meeting, RecordingErrorEvent, RecoveryEntry, SavedRecording,
  SpokenLanguage, WasapiLevelEvent,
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
  speechError: boolean;
  speechEnabled: boolean;
  interim: string;
  recovery: RecoveryEntry[];
};

export const useRecorder = create<State>(() => ({
  meetingId: null, sessionId: null, mode: "screen", status: "idle", elapsedMs: 0,
  micLevel: 0, systemLevel: 0, source: null, systemHint: false, switching: false, pendingTransport: false,
  gains: { mic: { value: 1, muted: false }, system: { value: 1, muted: false } },
  error: null, speechError: false, speechEnabled: false, interim: "", recovery: [],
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

  isSupported = speechService.isSupported;

  setMode(mode: CaptureMode) {
    if (get().status === "idle") set({ mode, error: null });
  }

  async start(meeting: Meeting) {
    if (get().status !== "idle" || meeting.media) return;
    const { mode } = get();
    const meetingId = meeting.card.id;
    const sessionId = crypto.randomUUID();
    this.language = meeting.card.spokenLanguage;
    set({
      meetingId, sessionId, status: "starting", elapsedMs: 0, error: null,
      micLevel: 0, systemLevel: 0, systemHint: false, source: null, interim: "", speechError: false,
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
    speechService.stop();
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
    speechService.stop();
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
    speechService.stop();
    set({ speechEnabled: enabled, interim: "", speechError: false });
    this.startSpeech();
  }

  setLanguage(meetingId: string, language: SpokenLanguage) {
    if (get().meetingId !== meetingId) return;
    this.language = language;
    speechService.stop();
    set({ interim: "", speechError: false });
    this.startSpeech();
  }

  private startSpeech() {
    const { meetingId, status, speechEnabled } = get();
    if (!meetingId || status !== "recording" || !speechEnabled) return;
    void speechService.start({
      language: this.language, elapsed: () => this.elapsed(meetingId) ?? 0,
      onInterim: (interim) => set({ interim }),
      onUnavailable: () => set({ speechError: true, interim: "" }),
      onSegment: (segment) => this.saveSpeech(meetingId, segment),
    });
  }

  private saveSpeech(meetingId: string, segment: LiveSegmentInput) {
    this.speechWrites = this.speechWrites.then(async () => {
      const input = { meetingId, segments: [segment] };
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

