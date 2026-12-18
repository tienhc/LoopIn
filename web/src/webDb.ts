import type {
  ActionItem, ActionItemInput, AiSummary, Bookmark, BookmarkInput, ChildRef,
  CreateMeetingInput, DriveFolder, ListCursor, ListInput, Media, MediaMime, Meeting,
  MeetingCard, MeetingPage, RecordingClip, RecordingMode, SavedImage, SavedRecording,
  SaveSegmentsInput, SearchField, SearchHit, SearchInput, SearchPage,
  SettingInput, Settings, SummaryEndpoint, SyncStatus, TranscriptSegment, UiLanguage,
  UpdateMeetingInput,
} from "../../src/types/meeting";
import { detectImageExt, ipcError } from "./webAudio";
import { isUuidV4, normalizeSearch, normalizeTags } from "./webNames";
import { extractLocalImages, registerWebImageUrl, revokeWebImageUrl } from "./webNoteImages";

const DB_NAME = "loopin_web_v1";
const DB_VERSION = 1;
const MAX_IMAGE_BYTES = 10 * 1024 * 1024;
const MAX_NOTES_BYTES = 1024 * 1024;

type MeetingRecord = {
  id: string;
  meeting: Meeting;
  driveFolderId?: string | null;
  driveMetaFileId?: string | null;
  driveMediaFileId?: string | null;
};

type RecordingRecord = {
  id: string;
  meetingId: string;
  mime: MediaMime;
  blob: Blob;
};

type ImageRecord = {
  fileName: string;
  mime: string;
  blob: Blob;
};

type KvRecord = {
  key: string;
  value: unknown;
};

const recordingUrlCache = new Map<string, string>();
let dbPromise: Promise<IDBDatabase> | null = null;

function openDb(): Promise<IDBDatabase> {
  if (dbPromise) return dbPromise;
  dbPromise = new Promise<IDBDatabase>((resolve, reject) => {
    if (typeof indexedDB === "undefined") {
      reject(ipcError("database"));
      return;
    }
    const req = indexedDB.open(DB_NAME, DB_VERSION);
    req.onupgradeneeded = () => {
      const db = req.result;
      if (!db.objectStoreNames.contains("meetings")) {
        db.createObjectStore("meetings", { keyPath: "id" });
      }
      if (!db.objectStoreNames.contains("recordings")) {
        const recStore = db.createObjectStore("recordings", { keyPath: "id" });
        recStore.createIndex("by_meeting", "meetingId", { unique: false });
      }
      if (!db.objectStoreNames.contains("images")) {
        db.createObjectStore("images", { keyPath: "fileName" });
      }
      if (!db.objectStoreNames.contains("kv")) {
        db.createObjectStore("kv", { keyPath: "key" });
      }
    };
    req.onsuccess = () => resolve(req.result);
    req.onerror = () => reject(ipcError("database"));
  });
  return dbPromise;
}

function idbReq<T>(req: IDBRequest<T>): Promise<T> {
  return new Promise<T>((resolve, reject) => {
    req.onsuccess = () => resolve(req.result);
    req.onerror = () => reject(ipcError("database"));
  });
}

function idbTxDone(tx: IDBTransaction): Promise<void> {
  return new Promise<void>((resolve, reject) => {
    tx.oncomplete = () => resolve();
    tx.onerror = () => reject(ipcError("database"));
    tx.onabort = () => reject(ipcError("database"));
  });
}

function detectBrowserLanguage(): UiLanguage {
  const nav = typeof navigator !== "undefined" ? navigator.language.toLowerCase() : "";
  const primary = nav.split(/[-_]/)[0];
  if (primary === "ja") return "ja";
  if (primary === "en") return "en";
  return "vi";
}

function defaultSettings(): Settings {
  return {
    theme: "light",
    uiLanguage: defaultUiLanguage(),
    spokenLanguage: "vi-VN",
    whisperLanguage: "auto",
    summaryLanguage: "match_ui",
    summaryEndpoint: null,
    summaryModel: null,
    aiProvider: "gemini",
    whisperProvider: "gemini",
  };
}

function defaultUiLanguage(): UiLanguage {
  return detectBrowserLanguage();
}

function validateSummaryEndpoint(value: SummaryEndpoint | null): void {
  if (!value) return;
  if (
    value.model.trim().length < 1
    || Array.from(value.model).length > 256
    || value.baseUrl.length < 1
    || value.baseUrl.length > 2048
    || /\s/.test(value.baseUrl)
  ) {
    throw ipcError("invalid_input");
  }
  let parsed: URL;
  try {
    parsed = new URL(value.baseUrl);
  } catch {
    throw ipcError("invalid_input");
  }
  if (
    parsed.protocol !== "https:"
    || !parsed.hostname
    || parsed.username
    || parsed.password
    || parsed.search
    || parsed.hash
  ) {
    throw ipcError("invalid_input");
  }
}

function getOrCreateRecordingUrl(clipId: string, blob: Blob): string {
  const existing = recordingUrlCache.get(clipId);
  if (existing) return existing;
  const url = URL.createObjectURL(blob);
  recordingUrlCache.set(clipId, url);
  return url;
}

function revokeRecordingUrl(clipId: string): void {
  const existing = recordingUrlCache.get(clipId);
  if (existing) {
    URL.revokeObjectURL(existing);
    recordingUrlCache.delete(clipId);
  }
}

function sortClips(clips: RecordingClip[]): RecordingClip[] {
  return [...clips].sort(
    (a, b) => a.sortOrder - b.sortOrder || a.createdAt - b.createdAt || a.id.localeCompare(b.id),
  );
}

function sortSegments(clips: RecordingClip[], segments: TranscriptSegment[]): TranscriptSegment[] {
  const orderMap = new Map(clips.map((c, idx) => [c.id, c.sortOrder ?? idx]));
  return [...segments].sort((a, b) => {
    const orderA = a.recordingId ? (orderMap.get(a.recordingId) ?? 0x7fffffff) : 0x7fffffff;
    const orderB = b.recordingId ? (orderMap.get(b.recordingId) ?? 0x7fffffff) : 0x7fffffff;
    return orderA - orderB || a.startMs - b.startMs || a.endMs - b.endMs || a.id.localeCompare(b.id);
  });
}

function sortBookmarks(bookmarks: Bookmark[]): Bookmark[] {
  return [...bookmarks].sort(
    (a, b) => a.timestampMs - b.timestampMs || a.createdAt - b.createdAt || a.id.localeCompare(b.id),
  );
}

function sortActions(items: ActionItem[]): ActionItem[] {
  return [...items].sort((a, b) => a.sortOrder - b.sortOrder || a.id.localeCompare(b.id));
}

function nextUpdatedAt(prevUpdatedAt: number): number {
  return Math.max(Date.now(), prevUpdatedAt + 1);
}

function cloneForStorage(meeting: Meeting): Meeting {
  const recordings: RecordingClip[] = meeting.recordings.map((clip) => ({
    ...clip,
    media: {
      playbackPath: clip.media.playbackPath ? `loopin-web-rec:${clip.id}` : null,
      mime: clip.media.mime,
    },
  }));
  const last = recordings.at(-1) ?? null;
  const media: Media | null = last
    ? { ...last.media }
    : meeting.media
      ? { playbackPath: meeting.media.playbackPath ? `loopin-web-rec:${meeting.card.id}` : null, mime: meeting.media.mime }
      : null;
  return {
    ...meeting,
    card: { ...meeting.card, tags: [...meeting.card.tags] },
    media,
    recordings,
    transcriptSegments: [...meeting.transcriptSegments],
    bookmarks: [...meeting.bookmarks],
    actionItems: [...meeting.actionItems],
  };
}

async function hydrateMeeting(record: MeetingRecord): Promise<Meeting> {
  const db = await openDb();
  const base = record.meeting;
  const refs = extractLocalImages(base.notesMarkdown);
  const clipIds = new Set<string>(base.recordings.map((c) => c.id));
  if (base.recordings.length === 0 && base.media?.playbackPath) {
    clipIds.add(base.card.id);
  }

  const stores: string[] = [];
  if (clipIds.size > 0) stores.push("recordings");
  if (refs.length > 0) stores.push("images");

  const recUrls = new Map<string, string>();
  if (stores.length > 0) {
    const tx = db.transaction(stores, "readonly");
    if (clipIds.size > 0) {
      const recStore = tx.objectStore("recordings");
      await Promise.all(Array.from(clipIds).map(async (clipId) => {
        const cached = recordingUrlCache.get(clipId);
        if (cached) {
          recUrls.set(clipId, cached);
          return;
        }
        const rec = await idbReq<RecordingRecord | undefined>(recStore.get(clipId));
        if (rec?.blob) {
          recUrls.set(clipId, getOrCreateRecordingUrl(clipId, rec.blob));
        }
      }));
    }
    if (refs.length > 0) {
      const imgStore = tx.objectStore("images");
      await Promise.all(refs.map(async (ref) => {
        const img = await idbReq<ImageRecord | undefined>(imgStore.get(ref.fileName));
        if (img?.blob) {
          registerWebImageUrl(ref.fileName, img.blob);
        }
      }));
    }
  }

  const recordings = sortClips(base.recordings).map((clip) => ({
    ...clip,
    media: {
      mime: clip.media.mime,
      playbackPath: recUrls.get(clip.id) ?? null,
    },
  }));
  const latest = recordings.at(-1);
  const media: Media | null = latest
    ? { ...latest.media }
    : base.media
      ? { mime: base.media.mime, playbackPath: recUrls.get(base.card.id) ?? null }
      : null;

  return {
    ...base,
    card: { ...base.card, tags: [...base.card.tags] },
    media,
    recordings,
    transcriptSegments: sortSegments(recordings, base.transcriptSegments),
    bookmarks: sortBookmarks(base.bookmarks),
    actionItems: sortActions(base.actionItems),
  };
}

function compareCardDesc(a: MeetingCard, b: MeetingCard): number {
  return b.updatedAt - a.updatedAt || b.id.localeCompare(a.id);
}

function afterListCursor(card: MeetingCard, cursor: ListCursor | null): boolean {
  if (!cursor) return true;
  if (card.updatedAt < cursor.updatedAt) return true;
  if (card.updatedAt > cursor.updatedAt) return false;
  return card.id < cursor.id;
}

function matchMeetingField(meeting: Meeting, needle: string): SearchField | null {
  if (normalizeSearch(meeting.card.title).includes(needle)) return "title";
  if (meeting.card.tags.some((tag) => normalizeSearch(tag).includes(needle))) return "tags";
  if (normalizeSearch(meeting.notesMarkdown).includes(needle)) return "notes";
  if (meeting.transcriptSegments.some((seg) => normalizeSearch(seg.text).includes(needle))) return "transcript";
  return null;
}

async function getMeetingRecord(meetingId: string): Promise<MeetingRecord> {
  if (!isUuidV4(meetingId)) throw ipcError("invalid_input");
  const db = await openDb();
  const tx = db.transaction("meetings", "readonly");
  const record = await idbReq<MeetingRecord | undefined>(tx.objectStore("meetings").get(meetingId));
  if (!record) throw ipcError("not_found");
  return record;
}

async function putMeetingRecord(record: MeetingRecord): Promise<void> {
  const db = await openDb();
  const tx = db.transaction("meetings", "readwrite");
  tx.objectStore("meetings").put({
    ...record,
    meeting: cloneForStorage(record.meeting),
  });
  await idbTxDone(tx);
}

function checkText(value: string, min: number, max: number): void {
  const len = Array.from(value).length;
  if (value.includes("\0") || len < min || len > max) {
    throw ipcError("invalid_input");
  }
}

export const webDb = {
  async listMeetings(input: ListInput): Promise<MeetingPage> {
    const limit = Math.max(1, Math.min(100, input.limit || 50));
    const db = await openDb();
    const tx = db.transaction("meetings", "readonly");
    const rows = await idbReq<MeetingRecord[]>(tx.objectStore("meetings").getAll());
    const sorted = rows.map((r) => r.meeting.card).sort(compareCardDesc);
    const filtered = sorted.filter((card) => afterListCursor(card, input.cursor));
    const items = filtered.slice(0, limit);
    const last = filtered.length > limit ? items.at(-1) : null;
    return {
      items,
      nextCursor: last ? { updatedAt: last.updatedAt, id: last.id } : null,
    };
  },

  async searchMeetings(input: SearchInput): Promise<SearchPage> {
    const needle = normalizeSearch(input.query);
    if (!needle) return { items: [], nextCursor: null };
    const limit = Math.max(1, Math.min(100, input.limit || 50));
    const db = await openDb();
    const tx = db.transaction("meetings", "readonly");
    const rows = await idbReq<MeetingRecord[]>(tx.objectStore("meetings").getAll());
    const hits: SearchHit[] = [];
    for (const row of rows.sort((a, b) => compareCardDesc(a.meeting.card, b.meeting.card))) {
      if (!afterListCursor(row.meeting.card, input.cursor)) continue;
      const field = matchMeetingField(row.meeting, needle);
      if (field) {
        hits.push({ meeting: row.meeting.card, field });
      }
    }
    const items = hits.slice(0, limit);
    const last = hits.length > limit ? items.at(-1) : null;
    return {
      items,
      nextCursor: last
        ? { updatedAt: last.meeting.updatedAt, id: last.meeting.id, field: last.field }
        : null,
    };
  },

  async getMeeting(meetingId: string): Promise<Meeting> {
    const record = await getMeetingRecord(meetingId);
    return await hydrateMeeting(record);
  },

  async getMeetingRaw(meetingId: string): Promise<MeetingRecord> {
    return await getMeetingRecord(meetingId);
  },

  async createMeeting(input: CreateMeetingInput): Promise<Meeting> {
    if (!isUuidV4(input.id)) throw ipcError("invalid_input");
    const title = input.title.trim();
    checkText(title, 1, 256);
    const now = Date.now();
    const meeting: Meeting = {
      card: {
        id: input.id,
        title,
        createdAt: now,
        updatedAt: now,
        durationMs: 0,
        recordingMode: "none",
        spokenLanguage: input.spokenLanguage,
        syncStatus: "local_only",
        tags: [],
      },
      media: null,
      recordings: [],
      notesMarkdown: "",
      aiSummary: null,
      lastSyncedAt: null,
      transcriptSegments: [],
      bookmarks: [],
      actionItems: [],
    };
    await putMeetingRecord({ id: input.id, meeting });
    return meeting;
  },

  async updateMeeting(input: UpdateMeetingInput): Promise<Meeting> {
    const record = await getMeetingRecord(input.meetingId);
    const meeting = { ...record.meeting, card: { ...record.meeting.card } };
    const change = input.change;
    if (change.field === "title") {
      const title = change.value.trim();
      checkText(title, 1, 256);
      meeting.card.title = title;
    } else if (change.field === "spoken_language") {
      meeting.card.spokenLanguage = change.value;
    } else if (change.field === "notes_markdown") {
      if (new TextEncoder().encode(change.value).length > MAX_NOTES_BYTES || change.value.includes("\0")) {
        throw ipcError("invalid_input");
      }
      meeting.notesMarkdown = change.value;
    } else if (change.field === "tags") {
      meeting.card.tags = normalizeTags(change.value);
    }
    meeting.card.updatedAt = nextUpdatedAt(meeting.card.updatedAt);
    meeting.card.syncStatus = "local_only";
    await putMeetingRecord({ ...record, meeting });
    return await hydrateMeeting({ ...record, meeting });
  },

  async deleteMeeting(meetingId: string): Promise<void> {
    const record = await getMeetingRecord(meetingId);
    const clipIds = new Set<string>(record.meeting.recordings.map((c) => c.id));
    clipIds.add(meetingId);

    const db = await openDb();
    const tx = db.transaction(["meetings", "recordings", "images"], "readwrite");
    tx.objectStore("meetings").delete(meetingId);
    const recStore = tx.objectStore("recordings");
    for (const clipId of clipIds) {
      recStore.delete(clipId);
      revokeRecordingUrl(clipId);
    }
    // Prune orphaned note images no longer referenced by any remaining meeting.
    const remaining = await idbReq<MeetingRecord[]>(tx.objectStore("meetings").getAll());
    const usedImages = new Set<string>();
    for (const row of remaining) {
      for (const ref of extractLocalImages(row.meeting.notesMarkdown)) {
        usedImages.add(ref.fileName);
      }
    }
    const imgStore = tx.objectStore("images");
    const allImages = await idbReq<ImageRecord[]>(imgStore.getAll());
    for (const img of allImages) {
      if (!usedImages.has(img.fileName)) {
        imgStore.delete(img.fileName);
        revokeWebImageUrl(img.fileName);
      }
    }
    await idbTxDone(tx);
  },

  async saveRecordingBlob(
    meetingId: string,
    clipId: string,
    mode: Exclude<RecordingMode, "none">,
    mime: MediaMime,
    blob: Blob,
    durationMs: number,
  ): Promise<SavedRecording> {
    if (!isUuidV4(clipId)) throw ipcError("invalid_input");
    const record = await getMeetingRecord(meetingId);
    const safeDuration = Math.max(0, Math.round(durationMs));
    const existing = record.meeting.recordings.filter((c) => c.id !== clipId);
    const nextOrder = existing.reduce((max, item) => Math.max(max, item.sortOrder), -1) + 1;
    const now = Date.now();
    const url = getOrCreateRecordingUrl(clipId, blob);

    const clip: RecordingClip = {
      id: clipId,
      meetingId,
      sortOrder: nextOrder,
      recordingMode: mode,
      media: { playbackPath: `loopin-web-rec:${clipId}`, mime },
      durationMs: safeDuration,
      createdAt: now,
    };
    const recordings = sortClips([...existing, clip]);
    const totalDuration = recordings.reduce((sum, item) => sum + item.durationMs, 0);
    const updatedCard: MeetingCard = {
      ...record.meeting.card,
      durationMs: totalDuration,
      recordingMode: mode,
      syncStatus: "local_only",
      updatedAt: nextUpdatedAt(record.meeting.card.updatedAt),
    };
    const updatedMeeting: Meeting = {
      ...record.meeting,
      card: updatedCard,
      media: { ...clip.media },
      recordings,
    };

    const db = await openDb();
    const tx = db.transaction(["meetings", "recordings"], "readwrite");
    tx.objectStore("recordings").put({ id: clipId, meetingId, mime, blob } satisfies RecordingRecord);
    tx.objectStore("meetings").put({
      ...record,
      meeting: cloneForStorage(updatedMeeting),
    });
    await idbTxDone(tx);

    const liveMedia: Media = { playbackPath: url, mime };
    return {
      meeting: updatedCard,
      media: liveMedia,
      recording: { ...clip, media: liveMedia },
    };
  },

  async getRecordingBlob(clipId: string): Promise<RecordingRecord | null> {
    const db = await openDb();
    const tx = db.transaction("recordings", "readonly");
    const row = await idbReq<RecordingRecord | undefined>(tx.objectStore("recordings").get(clipId));
    return row ?? null;
  },

  async deleteRecording(input: ChildRef): Promise<Meeting> {
    if (!isUuidV4(input.id)) throw ipcError("invalid_input");
    const record = await getMeetingRecord(input.meetingId);
    const remaining = record.meeting.recordings.filter((clip) => clip.id !== input.id);
    if (remaining.length === record.meeting.recordings.length) throw ipcError("not_found");

    const latest = remaining.at(-1) ?? null;
    const totalDuration = remaining.reduce((sum, clip) => sum + clip.durationMs, 0);
    const updated: Meeting = {
      ...record.meeting,
      card: {
        ...record.meeting.card,
        durationMs: totalDuration,
        recordingMode: latest ? latest.recordingMode : "none",
        syncStatus: "local_only",
        updatedAt: nextUpdatedAt(record.meeting.card.updatedAt),
      },
      media: latest ? { ...latest.media } : null,
      recordings: remaining,
      transcriptSegments: record.meeting.transcriptSegments.filter((seg) => seg.recordingId !== input.id),
      bookmarks: record.meeting.bookmarks.filter((bm) => bm.recordingId !== input.id),
      aiSummary: record.meeting.aiSummary
        ? {
            ...record.meeting.aiSummary,
            recordingSummaries: record.meeting.aiSummary.recordingSummaries?.filter(
              (item) => item.recordingId !== input.id,
            ),
          }
        : null,
    };

    const db = await openDb();
    const tx = db.transaction(["meetings", "recordings"], "readwrite");
    tx.objectStore("recordings").delete(input.id);
    revokeRecordingUrl(input.id);
    tx.objectStore("meetings").put({ ...record, meeting: cloneForStorage(updated) });
    await idbTxDone(tx);
    return await hydrateMeeting({ ...record, meeting: updated });
  },

  async saveTranscriptSegments(input: SaveSegmentsInput): Promise<TranscriptSegment[]> {
    const record = await getMeetingRecord(input.meetingId);
    const byId = new Map(record.meeting.transcriptSegments.map((seg) => [seg.id, seg]));
    const saved: TranscriptSegment[] = [];
    for (const seg of input.segments) {
      if (!isUuidV4(seg.id)) throw ipcError("invalid_input");
      if (seg.recordingId && !isUuidV4(seg.recordingId)) throw ipcError("invalid_input");
      const trimmed = seg.text.trim();
      if (!trimmed) continue;
      const startMs = Math.max(0, Math.round(seg.startMs));
      const endMs = Math.max(startMs, Math.round(seg.endMs));
      const translated = seg.translatedText?.trim() || "";
      const next: TranscriptSegment = {
        id: seg.id,
        meetingId: input.meetingId,
        recordingId: seg.recordingId ?? null,
        startMs,
        endMs,
        text: trimmed,
        ...(translated ? { translatedText: translated } : {}),
        source: "live",
        language: seg.language,
      };
      byId.set(next.id, next);
      saved.push(next);
    }
    const transcriptSegments = sortSegments(record.meeting.recordings, Array.from(byId.values()));
    const updated: Meeting = {
      ...record.meeting,
      card: {
        ...record.meeting.card,
        syncStatus: "local_only",
        updatedAt: nextUpdatedAt(record.meeting.card.updatedAt),
      },
      transcriptSegments,
    };
    await putMeetingRecord({ ...record, meeting: updated });
    return saved;
  },

  async replaceWhisperForRecordings(
    meetingId: string,
    targetRecordingIds: Array<string | null>,
    newSegments: TranscriptSegment[],
  ): Promise<TranscriptSegment[]> {
    const record = await getMeetingRecord(meetingId);
    const targetSet = new Set(targetRecordingIds);
    const kept = record.meeting.transcriptSegments.filter((seg) => {
      if (seg.source !== "whisper") return true;
      const rid = seg.recordingId ?? null;
      return !targetSet.has(rid);
    });
    const transcriptSegments = sortSegments(record.meeting.recordings, [...kept, ...newSegments]);
    const updated: Meeting = {
      ...record.meeting,
      card: {
        ...record.meeting.card,
        syncStatus: "local_only",
        updatedAt: nextUpdatedAt(record.meeting.card.updatedAt),
      },
      transcriptSegments,
    };
    await putMeetingRecord({ ...record, meeting: updated });
    return transcriptSegments;
  },

  async upsertBookmark(input: BookmarkInput): Promise<Bookmark> {
    if (!isUuidV4(input.id)) throw ipcError("invalid_input");
    const record = await getMeetingRecord(input.meetingId);
    const existing = record.meeting.bookmarks.find((item) => item.id === input.id);
    const label = input.label?.trim() || null;
    if (label) checkText(label, 1, 512);
    const bookmark: Bookmark = {
      id: input.id,
      meetingId: input.meetingId,
      recordingId: input.recordingId ?? existing?.recordingId ?? null,
      timestampMs: Math.max(0, Math.round(input.timestampMs)),
      label,
      createdAt: existing?.createdAt ?? Date.now(),
    };
    const bookmarks = sortBookmarks([
      ...record.meeting.bookmarks.filter((item) => item.id !== input.id),
      bookmark,
    ]);
    const updated: Meeting = {
      ...record.meeting,
      card: {
        ...record.meeting.card,
        syncStatus: "local_only",
        updatedAt: nextUpdatedAt(record.meeting.card.updatedAt),
      },
      bookmarks,
    };
    await putMeetingRecord({ ...record, meeting: updated });
    return bookmark;
  },

  async deleteBookmark(input: ChildRef): Promise<void> {
    const record = await getMeetingRecord(input.meetingId);
    const bookmarks = record.meeting.bookmarks.filter((item) => item.id !== input.id);
    if (bookmarks.length === record.meeting.bookmarks.length) return;
    const updated: Meeting = {
      ...record.meeting,
      card: {
        ...record.meeting.card,
        syncStatus: "local_only",
        updatedAt: nextUpdatedAt(record.meeting.card.updatedAt),
      },
      bookmarks,
    };
    await putMeetingRecord({ ...record, meeting: updated });
  },

  async upsertActionItem(input: ActionItemInput): Promise<ActionItem> {
    if (!isUuidV4(input.id)) throw ipcError("invalid_input");
    const record = await getMeetingRecord(input.meetingId);
    const text = input.text.trim();
    checkText(text, 1, 4096);
    const assignee = input.assignee?.trim() || null;
    if (assignee) checkText(assignee, 1, 256);
    const item: ActionItem = {
      id: input.id,
      meetingId: input.meetingId,
      text,
      assignee,
      dueDate: input.dueDate || null,
      completed: Boolean(input.completed),
      sortOrder: Math.max(0, Math.round(input.sortOrder)),
    };
    const actionItems = sortActions([
      ...record.meeting.actionItems.filter((a) => a.id !== input.id),
      item,
    ]);
    const updated: Meeting = {
      ...record.meeting,
      card: {
        ...record.meeting.card,
        syncStatus: "local_only",
        updatedAt: nextUpdatedAt(record.meeting.card.updatedAt),
      },
      actionItems,
    };
    await putMeetingRecord({ ...record, meeting: updated });
    return item;
  },

  async deleteActionItem(input: ChildRef): Promise<void> {
    const record = await getMeetingRecord(input.meetingId);
    const actionItems = record.meeting.actionItems.filter((item) => item.id !== input.id);
    if (actionItems.length === record.meeting.actionItems.length) return;
    const updated: Meeting = {
      ...record.meeting,
      card: {
        ...record.meeting.card,
        syncStatus: "local_only",
        updatedAt: nextUpdatedAt(record.meeting.card.updatedAt),
      },
      actionItems,
    };
    await putMeetingRecord({ ...record, meeting: updated });
  },

  async saveSummary(
    meetingId: string,
    expectedUpdatedAt: number,
    summary: AiSummary,
    newActions: ActionItem[],
  ): Promise<Meeting> {
    const record = await getMeetingRecord(meetingId);
    if (record.meeting.card.updatedAt !== expectedUpdatedAt) {
      throw ipcError("conflict");
    }
    const norm = (value: string) => value.trim().split(/\s+/).join(" ").toLowerCase().normalize("NFC");
    const actionKey = (item: ActionItem) =>
      `${norm(item.text)}\u0000${item.assignee ? norm(item.assignee) : ""}\u0000${item.dueDate ?? ""}`;
    const seen = new Set(record.meeting.actionItems.map(actionKey));
    let order = (record.meeting.actionItems.at(-1)?.sortOrder ?? -1) + 1;
    const mergedActions = [...record.meeting.actionItems];
    for (const action of newActions) {
      const k = actionKey(action);
      if (seen.has(k)) continue;
      seen.add(k);
      mergedActions.push({ ...action, sortOrder: order++ });
    }
    const updated: Meeting = {
      ...record.meeting,
      card: {
        ...record.meeting.card,
        syncStatus: "local_only",
        updatedAt: nextUpdatedAt(record.meeting.card.updatedAt),
      },
      aiSummary: summary,
      actionItems: sortActions(mergedActions),
    };
    await putMeetingRecord({ ...record, meeting: updated });
    return await hydrateMeeting({ ...record, meeting: updated });
  },

  async saveImage(bytes: Uint8Array): Promise<SavedImage> {
    if (bytes.byteLength === 0) throw ipcError("invalid_input");
    if (bytes.byteLength > MAX_IMAGE_BYTES) {
      throw ipcError("limit_exceeded", false, { kind: "limit", max: MAX_IMAGE_BYTES });
    }
    const ext = detectImageExt(bytes);
    if (!ext) throw ipcError("unsupported_media");
    const fileName = `${crypto.randomUUID()}.${ext}`;
    const mime = ext === "jpg" ? "image/jpeg" : `image/${ext}`;
    const blob = new Blob([new Uint8Array(bytes)], { type: mime });
    const db = await openDb();
    const tx = db.transaction("images", "readwrite");
    tx.objectStore("images").put({ fileName, mime, blob } satisfies ImageRecord);
    await idbTxDone(tx);
    registerWebImageUrl(fileName, blob);
    return { fileName, markdownUrl: `loopin-image:${fileName}` };
  },

  async getSettings(): Promise<Settings> {
    const db = await openDb();
    const tx = db.transaction("kv", "readonly");
    const row = await idbReq<KvRecord | undefined>(tx.objectStore("kv").get("settings"));
    const stored = (row?.value && typeof row.value === "object") ? row.value as Partial<Settings> : {};
    return { ...defaultSettings(), ...stored };
  },

  async setSetting(input: SettingInput): Promise<Settings> {
    const current = await this.getSettings();
    const next: Settings = { ...current };
    switch (input.key) {
      case "theme":
        next.theme = input.value;
        break;
      case "ui_language":
        next.uiLanguage = input.value;
        break;
      case "spoken_language":
        next.spokenLanguage = input.value;
        break;
      case "whisper_language":
        next.whisperLanguage = input.value;
        break;
      case "summary_language":
        next.summaryLanguage = input.value;
        break;
      case "summary_endpoint":
        validateSummaryEndpoint(input.value);
        next.summaryEndpoint = input.value;
        break;
      case "summary_model":
        if (input.value !== null) {
          checkText(input.value, 1, 256);
          if (input.value.trim() !== input.value) throw ipcError("invalid_input");
        }
        next.summaryModel = input.value;
        break;
      case "ai_provider":
        next.aiProvider = input.value;
        break;
      case "whisper_provider":
        next.whisperProvider = input.value;
        break;
    }
    const db = await openDb();
    const tx = db.transaction("kv", "readwrite");
    tx.objectStore("kv").put({ key: "settings", value: next } satisfies KvRecord);
    await idbTxDone(tx);
    return next;
  },

  async setSyncState(
    meetingId: string,
    status: SyncStatus,
    extras?: {
      expectedUpdatedAt?: number;
      lastSyncedAt?: number;
      driveFolderId?: string;
      driveMetaFileId?: string;
      driveMediaFileId?: string | null;
    },
  ): Promise<boolean> {
    const record = await getMeetingRecord(meetingId);
    if (
      extras?.expectedUpdatedAt !== undefined
      && record.meeting.card.updatedAt !== extras.expectedUpdatedAt
    ) {
      const reset: Meeting = {
        ...record.meeting,
        card: { ...record.meeting.card, syncStatus: "local_only" },
      };
      await putMeetingRecord({ ...record, meeting: reset });
      return false;
    }
    const updated: MeetingRecord = {
      ...record,
      ...(extras?.driveFolderId !== undefined ? { driveFolderId: extras.driveFolderId } : {}),
      ...(extras?.driveMetaFileId !== undefined ? { driveMetaFileId: extras.driveMetaFileId } : {}),
      ...(extras?.driveMediaFileId !== undefined ? { driveMediaFileId: extras.driveMediaFileId } : {}),
      meeting: {
        ...record.meeting,
        lastSyncedAt: extras?.lastSyncedAt ?? record.meeting.lastSyncedAt,
        card: { ...record.meeting.card, syncStatus: status },
      },
    };
    await putMeetingRecord(updated);
    return true;
  },

  async hasMeeting(meetingId: string): Promise<boolean> {
    if (!isUuidV4(meetingId)) return false;
    const db = await openDb();
    const tx = db.transaction("meetings", "readonly");
    const existing = await idbReq<MeetingRecord | undefined>(tx.objectStore("meetings").get(meetingId));
    return Boolean(existing);
  },

  async restoreMeeting(
    meeting: Meeting,
    blobs: Array<{ id: string; mime: MediaMime; blob: Blob }>,
    driveMeta: { folderId: string; metaFileId: string; mediaFileId: string | null },
  ): Promise<boolean> {
    const db = await openDb();
    const checkTx = db.transaction("meetings", "readonly");
    const existing = await idbReq<MeetingRecord | undefined>(checkTx.objectStore("meetings").get(meeting.card.id));
    if (existing) return false;

    const tx = db.transaction(["meetings", "recordings"], "readwrite");
    const recStore = tx.objectStore("recordings");
    for (const item of blobs) {
      recStore.put({
        id: item.id,
        meetingId: meeting.card.id,
        mime: item.mime,
        blob: item.blob,
      } satisfies RecordingRecord);
      getOrCreateRecordingUrl(item.id, item.blob);
    }
    tx.objectStore("meetings").put({
      id: meeting.card.id,
      meeting: cloneForStorage(meeting),
      driveFolderId: driveMeta.folderId,
      driveMetaFileId: driveMeta.metaFileId,
      driveMediaFileId: driveMeta.mediaFileId,
    } satisfies MeetingRecord);
    await idbTxDone(tx);
    return true;
  },

  async getKv<T>(key: string): Promise<T | null> {
    const db = await openDb();
    const tx = db.transaction("kv", "readonly");
    const row = await idbReq<KvRecord | undefined>(tx.objectStore("kv").get(key));
    return (row?.value as T | undefined) ?? null;
  },

  async setKv(key: string, value: unknown): Promise<void> {
    const db = await openDb();
    const tx = db.transaction("kv", "readwrite");
    if (value === null || value === undefined) {
      tx.objectStore("kv").delete(key);
    } else {
      tx.objectStore("kv").put({ key, value } satisfies KvRecord);
    }
    await idbTxDone(tx);
  },

  async getTargetFolder(sub: string): Promise<DriveFolder | null> {
    return await this.getKv<DriveFolder>(`drive_target_folder:${sub}`);
  },

  async setTargetFolder(sub: string, folder: DriveFolder | null): Promise<void> {
    await this.setKv(`drive_target_folder:${sub}`, folder);
  },

  async getDriveRootId(sub: string): Promise<string | null> {
    return await this.getKv<string>(`drive_root_folder:${sub}`);
  },

  async setDriveRootId(sub: string, id: string | null): Promise<void> {
    await this.setKv(`drive_root_folder:${sub}`, id);
  },
};
