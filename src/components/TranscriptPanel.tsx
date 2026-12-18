import { Fragment, useEffect, useMemo, useRef, useState } from "react";
import { Check, Copy, LogIn, X } from "lucide-react";
import { useTranslation } from "../i18n";
import { phase5 } from "../i18n/phase5";
import { formatDuration } from "../lib/format";
import { formatLiveSpeechError } from "../services/tauriApi";
import { recorderService, useRecorder } from "../services/recorderService";
import { useAuthStore } from "../store/useAuthStore";
import { usePlaybackStore } from "../store/usePlaybackStore";
import type { Meeting } from "../types/meeting";

export type InspectorTab = "transcript" | "fullText";
type FullTextView = "vi" | "bilingual" | "original";
type FullTextEntry = {
  id: string;
  primary: string;
  secondary?: string;
  primaryLang?: string;
};
type FullTextGroup = {
  key: string;
  label: string | null;
  durationMs?: number;
  entries: FullTextEntry[];
};

export function TranscriptPanel({ meeting, tab: controlledTab, onTabChange, onClose }: {
  meeting: Meeting;
  tab?: InspectorTab;
  onTabChange?: (tab: InspectorTab) => void;
  onClose?: () => void;
}) {
  const { t, language } = useTranslation();
  const [localTab, setLocalTab] = useState<InspectorTab>("transcript");
  const [fullView, setFullView] = useState<FullTextView>("vi");
  const [copied, setCopied] = useState(false);
  const copyTimer = useRef<ReturnType<typeof setTimeout> | undefined>(undefined);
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
  const fullScrollRef = useRef<HTMLDivElement>(null);
  const groupRefs = useRef<Map<string, HTMLElement>>(new Map());
  const scrollLockUntil = useRef(0);
  const [activeGroupKey, setActiveGroupKey] = useState<string | null>(null);
  const showRecordingHeaders = meeting.recordings.length > 1;
  const clipIndexMap = useMemo(() => new Map(
    meeting.recordings.map((clip, idx) => [clip.id, idx]),
  ), [meeting.recordings]);

  const hasTranslations = useMemo(
    () => meeting.transcriptSegments.some((seg) => Boolean(seg.translatedText?.trim())),
    [meeting.transcriptSegments],
  );
  const effectiveFullView: FullTextView = hasTranslations ? fullView : "original";

  const fullTextGroups = useMemo<FullTextGroup[]>(() => {
    const toEntries = (segs: Meeting["transcriptSegments"]): FullTextEntry[] => {
      const entries: FullTextEntry[] = [];
      for (const seg of segs) {
        const orig = seg.text.trim();
        const vi = seg.translatedText?.trim() ?? "";
        const primaryLang = seg.language === "und" ? undefined : seg.language;
        if (effectiveFullView === "vi") {
          const text = vi || orig;
          if (text) entries.push({ id: seg.id, primary: text });
        } else if (effectiveFullView === "bilingual") {
          if (orig && vi && orig !== vi) {
            entries.push({ id: seg.id, primary: orig, secondary: vi, primaryLang });
          } else if (orig || vi) {
            entries.push({ id: seg.id, primary: orig || vi, primaryLang });
          }
        } else if (orig) {
          entries.push({ id: seg.id, primary: orig, primaryLang });
        }
      }
      return entries;
    };

    if (meeting.recordings.length > 1) {
      const groups: FullTextGroup[] = [];
      const groupedIds = new Set<string>();
      meeting.recordings.forEach((clip, idx) => {
        const entries = toEntries(meeting.transcriptSegments.filter((seg) => seg.recordingId === clip.id));
        if (entries.length === 0) return;
        groupedIds.add(clip.id);
        groups.push({
          key: clip.id,
          label: t.mediaPlayer.recordingNumber.replace("{n}", String(idx + 1)),
          durationMs: clip.durationMs,
          entries,
        });
      });
      const ungroupedEntries = toEntries(
        meeting.transcriptSegments.filter((seg) => !seg.recordingId || !groupedIds.has(seg.recordingId)),
      );
      if (ungroupedEntries.length > 0) {
        groups.push({
          key: "__other__",
          label: t.transcript.otherRecording,
          entries: ungroupedEntries,
        });
      }
      return groups;
    }

    const entries = toEntries(meeting.transcriptSegments);
    if (entries.length === 0) return [];
    if (meeting.recordings.length === 1) {
      const clip = meeting.recordings[0];
      return [{
        key: clip.id,
        label: t.mediaPlayer.recordingNumber.replace("{n}", "1"),
        durationMs: clip.durationMs,
        entries,
      }];
    }
    return [{ key: "__single__", label: null, entries }];
  }, [
    effectiveFullView,
    meeting.recordings,
    meeting.transcriptSegments,
    t.mediaPlayer.recordingNumber,
    t.transcript.otherRecording,
  ]);

  const fullTextBody = useMemo(() => {
    const sep = effectiveFullView === "bilingual" ? "\n\n" : "\n";
    const blocks = fullTextGroups.map((group) => {
      const body = group.entries
        .map((entry) => (entry.secondary ? `${entry.primary}\n${entry.secondary}` : entry.primary))
        .join(sep);
      return group.label ? `${group.label}\n${body}` : body;
    });
    const trimmedInterim = interim.trim();
    if (trimmedInterim) blocks.push(trimmedInterim);
    return blocks.join("\n\n");
  }, [effectiveFullView, fullTextGroups, interim]);

  const prevMeetingId = useRef(meeting.card.id);
  useEffect(() => {
    const firstKey = fullTextGroups[0]?.key ?? null;
    if (prevMeetingId.current !== meeting.card.id) {
      prevMeetingId.current = meeting.card.id;
      setActiveGroupKey(firstKey);
      return;
    }
    if (!firstKey) {
      if (activeGroupKey !== null) setActiveGroupKey(null);
    } else if (!activeGroupKey || !fullTextGroups.some((g) => g.key === activeGroupKey)) {
      setActiveGroupKey(firstKey);
    }
  }, [activeGroupKey, fullTextGroups, meeting.card.id]);

  function scrollToGroup(key: string) {
    setActiveGroupKey(key);
    const container = fullScrollRef.current;
    const target = groupRefs.current.get(key);
    if (!container || !target) return;
    const containerRect = container.getBoundingClientRect();
    const targetRect = target.getBoundingClientRect();
    const padTop = Number.parseFloat(getComputedStyle(container).paddingTop) || 0;
    const top = Math.max(0, Math.round(container.scrollTop + (targetRect.top - containerRect.top) - padTop));
    scrollLockUntil.current = Date.now() + 450;
    if (typeof container.scrollTo === "function") {
      container.scrollTo({ top, behavior: "smooth" });
    } else {
      container.scrollTop = top;
    }
  }

  function handleFullScroll() {
    if (fullTextGroups.length <= 1 || Date.now() < scrollLockUntil.current) return;
    const container = fullScrollRef.current;
    if (!container) return;
    const containerRect = container.getBoundingClientRect();
    const padTop = Number.parseFloat(getComputedStyle(container).paddingTop) || 0;
    let current = fullTextGroups[0].key;
    for (const group of fullTextGroups) {
      const el = groupRefs.current.get(group.key);
      if (!el) continue;
      if (el.getBoundingClientRect().top - containerRect.top <= padTop + 24) {
        current = group.key;
      }
    }
    setActiveGroupKey((prev) => (prev === current ? prev : current));
  }

  useEffect(() => {
    const element = list.current;
    if (element && follow.current) element.scrollTop = element.scrollHeight;
  }, [meeting.transcriptSegments, interim, tab]);

  useEffect(() => () => {
    clearTimeout(copyTimer.current);
  }, []);

  async function copyFullText() {
    if (!fullTextBody) return;
    let ok = false;
    try {
      if (navigator.clipboard?.writeText) {
        await navigator.clipboard.writeText(fullTextBody);
        ok = true;
      }
    } catch {
      ok = false;
    }
    if (!ok) {
      try {
        const helper = document.createElement("textarea");
        helper.value = fullTextBody;
        helper.setAttribute("readonly", "");
        helper.className = "sr-only";
        document.body.append(helper);
        helper.select();
        ok = document.execCommand("copy");
        helper.remove();
      } catch {
        ok = false;
      }
    }
    if (ok) {
      setCopied(true);
      clearTimeout(copyTimer.current);
      copyTimer.current = setTimeout(() => setCopied(false), 2000);
    }
  }

  return <section className="transcript-panel" aria-label={tab === "transcript" ? t.transcript.title : t.transcript.fullText}>
    <div className="inspector-header">
      <div className="inspector-tabs" role="tablist">
        <button type="button" role="tab" aria-selected={tab === "transcript"} onClick={() => setTab("transcript")}>
          <span>{t.transcript.title}</span>
          {meeting.transcriptSegments.length > 0 && <span className="toolbar-count">{meeting.transcriptSegments.length}</span>}
        </button>
        <button type="button" role="tab" aria-selected={tab === "fullText"} onClick={() => setTab("fullText")}>
          <span>{t.transcript.fullText}</span>
        </button>
      </div>
      {onClose && (
        <button type="button" className="icon-button" aria-label={t.common.dismiss} onClick={onClose}>
          <X size={15} aria-hidden="true" />
        </button>
      )}
    </div>
    <div className="inspector-body" data-tab={tab}>
      {tab === "transcript" ? <>
        {(!recorderService.isSupported || speechError || liveListening) && (
          <div className="transcript-stream-notices">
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
          </div>
        )}
        {!meeting.transcriptSegments.length && !interim && !liveListening && (
          <p className="panel-empty transcript-empty-pad">{t.transcript.empty}</p>
        )}
        {(meeting.transcriptSegments.length > 0 || Boolean(interim)) && (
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
                    <span className="segment-text-group">
                      <span lang={segment.language === "und" ? undefined : segment.language}>{segment.text}</span>
                      {segment.translatedText && (
                        <span className="segment-translation" lang="vi">{segment.translatedText}</span>
                      )}
                    </span>
                  </button>
                </li>
              );
            })}
            {interim && <li className="transcript-interim" lang={meeting.card.spokenLanguage}>{interim}</li>}
          </ul>
        )}
      </> : (
        <div className="transcript-fulltext-wrap">
          {fullTextBody ? <>
            <div className="transcript-fulltext-sticky">
              {liveListening && <p className="workspace-hint" role="status">{t.transcript.listening}</p>}
              <div className="transcript-fulltext-toolbar">
                {hasTranslations && (
                  <div className="segments">
                    {([
                      ["vi", t.transcript.viewVietnamese],
                      ["bilingual", t.transcript.viewBilingual],
                      ["original", t.transcript.viewOriginal],
                    ] as const).map(([key, label]) => (
                      <button key={key} type="button" aria-pressed={effectiveFullView === key}
                        onClick={() => setFullView(key)}>
                        {label}
                      </button>
                    ))}
                  </div>
                )}
                <button type="button" className="tool-button compact-button ml-auto" onClick={() => void copyFullText()}>
                  {copied ? <Check size={13} aria-hidden="true" /> : <Copy size={13} aria-hidden="true" />}
                  <span>{copied ? t.transcript.copied : t.transcript.copy}</span>
                </button>
              </div>
              {fullTextGroups.length > 1 && (
                <nav className="transcript-fulltext-nav" aria-label={t.transcript.jumpToRecording}>
                  {fullTextGroups.map((group) => (
                    <button
                      key={group.key}
                      type="button"
                      className="transcript-jump-pill"
                      aria-current={activeGroupKey === group.key ? "true" : undefined}
                      onClick={() => scrollToGroup(group.key)}
                    >
                      {group.label}
                    </button>
                  ))}
                </nav>
              )}
            </div>
            <div className="transcript-fulltext-scroll" ref={fullScrollRef} onScroll={handleFullScroll}>
              {fullTextGroups.map((group) => (
                <section
                  key={group.key}
                  className="transcript-fulltext-card"
                  data-recording-group={group.key}
                  ref={(el) => {
                    if (el) groupRefs.current.set(group.key, el);
                    else groupRefs.current.delete(group.key);
                  }}
                >
                  {group.label && (
                    <header className="transcript-fulltext-card-header">
                      <span className="transcript-fulltext-card-title">{group.label}</span>
                      {group.durationMs !== undefined && group.durationMs > 0 && (
                        <span className="transcript-fulltext-duration">{formatDuration(group.durationMs, language)}</span>
                      )}
                    </header>
                  )}
                  <div className="transcript-fulltext" lang={effectiveFullView === "vi" ? "vi" : undefined}>
                    {group.entries.map((entry, idx) => (
                      <Fragment key={entry.id}>
                        {idx > 0 && (effectiveFullView === "bilingual" ? "\n\n" : "\n")}
                        <span lang={entry.primaryLang}>{entry.primary}</span>
                        {entry.secondary && (
                          <>
                            {"\n"}
                            <span className="transcript-fulltext-translation" lang="vi">{entry.secondary}</span>
                          </>
                        )}
                      </Fragment>
                    ))}
                  </div>
                </section>
              ))}
              {interim.trim() && <p className="transcript-interim" lang={meeting.card.spokenLanguage}>{interim.trim()}</p>}
            </div>
          </> : (
            <div className="transcript-empty-pad">
              {liveListening
                ? <p className="workspace-hint" role="status">{t.transcript.listening}</p>
                : <p className="panel-empty">{t.transcript.empty}</p>}
            </div>
          )}
        </div>
      )}
    </div>
  </section>;
}
