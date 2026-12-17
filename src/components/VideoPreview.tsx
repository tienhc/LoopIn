import { ChevronDown, Monitor } from "lucide-react";
import { useEffect, useRef, useState } from "react";
import { useTranslation } from "../i18n";
import { recorderService, useRecorder } from "../services/recorderService";

function PreviewVideo({ stream, label }: { stream: MediaStream; label: string }) {
  const video = useRef<HTMLVideoElement>(null);
  useEffect(() => {
    const element = video.current;
    if (!element) return;
    element.srcObject = stream;
    return () => { element.srcObject = null; };
  }, [stream]);
  return <video className="preview-video" ref={video} muted autoPlay playsInline aria-label={label} />;
}

export function VideoPreview() {
  const { t } = useTranslation();
  const source = useRecorder((state) => state.source);
  const switching = useRecorder((state) => state.switching);
  const status = useRecorder((state) => state.status);
  const [open, setOpen] = useState(false);
  if (!source || (status !== "recording" && status !== "paused")) return null;

  return <section className="live-preview no-print" aria-label={t.recorder.preview}>
    {source.ended ? <div className="preview-header" role="status">
      <span>{t.audioWarnings.sourceEnded}</span>
      <button type="button" className="secondary-button compact-button" disabled={switching}
        onClick={() => void recorderService.switchAppWindow()}>{t.audioWarnings.reselectWindow}</button>
    </div> : <>
      <button type="button" aria-expanded={open} className="preview-header" onClick={() => setOpen(!open)}>
        <Monitor size={14} aria-hidden="true" />{t.recorder.preview}<ChevronDown size={14} aria-hidden="true" />
      </button>
      {open && source.stream && <PreviewVideo stream={source.stream} label={t.recorder.preview} />}
    </>}
  </section>;
}

