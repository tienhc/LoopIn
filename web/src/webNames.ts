import { ipcError } from "./webAudio";

const UUID_V4_RE = /^[0-9a-f]{8}-[0-9a-f]{4}-4[0-9a-f]{3}-[89ab][0-9a-f]{3}-[0-9a-f]{12}$/;
const RESERVED_DEVICE_RE = /^(?:CON|PRN|AUX|NUL|CONIN\$|CONOUT\$|(?:COM|LPT)[1-9¹²³])$/;
const COMBINING_MARK_RE = /\p{M}/u;

export function isUuidV4(value: string): boolean {
  return UUID_V4_RE.test(value);
}

function splitGraphemes(text: string): string[] {
  const SegmenterCtor = (Intl as unknown as { Segmenter?: new (loc?: string, opts?: { granularity: string }) => { segment: (input: string) => Iterable<{ segment: string }> } }).Segmenter;
  if (SegmenterCtor) {
    const segmenter = new SegmenterCtor(undefined, { granularity: "grapheme" });
    return Array.from(segmenter.segment(text), (item) => item.segment);
  }
  return Array.from(text);
}

export function sanitizeComponent(title: string, max = 80): string {
  let cleaned = "";
  for (const ch of title.normalize("NFC")) {
    const code = ch.charCodeAt(0);
    if (/\s/.test(ch)) {
      cleaned += " ";
    } else if (code < 0x20 || code === 0x7f || '<>:"/\\|?*'.includes(ch)) {
      cleaned += "_";
    } else {
      cleaned += ch;
    }
  }
  const collapsed = cleaned.trim().split(/\s+/).filter(Boolean).join(" ");
  let used = 0;
  let output = "";
  const limit = Math.max(0, max - 1);
  for (const cluster of splitGraphemes(collapsed)) {
    used += cluster.length;
    if (used > limit) break;
    output += cluster;
  }
  output = output.replace(/[ .]+$/, "");
  if (!output) return "meeting";
  const dotIdx = output.indexOf(".");
  const stem = (dotIdx === -1 ? output : output.slice(0, dotIdx)).trimEnd().toUpperCase();
  if (RESERVED_DEVICE_RE.test(stem)) {
    output = `_${output}`;
  }
  return output;
}

export function sanitizeFolderName(title: string): string {
  return sanitizeComponent(title, 80);
}

export function meetingDate(createdAt: number): string {
  const date = new Date(Number.isFinite(createdAt) ? createdAt : 0);
  if (Number.isNaN(date.getTime())) return "1970-01-01";
  const y = date.getUTCFullYear();
  const m = String(date.getUTCMonth() + 1).padStart(2, "0");
  const d = String(date.getUTCDate()).padStart(2, "0");
  return `${y}-${m}-${d}`;
}

export function normalizeSearch(value: string): string {
  const collapsed = value.trim().split(/\s+/).filter(Boolean).join(" ");
  const lowered = collapsed.normalize("NFKC").toLowerCase().normalize("NFKD");
  let followsLatin = false;
  let out = "";
  for (const ch of lowered) {
    if (COMBINING_MARK_RE.test(ch)) {
      if (!followsLatin) out += ch;
      continue;
    }
    const mapped = ch === "đ" ? "d" : ch;
    followsLatin = /^[a-z]$/.test(mapped);
    out += mapped;
  }
  return out.normalize("NFC");
}

export function normalizeTags(tags: string[]): string[] {
  if (tags.length > 32) throw ipcError("invalid_input");
  const seen = new Set<string>();
  const result: string[] = [];
  for (const raw of tags) {
    const trimmed = raw.trim();
    if (!trimmed || trimmed.includes("\0") || Array.from(trimmed).length > 64) {
      throw ipcError("invalid_input");
    }
    const nfc = trimmed.normalize("NFC");
    if (!seen.has(nfc)) {
      seen.add(nfc);
      result.push(trimmed);
    }
  }
  return result;
}
