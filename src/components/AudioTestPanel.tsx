import { Mic, Square, Volume2 } from "lucide-react";
import { useEffect, useRef, useState } from "react";
import { useTranslation } from "../i18n";
import type { TranslationSchema } from "../i18n/types";
import { useRecorder } from "../services/recorderService";

type TestKind = "microphone" | "speaker";
type Message = keyof TranslationSchema["audioTest"];

export function AudioTestPanel() {
  const { t } = useTranslation();
  const recording = useRecorder((state) => state.status !== "idle");
  const active = useRef<AbortController>();
  const [test, setTest] = useState<TestKind>();
  const [message, setMessage] = useState<Message>();
  const [level, setLevel] = useState(0);

  useEffect(() => () => active.current?.abort(), []);

  function stop(result?: Message) {
    active.current?.abort();
    active.current = undefined;
    setTest(undefined);
    setMessage(result);
    setLevel(0);
  }

  async function run(kind: TestKind) {
    if (active.current || recording) return;
    const controller = new AbortController();
    const { signal } = controller;
    active.current = controller;
    setTest(kind);
    setMessage(kind === "microphone" ? "micWaiting" : "speakerPlaying");

    const finish = (result: Message) => { if (!signal.aborted) stop(result); };
    let context: AudioContext | undefined;
    let stream: MediaStream | undefined;
    let meter: ReturnType<typeof setInterval> | undefined;
    const deadline = setTimeout(() => finish(kind === "microphone" ? "micTimeout" : "speakerFailed"),
      kind === "microphone" ? 15_000 : 4_000);
    signal.addEventListener("abort", () => {
      clearTimeout(deadline);
      clearInterval(meter);
      stream?.getTracks().forEach((track) => track.stop());
      void context?.close().catch(() => {});
    }, { once: true });

    try {
      if (kind === "microphone" && !navigator.mediaDevices?.getUserMedia) {
        finish("micMissing");
        return;
      }
      context = new AudioContext();
      if (kind === "speaker") {
        await context.resume();
        if (signal.aborted) return;

        const tone = context.createOscillator();
        const gain = context.createGain();
        const start = context.currentTime;
        tone.frequency.value = 660;
        gain.gain.setValueAtTime(0, start);
        gain.gain.linearRampToValueAtTime(0.1, start + 0.04);
        gain.gain.setValueAtTime(0.1, start + 0.7);
        gain.gain.linearRampToValueAtTime(0, start + 0.85);
        tone.connect(gain).connect(context.destination);
        tone.onended = () => finish("speakerFinished");
        tone.start(start);
        tone.stop(start + 0.85);
        return;
      }

      const input = navigator.mediaDevices.getUserMedia({ audio: true, video: false }).then((candidate) => {
        if (signal.aborted) candidate.getTracks().forEach((track) => track.stop());
        else stream = candidate;
        return candidate;
      });
      const [source] = await Promise.all([input, context.resume()]);
      if (signal.aborted) return;
      const track = source.getAudioTracks().find((item) => item.readyState === "live");
      if (!track) {
        finish("micMissing");
        return;
      }

      const analyser = context.createAnalyser();
      analyser.fftSize = 1024;
      context.createMediaStreamSource(source).connect(analyser);
      const samples = new Float32Array(analyser.fftSize);
      track.addEventListener("ended", () => finish("micEnded"), { once: true, signal });
      clearTimeout(deadline);
      setMessage("micListening");
      meter = setInterval(() => {
        analyser.getFloatTimeDomainData(samples);
        const peak = samples.reduce((maximum, sample) => Math.max(maximum, Math.abs(sample)), 0);
        setLevel(Math.min(1, peak));
      }, 60);
    } catch (error) {
      const name = error instanceof DOMException ? error.name : "";
      if (kind === "speaker") finish("speakerFailed");
      else if (name === "NotAllowedError" || name === "SecurityError") finish("micDenied");
      else if (name === "NotFoundError") finish("micMissing");
      else finish("micFailed");
    }
  }

  const copy = t.audioTest;
  return <section className="phase-panel" aria-labelledby="audio-test-heading">
    <h3 id="audio-test-heading">{copy.title}</h3>
    <div className="phase-actions">
      <button type="button" className="secondary-button" disabled={recording || !!test}
        onClick={() => void run("microphone")}><Mic size={16} aria-hidden="true" />{copy.testMic}</button>
      <button type="button" className="secondary-button" disabled={recording || !!test}
        onClick={() => void run("speaker")}><Volume2 size={16} aria-hidden="true" />{copy.testSpeaker}</button>
      {test && <button type="button" className="tool-button" onClick={() => stop()}>
        <Square size={14} aria-hidden="true" />{copy.stop}
      </button>}
    </div>
    <div className="input-level">
      <meter min="0" max="1" value={level} aria-label={copy.micLevel} />
    </div>
    <p className="audio-test-status" role="status">{copy[recording ? "recording" : message ?? "instructions"]}</p>
  </section>;
}
