import { convertFileSrc } from "@tauri-apps/api/core";
import { Pause, Play, RotateCcw, RotateCw, Volume2 } from "lucide-react";
import { useCallback, useEffect, useRef, useState } from "react";
import { useTranslation } from "../i18n";
import { formatDuration } from "../lib/format";
import { usePlaybackStore } from "../store/usePlaybackStore";
import type { Meeting } from "../types/meeting";

const speeds = [1, 1.25, 1.5, 2];
const bars = 128;

export function MediaPlayer({ meeting }: { meeting: Meeting }) {
  const { t, language } = useTranslation();
  const { media, card, bookmarks } = meeting;
  const playback = useRef<HTMLMediaElement | null>(null);
  const canvas = useRef<HTMLCanvasElement>(null);
  const audio = useRef<{ context: AudioContext; analyser: AnalyserNode; samples: Float32Array<ArrayBuffer> }>();
  const peaks = useRef(new Float32Array(bars));
  const pending = useRef<{ ms: number; play: boolean } | null>(null);
  const [position, setPosition] = useState(0);
  const [duration, setDuration] = useState(card.durationMs);
  const [paused, setPaused] = useState(true);
  const [speed, setSpeed] = useState(1);
  const [volume, setVolume] = useState(1);
  const [failed, setFailed] = useState(false);
  const request = usePlaybackStore((state) => state.request);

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
      usePlaybackStore.getState().setPosition(card.id, seconds * 1000);
      if (play) void element.play().catch(() => {});
    } catch {
      setFailed(true);
    }
  }, [card.id, duration]);

  useEffect(() => {
    if (!media?.playbackPath || request?.meetingId !== card.id) return;
    seekTo(request.ms);
    usePlaybackStore.setState((state) => state.request === request ? { request: null } : state);
  }, [card.id, media?.playbackPath, request, seekTo]);

  useEffect(() => {
    usePlaybackStore.getState().setPosition(card.id, 0);
    return () => { void audio.current?.context.close().catch(() => {}); };
  }, [card.id]);

  useEffect(() => {
    if (!media?.playbackPath) return;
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
  }, [duration, media?.playbackPath]);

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

  const elementRef = useCallback((element: HTMLMediaElement | null) => { playback.current = element; }, []);
  if (!media) return null;
  if (!media.playbackPath) return <p className="meeting-panel" role="status">{t.mediaPlayer.unavailable}</p>;

  const PlayerElement = media.mime === "video/webm" ? "video" : "audio";

  return (
    <section className="meeting-panel player-panel" aria-label={t.mediaPlayer.title}>
      <h2>{t.mediaPlayer.title}</h2>
      <PlayerElement ref={elementRef} crossOrigin="anonymous"
        className={PlayerElement === "video" ? "recorded-video" : "sr-only"}
        src={convertFileSrc(media.playbackPath)} preload="metadata" aria-label={t.mediaPlayer.title}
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
          usePlaybackStore.getState().setPosition(card.id, ms);
        }}
        onPlay={() => { setPaused(false); beginMeter(); }}
        onPause={() => setPaused(true)} onEnded={() => setPaused(true)} onError={() => setFailed(true)} />
      {failed && <p role="alert" className="error-text">{t.mediaPlayer.unavailable}</p>}
      <div className="player-controls">
        <button type="button" className="primary-button player-play" disabled={failed} aria-label={paused ? t.mediaPlayer.play : t.mediaPlayer.pause}
          onClick={() => {
            const element = playback.current;
            if (!element) return;
            if (element.paused) {
              beginMeter();
              void element.play().catch(() => setFailed(true));
            } else element.pause();
          }}>{paused ? <Play size={16} aria-hidden="true" /> : <Pause size={16} aria-hidden="true" />}</button>
        <button type="button" className="tool-button" aria-label={t.mediaPlayer.back} title={t.mediaPlayer.back}
          onClick={() => seekTo((playback.current?.currentTime ?? 0) * 1000 - 10000, false)}>
          <RotateCcw size={15} aria-hidden="true" /><span aria-hidden="true">10</span>
        </button>
        <button type="button" className="tool-button" aria-label={t.mediaPlayer.forward} title={t.mediaPlayer.forward}
          onClick={() => seekTo((playback.current?.currentTime ?? 0) * 1000 + 10000, false)}>
          <RotateCw size={15} aria-hidden="true" /><span aria-hidden="true">10</span>
        </button>
        <output className="elapsed">{formatDuration(position, language)} / {formatDuration(duration, language)}</output>
        <select aria-label={t.mediaPlayer.speed} value={speed} onChange={(event) => {
          const value = Number(event.currentTarget.value);
          if (playback.current) playback.current.playbackRate = value;
          setSpeed(value);
        }}>
          {speeds.map((value) => <option key={value} value={value}>{new Intl.NumberFormat(language).format(value)}×</option>)}
        </select>
        <label className="player-volume"><Volume2 size={16} aria-hidden="true" />
          <input type="range" min="0" max="1" step="0.01" value={volume} aria-label={t.recorder.volume}
            onChange={(event) => {
              const value = event.currentTarget.valueAsNumber;
              if (playback.current) playback.current.volume = value;
              setVolume(value);
            }} />
        </label>
      </div>
      <div className="player-timeline">
        <canvas ref={canvas} width={bars * 4} height={32} role="img" aria-label={t.mediaPlayer.waveform} />
        <input type="range" min="0" max={Math.max(1, duration)} step="1" value={Math.min(duration, position)}
          aria-label={t.mediaPlayer.seek} aria-valuetext={formatDuration(position, language)}
          onChange={(event) => seekTo(event.currentTarget.valueAsNumber, false)} />
        <div className="timeline-markers">
          {bookmarks.map((bookmark) => {
            const time = formatDuration(bookmark.timestampMs, language);
            return <button className="timeline-marker" type="button" key={bookmark.id}
              style={{ left: Math.max(0, Math.min(100, bookmark.timestampMs / Math.max(1, duration) * 100)) + "%" }}
              title={bookmark.label ? time + " · " + bookmark.label : time}
              aria-label={t.bookmarks.title + " · " + time + (bookmark.label ? " · " + bookmark.label : "")}
              onClick={() => seekTo(bookmark.timestampMs)} />;
          })}
        </div>
      </div>
    </section>
  );
}

