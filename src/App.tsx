import { useEffect, useRef, useState } from "react";
import { isTauri } from "@tauri-apps/api/core";
import { getCurrentWindow } from "@tauri-apps/api/window";
import { listen } from "@tauri-apps/api/event";
import { Download, FileText, PanelLeftOpen, PanelRight, Plus, Sparkles, X } from "lucide-react";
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
import { buildHudSnapshot } from "./lib/hudSnapshot";
import { flushDrafts } from "./lib/useDraft";
import { isIosBuild } from "./lib/platform";
import { recorderService, useRecorder } from "./services/recorderService";
import { isUpdaterSupported } from "./services/updaterService";
import { formatIpcError, normalizeIpcError, tauriApi } from "./services/tauriApi";
import { useMeetingStore } from "./store/useMeetingStore";
import { useSettingsStore } from "./store/useSettingsStore";
import { useStorageStore } from "./store/useStorageStore";
import { formatUpdaterStatus, useUpdaterStore } from "./store/useUpdaterStore";
import type { HudAction, Id, Meeting, MeetingCard } from "./types/meeting";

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
  const [sidebarOpen, setSidebarOpen] = useState(true);
  const [inspectorOpen, setInspectorOpen] = useState(false);
  const [inspectorTab, setInspectorTab] = useState<"transcript" | "fullText">("transcript");
  const [aiToggle, setAiToggle] = useState<{ id: string; open: boolean } | null>(null);
  const [addingRecording, setAddingRecording] = useState(false);
  const pageScrollRef = useRef<HTMLDivElement>(null);
  const aiSectionRef = useRef<HTMLDivElement>(null);
  const recovery = useRecorder((state) => state.recovery);
  const startupError = useRecorder((state) => state.meetingId === null ? state.error : null);
  const locked = useRecorder((state) => state.status !== "idle");
  const liveSpeechActive = useRecorder((state) => state.speechEnabled && state.status === "recording");
  const updaterStatus = useUpdaterStore((state) => state.status);
  const availableVersion = useUpdaterStore((state) => state.availableVersion);
  const updaterProgress = useUpdaterStore((state) => state.progress);
  const dismissedVersion = useUpdaterStore((state) => state.dismissedVersion);
  const updaterErrorKey = useUpdaterStore((state) => state.errorKey);
  const installUpdate = useUpdaterStore((state) => state.install);
  const dismissUpdate = useUpdaterStore((state) => state.dismiss);
  const prevLiveSpeech = useRef(false);
  const translations = useRef(t);
  translations.current = t;
  const closing = useRef(false);

  useEffect(() => { void load(); }, [load]);
  useEffect(() => { void refresh(); }, [refresh]);
  useEffect(() => { if (isTauri()) void recorderService.initialize(); }, []);
  useEffect(() => { if (isTauri()) void useStorageStore.getState().load(); }, []);
  useEffect(() => {
    if (!isUpdaterSupported()) return;
    const updater = useUpdaterStore.getState();
    void updater.loadVersion();
    if (!(import.meta as ImportMeta & { env?: { DEV?: boolean } }).env?.DEV) {
      void updater.check({ silent: true });
    }
  }, []);
  useEffect(() => { setAddingRecording(false); }, [selectedId]);
  const prevRecording = useRef<{ id: string | null; count: number }>({ id: null, count: 0 });
  useEffect(() => {
    const currentId = selected?.card.id ?? null;
    const count = selected?.recordings.length ?? 0;
    if (prevRecording.current.id === currentId && count > prevRecording.current.count && !locked) {
      setAddingRecording(false);
    }
    prevRecording.current = { id: currentId, count };
  }, [locked, selected?.card.id, selected?.recordings.length]);
  useEffect(() => {
    if (liveSpeechActive && !prevLiveSpeech.current) {
      setInspectorOpen(true);
      setInspectorTab("transcript");
    }
    prevLiveSpeech.current = liveSpeechActive;
  }, [liveSpeechActive]);
  useEffect(() => {
    if (!isTauri() || isIosBuild) return;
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

  useEffect(() => {
    if (!isTauri() || isIosBuild) return;
    let disposed = false;
    let throttleTimer: ReturnType<typeof setTimeout> | undefined;
    let lastImmediateKey = "";
    let wasVisible = false;

    const currentMeetingTitle = (meetingId: string | null) => {
      if (!meetingId) return "";
      const store = useMeetingStore.getState();
      if (store.selected?.card.id === meetingId) return store.selected.card.title;
      return store.items.find((item) => item.meeting.id === meetingId)?.meeting.title ?? "";
    };

    let inFlight = { current: false };
    let pending: { value: ReturnType<typeof buildHudSnapshot> | null } = { value: null };

    const sendHudSnapshot = (snapshot: ReturnType<typeof buildHudSnapshot>) => {
      if (disposed) return;
      if (inFlight.current) {
        pending.value = {
          ...snapshot,
          forceShow: Boolean(pending.value?.forceShow || snapshot.forceShow),
        };
        return;
      }
      inFlight.current = true;
      void tauriApi.hudSyncState(snapshot).catch((error) => {
        if ((import.meta as ImportMeta & { env?: { DEV?: boolean } }).env?.DEV) {
          console.warn("loopin_hud_sync", error);
        }
      }).finally(() => {
        inFlight.current = false;
        if (!disposed && pending.value) {
          const next = pending.value;
          pending.value = null;
          sendHudSnapshot(next);
        }
      });
    };

    const pushHud = (forceShow = false) => {
      if (disposed) return;
      const state = useRecorder.getState();
      const snapshot = buildHudSnapshot(state, currentMeetingTitle(state.meetingId), { forceShow });
      sendHudSnapshot(snapshot);
    };

    const unsubRecorder = useRecorder.subscribe((state) => {
      const visible = (state.status === "recording" || state.status === "paused")
        && (state.mode === "screen" || state.mode === "wasapi");
      const immediateKey = [
        visible ? "1" : "0",
        state.meetingId ?? "",
        state.sessionId ?? "",
        state.mode,
        state.status,
        state.pendingTransport ? "1" : "0",
        state.gains.mic.muted ? "1" : "0",
        state.gains.mic.value,
        state.gains.system.muted ? "1" : "0",
        state.gains.system.value,
        state.source?.hasSystemAudio ? "1" : "0",
        state.source?.label ?? "",
      ].join("|");

      if (immediateKey !== lastImmediateKey) {
        lastImmediateKey = immediateKey;
        clearTimeout(throttleTimer);
        throttleTimer = undefined;
        const justActivated = visible && !wasVisible;
        wasVisible = visible;
        if (justActivated) {
          void flushDrafts().finally(() => pushHud());
        } else {
          pushHud();
        }
        return;
      }

      if (visible && !throttleTimer) {
        throttleTimer = setTimeout(() => {
          throttleTimer = undefined;
          pushHud();
        }, 100);
      }
    });

    const listeners = [
      listen<HudAction>("hud:action", ({ payload }) => {
        if (disposed) return;
        if (payload.type === "toggle_pause") void recorderService.togglePause();
        else if (payload.type === "stop") void recorderService.stop();
        else if (payload.type === "set_gain") {
          recorderService.setGain(payload.channel, {
            ...(typeof payload.muted === "boolean" ? { muted: payload.muted } : {}),
            ...(typeof payload.value === "number" && Number.isFinite(payload.value)
              ? { value: payload.value }
              : {}),
          });
        }
      }),
      listen<Meeting>("meeting:updated", ({ payload }) => {
        if (disposed) return;
        const cur = useMeetingStore.getState().selected;
        if (!cur || cur.card.id !== payload.card.id || payload.card.updatedAt < cur.card.updatedAt) return;
        useMeetingStore.getState().applyChange({ field: "notes_markdown", value: payload.notesMarkdown }, payload);
      }),
    ];

    return () => {
      disposed = true;
      clearTimeout(throttleTimer);
      unsubRecorder();
      for (const listener of listeners) {
        void listener.then((unlisten) => unlisten(), () => {});
      }
    };
  }, []);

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

  const updaterBusy = locked || exporting;
  const updaterSupported = isUpdaterSupported();
  const updaterLabel = formatUpdaterStatus(updaterStatus, availableVersion, updaterProgress, t.updater);
  const showUpdateBanner = updaterSupported
    && Boolean(availableVersion)
    && (updaterStatus === "available" || updaterStatus === "downloading" || updaterStatus === "installing")
    && (updaterStatus !== "available" || dismissedVersion !== availableVersion);

  const showNotices = showUpdateBanner || Boolean(startupError) || recovery.some((entry) => entry.status !== "discarded_empty" &&
    !dismissed.includes(entry.sessionId + entry.status));
  const notices = showNotices ? (
    <div className="recovery-notices no-print">
      {showUpdateBanner && (
        <div className="workspace-hint recorder-warning updater-banner" role="status">
          <div className="updater-banner-main">
            <Download size={15} aria-hidden="true" />
            <span>{updaterLabel}</span>
            {updaterStatus === "downloading" && (
              <progress className="updater-progress" max={100} value={updaterProgress ?? undefined} />
            )}
            {updaterErrorKey && <span className="error-text">{t.updater[updaterErrorKey]}</span>}
          </div>
          {updaterStatus === "available" && (
            <div className="updater-banner-actions">
              <button
                type="button"
                className="tool-button"
                disabled={updaterBusy}
                title={updaterBusy ? t.updater.busyRecording : undefined}
                onClick={() => void installUpdate({ busy: exporting })}
              >
                {t.updater.install}
              </button>
              <button
                type="button"
                className="icon-button"
                aria-label={t.common.dismiss}
                onClick={dismissUpdate}
              >
                <X size={15} aria-hidden="true" />
              </button>
            </div>
          )}
        </div>
      )}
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
    </div>
  ) : null;

  const aiOpen = selected
    ? (aiToggle?.id === selected.card.id ? aiToggle.open : Boolean(selected.aiSummary || selected.actionItems.length > 0))
    : false;
  const inspectorCount = selected ? selected.transcriptSegments.length : 0;

  function scrollToAi() {
    requestAnimationFrame(() => {
      aiSectionRef.current?.scrollIntoView({ behavior: "smooth", block: "start" });
    });
  }

  function handleAiToolbarClick() {
    if (!selected) return;
    if (!aiOpen) {
      setAiToggle({ id: selected.card.id, open: true });
      scrollToAi();
      return;
    }
    const scroller = pageScrollRef.current;
    const section = aiSectionRef.current;
    if (scroller && section) {
      const pr = scroller.getBoundingClientRect();
      const sr = section.getBoundingClientRect();
      const visibleInViewport = pr.bottom > sr.top + 48 && pr.top < sr.bottom - 48;
      if (!visibleInViewport) {
        scrollToAi();
        return;
      }
    }
    setAiToggle({ id: selected.card.id, open: false });
  }

  return (
    <div className="app-shell" data-sidebar-collapsed={!sidebarOpen ? "true" : "false"}>
      <Sidebar locked={locked || exporting} onSelect={(id) => void openMeeting(id)}
        onCreate={() => void openCreate()} onDelete={(meeting) => void confirmDelete(meeting)}
        onSettings={() => { if (!exporting) setSettingsOpen(true); }}
        onCollapse={() => setSidebarOpen(false)} />
      <main className="workspace">
        {selected ? (
          <article className="meeting-workspace" key={selected.card.id}>
            <header className="page-topbar">
              <div className="topbar-left no-print">
                {!sidebarOpen && (
                  <button type="button" className="icon-button" aria-label={t.sidebar.expandSidebar}
                    title={t.sidebar.expandSidebar} onClick={() => setSidebarOpen(true)}>
                    <PanelLeftOpen size={17} aria-hidden="true" />
                  </button>
                )}
                <span className="topbar-breadcrumb">
                  <FileText size={14} aria-hidden="true" />
                  <span className="topbar-title">{selected.card.title}</span>
                </span>
              </div>
              <div className="topbar-actions">
                <div className="no-print"><DriveControls meeting={selected.card} locked={locked} /></div>
                <button type="button" className="ghost-button no-print" aria-pressed={aiOpen}
                  onClick={handleAiToolbarClick}>
                  <Sparkles size={15} aria-hidden="true" />
                  <span>{t.workspace.toggleAi}</span>
                  {selected.actionItems.length > 0 && <span className="toolbar-count">{selected.actionItems.length}</span>}
                </button>
                <button type="button" className="ghost-button no-print" aria-pressed={inspectorOpen}
                  onClick={() => setInspectorOpen((value) => !value)}>
                  <PanelRight size={15} aria-hidden="true" />
                  <span>{t.workspace.toggleInspector}</span>
                  {inspectorCount > 0 && <span className="toolbar-count">{inspectorCount}</span>}
                </button>
                <ExportControls meeting={selected} locked={locked} onPending={setExporting} />
              </div>
            </header>
            {notices}
            <div className="workspace-body no-print" data-inspector-open={inspectorOpen ? "true" : "false"}>
              <div ref={pageScrollRef} className="page-scroll">
                <div className="page-document">
                  <NoteEditor meeting={selected} defaultMode="visual" mediaSlot={
                    <>
                      {((selected.recordings.length === 0 && !selected.media) || locked || addingRecording) && (
                        <RecorderBar
                          meeting={selected}
                          onClose={(selected.recordings.length > 0 || Boolean(selected.media)) && !locked
                            ? () => setAddingRecording(false)
                            : undefined}
                        />
                      )}
                      <VideoPreview />
                      <MediaPlayer
                        meeting={selected}
                        locked={locked}
                        onAddRecording={() => setAddingRecording(true)}
                      />
                    </>
                  } />
                  {aiOpen && (
                    <div ref={aiSectionRef} className="ai-section-anchor">
                      <AiMinutesPanel meeting={selected} locked={locked}
                        onClose={() => setAiToggle({ id: selected.card.id, open: false })} />
                    </div>
                  )}
                </div>
              </div>
              {inspectorOpen && (
                <aside className="inspector-drawer">
                  <TranscriptPanel meeting={selected} tab={inspectorTab} onTabChange={setInspectorTab}
                    onClose={() => setInspectorOpen(false)} />
                </aside>
              )}
            </div>
          </article>
        ) : (
          <>
            {!sidebarOpen && (
              <header className="page-topbar no-print">
                <div className="topbar-left">
                  <button type="button" className="icon-button" aria-label={t.sidebar.expandSidebar}
                    title={t.sidebar.expandSidebar} onClick={() => setSidebarOpen(true)}>
                    <PanelLeftOpen size={17} aria-hidden="true" />
                  </button>
                </div>
              </header>
            )}
            {notices}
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
                  <span className="empty-icon"><FileText size={30} strokeWidth={1.5} aria-hidden="true" /></span>
                  <h1>{t.workspace.emptyTitle}</h1>
                  <p>{t.workspace.emptyBody}</p>
                  <button className="primary-button no-print" type="button" disabled={!settings} onClick={() => void openCreate()}>
                    <Plus size={17} aria-hidden="true" />{t.sidebar.newMeeting}
                  </button>
                </>
              )}
            </div>
          </>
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
      {settingsOpen && <SettingsModal busy={updaterBusy} onClose={() => setSettingsOpen(false)} />}
    </div>
  );
}
