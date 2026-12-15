import { useState } from "react";
import { Check, Pencil, Plus, Trash2 } from "lucide-react";
import { languages, useTranslation } from "../i18n";
import { phase5 } from "../i18n/phase5";
import { flushDrafts, useComposition } from "../lib/useDraft";
import { formatIpcError, normalizeIpcError, tauriApi } from "../services/tauriApi";
import { useMeetingStore } from "../store/useMeetingStore";
import { useSettingsStore } from "../store/useSettingsStore";
import type { ActionItem, IpcError, Meeting, SummaryLanguage, WhisperLanguage } from "../types/meeting";

export function AiMinutesPanel({ meeting, locked }: { meeting: Meeting; locked: boolean }) {
  const { t, language } = useTranslation();
  const copy = phase5[language];
  const settings = useSettingsStore((state) => state.settings);
  const [whisperLanguage, setWhisperLanguage] = useState<WhisperLanguage | null>(null);
  const [summaryLanguage, setSummaryLanguage] = useState<SummaryLanguage | null>(null);
  const [pending, setPending] = useState<"whisper" | "summary" | "action" | null>(null);
  const [error, setError] = useState<IpcError | null>(null);
  const [audioLimit, setAudioLimit] = useState(false);
  const [editing, setEditing] = useState<ActionItem | null>(null);
  const id = meeting.card.id;
  const whisper = whisperLanguage ?? settings?.whisperLanguage ?? "auto";
  const summary = summaryLanguage ?? settings?.summaryLanguage ?? "match_ui";

  async function run(kind: NonNullable<typeof pending>, operation: () => Promise<unknown>) {
    if (pending) return false;
    setPending(kind);
    setError(null);
    setAudioLimit(false);
    try {
      if (!await flushDrafts()) return false;
      await operation();
      const library = useMeetingStore.getState();
      await Promise.all([library.reloadSelected(), library.refresh()]);
      return true;
    } catch (failure) {
      const error = normalizeIpcError(failure);
      setError(error);
      setAudioLimit(kind === "whisper" && error.messageKey === "limit_exceeded");
      return false;
    } finally {
      setPending(null);
    }
  }

  function startAction() {
    const sortOrder = Math.min((meeting.actionItems.at(-1)?.sortOrder ?? -1) + 1, 0xffffffff);
    setEditing({ id: crypto.randomUUID(), meetingId: id, text: "", assignee: null, dueDate: null, completed: false, sortOrder });
  }

  return <section className="phase-panel" aria-labelledby="minutes-heading">
    <h2 id="minutes-heading">{t.aiSummary.title}</h2>
    <div className="phase-grid">
      <div className="phase-actions">
        <label>{t.settings.whisperLanguage}<select value={whisper} disabled={!!pending}
          onChange={(event) => setWhisperLanguage(event.currentTarget.value as WhisperLanguage)}>
          <option value="auto">{t.settings.auto}</option>
          {languages.map((lang) => <option key={lang} value={lang}>{t.languageNames[lang]}</option>)}
        </select></label>
        <button type="button" className="secondary-button" disabled={!settings || !meeting.media?.playbackPath || locked || !!pending}
          onClick={() => settings && void run("whisper", () => tauriApi.transcribe({ meetingId: id, provider: settings.whisperProvider, language: whisper }))}>
          {pending === "whisper" ? copy.transcribing : copy.transcribe}
        </button>
      </div>
      <div className="phase-actions">
        <label>{t.settings.summaryLanguage}<select value={summary} disabled={!!pending}
          onChange={(event) => setSummaryLanguage(event.currentTarget.value as SummaryLanguage)}>
          <option value="match_ui">{t.settings.matchUi}</option>
          {languages.map((lang) => <option key={lang} value={lang}>{t.languageNames[lang]}</option>)}
        </select></label>
        <button type="button" className="secondary-button" disabled={!settings || locked || !!pending}
          onClick={() => settings && void run("summary", () => tauriApi.generateSummary({ meetingId: id, provider: settings.aiProvider, language: summary }))}>
          {pending === "summary" ? t.aiSummary.generating : t.aiSummary.generate}
        </button>
      </div>
    </div>
    {error && <p role="alert" className="error-text">{audioLimit && error.details?.kind === "limit"
      ? copy.audioLimit.replace("{max}", new Intl.NumberFormat(language).format(error.details.max))
      : formatIpcError(error, t, language)}</p>}
    {meeting.aiSummary && <>
      <h3>{t.aiSummary.executiveSummary}</h3>
      <p className="generated-copy" lang={meeting.aiSummary.language}>{meeting.aiSummary.executiveSummary}</p>
      {meeting.aiSummary.keyDecisions.length > 0 && <>
        <h3>{t.aiSummary.keyDecisions}</h3>
        <ul className="decision-list" lang={meeting.aiSummary.language}>{meeting.aiSummary.keyDecisions.map((decision, index) =>
          <li key={index}>{decision}</li>)}</ul>
      </>}
    </>}
    <div className="phase-heading">
      <h3>{t.aiSummary.actionItems}</h3>
      <button type="button" className="tool-button" disabled={!!pending || editing !== null}
        onClick={startAction}><Plus size={16} aria-hidden="true" />{copy.addAction}</button>
    </div>
    <ul className="action-list">{meeting.actionItems.map((item) => <li key={item.id}>
      <label className="action-check">
        <input type="checkbox" checked={item.completed} disabled={!!pending || editing?.id === item.id}
          onChange={(event) => {
            const completed = event.currentTarget.checked;
            void run("action", () => tauriApi.upsert_action_item({ ...item, completed }));
          }} /><span>{item.text}</span>
      </label>
      {item.assignee && <small>{t.aiSummary.assignee} · {item.assignee}</small>}
      {item.dueDate && <small>{t.aiSummary.dueDate} · <time dateTime={item.dueDate}>{item.dueDate}</time></small>}
      <div className="phase-actions">
        <button type="button" className="icon-button" aria-label={copy.editAction} disabled={!!pending || editing !== null}
          onClick={() => setEditing(item)}><Pencil size={15} aria-hidden="true" /></button>
        <button type="button" className="icon-button" aria-label={copy.deleteAction} disabled={!!pending || editing?.id === item.id}
          onClick={() => void run("action", () => tauriApi.delete_action_item({ meetingId: id, id: item.id }))}><Trash2 size={15} aria-hidden="true" /></button>
      </div>
    </li>)}</ul>
    {editing && <ActionEditor key={editing.id} item={editing} pending={!!pending} onCancel={() => setEditing(null)}
      onSave={async (item) => { if (await run("action", () => tauriApi.upsert_action_item(item))) setEditing(null); }} />}
  </section>;
}

function ActionEditor({ item, pending, onSave, onCancel }: {
  item: ActionItem; pending: boolean; onSave: (item: ActionItem) => Promise<void>; onCancel: () => void;
}) {
  const { t, language } = useTranslation();
  const copy = phase5[language];
  const [text, setText] = useState(item.text);
  const [assignee, setAssignee] = useState(item.assignee ?? "");
  const [date, setDate] = useState(item.dueDate ?? "");
  const textIme = useComposition<HTMLInputElement>();
  const assigneeIme = useComposition<HTMLInputElement>();
  const dateIme = useComposition<HTMLInputElement>();
  const composing = () => textIme.composing.current || assigneeIme.composing.current || dateIme.composing.current;
  function submit() {
    if (pending || composing() || !text.trim()) return;
    void onSave({ ...item, text: text.trim(), assignee: assignee.trim() || null, dueDate: date || null });
  }
  function onKeyDown(event: React.KeyboardEvent<HTMLInputElement>) {
    if (composing() || event.nativeEvent.isComposing || event.nativeEvent.keyCode === 229) return;
    if (event.key === "Enter") { event.preventDefault(); submit(); }
    if (event.key === "Escape" && !pending) { event.preventDefault(); onCancel(); }
  }
  return <fieldset className="phase-grid">
    <label>{copy.actionText}<input value={text} maxLength={4096} onChange={(event) => setText(event.currentTarget.value)}
      onCompositionStart={textIme.onCompositionStart} onCompositionEnd={textIme.onCompositionEnd} onKeyDown={onKeyDown} /></label>
    <label>{t.aiSummary.assignee}<input value={assignee} maxLength={256} onChange={(event) => setAssignee(event.currentTarget.value)}
      onCompositionStart={assigneeIme.onCompositionStart} onCompositionEnd={assigneeIme.onCompositionEnd} onKeyDown={onKeyDown} /></label>
    <label>{t.aiSummary.dueDate}<input type="date" value={date} onChange={(event) => setDate(event.currentTarget.value)}
      onCompositionStart={dateIme.onCompositionStart} onCompositionEnd={dateIme.onCompositionEnd} onKeyDown={onKeyDown} /></label>
    <div className="phase-actions">
      <button type="button" className="primary-button" disabled={pending || !text.trim()} onClick={submit}>
        <Check size={16} aria-hidden="true" />{t.common.save}
      </button>
      <button type="button" className="tool-button" disabled={pending} onClick={onCancel}>{t.common.cancel}</button>
    </div>
  </fieldset>;
}
