import { en } from "../../src/i18n/en";
import minutesCopy from "../../src/i18n/minutes.json";
import { phase5 } from "../../src/i18n/phase5";
import type { TranslationSchema } from "../../src/i18n/types";
import type { tauriApi as DesktopApi } from "../../src/services/tauriApi";
import { emptyHudSnapshot } from "../../src/lib/hudSnapshot";
import type {
  ChunkAck, ChunkHeaders, ErrorKey, ExportInput, ExportResult, FinalizeScreenInput,
  IpcError, LiveChunkHeaders, LiveWasapiInput, LiveWasapiResult, Meeting, MeetingRef,
  OpenStorageInput, RecoveryEntry, RecordingSession, SavedRecording, SessionRef,
  StartScreenInput, StartWasapiInput, StorageInfo, TranscriptSegment, UiLanguage, WasapiStarted,
} from "../../src/types/meeting";
import { webAi, webKeys } from "./webAi";
import { detectAudioMime, ipcError, mimeExtension, probeBlobDurationMs } from "./webAudio";
import { webAuth } from "./webAuth";
import { webCopy } from "./webCopy";
import { webDb } from "./webDb";
import { webDrive } from "./webDrive";
import { isUuidV4, meetingDate, sanitizeFolderName } from "./webNames";

export function normalizeIpcError(error: unknown): IpcError {
  const fallback: IpcError = { messageKey: "internal", retryable: false, details: null };
  if (typeof error !== "object" || error === null) return fallback;

  const { messageKey, retryable, details } = error as Partial<IpcError>;
  if (
    typeof messageKey !== "string"
    || !Object.hasOwn(en.errors, messageKey)
    || typeof retryable !== "boolean"
  ) {
    return fallback;
  }
  if (messageKey === "out_of_order") {
    if (
      details?.kind !== "sequence"
      || !Number.isSafeInteger(details.expectedSequence)
      || details.expectedSequence < 0
      || details.expectedSequence > 0xffffffff
    ) {
      return fallback;
    }
    return { messageKey, retryable, details: { kind: "sequence", expectedSequence: details.expectedSequence } };
  }
  if (messageKey === "limit_exceeded") {
    if (details?.kind !== "limit" || !Number.isSafeInteger(details.max) || details.max < 0) {
      return fallback;
    }
    return { messageKey, retryable, details: { kind: "limit", max: details.max } };
  }
  return details === null ? { messageKey: messageKey as ErrorKey, retryable, details: null } : fallback;
}

function resolveLocaleLang(locale: string): UiLanguage {
  const primary = locale.toLowerCase().split(/[-_]/)[0];
  if (primary === "en") return "en";
  if (primary === "ja") return "ja";
  return "vi";
}

export function formatIpcError(error: unknown, t: TranslationSchema, locale: string): string {
  const { messageKey, details } = normalizeIpcError(error);
  if (messageKey === "google_setup_required") {
    return webCopy[resolveLocaleLang(locale)].googleSetupRequired;
  }
  const message = t.errors[messageKey];
  const number = new Intl.NumberFormat(locale);
  if (details?.kind === "sequence") return message.replace("{expectedSequence}", number.format(details.expectedSequence));
  if (details?.kind === "limit") return message.replace("{max}", number.format(details.max));
  return message;
}

export function formatLiveSpeechError(
  error: IpcError,
  t: TranslationSchema,
  locale: UiLanguage,
  signedIn: boolean,
): string {
  if (error.messageKey === "reauth_required" && signedIn) {
    return phase5[locale].googleAiNeedsReauth;
  }
  if (error.messageKey === "capture_unavailable") {
    return t.transcript.unavailable;
  }
  return formatIpcError(error, t, locale);
}

// IMPORTANT: Call immediately on the user-gesture call stack before any await (required on iOS Safari).
function pickBrowserFile(accept: string): Promise<File> {
  return new Promise<File>((resolve, reject) => {
    const input = document.createElement("input");
    input.type = "file";
    input.accept = accept;
    input.style.position = "fixed";
    input.style.left = "-9999px";
    input.style.opacity = "0";
    document.body.appendChild(input);

    let settled = false;
    let focusTimer: ReturnType<typeof setTimeout> | undefined;

    const cleanup = () => {
      clearTimeout(focusTimer);
      window.removeEventListener("focus", onWindowFocus);
      input.remove();
    };
    const finish = (cb: () => void) => {
      if (settled) return;
      settled = true;
      cleanup();
      cb();
    };
    const onWindowFocus = () => {
      focusTimer = setTimeout(() => {
        if (!settled && (!input.files || input.files.length === 0)) {
          finish(() => reject(ipcError("cancelled")));
        }
      }, 800);
    };

    input.addEventListener("change", () => {
      const file = input.files?.[0];
      if (file) finish(() => resolve(file));
      else finish(() => reject(ipcError("cancelled")));
    });
    input.addEventListener("cancel", () => {
      finish(() => reject(ipcError("cancelled")));
    });
    window.addEventListener("focus", onWindowFocus);

    try {
      input.click();
    } catch {
      finish(() => reject(ipcError("permission_denied")));
    }
  });
}

function triggerBlobDownload(blob: Blob, fileName: string): void {
  const url = URL.createObjectURL(blob);
  const anchor = document.createElement("a");
  anchor.href = url;
  anchor.download = fileName;
  anchor.style.display = "none";
  document.body.appendChild(anchor);
  anchor.click();
  anchor.remove();
  setTimeout(() => URL.revokeObjectURL(url), 10_000);
}

function formatExportTimestamp(ms: number): string {
  const seconds = Math.max(0, Math.floor(ms / 1000));
  const s = seconds % 60;
  const m = Math.floor(seconds / 60) % 60;
  const h = Math.floor(seconds / 3600);
  const pad = (n: number) => String(n).padStart(2, "0");
  return h > 0 ? `${pad(h)}:${pad(m)}:${pad(s)}` : `${pad(m)}:${pad(s)}`;
}

function markdownLiteral(value: string, markdown: boolean): string {
  if (!markdown) return value;
  return value.replace(/[\\`*_{}[\]()#+\-.!|&<>]/g, "\\$&");
}

function plainNotesFromMarkdown(markdown: string): string {
  return markdown
    .replace(/^#{1,6}\s+/gm, "")
    .replace(/^>\s?/gm, "")
    .replace(/```[\s\S]*?```/g, (block) => block.replace(/^```[^\n]*\n?|\n?```$/g, ""))
    .replace(/!\[([^\]]*)\]\([^)]+\)/g, "$1")
    .replace(/\[([^\]]+)\]\([^)]+\)/g, "$1")
    .replace(/(\*\*|__)(.*?)\1/g, "$2")
    .replace(/(\*|_)(.*?)\1/g, "$2")
    .replace(/~~(.*?)~~/g, "$1")
    .replace(/`([^`]+)`/g, "$1");
}

function renderExportText(meeting: Meeting, lang: UiLanguage, markdown: boolean): string {
  const copy = minutesCopy[lang];
  const literal = (value: string) => markdownLiteral(value, markdown);
  const heading = markdown ? "## " : "";
  const prefix = markdown ? "# " : "";
  const parts: string[] = [
    `${prefix}${literal(meeting.card.title)}\n\n`,
    `${copy.date}: ${meetingDate(meeting.card.createdAt)}\n`,
    `${copy.tags}: ${literal(meeting.card.tags.join(", "))}\n\n`,
  ];

  if (meeting.aiSummary) {
    parts.push(`${heading}${copy.executiveSummary}\n\n${literal(meeting.aiSummary.executiveSummary)}\n\n`);
    parts.push(`${heading}${copy.keyDecisions}\n\n`);
    for (const decision of meeting.aiSummary.keyDecisions) {
      parts.push(`- ${literal(decision)}\n`);
    }
    const recSummaries = meeting.aiSummary.recordingSummaries ?? [];
    if (recSummaries.length > 0) {
      parts.push(`\n${heading}${copy.recordingSummaries}\n\n`);
      for (const item of recSummaries) {
        const idx = meeting.recordings.findIndex((r) => r.id === item.recordingId);
        if (idx >= 0) {
          const label = copy.recordingLabel.replace("{n}", String(idx + 1));
          parts.push(`- ${markdown ? `**${literal(label)}**` : label}: ${literal(item.summary)}\n`);
        } else {
          parts.push(`- ${literal(item.summary)}\n`);
        }
      }
    }
    parts.push("\n");
  }

  parts.push(`${heading}${copy.actionItems}\n\n`);
  for (const item of meeting.actionItems) {
    const marker = item.completed ? "x" : " ";
    let line = `- [${marker}] ${literal(item.text)}`;
    if (item.assignee) line += ` · ${copy.assignee}: ${literal(item.assignee)}`;
    if (item.dueDate) line += ` · ${copy.dueDate}: ${item.dueDate}`;
    parts.push(`${line}\n`);
  }

  const notes = markdown ? meeting.notesMarkdown : plainNotesFromMarkdown(meeting.notesMarkdown);
  parts.push(`\n${heading}${copy.notes}\n\n${notes}\n\n`);
  parts.push(`${heading}${copy.bookmarks}\n\n`);
  for (const bm of meeting.bookmarks) {
    parts.push(`- [${formatExportTimestamp(bm.timestampMs)}] ${literal(bm.label ?? "")}\n`);
  }

  parts.push(`\n${heading}${copy.transcript}\n\n`);
  const showRecording = meeting.recordings.length > 1;
  let currentRec: string | null | undefined;
  for (const seg of meeting.transcriptSegments) {
    if (showRecording && (seg.recordingId ?? null) !== currentRec) {
      currentRec = seg.recordingId ?? null;
      const idx = currentRec ? meeting.recordings.findIndex((r) => r.id === currentRec) : -1;
      if (idx >= 0) {
        const label = copy.recordingLabel.replace("{n}", String(idx + 1));
        parts.push(`${markdown ? "### " : ""}${literal(label)}\n\n`);
      }
    }
    parts.push(`[${formatExportTimestamp(seg.startMs)}] ${literal(seg.text)}\n\n`);
  }
  return parts.join("");
}

type ScreenStaging = {
  meetingId: string;
  chunks: Blob[];
  expectedSequence: number;
  totalBytes: number;
};

const screenSessions = new Map<string, ScreenStaging>();

export const tauriApi: typeof DesktopApi = {
  googleLogin: (uiLang: UiLanguage) => webAuth.login(uiLang),
  googleCancelLogin: async () => { webAuth.cancelLogin(); return null; },
  googleLogout: async () => webAuth.logout(),
  googleAuthState: async () => webAuth.getAuthState(),

  driveSync: (input) => webDrive.syncMeeting(input),
  drivePull: () => webDrive.pullMeetings(),
  driveListFolders: (input) => webDrive.listFolders(input),
  driveCreateFolder: (input) => webDrive.createFolder(input),
  driveGetTargetFolder: () => webDrive.getTargetFolder(),
  driveSetTargetFolder: (input) => webDrive.setTargetFolder(input),

  saveApiKey: async (input) => { webKeys.saveApiKey(input.provider, input.key); return null; },
  hasApiKey: async (input) => webKeys.hasApiKey(input.provider),
  deleteApiKey: async (input) => { webKeys.deleteApiKey(input.provider); return null; },

  transcribe: (input) => webAi.transcribeMeeting(input),
  transcribeLiveWasapi: async (_input: LiveWasapiInput): Promise<LiveWasapiResult> => {
    throw ipcError("capture_unavailable");
  },
  transcribeLiveChunk: (bytes: Uint8Array<ArrayBuffer>, input: LiveChunkHeaders): Promise<TranscriptSegment[]> =>
    webAi.transcribeLiveChunk(bytes, input),
  generateSummary: (input) => webAi.generateSummary(input),

  async exportMeeting(input: ExportInput): Promise<ExportResult> {
    const [meeting, settings] = await Promise.all([
      webDb.getMeeting(input.meetingId),
      webDb.getSettings(),
    ]);
    if (meeting.card.updatedAt !== input.expectedUpdatedAt) {
      throw ipcError("conflict");
    }
    const baseName = `${meetingDate(meeting.card.createdAt)}_${sanitizeFolderName(meeting.card.title)}`;
    const fileName = `${baseName}.${input.format}`;
    if (input.format === "pdf") {
      window.print();
      return { format: input.format, fileName };
    }
    const content = renderExportText(meeting, settings.uiLanguage, input.format === "md");
    const mime = input.format === "md" ? "text/markdown;charset=utf-8" : "text/plain;charset=utf-8";
    triggerBlobDownload(new Blob([content], { type: mime }), fileName);
    return { format: input.format, fileName };
  },

  async getStorageInfo(): Promise<StorageInfo> {
    const settings = await webDb.getSettings();
    return {
      dataDir: webCopy[settings.uiLanguage].storageDir,
      recordingsDir: "loopin-web/recordings",
      imagesDir: "loopin-web/images",
    };
  },

  async openLocalStorage(input: OpenStorageInput): Promise<string> {
    if (input.recordingId) {
      const rec = await webDb.getRecordingBlob(input.recordingId);
      if (!rec?.blob) throw ipcError("not_found");
      const fileName = `recording_${rec.id.slice(0, 8)}.${mimeExtension(rec.mime)}`;
      triggerBlobDownload(rec.blob, fileName);
      return fileName;
    }
    const settings = await webDb.getSettings();
    return webCopy[settings.uiLanguage].storageOpened;
  },

  pickNoteImage() {
    // Synchronous call into file picker preserves iOS Safari user gesture.
    const picked = pickBrowserFile("image/png,image/jpeg,image/webp,image/gif");
    return picked.then(async (file) => {
      const buffer = await file.arrayBuffer();
      return await webDb.saveImage(new Uint8Array(buffer));
    });
  },

  async saveNoteImage(bytes: Uint8Array<ArrayBuffer>) {
    return await webDb.saveImage(bytes);
  },

  list_meetings: (input) => webDb.listMeetings(input),
  get_meeting: ({ meetingId }) => webDb.getMeeting(meetingId),
  create_meeting: (input) => webDb.createMeeting(input),
  update_meeting: (input) => webDb.updateMeeting(input),
  delete_meeting: async ({ meetingId }) => { await webDb.deleteMeeting(meetingId); return null; },
  deleteRecording: (input) => webDb.deleteRecording(input),
  search_meetings: (input) => webDb.searchMeetings(input),
  save_transcript_segments: (input) => webDb.saveTranscriptSegments(input),
  upsert_bookmark: (input) => webDb.upsertBookmark(input),
  delete_bookmark: async (input) => { await webDb.deleteBookmark(input); return null; },
  upsert_action_item: (input) => webDb.upsertActionItem(input),
  delete_action_item: async (input) => { await webDb.deleteActionItem(input); return null; },
  get_settings: () => webDb.getSettings(),
  set_setting: (input) => webDb.setSetting(input),

  async startRecordingSession(input: StartScreenInput): Promise<RecordingSession> {
    if (!isUuidV4(input.meetingId) || !isUuidV4(input.sessionId)) throw ipcError("invalid_input");
    await webDb.getMeetingRaw(input.meetingId);
    screenSessions.set(input.sessionId, {
      meetingId: input.meetingId,
      chunks: [],
      expectedSequence: 0,
      totalBytes: 0,
    });
    return {
      meetingId: input.meetingId,
      sessionId: input.sessionId,
      state: "recording",
      activeMs: 0,
    };
  },

  async appendRecordingChunk(bytes: Uint8Array<ArrayBuffer>, input: ChunkHeaders): Promise<ChunkAck> {
    const session = screenSessions.get(input.sessionId);
    if (!session) throw ipcError("not_found");
    if (input.sequence !== session.expectedSequence) {
      throw ipcError("out_of_order", false, { kind: "sequence", expectedSequence: session.expectedSequence });
    }
    session.chunks.push(new Blob([bytes], { type: "video/webm" }));
    session.expectedSequence++;
    session.totalBytes += bytes.byteLength;
    return { nextSequence: session.expectedSequence, bytesCommitted: session.totalBytes };
  },

  async finalizeRecordingSession(input: FinalizeScreenInput): Promise<SavedRecording> {
    const session = screenSessions.get(input.sessionId);
    screenSessions.delete(input.sessionId);
    if (!session) throw ipcError("not_found");
    if (session.chunks.length === 0 || session.totalBytes === 0) throw ipcError("empty_recording");
    if (input.chunkCount !== session.expectedSequence) {
      throw ipcError("out_of_order", false, { kind: "sequence", expectedSequence: session.expectedSequence });
    }
    const blob = new Blob(session.chunks, { type: "video/webm" });
    const durationMs = await probeBlobDurationMs(blob, input.activeMs);
    return await webDb.saveRecordingBlob(
      session.meetingId,
      input.sessionId,
      "screen",
      "video/webm",
      blob,
      Math.max(input.activeMs, durationMs),
    );
  },

  async recoverIncompleteRecordings(): Promise<RecoveryEntry[]> {
    return [];
  },

  async startWasapi(_input: StartWasapiInput): Promise<WasapiStarted> {
    throw ipcError("capture_unavailable");
  },
  async pauseWasapi(_input: SessionRef): Promise<RecordingSession> {
    throw ipcError("capture_unavailable");
  },
  async resumeWasapi(_input: SessionRef): Promise<RecordingSession> {
    throw ipcError("capture_unavailable");
  },
  async stopWasapi(_input: SessionRef): Promise<SavedRecording> {
    throw ipcError("capture_unavailable");
  },
  async setWasapiGains(): Promise<null> {
    return null;
  },

  importAudio(input: MeetingRef) {
    // Synchronous call into file picker preserves iOS Safari user gesture.
    const picked = pickBrowserFile("audio/*,video/*,.mp3,.m4a,.wav,.webm,.mp4,.mov");
    return picked.then(async (file) => {
      if (file.size === 0) throw ipcError("empty_recording");
      const mime = detectAudioMime(file);
      if (!mime) throw ipcError("unsupported_media");
      const typed = file.type === mime ? file : new Blob([file], { type: mime });
      const durationMs = await probeBlobDurationMs(typed, 0);
      return await webDb.saveRecordingBlob(
        input.meetingId,
        crypto.randomUUID(),
        "import",
        mime,
        typed,
        durationMs,
      );
    });
  },
  hudSyncState: async () => null,
  hudReady: async () => emptyHudSnapshot(),
  hudSetExpanded: async () => false,
  hudAction: async () => null,
};
