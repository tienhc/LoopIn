import { useEffect } from "react";
import { listen } from "@tauri-apps/api/event";
import { isTauri } from "@tauri-apps/api/core";
import { CloudDownload, LogIn, LogOut, UserRound } from "lucide-react";
import { useTranslation } from "../i18n";
import { phase5 } from "../i18n/phase5";
import { formatIpcError } from "../services/tauriApi";
import { applySyncStatus, useAuthStore } from "../store/useAuthStore";
import type { MeetLiteEvents } from "../types/meeting";

export function GoogleAuthButton({ locked }: { locked: boolean }) {
  const { t, language } = useTranslation();
  const copy = phase5[language];
  const { auth, pending, error, pulling, syncId, pullResult, download, login, cancelLogin, logout, pull } = useAuthStore();
  useEffect(() => {
    if (!isTauri()) return;
    let disposed = false;
    const listeners = [
      listen<MeetLiteEvents["auth:state-changed"]>("auth:state-changed", ({ payload }) => {
        if (!disposed) useAuthStore.setState({ auth: payload });
      }),
      listen<MeetLiteEvents["drive:upload-progress"]>("drive:upload-progress", ({ payload }) => {
        if (!disposed && useAuthStore.getState().syncId === payload.meetingId) useAuthStore.setState({ progress: payload });
      }),
      listen<MeetLiteEvents["drive:sync-status"]>("drive:sync-status", ({ payload }) => {
        if (!disposed) applySyncStatus(payload.meetingId, payload.status);
      }),
      listen<MeetLiteEvents["drive:download-progress"]>("drive:download-progress", ({ payload }) => {
        if (!disposed && useAuthStore.getState().pulling) useAuthStore.setState({ download: payload });
      }),
    ];
    void Promise.allSettled(listeners).then(() => {
      if (!disposed) void useAuthStore.getState().load();
    });
    return () => {
      disposed = true;
      for (const listener of listeners) void listener.then((stop) => stop(), () => {});
    };
  }, []);

  const busy = pending || pulling || syncId !== null;
  const number = new Intl.NumberFormat(language);
  return <section className="google-account">
    {auth?.status === "signed_in" ? <>
      <div className="google-profile">
        {auth.picture ? <img src={auth.picture} alt="" referrerPolicy="no-referrer" />
          : <UserRound size={21} aria-hidden="true" />}
        <div><strong>{auth.name ?? auth.email}</strong>{auth.name && <small>{auth.email}</small>}</div>
      </div>
      <div className="phase-actions">
        <button type="button" className="tool-button" disabled={busy || locked} onClick={() => void pull()}>
          <CloudDownload size={15} aria-hidden="true" />{pulling ? copy.pulling : t.driveSync.restore}
        </button>
        <button type="button" className="icon-button" title={copy.signOut} aria-label={copy.signOut} disabled={busy}
          onClick={() => void logout()}><LogOut size={16} aria-hidden="true" /></button>
      </div>
    </> : <>
      {auth?.status === "signed_out" && auth.reason === "session_expired" && <p role="status">{copy.reauth}</p>}
      <button type="button" className="tool-button" disabled={busy || auth?.status === "signing_in"} onClick={() => void login(language)}>
        <LogIn size={16} aria-hidden="true" />{auth?.status === "signing_in" ? copy.signingIn : copy.signIn}
      </button>
      {auth?.status === "signing_in" && <button type="button" className="tool-button"
        onClick={() => void cancelLogin()}>{t.common.cancel}</button>}
    </>}
    {error && syncId === null && <p className="error-text" role="alert">{formatIpcError(error, t, language)}</p>}
    {download && <div className="drive-badge">
      <progress max={100} value={download.percent} aria-label={copy.pulling} />
      <small>{new Intl.NumberFormat(language, { style: "percent" }).format(download.percent / 100)}</small>
    </div>}
    {pullResult && <div role="status">
      <p>{copy.pullResult.replace("{restored}", number.format(pullResult.restoredMeetingIds.length))
        .replace("{skipped}", number.format(pullResult.skippedCount)).replace("{failed}", number.format(pullResult.failures.length))}</p>
      {pullResult.failures.length > 0 && <ul>{pullResult.failures.map(({ driveFolderId, error }) =>
        <li key={driveFolderId}>{formatIpcError(error, t, language)}</li>)}</ul>}
    </div>}
  </section>;
}
