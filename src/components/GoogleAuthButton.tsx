import { useEffect } from "react";
import { listen } from "@tauri-apps/api/event";
import { isTauri } from "@tauri-apps/api/core";
import { CloudDownload, LogIn, LogOut, UserRound } from "lucide-react";
import { useTranslation } from "../i18n";
import { phase5 } from "../i18n/phase5";
import { formatIpcError, normalizeIpcError, tauriApi } from "../services/tauriApi";
import { applySyncStatus, useAuthStore } from "../store/useAuthStore";
import type { LoopInEvents } from "../types/meeting";

export function GoogleAuthButton({ locked }: { locked: boolean }) {
  const { t, language } = useTranslation();
  const copy = phase5[language];
  const { auth, pending, error, pulling, syncId, pullResult, download, login, cancelLogin, logout, pull } = useAuthStore();
  useEffect(() => {
    if (!isTauri()) return;
    let disposed = false;
    let checkingSession = false;
    let lastCheck = Date.now();
    const checkSession = async (force = false) => {
      const before = useAuthStore.getState();
      if (disposed || checkingSession || before.pending || before.auth?.status !== "signed_in") return;
      if (!force && Date.now() - lastCheck < 60_000) return;
      lastCheck = Date.now();
      checkingSession = true;
      try {
        const auth = await tauriApi.googleAuthState();
        if (!disposed && useAuthStore.getState().auth === before.auth) {
          useAuthStore.setState({ auth, ...(auth.status === "signed_in" ? {} : { targetFolder: null }) });
        }
      } catch (error) {
        if (!disposed && useAuthStore.getState().auth === before.auth) {
          useAuthStore.setState({ error: normalizeIpcError(error) });
        }
      } finally {
        checkingSession = false;
      }
    };
    const onFocus = () => { void checkSession(true); };
    const onActivity = () => { void checkSession(); };
    const onOnline = () => { if (document.hasFocus()) onFocus(); };
    const listeners = [
      listen<LoopInEvents["auth:state-changed"]>("auth:state-changed", ({ payload }) => {
        if (!disposed) {
          useAuthStore.setState({ auth: payload, ...(payload.status === "signed_in" ? {} : { targetFolder: null }) });
          if (payload.status === "signed_in") void useAuthStore.getState().loadTargetFolder();
        }
      }),
      listen<LoopInEvents["drive:upload-progress"]>("drive:upload-progress", ({ payload }) => {
        if (!disposed && useAuthStore.getState().syncId === payload.meetingId) useAuthStore.setState({ progress: payload });
      }),
      listen<LoopInEvents["drive:sync-status"]>("drive:sync-status", ({ payload }) => {
        if (!disposed) applySyncStatus(payload.meetingId, payload.status);
      }),
      listen<LoopInEvents["drive:download-progress"]>("drive:download-progress", ({ payload }) => {
        if (!disposed && useAuthStore.getState().pulling) useAuthStore.setState({ download: payload });
      }),
    ];
    void Promise.allSettled(listeners).then(() => {
      if (!disposed) void useAuthStore.getState().load();
    });
    window.addEventListener("focus", onFocus);
    window.addEventListener("online", onOnline);
    window.addEventListener("pointerdown", onActivity);
    window.addEventListener("keydown", onActivity);
    return () => {
      disposed = true;
      window.removeEventListener("focus", onFocus);
      window.removeEventListener("online", onOnline);
      window.removeEventListener("pointerdown", onActivity);
      window.removeEventListener("keydown", onActivity);
      for (const listener of listeners) void listener.then((stop) => stop(), () => {});
    };
  }, []);

  const busy = pending || pulling || syncId !== null;
  const number = new Intl.NumberFormat(language);
  return <section className="google-account">
    {auth?.status === "signed_in" ? (
      <div className="google-account-row">
        <div className="google-profile" title={auth.email}>
          {auth.picture ? <img src={auth.picture} alt="" referrerPolicy="no-referrer" />
            : <UserRound size={16} aria-hidden="true" />}
          <div className="google-profile-text">
            <strong>{auth.name ?? auth.email}</strong>
            {auth.name && <small>{auth.email}</small>}
          </div>
        </div>
        <div className="google-account-actions">
          <button type="button" className="icon-button" title={pulling ? copy.pulling : t.driveSync.restore}
            aria-label={pulling ? copy.pulling : t.driveSync.restore} disabled={busy || locked} onClick={() => void pull()}>
            <CloudDownload size={15} aria-hidden="true" />
          </button>
          <button type="button" className="icon-button" title={copy.signOut} aria-label={copy.signOut} disabled={busy}
            onClick={() => void logout()}><LogOut size={15} aria-hidden="true" /></button>
        </div>
      </div>
    ) : (
      <div className="google-signin-stack">
        {auth?.status === "signed_out" && auth.reason === "session_expired" && <p className="google-hint" role="status">{copy.reauth}</p>}
        <div className="google-signin-row">
          <button type="button" className="tool-button w-full" disabled={busy || auth?.status === "signing_in"} onClick={() => void login(language)}>
            <LogIn size={14} aria-hidden="true" />{auth?.status === "signing_in" ? copy.signingIn : copy.signIn}
          </button>
          {auth?.status === "signing_in" && <button type="button" className="tool-button"
            onClick={() => void cancelLogin()}>{t.common.cancel}</button>}
        </div>
      </div>
    )}
    {error && syncId === null && <p className="error-text" role="alert">{formatIpcError(error, t, language)}</p>}
    {download && <div className="drive-badge">
      <progress max={100} value={download.percent} aria-label={copy.pulling} />
      <small>{new Intl.NumberFormat(language, { style: "percent" }).format(download.percent / 100)}</small>
    </div>}
    {pullResult && <div className="google-hint" role="status">
      <p>{copy.pullResult.replace("{restored}", number.format(pullResult.restoredMeetingIds.length))
        .replace("{skipped}", number.format(pullResult.skippedCount)).replace("{failed}", number.format(pullResult.failures.length))}</p>
      {pullResult.failures.length > 0 && <ul>{pullResult.failures.map(({ driveFolderId, error }) =>
        <li key={driveFolderId}>{formatIpcError(error, t, language)}</li>)}</ul>}
    </div>}
  </section>;
}
