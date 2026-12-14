use crate::db::Database;
use serde::{Deserialize, Deserializer, Serialize};
use serde_json::Value;
use tauri::{State, WebviewWindow};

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
    DiskIo,
    Database,
    Internal,
}

#[derive(Debug, thiserror::Error, Serialize)]
#[error("{message_key:?}")]
#[serde(rename_all = "camelCase")]
pub struct IpcError {
    message_key: ErrorKey,
    retryable: bool,
    details: Option<()>,
}

impl From<ErrorKey> for IpcError {
    fn from(message_key: ErrorKey) -> Self {
        Self {
            message_key,
            retryable: matches!(message_key, ErrorKey::Busy | ErrorKey::DiskIo),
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
wire_enum!(MediaMime { VideoWebm => "video/webm", AudioWebm => "audio/webm", AudioWav => "audio/wav",
    AudioMpeg => "audio/mpeg", AudioMp4 => "audio/mp4" });
wire_enum!(SyncStatus { LocalOnly => "local_only", Syncing => "syncing", Synced => "synced", SyncError => "sync_error" });
wire_enum!(SegmentSource { Live => "live", Whisper => "whisper" });
wire_enum!(SearchField { Title => "title", Tags => "tags", Notes => "notes", Transcript => "transcript" });
wire_enum!(AiProvider { Custom => "custom", Openai => "openai", Groq => "groq", Gemini => "gemini" });
wire_enum!(WhisperProvider { Openai => "openai", Groq => "groq" });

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
    AiSummary { language: UiLanguage, executive_summary: String, key_decisions: Vec<String> }
    Meeting {
        card: MeetingCard, media: Option<Media>, notes_markdown: String, ai_summary: Option<AiSummary>,
        last_synced_at: Option<Ms>, transcript_segments: Vec<TranscriptSegment>,
        bookmarks: Vec<Bookmark>, action_items: Vec<ActionItem>,
    }
    CreateMeetingInput { id: String, title: String, spoken_language: SpokenLanguage }
    UpdateMeetingInput { meeting_id: String, change: MeetingChange }
    LiveSegmentInput { id: String, start_ms: Ms, end_ms: Ms, text: String, language: UiLanguage }
    SaveSegmentsInput { meeting_id: String, segments: Vec<LiveSegmentInput> }
    TranscriptSegment {
        id: String, meeting_id: String, start_ms: Ms, end_ms: Ms, text: String,
        source: SegmentSource, language: SegmentLanguage,
    }
    BookmarkInput {
        id: String, meeting_id: String, timestamp_ms: Ms,
        #[serde(deserialize_with = "required_nullable")] label: Option<String>,
    }
    Bookmark { id: String, meeting_id: String, timestamp_ms: Ms, label: Option<String>, created_at: Ms }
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
        summary_endpoint: Option<SummaryEndpoint>, ai_provider: AiProvider,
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
    WhisperProvider {
        value: WhisperProvider,
    },
}

fn check_window(window: &WebviewWindow) -> Result<()> {
    if window.label() != "main" {
        return Err(ErrorKey::PermissionDenied.into());
    }
    Ok(())
}

macro_rules! command {
    ($name:ident, $input:ty, $out:ty) => {
        #[tauri::command]
        pub async fn $name(
            window: WebviewWindow,
            s: State<'_, Database>,
            input: Option<Value>,
        ) -> Result<$out> {
            check_window(&window)?;
            let input: $input = serde_json::from_value(input.unwrap_or(Value::Null))
                .map_err(|_| ErrorKey::InvalidInput)?;
            s.run(move |connection, recordings| Database::$name(connection, recordings, input))
                .await
        }
    };
}

command!(list_meetings, ListInput, MeetingPage);
command!(get_meeting, MeetingRef, Meeting);
command!(create_meeting, CreateMeetingInput, Meeting);
command!(update_meeting, UpdateMeetingInput, Meeting);
command!(delete_meeting, MeetingRef, ());
command!(search_meetings, SearchInput, SearchPage);
command!(
    save_transcript_segments,
    SaveSegmentsInput,
    Vec<TranscriptSegment>
);
command!(upsert_bookmark, BookmarkInput, Bookmark);
command!(delete_bookmark, ChildRef, ());
command!(upsert_action_item, ActionItem, ActionItem);
command!(delete_action_item, ChildRef, ());
command!(set_setting, SettingInput, Settings);

#[tauri::command]
pub async fn get_settings(window: WebviewWindow, s: State<'_, Database>) -> Result<Settings> {
    check_window(&window)?;
    s.run(|connection, _| {
        let tx = connection.transaction()?;
        let settings = Database::get_settings(&tx)?;
        tx.commit()?;
        Ok(settings)
    })
    .await
}
