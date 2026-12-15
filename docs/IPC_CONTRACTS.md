# MeetLite Tauri v2 IPC contracts

Commands are registered only for the trusted local `main` window. JSON commands take one named argument, `input`, containing the indicated DTO, or no arguments when shown without input. Rust also receives `s: State<'_, AppState>` for every command and injects the calling `WebviewWindow` where indicated. TypeScript signatures below are wrapper signatures over `invoke` from `@tauri-apps/api/core`. Rust commands are `async fn` and return `Result<T, IpcError>`. `State` and the raw request use Tauri injection. Blocking I/O and CPU work run on workers. Use Tauri's v2 [command invocation and raw request API](https://v2.tauri.app/develop/calling-rust/).

JSON fields use camelCase, and enum values use snake_case unless the value is explicitly renamed. All DTO properties are required. Rust `Option<T>` is sent as JSON `null` and always appears on output. On input, reject absent keys even for nullable fields (use required nullable deserialization) and reject unknown keys. A `()` response is JSON `null`. UUIDs are canonical lowercase v4, numeric quantities are nonnegative integers up to `Number.MAX_SAFE_INTEGER` unless the Rust type is narrower, `DbDate` is a Gregorian ISO date, and `Ms` is a millisecond timestamp or offset as indicated by the field. `label`, `assignee` and `dueDate` use `null` to clear. No DTO exposes tokens, credentials from storage, a Drive resumable URL, a user-selected filesystem path, or raw provider errors. Meeting details expose a checked local playback path only.

## Commands and exact signatures

In the Rust column `S` means `State<'_, AppState>`, `W` means `WebviewWindow` and `R<T>` means `Result<T, IpcError>`. All Rust signatures have the `async fn` prefix. Every TypeScript signature returns a promise that rejects with the structured `IpcError` on service errors. Map transport failures to the same `internal` error shape locally.

| Rust command | TypeScript wrapper | Behavior |
| --- | --- | --- |
| `list_meetings(s: S, input: ListInput) -> R<MeetingPage>` | `list_meetings(input: ListInput): Promise<MeetingPage>` | Keyset page by latest edit. |
| `get_meeting(s: S, input: MeetingRef) -> R<Meeting>` | `get_meeting(input: MeetingRef): Promise<Meeting>` | Transactional snapshot with bounded playback path validation. |
| `create_meeting(s: S, input: CreateMeetingInput) -> R<Meeting>` | `create_meeting(input: CreateMeetingInput): Promise<Meeting>` | Insert client-generated ID, title and spoken language. Same ID and same initial user fields return the existing row. A changed replay conflicts. |
| `update_meeting(s: S, input: UpdateMeetingInput) -> R<Meeting>` | `update_meeting(input: UpdateMeetingInput): Promise<Meeting>` | One validated field per call. Empty notes and tags are accepted. Trim titles and reject empty titles. |
| `delete_meeting(s: S, input: MeetingRef) -> R<()>` | `delete_meeting(input: MeetingRef): Promise<null>` | Local cascading delete with durable media cleanup. Missing ID is a successful replay. |
| `search_meetings(s: S, input: SearchInput) -> R<SearchPage>` | `search_meetings(input: SearchInput): Promise<SearchPage>` | Literal normalized search with deterministic ranking and pagination. |
| `save_transcript_segments(s: S, input: SaveSegmentsInput) -> R<Vec<TranscriptSegment>>` | `save_transcript_segments(input: SaveSegmentsInput): Promise<TranscriptSegment[]>` | Atomically insert 1–100 finalized live segments, return them in input order. Same IDs and values replay safely. Duplicate IDs within one request or changed existing IDs conflict. |
| `upsert_bookmark(s: S, input: BookmarkInput) -> R<Bookmark>` | `upsert_bookmark(input: BookmarkInput): Promise<Bookmark>` | Preserve creation time, replace timestamp and nullable label. |
| `delete_bookmark(s: S, input: ChildRef) -> R<()>` | `delete_bookmark(input: ChildRef): Promise<null>` | Delete scoped ID. Missing child is success if parent exists. |
| `upsert_action_item(s: S, input: ActionItemInput) -> R<ActionItem>` | `upsert_action_item(input: ActionItemInput): Promise<ActionItem>` | Replace the supplied fields. Ties in sort order use ascending ID. |
| `delete_action_item(s: S, input: ChildRef) -> R<()>` | `delete_action_item(input: ChildRef): Promise<null>` | Delete scoped ID. Missing child is success if parent exists. |
| `get_settings(s: S) -> R<Settings>` | `get_settings(): Promise<Settings>` | Read the settings snapshot, including both provider preferences. |
| `set_setting(s: S, input: SettingInput) -> R<Settings>` | `set_setting(input: SettingInput): Promise<Settings>` | Set one typed value and return the current settings snapshot. |
| `start_recording_session(s: S, input: StartScreenInput) -> R<RecordingSession>` | `start_recording_session(input: StartScreenInput): Promise<RecordingSession>` | Reserve one capture and begin the WebM journal. Identical active start replays by session ID. |
| `append_recording_chunk(s: S, request: tauri::ipc::Request<'_>) -> R<ChunkAck>` | `append_recording_chunk(input: ChunkHeaders, bytes: ArrayBuffer): Promise<ChunkAck>` | Raw body and headers below. Acknowledge durable journal-and-file commitment. |
| `finalize_recording_session(s: S, input: FinalizeScreenInput) -> R<SavedRecording>` | `finalize_recording_session(input: FinalizeScreenInput): Promise<SavedRecording>` | Seal the contiguous prefix after the last recorder event. Publish once and replay after an uncertain completion. |
| `recover_incomplete_recordings(s: S) -> R<RecoveryEntry[]>` | `recover_incomplete_recordings(): Promise<RecoveryEntry[]>` | Return the latest startup outcomes and retry inactive preserved journals. Skip live sessions. Idempotent publish. |
| `start_wasapi_recording(s: S, input: StartWasapiInput) -> R<WasapiStarted>` | `start_wasapi_recording(input: StartWasapiInput): Promise<WasapiStarted>` | Start with at least one requested endpoint available. Return enabled sources. Replaying an identical active start returns its current session. |
| `pause_wasapi_recording(s: S, input: SessionRef) -> R<RecordingSession>` | `pause_wasapi_recording(input: SessionRef): Promise<RecordingSession>` | Stop admitting frames at a worker boundary and checkpoint. Paused is a successful replay. |
| `resume_wasapi_recording(s: S, input: SessionRef) -> R<RecordingSession>` | `resume_wasapi_recording(input: SessionRef): Promise<RecordingSession>` | Resume at the next frame after resetting capture queues. Recording is a successful replay. |
| `set_wasapi_gains(s: S, input: WasapiGains) -> R<()>` | `set_wasapi_gains(input: WasapiGains): Promise<null>` | Set the microphone and system gain from 0 to 1. Zero mutes the source. |
| `stop_wasapi_recording(s: S, input: SessionRef) -> R<SavedRecording>` | `stop_wasapi_recording(input: SessionRef): Promise<SavedRecording>` | Stop streams, drain committed worker state, finalize WAV and attach. Replays return the existing attachment. |
| `import_audio_file(s: S, window: W, input: MeetingRef) -> R<SavedRecording>` | `import_audio_file(input: MeetingRef): Promise<SavedRecording>` | Rust opens a native picker, verifies selected media, stages a copy, and attaches. Dialog dismissal returns `cancelled`. |
| `google_login(window: W, input: GoogleLoginInput) -> R<AuthState>` | `googleLogin(uiLang: UiLanguage): Promise<AuthState>` | Wait for external browser flow and credential verification. Reject concurrent Google operations as `busy`. |
| `google_cancel_login(window: W) -> R<()>` | `googleCancelLogin(): Promise<null>` | Close a pending loopback callback listener. The waiting login returns `cancelled`. A consumed callback proceeds through credential exchange. |
| `google_logout(window: W) -> R<AuthState>` | `googleLogout(): Promise<AuthState>` | Clear local credentials and attempt revocation. Missing credentials count as cleared. Concurrent Google operations return `busy`. |
| `google_get_auth_state(s: S) -> R<AuthState>` | `google_get_auth_state(): Promise<AuthState>` | Read local identity and credential availability without waiting for network requests. |
| `drive_sync_meeting(s: S, input: MeetingRef) -> R<DriveSyncResult>` | `driveSync(input: MeetingRef): Promise<DriveSyncResult>` | Upload a snapshot under the active account. Edits during upload preserve `syncing` until the job settles, then the edited meeting returns to `local_only` with `conflict`. |
| `drive_pull_meetings(s: S) -> R<DrivePullResult>` | `drive_pull_meetings(): Promise<DrivePullResult>` | Pull app-owned absent meeting IDs and report per-item failures. Top-level authorization, listing or transport failure rejects. |
| `save_api_key(s: S, input: SaveApiKeyInput) -> R<()>` | `saveApiKey(input: SaveApiKeyInput): Promise<null>` | Write or replace one provider credential. A custom key requires a configured endpoint and is bound to its origin. |
| `has_api_key(s: S, input: KeyRef) -> R<bool>` | `hasApiKey(input: KeyRef): Promise<boolean>` | Return whether the provider credential is usable, checking the current origin for a custom key. A credential backend failure rejects. |
| `delete_api_key(s: S, input: KeyRef) -> R<()>` | `delete_api_key(input: KeyRef): Promise<null>` | Delete a credential. An absent entry is a successful replay. |
| `transcribe_meeting_whisper(s: S, input: TranscribeInput) -> R<TranscriptSegment[]>` | `transcribe(input: TranscribeInput): Promise<TranscriptSegment[]>` | With explicit user action, stream a saved recording up to 25 MB to the selected provider. Atomically replace Whisper segments and preserve live segments. |
| `generate_meeting_summary(s: S, input: SummaryInput) -> R<Meeting>` | `generate_meeting_summary(input: SummaryInput): Promise<Meeting>` | Snapshot notes and transcript, resolve output language and validate structured output. Append generated action items with new UUIDs and sort orders after existing items. Commit summary and new items together only if the meeting revision is unchanged. |
| `export_meeting_file(s: S, window: W, input: ExportInput) -> R<ExportResult>` | `export_meeting_file(input: ExportInput): Promise<ExportResult>` | Save dialog for MD, TXT or PDF. Render the prepared print view for PDF. Return actual saved basename and format after publish. |

`ListInput` and `SearchInput` accept limits 1–100. Child writes and deletes require an existing visible parent and reject an ID belonging to a different parent. Finalized media is immutable and may only be removed by deleting the meeting. Request IDs for sessions are client-generated. A completed screen or WASAPI operation can be identified in SQLite by the attached basename, even after restarting. Session ID reuse with different inputs conflicts. Commands requiring a saved file or a credential return `not_found` or `key_missing`, respectively. Serialize simultaneous summary submissions for the same meeting, and serialize transcription submissions for the same meeting. Enforce the field bounds in [the schema](DB_SCHEMA.md).

### Binary append

Call `invoke<ChunkAck>("append_recording_chunk", bytes, { headers })` with a raw `ArrayBuffer`. Set `x-meetlite-session-id`, `x-meetlite-sequence` and `x-meetlite-active-ms` from `ChunkHeaders.sessionId`, `sequence` and `activeMs`. Numeric values are unsigned canonical decimal ASCII, with `0` the single spelling for zero. Read exactly one value for each header case-insensitively. Reject JSON IPC bodies, bodies outside 1–33,554,432 bytes, and missing, duplicate or invalid headers. Sequences run from 0 through 4,294,967,294. A retry with the same sequence requires identical length, SHA-256 and active timestamp. For a new chunk, reject timestamps below the prior committed timestamp. A future sequence returns `out_of_order` with the expected value. A bad replay returns `conflict`. The ack describes the acknowledged chunk's cumulative end offset and sequence + 1, including a duplicate ack. Finalize accepts `chunkCount=0` only to retire an empty session and returns `empty_recording` after cleanup. Nonempty finalize requires an exact chunk count and an active time at least as large as the last checkpoint. The saved meeting's `durationMs` reflects probed media duration or committed WAV frames.

## Rust DTOs

DTO declarations below omit derives, visibility and Serde attributes. Structs use `rename_all = "camelCase"`. Tagged enums use `tag` as shown, `rename_all = "snake_case"` for variants and `rename_all_fields = "camelCase"`. Unit enum wire names match the TypeScript literals below, including explicit renames for `ViVn`, `EnUs`, and `JaJp`.

```rust
type Id = String;
type Ms = u64;
type DbDate = String;
enum UiLanguage { Vi, En, Ja }
enum SpokenLanguage { ViVn, EnUs, JaJp }
enum SegmentLanguage { Vi, En, Ja, Und }
enum WhisperLanguage { Auto, Vi, En, Ja }
enum SummaryLanguage { MatchUi, Vi, En, Ja }
enum Theme { Light, Dark }
enum RecordingMode { None, Screen, Wasapi, Import }
enum MediaMime { VideoWebm, AudioWebm, AudioWav, AudioMpeg, AudioMp4 }
enum ScreenMime { VideoWebm }
enum SyncStatus { LocalOnly, Syncing, Synced, SyncError }
enum SegmentSource { Live, Whisper }
enum WhisperProvider { Openai, Groq }
enum AiProvider { Custom, Openai, Groq, Gemini }
enum ExportFormat { Md, Txt, Pdf }
enum SessionState { Recording, Paused }
enum UploadFile { Media, Metadata }
enum UploadPhase { Uploading, Complete, Error }
enum SearchField { Title, Tags, Notes, Transcript }

struct MeetingRef { meeting_id: Id }
struct ChildRef { meeting_id: Id, id: Id }
struct ListCursor { updated_at: Ms, id: Id }
struct SearchCursor { field: SearchField, updated_at: Ms, id: Id }
struct ListInput { limit: u32, cursor: Option<ListCursor> }
struct SearchInput { query: String, limit: u32, cursor: Option<SearchCursor> }
struct MeetingCard {
    id: Id, title: String, created_at: Ms, updated_at: Ms, duration_ms: Ms,
    recording_mode: RecordingMode, spoken_language: SpokenLanguage,
    sync_status: SyncStatus, tags: Vec<String>,
}
struct MeetingPage { items: Vec<MeetingCard>, next_cursor: Option<ListCursor> }
struct SearchHit { meeting: MeetingCard, field: SearchField }
struct SearchPage { items: Vec<SearchHit>, next_cursor: Option<SearchCursor> }
struct Media { playback_path: Option<String>, mime: MediaMime }
struct AiSummary { language: UiLanguage, executive_summary: String, key_decisions: Vec<String> }
struct Meeting {
    card: MeetingCard, media: Option<Media>, notes_markdown: String,
    ai_summary: Option<AiSummary>, last_synced_at: Option<Ms>,
    transcript_segments: Vec<TranscriptSegment>, bookmarks: Vec<Bookmark>,
    action_items: Vec<ActionItem>,
}
struct CreateMeetingInput { id: Id, title: String, spoken_language: SpokenLanguage }
struct UpdateMeetingInput { meeting_id: Id, change: MeetingChange }
// tag = "field"
enum MeetingChange {
    Title { value: String }, SpokenLanguage { value: SpokenLanguage },
    NotesMarkdown { value: String }, Tags { value: Vec<String> },
}
struct LiveSegmentInput { id: Id, start_ms: Ms, end_ms: Ms, text: String, language: UiLanguage }
struct SaveSegmentsInput { meeting_id: Id, segments: Vec<LiveSegmentInput> }
struct TranscriptSegment {
    id: Id, meeting_id: Id, start_ms: Ms, end_ms: Ms, text: String,
    source: SegmentSource, language: SegmentLanguage,
}
struct BookmarkInput { id: Id, meeting_id: Id, timestamp_ms: Ms, label: Option<String> }
struct Bookmark { id: Id, meeting_id: Id, timestamp_ms: Ms, label: Option<String>, created_at: Ms }
struct ActionItemInput {
    id: Id, meeting_id: Id, text: String, assignee: Option<String>,
    due_date: Option<DbDate>, completed: bool, sort_order: u32,
}
type ActionItem = ActionItemInput;
struct SummaryEndpoint { base_url: String, model: String }
struct Settings {
    theme: Theme, ui_language: UiLanguage, spoken_language: SpokenLanguage,
    whisper_language: WhisperLanguage, summary_language: SummaryLanguage,
    summary_endpoint: Option<SummaryEndpoint>, summary_model: Option<String>, ai_provider: AiProvider,
    whisper_provider: WhisperProvider,
}
// tag = "key"
enum SettingInput {
    Theme { value: Theme }, UiLanguage { value: UiLanguage },
    SpokenLanguage { value: SpokenLanguage }, WhisperLanguage { value: WhisperLanguage },
    SummaryLanguage { value: SummaryLanguage }, SummaryEndpoint { value: Option<SummaryEndpoint> },
    AiProvider { value: AiProvider }, WhisperProvider { value: WhisperProvider },
    SummaryModel { value: Option<String> },
}
struct SessionRef { session_id: Id }
struct StartScreenInput { meeting_id: Id, session_id: Id, mime: ScreenMime }
struct RecordingSession { session_id: Id, meeting_id: Id, state: SessionState, active_ms: Ms }
struct FinalizeScreenInput { session_id: Id, chunk_count: u32, active_ms: Ms }
struct ChunkAck { next_sequence: u32, bytes_committed: u64 }
struct SavedRecording { meeting: MeetingCard, media: Media }
struct StartWasapiInput { meeting_id: Id, session_id: Id, loopback: bool, mic: bool }
struct WasapiGains { session_id: Id, mic: f32, system: f32 }
struct WasapiStarted { session: RecordingSession, loopback: bool, mic: bool }
// tag = "status"
enum RecoveryEntry {
    Recovered { session_id: Id, saved: SavedRecording },
    DiscardedEmpty { session_id: Id, meeting_id: Id },
    Failed { session_id: Id, meeting_id: Id, error: IpcError },
}
// tag = "status"
enum AuthState {
    SignedOut { reason: Option<AuthReason> }, SigningIn {},
    SignedIn { email: String, name: Option<String>, picture: Option<String> },
}
enum AuthReason { SessionExpired }
struct GoogleLoginInput { ui_lang: UiLanguage }
struct DriveSyncResult { meeting_id: Id, status: SyncStatus, last_synced_at: Ms }
struct DrivePullFailure { drive_folder_id: String, error: IpcError }
struct DrivePullResult { restored_meeting_ids: Vec<Id>, skipped_count: u32, failures: Vec<DrivePullFailure> }
struct KeyRef { provider: AiProvider }
struct SaveApiKeyInput { provider: AiProvider, key: String }
struct TranscribeInput { meeting_id: Id, provider: WhisperProvider, language: WhisperLanguage }
struct SummaryInput { meeting_id: Id, provider: AiProvider, language: SummaryLanguage }
struct ExportInput { meeting_id: Id, format: ExportFormat, expected_updated_at: Ms }
struct ExportResult { format: ExportFormat, file_name: String }
```

For `ScreenMime::VideoWebm` and `MediaMime` use the exact MIME spellings below via Serde renames. Transport filenames are data. The native picker owns the actual destination. `expectedUpdatedAt` is the rendered snapshot revision. Recheck it after the Save Dialog and before publishing, and return `conflict` if it changed.

## TypeScript DTOs

```ts
type Id = string;
type Ms = number;
type DbDate = string;
type UiLanguage = "vi" | "en" | "ja";
type SpokenLanguage = "vi-VN" | "en-US" | "ja-JP";
type SegmentLanguage = UiLanguage | "und";
type WhisperLanguage = UiLanguage | "auto";
type SummaryLanguage = UiLanguage | "match_ui";
type Theme = "light" | "dark";
type RecordingMode = "none" | "screen" | "wasapi" | "import";
type MediaMime = "video/webm" | "audio/webm" | "audio/wav" | "audio/mpeg" | "audio/mp4";
type ScreenMime = "video/webm";
type SyncStatus = "local_only" | "syncing" | "synced" | "sync_error";
type SegmentSource = "live" | "whisper";
type WhisperProvider = "openai" | "groq";
type AiProvider = "custom" | "openai" | "groq" | "gemini";
type ExportFormat = "md" | "txt" | "pdf";
type SessionState = "recording" | "paused";
type UploadFile = "media" | "metadata";
type UploadPhase = "uploading" | "complete" | "error";
type SearchField = "title" | "tags" | "notes" | "transcript";

type MeetingRef = { meetingId: Id };
type ChildRef = { meetingId: Id; id: Id };
type ListCursor = { updatedAt: Ms; id: Id };
type SearchCursor = ListCursor & { field: SearchField };
type ListInput = { limit: number; cursor: ListCursor | null };
type SearchInput = { query: string; limit: number; cursor: SearchCursor | null };
type MeetingCard = {
  id: Id; title: string; createdAt: Ms; updatedAt: Ms; durationMs: Ms;
  recordingMode: RecordingMode; spokenLanguage: SpokenLanguage;
  syncStatus: SyncStatus; tags: string[];
};
type MeetingPage = { items: MeetingCard[]; nextCursor: ListCursor | null };
type SearchHit = { meeting: MeetingCard; field: SearchField };
type SearchPage = { items: SearchHit[]; nextCursor: SearchCursor | null };
type Media = { playbackPath: string | null; mime: MediaMime };
type AiSummary = { language: UiLanguage; executiveSummary: string; keyDecisions: string[] };
type Meeting = {
  card: MeetingCard; media: Media | null; notesMarkdown: string;
  aiSummary: AiSummary | null; lastSyncedAt: Ms | null;
  transcriptSegments: TranscriptSegment[]; bookmarks: Bookmark[]; actionItems: ActionItem[];
};
type CreateMeetingInput = { id: Id; title: string; spokenLanguage: SpokenLanguage };
type UpdateMeetingInput = MeetingRef & { change: MeetingChange };
type MeetingChange =
  | { field: "title"; value: string }
  | { field: "spoken_language"; value: SpokenLanguage }
  | { field: "notes_markdown"; value: string }
  | { field: "tags"; value: string[] };
type LiveSegmentInput = { id: Id; startMs: Ms; endMs: Ms; text: string; language: UiLanguage };
type SaveSegmentsInput = MeetingRef & { segments: LiveSegmentInput[] };
type TranscriptSegment = Omit<LiveSegmentInput, "language"> & MeetingRef & {
  source: SegmentSource; language: SegmentLanguage;
};
type BookmarkInput = ChildRef & { timestampMs: Ms; label: string | null };
type Bookmark = BookmarkInput & { createdAt: Ms };
type ActionItemInput = ChildRef & {
  text: string; assignee: string | null; dueDate: DbDate | null;
  completed: boolean; sortOrder: number;
};
type ActionItem = ActionItemInput;
type SummaryEndpoint = { baseUrl: string; model: string };
type Settings = {
  theme: Theme; uiLanguage: UiLanguage; spokenLanguage: SpokenLanguage;
  whisperLanguage: WhisperLanguage; summaryLanguage: SummaryLanguage;
  summaryEndpoint: SummaryEndpoint | null; summaryModel: string | null;
  aiProvider: AiProvider; whisperProvider: WhisperProvider;
};
type SettingInput =
  | { key: "theme"; value: Theme }
  | { key: "ui_language"; value: UiLanguage }
  | { key: "spoken_language"; value: SpokenLanguage }
  | { key: "whisper_language"; value: WhisperLanguage }
  | { key: "summary_language"; value: SummaryLanguage }
  | { key: "summary_endpoint"; value: SummaryEndpoint | null }
  | { key: "summary_model"; value: string | null }
  | { key: "ai_provider"; value: AiProvider }
  | { key: "whisper_provider"; value: WhisperProvider };
type SessionRef = { sessionId: Id };
type StartScreenInput = MeetingRef & SessionRef & { mime: ScreenMime };
type RecordingSession = MeetingRef & SessionRef & { state: SessionState; activeMs: Ms };
type FinalizeScreenInput = SessionRef & { chunkCount: number; activeMs: Ms };
type ChunkHeaders = SessionRef & { sequence: number; activeMs: Ms };
type ChunkAck = { nextSequence: number; bytesCommitted: number };
type SavedRecording = { meeting: MeetingCard; media: Media };
type StartWasapiInput = MeetingRef & SessionRef & { loopback: boolean; mic: boolean };
type WasapiGains = SessionRef & { mic: number; system: number };
type WasapiStarted = { session: RecordingSession; loopback: boolean; mic: boolean };
type RecoveryEntry =
  | (SessionRef & { status: "recovered"; saved: SavedRecording })
  | (SessionRef & MeetingRef & { status: "discarded_empty" })
  | (SessionRef & MeetingRef & { status: "failed"; error: IpcError });
type AuthState =
  | { status: "signed_out"; reason: "session_expired" | null }
  | { status: "signing_in" }
  | { status: "signed_in"; email: string; name: string | null; picture: string | null };
type GoogleLoginInput = { uiLang: UiLanguage };
type DriveSyncResult = MeetingRef & { status: SyncStatus; lastSyncedAt: Ms };
type DrivePullFailure = { driveFolderId: string; error: IpcError };
type DrivePullResult = { restoredMeetingIds: Id[]; skippedCount: number; failures: DrivePullFailure[] };
type KeyRef = { provider: AiProvider };
type SaveApiKeyInput = KeyRef & { key: string };
type TranscribeInput = MeetingRef & { provider: WhisperProvider; language: WhisperLanguage };
type SummaryInput = MeetingRef & { provider: AiProvider; language: SummaryLanguage };
type ExportInput = MeetingRef & { format: ExportFormat; expectedUpdatedAt: Ms };
type ExportResult = { format: ExportFormat; fileName: string };
```

## Errors and events

Stable error discriminants resolve through `errors.<messageKey>` in the trilingual UI dictionary. `details` is nullable, and `out_of_order` and `limit_exceeded` require the corresponding detail variant. Every other key sends `null`. `retryable` is true for transient I/O, network, rate-limit, busy and ordering errors when a retry can make progress. UI validation and cancellation messages use these keys, or local frontend keys for browser-only capture failures. Use sanitized diagnostic categories in local logs.

```rust
enum ErrorKey {
    InvalidInput, NotFound, Conflict, Busy, Cancelled, PermissionDenied,
    UnsupportedMedia, CaptureUnavailable, CaptureDegraded, CaptureInterrupted,
    EmptyRecording, OutOfOrder, LimitExceeded, DiskIo, Database,
    CredentialsUnavailable, GoogleSetupRequired, AuthRequired, ReauthRequired, OAuthFailed, Timeout,
    KeyMissing, ProviderRejected, InvalidResponse, RateLimited, Network,
    InvalidRestore, PrintFailed, Internal,
}
// tag = "kind"
enum ErrorDetails { Sequence { expected_sequence: u32 }, Limit { max: u64 } }
struct IpcError { message_key: ErrorKey, retryable: bool, details: Option<ErrorDetails> }
struct WasapiLevelEvent {
    session_id: Id, active_ms: Ms, mic_rms: Option<f32>, loopback_rms: Option<f32>, mix_rms: f32,
}
struct RecordingErrorEvent { session_id: Id, error: IpcError, recoverable: bool }
struct DriveProgressEvent {
    meeting_id: Id, upload_id: Id, file: UploadFile, phase: UploadPhase,
    acknowledged_bytes: u64, uploaded_bytes: u64, total_bytes: u64, percent: u64,
}
```

```ts
type ErrorKey =
  | "invalid_input" | "not_found" | "conflict" | "busy" | "cancelled" | "permission_denied"
  | "unsupported_media" | "capture_unavailable" | "capture_degraded" | "capture_interrupted"
  | "empty_recording" | "out_of_order" | "limit_exceeded" | "disk_io" | "database"
  | "credentials_unavailable" | "google_setup_required" | "auth_required" | "reauth_required" | "oauth_failed" | "timeout"
  | "key_missing" | "provider_rejected" | "invalid_response" | "rate_limited" | "network"
  | "invalid_restore" | "print_failed" | "internal";
type ErrorDetails = { kind: "sequence"; expectedSequence: number } | { kind: "limit"; max: number };
type IpcError = { messageKey: ErrorKey; retryable: boolean; details: ErrorDetails | null };
type WasapiLevelEvent = SessionRef & {
  activeMs: Ms; micRms: number | null; loopbackRms: number | null; mixRms: number;
};
type RecordingErrorEvent = SessionRef & { error: IpcError; recoverable: boolean };
type DriveProgressEvent = MeetingRef & {
  uploadId: Id; file: UploadFile; phase: UploadPhase; acknowledgedBytes: number;
  uploadedBytes: number; totalBytes: number; percent: number;
};
type MeetLiteEvents = {
  "recording:wasapi-level": WasapiLevelEvent;
  "recording:error": RecordingErrorEvent;
  "drive:upload-progress": DriveProgressEvent;
  "drive:sync-status": MeetingRef & { status: SyncStatus };
  "drive:download-progress": MeetingRef & { downloadedBytes: number; totalBytes: number; percent: number };
  "auth:state-changed": AuthState;
};
```

| Event | Rust emission and interpretation |
| --- | --- |
| `recording:wasapi-level` | Approximately 15 Hz while recording. Normalized finite RMS 0–1 for the preceding output window, null for each unavailable source. |
| `recording:error` | On capture degradation or backend failure. `recoverable` indicates an active surviving source or a retained on-disk prefix. A `capture_degraded` event with a surviving source keeps recording. Other fatal errors stop admission and trigger prefix recovery. |
| `drive:upload-progress` | Emit on initial session, acknowledged progress, completion or failure. One ID per file session. Reset to zero with a new ID on session restart. |
| `drive:sync-status` | Meeting sync state transition. |
| `drive:download-progress` | Verified byte count as a restore download progresses. |
| `auth:state-changed` | Emit on a change in public state, with the complete `AuthState`. Refresh success within the same state needs no event. |

Rust targets `main` only. Subscribe through Tauri v2 `listen<T>` before invoking the initiating command and dispose listeners on unmount. Events are transient. Command results and the database are authoritative. [Tauri v2 events](https://v2.tauri.app/develop/calling-the-frontend/)
