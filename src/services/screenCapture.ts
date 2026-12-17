import { normalizeIpcError, tauriApi } from "./tauriApi";
import type { ErrorKey, IpcError, SavedRecording } from "../types/meeting";

const maxChunk = 32 * 1024 * 1024;
const maxQueueBytes = 64 * 1024 * 1024;
const stopTracks = (stream: MediaStream | undefined) => stream?.getTracks().forEach((track) => track.stop());
const hasLiveAudio = (stream: MediaStream | undefined) => stream?.getAudioTracks().some((track) => track.readyState === "live") ?? false;
const delay = (ms: number) => new Promise<void>((resolve) => setTimeout(resolve, ms));
export const recordingError = (messageKey: ErrorKey): IpcError => ({ messageKey, retryable: false, details: null });

type DisplayHints = DisplayMediaStreamOptions & { systemAudio: "include"; selfBrowserSurface: "exclude" };
const displayOptions: DisplayHints = {
  video: { displaySurface: "window", frameRate: 30 },
  audio: true,
  systemAudio: "include",
  selfBrowserSurface: "exclude",
};

export type ScreenSource = {
  stream: MediaStream | null;
  surface: "window" | "monitor" | "browser" | "unknown";
  label: string;
  ended: boolean;
  hasSystemAudio: boolean;
  micIssue: "micDenied" | "micUnavailable" | null;
};
type ScreenCallbacks = {
  source: (source: ScreenSource) => void;
  failed: (error: IpcError) => void;
  paused: () => void;
  interrupted: () => void;
};

type Display = { stream: MediaStream; video: HTMLVideoElement; track: MediaStreamTrack };
type Branch = { gain: GainNode; analyser: AnalyserNode; samples: Float32Array<ArrayBuffer> };
type QueuedBlob = { blob: Blob; activeMs: number };

async function selectDisplay(): Promise<Display> {
  if (!navigator.mediaDevices?.getDisplayMedia) throw recordingError("capture_unavailable");
  let stream: MediaStream;
  try {
    stream = await navigator.mediaDevices.getDisplayMedia(displayOptions);
  } catch (error) {
    const name = error instanceof DOMException ? error.name : "";
    throw recordingError(name === "NotAllowedError" || name === "AbortError" ? "cancelled" : "capture_unavailable");
  }
  const track = stream.getVideoTracks()[0];
  const video = document.createElement("video");
  video.muted = true;
  video.playsInline = true;
  video.srcObject = stream;
  let timer: ReturnType<typeof setTimeout> | undefined;
  try {
    if (!track) throw recordingError("capture_unavailable");
    await Promise.race([
      video.play(),
      new Promise<never>((_, reject) => { timer = setTimeout(() => reject(recordingError("capture_unavailable")), 5000); }),
    ]);
    if (track.readyState !== "live" || !video.videoWidth || !video.videoHeight) {
      throw recordingError("capture_unavailable");
    }
    return { stream, video, track };
  } catch {
    video.srcObject = null;
    stopTracks(stream);
    throw recordingError("capture_unavailable");
  } finally {
    clearTimeout(timer);
  }
}

async function selectMicrophone() {
  let expired = false;
  let timer: ReturnType<typeof setTimeout> | undefined;
  const request = navigator.mediaDevices.getUserMedia({
    audio: { echoCancellation: true, noiseSuppression: true, autoGainControl: true }, video: false,
  }).then((stream) => {
    if (!expired) return stream;
    stopTracks(stream);
    return undefined;
  });
  try {
    return await Promise.race([request, new Promise<undefined>((resolve) => {
      timer = setTimeout(() => {
        expired = true;
        resolve(undefined);
      }, 15_000);
    })]);
  } finally {
    clearTimeout(timer);
  }
}

class ActiveClock {
  private offset = 0;
  private since: number | null = null;
  elapsed = () => Math.floor(this.offset + (this.since === null ? 0 : performance.now() - this.since));
  resume() { this.since ??= performance.now(); }
  pause() { this.offset = this.elapsed(); this.since = null; }
}

export class ScreenCapture {
  private context: AudioContext;
  private canvas = document.createElement("canvas");
  private compositor: CanvasRenderingContext2D;
  private clock = new ActiveClock();
  private display?: Display;
  private mic?: MediaStream;
  private micIssue: ScreenSource["micIssue"] = null;
  private systemInput?: MediaStreamAudioSourceNode;
  private destination?: MediaStreamAudioDestinationNode;
  private branches?: [Branch, Branch];
  private canvasStream?: MediaStream;
  private frameTimer?: ReturnType<typeof setInterval>;
  private recorder?: MediaRecorder;
  private terminal?: Promise<void>;
  private drained?: Promise<void>;
  private queue: QueuedBlob[] = [];
  private retained = 0;
  private nextSequence = 0;
  private latestMs = 0;
  private failure: IpcError | null = null;
  private reserved = false;
  private released = false;
  private stopping = false;
  private switching = false;
  private lastFrame = 0;
  private releaseWakeLock?: () => void;

  readonly elapsed = this.clock.elapsed;

  constructor(private meetingId: string, private sessionId: string, private callbacks: ScreenCallbacks) {
    this.context = new AudioContext({ sampleRate: 48_000 });
    this.canvas.width = 1280;
    this.canvas.height = 720;
    const compositor = this.canvas.getContext("2d", { alpha: false });
    if (!compositor) {
      void this.context.close().catch(() => {});
      throw recordingError("capture_unavailable");
    }
    this.compositor = compositor;
  }

  async start(micGain: number, systemGain: number) {
    // The picker runs synchronously to its first await, in the Start click's user activation.
    const selection = selectDisplay();
    const resumed = this.context.resume().then(() => true, () => false);
    try {
      const display = await selection;
      this.setDisplay(display);
      if (!await resumed) throw recordingError("capture_unavailable");
      try {
        this.mic = await selectMicrophone();
        if (!hasLiveAudio(this.mic)) this.micIssue = "micUnavailable";
        for (const track of this.mic?.getAudioTracks() ?? []) track.onended = () => {
          this.micIssue = "micUnavailable";
          this.publishSource();
          this.checkInputs();
        };
      } catch (error) {
        this.micIssue = error instanceof DOMException && error.name === "NotAllowedError" ? "micDenied" : "micUnavailable";
      }
      if (display.track.readyState !== "live") throw recordingError("capture_interrupted");
      this.setupMixer(micGain, systemGain);
      this.drawFrame();
      this.canvasStream = this.canvas.captureStream(30);
      const combined = new MediaStream([...this.canvasStream.getVideoTracks(), ...this.destination!.stream.getAudioTracks()]);
      await tauriApi.startRecordingSession({ meetingId: this.meetingId, sessionId: this.sessionId, mime: "video/webm" });
      this.reserved = true;
      this.startRecorder(combined);
      this.keepRendererActive();
      this.lastFrame = Date.now();
      this.frameTimer = setInterval(() => {
        const now = Date.now();
        if (this.recorder?.state === "recording" && now - this.lastFrame > 2000 && this.pause()) {
          this.callbacks.paused();
          this.callbacks.interrupted();
        }
        this.lastFrame = now;
        try {
          this.drawFrame();
        } catch {
          this.fail(recordingError("capture_interrupted"));
        }
      }, 1000 / 30);
      this.context.onstatechange = () => {
        if (!this.stopping && this.context.state === "suspended" && this.pause()) {
          this.callbacks.paused();
          this.callbacks.interrupted();
        }
      };
      this.publishSource();
    } catch (error) {
      if (this.reserved) {
        await tauriApi.finalizeRecordingSession({ sessionId: this.sessionId, chunkCount: 0, activeMs: 0 }).catch(() => {});
      }
      await this.release();
      throw error;
    }
  }

  private keepRendererActive() {
    if (!navigator.locks) return;
    const hold = new Promise<void>((resolve) => { this.releaseWakeLock = resolve; });
    void navigator.locks.request("loopin-capture", () => hold).catch(() => {});
  }

  private startRecorder(stream: MediaStream) {
    for (const mimeType of ["video/webm;codecs=vp8,opus", "video/webm"]) {
      if (!MediaRecorder.isTypeSupported(mimeType)) continue;
      try {
        const recorder = new MediaRecorder(stream, { mimeType, videoBitsPerSecond: 2_500_000, audioBitsPerSecond: 96_000 });
        recorder.ondataavailable = ({ data }) => this.enqueue(data);
        recorder.onerror = () => this.fail(recordingError("capture_interrupted"));
        this.terminal = new Promise<void>((resolve) => { recorder.onstop = () => {
          resolve();
          if (!this.stopping) this.fail(recordingError("capture_interrupted"));
        }; });
        recorder.start(5000);
        this.recorder = recorder;
        this.clock.resume();
        return;
      } catch { /* Try the next supported WebM configuration. */ }
    }
    throw recordingError("unsupported_media");
  }

  private drawFrame() {
    const { width, height } = this.canvas;
    this.compositor.fillStyle = "#000000";
    this.compositor.fillRect(0, 0, width, height);
    const source = this.display;
    if (!source || source.track.readyState !== "live" || source.video.readyState < 2) return;
    const { videoWidth, videoHeight } = source.video;
    if (!videoWidth || !videoHeight) return;
    const scale = Math.min(width / videoWidth, height / videoHeight);
    const w = Math.round(videoWidth * scale);
    const h = Math.round(videoHeight * scale);
    this.compositor.drawImage(source.video, Math.floor((width - w) / 2), Math.floor((height - h) / 2), w, h);
  }

  private setupMixer(micGain: number, systemGain: number) {
    const context = this.context;
    this.destination = context.createMediaStreamDestination();
    const mix = context.createDynamicsCompressor();
    mix.threshold.value = -6;
    mix.knee.value = 12;
    mix.ratio.value = 12;
    mix.attack.value = 0.003;
    mix.release.value = 0.1;
    mix.connect(this.destination);
    const silence = context.createConstantSource();
    silence.offset.value = 0;
    silence.connect(mix);
    silence.start();

    const branch = (volume: number): Branch => {
      const gain = context.createGain();
      const analyser = context.createAnalyser();
      gain.gain.value = volume;
      analyser.fftSize = 1024;
      gain.connect(analyser);
      analyser.connect(mix);
      return { gain, analyser, samples: new Float32Array(analyser.fftSize) };
    };
    this.branches = [branch(micGain), branch(systemGain)];
    if (this.mic && hasLiveAudio(this.mic)) {
      context.createMediaStreamSource(this.mic).connect(this.branches[0].gain);
    }
    this.connectSystem();
  }

  levels(): [number, number] {
    return this.branches?.map(({ analyser, samples }) => {
      analyser.getFloatTimeDomainData(samples);
      let squares = 0;
      for (const sample of samples) squares += sample * sample;
      return Math.min(1, Math.sqrt(squares / samples.length));
    }) as [number, number] | undefined ?? [0, 0];
  }

  audioStream(): MediaStream | null {
    return this.destination?.stream ?? null;
  }

  setGains(mic: number, system: number) {
    this.branches?.forEach(({ gain }, i) => {
      gain.gain.setTargetAtTime(i === 0 ? mic : system, this.context.currentTime, 0.02);
    });
  }

  private connectSystem(display = this.display) {
    const track = display?.stream.getAudioTracks().find((track) => track.readyState === "live");
    let replacement: MediaStreamAudioSourceNode | undefined;
    if (track && this.branches) {
      replacement = this.context.createMediaStreamSource(new MediaStream([track]));
      replacement.connect(this.branches[1].gain);
    }
    this.systemInput?.disconnect();
    this.systemInput = replacement;
  }

  private publishSource() {
    const track = this.display?.track;
    const live = track?.readyState === "live";
    const setting = track?.getSettings().displaySurface;
    this.callbacks.source({
      stream: live ? this.display?.stream ?? null : null,
      surface: setting === "window" || setting === "monitor" || setting === "browser" ? setting : "unknown",
      label: track?.label ?? "", ended: Boolean(track && !live),
      hasSystemAudio: hasLiveAudio(this.display?.stream), micIssue: this.micIssue,
    });
  }

  private checkInputs() {
    if (this.display?.track.readyState === "ended" && !hasLiveAudio(this.display.stream) && !hasLiveAudio(this.mic)) {
      if (this.pause()) this.callbacks.paused();
    }
  }

  private setDisplay(display: Display) {
    const previous = this.display;
    this.connectSystem(display);
    this.display = display;
    display.track.onended = () => {
      this.publishSource();
      this.checkInputs();
    };
    for (const track of display.stream.getAudioTracks()) {
      track.onended = () => {
        try {
          this.connectSystem();
        } catch {
          this.fail(recordingError("capture_interrupted"));
        }
        this.publishSource();
        this.checkInputs();
      };
    }
    this.disposeDisplay(previous);
    this.publishSource();
  }

  async switchAppWindow() {
    if (this.switching || this.stopping) return;
    this.switching = true;
    try {
      const candidate = await selectDisplay();
      if (this.stopping || this.released) this.disposeDisplay(candidate);
      else {
        try {
          this.setDisplay(candidate);
        } catch {
          if (this.display !== candidate) this.disposeDisplay(candidate);
          throw recordingError("capture_unavailable");
        }
      }
    } finally {
      this.switching = false;
    }
  }

  pause() {
    if (this.recorder?.state !== "recording") return false;
    this.recorder.requestData();
    this.recorder.pause();
    this.clock.pause();
    return true;
  }

  resume() {
    if (this.recorder?.state !== "paused") return false;
    if (this.display?.track.readyState !== "live" && !hasLiveAudio(this.display?.stream) && !hasLiveAudio(this.mic)) return false;
    this.lastFrame = Date.now();
    if (this.context.state === "suspended") void this.context.resume().catch(() => {});
    this.recorder.resume();
    this.clock.resume();
    return true;
  }

  private fail(error: IpcError) {
    if (this.failure) return;
    this.failure = error;
    this.callbacks.failed(error);
  }

  private enqueue(blob: Blob) {
    if (!blob.size || this.failure) return;
    if (this.queue.length >= 3 || this.retained + blob.size > maxQueueBytes) {
      this.fail({ messageKey: "limit_exceeded", retryable: false, details: { kind: "limit", max: maxQueueBytes } });
      return;
    }
    this.latestMs = Math.max(this.latestMs, this.elapsed());
    this.queue.push({ blob, activeMs: this.latestMs });
    this.retained += blob.size;
    this.drained ??= this.drain();
  }

  private async drain() {
    try {
      while (this.queue.length) {
        const { blob, activeMs } = this.queue[0];
        for (let offset = 0; offset < blob.size; offset += maxChunk) {
          const bytes = new Uint8Array(await blob.slice(offset, offset + maxChunk).arrayBuffer());
          const input = { sessionId: this.sessionId, sequence: this.nextSequence, activeMs };
          let ack;
          for (let attempt = 0; ; attempt++) {
            try {
              ack = await tauriApi.appendRecordingChunk(bytes, input);
              break;
            } catch (error) {
              const failure = normalizeIpcError(error);
              if (!failure.retryable || attempt >= 2) throw failure;
              await delay(attempt === 0 ? 250 : 1000);
            }
          }
          if (ack.nextSequence !== this.nextSequence + 1) throw recordingError("capture_interrupted");
          this.nextSequence = ack.nextSequence;
        }
        this.retained -= blob.size;
        this.queue.shift();
      }
    } catch (error) {
      this.queue = [];
      this.retained = 0;
      this.fail(normalizeIpcError(error));
    } finally {
      this.drained = undefined;
    }
  }

  async stop(): Promise<SavedRecording> {
    this.stopping = true;
    this.clock.pause();
    let timeout: ReturnType<typeof setTimeout> | undefined;
    try {
      if (this.recorder && this.recorder.state !== "inactive") {
        try {
          this.recorder.stop();
        } catch {
          this.fail(recordingError("capture_interrupted"));
        }
      }
      await Promise.race([
        this.terminal,
        new Promise<void>((resolve) => { timeout = setTimeout(() => {
          this.fail(recordingError("capture_interrupted"));
          resolve();
        }, 10_000); }),
      ]);
      await this.drained;
      return await tauriApi.finalizeRecordingSession({
        sessionId: this.sessionId, chunkCount: this.nextSequence, activeMs: this.elapsed(),
      });
    } finally {
      clearTimeout(timeout);
      await this.release();
    }
  }

  private disposeDisplay(display?: Display) {
    if (!display) return;
    for (const track of display.stream.getTracks()) track.onended = null;
    display.video.pause();
    display.video.srcObject = null;
    stopTracks(display.stream);
  }

  private async release() {
    this.released = true;
    this.releaseWakeLock?.();
    clearInterval(this.frameTimer);
    if (this.recorder) this.recorder.ondataavailable = this.recorder.onerror = this.recorder.onstop = null;
    this.disposeDisplay(this.display);
    this.display = undefined;
    this.systemInput?.disconnect();
    for (const track of this.mic?.getTracks() ?? []) track.onended = null;
    stopTracks(this.mic);
    stopTracks(this.canvasStream);
    stopTracks(this.destination?.stream);
    this.context.onstatechange = null;
    await this.context.close().catch(() => {});
  }
}

