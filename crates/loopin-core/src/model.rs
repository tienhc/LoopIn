use serde::{Deserialize, Deserializer, Serialize};

pub type Result<T> = std::result::Result<T, IpcError>;
pub type Ms = u64;

#[derive(Debug, Clone, Copy, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum ErrorKey {
    InvalidInput,
    NotFound,
    Conflict,
    Busy,
    PermissionDenied,
    Cancelled,
    UnsupportedMedia,
    CaptureUnavailable,
    CaptureDegraded,
    CaptureInterrupted,
    EmptyRecording,
    OutOfOrder,
    LimitExceeded,
    DiskIo,
    Database,
    CredentialsUnavailable,
    GoogleSetupRequired,
    AuthRequired,
    ReauthRequired,
    OAuthFailed,
    Timeout,
    KeyMissing,
    ProviderRejected,
    GeminiApiDisabled,
    NoSpeechDetected,
    InvalidResponse,
    RateLimited,
    Network,
    InvalidRestore,
    PrintFailed,
    Internal,
}

#[derive(Debug, Clone, thiserror::Error, Serialize)]
#[error("{message_key:?}")]
#[serde(rename_all = "camelCase")]
pub struct IpcError {
    message_key: ErrorKey,
    retryable: bool,
    details: Option<ErrorDetails>,
}

#[derive(Debug, Clone, Serialize)]
#[serde(
    tag = "kind",
    rename_all = "snake_case",
    rename_all_fields = "camelCase"
)]
enum ErrorDetails {
    Sequence { expected_sequence: u32 },
    Limit { max: u64 },
}

impl IpcError {
    pub fn message_key(&self) -> ErrorKey {
        self.message_key
    }

    pub fn is_not_found(&self) -> bool {
        matches!(self.message_key, ErrorKey::NotFound)
    }
    pub fn is_network(&self) -> bool {
        matches!(
            self.message_key,
            ErrorKey::Network | ErrorKey::Timeout | ErrorKey::RateLimited
        )
    }
    pub fn is_no_speech(&self) -> bool {
        matches!(self.message_key, ErrorKey::NoSpeechDetected)
    }
    pub fn is_rate_limited(&self) -> bool {
        matches!(self.message_key, ErrorKey::RateLimited)
    }
    pub fn is_invalid_response(&self) -> bool {
        matches!(self.message_key, ErrorKey::InvalidResponse)
    }
    pub fn is_auth_or_config(&self) -> bool {
        matches!(
            self.message_key,
            ErrorKey::KeyMissing
                | ErrorKey::ProviderRejected
                | ErrorKey::AuthRequired
                | ErrorKey::ReauthRequired
                | ErrorKey::GeminiApiDisabled
                | ErrorKey::GoogleSetupRequired
                | ErrorKey::CredentialsUnavailable
        )
    }
    pub fn sequence(expected_sequence: u32) -> Self {
        Self {
            message_key: ErrorKey::OutOfOrder,
            retryable: true,
            details: Some(ErrorDetails::Sequence { expected_sequence }),
        }
    }

    pub fn limit(max: u64) -> Self {
        Self {
            message_key: ErrorKey::LimitExceeded,
            retryable: false,
            details: Some(ErrorDetails::Limit { max }),
        }
    }
}

impl From<ErrorKey> for IpcError {
    fn from(message_key: ErrorKey) -> Self {
        Self {
            message_key,
            retryable: matches!(
                message_key,
                ErrorKey::Busy
                    | ErrorKey::DiskIo
                    | ErrorKey::Network
                    | ErrorKey::Timeout
                    | ErrorKey::RateLimited
            ),
            details: None,
        }
    }
}

impl From<rusqlite::Error> for IpcError {
    fn from(error: rusqlite::Error) -> Self {
        use rusqlite::ErrorCode;
        match error.sqlite_error_code() {
            Some(ErrorCode::DatabaseBusy | ErrorCode::DatabaseLocked) => ErrorKey::Busy,
            Some(ErrorCode::SystemIoFailure | ErrorCode::DiskFull) => ErrorKey::DiskIo,
            _ => ErrorKey::Database,
        }
        .into()
    }
}

macro_rules! wire_enum {
    ($name:ident { $($variant:ident => $value:literal),+ $(,)? }) => {
        #[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
        pub enum $name {
            $(#[serde(rename = $value)] $variant),+
        }
    };
}

wire_enum!(UiLanguage { Vi => "vi", En => "en", Ja => "ja" });
wire_enum!(SpokenLanguage { ViVn => "vi-VN", EnUs => "en-US", JaJp => "ja-JP" });
wire_enum!(SegmentLanguage { Vi => "vi", En => "en", Ja => "ja", Und => "und" });
wire_enum!(WhisperLanguage { Auto => "auto", Vi => "vi", En => "en", Ja => "ja" });
wire_enum!(SummaryLanguage { MatchUi => "match_ui", Vi => "vi", En => "en", Ja => "ja" });
wire_enum!(Theme { Light => "light", Dark => "dark" });
wire_enum!(RecordingMode { None => "none", Screen => "screen", Wasapi => "wasapi", Import => "import" });
wire_enum!(MediaMime { VideoWebm => "video/webm", VideoMp4 => "video/mp4",
    VideoQuicktime => "video/quicktime", AudioWebm => "audio/webm", AudioWav => "audio/wav",
    AudioMpeg => "audio/mpeg", AudioMp4 => "audio/mp4" });
wire_enum!(ScreenMime { VideoWebm => "video/webm" });
wire_enum!(SessionState { Recording => "recording", Paused => "paused" });
wire_enum!(SyncStatus { LocalOnly => "local_only", Syncing => "syncing", Synced => "synced", SyncError => "sync_error" });
wire_enum!(SegmentSource { Live => "live", Whisper => "whisper" });
wire_enum!(SearchField { Title => "title", Tags => "tags", Notes => "notes", Transcript => "transcript" });
wire_enum!(AiProvider { Custom => "custom", Openai => "openai", Groq => "groq", Gemini => "gemini" });
wire_enum!(WhisperProvider { Openai => "openai", Groq => "groq", Gemini => "gemini" });
wire_enum!(ExportFormat { Md => "md", Txt => "txt", Pdf => "pdf" });

impl From<UiLanguage> for SegmentLanguage {
    fn from(language: UiLanguage) -> Self {
        match language {
            UiLanguage::Vi => Self::Vi,
            UiLanguage::En => Self::En,
            UiLanguage::Ja => Self::Ja,
        }
    }
}

fn required_nullable<'de, D, T>(deserializer: D) -> std::result::Result<Option<T>, D::Error>
where
    D: Deserializer<'de>,
    T: Deserialize<'de>,
{
    Option::deserialize(deserializer)
}

macro_rules! dto {
    ($($name:ident { $($(#[$attr:meta])* $field:ident: $ty:ty),+ $(,)? })+) => {
        $(
            #[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
            #[serde(rename_all = "camelCase", deny_unknown_fields)]
            pub struct $name {
                $($(#[$attr])* pub $field: $ty),+
            }
        )+
    };
}

dto! {
    GoogleLoginInput { ui_lang: UiLanguage }
    StorageInfo { data_dir: String, recordings_dir: String, images_dir: String }
    OpenStorageInput {
        #[serde(deserialize_with = "required_nullable")] meeting_id: Option<String>,
        #[serde(default)] recording_id: Option<String>,
    }
    SavedImage { file_name: String, markdown_url: String }
    DriveFolder { id: String, name: String }
    DriveListFoldersInput { #[serde(deserialize_with = "required_nullable")] parent_id: Option<String> }
    DriveFolderList { parent: DriveFolder, folders: Vec<DriveFolder> }
    DriveCreateFolderInput { #[serde(deserialize_with = "required_nullable")] parent_id: Option<String>, name: String }
    DriveTargetFolderInput {
        #[serde(deserialize_with = "required_nullable")] folder_id: Option<String>,
        #[serde(deserialize_with = "required_nullable")] folder_name: Option<String>,
    }
    DriveSyncInput {
        meeting_id: String,
        #[serde(default)] target_folder_id: Option<String>,
        #[serde(default)] target_folder_name: Option<String>,
        #[serde(default)] save_as_default: bool,
    }
    KeyRef { provider: AiProvider }
    TranscribeInput {
        meeting_id: String,
        provider: WhisperProvider,
        language: WhisperLanguage,
        #[serde(default)] recording_id: Option<String>,
        #[serde(default)] retranscribe_all: bool,
    }
    SummaryInput { meeting_id: String, provider: AiProvider, language: SummaryLanguage }
    ExportInput { meeting_id: String, format: ExportFormat, expected_updated_at: Ms }
    ExportResult { format: ExportFormat, file_name: String }
    SessionRef { session_id: String }
    StartScreenInput { meeting_id: String, session_id: String, mime: ScreenMime }
    FinalizeScreenInput { session_id: String, chunk_count: u32, active_ms: Ms }
    RecordingSession { meeting_id: String, session_id: String, state: SessionState, active_ms: Ms }
    ChunkAck { next_sequence: u32, bytes_committed: u64 }
    RecordingClip {
        id: String,
        meeting_id: String,
        sort_order: u32,
        recording_mode: RecordingMode,
        media: Media,
        duration_ms: Ms,
        created_at: Ms,
    }
    SavedRecording { meeting: MeetingCard, media: Media, recording: RecordingClip }
    StartWasapiInput { meeting_id: String, session_id: String, loopback: bool, mic: bool }
    WasapiStarted { session: RecordingSession, loopback: bool, mic: bool }
    WasapiLevelEvent { session_id: String, active_ms: Ms, mic_rms: Option<f32>,
        loopback_rms: Option<f32>, mix_rms: f32 }
    MeetingRef { meeting_id: String }
    ChildRef { meeting_id: String, id: String }
    ListCursor { updated_at: Ms, id: String }
    SearchCursor { updated_at: Ms, id: String, field: SearchField }
    ListInput { limit: u32, #[serde(deserialize_with = "required_nullable")] cursor: Option<ListCursor> }
    SearchInput { query: String, limit: u32, #[serde(deserialize_with = "required_nullable")] cursor: Option<SearchCursor> }
    MeetingCard {
        id: String, title: String, created_at: Ms, updated_at: Ms, duration_ms: Ms,
        recording_mode: RecordingMode, spoken_language: SpokenLanguage, sync_status: SyncStatus,
        tags: Vec<String>,
    }
    MeetingPage { items: Vec<MeetingCard>, next_cursor: Option<ListCursor> }
    SearchHit { meeting: MeetingCard, field: SearchField }
    SearchPage { items: Vec<SearchHit>, next_cursor: Option<SearchCursor> }
    Media { playback_path: Option<String>, mime: MediaMime }
    RecordingSummary { recording_id: String, summary: String }
    AiSummary {
        language: UiLanguage,
        executive_summary: String,
        key_decisions: Vec<String>,
        #[serde(default, skip_serializing_if = "Vec::is_empty")] recording_summaries: Vec<RecordingSummary>,
    }
    Meeting {
        card: MeetingCard,
        media: Option<Media>,
        #[serde(default)] recordings: Vec<RecordingClip>,
        notes_markdown: String,
        ai_summary: Option<AiSummary>,
        last_synced_at: Option<Ms>,
        transcript_segments: Vec<TranscriptSegment>,
        bookmarks: Vec<Bookmark>,
        action_items: Vec<ActionItem>,
    }
    CreateMeetingInput { id: String, title: String, spoken_language: SpokenLanguage }
    UpdateMeetingInput { meeting_id: String, change: MeetingChange }
    LiveSegmentInput {
        id: String,
        start_ms: Ms,
        end_ms: Ms,
        text: String,
        language: UiLanguage,
        #[serde(default)] recording_id: Option<String>,
        #[serde(default, skip_serializing_if = "Option::is_none")] translated_text: Option<String>,
    }
    SaveSegmentsInput { meeting_id: String, segments: Vec<LiveSegmentInput> }
    TranscriptSegment {
        id: String,
        meeting_id: String,
        #[serde(default)] recording_id: Option<String>,
        start_ms: Ms,
        end_ms: Ms,
        text: String,
        #[serde(default, skip_serializing_if = "Option::is_none")] translated_text: Option<String>,
        source: SegmentSource,
        language: SegmentLanguage,
    }
    BookmarkInput {
        id: String,
        meeting_id: String,
        timestamp_ms: Ms,
        #[serde(deserialize_with = "required_nullable")] label: Option<String>,
        #[serde(default)] recording_id: Option<String>,
    }
    Bookmark {
        id: String,
        meeting_id: String,
        #[serde(default)] recording_id: Option<String>,
        timestamp_ms: Ms,
        label: Option<String>,
        created_at: Ms,
    }
    ActionItem {
        id: String, meeting_id: String, text: String,
        #[serde(deserialize_with = "required_nullable")] assignee: Option<String>,
        #[serde(deserialize_with = "required_nullable")] due_date: Option<String>,
        completed: bool, sort_order: u32,
    }
    SummaryEndpoint { base_url: String, model: String }
    Settings {
        theme: Theme, ui_language: UiLanguage, spoken_language: SpokenLanguage,
        whisper_language: WhisperLanguage, summary_language: SummaryLanguage,
        summary_endpoint: Option<SummaryEndpoint>, summary_model: Option<String>, ai_provider: AiProvider,
        whisper_provider: WhisperProvider,
    }
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(tag = "field", rename_all = "snake_case", deny_unknown_fields)]
pub enum MeetingChange {
    Title { value: String },
    SpokenLanguage { value: SpokenLanguage },
    NotesMarkdown { value: String },
    Tags { value: Vec<String> },
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(tag = "key", rename_all = "snake_case", deny_unknown_fields)]
pub enum SettingInput {
    Theme {
        value: Theme,
    },
    UiLanguage {
        value: UiLanguage,
    },
    SpokenLanguage {
        value: SpokenLanguage,
    },
    WhisperLanguage {
        value: WhisperLanguage,
    },
    SummaryLanguage {
        value: SummaryLanguage,
    },
    SummaryEndpoint {
        #[serde(deserialize_with = "required_nullable")]
        value: Option<SummaryEndpoint>,
    },
    AiProvider {
        value: AiProvider,
    },
    SummaryModel {
        #[serde(deserialize_with = "required_nullable")]
        value: Option<String>,
    },
    WhisperProvider {
        value: WhisperProvider,
    },
}
