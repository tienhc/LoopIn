import { CloudUpload } from "lucide-react";
import { useTranslation } from "../i18n";
import { phase5 } from "../i18n/phase5";
import { useAuthStore } from "../store/useAuthStore";
import type { MeetingCard } from "../types/meeting";

export function DriveBadge({ meeting }: { meeting: MeetingCard }) {
  const { t, language } = useTranslation();
  const progress = useAuthStore((state) => state.progress?.meetingId === meeting.id ? state.progress : null);
  return <span className="drive-badge">
    <span className="status-badge" data-status={meeting.syncStatus}><i aria-hidden="true" />{t.driveSync[meeting.syncStatus]}</span>
    {progress && progress.phase !== "error" && <>
      <progress max={100} value={progress.percent}
        aria-label={progress.file === "media" ? t.driveSync.uploadMedia : t.driveSync.uploadMetadata} />
      <small>{new Intl.NumberFormat(language, { style: "percent" }).format(progress.percent / 100)}</small>
    </>}
  </span>;
}

export function DriveControls({ meeting, locked }: { meeting: MeetingCard; locked: boolean }) {
  const { t, language } = useTranslation();
  const { auth, pending, pulling, syncId, sync, login } = useAuthStore();
  const busy = pending || pulling || syncId !== null || auth?.status === "signing_in";
  const signedIn = auth?.status === "signed_in";
  return <div className="phase-actions" aria-live="polite">
    <DriveBadge meeting={meeting} />
    {meeting.syncStatus === "sync_error" && <small>{signedIn ? phase5[language].syncRetry : t.errors.reauth_required}</small>}
    <button type="button" className="tool-button" disabled={locked || busy} onClick={() => void (signedIn ? sync(meeting.id) : login(language))}>
      <CloudUpload size={16} aria-hidden="true" />{signedIn ? t.driveSync.syncNow : phase5[language].signIn}
    </button>
  </div>;
}
