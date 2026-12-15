import { useEffect, useRef, useState } from "react";
import { Trash2 } from "lucide-react";
import { useTranslation } from "../i18n";
import { formatDuration } from "../lib/format";
import { useTextDraft } from "../lib/useDraft";
import { formatIpcError, normalizeIpcError, tauriApi } from "../services/tauriApi";
import { recorderService, useRecorder } from "../services/recorderService";
import { useMeetingStore } from "../store/useMeetingStore";
import { usePlaybackStore } from "../store/usePlaybackStore";
import type { Bookmark, IpcError, Meeting } from "../types/meeting";

function BookmarkRow({ bookmark }: { bookmark: Bookmark }) {
  const { t, language } = useTranslation();
  const [deleting, setDeleting] = useState(false);
  const [deleteError, setDeleteError] = useState<IpcError | null>(null);
  const removed = useRef(false);
  const label = useTextDraft<HTMLInputElement>(bookmark.label ?? "", async (value) => {
    if (removed.current) return;
    const saved = await tauriApi.upsert_bookmark({
      label: value.trim() || null,
      id: bookmark.id, timestampMs: bookmark.timestampMs, meetingId: bookmark.meetingId,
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
      onClick={() => usePlaybackStore.getState().seekTo(bookmark.meetingId, bookmark.timestampMs)}>
      {formatDuration(bookmark.timestampMs, language)}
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

export function TranscriptPanel({ meeting }: { meeting: Meeting }) {
  const { t, language } = useTranslation();
  const [tab, setTab] = useState<"transcript" | "bookmarks">("transcript");
  const interim = useRecorder((state) => state.meetingId === meeting.card.id ? state.interim : "");
  const speechError = useRecorder((state) => state.speechError && state.meetingId === meeting.card.id);
  const list = useRef<HTMLUListElement>(null);
  const follow = useRef(true);
  useEffect(() => {
    const element = list.current;
    if (element && follow.current) element.scrollTop = element.scrollHeight;
  }, [meeting.transcriptSegments, interim, tab]);

  return <section className="meeting-panel transcript-panel" aria-label={tab === "transcript" ? t.transcript.title : t.bookmarks.title}>
    <div className="segments transcript-tabs">
      <button type="button" aria-pressed={tab === "transcript"} onClick={() => setTab("transcript")}>{t.transcript.title}</button>
      <button type="button" aria-pressed={tab === "bookmarks"} onClick={() => setTab("bookmarks")}>{t.bookmarks.title}</button>
    </div>
    {tab === "transcript" ? <>
      {(!recorderService.isSupported || speechError) && <p className="workspace-hint" role="status">{t.transcript.unavailable}</p>}
      {!meeting.transcriptSegments.length && !interim && <p className="panel-empty">{t.transcript.empty}</p>}
      <ul className="transcript-list" ref={list} onScroll={(event) => {
        const el = event.currentTarget;
        follow.current = el.scrollHeight - el.clientHeight - el.scrollTop < 45;
      }}>
        {meeting.transcriptSegments.map((segment) => <li key={segment.id}>
          <button type="button" className="segment-seek"
            onClick={() => usePlaybackStore.getState().seekTo(meeting.card.id, segment.startMs)}>
            <span className="timestamp">{formatDuration(segment.startMs, language)}</span>
            <span lang={segment.language === "und" ? undefined : segment.language}>{segment.text}</span>
          </button>
        </li>)}
        {interim && <li className="transcript-interim" lang={meeting.card.spokenLanguage}>{interim}</li>}
      </ul>
    </> : meeting.bookmarks.length ? <ul className="bookmark-list">
      {meeting.bookmarks.map((bookmark) => <BookmarkRow key={bookmark.id} bookmark={bookmark} />)}
    </ul> : <p className="panel-empty">{t.bookmarks.empty}</p>}
  </section>;
}

