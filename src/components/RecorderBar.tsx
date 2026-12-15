import { AudioLines, Circle, FolderOpen, Mic, MicOff, Monitor, Pause, Play, Square, Volume2, VolumeX, X } from "lucide-react";
import { useState } from "react";
import { useTranslation } from "../i18n";
import { formatDuration } from "../lib/format";
import { recorderService, useRecorder, type CaptureMode } from "../services/recorderService";
import { formatIpcError, normalizeIpcError, tauriApi } from "../services/tauriApi";
import { useMeetingStore } from "../store/useMeetingStore";
import type { IpcError, Meeting, SpokenLanguage } from "../types/meeting";

const modes = [
  { id: "screen", label: "screen", icon: Monitor },
  { id: "wasapi", label: "audio", icon: AudioLines },
  { id: "import", label: "importAudio", icon: FolderOpen },
] as const;
const languages = ["vi-VN", "en-US", "ja-JP"] as const;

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
      <Icon size={17} aria-hidden="true" />
    </button>
    <div>
      <label>{name}<input type="range" min="0" max="1" step="0.01" disabled={!enabled}
        value={gain.value} aria-label={name + " · " + t.recorder.volume}
        onChange={(event) => recorderService.setGain(channel, { value: event.currentTarget.valueAsNumber })} /></label>
      <meter min="0" max="1" value={level} aria-label={name} />
    </div>
  </div>;
}

export function RecorderBar({ meeting }: { meeting: Meeting }) {
  const { t, language } = useTranslation();
  const mode = useRecorder((state) => state.mode);
  const status = useRecorder((state) => state.status);
  const source = useRecorder((state) => state.source);
  const switching = useRecorder((state) => state.switching);
  const systemHint = useRecorder((state) => state.systemHint);
  const pendingTransport = useRecorder((state) => state.pendingTransport);
  const error = useRecorder((state) => state.meetingId === meeting.card.id ? state.error : null);
  const speechEnabled = useRecorder((state) => state.speechEnabled);
  const elapsed = useRecorder((state) => Math.floor(state.elapsedMs / 1000) * 1000);
  const [languagePending, setLanguagePending] = useState(false);
  const [languageError, setLanguageError] = useState<IpcError | null>(null);
  const [hideMicIssue, setHideMicIssue] = useState(false);

  const occupied = status !== "idle";
  const active = status === "recording" || status === "paused";
  const elapsedText = formatDuration(elapsed, language);
  const clock = elapsed < 3_600_000 ? "00:" + elapsedText : elapsedText;
  const surface = source ? ({
    window: t.recorder.surfaceWindow, monitor: t.recorder.surfaceMonitor,
    browser: t.recorder.surfaceBrowser, unknown: t.recorder.surfaceUnknown,
  })[source.surface] : null;

  async function changeLanguage(value: SpokenLanguage) {
    const change = { field: "spoken_language", value } as const;
    setLanguagePending(true);
    setLanguageError(null);
    try {
      const saved = await tauriApi.update_meeting({ meetingId: meeting.card.id, change });
      useMeetingStore.getState().applyChange(change, saved);
      recorderService.setLanguage(meeting.card.id, value);
    } catch (error) {
      setLanguageError(normalizeIpcError(error));
    } finally {
      setLanguagePending(false);
    }
  }

  if (meeting.media && !error) return null;
  const failure = languageError ?? error;
  return (
    <section className="meeting-panel recorder-panel" aria-label={t.mediaPlayer.title}>
      {failure && <div className="workspace-hint recorder-warning" role="status">
        <span>{formatIpcError(failure, t, language)}</span>
        <button type="button" className="icon-button" aria-label={t.common.dismiss}
          onClick={() => { setLanguageError(null); useRecorder.setState({ error: null }); }}><X size={15} aria-hidden="true" /></button>
      </div>}
      {!meeting.media && <>
        <div className="recorder-options">
          <div className="segments">
            {modes.map(({ id, icon: Icon, label }) => <button type="button" key={id}
              aria-pressed={mode === id} disabled={occupied}
              onClick={() => recorderService.setMode(id satisfies CaptureMode)}><Icon size={15} aria-hidden="true" />{t.recorder[label]}</button>)}
          </div>
          {mode !== "import" && <label className="select-label">{t.settings.spokenLanguage}
            <select value={meeting.card.spokenLanguage} disabled={languagePending || status === "starting" || status === "saving"}
              onChange={(event) => void changeLanguage(event.currentTarget.value as SpokenLanguage)}>
              {languages.map((code) => <option value={code} key={code} lang={code}>{t.spokenLanguageNames[code]}</option>)}
            </select>
          </label>}
        </div>
        <div className="recorder-transport">
          {active ? <>
            <button className="secondary-button" type="button" disabled={pendingTransport || status === "paused" && Boolean(source?.ended) && !source?.hasSystemAudio && source?.micIssue !== null}
              onClick={() => void recorderService.togglePause()}>
              {status === "paused" ? <Play size={16} aria-hidden="true" /> : <Pause size={16} aria-hidden="true" />}
              {status === "paused" ? t.recorder.resume : t.recorder.pause}
            </button>
            <button type="button" className="danger-button" onClick={() => void recorderService.stop()}>
              <Square size={15} fill="currentColor" aria-hidden="true" />{t.recorder.stop}
            </button>
            {mode === "screen" && <button type="button" className="secondary-button" disabled={switching}
              onClick={() => void recorderService.switchAppWindow()}>{source?.ended ? t.audioWarnings.reselectWindow : t.recorder.switchWindow}</button>}
          </> : <button className="primary-button" type="button" disabled={occupied || languagePending}
            onClick={() => { setHideMicIssue(false); void recorderService.start(meeting); }}>
            {mode === "import" ? <FolderOpen size={16} aria-hidden="true" /> : <Circle size={15} fill="currentColor" aria-hidden="true" />}
            {status === "saving" ? t.recorder.saving : status === "starting" ? t.recorder.starting
              : mode === "import" ? t.recorder.importAudio : t.recorder.start}
          </button>}
          {mode !== "import" && <output className="elapsed recorder-clock" data-active={status === "recording"}>{clock}</output>}
          {source && !source.ended && <span className="source-badge" title={t.recorder.activeSource + " · " + source.label}>
            <Monitor size={15} aria-hidden="true" />{surface}{source.label ? " · " + source.label : ""}
          </span>}
        </div>
        {mode !== "import" && <div className="recorder-audio">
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
      </>}
    </section>
  );
}

