export type Id = string;
export type Ms = number;
export type DbDate = string;
export type UiLanguage = "vi" | "en" | "ja";
export type SpokenLanguage = "vi-VN" | "en-US" | "ja-JP";
export type SegmentLanguage = UiLanguage | "und";
export type WhisperLanguage = UiLanguage | "auto";
export type SummaryLanguage = UiLanguage | "match_ui";
export type Theme = "light" | "dark";
export type RecordingMode = "none" | "screen" | "wasapi" | "import";
export type MediaMime = "video/webm" | "audio/webm" | "audio/wav" | "audio/mpeg" | "audio/mp4";
export type ScreenMime = "video/webm";
export type SyncStatus = "local_only" | "syncing" | "synced" | "sync_error";
export type SegmentSource = "live" | "whisper";
export type WhisperProvider = "openai" | "groq";
export type AiProvider = "custom" | "openai" | "groq" | "gemini";
export type ExportFormat = "md" | "txt" | "pdf";
export type SessionState = "recording" | "paused";
export type UploadFile = "media" | "metadata";
export type UploadPhase = "uploading" | "complete" | "error";
export type SearchField = "title" | "tags" | "notes" | "transcript";

export type MeetingRef = { meetingId: Id };
export type ChildRef = { meetingId: Id; id: Id };
export type ListCursor = { updatedAt: Ms; id: Id };
export type SearchCursor = ListCursor & { field: SearchField };
export type ListInput = { limit: number; cursor: ListCursor | null };
export type SearchInput = { query: string; limit: number; cursor: SearchCursor | null };
export type MeetingCard = {
  id: Id; title: string; createdAt: Ms; updatedAt: Ms; durationMs: Ms;
  recordingMode: RecordingMode; spokenLanguage: SpokenLanguage;
  syncStatus: SyncStatus; tags: string[];
};
export type MeetingPage = { items: MeetingCard[]; nextCursor: ListCursor | null };
export type SearchHit = { meeting: MeetingCard; field: SearchField };
export type SearchPage = { items: SearchHit[]; nextCursor: SearchCursor | null };
export type Media = { playbackPath: string | null; mime: MediaMime };
export type AiSummary = { language: UiLanguage; executiveSummary: string; keyDecisions: string[] };
export type Meeting = {
  card: MeetingCard; media: Media | null; notesMarkdown: string;
  aiSummary: AiSummary | null; lastSyncedAt: Ms | null;
  transcriptSegments: TranscriptSegment[]; bookmarks: Bookmark[]; actionItems: ActionItem[];
};
export type CreateMeetingInput = { id: Id; title: string; spokenLanguage: SpokenLanguage };
export type UpdateMeetingInput = MeetingRef & { change: MeetingChange };
export type MeetingChange =
  | { field: "title"; value: string }
  | { field: "spoken_language"; value: SpokenLanguage }
  | { field: "notes_markdown"; value: string }
  | { field: "tags"; value: string[] };
export type LiveSegmentInput = { id: Id; startMs: Ms; endMs: Ms; text: string; language: UiLanguage };
export type SaveSegmentsInput = MeetingRef & { segments: LiveSegmentInput[] };
export type TranscriptSegment = Omit<LiveSegmentInput, "language"> & MeetingRef & {
  source: SegmentSource; language: SegmentLanguage;
};
export type BookmarkInput = ChildRef & { timestampMs: Ms; label: string | null };
export type Bookmark = BookmarkInput & { createdAt: Ms };
export type ActionItemInput = ChildRef & {
  text: string; assignee: string | null; dueDate: DbDate | null;
  completed: boolean; sortOrder: number;
};
export type ActionItem = ActionItemInput;
export type SummaryEndpoint = { baseUrl: string; model: string };
export type Settings = {
  theme: Theme; uiLanguage: UiLanguage; spokenLanguage: SpokenLanguage;
  whisperLanguage: WhisperLanguage; summaryLanguage: SummaryLanguage;
  summaryEndpoint: SummaryEndpoint | null;
  summaryModel: string | null;
  aiProvider: AiProvider; whisperProvider: WhisperProvider;
};
export type SettingInput =
  | { key: "theme"; value: Theme }
  | { key: "ui_language"; value: UiLanguage }
  | { key: "spoken_language"; value: SpokenLanguage }
  | { key: "whisper_language"; value: WhisperLanguage }
  | { key: "summary_language"; value: SummaryLanguage }
  | { key: "summary_endpoint"; value: SummaryEndpoint | null }
  | { key: "summary_model"; value: string | null }
  | { key: "ai_provider"; value: AiProvider }
  | { key: "whisper_provider"; value: WhisperProvider };
export type SessionRef = { sessionId: Id };
export type StartScreenInput = MeetingRef & SessionRef & { mime: ScreenMime };
export type RecordingSession = MeetingRef & SessionRef & { state: SessionState; activeMs: Ms };
export type FinalizeScreenInput = SessionRef & { chunkCount: number; activeMs: Ms };
export type ChunkHeaders = SessionRef & { sequence: number; activeMs: Ms };
export type ChunkAck = { nextSequence: number; bytesCommitted: number };
export type SavedRecording = { meeting: MeetingCard; media: Media };
export type StartWasapiInput = MeetingRef & SessionRef & { loopback: boolean; mic: boolean };
export type WasapiStarted = { session: RecordingSession; loopback: boolean; mic: boolean };
export type RecoveryEntry =
  | (SessionRef & { status: "recovered"; saved: SavedRecording })
  | (SessionRef & MeetingRef & { status: "discarded_empty" })
  | (SessionRef & MeetingRef & { status: "failed"; error: IpcError });
export type AuthState =
  | { status: "signed_out"; reason: "session_expired" | null }
  | { status: "signing_in" }
  | { status: "signed_in"; email: string; name: string | null; picture: string | null };
export type DriveSyncResult = MeetingRef & { status: SyncStatus; lastSyncedAt: Ms };
export type DrivePullFailure = { driveFolderId: string; error: IpcError };
export type DrivePullResult = { restoredMeetingIds: Id[]; skippedCount: number; failures: DrivePullFailure[] };
export type KeyRef = { provider: AiProvider };
export type SaveApiKeyInput = KeyRef & { key: string };
export type TranscribeInput = MeetingRef & { provider: WhisperProvider; language: WhisperLanguage };
export type SummaryInput = MeetingRef & { provider: AiProvider; language: SummaryLanguage };
export type ExportInput = MeetingRef & { format: ExportFormat; expectedUpdatedAt: Ms };
export type ExportResult = { format: ExportFormat; fileName: string };

export type ErrorKey =
  | "invalid_input" | "not_found" | "conflict" | "busy" | "cancelled" | "permission_denied"
  | "unsupported_media" | "capture_unavailable" | "capture_degraded" | "capture_interrupted"
  | "empty_recording" | "out_of_order" | "limit_exceeded" | "disk_io" | "database"
  | "credentials_unavailable" | "google_setup_required" | "auth_required" | "reauth_required" | "oauth_failed" | "timeout"
  | "key_missing" | "provider_rejected" | "invalid_response" | "rate_limited" | "network"
  | "invalid_restore" | "print_failed" | "internal";
export type ErrorDetails = { kind: "sequence"; expectedSequence: number } | { kind: "limit"; max: number };
export type IpcError = { messageKey: ErrorKey; retryable: boolean; details: ErrorDetails | null };
export type WasapiLevelEvent = SessionRef & {
  activeMs: Ms; micRms: number | null; loopbackRms: number | null; mixRms: number;
};
export type RecordingErrorEvent = SessionRef & { error: IpcError; recoverable: boolean };
export type DriveProgressEvent = MeetingRef & {
  uploadId: Id; file: UploadFile; phase: UploadPhase; acknowledgedBytes: number; uploadedBytes: number; totalBytes: number; percent: number;
};
export type MeetLiteEvents = {
  "recording:wasapi-level": WasapiLevelEvent;
  "recording:error": RecordingErrorEvent;
  "drive:upload-progress": DriveProgressEvent;
  "drive:sync-status": MeetingRef & { status: SyncStatus };
  "drive:download-progress": MeetingRef & { downloadedBytes: number; totalBytes: number; percent: number };
  "auth:state-changed": AuthState;
};
