import type {
  ActionItem, AiSummary, Bookmark, DriveCreateFolderInput, DriveFolder, DriveFolderList,
  DriveListFoldersInput, DrivePullFailure, DrivePullResult, DriveSyncInput, DriveSyncResult,
  DriveTargetFolderInput, MediaMime, Meeting, RecordingMode, SpokenLanguage, TranscriptSegment,
} from "../../src/types/meeting";
import { emitWebEvent } from "./tauriShim";
import { ipcError, mimeExtension, sha256Hex } from "./webAudio";
import { webAuth } from "./webAuth";
import { webDb } from "./webDb";
import { isUuidV4, meetingDate, sanitizeFolderName } from "./webNames";

const API = "https://www.googleapis.com/drive/v3/files";
const UPLOAD = "https://www.googleapis.com/upload/drive/v3/files";
const FOLDER_MIME = "application/vnd.google-apps.folder";
const ROOT_NAME = "LoopIn_Data";
const FIELDS = "id,name,mimeType,size,sha256Checksum,parents,trashed,appProperties";
const METADATA_MAX = 32 * 1024 * 1024;

type DriveFile = {
  id: string;
  name: string;
  mimeType: string;
  size?: string;
  sha256Checksum?: string;
  parents?: string[];
  trashed?: boolean;
  appProperties?: Record<string, string>;
};

type RemoteRecording = {
  id: string;
  sortOrder: number;
  recordingMode: RecordingMode;
  durationMs: number;
  createdAt: number;
  fileName: string;
  fileId: string;
  mime: MediaMime;
  sizeBytes: number;
  sha256: string;
};

type RemoteMedia = {
  fileId: string;
  mime: MediaMime;
  sizeBytes: number;
  sha256: string;
};

type Bundle = {
  schemaVersion: number;
  meeting: {
    id: string;
    title: string;
    createdAt: number;
    updatedAt: number;
    durationMs: number;
    recordingMode: RecordingMode;
    spokenLanguage: SpokenLanguage;
    tags: string[];
    notesMarkdown: string;
    aiSummary: AiSummary | null;
  };
  transcriptSegments: TranscriptSegment[];
  bookmarks: Bookmark[];
  actionItems: ActionItem[];
  media: RemoteMedia | null;
  recordings?: RemoteRecording[];
};

let driveBusy = false;

function withDriveLock<T>(fn: () => Promise<T>): Promise<T> {
  if (driveBusy) return Promise.reject(ipcError("busy"));
  driveBusy = true;
  return fn().finally(() => {
    driveBusy = false;
  });
}

function safeId(id: string): boolean {
  return id.length > 0 && id.length <= 256 && /^[A-Za-z0-9_-]+$/.test(id);
}

function validateFolderName(name: string): string {
  const trimmed = name.trim();
  const len = Array.from(trimmed).length;
  if (!trimmed || len > 128 || /[\0/\\]/.test(trimmed) || /[\u0000-\u001f\u007f]/.test(trimmed)) {
    throw ipcError("invalid_input");
  }
  return trimmed;
}

function matchesProps(
  file: DriveFile,
  parent: string,
  role: string,
  key: string | null,
): boolean {
  return (
    safeId(file.id)
    && !file.trashed
    && (parent === "root" || Boolean(file.parents?.includes(parent)))
    && file.appProperties?.loopinRole === role
    && (key === null ? file.appProperties?.loopinId === undefined : file.appProperties?.loopinId === key)
  );
}

function checksumMatches(file: DriveFile, size: number, sha: string): boolean {
  return Number(file.size) === size && file.sha256Checksum === sha;
}

function classifyHttpError(status: number): ReturnType<typeof ipcError> {
  if (status === 401) return ipcError("reauth_required");
  if (status === 403) return ipcError("permission_denied");
  if (status === 404) return ipcError("not_found");
  if (status === 409) return ipcError("conflict");
  if (status === 429) return ipcError("rate_limited", true);
  if (status === 408) return ipcError("timeout", true);
  if (status >= 500) return ipcError("network", true);
  return ipcError("invalid_response");
}

function isTransientStatus(status: number): boolean {
  return status >= 500 || status === 429 || status === 408;
}

async function driveFetch(url: string, init: RequestInit = {}): Promise<Response> {
  for (let attempt = 0; attempt <= 3; attempt++) {
    const { token } = webAuth.getValidToken();
    const headers = new Headers(init.headers);
    headers.set("Authorization", `Bearer ${token}`);
    let response: Response;
    try {
      response = await fetch(url, { ...init, headers });
    } catch {
      if (attempt < 3) {
        await new Promise((r) => setTimeout(r, 500 * (1 << attempt)));
        continue;
      }
      throw ipcError("network", true);
    }
    if (response.status === 401) {
      webAuth.markTokenRejected(token);
      throw ipcError("reauth_required");
    }
    if (isTransientStatus(response.status) && attempt < 3) {
      await new Promise((r) => setTimeout(r, 500 * (1 << attempt)));
      continue;
    }
    return response;
  }
  throw ipcError("network", true);
}

async function driveJson<T>(res: Response): Promise<T> {
  if (!res.ok) throw classifyHttpError(res.status);
  try {
    return await res.json() as T;
  } catch {
    throw ipcError("invalid_response");
  }
}

async function getDriveFile(id: string): Promise<DriveFile | null> {
  if (!safeId(id)) return null;
  const res = await driveFetch(`${API}/${encodeURIComponent(id)}?fields=${encodeURIComponent(FIELDS)}`);
  if (res.status === 404) return null;
  return await driveJson<DriveFile>(res);
}

async function listDriveFiles(filter: string): Promise<DriveFile[]> {
  const files: DriveFile[] = [];
  let pageToken: string | undefined;
  const seen = new Set<string>();
  while (true) {
    const params = new URLSearchParams({
      q: filter,
      fields: `nextPageToken,files(${FIELDS})`,
      pageSize: "100",
      spaces: "drive",
    });
    if (pageToken) params.set("pageToken", pageToken);
    const res = await driveFetch(`${API}?${params.toString()}`);
    const page = await driveJson<{ files?: DriveFile[]; nextPageToken?: string }>(res);
    if (Array.isArray(page.files)) files.push(...page.files);
    if (!page.nextPageToken) break;
    if (seen.has(page.nextPageToken)) throw ipcError("invalid_response");
    seen.add(page.nextPageToken);
    pageToken = page.nextPageToken;
  }
  files.sort((a, b) => a.id.localeCompare(b.id));
  return files;
}

async function listChildren(
  parent: string,
  role: string,
  key: string | null,
  mime?: string,
): Promise<DriveFile[]> {
  if (!safeId(parent) || (key !== null && !safeId(key))) {
    throw ipcError("invalid_restore");
  }
  let filter = `'${parent}' in parents and trashed = false and appProperties has { key='loopinRole' and value='${role}' }`;
  if (key !== null) filter += ` and appProperties has { key='loopinId' and value='${key}' }`;
  if (mime) filter += ` and mimeType = '${mime}'`;

  const raw = await listDriveFiles(filter);
  return raw.filter((file) => {
    if (role === "meeting" && key === null) {
      const fid = file.appProperties?.loopinId;
      return Boolean(fid && isUuidV4(fid) && matchesProps(file, parent, role, fid));
    }
    return matchesProps(file, parent, role, key) && (!mime || file.mimeType === mime);
  });
}

async function reserveId(): Promise<string> {
  const res = await driveFetch(`${API}/generateIds?count=1&space=drive`);
  const data = await driveJson<{ ids?: string[] }>(res);
  const id = data.ids?.[0];
  if (!id || !safeId(id)) throw ipcError("invalid_response");
  return id;
}

async function resolveRootId(): Promise<string> {
  const file = await getDriveFile("root");
  if (!file || file.mimeType !== FOLDER_MIME || file.trashed || !safeId(file.id)) {
    throw ipcError("invalid_response");
  }
  return file.id;
}

async function verifyFolder(id: string): Promise<DriveFolder> {
  if (id === "root") return { id: "root", name: "root" };
  if (!safeId(id)) throw ipcError("invalid_input");
  const file = await getDriveFile(id);
  if (!file || file.trashed || file.mimeType !== FOLDER_MIME) {
    throw ipcError("not_found");
  }
  return { id: file.id, name: file.name };
}

function buildMetadata(
  name: string,
  mimeType: string,
  parent: string,
  role: string,
  key: string | null,
  id?: string,
): Record<string, unknown> {
  const appProperties: Record<string, string> = { loopinRole: role };
  if (key !== null) appProperties.loopinId = key;
  const meta: Record<string, unknown> = { name, mimeType, parents: [parent], appProperties };
  if (id) meta.id = id;
  return meta;
}

async function ensureFolder(
  parent: string,
  role: string,
  key: string | null,
  name: string,
  existing?: DriveFile,
): Promise<DriveFile> {
  if (existing) {
    const needsMove = parent !== "root" && !existing.parents?.includes(parent);
    if (existing.name === name && !needsMove) return existing;
    const params = new URLSearchParams({ fields: FIELDS });
    if (needsMove) {
      params.set("addParents", parent);
      if (existing.parents && existing.parents.length > 0) {
        params.set("removeParents", existing.parents.join(","));
      }
    }
    const res = await driveFetch(`${API}/${encodeURIComponent(existing.id)}?${params.toString()}`, {
      method: "PATCH",
      headers: { "Content-Type": "application/json" },
      body: JSON.stringify({ name }),
    });
    return await driveJson<DriveFile>(res);
  }

  const id = await reserveId();
  const body = buildMetadata(name, FOLDER_MIME, parent, role, key, id);
  const res = await driveFetch(`${API}?fields=${encodeURIComponent(FIELDS)}`, {
    method: "POST",
    headers: { "Content-Type": "application/json" },
    body: JSON.stringify(body),
  });
  if (res.status === 409) {
    const existingFile = await getDriveFile(id);
    if (existingFile && matchesProps(existingFile, parent, role, key) && existingFile.mimeType === FOLDER_MIME) {
      return existingFile;
    }
    throw ipcError("conflict");
  }
  return await driveJson<DriveFile>(res);
}

async function getOrCreateLoopInRoot(sub: string): Promise<string> {
  const cached = await webDb.getDriveRootId(sub);
  const candidates = await listChildren("root", "root", null, FOLDER_MIME);
  const existing = (cached ? candidates.find((c) => c.id === cached) : undefined) ?? candidates[0];
  const folder = await ensureFolder("root", "root", null, ROOT_NAME, existing);
  await webDb.setDriveRootId(sub, folder.id);
  return folder.id;
}

async function findMeetingFolder(meetingId: string): Promise<DriveFile | undefined> {
  const filter = `trashed = false and mimeType = '${FOLDER_MIME}' and appProperties has { key='loopinRole' and value='meeting' } and appProperties has { key='loopinId' and value='${meetingId}' }`;
  const list = await listDriveFiles(filter);
  return list.find(
    (file) => safeId(file.id) && !file.trashed && file.mimeType === FOLDER_MIME && file.appProperties?.loopinId === meetingId,
  );
}

async function uploadMetadataJson(parent: string, key: string, jsonText: string): Promise<string> {
  const bodyBytes = new TextEncoder().encode(jsonText);
  if (bodyBytes.byteLength > METADATA_MAX) {
    throw ipcError("limit_exceeded", false, { kind: "limit", max: METADATA_MAX });
  }
  const existing = (await listChildren(parent, "metadata", key, "application/json"))[0];
  const id = existing ? existing.id : await reserveId();
  const method = existing ? "PATCH" : "POST";
  const url = existing
    ? `${UPLOAD}/${encodeURIComponent(existing.id)}?uploadType=multipart&fields=${encodeURIComponent(FIELDS)}`
    : `${UPLOAD}?uploadType=multipart&fields=${encodeURIComponent(FIELDS)}`;
  const meta = existing
    ? { name: "meeting.json" }
    : buildMetadata("meeting.json", "application/json", parent, "metadata", key, id);

  const boundary = `loopin-${crypto.randomUUID()}`;
  const body = [
    `--${boundary}\r\nContent-Type: application/json; charset=UTF-8\r\n\r\n${JSON.stringify(meta)}\r\n`,
    `--${boundary}\r\nContent-Type: application/json; charset=UTF-8\r\n\r\n${jsonText}\r\n`,
    `--${boundary}--\r\n`,
  ].join("");

  const sha = await sha256Hex(bodyBytes);
  const res = await driveFetch(url, {
    method,
    headers: { "Content-Type": `multipart/related; boundary=${boundary}` },
    body,
  });
  const file = res.status === 409
    ? await getDriveFile(id).then((f) => {
        if (!f) throw ipcError("conflict");
        return f;
      })
    : await driveJson<DriveFile>(res);

  if (file.id !== id || !matchesProps(file, parent, "metadata", key) || !checksumMatches(file, bodyBytes.byteLength, sha)) {
    throw ipcError("invalid_response");
  }
  return id;
}

function putBlobResumableXhr(
  sessionUrl: string,
  blob: Blob,
  mime: string,
  meetingId: string,
  uploadId: string,
): Promise<DriveFile> {
  return new Promise<DriveFile>((resolve, reject) => {
    const xhr = new XMLHttpRequest();
    xhr.open("PUT", sessionUrl);
    xhr.setRequestHeader("Content-Type", mime);
    xhr.upload.onprogress = (event) => {
      if (!event.lengthComputable || event.total <= 0) return;
      const percent = Math.min(100, Math.round((event.loaded * 100) / event.total));
      emitWebEvent("drive:upload-progress", {
        meetingId,
        uploadId,
        file: "media",
        phase: "uploading",
        acknowledgedBytes: event.loaded,
        uploadedBytes: event.loaded,
        totalBytes: event.total,
        percent,
      });
    };
    xhr.onload = () => {
      if (xhr.status === 200 || xhr.status === 201) {
        try {
          resolve(JSON.parse(xhr.responseText) as DriveFile);
        } catch {
          reject(ipcError("invalid_response"));
        }
        return;
      }
      if (xhr.status === 404) {
        reject(ipcError("not_found"));
        return;
      }
      reject(classifyHttpError(xhr.status));
    };
    xhr.onerror = () => reject(ipcError("network", true));
    xhr.ontimeout = () => reject(ipcError("timeout", true));
    xhr.send(blob);
  });
}

function isValidUploadSessionUrl(rawUrl: string): boolean {
  try {
    const u = new URL(rawUrl);
    return (
      u.protocol === "https:"
      && u.hostname === "www.googleapis.com"
      && !u.port
      && !u.username
      && !u.password
      && u.pathname.startsWith("/upload/drive/v3/files")
      && !u.hash
    );
  } catch {
    return false;
  }
}

async function uploadMediaBlob(
  parent: string,
  meetingId: string,
  lookupKey: string,
  fallbackKey: string | null,
  fileName: string,
  blob: Blob,
  mime: MediaMime,
): Promise<RemoteMedia> {
  if (blob.size === 0) throw ipcError("unsupported_media");
  const size = blob.size;
  const sha = await sha256Hex(blob);

  let existing = (await listChildren(parent, "media", lookupKey))[0];
  let activeKey = lookupKey;
  if (!existing && fallbackKey) {
    existing = (await listChildren(parent, "media", fallbackKey))[0];
    if (existing) activeKey = fallbackKey;
  }

  if (existing && existing.mimeType === mime && checksumMatches(existing, size, sha)) {
    return { fileId: existing.id, mime, sizeBytes: size, sha256: sha };
  }

  const id = existing ? existing.id : await reserveId();
  let updating = Boolean(existing);

  for (let restart = 0; restart <= 2; restart++) {
    const method = updating ? "PATCH" : "POST";
    const initUrl = updating
      ? `${UPLOAD}/${encodeURIComponent(id)}?uploadType=resumable&fields=${encodeURIComponent(FIELDS)}`
      : `${UPLOAD}?uploadType=resumable&fields=${encodeURIComponent(FIELDS)}`;
    const metadata = updating
      ? { name: fileName, mimeType: mime }
      : buildMetadata(fileName, mime, parent, "media", activeKey, id);

    const initRes = await driveFetch(initUrl, {
      method,
      headers: {
        "Content-Type": "application/json; charset=UTF-8",
        "X-Upload-Content-Type": mime,
        "X-Upload-Content-Length": String(size),
      },
      body: JSON.stringify(metadata),
    });

    if (initRes.status === 409 && !updating) {
      const remote = await getDriveFile(id);
      if (!remote || !matchesProps(remote, parent, "media", activeKey)) throw ipcError("conflict");
      if (remote.mimeType === mime && checksumMatches(remote, size, sha)) break;
      updating = true;
      if (restart === 2) throw ipcError("conflict");
      continue;
    }

    if (!initRes.ok) throw classifyHttpError(initRes.status);
    const sessionUrl = initRes.headers.get("location") ?? "";
    if (!isValidUploadSessionUrl(sessionUrl)) throw ipcError("invalid_response");

    const uploadId = crypto.randomUUID();
    emitWebEvent("drive:upload-progress", {
      meetingId,
      uploadId,
      file: "media",
      phase: "uploading",
      acknowledgedBytes: 0,
      uploadedBytes: 0,
      totalBytes: size,
      percent: 0,
    });

    try {
      const remote = await putBlobResumableXhr(sessionUrl, blob, mime, meetingId, uploadId);
      if (
        remote.id !== id
        || !matchesProps(remote, parent, "media", activeKey)
        || remote.mimeType !== mime
        || !checksumMatches(remote, size, sha)
      ) {
        emitWebEvent("drive:upload-progress", {
          meetingId, uploadId, file: "media", phase: "error",
          acknowledgedBytes: 0, uploadedBytes: 0, totalBytes: size, percent: 0,
        });
        throw ipcError("invalid_response");
      }
      emitWebEvent("drive:upload-progress", {
        meetingId, uploadId, file: "media", phase: "complete",
        acknowledgedBytes: size, uploadedBytes: size, totalBytes: size, percent: 100,
      });
      break;
    } catch (err) {
      emitWebEvent("drive:upload-progress", {
        meetingId, uploadId, file: "media", phase: "error",
        acknowledgedBytes: 0, uploadedBytes: 0, totalBytes: size, percent: 0,
      });
      const ipcErr = err as { messageKey?: string };
      if (ipcErr?.messageKey !== "not_found" || restart === 2) throw err;
      const remote = await getDriveFile(id);
      if (remote && matchesProps(remote, parent, "media", activeKey)) {
        if (remote.mimeType === mime && checksumMatches(remote, size, sha)) break;
        updating = true;
      }
    }
  }

  return { fileId: id, mime, sizeBytes: size, sha256: sha };
}

function compatibleRecordingModeForDesktop(
  mode: Exclude<RecordingMode, "none">,
  mime: MediaMime,
): Exclude<RecordingMode, "none"> {
  // Desktop LoopIn expects wasapi recordings to be audio/wav; web records audio/mp4 or audio/webm.
  // Serialize non-WAV web audio clips as "import" so desktop restore accepts them seamlessly.
  if (mode === "wasapi" && mime !== "audio/wav") return "import";
  return mode;
}

async function downloadMediaBlob(
  meetingId: string,
  remote: RemoteMedia,
): Promise<Blob> {
  const res = await driveFetch(`${API}/${encodeURIComponent(remote.fileId)}?alt=media`);
  if (!res.ok) throw classifyHttpError(res.status);
  const contentLengthHeader = res.headers.get("content-length");
  if (contentLengthHeader && Number(contentLengthHeader) !== remote.sizeBytes) {
    throw ipcError("invalid_restore");
  }

  const reader = res.body?.getReader();
  const chunks: Uint8Array<ArrayBuffer>[] = [];
  let received = 0;
  let lastPercent = -1;

  if (reader) {
    while (true) {
      const { done, value } = await reader.read();
      if (done) break;
      if (!value) continue;
      received += value.byteLength;
      if (received > remote.sizeBytes) throw ipcError("invalid_restore");
      chunks.push(new Uint8Array(value));
      const percent = remote.sizeBytes > 0 ? Math.min(100, Math.floor((received * 100) / remote.sizeBytes)) : 100;
      if (percent > lastPercent) {
        lastPercent = percent;
        emitWebEvent("drive:download-progress", {
          meetingId,
          downloadedBytes: received,
          totalBytes: remote.sizeBytes,
          percent,
        });
      }
    }
  } else {
    const buf = await res.arrayBuffer();
    received = buf.byteLength;
    chunks.push(new Uint8Array(buf));
    emitWebEvent("drive:download-progress", {
      meetingId,
      downloadedBytes: received,
      totalBytes: remote.sizeBytes,
      percent: 100,
    });
  }

  if (received !== remote.sizeBytes) throw ipcError("invalid_restore");
  const blob = new Blob(chunks, { type: remote.mime });
  const digest = await sha256Hex(blob);
  if (digest !== remote.sha256) throw ipcError("invalid_restore");
  return blob;
}

function isSafeSha256(value: unknown): value is string {
  return typeof value === "string" && /^[0-9a-f]{64}$/.test(value);
}

const VALID_MEDIA_MIMES = new Set<string>([
  "video/webm",
  "video/mp4",
  "video/quicktime",
  "audio/webm",
  "audio/wav",
  "audio/mpeg",
  "audio/mp4",
]);

function isValidRemoteMedia(mode: RecordingMode, media: RemoteMedia): boolean {
  if (!VALID_MEDIA_MIMES.has(media.mime)) return false;
  const compatible =
    (mode === "screen" && media.mime === "video/webm")
    || (mode === "wasapi" && !media.mime.startsWith("video/"))
    || mode === "import";
  return compatible && safeId(media.fileId) && media.sizeBytes > 0 && isSafeSha256(media.sha256);
}

function validateBundle(bundle: Bundle, expectedMeetingId: string): boolean {
  if (!bundle || typeof bundle !== "object") return false;
  if (bundle.schemaVersion < 1 || bundle.schemaVersion > 2) return false;
  const m = bundle.meeting;
  if (!m || m.id !== expectedMeetingId || !isUuidV4(m.id) || !m.title?.trim()) return false;
  if (m.updatedAt < m.createdAt) return false;

  if (bundle.recordings && bundle.recordings.length > 0) {
    let total = 0;
    const seen = new Set<string>();
    for (const rec of bundle.recordings) {
      if (!isUuidV4(rec.id) || seen.has(rec.id)) return false;
      seen.add(rec.id);
      if (!isValidRemoteMedia(rec.recordingMode, {
        fileId: rec.fileId,
        mime: rec.mime,
        sizeBytes: rec.sizeBytes,
        sha256: rec.sha256,
      })) {
        return false;
      }
      total += rec.durationMs;
    }
    if (total !== m.durationMs) return false;
  } else if (bundle.media) {
    if (!isValidRemoteMedia(m.recordingMode, bundle.media)) return false;
  } else if (m.recordingMode !== "none" || m.durationMs !== 0) {
    return false;
  }
  return true;
}

export const webDrive = {
  async listFolders(input: DriveListFoldersInput): Promise<DriveFolderList> {
    if (input.parentId && input.parentId !== "root" && !safeId(input.parentId)) {
      throw ipcError("invalid_input");
    }
    return await withDriveLock(async () => {
      const parentRef = input.parentId ?? "root";
      const parent = await verifyFolder(parentRef);
      const filter = `'${parentRef}' in parents and trashed = false and mimeType = '${FOLDER_MIME}'`;
      const raw = await listDriveFiles(filter);
      const folders: DriveFolder[] = raw
        .filter((file) => safeId(file.id) && !file.trashed && file.mimeType === FOLDER_MIME && file.appProperties?.loopinRole !== "meeting")
        .map((file) => ({ id: file.id, name: file.name }))
        .sort((a, b) => a.name.toLowerCase().localeCompare(b.name.toLowerCase()) || a.id.localeCompare(b.id));
      return { parent, folders };
    });
  },

  async createFolder(input: DriveCreateFolderInput): Promise<DriveFolder> {
    const name = validateFolderName(input.name);
    if (input.parentId && input.parentId !== "root" && !safeId(input.parentId)) {
      throw ipcError("invalid_input");
    }
    return await withDriveLock(async () => {
      const parentRef = input.parentId ?? "root";
      const parent = await verifyFolder(parentRef);
      const res = await driveFetch(`${API}?fields=${encodeURIComponent(FIELDS)}`, {
        method: "POST",
        headers: { "Content-Type": "application/json" },
        body: JSON.stringify({
          name,
          mimeType: FOLDER_MIME,
          parents: [parent.id === "root" ? "root" : parent.id],
        }),
      });
      const created = await driveJson<DriveFile>(res);
      return { id: created.id, name: created.name };
    });
  },

  async getTargetFolder(): Promise<DriveFolder | null> {
    const { sub } = webAuth.getValidToken();
    return await webDb.getTargetFolder(sub);
  },

  async setTargetFolder(input: DriveTargetFolderInput): Promise<DriveFolder | null> {
    if (input.folderId && input.folderId !== "root" && !safeId(input.folderId)) {
      throw ipcError("invalid_input");
    }
    return await withDriveLock(async () => {
      const { sub } = webAuth.getValidToken();
      if (!input.folderId) {
        await webDb.setTargetFolder(sub, null);
        return null;
      }
      const verified = await verifyFolder(input.folderId);
      if (verified.id === "root" && input.folderName?.trim()) {
        verified.name = input.folderName.trim();
      }
      await webDb.setTargetFolder(sub, verified);
      return verified;
    });
  },

  async syncMeeting(input: DriveSyncInput): Promise<DriveSyncResult> {
    if (!isUuidV4(input.meetingId)) throw ipcError("invalid_input");
    if (input.targetFolderId && input.targetFolderId !== "root" && !safeId(input.targetFolderId)) {
      throw ipcError("invalid_input");
    }
    return await withDriveLock(async () => {
      const { sub } = webAuth.getValidToken();
      const meeting = await webDb.getMeeting(input.meetingId);
      const expectedUpdatedAt = meeting.card.updatedAt;
      await webDb.setSyncState(input.meetingId, "syncing");
      emitWebEvent("drive:sync-status", { meetingId: input.meetingId, status: "syncing" });

      try {
        let rootId: string;
        if (input.targetFolderId) {
          const verified = await verifyFolder(input.targetFolderId);
          if (input.saveAsDefault) {
            if (verified.id === "root" && input.targetFolderName?.trim()) {
              verified.name = input.targetFolderName.trim();
            }
            await webDb.setTargetFolder(sub, verified);
          }
          rootId = verified.id === "root" ? await resolveRootId() : verified.id;
        } else {
          const savedFolder = await webDb.getTargetFolder(sub);
          if (savedFolder) {
            const verified = await verifyFolder(savedFolder.id);
            rootId = verified.id === "root" ? await resolveRootId() : verified.id;
          } else {
            rootId = await getOrCreateLoopInRoot(sub);
          }
        }

        const card = meeting.card;
        const folderName = `${meetingDate(card.createdAt)}_${sanitizeFolderName(card.title)}_${card.id.slice(0, 8)}`;
        const existingFolder = (await listChildren(rootId, "meeting", card.id, FOLDER_MIME))[0]
          ?? await findMeetingFolder(card.id);
        const folder = await ensureFolder(rootId, "meeting", card.id, folderName, existingFolder);

        const remoteRecordings: RemoteRecording[] = [];
        for (let index = 0; index < meeting.recordings.length; index++) {
          const clip = meeting.recordings[index];
          const stored = await webDb.getRecordingBlob(clip.id);
          if (!stored?.blob) continue;
          const ext = mimeExtension(clip.media.mime);
          const fileName = index === 0
            ? `recording.${ext}`
            : `recording_${index + 1}_${clip.id.slice(0, 8)}.${ext}`;
          const fallback = index === 0 ? card.id : null;
          const uploaded = await uploadMediaBlob(
            folder.id,
            card.id,
            clip.id,
            fallback,
            fileName,
            stored.blob,
            clip.media.mime,
          );
          remoteRecordings.push({
            id: clip.id,
            sortOrder: clip.sortOrder,
            recordingMode: compatibleRecordingModeForDesktop(clip.recordingMode, clip.media.mime),
            durationMs: clip.durationMs,
            createdAt: clip.createdAt,
            fileName,
            fileId: uploaded.fileId,
            mime: uploaded.mime,
            sizeBytes: uploaded.sizeBytes,
            sha256: uploaded.sha256,
          });
        }

        const totalRecDuration = remoteRecordings.reduce((acc, rec) => acc + rec.durationMs, 0);
        const lastRec = remoteRecordings.at(-1) ?? null;
        const media: RemoteMedia | null = lastRec
          ? { fileId: lastRec.fileId, mime: lastRec.mime, sizeBytes: lastRec.sizeBytes, sha256: lastRec.sha256 }
          : null;

        const bundle: Bundle = {
          schemaVersion: remoteRecordings.length > 1 ? 2 : 1,
          meeting: {
            id: card.id,
            title: card.title,
            createdAt: card.createdAt,
            updatedAt: card.updatedAt,
            durationMs: remoteRecordings.length > 0 ? totalRecDuration : 0,
            recordingMode: lastRec ? lastRec.recordingMode : "none",
            spokenLanguage: card.spokenLanguage,
            tags: card.tags,
            notesMarkdown: meeting.notesMarkdown,
            aiSummary: meeting.aiSummary,
          },
          transcriptSegments: meeting.transcriptSegments,
          bookmarks: meeting.bookmarks,
          actionItems: meeting.actionItems,
          media,
          ...(remoteRecordings.length > 0 ? { recordings: remoteRecordings } : {}),
        };

        const bodyText = JSON.stringify(bundle);
        const uploadId = crypto.randomUUID();
        const totalMetaBytes = new TextEncoder().encode(bodyText).byteLength;
        emitWebEvent("drive:upload-progress", {
          meetingId: card.id, uploadId, file: "metadata", phase: "uploading",
          acknowledgedBytes: 0, uploadedBytes: 0, totalBytes: totalMetaBytes, percent: 0,
        });
        let metaId: string;
        try {
          metaId = await uploadMetadataJson(folder.id, card.id, bodyText);
          emitWebEvent("drive:upload-progress", {
            meetingId: card.id, uploadId, file: "metadata", phase: "complete",
            acknowledgedBytes: totalMetaBytes, uploadedBytes: totalMetaBytes, totalBytes: totalMetaBytes, percent: 100,
          });
        } catch (err) {
          emitWebEvent("drive:upload-progress", {
            meetingId: card.id, uploadId, file: "metadata", phase: "error",
            acknowledgedBytes: 0, uploadedBytes: 0, totalBytes: totalMetaBytes, percent: 0,
          });
          throw err;
        }

        const syncedAt = Date.now();
        const applied = await webDb.setSyncState(card.id, "synced", {
          expectedUpdatedAt,
          lastSyncedAt: syncedAt,
          driveFolderId: folder.id,
          driveMetaFileId: metaId,
          driveMediaFileId: media?.fileId ?? null,
        });
        if (!applied) {
          emitWebEvent("drive:sync-status", { meetingId: card.id, status: "local_only" });
          throw ipcError("conflict");
        }
        emitWebEvent("drive:sync-status", { meetingId: card.id, status: "synced" });
        return { meetingId: card.id, status: "synced", lastSyncedAt: syncedAt };
      } catch (err) {
        const key = (err as { messageKey?: string })?.messageKey;
        if (key !== "conflict") {
          await webDb.setSyncState(input.meetingId, "sync_error").catch(() => {});
          emitWebEvent("drive:sync-status", { meetingId: input.meetingId, status: "sync_error" });
        }
        throw err;
      }
    });
  },

  async pullMeetings(): Promise<DrivePullResult> {
    return await withDriveLock(async () => {
      webAuth.getValidToken();
      const restoredMeetingIds: string[] = [];
      let skippedCount = 0;
      const failures: DrivePullFailure[] = [];

      const filter = `trashed = false and mimeType = '${FOLDER_MIME}' and appProperties has { key='loopinRole' and value='meeting' }`;
      const rawFolders = await listDriveFiles(filter);
      const folders = rawFolders.filter(
        (file) => safeId(file.id) && !file.trashed && file.mimeType === FOLDER_MIME && file.appProperties?.loopinId && isUuidV4(file.appProperties.loopinId),
      );

      for (const folder of folders) {
        const meetingId = folder.appProperties!.loopinId!;
        try {
          if (await webDb.hasMeeting(meetingId)) {
            skippedCount++;
            continue;
          }
          const metaFile = (await listChildren(folder.id, "metadata", meetingId, "application/json"))
            .find((f) => f.name === "meeting.json");
          if (!metaFile) throw ipcError("invalid_restore");

          const metaRes = await driveFetch(`${API}/${encodeURIComponent(metaFile.id)}?alt=media`);
          const bundle = await driveJson<Bundle>(metaRes);
          if (!validateBundle(bundle, meetingId)) throw ipcError("invalid_restore");

          const blobs: Array<{ id: string; mime: MediaMime; blob: Blob }> = [];
          const restoredClips = [];
          if (bundle.recordings && bundle.recordings.length > 0) {
            for (const rec of bundle.recordings) {
              const remote: RemoteMedia = {
                fileId: rec.fileId,
                mime: rec.mime,
                sizeBytes: rec.sizeBytes,
                sha256: rec.sha256,
              };
              const blob = await downloadMediaBlob(meetingId, remote);
              blobs.push({ id: rec.id, mime: rec.mime, blob });
              restoredClips.push({
                id: rec.id,
                meetingId,
                sortOrder: rec.sortOrder,
                recordingMode: rec.recordingMode === "none" ? "import" : rec.recordingMode,
                media: { playbackPath: `loopin-web-rec:${rec.id}`, mime: rec.mime },
                durationMs: rec.durationMs,
                createdAt: rec.createdAt,
              });
            }
          } else if (bundle.media) {
            const clipId = bundle.transcriptSegments.find((s) => s.recordingId)?.recordingId ?? crypto.randomUUID();
            const blob = await downloadMediaBlob(meetingId, bundle.media);
            blobs.push({ id: clipId, mime: bundle.media.mime, blob });
            restoredClips.push({
              id: clipId,
              meetingId,
              sortOrder: 0,
              recordingMode: bundle.meeting.recordingMode === "none" ? "import" : bundle.meeting.recordingMode,
              media: { playbackPath: `loopin-web-rec:${clipId}`, mime: bundle.media.mime },
              durationMs: bundle.meeting.durationMs,
              createdAt: bundle.meeting.updatedAt,
            });
          }

          const latestClip = restoredClips.at(-1) ?? null;
          const restoredMeeting: Meeting = {
            card: {
              id: bundle.meeting.id,
              title: bundle.meeting.title,
              createdAt: bundle.meeting.createdAt,
              updatedAt: bundle.meeting.updatedAt,
              durationMs: bundle.meeting.durationMs,
              recordingMode: bundle.meeting.recordingMode,
              spokenLanguage: bundle.meeting.spokenLanguage,
              syncStatus: "synced",
              tags: bundle.meeting.tags ?? [],
            },
            media: latestClip ? { ...latestClip.media } : null,
            recordings: restoredClips,
            notesMarkdown: bundle.meeting.notesMarkdown ?? "",
            aiSummary: bundle.meeting.aiSummary ?? null,
            lastSyncedAt: Date.now(),
            transcriptSegments: bundle.transcriptSegments ?? [],
            bookmarks: bundle.bookmarks ?? [],
            actionItems: bundle.actionItems ?? [],
          };

          const didRestore = await webDb.restoreMeeting(restoredMeeting, blobs, {
            folderId: folder.id,
            metaFileId: metaFile.id,
            mediaFileId: bundle.media?.fileId ?? null,
          });
          if (didRestore) restoredMeetingIds.push(meetingId);
          else skippedCount++;
        } catch (err) {
          const failure = (typeof err === "object" && err !== null && "messageKey" in err)
            ? (err as ReturnType<typeof ipcError>)
            : ipcError("invalid_restore");
          failures.push({ driveFolderId: folder.id, error: failure });
        }
      }

      return { restoredMeetingIds, skippedCount, failures };
    });
  },
};
