import { useState } from "react";
import { CloudUpload, FolderOpen, X } from "lucide-react";
import { useTranslation } from "../i18n";
import { phase5 } from "../i18n/phase5";
import { formatIpcError, normalizeIpcError, tauriApi } from "../services/tauriApi";
import { useAuthStore } from "../store/useAuthStore";
import { useStorageStore } from "../store/useStorageStore";
import type { DriveFolder, MeetingCard } from "../types/meeting";
import { DriveFolderModal } from "./DriveFolderModal";

export function DriveBadge({ meeting, compact, onOpenLocal }: {
  meeting: MeetingCard; compact?: boolean; onOpenLocal?: () => void;
}) {
  const { t, language } = useTranslation();
  const progress = useAuthStore((state) => state.progress?.meetingId === meeting.id ? state.progress : null);
  const storageInfo = useStorageStore((state) => state.info);
  const label = t.driveSync[meeting.syncStatus];
  const localTitle = !compact && meeting.syncStatus === "local_only"
    ? (storageInfo ? `${t.sidebar.openStorage}: ${storageInfo.dataDir}` : t.sidebar.openStorage)
    : label;
  return <span className="drive-badge">
    {compact
      ? <span className="status-dot" data-status={meeting.syncStatus} title={label} aria-label={label} />
      : onOpenLocal
        ? <button type="button" className="status-badge status-badge-button" data-status={meeting.syncStatus}
            title={localTitle} onClick={onOpenLocal}><i aria-hidden="true" />{label}</button>
        : <span className="status-badge" data-status={meeting.syncStatus}><i aria-hidden="true" />{label}</span>}
    {progress && progress.phase !== "error" && <>
      <progress max={100} value={progress.percent}
        aria-label={progress.file === "media" ? t.driveSync.uploadMedia : t.driveSync.uploadMetadata} />
      <small>{new Intl.NumberFormat(language, { style: "percent" }).format(progress.percent / 100)}</small>
    </>}
  </span>;
}

export function DriveControls({ meeting, locked }: { meeting: MeetingCard; locked: boolean }) {
  const { t, language } = useTranslation();
  const { auth, targetFolder, pending, pulling, syncId, sync, setTargetFolder, login } = useAuthStore();
  const [modalMode, setModalMode] = useState<"sync" | "select" | null>(null);
  const [openedPath, setOpenedPath] = useState<string | null>(null);
  const [localError, setLocalError] = useState<string | null>(null);
  const busy = pending || pulling || syncId !== null || auth?.status === "signing_in";
  const signedIn = auth?.status === "signed_in";
  const errorHint = meeting.syncStatus === "sync_error" ? (signedIn ? phase5[language].syncRetry : t.errors.reauth_required) : undefined;
  const folderLabel = targetFolder
    ? (targetFolder.id === "root" ? t.driveSync.myDrive : targetFolder.name)
    : t.driveSync.defaultFolder;

  async function openLocal() {
    setLocalError(null);
    try {
      const path = await tauriApi.openLocalStorage({ meetingId: meeting.id });
      setOpenedPath(path);
    } catch (error) {
      setLocalError(formatIpcError(normalizeIpcError(error), t, language));
    }
  }

  async function handleSelectFolder(folder: DriveFolder, saveAsDefault: boolean, syncNow: boolean) {
    if (syncNow) {
      setModalMode(null);
      await sync(meeting.id, {
        targetFolderId: folder.id,
        targetFolderName: folder.name,
        saveAsDefault,
      });
    } else {
      await setTargetFolder(folder);
      setModalMode(null);
    }
  }

  return <>
    <div className="drive-controls" aria-live="polite">
      <DriveBadge meeting={meeting} onOpenLocal={() => void openLocal()} />
      {signedIn && (
        <button type="button" className="ghost-button drive-folder-chip" disabled={locked || busy}
          title={t.driveSync.changeFolder} onClick={() => setModalMode("select")}>
          <FolderOpen size={14} aria-hidden="true" />
          <span className="drive-folder-chip-label">{folderLabel}</span>
        </button>
      )}
      <button type="button" className="ghost-button" disabled={locked || busy} title={errorHint}
        onClick={() => {
          if (!signedIn) {
            void login(language);
          } else if (targetFolder) {
            void sync(meeting.id);
          } else {
            setModalMode("sync");
          }
        }}>
        <CloudUpload size={15} aria-hidden="true" />
        <span>{signedIn ? t.driveSync.syncNow : phase5[language].signIn}</span>
      </button>
    </div>
    {(openedPath || localError) && (
      <div className="export-feedback" role={localError ? "alert" : "status"}>
        <span className="local-path-toast">{localError ?? openedPath}</span>
        <button type="button" className="icon-button" aria-label={t.common.dismiss}
          onClick={() => { setOpenedPath(null); setLocalError(null); }}>
          <X size={13} aria-hidden="true" />
        </button>
      </div>
    )}
    {modalMode && (
      <DriveFolderModal mode={modalMode} meetingId={meeting.id} locked={locked || busy}
        onClose={() => setModalMode(null)} onSelectFolder={handleSelectFolder} />
    )}
  </>;
}
