import { convertFileSrc, isTauri } from "@tauri-apps/api/core";
import {
  AudioLines, Eye, EyeOff, FolderOpen, Monitor, Pause, Play,
  Plus, RotateCcw, RotateCw, Trash2, Volume2,
} from "lucide-react";
import { useCallback, useEffect, useMemo, useRef, useState } from "react";
import { useTranslation } from "../i18n";
import { formatDuration } from "../lib/format";
import { formatIpcError, normalizeIpcError, tauriApi } from "../services/tauriApi";
import { useMeetingStore } from "../store/useMeetingStore";
import { usePlaybackStore } from "../store/usePlaybackStore";
import type { IpcError, Meeting, RecordingClip } from "../types/meeting";

const speeds = [1, 1.25, 1.5, 2];
const bars = 128;

function ClipIcon({ mode }: { mode: RecordingClip["recordingMode"] }) {
  if (mode === "screen") return <Monitor size={13} aria-hidden="true" />;
  if (mode === "wasapi") return <AudioLines size={13} aria-hidden="true" />;
  return <FolderOpen size={13} aria-hidden="true" />;
}

export function MediaPlayer({ meeting, locked = false, onAddRecording }: {
  meeting: Meeting;
  locked?: boolean;
  onAddRecording?: () => void;
}) {
  const { t, language } = useTranslation();
  const { card, media, recordings, bookmarks, transcriptSegments } = meeting;
  const clips = useMemo<RecordingClip[]>(() => {
    if (recordings.length > 0) return recordings;
    if (media) {
      return [{
        id: card.id,
        meetingId: card.id,
        sortOrder: 0,
        recordingMode: card.recordingMode === "none" ? "import" : card.recordingMode,
        media,
        durationMs: card.durationMs,
        createdAt: card.createdAt,
      }];
    }
    return [];
  }, [card.createdAt, card.durationMs, card.id, card.recordingMode, media, recordings]);

  const [selectedClipId, setSelectedClipId] = useState<string | null>(clips[0]?.id ?? null);
  const prevClipCount = useRef<{ meetingId: string; count: number }>({ meetingId: card.id, count: clips.length });

  useEffect(() => {
    const prev = prevClipCount.current;
    if (prev.meetingId !== card.id) {
      setSelectedClipId(clips[0]?.id ?? null);
    } else if (clips.length > prev.count) {
      setSelectedClipId(clips[clips.length - 1]?.id ?? null);
    } else if (!selectedClipId || !clips.some((clip) => clip.id === selectedClipId)) {
      setSelectedClipId(clips[0]?.id ?? null);
    }
    prevClipCount.current = { meetingId: card.id, count: clips.length };
  }, [card.id, clips, selectedClipId]);

  const activeIndex = Math.max(0, clips.findIndex((clip) => clip.id === selectedClipId));
  const activeClip = clips[activeIndex] ?? null;
  const activeMedia = activeClip?.media ?? null;
  const isPersistedClip = Boolean(activeClip && recordings.some((clip) => clip.id === activeClip.id));

  const playback = useRef<HTMLMediaElement | null>(null);
  const canvas = useRef<HTMLCanvasElement>(null);
  const audio = useRef<{ context: AudioContext; analyser: AnalyserNode; samples: Float32Array<ArrayBuffer> }>();
  const peaks = useRef(new Float32Array(bars));
  const pending = useRef<{ ms: number; play: boolean } | null>(null);
  const [position, setPosition] = useState(0);
  const [duration, setDuration] = useState(activeClip?.durationMs ?? card.durationMs);
  const [paused, setPaused] = useState(true);
  const [speed, setSpeed] = useState(1);
  const [volume, setVolume] = useState(1);
  const [failed, setFailed] = useState(false);
  const [showVideo, setShowVideo] = useState(true);
  const [deleting, setDeleting] = useState(false);
  const [actionError, setActionError] = useState<IpcError | null>(null);
  const request = usePlaybackStore((state) => state.request);

  const transcribedIds = useMemo(() => {
    const set = new Set<string>();
    for (const segment of transcriptSegments) {
      if (segment.source === "whisper" && segment.recordingId) {
        set.add(segment.recordingId);
      }
    }
    return set;
  }, [transcriptSegments]);

  useEffect(() => {
    if (!activeClip) return;
    void audio.current?.context.close().catch(() => {});
    audio.current = undefined;
    peaks.current.fill(0);
    setPosition(0);
    setDuration(activeClip.durationMs);
    setPaused(true);
    setFailed(false);
    usePlaybackStore.getState().setPosition(card.id, 0, activeClip.id);
    return () => {
      void audio.current?.context.close().catch(() => {});
      audio.current = undefined;
    };
  }, [activeClip?.id, activeClip?.durationMs, card.id]);

  const seekTo = useCallback((ms: number, play = true) => {
    const element = playback.current;
    if (!element || element.readyState === 0) {
      pending.current = { ms, play };
      return;
    }
    const seconds = Math.max(0, Math.min(duration, ms)) / 1000;
    try {
      element.currentTime = seconds;
      setPosition(seconds * 1000);
      usePlaybackStore.getState().setPosition(card.id, seconds * 1000, activeClip?.id);
      if (play) void element.play().catch(() => {});
    } catch {
      setFailed(true);
    }
  }, [activeClip?.id, card.id, duration]);

  useEffect(() => {
    if (request?.meetingId !== card.id) return;
    if (request.recordingId && request.recordingId !== activeClip?.id) {
      const match = clips.find((clip) => clip.id === request.recordingId);
      if (match) {
        pending.current = { ms: request.ms, play: true };
        setSelectedClipId(match.id);
        usePlaybackStore.setState((state) => state.request === request ? { request: null } : state);
        return;
      }
    }
    if (!activeMedia?.playbackPath) return;
    seekTo(request.ms);
    usePlaybackStore.setState((state) => state.request === request ? { request: null } : state);
  }, [activeClip?.id, activeMedia?.playbackPath, card.id, clips, request, seekTo]);

  useEffect(() => {
    if (!activeMedia?.playbackPath) return;
    const timer = setInterval(() => {
      const element = playback.current;
      const surface = canvas.current;
      const ctx = surface?.getContext("2d");
      if (!element || !surface || !ctx || duration < 1) return;
      const signal = audio.current;
      if (signal && !element.paused) {
        signal.analyser.getFloatTimeDomainData(signal.samples);
        const peak = signal.samples.reduce((max, sample) => Math.max(max, Math.abs(sample)), 0);
        const bin = Math.min(bars - 1, Math.floor(element.currentTime * 1000 / duration * bars));
        peaks.current[bin] = Math.max(peaks.current[bin], peak);
      }
      const active = getComputedStyle(surface).color;
      ctx.clearRect(0, 0, surface.width, surface.height);
      peaks.current.forEach((peak, i) => {
        if (!peak) return;
        const height = Math.max(2, peak * surface.height);
        ctx.fillStyle = active;
        ctx.globalAlpha = i / bars < element.currentTime * 1000 / duration ? 0.8 : 0.35;
        ctx.fillRect(i * 4, (surface.height - height) / 2, 3, height);
      });
    }, 60);
    return () => clearInterval(timer);
  }, [activeMedia?.playbackPath, duration]);

  function beginMeter() {
    const element = playback.current;
    if (!element) return;
    if (!audio.current) {
      let context: AudioContext | undefined;
      try {
        context = new AudioContext();
        const analyser = context.createAnalyser();
        analyser.fftSize = 1024;
        context.createMediaElementSource(element).connect(analyser);
        analyser.connect(context.destination);
        audio.current = { context, analyser, samples: new Float32Array(analyser.fftSize) };
      } catch {
        void context?.close().catch(() => {});
      }
    }
    void audio.current?.context.resume().catch(() => {});
  }

  async function revealClip() {
    if (!activeClip) return;
    setActionError(null);
    try {
      await tauriApi.openLocalStorage({
        meetingId: card.id,
        recordingId: isPersistedClip ? activeClip.id : null,
      });
    } catch (error) {
      setActionError(normalizeIpcError(error));
    }
  }

  async function removeActiveClip() {
    if (!activeClip || !isPersistedClip || locked || deleting) return;
    const message = t.mediaPlayer.deleteRecordingConfirm.replace("{n}", String(activeIndex + 1));
    if (!window.confirm(message)) return;
    setDeleting(true);
    setActionError(null);
    try {
      const updated = await tauriApi.deleteRecording({ meetingId: card.id, id: activeClip.id });
      useMeetingStore.getState().applyMeeting(updated);
    } catch (error) {
      setActionError(normalizeIpcError(error));
    } finally {
      setDeleting(false);
    }
  }

  const elementRef = useCallback((element: HTMLMediaElement | null) => {
    playback.current = element;
    if (element) {
      element.playbackRate = speed;
      element.volume = volume;
    }
  }, [speed, volume]);

  if (!activeClip || !activeMedia) return null;

  const visibleBookmarks = bookmarks.filter((bookmark) =>
    !bookmark.recordingId || bookmark.recordingId === activeClip.id);
  const PlayerElement = activeMedia.mime === "video/webm" ? "video" : "audio";
  const srcUrl = activeMedia.playbackPath
    ? (isTauri() ? convertFileSrc(activeMedia.playbackPath) : activeMedia.playbackPath)
    : undefined;

  return (
    <section className="player-panel" aria-label={t.mediaPlayer.title}>
      <div className="player-clips-bar">
        <div className="player-clip-pills" role="tablist" aria-label={t.mediaPlayer.title}>
          {clips.map((clip, index) => {
            const label = t.mediaPlayer.recordingNumber.replace("{n}", String(index + 1));
            const clipHasWhisper = transcribedIds.has(clip.id);
            return (
              <button
                key={clip.id}
                type="button"
                role="tab"
                className="clip-pill"
                aria-selected={clip.id === activeClip.id}
                title={clipHasWhisper ? `${label} · ${t.mediaPlayer.transcribed}` : label}
                onClick={() => {
                  pending.current = null;
                  setSelectedClipId(clip.id);
                }}
              >
                <ClipIcon mode={clip.recordingMode} />
                <span>#{index + 1}</span>
                <span className="clip-pill-duration">{formatDuration(clip.durationMs, language)}</span>
                {clipHasWhisper && <span className="status-dot" data-status="synced" aria-hidden="true" />}
              </button>
            );
          })}
        </div>
        <div className="player-clip-actions">
          {activeMedia.playbackPath && (
            <button type="button" className="icon-button" aria-label={t.mediaPlayer.revealRecording}
              title={t.mediaPlayer.revealRecording} onClick={() => void revealClip()}>
              <FolderOpen size={14} aria-hidden="true" />
            </button>
          )}
          {isPersistedClip && (
            <button type="button" className="icon-button delete-meeting" disabled={locked || deleting}
              aria-label={t.mediaPlayer.deleteRecording} title={t.mediaPlayer.deleteRecording}
              onClick={() => void removeActiveClip()}>
              <Trash2 size={14} aria-hidden="true" />
            </button>
          )}
          {onAddRecording && (
            <button type="button" className="ghost-button compact-add-recording" disabled={locked || deleting}
              onClick={onAddRecording}>
              <Plus size={14} aria-hidden="true" />
              <span>{t.mediaPlayer.addRecording}</span>
            </button>
          )}
        </div>
      </div>

      {actionError && <p role="alert" className="error-text">{formatIpcError(actionError, t, language)}</p>}

      {!activeMedia.playbackPath ? (
        <p className="workspace-hint" role="status">{t.mediaPlayer.unavailable}</p>
      ) : (
        <>
          <PlayerElement
            key={activeClip.id}
            ref={elementRef}
            crossOrigin="anonymous"
            className={PlayerElement === "video" && showVideo ? "recorded-video" : "sr-only"}
            src={srcUrl}
            preload="metadata"
            aria-label={t.mediaPlayer.recordingNumber.replace("{n}", String(activeIndex + 1))}
            onLoadedMetadata={(event) => {
              const actual = event.currentTarget.duration * 1000;
              if (Number.isFinite(actual) && actual > 0) setDuration(actual);
              if (pending.current) {
                const target = pending.current;
                pending.current = null;
                seekTo(target.ms, target.play);
              }
            }}
            onTimeUpdate={(event) => {
              const ms = event.currentTarget.currentTime * 1000;
              setPosition(ms);
              usePlaybackStore.getState().setPosition(card.id, ms, activeClip.id);
            }}
            onPlay={() => { setPaused(false); beginMeter(); }}
            onPause={() => setPaused(true)}
            onEnded={() => setPaused(true)}
            onError={() => setFailed(true)}
          />
          {failed && <p role="alert" className="error-text">{t.mediaPlayer.unavailable}</p>}
          <div className="player-controls">
            <button type="button" className="primary-button player-play" disabled={failed}
              aria-label={paused ? t.mediaPlayer.play : t.mediaPlayer.pause}
              onClick={() => {
                const element = playback.current;
                if (!element) return;
                if (element.paused) {
                  beginMeter();
                  void element.play().catch(() => setFailed(true));
                } else element.pause();
              }}>
              {paused ? <Play size={14} aria-hidden="true" /> : <Pause size={14} aria-hidden="true" />}
            </button>
            <button type="button" className="ghost-button" aria-label={t.mediaPlayer.back} title={t.mediaPlayer.back}
              onClick={() => seekTo((playback.current?.currentTime ?? 0) * 1000 - 10000, false)}>
              <RotateCcw size={14} aria-hidden="true" /><span aria-hidden="true">10</span>
            </button>
            <button type="button" className="ghost-button" aria-label={t.mediaPlayer.forward} title={t.mediaPlayer.forward}
              onClick={() => seekTo((playback.current?.currentTime ?? 0) * 1000 + 10000, false)}>
              <RotateCw size={14} aria-hidden="true" /><span aria-hidden="true">10</span>
            </button>
            <output className="elapsed">{formatDuration(position, language)} / {formatDuration(duration, language)}</output>
            <select aria-label={t.mediaPlayer.speed} value={speed} onChange={(event) => {
              const value = Number(event.currentTarget.value);
              if (playback.current) playback.current.playbackRate = value;
              setSpeed(value);
            }}>
              {speeds.map((value) => (
                <option key={value} value={value}>{new Intl.NumberFormat(language).format(value)}×</option>
              ))}
            </select>
            <label className="player-volume"><Volume2 size={14} aria-hidden="true" />
              <input type="range" min="0" max="1" step="0.01" value={volume} aria-label={t.recorder.volume}
                onChange={(event) => {
                  const value = event.currentTarget.valueAsNumber;
                  if (playback.current) playback.current.volume = value;
                  setVolume(value);
                }} />
            </label>
            {PlayerElement === "video" && (
              <button type="button" className="ghost-button ml-auto" aria-pressed={showVideo}
                onClick={() => setShowVideo((value) => !value)}>
                {showVideo ? <EyeOff size={14} aria-hidden="true" /> : <Eye size={14} aria-hidden="true" />}
                <span>{showVideo ? t.mediaPlayer.hideVideo : t.mediaPlayer.showVideo}</span>
              </button>
            )}
          </div>
          <div className="player-timeline">
            <canvas ref={canvas} width={bars * 4} height={28} role="img" aria-label={t.mediaPlayer.waveform} />
            <input type="range" min="0" max={Math.max(1, duration)} step="1" value={Math.min(duration, position)}
              aria-label={t.mediaPlayer.seek} aria-valuetext={formatDuration(position, language)}
              onChange={(event) => seekTo(event.currentTarget.valueAsNumber, false)} />
            <div className="timeline-markers">
              {visibleBookmarks.map((bookmark) => {
                const time = formatDuration(bookmark.timestampMs, language);
                return <button className="timeline-marker" type="button" key={bookmark.id}
                  style={{ left: Math.max(0, Math.min(100, bookmark.timestampMs / Math.max(1, duration) * 100)) + "%" }}
                  title={bookmark.label ? time + " · " + bookmark.label : time}
                  aria-label={t.bookmarks.title + " · " + time + (bookmark.label ? " · " + bookmark.label : "")}
                  onClick={() => seekTo(bookmark.timestampMs, true)} />;
              })}
            </div>
          </div>
        </>
      )}
    </section>
  );
}
