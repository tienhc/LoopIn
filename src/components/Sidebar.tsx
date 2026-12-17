import { useRef, useState } from "react";
import type { KeyboardEvent } from "react";
import { AudioLines, FileText, HardDrive, Moon, PanelLeftClose, Plus, Search, Settings, Sun, Trash2, X } from "lucide-react";
import { useTranslation } from "../i18n";
import { formatIpcError, normalizeIpcError, tauriApi } from "../services/tauriApi";
import { useMeetingStore } from "../store/useMeetingStore";
import { useSettingsStore } from "../store/useSettingsStore";
import { useStorageStore } from "../store/useStorageStore";
import type { MeetingCard } from "../types/meeting";
import { formatDuration } from "../lib/format";
import { LanguageSwitcher } from "./LanguageSwitcher";
import { GoogleAuthButton } from "./GoogleAuthButton";
import { DriveBadge } from "./DriveControls";

interface Props {
  locked: boolean;
  onSelect: (id: string) => void;
  onCreate: () => void;
  onDelete: (meeting: MeetingCard) => void;
  onSettings: () => void;
  onCollapse: () => void;
}

export function Sidebar({ locked, onSelect, onCreate, onDelete, onSettings, onCollapse }: Props) {
  const { t, language } = useTranslation();
  const library = useMeetingStore();
  const settings = useSettingsStore();
  const storageInfo = useStorageStore((state) => state.info);
  const [draft, setDraft] = useState("");
  const [storageError, setStorageError] = useState<string | null>(null);
  const composing = useRef(false);
  const searchInput = useRef<HTMLInputElement>(null);
  const theme = settings.settings?.theme ?? "light";
  const nextTheme = theme === "dark" ? "light" : "dark";
  const date = new Intl.DateTimeFormat(language, { dateStyle: "medium" });

  function clearSearch() {
    setDraft("");
    library.setQuery("");
    searchInput.current?.focus();
  }

  function searchKey(event: KeyboardEvent<HTMLInputElement>) {
    if (composing.current || event.nativeEvent.isComposing || event.nativeEvent.keyCode === 229) return;
    if (event.key === "Escape" && draft) {
      event.preventDefault();
      clearSearch();
    }
  }

  return (
    <aside className="sidebar no-print" aria-label={t.sidebar.library}>
      <div className="sidebar-top">
        <div className="sidebar-brand-row">
          <div className="brand">
            <span className="brand-mark"><AudioLines size={15} aria-hidden="true" /></span>
            <span>{t.common.appName}</span>
          </div>
          <button type="button" className="icon-button" aria-label={t.sidebar.collapseSidebar}
            title={t.sidebar.collapseSidebar} onClick={onCollapse}>
            <PanelLeftClose size={16} aria-hidden="true" />
          </button>
        </div>
        <div className="search-box">
          <Search size={14} aria-hidden="true" />
          <input ref={searchInput} type="text" enterKeyHint="search"
            aria-label={t.sidebar.searchLabel} placeholder={t.sidebar.search} value={draft}
            onKeyDown={searchKey}
            onCompositionStart={() => { composing.current = true; }}
            onCompositionEnd={(event) => {
              composing.current = false;
              setDraft(event.currentTarget.value);
              library.setQuery(event.currentTarget.value);
            }}
            onChange={(event) => {
              const value = event.currentTarget.value;
              setDraft(value);
              if (!composing.current && !(event.nativeEvent as InputEvent).isComposing) library.setQuery(value);
            }} />
          {draft && <button type="button" className="icon-button" aria-label={t.sidebar.clearSearch}
            onClick={() => { if (!composing.current) clearSearch(); }}>
            <X size={13} aria-hidden="true" />
          </button>}
        </div>
        <button type="button" className="sidebar-new-button" disabled={locked || !settings.settings} onClick={onCreate}>
          <Plus size={15} aria-hidden="true" /><span>{t.sidebar.newMeeting}</span>
        </button>
      </div>
      <section className="library" aria-labelledby="library-title" aria-busy={library.listPending}>
        <h2 id="library-title" className="library-title">{t.sidebar.meetings}</h2>
        {library.items.length > 0 && (
          <ul className="meeting-list">
            {library.items.map(({ meeting, field }) => (
              <li key={meeting.id} className="meeting-row" data-selected={meeting.id === library.selectedId}>
                <button type="button" className="meeting-select" disabled={locked && meeting.id !== library.selectedId}
                  onClick={() => onSelect(meeting.id)}
                  aria-current={meeting.id === library.selectedId ? "true" : undefined}>
                  <span className="meeting-title-row">
                    <FileText size={14} aria-hidden="true" className="meeting-row-icon" />
                    <span className="meeting-title">{meeting.title}</span>
                  </span>
                  <span className="meeting-meta">
                    <span>{date.format(meeting.createdAt)}</span>
                    {meeting.durationMs > 0 && <span>· {formatDuration(meeting.durationMs, language)}</span>}
                    <DriveBadge meeting={meeting} compact />
                    {field && <span className="search-field-pill">{t.searchFields[field]}</span>}
                  </span>
                </button>
                <button className="icon-button delete-meeting" type="button" disabled={locked} aria-label={t.sidebar.deleteLabel}
                  title={t.sidebar.deleteLabel} onClick={() => onDelete(meeting)}>
                  <Trash2 size={14} aria-hidden="true" />
                </button>
              </li>
            ))}
          </ul>
        )}
        {library.listPending && <p className="library-message" role="status">{t.common.loading}</p>}
        {library.listError && (
          <div className="grid gap-2">
            <p role="alert" className="error-text">{formatIpcError(library.listError, t, language)}</p>
            <button type="button" className="secondary-button" onClick={() => void library.refresh()}>{t.common.retry}</button>
          </div>
        )}
        {!library.listPending && !library.listError && library.items.length === 0 && (
          <p className="library-message">{library.query ? t.sidebar.noResults : t.sidebar.empty}</p>
        )}
        {(library.listCursor || library.searchCursor) && (
          <button type="button" className="secondary-button mt-2 w-full" disabled={library.listPending}
            onClick={() => void library.loadMore()}>{t.sidebar.more}</button>
        )}
      </section>
      <footer className="sidebar-footer">
        <GoogleAuthButton locked={locked} />
        {settings.error && (
          <div className="grid gap-2">
            <p className="error-text" role="alert">{formatIpcError(settings.error, t, language)}</p>
            {!settings.settings && <button type="button" className="secondary-button"
              onClick={() => void settings.load()}>{t.common.retry}</button>}
          </div>
        )}
        <div className="sidebar-footer-controls">
          <LanguageSwitcher />
          <div className="sidebar-footer-actions">
            <button type="button" className="icon-button" aria-label={t.settings.title} title={t.settings.title}
              disabled={!settings.settings} onClick={onSettings}><Settings size={15} aria-hidden="true" /></button>
            <button type="button" className="icon-button"
              aria-label={theme === "dark" ? t.settings.enableLight : t.settings.enableDark}
              title={theme === "dark" ? t.settings.enableLight : t.settings.enableDark}
              disabled={settings.pending || !settings.settings}
              onClick={() => void settings.save({ key: "theme", value: nextTheme })}>
              {theme === "dark" ? <Sun size={15} aria-hidden="true" /> : <Moon size={15} aria-hidden="true" />}
            </button>
          </div>
        </div>
        {storageError && <p className="error-text" role="alert">{storageError}</p>}
        <button type="button" className="device-label device-label-button"
          title={storageInfo ? `${t.sidebar.openStorage} (${storageInfo.dataDir})` : t.sidebar.openStorage}
          onClick={async () => {
            setStorageError(null);
            try {
              await tauriApi.openLocalStorage({ meetingId: null });
            } catch (error) {
              setStorageError(formatIpcError(normalizeIpcError(error), t, language));
            }
          }}>
          <HardDrive size={12} aria-hidden="true" />
          <span className="device-label-text">{t.sidebar.offline}</span>
        </button>
      </footer>
    </aside>
  );
}
