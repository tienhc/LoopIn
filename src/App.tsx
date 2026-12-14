import { useEffect, useState } from "react";
import { AudioLines, CalendarDays, Clock3, FileText, HardDrive, Plus } from "lucide-react";
import { MeetingDialog } from "./components/MeetingDialog";
import { Sidebar } from "./components/Sidebar";
import { useTranslation } from "./i18n";
import { formatDuration } from "./lib/format";
import { formatIpcError } from "./services/tauriApi";
import { useMeetingStore } from "./store/useMeetingStore";
import { useSettingsStore } from "./store/useSettingsStore";
import type { Id, MeetingCard } from "./types/meeting";

type Dialog = { kind: "create"; id: Id } | { kind: "delete"; meeting: MeetingCard };

export function App() {
  const { t, language } = useTranslation();
  const { settings, load } = useSettingsStore();
  const { refresh, selected, selectedId, selectionError, select, createMeeting, deleteMeeting } = useMeetingStore();
  const [dialog, setDialog] = useState<Dialog | null>(null);

  useEffect(() => { void load(); }, [load]);
  useEffect(() => { void refresh(); }, [refresh]);
  useEffect(() => {
    document.documentElement.lang = language;
    document.documentElement.classList.toggle("dark", settings?.theme === "dark");
    document.title = t.common.appName;
  }, [language, settings?.theme, t.common.appName]);

  function openCreate() {
    setDialog({ kind: "create", id: crypto.randomUUID() });
  }

  return (
    <div className="app-shell">
      <header className="app-header no-print">
        <div className="brand"><span className="brand-mark"><AudioLines size={20} aria-hidden="true" /></span>{t.common.appName}</div>
        <div className="header-location"><FileText size={16} aria-hidden="true" />{t.workspace.selectedTitle}</div>
      </header>
      <Sidebar onCreate={openCreate} onDelete={(meeting) => setDialog({ kind: "delete", meeting })} />
      <main className="workspace">
        {selected ? (
          <article className="workspace-content">
            <header className="workspace-heading">
              <span className="workspace-icon"><FileText size={25} aria-hidden="true" /></span>
              <h1>{selected.card.title}</h1>
              {selected.card.tags.length > 0 && (
                <ul className="flex flex-wrap gap-2">
                  {selected.card.tags.map((tag) => <li className="tag" key={tag}>{tag}</li>)}
                </ul>
              )}
            </header>
            <section className="overview" aria-labelledby="overview-title">
              <h2 id="overview-title">{t.workspace.overview}</h2>
              <dl className="overview-grid">
                <div><dt><CalendarDays size={17} aria-hidden="true" />{t.workspace.created}</dt>
                  <dd>{new Intl.DateTimeFormat(language, { dateStyle: "long" }).format(selected.card.createdAt)}</dd></div>
                <div><dt><Clock3 size={17} aria-hidden="true" />{t.workspace.duration}</dt>
                  <dd>{formatDuration(selected.card.durationMs, language)}</dd></div>
                <div><dt><HardDrive size={17} aria-hidden="true" />{t.workspace.status}</dt>
                  <dd>{t.driveSync[selected.card.syncStatus]}</dd></div>
              </dl>
            </section>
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
                <button className="primary-button no-print" type="button" disabled={!settings} onClick={openCreate}>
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
    </div>
  );
}
