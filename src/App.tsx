import { useEffect, useRef, useState } from "react";
import { isTauri } from "@tauri-apps/api/core";
import { getCurrentWindow } from "@tauri-apps/api/window";
import { AudioLines, FileText, Plus, X } from "lucide-react";
import { MeetingDialog } from "./components/MeetingDialog";
import { MediaPlayer } from "./components/MediaPlayer";
import { NoteEditor } from "./components/NoteEditor";
import { RecorderBar } from "./components/RecorderBar";
import { Sidebar } from "./components/Sidebar";
import { TranscriptPanel } from "./components/TranscriptPanel";
import { VideoPreview } from "./components/VideoPreview";
import { AiMinutesPanel } from "./components/AiMinutesPanel";
import { DriveControls } from "./components/DriveControls";
import { ExportControls } from "./components/ExportControls";
import { SettingsModal } from "./components/SettingsModal";
import { useTranslation } from "./i18n";
import { flushDrafts } from "./lib/useDraft";
import { recorderService, useRecorder } from "./services/recorderService";
import { formatIpcError, normalizeIpcError } from "./services/tauriApi";
import { useMeetingStore } from "./store/useMeetingStore";
import { useSettingsStore } from "./store/useSettingsStore";
import type { Id, MeetingCard } from "./types/meeting";

type Dialog = { kind: "create"; id: Id } | { kind: "delete"; meeting: MeetingCard };

export function App() {
  const { t, language } = useTranslation();
  const { settings, load } = useSettingsStore();
  const { refresh, selected, selectedId, selectionError, select, createMeeting, deleteMeeting } = useMeetingStore();
  const [dialog, setDialog] = useState<Dialog | null>(null);
  const [settingsOpen, setSettingsOpen] = useState(false);
  const [exporting, setExporting] = useState(false);
  const [dismissed, setDismissed] = useState<string[]>([]);
  const [retrying, setRetrying] = useState(false);
  const recovery = useRecorder((state) => state.recovery);
  const startupError = useRecorder((state) => state.meetingId === null ? state.error : null);
  const locked = useRecorder((state) => state.status !== "idle");
  const translations = useRef(t);
  translations.current = t;
  const closing = useRef(false);

  useEffect(() => { void load(); }, [load]);
  useEffect(() => { void refresh(); }, [refresh]);
  useEffect(() => { if (isTauri()) void recorderService.initialize(); }, []);
  useEffect(() => {
    if (!isTauri()) return;
    const listener = getCurrentWindow().onCloseRequested(async (event) => {
      const { status } = useRecorder.getState();
      const locale = translations.current;
      if (closing.current || status === "starting" || status === "saving") {
        event.preventDefault();
        if (!closing.current) window.alert(locale.recorder.closeBusy);
        return;
      }
      if (status !== "idle" && !window.confirm(locale.recorder.closeCapture)) {
        event.preventDefault();
        return;
      }
      closing.current = true;
      try {
        if (await flushDrafts()) await recorderService.stop();
        else event.preventDefault();
      } finally {
        closing.current = false;
      }
    });
    return () => { void listener.then((unlisten) => unlisten(), () => {}); };
  }, []);
  useEffect(() => {
    document.documentElement.lang = language;
    document.documentElement.classList.toggle("dark", settings?.theme === "dark");
    document.title = t.common.appName;
  }, [language, settings?.theme, t.common.appName]);

  async function openCreate() {
    if (exporting) return;
    if (await flushDrafts() && useRecorder.getState().status === "idle") {
      setDialog({ kind: "create", id: crypto.randomUUID() });
    }
  }

  async function openMeeting(id: Id) {
    if (exporting || selectedId === id || useRecorder.getState().status !== "idle") return;
    if (await flushDrafts() && useRecorder.getState().status === "idle") await select(id);
  }

  async function confirmDelete(meeting: MeetingCard) {
    if (exporting) return;
    if (await flushDrafts() && useRecorder.getState().status === "idle") setDialog({ kind: "delete", meeting });
  }

  async function retryRecovery() {
    setRetrying(true);
    try {
      await recorderService.recover();
      useRecorder.setState({ error: null });
    } catch (error) {
      useRecorder.setState({ meetingId: null, error: normalizeIpcError(error) });
    } finally {
      setRetrying(false);
    }
  }

  return (
    <div className="app-shell">
      <header className="app-header no-print">
        <div className="brand"><span className="brand-mark"><AudioLines size={20} aria-hidden="true" /></span>{t.common.appName}</div>
        <div className="header-location"><FileText size={16} aria-hidden="true" />{t.workspace.selectedTitle}</div>
      </header>
      <Sidebar locked={locked || exporting} onSelect={(id) => void openMeeting(id)}
        onCreate={() => void openCreate()} onDelete={(meeting) => void confirmDelete(meeting)}
        onSettings={() => { if (!exporting) setSettingsOpen(true); }} />
      <main className="workspace">
        {(startupError || recovery.some((entry) => entry.status !== "discarded_empty" &&
          !dismissed.includes(entry.sessionId + entry.status))) &&
          <div className="recovery-notices no-print">
            {startupError && <div className="workspace-hint recorder-warning" role="status">
              {formatIpcError(startupError, t, language)}
              <button type="button" className="tool-button" disabled={retrying || locked} onClick={() => void retryRecovery()}>{t.recorder.retryRecovery}</button>
            </div>}
            {recovery.map((entry) => entry.status === "discarded_empty" || dismissed.includes(entry.sessionId + entry.status) ? null :
              <div className="workspace-hint recorder-warning" role="status" key={entry.sessionId}>
                <span>{entry.status === "recovered" ? t.recorder.recovered.replace("{title}", () => entry.saved.meeting.title)
                  : t.recorder.recoveryFailed + " " + formatIpcError(entry.error, t, language)}</span>
                {entry.status === "failed" && <button className="tool-button" type="button" disabled={retrying || locked}
                  onClick={() => void retryRecovery()}>{t.recorder.retryRecovery}</button>}
                <button type="button" className="icon-button" aria-label={t.common.dismiss}
                  onClick={() => setDismissed((ids) => [...ids, entry.sessionId + entry.status])}><X size={15} aria-hidden="true" /></button>
              </div>)}
          </div>}
        {selected ? (
          <article className="workspace-content meeting-workspace" key={selected.card.id}>
            <div className="no-print meeting-screen">
              <RecorderBar meeting={selected} />
              <DriveControls meeting={selected.card} locked={locked} />
              <VideoPreview />
              <MediaPlayer meeting={selected} />
              <div className="workspace-panes">
                <NoteEditor meeting={selected} />
                <TranscriptPanel meeting={selected} />
              </div>
              <AiMinutesPanel meeting={selected} locked={locked} />
            </div>
            <ExportControls meeting={selected} locked={locked} onPending={setExporting} />
          </article>
        ) : (
          <div className="empty-workspace">
            {selectionError && selectedId ? (
              <>
                <p role="alert" className="error-text">{formatIpcError(selectionError, t, language)}</p>
                <button className="secondary-button" type="button" onClick={() => void select(selectedId)}>{t.common.retry}</button>
              </>
            ) : selectedId ? (
              <p role="status">{t.common.loading}</p>
            ) : (
              <>
                <span className="empty-icon"><FileText size={33} strokeWidth={1.5} aria-hidden="true" /></span>
                <h1>{t.workspace.emptyTitle}</h1>
                <p>{t.workspace.emptyBody}</p>
                <button className="primary-button no-print" type="button" disabled={!settings} onClick={() => void openCreate()}>
                  <Plus size={18} aria-hidden="true" />{t.sidebar.newMeeting}
                </button>
              </>
            )}
          </div>
        )}
      </main>
      {dialog?.kind === "create" && settings && (
        <MeetingDialog title={t.sidebar.newMeeting} onClose={() => setDialog(null)}
          onConfirm={(title) => createMeeting({ id: dialog.id, title, spokenLanguage: settings.spokenLanguage })} />
      )}
      {dialog?.kind === "delete" && (
        <MeetingDialog title={t.sidebar.deleteTitle} meetingTitle={dialog.meeting.title}
          onClose={() => setDialog(null)} onConfirm={() => deleteMeeting(dialog.meeting.id)} />
      )}
      {settingsOpen && <SettingsModal onClose={() => setSettingsOpen(false)} />}
    </div>
  );
}
