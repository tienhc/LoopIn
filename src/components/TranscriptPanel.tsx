import { useEffect, useMemo, useRef, useState } from "react";
import { LogIn, Trash2, X } from "lucide-react";
import { useTranslation } from "../i18n";
import { phase5 } from "../i18n/phase5";
import { formatDuration } from "../lib/format";
import { useTextDraft } from "../lib/useDraft";
import { formatIpcError, formatLiveSpeechError, normalizeIpcError, tauriApi } from "../services/tauriApi";
import { recorderService, useRecorder } from "../services/recorderService";
import { useAuthStore } from "../store/useAuthStore";
import { useMeetingStore } from "../store/useMeetingStore";
import { usePlaybackStore } from "../store/usePlaybackStore";
import type { Bookmark, IpcError, Meeting } from "../types/meeting";

function BookmarkRow({ bookmark, clipIndex }: { bookmark: Bookmark; clipIndex: number | null }) {
  const { t, language } = useTranslation();
  const [deleting, setDeleting] = useState(false);
  const [deleteError, setDeleteError] = useState<IpcError | null>(null);
  const removed = useRef(false);
  const label = useTextDraft<HTMLInputElement>(bookmark.label ?? "", async (value) => {
    if (removed.current) return;
    const saved = await tauriApi.upsert_bookmark({
      label: value.trim() || null,
      id: bookmark.id,
      timestampMs: bookmark.timestampMs,
      meetingId: bookmark.meetingId,
      ...(bookmark.recordingId ? { recordingId: bookmark.recordingId } : {}),
    });
    useMeetingStore.getState().applyBookmark(bookmark.meetingId, bookmark.id, saved);
  });

  async function remove() {
    if (label.ime.composing.current) return;
    setDeleting(true);
    try {
      await label.flush();
      removed.current = true;
      await tauriApi.delete_bookmark({ meetingId: bookmark.meetingId, id: bookmark.id });
      useMeetingStore.getState().applyBookmark(bookmark.meetingId, bookmark.id, null);
    } catch (error) {
      removed.current = false;
      setDeleteError(normalizeIpcError(error));
      setDeleting(false);
    }
  }

  return <li className="bookmark-row">
    <button type="button" className="timestamp"
      onClick={() => usePlaybackStore.getState().seekTo(bookmark.meetingId, bookmark.timestampMs, bookmark.recordingId)}>
      {clipIndex !== null ? `#${clipIndex + 1} · ` : ""}{formatDuration(bookmark.timestampMs, language)}
    </button>
    <input className="text-input" aria-label={t.bookmarks.label} placeholder={t.bookmarks.label}
      disabled={deleting} maxLength={512} {...label.bindings} onKeyDown={(event) => {
        if (label.ime.active(event) || event.key !== "Enter" || event.repeat) return;
        event.preventDefault();
        void label.flush();
      }} />
    <button type="button" className="icon-button delete-meeting" disabled={deleting}
      aria-label={t.common.delete} title={t.common.delete} onClick={() => void remove()}><Trash2 size={15} aria-hidden="true" /></button>
    {(label.error || deleteError) && <p className="error-text" role="alert">{formatIpcError(label.error ?? deleteError, t, language)}</p>}
  </li>;
}

export function TranscriptPanel({ meeting, tab: controlledTab, onTabChange, onClose }: {
  meeting: Meeting;
  tab?: "transcript" | "bookmarks";
  onTabChange?: (tab: "transcript" | "bookmarks") => void;
  onClose?: () => void;
}) {
  const { t, language } = useTranslation();
  const [localTab, setLocalTab] = useState<"transcript" | "bookmarks">("transcript");
  const tab = controlledTab ?? localTab;
  const setTab = onTabChange ?? setLocalTab;
  const interim = useRecorder((state) => state.meetingId === meeting.card.id ? state.interim : "");
  const speechError = useRecorder((state) => state.meetingId === meeting.card.id ? state.speechError : null);
  const liveListening = useRecorder(
    (state) => state.meetingId === meeting.card.id && state.speechEnabled && state.status === "recording" && !state.speechError,
  );
  const auth = useAuthStore((state) => state.auth);
  const authPending = useAuthStore((state) => state.pending);
  const authLogin = useAuthStore((state) => state.login);
  const list = useRef<HTMLUListElement>(null);
  const follow = useRef(true);
  const showRecordingHeaders = meeting.recordings.length > 1;
  const clipIndexMap = useMemo(() => new Map(
    meeting.recordings.map((clip, idx) => [clip.id, idx]),
  ), [meeting.recordings]);

  useEffect(() => {
    const element = list.current;
    if (element && follow.current) element.scrollTop = element.scrollHeight;
  }, [meeting.transcriptSegments, interim, tab]);

  return <section className="transcript-panel" aria-label={tab === "transcript" ? t.transcript.title : t.bookmarks.title}>
    <div className="inspector-header">
      <div className="inspector-tabs" role="tablist">
        <button type="button" role="tab" aria-selected={tab === "transcript"} onClick={() => setTab("transcript")}>
          <span>{t.transcript.title}</span>
          {meeting.transcriptSegments.length > 0 && <span className="toolbar-count">{meeting.transcriptSegments.length}</span>}
        </button>
        <button type="button" role="tab" aria-selected={tab === "bookmarks"} onClick={() => setTab("bookmarks")}>
          <span>{t.bookmarks.title}</span>
          {meeting.bookmarks.length > 0 && <span className="toolbar-count">{meeting.bookmarks.length}</span>}
        </button>
      </div>
      {onClose && (
        <button type="button" className="icon-button" aria-label={t.common.dismiss} onClick={onClose}>
          <X size={15} aria-hidden="true" />
        </button>
      )}
    </div>
    <div className="inspector-body">
      {tab === "transcript" ? <>
        {(!recorderService.isSupported || speechError) && (
          <div className="folder-error-row">
            <p className="workspace-hint" role="status">
              {speechError
                ? formatLiveSpeechError(speechError, t, language, auth?.status === "signed_in")
                : t.transcript.unavailable}
            </p>
            {(speechError?.messageKey === "auth_required" || speechError?.messageKey === "reauth_required") && (
              <button type="button" className="tool-button" disabled={authPending} onClick={() => void authLogin(language)}>
                <LogIn size={13} aria-hidden="true" />
                <span>{speechError.messageKey === "reauth_required" ? phase5[language].googleAiReauthAction : phase5[language].signIn}</span>
              </button>
            )}
          </div>
        )}
        {liveListening && <p className="workspace-hint" role="status">{t.transcript.listening}</p>}
        {!meeting.transcriptSegments.length && !interim && !liveListening && <p className="panel-empty">{t.transcript.empty}</p>}
        <ul className="transcript-list" ref={list} onScroll={(event) => {
          const el = event.currentTarget;
          follow.current = el.scrollHeight - el.clientHeight - el.scrollTop < 45;
        }}>
          {meeting.transcriptSegments.map((segment, index) => {
            const clipIdx = segment.recordingId ? clipIndexMap.get(segment.recordingId) : undefined;
            const prevRecordingId = index > 0 ? meeting.transcriptSegments[index - 1].recordingId : undefined;
            const showHeader = showRecordingHeaders
              && clipIdx !== undefined
              && segment.recordingId !== prevRecordingId;
            return (
              <li key={segment.id}>
                {showHeader && (
                  <div className="transcript-group-label">
                    {t.mediaPlayer.recordingNumber.replace("{n}", String(clipIdx + 1))}
                  </div>
                )}
                <button type="button" className="segment-seek"
                  onClick={() => usePlaybackStore.getState().seekTo(meeting.card.id, segment.startMs, segment.recordingId)}>
                  <span className="timestamp">{formatDuration(segment.startMs, language)}</span>
                  <span lang={segment.language === "und" ? undefined : segment.language}>{segment.text}</span>
                </button>
              </li>
            );
          })}
          {interim && <li className="transcript-interim" lang={meeting.card.spokenLanguage}>{interim}</li>}
        </ul>
      </> : meeting.bookmarks.length ? <ul className="bookmark-list">
        {meeting.bookmarks.map((bookmark) => {
          const idx = showRecordingHeaders && bookmark.recordingId
            ? (clipIndexMap.get(bookmark.recordingId) ?? null)
            : null;
          return <BookmarkRow key={bookmark.id} bookmark={bookmark} clipIndex={idx} />;
        })}
      </ul> : <p className="panel-empty">{t.bookmarks.empty}</p>}
    </div>
  </section>;
}
