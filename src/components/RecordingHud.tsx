import { useCallback, useEffect, useRef, useState } from "react";
import { listen } from "@tauri-apps/api/event";
import {
  AudioLines, ChevronDown, ChevronUp, ExternalLink, GripVertical,
  Mic, MicOff, Monitor, NotebookPen, Pause, Play, Square, Volume2, VolumeX, X,
} from "lucide-react";
import { useTranslation } from "../i18n";
import { formatDuration } from "../lib/format";
import { emptyHudSnapshot } from "../lib/hudSnapshot";
import { flushDrafts, isImeKey } from "../lib/useDraft";
import { formatIpcError, normalizeIpcError, tauriApi } from "../services/tauriApi";
import { useSettingsStore } from "../store/useSettingsStore";
import { useStorageStore } from "../store/useStorageStore";
import type {
  Bookmark, HudAction, HudSnapshot, IpcError, Meeting, Settings, UiLanguage, WasapiLevelEvent,
} from "../types/meeting";
import { NoteEditor } from "./NoteEditor";

function formatClock(ms: number, locale: UiLanguage): string {
  const safe = Math.max(0, Math.floor(ms / 1000) * 1000);
  const formatted = formatDuration(safe, locale);
  return safe < 3_600_000 ? `00:${formatted}` : formatted;
}

function logHudError(op: string, error: unknown) {
  if ((import.meta as ImportMeta & { env?: { DEV?: boolean } }).env?.DEV) {
    console.warn(`loopin_hud_${op}`, error);
  }
}

export function RecordingHud() {
  const { t, language } = useTranslation();
  const settings = useSettingsStore((state) => state.settings);
  const [snapshot, setSnapshot] = useState<HudSnapshot>(emptyHudSnapshot);
  const [nowMs, setNowMs] = useState(() => Date.now());
  const [expanded, setExpanded] = useState(false);
  const [meeting, setMeeting] = useState<Meeting | null>(null);
  const [loadingMeeting, setLoadingMeeting] = useState(false);
  const [meetingError, setMeetingError] = useState<IpcError | null>(null);
  const [expandPending, setExpandPending] = useState(false);

  const snapshotRef = useRef(snapshot);
  snapshotRef.current = snapshot;
  const expandedRef = useRef(expanded);
  expandedRef.current = expanded;
  const expandPendingRef = useRef(false);
  const liveElapsedRef = useRef(0);
  const loadGenRef = useRef(0);

  const displayElapsedMs = snapshot.status === "recording" && snapshot.syncedAtMs > 0
    ? snapshot.elapsedMs + Math.max(0, nowMs - snapshot.syncedAtMs)
    : snapshot.elapsedMs;
  liveElapsedRef.current = displayElapsedMs;

  useEffect(() => {
    document.documentElement.classList.add("hud-window");
    return () => {
      document.documentElement.classList.remove("hud-window");
    };
  }, []);

  useEffect(() => {
    document.documentElement.lang = language;
    document.documentElement.classList.toggle("dark", settings?.theme === "dark");
    document.title = t.common.appName;
  }, [language, settings?.theme, t.common.appName]);

  const loadMeeting = useCallback(async (meetingId: string) => {
    const gen = ++loadGenRef.current;
    setMeeting((cur) => (cur?.card.id === meetingId ? cur : null));
    setLoadingMeeting(true);
    setMeetingError(null);
    try {
      const loaded = await tauriApi.get_meeting({ meetingId });
      if (gen === loadGenRef.current) setMeeting(loaded);
    } catch (error) {
      if (gen === loadGenRef.current) setMeetingError(normalizeIpcError(error));
    } finally {
      if (gen === loadGenRef.current) setLoadingMeeting(false);
    }
  }, []);

  useEffect(() => {
    void useSettingsStore.getState().load();
    void useStorageStore.getState().load();
    void tauriApi.hudReady().then((initial) => {
      setSnapshot(initial);
      setExpanded(Boolean(initial.expanded));
      setNowMs(Date.now());
      if (initial.expanded && initial.meetingId) {
        void loadMeeting(initial.meetingId);
      }
    }).catch((err) => logHudError("ready", err));

    const register = <T,>(event: string, handler: (event: { payload: T }) => void) => {
      const promise = listen<T>(event, handler);
      void promise.catch((err) => logHudError(`listen_${event}`, err));
      return promise;
    };

    let disposed = false;
    const listeners = [
      register<HudSnapshot>("hud:state", ({ payload }) => {
        if (disposed) return;
        const prevMeetingId = snapshotRef.current.meetingId;
        setSnapshot(payload);
        setNowMs(Date.now());
        if (!payload.visible) {
          setExpanded(false);
          setMeeting(null);
          setMeetingError(null);
        } else {
          if (
            !expandPendingRef.current
            && typeof payload.expanded === "boolean"
            && payload.expanded !== expandedRef.current
          ) {
            setExpanded(payload.expanded);
          }
          if (payload.meetingId && payload.meetingId !== prevMeetingId) {
            setMeeting(null);
            if (payload.expanded || expandedRef.current) {
              void loadMeeting(payload.meetingId);
            }
          }
        }
      }),
      register<WasapiLevelEvent>("recording:wasapi-level", ({ payload }) => {
        if (disposed) return;
        const cur = snapshotRef.current;
        if (
          cur.mode !== "wasapi"
          || cur.status !== "recording"
          || payload.sessionId !== cur.sessionId
        ) {
          return;
        }
        const now = Date.now();
        setNowMs(now);
        setSnapshot((current) => {
          if (
            current.mode !== "wasapi"
            || current.status !== "recording"
            || payload.sessionId !== current.sessionId
          ) {
            return current;
          }
          return {
            ...current,
            elapsedMs: Math.max(current.elapsedMs, payload.activeMs),
            syncedAtMs: now,
            micLevel: payload.micRms ?? current.micLevel,
            systemLevel: payload.loopbackRms ?? current.systemLevel,
          };
        });
      }),
      register<Meeting>("meeting:updated", ({ payload }) => {
        if (disposed) return;
        setMeeting((current) => {
          if (!current || current.card.id !== payload.card.id) return current;
          if (payload.card.updatedAt < current.card.updatedAt) return current;
          return payload;
        });
      }),
      register<Bookmark>("meeting:bookmark-updated", ({ payload }) => {
        if (disposed) return;
        setMeeting((current) => {
          if (!current || current.card.id !== payload.meetingId) return current;
          const bookmarks = [...current.bookmarks.filter((b) => b.id !== payload.id), payload]
            .sort((a, b) => a.timestampMs - b.timestampMs || a.createdAt - b.createdAt || a.id.localeCompare(b.id));
          return { ...current, bookmarks };
        });
      }),
      register<Settings>("settings:updated", ({ payload }) => {
        if (!disposed) useSettingsStore.setState({ settings: payload });
      }),
    ];

    return () => {
      disposed = true;
      for (const listener of listeners) {
        void listener.then((unlisten) => unlisten(), () => {});
      }
    };
  }, [loadMeeting]);

  useEffect(() => {
    if (snapshot.status !== "recording") return;
    const timer = setInterval(() => setNowMs(Date.now()), 250);
    return () => clearInterval(timer);
  }, [snapshot.status]);

  const sendAction = useCallback((action: HudAction) => {
    void tauriApi.hudAction(action).catch((err) => logHudError(action.type, err));
  }, []);

  const toggleExpanded = useCallback(async (next?: boolean) => {
    if (expandPendingRef.current) return;
    const target = next ?? !expandedRef.current;
    expandPendingRef.current = true;
    setExpandPending(true);
    try {
      if (!target) {
        await flushDrafts();
      }
      const result = await tauriApi.hudSetExpanded({ expanded: target });
      setExpanded(result);
      const targetMeetingId = snapshotRef.current.meetingId;
      if (result && targetMeetingId) {
        await loadMeeting(targetMeetingId);
      }
    } catch (error) {
      logHudError("expand", error);
    } finally {
      expandPendingRef.current = false;
      setExpandPending(false);
    }
  }, [loadMeeting]);

  useEffect(() => {
    if (!expanded) return;
    function onKeyDown(event: KeyboardEvent) {
      if (isImeKey(event) || event.key !== "Escape") return;
      const openMenu = document.querySelector(".hud-popup details[open]");
      const slashMenu = document.querySelector(".hud-popup .slash-menu");
      if (openMenu || slashMenu) return;
      event.preventDefault();
      void toggleExpanded(false);
    }
    window.addEventListener("keydown", onKeyDown);
    return () => window.removeEventListener("keydown", onKeyDown);
  }, [expanded, toggleExpanded]);

  const busy = snapshot.pendingTransport || snapshot.status === "saving";
  const isRecording = snapshot.status === "recording";
  const isPaused = snapshot.status === "paused";
  const isScreen = snapshot.mode === "screen";
  const modeLabel = isScreen ? t.recorder.hudScreen : t.recorder.hudAudio;
  const modeTitle = snapshot.sourceLabel ? `${modeLabel} · ${snapshot.sourceLabel}` : modeLabel;
  const systemInactive = isScreen && !snapshot.hasSystemAudio;

  return (
    <div className="hud-shell" role="region" aria-label={t.recorder.hudTitle}>
      <div className="hud-bar" data-tauri-drag-region="deep">
        <span className="hud-drag-handle" title={t.recorder.hudDrag}>
          <GripVertical size={13} aria-hidden="true" />
        </span>

        <span
          className="live-indicator"
          data-active={isRecording}
          data-paused={isPaused}
          aria-hidden="true"
        />
        <output className="hud-clock" data-active={isRecording}>
          {formatClock(displayElapsedMs, language)}
        </output>

        <span className="hud-mode-badge" title={modeTitle}>
          {isScreen ? <Monitor size={13} aria-hidden="true" /> : <AudioLines size={13} aria-hidden="true" />}
          <span>{modeLabel}</span>
        </span>

        <span className="hud-divider" aria-hidden="true" />

        <div className="hud-channel" data-tauri-drag-region="false">
          <button
            type="button"
            className="icon-button hud-icon-btn"
            aria-pressed={snapshot.micMuted}
            aria-label={`${snapshot.micMuted ? t.recorder.unmute : t.recorder.mute} · ${t.recorder.mic}`}
            title={`${snapshot.micMuted ? t.recorder.unmute : t.recorder.mute} · ${t.recorder.mic}`}
            disabled={snapshot.status === "saving"}
            onClick={() => {
              const muted = !snapshot.micMuted;
              setSnapshot((cur) => ({ ...cur, micMuted: muted }));
              sendAction({ type: "set_gain", channel: "mic", muted });
            }}
          >
            {snapshot.micMuted ? <MicOff size={14} aria-hidden="true" /> : <Mic size={14} aria-hidden="true" />}
          </button>
          <div className="hud-channel-track">
            <input
              type="range"
              min="0"
              max="1"
              step="0.01"
              value={snapshot.micGain}
              disabled={snapshot.status === "saving"}
              aria-label={`${t.recorder.mic} · ${t.recorder.volume}`}
              onChange={(event) => {
                const value = event.currentTarget.valueAsNumber;
                setSnapshot((cur) => ({ ...cur, micGain: value }));
                sendAction({ type: "set_gain", channel: "mic", value });
              }}
            />
            <meter
              className="hud-meter"
              min="0"
              max="1"
              value={Math.min(1, Math.max(0, snapshot.micLevel))}
              aria-hidden="true"
            />
          </div>
        </div>

        <div
          className="hud-channel"
          data-tauri-drag-region="false"
          data-inactive={systemInactive ? "true" : "false"}
          title={systemInactive ? t.audioWarnings.noSystemAudio : t.recorder.systemAudio}
        >
          <button
            type="button"
            className="icon-button hud-icon-btn"
            aria-pressed={snapshot.systemMuted}
            aria-label={`${snapshot.systemMuted ? t.recorder.unmute : t.recorder.mute} · ${t.recorder.systemAudio}`}
            title={`${snapshot.systemMuted ? t.recorder.unmute : t.recorder.mute} · ${t.recorder.systemAudio}`}
            disabled={snapshot.status === "saving"}
            onClick={() => {
              const muted = !snapshot.systemMuted;
              setSnapshot((cur) => ({ ...cur, systemMuted: muted }));
              sendAction({ type: "set_gain", channel: "system", muted });
            }}
          >
            {snapshot.systemMuted ? <VolumeX size={14} aria-hidden="true" /> : <Volume2 size={14} aria-hidden="true" />}
          </button>
          <div className="hud-channel-track">
            <input
              type="range"
              min="0"
              max="1"
              step="0.01"
              value={snapshot.systemGain}
              disabled={snapshot.status === "saving"}
              aria-label={`${t.recorder.systemAudio} · ${t.recorder.volume}`}
              onChange={(event) => {
                const value = event.currentTarget.valueAsNumber;
                setSnapshot((cur) => ({ ...cur, systemGain: value }));
                sendAction({ type: "set_gain", channel: "system", value });
              }}
            />
            <meter
              className="hud-meter"
              min="0"
              max="1"
              value={Math.min(1, Math.max(0, snapshot.systemLevel))}
              aria-hidden="true"
            />
          </div>
        </div>

        <span className="hud-divider" aria-hidden="true" />

        <div className="hud-actions" data-tauri-drag-region="false">
          <button
            type="button"
            className="icon-button hud-icon-btn"
            disabled={busy}
            aria-label={isPaused ? t.recorder.resume : t.recorder.pause}
            title={isPaused ? t.recorder.resume : t.recorder.pause}
            onClick={() => sendAction({ type: "toggle_pause" })}
          >
            {isPaused ? <Play size={14} aria-hidden="true" /> : <Pause size={14} aria-hidden="true" />}
          </button>
          <button
            type="button"
            className="icon-button hud-stop-btn"
            disabled={busy}
            aria-label={t.recorder.stop}
            title={t.recorder.stop}
            onClick={async () => {
              await flushDrafts();
              sendAction({ type: "stop" });
            }}
          >
            <Square size={12} fill="currentColor" aria-hidden="true" />
          </button>
          <button
            type="button"
            className="ghost-button hud-notes-btn"
            aria-expanded={expanded}
            aria-controls="hud-notes-popup"
            disabled={expandPending || !snapshot.meetingId}
            onClick={() => void toggleExpanded()}
          >
            <NotebookPen size={14} aria-hidden="true" />
            <span>{t.recorder.hudNotes}</span>
            {expanded ? <ChevronUp size={13} aria-hidden="true" /> : <ChevronDown size={13} aria-hidden="true" />}
          </button>
          <button
            type="button"
            className="icon-button hud-icon-btn"
            aria-label={t.recorder.hudOpenMain}
            title={t.recorder.hudOpenMain}
            onClick={async () => {
              await flushDrafts();
              sendAction({ type: "focus_main" });
            }}
          >
            <ExternalLink size={13} aria-hidden="true" />
          </button>
          <button
            type="button"
            className="icon-button hud-icon-btn"
            aria-label={t.recorder.hudHide}
            title={t.recorder.hudHide}
            onClick={async () => {
              await flushDrafts();
              setExpanded(false);
              sendAction({ type: "hide" });
            }}
          >
            <X size={14} aria-hidden="true" />
          </button>
        </div>
      </div>

      {expanded && (
        <section
          id="hud-notes-popup"
          className="hud-popup"
          aria-label={snapshot.meetingTitle ? `${t.recorder.hudNotes} · ${snapshot.meetingTitle}` : t.recorder.hudNotes}
        >
          <div className="hud-popup-body">
            {loadingMeeting && !meeting ? (
              <p className="panel-empty" role="status">{t.common.loading}</p>
            ) : meetingError && !meeting ? (
              <div className="grid gap-2">
                <p className="error-text" role="alert">{formatIpcError(meetingError, t, language)}</p>
                {snapshot.meetingId && (
                  <button
                    type="button"
                    className="secondary-button compact-button"
                    onClick={() => snapshot.meetingId && void loadMeeting(snapshot.meetingId)}
                  >
                    {t.common.retry}
                  </button>
                )}
              </div>
            ) : meeting ? (
              <NoteEditor
                key={meeting.card.id}
                meeting={meeting}
                defaultMode="visual"
                compact
                clockOverride={() => liveElapsedRef.current}
                recordingIdOverride={() => snapshotRef.current.sessionId}
                onMeetingUpdated={setMeeting}
              />
            ) : null}
          </div>
        </section>
      )}
    </div>
  );
}
