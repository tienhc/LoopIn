import { useCallback, useEffect, useRef, useState } from "react";
import { ChevronRight, Folder, FolderPlus, RefreshCw, X } from "lucide-react";
import { useTranslation } from "../i18n";
import { phase5 } from "../i18n/phase5";
import { isImeKey, useComposition } from "../lib/useDraft";
import { formatIpcError, normalizeIpcError, tauriApi } from "../services/tauriApi";
import { useAuthStore } from "../store/useAuthStore";
import type { DriveFolder, IpcError } from "../types/meeting";

interface Props {
  mode: "sync" | "select";
  meetingId?: string;
  locked?: boolean;
  onClose: () => void;
  onSelectFolder: (folder: DriveFolder, saveAsDefault: boolean, syncNow: boolean) => Promise<void>;
}

export function DriveFolderModal({ mode, meetingId, locked, onClose, onSelectFolder }: Props) {
  const { t, language } = useTranslation();
  const copy = phase5[language];
  const dialog = useRef<HTMLDialogElement>(null);
  const nameInput = useRef<HTMLInputElement>(null);
  const requestGen = useRef(0);
  const [trail, setTrail] = useState<DriveFolder[]>(() => [{ id: "root", name: t.driveSync.myDrive }]);
  const [folders, setFolders] = useState<DriveFolder[]>([]);
  const [loading, setLoading] = useState(true);
  const [submitting, setSubmitting] = useState(false);
  const [creating, setCreating] = useState(false);
  const [folderName, setFolderName] = useState("");
  const [saveAsDefault, setSaveAsDefault] = useState(true);
  const [error, setError] = useState<IpcError | null>(null);
  const folderIme = useComposition<HTMLInputElement>(setFolderName);

  const current = trail[trail.length - 1];

  const loadFolder = useCallback(async (target: DriveFolder, nextTrail?: DriveFolder[]) => {
    const generation = ++requestGen.current;
    setLoading(true);
    setError(null);
    if (nextTrail) setTrail(nextTrail);
    try {
      const result = await tauriApi.driveListFolders({
        parentId: target.id === "root" ? null : target.id,
      });
      if (generation !== requestGen.current) return;
      setFolders(result.folders);
    } catch (cause) {
      if (generation === requestGen.current) {
        setError(normalizeIpcError(cause));
      }
    } finally {
      if (generation === requestGen.current) setLoading(false);
    }
  }, []);

  useEffect(() => {
    const element = dialog.current;
    element?.showModal?.();
    void loadFolder({ id: "root", name: t.driveSync.myDrive });
    return () => { element?.close?.(); };
  }, [loadFolder, t.driveSync.myDrive]);

  useEffect(() => {
    if (creating) nameInput.current?.focus();
  }, [creating]);

  async function createNewFolder() {
    const trimmed = folderName.trim();
    if (!trimmed || submitting || folderIme.composing.current) return;
    setSubmitting(true);
    setError(null);
    try {
      const created = await tauriApi.driveCreateFolder({
        parentId: current.id === "root" ? null : current.id,
        name: trimmed,
      });
      setFolderName("");
      setCreating(false);
      await loadFolder(created, [...trail, created]);
    } catch (cause) {
      setError(normalizeIpcError(cause));
    } finally {
      setSubmitting(false);
    }
  }

  async function confirm(syncNow: boolean, persistDefault: boolean) {
    if (submitting || folderIme.composing.current) return;
    setSubmitting(true);
    setError(null);
    try {
      await onSelectFolder(current, persistDefault, syncNow);
    } catch (cause) {
      setError(normalizeIpcError(cause));
      setSubmitting(false);
    }
  }

  const needsReauth = error?.messageKey === "reauth_required" || error?.messageKey === "auth_required";

  return (
    <dialog ref={dialog} className="phase-dialog drive-folder-dialog no-print"
      aria-labelledby="drive-folder-heading"
      onCancel={(event) => {
        event.preventDefault();
        if (submitting || folderIme.composing.current) return;
        if (creating) {
          setCreating(false);
          setFolderName("");
          return;
        }
        onClose();
      }}>
      <div className="phase-heading">
        <h2 id="drive-folder-heading">{t.driveSync.chooseFolder}</h2>
        <button type="button" className="icon-button" aria-label={t.common.dismiss}
          disabled={submitting} onClick={onClose}>
          <X size={18} aria-hidden="true" />
        </button>
      </div>

      <div className="folder-toolbar">
        <nav className="folder-breadcrumbs" aria-label={t.driveSync.destination}>
          {trail.map((item, index) => (
            <span key={item.id} className="folder-crumb-item">
              {index > 0 && <ChevronRight size={13} aria-hidden="true" />}
              <button type="button" className="ghost-button"
                aria-current={index === trail.length - 1 ? "location" : undefined}
                disabled={loading || submitting || index === trail.length - 1}
                onClick={() => void loadFolder(item, trail.slice(0, index + 1))}>
                {index === 0 ? t.driveSync.myDrive : item.name}
              </button>
            </span>
          ))}
        </nav>
        <div className="folder-toolbar-actions">
          <button type="button" className="icon-button" title={t.driveSync.refresh}
            aria-label={t.driveSync.refresh} disabled={loading || submitting}
            onClick={() => void loadFolder(current)}>
            <RefreshCw size={14} aria-hidden="true" />
          </button>
          <button type="button" className="tool-button" disabled={loading || submitting}
            onClick={() => { setCreating((open) => !open); setError(null); }}>
            <FolderPlus size={14} aria-hidden="true" />
            <span>{t.driveSync.newFolder}</span>
          </button>
        </div>
      </div>

      {creating && (
        <div className="folder-create-row">
          <input ref={nameInput} type="text" className="text-input" maxLength={128}
            aria-label={t.driveSync.newFolder}
            placeholder={t.driveSync.folderNamePlaceholder}
            value={folderName}
            disabled={submitting}
            onChange={(event) => setFolderName(event.currentTarget.value)}
            onCompositionStart={folderIme.onCompositionStart}
            onCompositionEnd={folderIme.onCompositionEnd}
            onKeyDown={(event) => {
              if (folderIme.active(event) || isImeKey(event.nativeEvent)) return;
              if (event.key === "Enter") {
                event.preventDefault();
                void createNewFolder();
              } else if (event.key === "Escape") {
                event.preventDefault();
                event.stopPropagation();
                setCreating(false);
                setFolderName("");
              }
            }} />
          <button type="button" className="primary-button compact-button"
            disabled={submitting || !folderName.trim()}
            onClick={() => void createNewFolder()}>
            {t.driveSync.createFolder}
          </button>
          <button type="button" className="tool-button" disabled={submitting}
            onClick={() => { setCreating(false); setFolderName(""); }}>
            {t.common.cancel}
          </button>
        </div>
      )}

      <div className="folder-list" role="region" aria-busy={loading} aria-label={t.driveSync.chooseFolder}>
        {loading ? (
          <p className="panel-empty" role="status">{t.common.loading}</p>
        ) : folders.length === 0 ? (
          <p className="panel-empty">{t.driveSync.emptyFolder}</p>
        ) : (
          <ul>
            {folders.map((folder) => (
              <li key={folder.id}>
                <button type="button" className="folder-row" disabled={submitting}
                  onClick={() => void loadFolder(folder, [...trail, folder])}>
                  <Folder size={15} aria-hidden="true" />
                  <span>{folder.name}</span>
                  <ChevronRight size={14} aria-hidden="true" className="folder-row-arrow" />
                </button>
              </li>
            ))}
          </ul>
        )}
      </div>

      {error && (
        <div className="folder-error-row">
          <p role="alert" className="error-text">{formatIpcError(error, t, language)}</p>
          {needsReauth && (
            <button type="button" className="tool-button" disabled={submitting}
              onClick={async () => {
                await useAuthStore.getState().login(language);
                void loadFolder(current);
              }}>
              {copy.signIn}
            </button>
          )}
        </div>
      )}

      <div className="drive-modal-meta">
        <span className="drive-destination-label">
          {t.driveSync.destination}: <strong>{trail.map((item, index) => index === 0 ? t.driveSync.myDrive : item.name).join(" / ")}</strong>
        </span>
        {mode === "sync" && (
          <label className="speech-option">
            <input type="checkbox" checked={saveAsDefault} disabled={submitting}
              onChange={(event) => setSaveAsDefault(event.currentTarget.checked)} />
            <span>{t.driveSync.saveAsDefault}</span>
          </label>
        )}
      </div>

      <div className="drive-modal-footer">
        <button type="button" className="secondary-button compact-button" disabled={submitting} onClick={onClose}>
          {t.common.cancel}
        </button>
        {mode === "select" ? (
          <>
            <button type="button" className={meetingId ? "secondary-button compact-button" : "primary-button compact-button"}
              disabled={submitting || loading} onClick={() => void confirm(false, true)}>
              {t.driveSync.saveFolder}
            </button>
            {meetingId && (
              <button type="button" className="primary-button compact-button"
                disabled={submitting || loading || locked}
                onClick={() => void confirm(true, true)}>
                {t.driveSync.syncHere}
              </button>
            )}
          </>
        ) : (
          <button type="button" className="primary-button compact-button"
            disabled={submitting || loading || locked}
            onClick={() => void confirm(true, saveAsDefault)}>
            {t.driveSync.syncHere}
          </button>
        )}
      </div>
    </dialog>
  );
}
