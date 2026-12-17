import { isTauri } from "@tauri-apps/api/core";
import {
  AudioLines, Circle, FolderOpen, Mic, MicOff, Monitor, Pause, PictureInPicture2, Play,
  SlidersHorizontal, Square, Volume2, VolumeX, X,
} from "lucide-react";
import { useState } from "react";
import { useTranslation } from "../i18n";
import { formatDuration } from "../lib/format";
import { buildHudSnapshot } from "../lib/hudSnapshot";
import { recorderService, useRecorder, type CaptureMode } from "../services/recorderService";
import { formatIpcError, formatLiveSpeechError, tauriApi } from "../services/tauriApi";
import { useAuthStore } from "../store/useAuthStore";
import type { Meeting } from "../types/meeting";

const modes = [
  { id: "screen", label: "screen", icon: Monitor },
  { id: "wasapi", label: "audio", icon: AudioLines },
  { id: "import", label: "importAudio", icon: FolderOpen },
] as const;

function InputLevel({ channel, enabled }: { channel: "mic" | "system"; enabled: boolean }) {
  const { t } = useTranslation();
  const gain = useRecorder((state) => state.gains[channel]);
  const level = useRecorder((state) => channel === "mic" ? state.micLevel : state.systemLevel);
  const name = channel === "mic" ? t.recorder.mic : t.recorder.systemAudio;
  const Icon = channel === "mic" ? (gain.muted ? MicOff : Mic) : (gain.muted ? VolumeX : Volume2);
  const muteLabel = (gain.muted ? t.recorder.unmute : t.recorder.mute) + " · " + name;
  return <div className="input-level">
    <button type="button" className="icon-button" disabled={!enabled} aria-pressed={gain.muted}
      aria-label={muteLabel} title={muteLabel} onClick={() => recorderService.setGain(channel, { muted: !gain.muted })}>
      <Icon size={15} aria-hidden="true" />
    </button>
    <div>
      <label>{name}<input type="range" min="0" max="1" step="0.01" disabled={!enabled}
        value={gain.value} aria-label={name + " · " + t.recorder.volume}
        onChange={(event) => recorderService.setGain(channel, { value: event.currentTarget.valueAsNumber })} /></label>
      <meter min="0" max="1" value={level} aria-label={name} />
    </div>
  </div>;
}

export function RecorderBar({ meeting, onClose }: { meeting: Meeting; onClose?: () => void }) {
  const { t, language } = useTranslation();
  const mode = useRecorder((state) => state.mode);
  const status = useRecorder((state) => state.status);
  const source = useRecorder((state) => state.source);
  const switching = useRecorder((state) => state.switching);
  const systemHint = useRecorder((state) => state.systemHint);
  const pendingTransport = useRecorder((state) => state.pendingTransport);
  const error = useRecorder((state) => state.meetingId === meeting.card.id ? state.error : null);
  const speechError = useRecorder((state) => state.meetingId === meeting.card.id ? state.speechError : null);
  const speechEnabled = useRecorder((state) => state.speechEnabled);
  const auth = useAuthStore((state) => state.auth);
  const elapsed = useRecorder((state) => Math.floor(state.elapsedMs / 1000) * 1000);
  const [audioOpen, setAudioOpen] = useState(false);
  const [hideMicIssue, setHideMicIssue] = useState(false);

  const occupied = status !== "idle";
  const active = status === "recording" || status === "paused";
  const elapsedText = formatDuration(elapsed, language);
  const clock = elapsed < 3_600_000 ? "00:" + elapsedText : elapsedText;
  const surface = source ? ({
    window: t.recorder.surfaceWindow, monitor: t.recorder.surfaceMonitor,
    browser: t.recorder.surfaceBrowser, unknown: t.recorder.surfaceUnknown,
  })[source.surface] : null;
  const showAudioMixers = mode !== "import" && (active || audioOpen);

  return (
    <section className="recorder-bar" data-live={occupied ? "true" : "false"} aria-label={t.mediaPlayer.title}>
      {error && <div className="workspace-hint recorder-warning" role="status">
        <span>{formatIpcError(error, t, language)}</span>
        <button type="button" className="icon-button" aria-label={t.common.dismiss}
          onClick={() => useRecorder.setState({ error: null })}><X size={15} aria-hidden="true" /></button>
      </div>}
      <div className="recorder-toolbar">
        {!active ? <>
          <div className="segments">
            {modes.map(({ id, icon: Icon, label }) => <button type="button" key={id}
              aria-pressed={mode === id} disabled={occupied}
              onClick={() => recorderService.setMode(id satisfies CaptureMode)}><Icon size={14} aria-hidden="true" />{t.recorder[label]}</button>)}
          </div>
          <button className="primary-button compact-button" type="button" disabled={occupied}
            onClick={() => { setHideMicIssue(false); void recorderService.start(meeting); }}>
            {mode === "import" ? <FolderOpen size={14} aria-hidden="true" /> : <Circle size={12} fill="currentColor" aria-hidden="true" />}
            {status === "saving" ? t.recorder.saving : status === "starting" ? t.recorder.starting
              : mode === "import" ? t.recorder.importAudio : t.recorder.start}
          </button>
          <div className="ml-auto flex-row-gap">
            {mode !== "import" && (
              <button type="button" className="ghost-button" aria-expanded={audioOpen}
                onClick={() => setAudioOpen((value) => !value)}>
                <SlidersHorizontal size={14} aria-hidden="true" />
                <span>{t.recorder.audioOptions}</span>
                {speechEnabled && <span className="status-dot" data-status="synced" aria-hidden="true" />}
              </button>
            )}
            {onClose && !occupied && (
              <button type="button" className="icon-button" aria-label={t.common.dismiss} title={t.common.dismiss}
                onClick={onClose}>
                <X size={15} aria-hidden="true" />
              </button>
            )}
          </div>
        </> : <>
          <span className="live-indicator" data-active={status === "recording"} aria-hidden="true" />
          <output className="elapsed recorder-clock" data-active={status === "recording"}>{clock}</output>
          <button className="secondary-button compact-button" type="button"
            disabled={pendingTransport || status === "paused" && Boolean(source?.ended) && !source?.hasSystemAudio && source?.micIssue !== null}
            onClick={() => void recorderService.togglePause()}>
            {status === "paused" ? <Play size={14} aria-hidden="true" /> : <Pause size={14} aria-hidden="true" />}
            {status === "paused" ? t.recorder.resume : t.recorder.pause}
          </button>
          <button type="button" className="danger-button compact-button" onClick={() => void recorderService.stop()}>
            <Square size={13} fill="currentColor" aria-hidden="true" />{t.recorder.stop}
          </button>
          {mode === "screen" && <button type="button" className="ghost-button" disabled={switching}
            onClick={() => void recorderService.switchAppWindow()}>{source?.ended ? t.audioWarnings.reselectWindow : t.recorder.switchWindow}</button>}
          {source && !source.ended && <span className="source-badge" title={t.recorder.activeSource + " · " + source.label}>
            <Monitor size={13} aria-hidden="true" />{surface}{source.label ? " · " + source.label : ""}
          </span>}
          {isTauri() && (mode === "screen" || mode === "wasapi") && (
            <button type="button" className="icon-button hud-reopen-btn ml-auto"
              aria-label={t.recorder.hudShow} title={t.recorder.hudShow}
              onClick={() => {
                const state = useRecorder.getState();
                void tauriApi.hudSyncState(buildHudSnapshot(state, meeting.card.title, { visible: true, forceShow: true }))
                  .catch(() => {});
              }}>
              <PictureInPicture2 size={14} aria-hidden="true" />
            </button>
          )}
        </>}
      </div>
      {showAudioMixers && <div className="recorder-audio">
        <InputLevel channel="mic" enabled={status !== "saving"} />
        <InputLevel channel="system" enabled={status !== "saving"} />
        {recorderService.isSupported && <label className="speech-option" title={t.transcript.consent}>
          <input type="checkbox" checked={speechEnabled} onChange={(event) => {
            const enabled = event.currentTarget.checked;
            if (!enabled || window.confirm(t.transcript.consent)) recorderService.setSpeech(enabled);
          }} />{t.transcript.live}
        </label>}
      </div>}
      {systemHint && <div className="workspace-hint recorder-warning" role="status">
        <span>{t.audioWarnings.noSystemAudio}</span><button type="button" className="icon-button" aria-label={t.common.dismiss}
          onClick={() => useRecorder.setState({ systemHint: false })}><X size={15} aria-hidden="true" /></button>
      </div>}
      {source?.micIssue && !hideMicIssue && <div className="workspace-hint recorder-warning" role="status">
        <span>{t.audioWarnings[source.micIssue]}</span><button type="button" className="icon-button" aria-label={t.common.dismiss}
          onClick={() => setHideMicIssue(true)}><X size={15} aria-hidden="true" /></button>
      </div>}
      {speechError && <div className="workspace-hint recorder-warning" role="status">
        <span>{formatLiveSpeechError(speechError, t, language, auth?.status === "signed_in")}</span>
        <button type="button" className="icon-button" aria-label={t.common.dismiss}
          onClick={() => useRecorder.setState({ speechError: null })}><X size={15} aria-hidden="true" /></button>
      </div>}
    </section>
  );
}

