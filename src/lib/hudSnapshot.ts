import type { HudSnapshot } from "../types/meeting";
import type { CaptureMode } from "../services/recorderService";

type RecorderSnapshotSource = {
  meetingId: string | null;
  sessionId: string | null;
  mode: CaptureMode;
  status: "idle" | "starting" | "recording" | "paused" | "saving";
  elapsedMs: number;
  micLevel: number;
  systemLevel: number;
  pendingTransport: boolean;
  gains: {
    mic: { value: number; muted: boolean };
    system: { value: number; muted: boolean };
  };
  source: {
    hasSystemAudio: boolean;
    label: string;
  } | null;
};

export function emptyHudSnapshot(): HudSnapshot {
  return {
    visible: false,
    forceShow: false,
    meetingId: null,
    meetingTitle: "",
    sessionId: null,
    mode: "wasapi",
    status: "idle",
    elapsedMs: 0,
    syncedAtMs: 0,
    micMuted: false,
    micGain: 1,
    micLevel: 0,
    systemMuted: false,
    systemGain: 1,
    systemLevel: 0,
    hasSystemAudio: false,
    sourceLabel: "",
    pendingTransport: false,
    expanded: false,
  };
}

export function buildHudSnapshot(
  state: RecorderSnapshotSource,
  meetingTitle: string,
  options?: { visible?: boolean; forceShow?: boolean },
): HudSnapshot {
  const active = (state.status === "recording" || state.status === "paused")
    && (state.mode === "screen" || state.mode === "wasapi");
  const visible = options?.visible ?? active;
  return {
    visible,
    forceShow: Boolean(options?.forceShow),
    meetingId: visible ? state.meetingId : null,
    meetingTitle: visible ? meetingTitle : "",
    sessionId: visible ? state.sessionId : null,
    mode: state.mode,
    status: state.status,
    elapsedMs: state.elapsedMs,
    syncedAtMs: Date.now(),
    micMuted: state.gains.mic.muted,
    micGain: state.gains.mic.value,
    micLevel: state.micLevel,
    systemMuted: state.gains.system.muted,
    systemGain: state.gains.system.value,
    systemLevel: state.systemLevel,
    hasSystemAudio: state.mode === "wasapi" || Boolean(state.source?.hasSystemAudio),
    sourceLabel: state.source?.label ?? "",
    pendingTransport: state.pendingTransport,
  };
}
