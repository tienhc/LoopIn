import { useEffect, useMemo, useRef, useState } from "react";
import { isTauri } from "@tauri-apps/api/core";
import { listen } from "@tauri-apps/api/event";
import { Check, LogIn, Pencil, Plus, Sparkles, Trash2, X } from "lucide-react";
import { languages, useTranslation } from "../i18n";
import { phase5 } from "../i18n/phase5";
import { flushDrafts, useComposition } from "../lib/useDraft";
import { formatIpcError, normalizeIpcError, tauriApi } from "../services/tauriApi";
import { useAuthStore } from "../store/useAuthStore";
import { useMeetingStore } from "../store/useMeetingStore";
import { usePlaybackStore } from "../store/usePlaybackStore";
import { useSettingsStore } from "../store/useSettingsStore";
import type { ActionItem, IpcError, Meeting, SummaryLanguage, WhisperLanguage } from "../types/meeting";

export function AiMinutesPanel({ meeting, locked, onClose }: { meeting: Meeting; locked: boolean; onClose?: () => void }) {
  const { t, language } = useTranslation();
  const copy = phase5[language];
  const settings = useSettingsStore((state) => state.settings);
  const auth = useAuthStore((state) => state.auth);
  const authPending = useAuthStore((state) => state.pending);
  const authLogin = useAuthStore((state) => state.login);
  const [whisperLanguage, setWhisperLanguage] = useState<WhisperLanguage | null>(null);
  const [summaryLanguage, setSummaryLanguage] = useState<SummaryLanguage | null>(null);
  const [targetChoice, setTargetChoice] = useState<string>("auto");
  const [pending, setPending] = useState<"whisper" | "summary" | "action" | null>(null);
  const [chunkProgress, setChunkProgress] = useState<{ completed: number; total: number } | null>(null);
  const [error, setError] = useState<IpcError | null>(null);
  const [audioLimit, setAudioLimit] = useState(false);
  const [editing, setEditing] = useState<ActionItem | null>(null);
  const id = meeting.card.id;
  const whisper = whisperLanguage ?? settings?.whisperLanguage ?? "auto";
  const summary = summaryLanguage ?? settings?.summaryLanguage ?? "match_ui";

  const playableClips = useMemo(
    () => meeting.recordings.filter((clip) => Boolean(clip.media.playbackPath)),
    [meeting.recordings],
  );
  const transcribedIds = useMemo(() => {
    const set = new Set<string>();
    for (const segment of meeting.transcriptSegments) {
      if (segment.source === "whisper" && segment.recordingId) {
        set.add(segment.recordingId);
      }
    }
    return set;
  }, [meeting.transcriptSegments]);
  const untranscribedClips = useMemo(
    () => playableClips.filter((clip) => !transcribedIds.has(clip.id)),
    [playableClips, transcribedIds],
  );
  const clipIndexMap = useMemo(
    () => new Map(meeting.recordings.map((clip, idx) => [clip.id, idx])),
    [meeting.recordings],
  );

  useEffect(() => {
    if (
      targetChoice !== "auto"
      && targetChoice !== "all"
      && !playableClips.some((clip) => clip.id === targetChoice)
    ) {
      setTargetChoice("auto");
    }
  }, [playableClips, targetChoice]);

  useEffect(() => {
    setChunkProgress(null);
    if (!isTauri()) return;
    let active = true;
    const unlisten = listen<{ meetingId: string; completed: number; total: number }>("transcribe:progress", (event) => {
      if (active && event.payload.meetingId === id) {
        setChunkProgress({ completed: event.payload.completed, total: event.payload.total });
      }
    });
    return () => {
      active = false;
      void unlisten.then((fn) => fn(), () => {});
    };
  }, [id]);

  const prevGeminiReady = useRef(Boolean(auth?.status === "signed_in" && auth.geminiReady));
  useEffect(() => {
    const isGeminiReady = Boolean(auth?.status === "signed_in" && auth.geminiReady);
    if (
      !prevGeminiReady.current
      && isGeminiReady
      && (error?.messageKey === "auth_required" || error?.messageKey === "reauth_required")
    ) {
      setError(null);
    }
    prevGeminiReady.current = isGeminiReady;
  }, [auth, error?.messageKey]);

  async function run(kind: NonNullable<typeof pending>, operation: () => Promise<unknown>) {
    if (pending) return false;
    setPending(kind);
    if (kind === "whisper") setChunkProgress(null);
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
      if (kind === "whisper") setChunkProgress(null);
    }
  }

  function buildTranscribePayload() {
    if (!settings) return null;
    if (targetChoice === "all") {
      return { meetingId: id, provider: settings.whisperProvider, language: whisper, retranscribeAll: true };
    }
    if (targetChoice !== "auto" && playableClips.some((clip) => clip.id === targetChoice)) {
      return { meetingId: id, provider: settings.whisperProvider, language: whisper, recordingId: targetChoice };
    }
    return { meetingId: id, provider: settings.whisperProvider, language: whisper };
  }

  function startAction() {
    const sortOrder = Math.min((meeting.actionItems.at(-1)?.sortOrder ?? -1) + 1, 0xffffffff);
    setEditing({ id: crypto.randomUUID(), meetingId: id, text: "", assignee: null, dueDate: null, completed: false, sortOrder });
  }

  const canTranscribe = playableClips.length > 0 || Boolean(meeting.media?.playbackPath);
  const showUntranscribedNotice = transcribedIds.size > 0 && untranscribedClips.length > 0;
  const recordingSummaries = meeting.aiSummary?.recordingSummaries ?? [];

  return <section className="ai-section" aria-labelledby="minutes-heading">
    <div className="ai-section-header">
      <div className="ai-section-title">
        <Sparkles size={15} aria-hidden="true" />
        <h2 id="minutes-heading">{t.aiSummary.title}</h2>
      </div>
      {onClose && (
        <button type="button" className="icon-button" aria-label={t.common.dismiss} onClick={onClose}>
          <X size={15} aria-hidden="true" />
        </button>
      )}
    </div>
    <div className="ai-toolbar">
      {canTranscribe && (
        <div className="ai-action-group">
          {playableClips.length > 1 && (
            <select aria-label={copy.transcribeTarget} value={targetChoice} disabled={!!pending}
              onChange={(event) => setTargetChoice(event.currentTarget.value)}>
              {untranscribedClips.length > 0 && (
                <option value="auto">
                  {copy.transcribeNew.replace("{count}", String(untranscribedClips.length))}
                </option>
              )}
              <option value="all">
                {copy.transcribeAll.replace("{count}", String(playableClips.length))}
              </option>
              {playableClips.map((clip) => {
                const idx = clipIndexMap.get(clip.id) ?? 0;
                const statusLabel = transcribedIds.has(clip.id) ? t.mediaPlayer.transcribed : t.mediaPlayer.untranscribed;
                return (
                  <option key={clip.id} value={clip.id}>
                    {t.mediaPlayer.recordingNumber.replace("{n}", String(idx + 1))} · {statusLabel}
                  </option>
                );
              })}
            </select>
          )}
          <select aria-label={t.settings.whisperLanguage} value={whisper} disabled={!!pending}
            onChange={(event) => setWhisperLanguage(event.currentTarget.value as WhisperLanguage)}>
            <option value="auto">{t.settings.auto}</option>
            {languages.map((lang) => <option key={lang} value={lang}>{t.languageNames[lang]}</option>)}
          </select>
          <button type="button" className="tool-button" disabled={!settings || locked || !!pending}
            onClick={() => {
              const payload = buildTranscribePayload();
              if (payload) void run("whisper", () => tauriApi.transcribe(payload));
            }}>
            {pending === "whisper"
              ? (chunkProgress && chunkProgress.total > 1
                  ? copy.transcribingChunk
                      .replace("{done}", String(chunkProgress.completed))
                      .replace("{total}", String(chunkProgress.total))
                  : copy.transcribing)
              : (settings?.whisperProvider === "gemini" ? copy.transcribeGemini : copy.transcribe)}
          </button>
        </div>
      )}
      <div className="ai-action-group">
        <select aria-label={t.settings.summaryLanguage} value={summary} disabled={!!pending}
          onChange={(event) => setSummaryLanguage(event.currentTarget.value as SummaryLanguage)}>
          <option value="match_ui">{t.settings.matchUi}</option>
          {languages.map((lang) => <option key={lang} value={lang}>{t.languageNames[lang]}</option>)}
        </select>
        <button type="button" className="tool-button" disabled={!settings || locked || !!pending}
          onClick={() => settings && void run("summary", () => tauriApi.generateSummary({ meetingId: id, provider: settings.aiProvider, language: summary }))}>
          {pending === "summary"
            ? t.aiSummary.generating
            : (meeting.aiSummary ? t.aiSummary.updateSummary : t.aiSummary.generate)}
        </button>
      </div>
    </div>
    {showUntranscribedNotice && (
      <p className="workspace-hint" role="status">
        {copy.untranscribedHint.replace("{count}", String(untranscribedClips.length))}
      </p>
    )}
    {error && (
      <div className="folder-error-row">
        <p role="alert" className="error-text">{audioLimit && error.details?.kind === "limit"
          ? copy.audioLimit.replace("{max}", new Intl.NumberFormat(language).format(error.details.max))
          : (error.messageKey === "reauth_required" && auth?.status === "signed_in"
              ? copy.googleAiNeedsReauth
              : formatIpcError(error, t, language))}</p>
        {(error.messageKey === "auth_required" || error.messageKey === "reauth_required") && (
          <button type="button" className="tool-button" disabled={authPending} onClick={() => void authLogin(language)}>
            <LogIn size={13} aria-hidden="true" />
            <span>{error.messageKey === "reauth_required" ? copy.googleAiReauthAction : copy.signIn}</span>
          </button>
        )}
      </div>
    )}
    {meeting.aiSummary && <div className="ai-summary-content">
      <h3>{t.aiSummary.executiveSummary}</h3>
      <p className="generated-copy" lang={meeting.aiSummary.language}>{meeting.aiSummary.executiveSummary}</p>
      {recordingSummaries.length > 0 && <>
        <h3>{t.aiSummary.recordingSummaries}</h3>
        <ul className="recording-summary-list" lang={meeting.aiSummary.language}>
          {recordingSummaries.map((item) => {
            const idx = clipIndexMap.get(item.recordingId);
            const clipNum = idx !== undefined ? idx + 1 : null;
            return (
              <li key={item.recordingId} className="recording-summary-item">
                {clipNum !== null && (
                  <button
                    type="button"
                    className="timestamp"
                    onClick={() => usePlaybackStore.getState().seekTo(id, 0, item.recordingId)}
                  >
                    {t.mediaPlayer.recordingNumber.replace("{n}", String(clipNum))}
                  </button>
                )}
                <span>{item.summary}</span>
              </li>
            );
          })}
        </ul>
      </>}
      {meeting.aiSummary.keyDecisions.length > 0 && <>
        <h3>{t.aiSummary.keyDecisions}</h3>
        <ul className="decision-list" lang={meeting.aiSummary.language}>{meeting.aiSummary.keyDecisions.map((decision, index) =>
          <li key={index}>{decision}</li>)}</ul>
      </>}
    </div>}
    <div className="ai-actions-header">
      <h3>{t.aiSummary.actionItems}</h3>
      <button type="button" className="ghost-button" disabled={!!pending || editing !== null}
        onClick={startAction}><Plus size={14} aria-hidden="true" />{copy.addAction}</button>
    </div>
    <ul className="action-list">{meeting.actionItems.map((item) => <li key={item.id} className="action-row">
      <label className="action-check">
        <input type="checkbox" checked={item.completed} disabled={!!pending || editing?.id === item.id}
          onChange={(event) => {
            const completed = event.currentTarget.checked;
            void run("action", () => tauriApi.upsert_action_item({ ...item, completed }));
          }} /><span>{item.text}</span>
      </label>
      <div className="action-row-meta">
        {item.assignee && <small>{t.aiSummary.assignee} · {item.assignee}</small>}
        {item.dueDate && <small>{t.aiSummary.dueDate} · <time dateTime={item.dueDate}>{item.dueDate}</time></small>}
        <div className="action-row-buttons">
          <button type="button" className="icon-button" aria-label={copy.editAction} disabled={!!pending || editing !== null}
            onClick={() => setEditing(item)}><Pencil size={13} aria-hidden="true" /></button>
          <button type="button" className="icon-button" aria-label={copy.deleteAction} disabled={!!pending || editing?.id === item.id}
            onClick={() => void run("action", () => tauriApi.delete_action_item({ meetingId: id, id: item.id }))}><Trash2 size={13} aria-hidden="true" /></button>
        </div>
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
