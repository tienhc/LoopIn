import { useRef, useState } from "react";
import type { KeyboardEvent } from "react";
import { CalendarDays, Clock3, HardDrive, Moon, Plus, Search, Settings, Sun, Trash2, X } from "lucide-react";
import { useTranslation } from "../i18n";
import { formatIpcError } from "../services/tauriApi";
import { useMeetingStore } from "../store/useMeetingStore";
import { useSettingsStore } from "../store/useSettingsStore";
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
}

export function Sidebar({ locked, onSelect, onCreate, onDelete, onSettings }: Props) {
  const { t, language } = useTranslation();
  const library = useMeetingStore();
  const settings = useSettingsStore();
  const [draft, setDraft] = useState("");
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
      <div className="grid gap-4 px-5 pt-5">
        <button type="button" className="primary-button w-full" disabled={locked || !settings.settings} onClick={onCreate}>
          <Plus size={18} aria-hidden="true" />{t.sidebar.newMeeting}
        </button>
        <div className="search-box">
          <Search size={17} aria-hidden="true" />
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
            <X size={15} aria-hidden="true" />
          </button>}
        </div>
      </div>
      <section className="library" aria-labelledby="library-title" aria-busy={library.listPending}>
        <h2 id="library-title" className="library-title">{t.sidebar.meetings}</h2>
        {library.items.length > 0 && (
          <ul className="grid gap-2">
            {library.items.map(({ meeting, field }) => (
              <li key={meeting.id} className="meeting-row" data-selected={meeting.id === library.selectedId}>
                <button type="button" className="meeting-select" disabled={locked && meeting.id !== library.selectedId}
                  onClick={() => onSelect(meeting.id)}
                  aria-current={meeting.id === library.selectedId ? "true" : undefined}>
                  <span className="meeting-title">{meeting.title}</span>
                  <span className="meeting-meta">
                    <span><CalendarDays size={13} aria-hidden="true" />{date.format(meeting.createdAt)}</span>
                    <span><Clock3 size={13} aria-hidden="true" />{formatDuration(meeting.durationMs, language)}</span>
                  </span>
                  <span className="meeting-meta">
                    <DriveBadge meeting={meeting} />
                    {field && <span>{t.searchFields[field]}</span>}
                  </span>
                </button>
                <button className="icon-button delete-meeting" type="button" disabled={locked} aria-label={t.sidebar.deleteLabel}
                  title={t.sidebar.deleteLabel} onClick={() => onDelete(meeting)}>
                  <Trash2 size={16} aria-hidden="true" />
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
          <button type="button" className="secondary-button mt-3 w-full" disabled={library.listPending}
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
        <div className="flex items-center justify-between gap-3">
          <LanguageSwitcher />
          <button type="button" className="icon-button" aria-label={t.settings.title} title={t.settings.title}
            disabled={!settings.settings} onClick={onSettings}><Settings size={17} aria-hidden="true" /></button>
          <button type="button" className="icon-button theme-button"
            aria-label={theme === "dark" ? t.settings.enableLight : t.settings.enableDark}
            title={theme === "dark" ? t.settings.enableLight : t.settings.enableDark}
            disabled={settings.pending || !settings.settings}
            onClick={() => void settings.save({ key: "theme", value: nextTheme })}>
            {theme === "dark" ? <Sun size={17} aria-hidden="true" /> : <Moon size={17} aria-hidden="true" />}
          </button>
        </div>
        <span className="device-label"><HardDrive size={14} aria-hidden="true" />{t.sidebar.offline}</span>
      </footer>
    </aside>
  );
}
