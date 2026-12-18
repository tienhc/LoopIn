import type { ErrorDetails, ErrorKey, IpcError, MediaMime } from "../../src/types/meeting";

export function ipcError(
  messageKey: ErrorKey,
  retryable = false,
  details: ErrorDetails | null = null,
): IpcError {
  return { messageKey, retryable, details };
}

export function downsampleTo16kInt16(input: Float32Array, inputSampleRate: number): Int16Array {
  if (input.length === 0 || !Number.isFinite(inputSampleRate) || inputSampleRate <= 0) {
    return new Int16Array(0);
  }
  const targetRate = 16_000;
  if (Math.round(inputSampleRate) === targetRate) {
    const out = new Int16Array(input.length);
    for (let i = 0; i < input.length; i++) {
      const s = Math.max(-1, Math.min(1, input[i]));
      out[i] = s < 0 ? Math.round(s * 0x8000) : Math.round(s * 0x7fff);
    }
    return out;
  }
  const ratio = inputSampleRate / targetRate;
  const outLen = Math.max(1, Math.floor(input.length / ratio));
  const out = new Int16Array(outLen);
  for (let i = 0; i < outLen; i++) {
    const start = Math.floor(i * ratio);
    const end = Math.min(input.length, Math.max(start + 1, Math.floor((i + 1) * ratio)));
    let sum = 0;
    for (let j = start; j < end; j++) {
      sum += input[j];
    }
    const sample = Math.max(-1, Math.min(1, sum / (end - start)));
    out[i] = sample < 0 ? Math.round(sample * 0x8000) : Math.round(sample * 0x7fff);
  }
  return out;
}

export function computeRms(samples: Int16Array): number {
  if (samples.length === 0) return 0;
  let sumSq = 0;
  for (let i = 0; i < samples.length; i++) {
    const norm = samples[i] / 32_768;
    sumSq += norm * norm;
  }
  return Math.sqrt(sumSq / samples.length);
}

export function encodeWav16kMono(samples: Int16Array): Uint8Array<ArrayBuffer> {
  const dataBytes = samples.length * 2;
  const buffer = new ArrayBuffer(44 + dataBytes);
  const view = new DataView(buffer);
  const writeAscii = (offset: number, text: string) => {
    for (let i = 0; i < text.length; i++) {
      view.setUint8(offset + i, text.charCodeAt(i));
    }
  };
  writeAscii(0, "RIFF");
  view.setUint32(4, 36 + dataBytes, true);
  writeAscii(8, "WAVE");
  writeAscii(12, "fmt ");
  view.setUint32(16, 16, true); // PCM chunk size
  view.setUint16(20, 1, true); // PCM format
  view.setUint16(22, 1, true); // mono
  view.setUint32(24, 16_000, true); // sample rate
  view.setUint32(28, 32_000, true); // byte rate
  view.setUint16(32, 2, true); // block align
  view.setUint16(34, 16, true); // bits per sample
  writeAscii(36, "data");
  view.setUint32(40, dataBytes, true);
  const pcm = new Int16Array(buffer, 44, samples.length);
  pcm.set(samples);
  return new Uint8Array(buffer);
}

function getAudioContextCtor(): typeof AudioContext | null {
  const w = window as unknown as { AudioContext?: typeof AudioContext; webkitAudioContext?: typeof AudioContext };
  return w.AudioContext ?? w.webkitAudioContext ?? null;
}

export async function decodeAndChunkAudioToWav(
  blob: Blob,
  chunkDurationSec = 300,
): Promise<Array<{ bytes: Uint8Array<ArrayBuffer>; offsetMs: number; durationMs: number }>> {
  const Ctor = getAudioContextCtor();
  if (!Ctor) throw ipcError("unsupported_media");
  const ctx = new Ctor();
  try {
    const buffer = await blob.arrayBuffer();
    const decoded = await ctx.decodeAudioData(buffer.slice(0));
    const len = decoded.length;
    if (len === 0) throw ipcError("empty_recording");
    const channels = decoded.numberOfChannels;
    const mono = new Float32Array(len);
    for (let ch = 0; ch < channels; ch++) {
      const data = decoded.getChannelData(ch);
      for (let i = 0; i < len; i++) {
        mono[i] += data[i] / channels;
      }
    }
    const samples16k = downsampleTo16kInt16(mono, decoded.sampleRate);
    if (samples16k.length === 0) throw ipcError("empty_recording");
    const chunkSamples = Math.max(16_000, Math.round(chunkDurationSec * 16_000));
    const chunks: Array<{ bytes: Uint8Array<ArrayBuffer>; offsetMs: number; durationMs: number }> = [];
    for (let start = 0; start < samples16k.length; start += chunkSamples) {
      const end = Math.min(samples16k.length, start + chunkSamples);
      const slice = samples16k.subarray(start, end);
      const offsetMs = Math.round((start / 16_000) * 1000);
      const durationMs = Math.max(1, Math.round(((end - start) / 16_000) * 1000));
      chunks.push({ bytes: encodeWav16kMono(slice), offsetMs, durationMs });
    }
    return chunks;
  } catch (error) {
    if (typeof error === "object" && error !== null && "messageKey" in error) throw error;
    throw ipcError("unsupported_media");
  } finally {
    await ctx.close().catch(() => {});
  }
}

export async function probeBlobDurationMs(blob: Blob, fallbackMs = 0): Promise<number> {
  if (blob.size > 0 && blob.size <= 30_000_000) {
    const Ctor = getAudioContextCtor();
    if (Ctor) {
      const ctx = new Ctor();
      try {
        const buffer = await blob.arrayBuffer();
        const decoded = await ctx.decodeAudioData(buffer.slice(0));
        if (Number.isFinite(decoded.duration) && decoded.duration > 0) {
          return Math.round(decoded.duration * 1000);
        }
      } catch {
        // Fallback to HTMLMediaElement metadata probe below.
      } finally {
        await ctx.close().catch(() => {});
      }
    }
  }

  return await new Promise<number>((resolve) => {
    const url = URL.createObjectURL(blob);
    const isVideo = blob.type.startsWith("video/");
    const el = document.createElement(isVideo ? "video" : "audio");
    let settled = false;
    const finish = (ms: number) => {
      if (settled) return;
      settled = true;
      clearTimeout(timer);
      el.removeAttribute("src");
      el.load();
      URL.revokeObjectURL(url);
      resolve(Math.max(0, Math.round(ms)));
    };
    const timer = setTimeout(() => finish(fallbackMs), 4_000);
    el.preload = "metadata";
    el.onloadedmetadata = () => {
      const dur = el.duration;
      finish(Number.isFinite(dur) && dur > 0 ? dur * 1000 : fallbackMs);
    };
    el.onerror = () => finish(fallbackMs);
    el.src = url;
  });
}

export function bytesToBase64(bytes: Uint8Array): string {
  const chunkSize = 0x8000;
  const parts: string[] = [];
  for (let i = 0; i < bytes.length; i += chunkSize) {
    const slice = bytes.subarray(i, Math.min(i + chunkSize, bytes.length));
    parts.push(String.fromCharCode(...slice));
  }
  return btoa(parts.join(""));
}

export async function sha256Hex(data: Blob | Uint8Array): Promise<string> {
  let buf: ArrayBuffer;
  if (data instanceof Blob) {
    buf = await data.arrayBuffer();
  } else {
    buf = new Uint8Array(data).buffer;
  }
  const digest = await crypto.subtle.digest("SHA-256", buf);
  const view = new Uint8Array(digest);
  let out = "";
  for (let i = 0; i < view.length; i++) {
    out += view[i].toString(16).padStart(2, "0");
  }
  return out;
}

export function detectImageExt(bytes: Uint8Array): "png" | "jpg" | "gif" | "webp" | null {
  if (
    bytes.length >= 8
    && bytes[0] === 0x89 && bytes[1] === 0x50 && bytes[2] === 0x4e && bytes[3] === 0x47
    && bytes[4] === 0x0d && bytes[5] === 0x0a && bytes[6] === 0x1a && bytes[7] === 0x0a
  ) {
    return "png";
  }
  if (bytes.length >= 3 && bytes[0] === 0xff && bytes[1] === 0xd8 && bytes[2] === 0xff) {
    return "jpg";
  }
  if (
    bytes.length >= 6
    && bytes[0] === 0x47 && bytes[1] === 0x49 && bytes[2] === 0x46 && bytes[3] === 0x38
    && (bytes[4] === 0x37 || bytes[4] === 0x39) && bytes[5] === 0x61
  ) {
    return "gif";
  }
  if (
    bytes.length >= 12
    && bytes[0] === 0x52 && bytes[1] === 0x49 && bytes[2] === 0x46 && bytes[3] === 0x46
    && bytes[8] === 0x57 && bytes[9] === 0x45 && bytes[10] === 0x42 && bytes[11] === 0x50
  ) {
    return "webp";
  }
  return null;
}

export function detectAudioMime(file: File): MediaMime | null {
  const baseType = file.type.split(";")[0].trim().toLowerCase();
  if (baseType === "audio/mpeg" || baseType === "audio/mp3") return "audio/mpeg";
  if (baseType === "audio/mp4" || baseType === "audio/m4a" || baseType === "audio/x-m4a" || baseType === "audio/aac") {
    return "audio/mp4";
  }
  if (baseType === "audio/wav" || baseType === "audio/x-wav" || baseType === "audio/wave") return "audio/wav";
  if (baseType === "audio/webm") return "audio/webm";
  if (baseType === "video/webm") return "video/webm";
  if (baseType === "video/mp4" || baseType === "video/x-m4v") return "video/mp4";
  if (baseType === "video/quicktime") return "video/quicktime";

  const ext = file.name.split(".").pop()?.toLowerCase() ?? "";
  if (ext === "mp3") return "audio/mpeg";
  if (ext === "m4a") return "audio/mp4";
  if (ext === "mp4") return "video/mp4";
  if (ext === "mov") return "video/quicktime";
  if (ext === "wav") return "audio/wav";
  if (ext === "webm") return "audio/webm";
  return null;
}

export function mimeExtension(mime: MediaMime): string {
  switch (mime) {
    case "video/webm":
    case "audio/webm":
      return "webm";
    case "video/mp4":
      return "mp4";
    case "video/quicktime":
      return "mov";
    case "audio/wav":
      return "wav";
    case "audio/mpeg":
      return "mp3";
    case "audio/mp4":
      return "m4a";
  }
}
