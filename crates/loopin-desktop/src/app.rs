use iced::{
    advanced::input_method,
    event, keyboard,
    widget::{markdown, text_editor},
    window, Event, Subscription, Task,
};
use loopin_core::{
    ai_client,
    db::Database,
    export,
    google_auth::{self, AuthState},
    google_drive,
    i18n::{self, Key},
    model::*,
    recording::{self, wasapi},
    services::Services,
    storage::{self, LocalStore},
};
use serde_json::{json, Value};
use std::{
    collections::VecDeque,
    fmt,
    sync::{Arc, Mutex},
    time::{Duration, Instant},
};
use uuid::Uuid;

type Events = Arc<Mutex<VecDeque<(String, Value)>>>;
type Audio = Arc<tokio::sync::Mutex<Option<wasapi::Native>>>;

#[derive(Debug, Clone)]
pub struct Boot {
    store: Arc<LocalStore>,
    services: Services,
    settings: Settings,
    page: MeetingPage,
    recovery: Vec<recording::RecoveryEntry>,
    events: Events,
}

#[derive(Debug, Clone)]
pub enum LibraryPage {
    Meetings(MeetingPage),
    Search(SearchPage),
}

#[derive(Debug, Clone)]
pub enum Dialog {
    Create,
    Delete(String),
    Settings,
    Drive,
    Export,
    CloseRecording,
}

#[derive(Debug, Clone)]
pub enum Operation {
    Select(String),
    Create(String),
    Delete(String),
    Bookmark,
    DeleteBookmark(String),
    ToggleAction(ActionItem),
    AddAction(String),
    DeleteAction(String),
    Import,
    DeleteRecording(String),
    Export(ExportFormat),
    Transcribe(bool),
    Summary,
    Sync(Option<DriveFolder>),
    Close(window::Id),
}

#[derive(Clone)]
pub struct SecretText(pub String);
impl fmt::Debug for SecretText {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str("[redacted]")
    }
}

#[derive(Debug, Clone)]
pub enum Message {
    Booted(Result<Boot>),
    Retry,
    Library(Result<LibraryPage>, u64, bool),
    Query(String),
    More,
    Select(String),
    New,
    DeleteDialog(String),
    CloseDialog,
    ConfirmDialog,
    DialogText(String),
    DraftTitle(String),
    DraftTags(String),
    Edit(text_editor::Action),
    Insert(String),
    Format(String, String),
    Template(Key),
    TogglePreview,
    SaveDraft,
    Saved(Result<Meeting>, u64),
    Operation(Operation),
    Loaded(Result<Meeting>),
    Deleted(Result<()>),
    Setting(SettingInput),
    SettingSaved(Result<Settings>),
    OpenSettings,
    OpenExport,
    ToggleTheme,
    ToggleSidebar,
    ToggleInspector,
    ToggleAi,
    Tick,
    Event(Event),
    Close(window::Id),
    BookmarkLabel(String),
    ActionText(String),
    BookmarkSaved(Result<Bookmark>),
    ChildDeleted(Result<()>),
    ActionSaved(Result<ActionItem>),
    FileImported(Result<SavedRecording>),
    Exported(Result<ExportResult>),
    OpenStorage(Option<String>),
    OpenMedia(String),
    Done(Result<()>),
    AuthRefresh,
    AuthLogin,
    AuthCancel,
    AuthLogout,
    Auth(Result<AuthState>),
    DriveOpen,
    DriveBrowse(Option<String>),
    DriveListed(Result<DriveFolderList>),
    DriveChoose(DriveFolder),
    DriveDefault,
    DriveCreate,
    DriveCreated(Result<DriveFolder>),
    DriveSaveFolder(DriveFolder),
    DriveSaved(Result<Option<DriveFolder>>),
    DriveSynced(Result<google_drive::DriveSyncResult>),
    DrivePull,
    DrivePulled(Result<Value>),
    Transcribed(Result<Vec<TranscriptSegment>>),
    Summarized(Result<Meeting>),
    ApiKey(SecretText),
    EndpointUrl(String),
    EndpointModel(String),
    SaveEndpoint,
    SummaryModel(String),
    SaveSummaryModel,
    SaveApiKey,
    RemoveApiKey,
    CredentialSaved(Result<()>),
    StartAudio,
    AudioStarted(Result<WasapiStarted>),
    PauseAudio,
    AudioPaused(Result<WasapiStarted>),
    StopAudio,
    AudioStopped(Result<SavedRecording>),
    Mic(bool),
    Loopback(bool),
    MicGain(f32),
    SystemGain(f32),
    AudioEvent(wasapi::RecordingEvent),
    ToggleLive(bool),
    LiveTranscribed(Result<(String, u64, Vec<TranscriptSegment>)>),
    ChooseClip(usize),
    Seek(u64),
    MarkdownLink(markdown::Uri),
    TogglePlayback,
    PlaybackStarted(Result<Arc<loopin_core::playback::Playback>>),
    PlaybackSpeed(f32),
}

pub struct App {
    pub store: Option<Arc<LocalStore>>,
    pub services: Option<Services>,
    pub settings: Option<Settings>,
    pub cards: Vec<MeetingCard>,
    pub list_cursor: Option<ListCursor>,
    pub search_cursor: Option<SearchCursor>,
    pub query: String,
    list_generation: u64,
    pub selected: Option<Meeting>,
    pub title: String,
    pub tags: String,
    pub editor: text_editor::Content,
    pub preview: Vec<markdown::Item>,
    pub preview_mode: bool,
    revision: u64,
    saved_revision: u64,
    title_edited: bool,
    notes_edited: bool,
    tags_edited: bool,
    failed_revision: Option<u64>,
    saving: bool,
    save_after: Instant,
    pending: Option<Operation>,
    pub operation_busy: bool,
    pub dialog: Option<Dialog>,
    pub dialog_text: String,
    pub sidebar: bool,
    pub inspector: bool,
    pub ai_open: bool,
    pub bookmark_label: String,
    pub action_text: String,
    pub error: Option<IpcError>,
    pub notice: Option<String>,
    pub composing: bool,
    pub auth: AuthState,
    pub auth_busy: bool,
    last_auth: Instant,
    events: Events,
    pub drive_folders: Option<DriveFolderList>,
    pub drive_default: bool,
    pub cloud_busy: bool,
    pub progress: Option<u64>,
    pub api_key: String,
    pub endpoint_url: String,
    pub endpoint_model: String,
    pub summary_model: String,
    pub recovery: Vec<recording::RecoveryEntry>,
    audio: Audio,
    pub audio_status: Option<WasapiStarted>,
    pub audio_busy: bool,
    pub mic: bool,
    pub loopback: bool,
    pub mic_gain: f32,
    pub system_gain: f32,
    pub levels: Option<WasapiLevelEvent>,
    pub live_enabled: bool,
    pub live_busy: bool,
    live_cursor: u64,
    live_retry: Instant,
    audio_events: Arc<Mutex<VecDeque<wasapi::RecordingEvent>>>,
    pub clip: usize,
    pub position: u64,
    pub playback: Option<Arc<loopin_core::playback::Playback>>,
    pub playback_speed: f32,
    pub playback_busy: bool,
    close_after_audio: Option<window::Id>,
}

fn bootstrap() -> Task<Message> {
    Task::perform(
        async {
            tokio::task::spawn_blocking(|| {
                let dir = storage::data_directory()?;
                #[cfg(debug_assertions)]
                let dir = std::env::var_os("LOOPIN_NATIVE_TEST_DATA")
                    .map(std::path::PathBuf::from)
                    .unwrap_or(dir);
                let store = Arc::new(LocalStore::open(&dir)?);
                let recovery = recording::recover(&store.database, &[])?;
                let (settings, page) = store.database.run_blocking(|db, root| {
                    Ok((
                        Database::get_settings(db)?,
                        Database::list_meetings(
                            db,
                            root,
                            ListInput {
                                limit: 50,
                                cursor: None,
                            },
                        )?,
                    ))
                })?;
                let events: Events = Arc::new(Mutex::new(VecDeque::new()));
                let sender = events.clone();
                let services = Services::new(store.database.clone(), move |name, payload| {
                    if let Ok(mut queue) = sender.lock() {
                        if queue.len() >= 128 {
                            queue.pop_front();
                        }
                        queue.push_back((name.to_owned(), payload));
                    }
                });
                Ok(Boot {
                    store,
                    services,
                    settings,
                    page,
                    recovery,
                    events,
                })
            })
            .await
            .map_err(|_| ErrorKey::Internal)?
        },
        Message::Booted,
    )
}

fn call<T: Send + 'static>(
    db: Database,
    work: impl FnOnce(&mut rusqlite::Connection, &std::path::Path) -> Result<T> + Send + 'static,
    map: impl Fn(Result<T>) -> Message + Send + 'static,
) -> Task<Message> {
    Task::perform(async move { db.run(work).await }, map)
}

impl App {
    pub fn new() -> (Self, Task<Message>) {
        (
            Self {
                store: None,
                services: None,
                settings: None,
                cards: vec![],
                list_cursor: None,
                search_cursor: None,
                query: String::new(),
                list_generation: 0,
                selected: None,
                title: String::new(),
                tags: String::new(),
                editor: text_editor::Content::new(),
                preview: vec![],
                preview_mode: false,
                revision: 0,
                saved_revision: 0,
                title_edited: false,
                notes_edited: false,
                tags_edited: false,
                failed_revision: None,
                saving: false,
                save_after: Instant::now(),
                pending: None,
                operation_busy: false,
                dialog: None,
                dialog_text: String::new(),
                sidebar: true,
                inspector: true,
                ai_open: false,
                bookmark_label: String::new(),
                action_text: String::new(),
                error: None,
                notice: None,
                composing: false,
                auth: AuthState::SignedOut { reason: None },
                auth_busy: false,
                last_auth: Instant::now(),
                events: Arc::new(Mutex::new(VecDeque::new())),
                drive_folders: None,
                drive_default: false,
                cloud_busy: false,
                progress: None,
                api_key: String::new(),
                endpoint_url: String::new(),
                endpoint_model: String::new(),
                summary_model: String::new(),
                recovery: vec![],
                audio: Arc::new(tokio::sync::Mutex::new(None)),
                audio_status: None,
                audio_busy: false,
                mic: true,
                loopback: true,
                mic_gain: 1.,
                system_gain: 1.,
                levels: None,
                live_enabled: false,
                live_busy: false,
                live_cursor: 0,
                live_retry: Instant::now(),
                audio_events: Arc::new(Mutex::new(VecDeque::new())),
                clip: 0,
                position: 0,
                playback: None,
                playback_speed: 1.0,
                playback_busy: false,
                close_after_audio: None,
            },
            bootstrap(),
        )
    }

    pub fn language(&self) -> UiLanguage {
        self.settings
            .as_ref()
            .map_or(UiLanguage::Vi, |s| s.ui_language)
    }
    pub fn t(&self, key: Key) -> &'static str {
        i18n::text(self.language(), key)
    }
    pub fn theme(&self) -> iced::Theme {
        crate::theme::create(self.settings.as_ref().map_or(Theme::Light, |s| s.theme))
    }
    pub fn locked(&self) -> bool {
        self.audio_status.is_some() || self.audio_busy || self.operation_busy
    }
    pub fn subscription(&self) -> Subscription<Message> {
        let queued_events = self.events.lock().is_ok_and(|events| !events.is_empty());
        let needs_timer = queued_events
            || (self.dirty() && self.failed_revision != Some(self.revision) && !self.composing)
            || self.saving
            || self.audio_status.is_some()
            || self.audio_busy
            || self.playback.is_some()
            || self.playback_busy
            || self.auth_busy
            || self.cloud_busy
            || self.live_busy;
        Subscription::batch([
            event::listen_with(|event, _, _| Some(Message::Event(event))),
            window::close_requests().map(Message::Close),
            if needs_timer {
                iced::time::every(Duration::from_millis(150)).map(|_| Message::Tick)
            } else {
                Subscription::none()
            },
        ])
    }
    fn db(&self) -> Option<Database> {
        self.store.as_ref().map(|s| s.database.clone())
    }
    fn dirty(&self) -> bool {
        self.revision != self.saved_revision
    }
    fn changed(&mut self) {
        self.revision += 1;
        self.save_after = Instant::now() + Duration::from_millis(350);
    }
    fn fail(&mut self, error: IpcError) {
        if !matches!(error.message_key(), ErrorKey::Cancelled) {
            self.error = Some(error);
        }
    }
    fn set_meeting(&mut self, meeting: Meeting) {
        self.title = meeting.card.title.clone();
        self.tags = meeting.card.tags.join(", ");
        self.editor = text_editor::Content::with_text(&meeting.notes_markdown);
        self.preview = markdown::parse(&meeting.notes_markdown).collect();
        self.playback = None;
        self.clip = 0;
        self.position = 0;
        self.saved_revision = self.revision;
        self.title_edited = false;
        self.notes_edited = false;
        self.tags_edited = false;
        self.failed_revision = None;
        self.selected = Some(meeting);
    }
    fn refresh(&mut self, more: bool) -> Task<Message> {
        let Some(db) = self.db() else {
            return Task::none();
        };
        self.list_generation += 1;
        let generation = self.list_generation;
        let query = self.query.clone();
        let list_cursor = more.then(|| self.list_cursor.clone()).flatten();
        let search_cursor = more.then(|| self.search_cursor.clone()).flatten();
        call(
            db,
            move |conn, root| {
                if query.trim().is_empty() {
                    Database::list_meetings(
                        conn,
                        root,
                        ListInput {
                            limit: 50,
                            cursor: list_cursor,
                        },
                    )
                    .map(LibraryPage::Meetings)
                } else {
                    Database::search_meetings(
                        conn,
                        root,
                        SearchInput {
                            query,
                            limit: 50,
                            cursor: search_cursor,
                        },
                    )
                    .map(LibraryPage::Search)
                }
            },
            move |result| Message::Library(result, generation, more),
        )
    }
    fn save(&mut self) -> Task<Message> {
        if self.saving || !self.dirty() || self.composing {
            return Task::none();
        }
        let (Some(db), Some(meeting)) = (self.db(), self.selected.as_ref()) else {
            return Task::none();
        };
        if self.title.trim().is_empty() {
            self.fail(ErrorKey::InvalidInput.into());
            return Task::none();
        }
        let mut changes = Vec::new();
        if self.title_edited && self.title != meeting.card.title {
            changes.push(MeetingChange::Title {
                value: self.title.clone(),
            });
        }
        let notes = self.editor.text();
        if self.notes_edited && notes != meeting.notes_markdown {
            changes.push(MeetingChange::NotesMarkdown { value: notes });
        }
        let tags = self
            .tags
            .split(',')
            .map(str::trim)
            .filter(|s| !s.is_empty())
            .map(str::to_owned)
            .collect::<Vec<_>>();
        if self.tags_edited && tags != meeting.card.tags {
            changes.push(MeetingChange::Tags { value: tags });
        }
        let id = meeting.card.id.clone();
        let revision = self.revision;
        self.saving = true;
        call(
            db,
            move |conn, root| {
                for change in changes {
                    Database::update_meeting(
                        conn,
                        root,
                        UpdateMeetingInput {
                            meeting_id: id.clone(),
                            change,
                        },
                    )?;
                }
                Database::get_meeting(conn, root, MeetingRef { meeting_id: id })
            },
            move |result| Message::Saved(result, revision),
        )
    }
    fn request(&mut self, op: Operation) -> Task<Message> {
        if self.composing || self.operation_busy {
            return Task::none();
        }
        self.pending = Some(op);
        self.continue_pending()
    }
    fn continue_pending(&mut self) -> Task<Message> {
        if self.saving || self.composing {
            return Task::none();
        }
        if self.dirty() {
            return self.save();
        }
        match self.pending.take() {
            Some(op) => self.execute(op),
            None => Task::none(),
        }
    }
    fn execute(&mut self, op: Operation) -> Task<Message> {
        let Some(db) = self.db() else {
            if let Operation::Close(id) = op {
                return window::close(id);
            }
            return Task::none();
        };
        let id = self.selected.as_ref().map(|m| m.card.id.clone());
        self.error = None;
        match op {
            Operation::Select(meeting_id) => {
                self.operation_busy = true;
                call(
                    db,
                    move |c, r| Database::get_meeting(c, r, MeetingRef { meeting_id }),
                    Message::Loaded,
                )
            }
            Operation::Create(title) => {
                let spoken_language = self
                    .settings
                    .as_ref()
                    .map_or(SpokenLanguage::ViVn, |s| s.spoken_language);
                self.operation_busy = true;
                call(
                    db,
                    move |c, r| {
                        Database::create_meeting(
                            c,
                            r,
                            CreateMeetingInput {
                                id: Uuid::new_v4().to_string(),
                                title,
                                spoken_language,
                            },
                        )
                    },
                    Message::Loaded,
                )
            }
            Operation::Delete(meeting_id) => {
                self.operation_busy = true;
                if id.as_ref() == Some(&meeting_id) {
                    self.selected = None;
                }
                call(
                    db,
                    move |c, r| Database::delete_meeting(c, r, MeetingRef { meeting_id }),
                    Message::Deleted,
                )
            }
            Operation::Close(id) => window::close(id),
            _ if id.is_none() => Task::none(),
            Operation::Bookmark => {
                let meeting_id = id.unwrap();
                let timestamp_ms = self.position;
                let label = (!self.bookmark_label.trim().is_empty())
                    .then(|| self.bookmark_label.trim().to_owned());
                let recording_id = self
                    .selected
                    .as_ref()
                    .and_then(|m| m.recordings.get(self.clip))
                    .map(|r| r.id.clone());
                let input = BookmarkInput {
                    id: Uuid::new_v4().to_string(),
                    meeting_id,
                    timestamp_ms,
                    label,
                    recording_id,
                };
                call(
                    db,
                    move |c, r| Database::upsert_bookmark(c, r, input),
                    Message::BookmarkSaved,
                )
            }
            Operation::DeleteBookmark(child) => {
                let meeting_id = id.unwrap();
                call(
                    db,
                    move |c, r| {
                        Database::delete_bookmark(
                            c,
                            r,
                            ChildRef {
                                meeting_id,
                                id: child,
                            },
                        )
                    },
                    Message::ChildDeleted,
                )
            }
            Operation::ToggleAction(mut action) => {
                action.completed = !action.completed;
                call(
                    db,
                    move |c, r| Database::upsert_action_item(c, r, action),
                    Message::ActionSaved,
                )
            }
            Operation::AddAction(text) => {
                let meeting_id = id.unwrap();
                let sort_order = self.selected.as_ref().map_or(0, |m| {
                    m.action_items
                        .iter()
                        .map(|a| a.sort_order)
                        .max()
                        .map_or(0, |s| s + 1)
                });
                let action = ActionItem {
                    id: Uuid::new_v4().to_string(),
                    meeting_id,
                    text,
                    assignee: None,
                    due_date: None,
                    completed: false,
                    sort_order,
                };
                call(
                    db,
                    move |c, r| Database::upsert_action_item(c, r, action),
                    Message::ActionSaved,
                )
            }
            Operation::DeleteAction(child) => {
                let meeting_id = id.unwrap();
                call(
                    db,
                    move |c, r| {
                        Database::delete_action_item(
                            c,
                            r,
                            ChildRef {
                                meeting_id,
                                id: child,
                            },
                        )
                    },
                    Message::ChildDeleted,
                )
            }
            Operation::Import => {
                let meeting_id = id.unwrap();
                self.operation_busy = true;
                Task::perform(
                    async move {
                        let path = rfd::AsyncFileDialog::new()
                            .add_filter(
                                "MP3 / WAV / WebM / M4A / MP4 / MOV",
                                &["mp3", "wav", "webm", "m4a", "mp4", "mov"],
                            )
                            .pick_file()
                            .await
                            .ok_or(ErrorKey::Cancelled)?
                            .path()
                            .to_path_buf();
                        recording::worker(move || {
                            recording::import_path(
                                &db,
                                meeting_id,
                                Uuid::new_v4().to_string(),
                                path,
                            )
                        })
                        .await
                    },
                    Message::FileImported,
                )
            }
            Operation::DeleteRecording(child) => {
                let meeting_id = id.unwrap();
                self.operation_busy = true;
                call(
                    db,
                    move |c, r| {
                        Database::delete_recording(
                            c,
                            r,
                            ChildRef {
                                meeting_id,
                                id: child,
                            },
                        )
                    },
                    Message::Loaded,
                )
            }
            Operation::Export(format) => {
                let meeting = self.selected.as_ref().unwrap().clone();
                let extension = match format {
                    ExportFormat::Md => "md",
                    ExportFormat::Txt => "txt",
                    ExportFormat::Pdf => "pdf",
                };
                let filename = format!(
                    "{}_{}.{}",
                    loopin_core::names::meeting_date(meeting.card.created_at),
                    loopin_core::names::sanitize_folder_name(&meeting.card.title),
                    extension
                );
                self.operation_busy = true;
                Task::perform(
                    async move {
                        let path = rfd::AsyncFileDialog::new()
                            .set_file_name(filename)
                            .add_filter(extension, &[extension])
                            .save_file()
                            .await
                            .ok_or(ErrorKey::Cancelled)?
                            .path()
                            .to_path_buf();
                        recording::worker(move || {
                            export::export_text(&db, meeting.card.id, format, &path)
                        })
                        .await
                    },
                    Message::Exported,
                )
            }
            Operation::Transcribe(all) => {
                let Some(services) = self.services.clone() else {
                    return Task::none();
                };
                let settings = self.settings.as_ref().unwrap();
                let input = TranscribeInput {
                    meeting_id: id.unwrap(),
                    provider: settings.whisper_provider,
                    language: settings.whisper_language,
                    recording_id: None,
                    retranscribe_all: all,
                };
                self.cloud_busy = true;
                Task::perform(
                    async move {
                        ai_client::transcribe_meeting_whisper(services, Some(json!(input))).await
                    },
                    Message::Transcribed,
                )
            }
            Operation::Summary => {
                let Some(services) = self.services.clone() else {
                    return Task::none();
                };
                let s = self.settings.as_ref().unwrap();
                let input = SummaryInput {
                    meeting_id: id.unwrap(),
                    provider: s.ai_provider,
                    language: s.summary_language,
                };
                self.cloud_busy = true;
                Task::perform(
                    async move {
                        ai_client::generate_meeting_summary(services, Some(json!(input))).await
                    },
                    Message::Summarized,
                )
            }
            Operation::Sync(folder) => {
                let Some(services) = self.services.clone() else {
                    return Task::none();
                };
                let input = DriveSyncInput {
                    meeting_id: id.unwrap(),
                    target_folder_id: folder.as_ref().map(|f| f.id.clone()),
                    target_folder_name: folder.map(|f| f.name),
                    save_as_default: self.drive_default,
                };
                self.cloud_busy = true;
                Task::perform(
                    async move { google_drive::drive_sync_meeting(services, Some(json!(input))).await },
                    Message::DriveSynced,
                )
            }
        }
    }

    fn reload_selected(&mut self) -> Task<Message> {
        let id = self.selected.as_ref().map(|m| m.card.id.clone());
        match id {
            Some(id) => self.request(Operation::Select(id)),
            None => self.refresh(false),
        }
    }

    pub fn update(&mut self, message: Message) -> Task<Message> {
        match message {
            Message::Booted(Ok(boot)) => {
                self.store = Some(boot.store);
                self.services = Some(boot.services);
                self.settings = Some(boot.settings);
                self.cards = boot.page.items;
                self.list_cursor = boot.page.next_cursor;
                self.events = boot.events;
                self.recovery = boot.recovery;
                if cfg!(debug_assertions) && std::env::var_os("LOOPIN_NATIVE_TEST_DATA").is_some() {
                    Task::none()
                } else {
                    self.update(Message::AuthRefresh)
                }
            }
            Message::Booted(Err(error)) => {
                self.fail(error);
                Task::none()
            }
            Message::Retry => bootstrap(),
            Message::Query(query) => {
                self.query = query;
                if self.composing {
                    Task::none()
                } else {
                    self.refresh(false)
                }
            }
            Message::More => self.refresh(true),
            Message::Library(result, generation, more) => {
                if generation != self.list_generation {
                    return Task::none();
                }
                match result {
                    Ok(page) => {
                        let cards = match page {
                            LibraryPage::Meetings(page) => {
                                self.list_cursor = page.next_cursor;
                                self.search_cursor = None;
                                page.items
                            }
                            LibraryPage::Search(page) => {
                                self.search_cursor = page.next_cursor;
                                self.list_cursor = None;
                                let mut unique = std::collections::HashSet::new();
                                page.items
                                    .into_iter()
                                    .filter(|h| unique.insert(h.meeting.id.clone()))
                                    .map(|h| h.meeting)
                                    .collect()
                            }
                        };
                        if !more {
                            self.cards.clear()
                        }
                        for card in cards {
                            if !self.cards.iter().any(|m| m.id == card.id) {
                                self.cards.push(card)
                            }
                        }
                    }
                    Err(e) => self.fail(e),
                }
                Task::none()
            }
            Message::Select(id) => {
                if self.locked() || self.playback_busy {
                    Task::none()
                } else {
                    self.request(Operation::Select(id))
                }
            }
            Message::New => {
                self.dialog = Some(Dialog::Create);
                self.dialog_text = self.t(Key::SidebarUntitled).to_owned();
                Task::none()
            }
            Message::DeleteDialog(id) => {
                self.dialog = Some(Dialog::Delete(id));
                Task::none()
            }
            Message::OpenSettings => {
                self.dialog = Some(Dialog::Settings);
                self.api_key.clear();
                if let Some(settings) = &self.settings {
                    self.endpoint_url = settings
                        .summary_endpoint
                        .as_ref()
                        .map_or(String::new(), |endpoint| endpoint.base_url.clone());
                    self.endpoint_model = settings
                        .summary_endpoint
                        .as_ref()
                        .map_or(String::new(), |endpoint| endpoint.model.clone());
                    self.summary_model = settings.summary_model.clone().unwrap_or_default();
                }
                Task::none()
            }
            Message::OpenExport => {
                self.dialog = Some(Dialog::Export);
                Task::none()
            }
            Message::CloseDialog => {
                if !self.composing {
                    if matches!(self.dialog, Some(Dialog::CloseRecording)) {
                        self.close_after_audio = None;
                    }
                    self.dialog = None;
                    self.api_key.clear()
                }
                Task::none()
            }
            Message::DialogText(text) => {
                self.dialog_text = text;
                Task::none()
            }
            Message::ConfirmDialog => {
                if self.composing {
                    return Task::none();
                }
                match self.dialog.take() {
                    Some(Dialog::Create) => {
                        self.request(Operation::Create(self.dialog_text.clone()))
                    }
                    Some(Dialog::Delete(id)) => self.request(Operation::Delete(id)),
                    Some(Dialog::CloseRecording) => self.update(Message::StopAudio),
                    _ => Task::none(),
                }
            }
            Message::DraftTitle(value) => {
                if self.operation_busy {
                    return Task::none();
                }
                self.title = value;
                self.title_edited = true;
                self.changed();
                Task::none()
            }
            Message::DraftTags(value) => {
                if self.operation_busy {
                    return Task::none();
                }
                self.tags = value;
                self.tags_edited = true;
                self.changed();
                Task::none()
            }
            Message::Edit(action) => {
                let edited = action.is_edit();
                if self.operation_busy {
                    return Task::none();
                }
                self.editor.perform(action);
                if edited {
                    self.notes_edited = true;
                    self.changed();
                    if self.preview_mode {
                        self.preview = markdown::parse(&self.editor.text()).collect();
                    }
                }
                Task::none()
            }
            Message::Insert(value) => {
                if self.composing || self.operation_busy {
                    return Task::none();
                }
                self.editor
                    .perform(text_editor::Action::Edit(text_editor::Edit::Paste(
                        Arc::new(value),
                    )));
                self.notes_edited = true;
                self.changed();
                self.preview = markdown::parse(&self.editor.text()).collect();
                Task::none()
            }
            Message::Format(prefix, suffix) => {
                let value = format!(
                    "{prefix}{}{suffix}",
                    self.editor.selection().unwrap_or_default()
                );
                self.update(Message::Insert(value))
            }
            Message::Template(key) => self.update(Message::Insert(format!("\n{}\n", self.t(key)))),
            Message::TogglePreview => {
                self.preview_mode = !self.preview_mode;
                if self.preview_mode {
                    self.preview = markdown::parse(&self.editor.text()).collect();
                }
                Task::none()
            }
            Message::SaveDraft => self.save(),
            Message::Saved(result, revision) => {
                self.saving = false;
                match result {
                    Ok(meeting) => {
                        self.saved_revision = revision;
                        self.failed_revision = None;
                        if self.revision == revision {
                            self.title_edited = false;
                            self.notes_edited = false;
                            self.tags_edited = false;
                        }
                        self.selected = Some(meeting);
                        Task::batch([self.refresh(false), self.continue_pending()])
                    }
                    Err(e) => {
                        self.fail(e);
                        self.failed_revision = Some(revision);
                        self.pending = None;
                        Task::none()
                    }
                }
            }
            Message::Operation(op) => {
                if matches!(op, Operation::Export(_)) {
                    self.dialog = None;
                }
                self.request(op)
            }
            Message::Loaded(result) => {
                self.operation_busy = false;
                match result {
                    Ok(meeting) => self.set_meeting(meeting),
                    Err(e) => self.fail(e),
                }
                self.refresh(false)
            }
            Message::Deleted(result) => {
                self.operation_busy = false;
                if let Err(e) = result {
                    self.fail(e)
                }
                self.refresh(false)
            }
            Message::Setting(input) => {
                let Some(db) = self.db() else {
                    return Task::none();
                };
                call(
                    db,
                    move |c, r| Database::set_setting(c, r, input),
                    Message::SettingSaved,
                )
            }
            Message::SettingSaved(result) => {
                match result {
                    Ok(settings) => self.settings = Some(settings),
                    Err(e) => self.fail(e),
                }
                Task::none()
            }
            Message::ToggleTheme => {
                let value = if self
                    .settings
                    .as_ref()
                    .is_some_and(|s| s.theme == Theme::Dark)
                {
                    Theme::Light
                } else {
                    Theme::Dark
                };
                self.update(Message::Setting(SettingInput::Theme { value }))
            }
            Message::ToggleSidebar => {
                self.sidebar = !self.sidebar;
                Task::none()
            }
            Message::ToggleInspector => {
                self.inspector = !self.inspector;
                Task::none()
            }
            Message::ToggleAi => {
                self.ai_open = !self.ai_open;
                Task::none()
            }
            Message::BookmarkLabel(value) => {
                self.bookmark_label = value;
                Task::none()
            }
            Message::ActionText(value) => {
                self.action_text = value;
                Task::none()
            }
            Message::BookmarkSaved(result) => {
                match result {
                    Ok(bookmark) => {
                        if let Some(m) = self
                            .selected
                            .as_mut()
                            .filter(|m| m.card.id == bookmark.meeting_id)
                        {
                            m.bookmarks.push(bookmark)
                        }
                        self.bookmark_label.clear()
                    }
                    Err(e) => self.fail(e),
                }
                Task::none()
            }
            Message::ActionSaved(result) => {
                match result {
                    Ok(action) => {
                        if let Some(m) = self
                            .selected
                            .as_mut()
                            .filter(|m| m.card.id == action.meeting_id)
                        {
                            if let Some(existing) =
                                m.action_items.iter_mut().find(|a| a.id == action.id)
                            {
                                *existing = action
                            } else {
                                m.action_items.push(action)
                            }
                        }
                        self.action_text.clear()
                    }
                    Err(e) => self.fail(e),
                }
                Task::none()
            }
            Message::ChildDeleted(result) => {
                if let Err(e) = result {
                    self.fail(e)
                }
                self.reload_selected()
            }
            Message::FileImported(result) => {
                self.operation_busy = false;
                if let Err(e) = result {
                    self.fail(e)
                }
                self.reload_selected()
            }
            Message::Exported(result) => {
                self.operation_busy = false;
                match result {
                    Ok(file) => {
                        self.notice = Some(
                            self.t(Key::Phase5ExportSaved)
                                .replace("{file}", &file.file_name),
                        )
                    }
                    Err(e) => self.fail(e),
                }
                Task::none()
            }
            Message::OpenStorage(path) => {
                let Some(db) = self.db() else {
                    return Task::none();
                };
                Task::perform(
                    recording::worker(move || crate::platform::open_storage(&db, path.as_deref())),
                    Message::Done,
                )
            }
            Message::OpenMedia(path) => {
                let Some(db) = self.db() else {
                    return Task::none();
                };
                Task::perform(
                    recording::worker(move || {
                        let path = std::path::PathBuf::from(path)
                            .canonicalize()
                            .map_err(|_| ErrorKey::DiskIo)?;
                        if path.parent()
                            != Some(
                                db.recordings_dir()
                                    .canonicalize()
                                    .map_err(|_| ErrorKey::DiskIo)?
                                    .as_path(),
                            )
                        {
                            return Err(ErrorKey::PermissionDenied.into());
                        }
                        open::that_detached(path).map_err(|_| ErrorKey::DiskIo.into())
                    }),
                    Message::Done,
                )
            }
            Message::Done(result) => {
                if let Err(e) = result {
                    self.fail(e)
                }
                Task::none()
            }
            Message::AuthRefresh | Message::AuthLogin | Message::AuthLogout => {
                let Some(services) = self.services.clone() else {
                    return Task::none();
                };
                if self.auth_busy {
                    return Task::none();
                }
                self.auth_busy = true;
                self.last_auth = Instant::now();
                if matches!(message, Message::AuthLogin) {
                    self.auth = AuthState::SigningIn;
                }
                let language = self.language();
                Task::perform(
                    async move {
                        match message {
                            Message::AuthLogin => {
                                google_auth::google_login(
                                    services,
                                    Some(json!(GoogleLoginInput { ui_lang: language })),
                                )
                                .await
                            }
                            Message::AuthLogout => google_auth::google_logout(services).await,
                            _ => google_auth::google_get_auth_state(services).await,
                        }
                    },
                    Message::Auth,
                )
            }
            Message::AuthCancel => {
                if let Some(services) = self.services.clone() {
                    if let Err(e) = google_auth::google_cancel_login(services) {
                        self.fail(e)
                    }
                }
                Task::none()
            }
            Message::Auth(result) => {
                self.auth_busy = false;
                match result {
                    Ok(auth) => self.auth = auth,
                    Err(e) => {
                        self.fail(e);
                        if matches!(self.auth, AuthState::SigningIn) {
                            self.auth = AuthState::SignedOut { reason: None };
                            return self.update(Message::AuthRefresh);
                        }
                    }
                }
                Task::none()
            }
            Message::DriveOpen => {
                self.dialog = Some(Dialog::Drive);
                self.dialog_text.clear();
                self.drive_folders = None;
                self.update(Message::DriveBrowse(None))
            }
            Message::DriveBrowse(parent_id) => {
                let Some(services) = self.services.clone() else {
                    return Task::none();
                };
                self.cloud_busy = true;
                Task::perform(
                    async move {
                        google_drive::drive_list_folders(
                            services,
                            Some(json!(DriveListFoldersInput { parent_id })),
                        )
                        .await
                    },
                    Message::DriveListed,
                )
            }
            Message::DriveListed(result) => {
                self.cloud_busy = false;
                match result {
                    Ok(folders) => self.drive_folders = Some(folders),
                    Err(e) => self.fail(e),
                }
                Task::none()
            }
            Message::DriveDefault => {
                self.drive_default = !self.drive_default;
                Task::none()
            }
            Message::DriveCreate => {
                let (Some(services), Some(folders)) =
                    (self.services.clone(), self.drive_folders.as_ref())
                else {
                    return Task::none();
                };
                let name = self.dialog_text.trim().to_owned();
                if name.is_empty() {
                    return Task::none();
                }
                let input = DriveCreateFolderInput {
                    parent_id: Some(folders.parent.id.clone()),
                    name,
                };
                self.cloud_busy = true;
                Task::perform(
                    async move { google_drive::drive_create_folder(services, Some(json!(input))).await },
                    Message::DriveCreated,
                )
            }
            Message::DriveCreated(result) => {
                self.cloud_busy = false;
                match result {
                    Ok(folder) => {
                        self.dialog_text.clear();
                        self.update(Message::DriveBrowse(Some(folder.id)))
                    }
                    Err(e) => {
                        self.fail(e);
                        Task::none()
                    }
                }
            }
            Message::DriveSaveFolder(folder) => {
                let Some(services) = self.services.clone() else {
                    return Task::none();
                };
                self.cloud_busy = true;
                let input = DriveTargetFolderInput {
                    folder_id: Some(folder.id),
                    folder_name: Some(folder.name),
                };
                Task::perform(
                    async move {
                        google_drive::drive_set_target_folder(services, Some(json!(input))).await
                    },
                    Message::DriveSaved,
                )
            }
            Message::DriveSaved(result) => {
                self.cloud_busy = false;
                match result {
                    Ok(_) => {
                        self.dialog = None;
                        self.notice = Some(self.t(Key::NoteEditorSaved).into())
                    }
                    Err(error) => self.fail(error),
                }
                Task::none()
            }
            Message::DriveChoose(folder) => {
                self.dialog = None;
                self.request(Operation::Sync(Some(folder)))
            }
            Message::DriveSynced(result) => {
                self.cloud_busy = false;
                self.progress = None;
                if let Err(e) = result {
                    self.fail(e)
                }
                self.reload_selected()
            }
            Message::DrivePull => {
                let Some(services) = self.services.clone() else {
                    return Task::none();
                };
                self.cloud_busy = true;
                Task::perform(
                    async move {
                        let result = google_drive::drive_pull_meetings(services).await?;
                        serde_json::to_value(result).map_err(|_| ErrorKey::Internal.into())
                    },
                    Message::DrivePulled,
                )
            }
            Message::DrivePulled(result) => {
                self.cloud_busy = false;
                if let Err(e) = result {
                    self.fail(e)
                }
                self.refresh(false)
            }
            Message::Transcribed(result) => {
                self.cloud_busy = false;
                self.progress = None;
                if let Err(e) = result {
                    self.fail(e)
                }
                self.reload_selected()
            }
            Message::Summarized(result) => {
                self.cloud_busy = false;
                match result {
                    Ok(m) => {
                        if self
                            .selected
                            .as_ref()
                            .is_some_and(|s| s.card.id == m.card.id)
                        {
                            self.selected = Some(m)
                        }
                    }
                    Err(e) => self.fail(e),
                }
                Task::none()
            }
            Message::ApiKey(value) => {
                self.api_key = value.0;
                Task::none()
            }
            Message::EndpointUrl(value) => {
                self.endpoint_url = value;
                Task::none()
            }
            Message::EndpointModel(value) => {
                self.endpoint_model = value;
                Task::none()
            }
            Message::SaveEndpoint => self.update(Message::Setting(SettingInput::SummaryEndpoint {
                value: Some(SummaryEndpoint {
                    base_url: self.endpoint_url.trim().to_owned(),
                    model: self.endpoint_model.trim().to_owned(),
                }),
            })),
            Message::SummaryModel(value) => {
                self.summary_model = value;
                Task::none()
            }
            Message::SaveSummaryModel => {
                self.update(Message::Setting(SettingInput::SummaryModel {
                    value: (!self.summary_model.trim().is_empty())
                        .then(|| self.summary_model.trim().to_owned()),
                }))
            }
            Message::SaveApiKey | Message::RemoveApiKey => {
                let Some(services) = self.services.clone() else {
                    return Task::none();
                };
                let provider = self.settings.as_ref().unwrap().ai_provider;
                let key = std::mem::take(&mut self.api_key);
                Task::perform(
                    async move {
                        if matches!(message, Message::SaveApiKey) {
                            ai_client::save_api_key(
                                services,
                                Some(json!({"provider":provider,"key":key})),
                            )
                            .await
                        } else {
                            ai_client::delete_api_key(services, Some(json!({"provider":provider})))
                                .await
                        }
                    },
                    Message::CredentialSaved,
                )
            }
            Message::CredentialSaved(result) => {
                match result {
                    Ok(()) => self.notice = Some(self.t(Key::NoteEditorSaved).to_owned()),
                    Err(e) => self.fail(e),
                }
                Task::none()
            }
            Message::StartAudio => self.start_audio(),
            Message::AudioStarted(result) => {
                self.audio_busy = false;
                match result {
                    Ok(status) => self.audio_status = Some(status),
                    Err(e) => self.fail(e),
                }
                Task::none()
            }
            Message::PauseAudio => {
                let audio = self.audio.clone();
                let pause = self
                    .audio_status
                    .as_ref()
                    .is_some_and(|a| a.session.state == SessionState::Recording);
                self.audio_busy = true;
                Task::perform(
                    async move {
                        audio
                            .lock()
                            .await
                            .as_ref()
                            .ok_or(ErrorKey::NotFound)?
                            .pause(pause)
                            .await
                    },
                    Message::AudioPaused,
                )
            }
            Message::AudioPaused(result) => {
                self.audio_busy = false;
                match result {
                    Ok(status) => self.audio_status = Some(status),
                    Err(e) => self.fail(e),
                }
                Task::none()
            }
            Message::StopAudio => self.stop_audio(),
            Message::AudioStopped(result) => {
                self.audio_busy = false;
                self.audio_status = None;
                self.levels = None;
                if let Err(e) = result {
                    self.fail(e)
                }
                if let Some(id) = self.close_after_audio.take() {
                    self.request(Operation::Close(id))
                } else {
                    self.reload_selected()
                }
            }
            Message::Mic(v) => {
                self.mic = v;
                self.audio_gains()
            }
            Message::Loopback(v) => {
                self.loopback = v;
                self.audio_gains()
            }
            Message::MicGain(v) => {
                self.mic_gain = v;
                self.audio_gains()
            }
            Message::SystemGain(v) => {
                self.system_gain = v;
                self.audio_gains()
            }
            Message::AudioEvent(wasapi::RecordingEvent::Level(level)) => {
                self.position = level.active_ms;
                self.levels = Some(level);
                Task::none()
            }
            Message::AudioEvent(wasapi::RecordingEvent::Error(error)) => {
                self.fail(error.error);
                Task::none()
            }
            Message::ToggleLive(enabled) => {
                self.live_enabled = enabled;
                if enabled {
                    self.live_cursor = self.position;
                    self.live_retry = Instant::now();
                }
                Task::none()
            }
            Message::LiveTranscribed(result) => {
                self.live_busy = false;
                match result {
                    Ok((session, cursor, segments)) => {
                        if self
                            .audio_status
                            .as_ref()
                            .is_some_and(|status| status.session.session_id == session)
                        {
                            self.live_cursor = self.live_cursor.max(cursor);
                        }
                        if let Some(meeting) = self.selected.as_mut() {
                            for segment in segments {
                                if segment.meeting_id == meeting.card.id
                                    && !meeting
                                        .transcript_segments
                                        .iter()
                                        .any(|item| item.id == segment.id)
                                {
                                    meeting.transcript_segments.push(segment);
                                }
                            }
                        }
                    }
                    Err(error) => {
                        if error.is_auth_or_config() {
                            self.live_enabled = false;
                        }
                        self.live_retry = Instant::now() + Duration::from_secs(10);
                        self.fail(error);
                    }
                }
                Task::none()
            }
            Message::ChooseClip(index) => {
                if !self.playback_busy {
                    self.playback = None;
                    self.clip = index;
                    self.position = 0;
                }
                Task::none()
            }
            Message::Seek(ms) => {
                self.position = ms;
                if let Some(player) = &self.playback {
                    if let Err(error) = player.send(loopin_core::playback::Command::Seek(ms)) {
                        self.fail(error)
                    }
                }
                Task::none()
            }
            Message::MarkdownLink(uri) => {
                if let Some(ms) = parse_timestamp(&uri.to_string()) {
                    self.update(Message::Seek(ms))
                } else {
                    Task::none()
                }
            }
            Message::TogglePlayback => {
                if let Some(player) = &self.playback {
                    if let Err(error) = player.send(loopin_core::playback::Command::Toggle) {
                        self.fail(error)
                    }
                    return Task::none();
                }
                let (Some(db), Some(meeting)) = (self.db(), self.selected.as_ref()) else {
                    return Task::none();
                };
                let media = meeting
                    .recordings
                    .get(self.clip)
                    .map(|c| &c.media)
                    .or(meeting.media.as_ref());
                let Some(media) = media else {
                    return Task::none();
                };
                let Some(path) = media.playback_path.clone() else {
                    self.fail(ErrorKey::NotFound.into());
                    return Task::none();
                };
                if matches!(
                    media.mime,
                    MediaMime::VideoWebm
                        | MediaMime::VideoMp4
                        | MediaMime::VideoQuicktime
                        | MediaMime::AudioWebm
                ) {
                    return self.update(Message::OpenMedia(path));
                }
                self.playback_busy = true;
                let position = self.position;
                Task::perform(
                    loopin_core::playback::Playback::start(db, path.into(), position),
                    Message::PlaybackStarted,
                )
            }
            Message::PlaybackStarted(result) => {
                self.playback_busy = false;
                match result {
                    Ok(player) => self.playback = Some(player),
                    Err(e) => self.fail(e),
                }
                Task::none()
            }
            Message::PlaybackSpeed(speed) => {
                self.playback_speed = speed;
                if let Some(player) = &self.playback {
                    if let Err(error) = player.send(loopin_core::playback::Command::Speed(speed)) {
                        self.fail(error)
                    }
                }
                Task::none()
            }
            Message::Close(id) => {
                if self.audio_status.is_some() {
                    self.close_after_audio = Some(id);
                    self.dialog = Some(Dialog::CloseRecording);
                    Task::none()
                } else if self.audio_busy || self.operation_busy || self.cloud_busy {
                    self.fail(ErrorKey::Busy.into());
                    Task::none()
                } else {
                    self.request(Operation::Close(id))
                }
            }
            Message::Event(event) => self.handle_event(event),
            Message::Tick => self.tick(),
        }
    }

    fn start_audio(&mut self) -> Task<Message> {
        let (Some(db), Some(meeting)) = (self.db(), self.selected.as_ref()) else {
            return Task::none();
        };
        if self.audio_busy || self.audio_status.is_some() {
            return Task::none();
        }
        let input = StartWasapiInput {
            meeting_id: meeting.card.id.clone(),
            session_id: Uuid::new_v4().to_string(),
            loopback: self.loopback,
            mic: self.mic,
        };
        let audio = self.audio.clone();
        let queue = self.audio_events.clone();
        self.playback = None;
        self.live_cursor = 0;
        self.live_retry = Instant::now();
        self.audio_busy = true;
        self.position = 0;
        Task::perform(
            async move {
                let mut guard = audio.lock().await;
                if guard.is_some() {
                    return Err(ErrorKey::Busy.into());
                }
                let events = Arc::new(move |event| {
                    if let Ok(mut queue) = queue.lock() {
                        if queue.len() >= 32 {
                            queue.pop_front();
                        }
                        queue.push_back(event)
                    }
                });
                let native = wasapi::start(events, db, input).await?;
                let info = native.start.clone();
                *guard = Some(native);
                Ok(info)
            },
            Message::AudioStarted,
        )
    }
    fn stop_audio(&mut self) -> Task<Message> {
        let Some(db) = self.db() else {
            return Task::none();
        };
        let audio = self.audio.clone();
        self.audio_busy = true;
        Task::perform(
            async move {
                let native = audio.lock().await.take().ok_or(ErrorKey::NotFound)?;
                let session = native.input.session_id.clone();
                native.stop().await;
                recording::worker(move || {
                    let journal = db.run_blocking(|c, _| recording::Journal::read(c, &session))?;
                    if journal.bytes <= 44 {
                        recording::discard(&db, &journal)?;
                        return Err(ErrorKey::EmptyRecording.into());
                    }
                    recording::seal(&db, &journal)
                })
                .await
            },
            Message::AudioStopped,
        )
    }
    fn audio_gains(&self) -> Task<Message> {
        if self.audio_status.is_none() {
            return Task::none();
        }
        let audio = self.audio.clone();
        let mic = if self.mic { self.mic_gain } else { 0. };
        let system = if self.loopback { self.system_gain } else { 0. };
        Task::perform(
            async move {
                audio
                    .lock()
                    .await
                    .as_ref()
                    .ok_or(ErrorKey::NotFound)?
                    .gain(mic, system)
            },
            Message::Done,
        )
    }
    fn handle_event(&mut self, event: Event) -> Task<Message> {
        let activity = matches!(
            event,
            Event::Keyboard(_) | Event::Mouse(iced::mouse::Event::ButtonPressed(_))
        );
        if activity
            && self.last_auth.elapsed() >= Duration::from_secs(60)
            && matches!(self.auth, AuthState::SignedIn { .. })
        {
            let refresh = self.update(Message::AuthRefresh);
            let handler = self.handle_input_event(event);
            return Task::batch([refresh, handler]);
        }
        self.handle_input_event(event)
    }
    fn handle_input_event(&mut self, event: Event) -> Task<Message> {
        match event {
            Event::InputMethod(input_method::Event::Preedit(value, _)) => {
                self.composing = !value.is_empty();
                Task::none()
            }
            Event::InputMethod(input_method::Event::Commit(_) | input_method::Event::Closed) => {
                self.composing = false;
                Task::none()
            }
            Event::Window(window::Event::Focused) => {
                self.composing = false;
                if cfg!(debug_assertions) && std::env::var_os("LOOPIN_NATIVE_TEST_DATA").is_some() {
                    Task::none()
                } else {
                    self.update(Message::AuthRefresh)
                }
            }
            Event::Keyboard(keyboard::Event::KeyPressed { key, modifiers, .. })
                if !self.composing && self.dialog.is_none() && modifiers.command() =>
            {
                if let keyboard::Key::Character(key) = key.as_ref() {
                    if key.eq_ignore_ascii_case("t") {
                        return self
                            .update(Message::Insert(format!("[{}]", timestamp(self.position))));
                    }
                    if key.eq_ignore_ascii_case("b") {
                        return self.request(Operation::Bookmark);
                    }
                }
                Task::none()
            }
            _ => Task::none(),
        }
    }
    fn tick(&mut self) -> Task<Message> {
        let events = self
            .events
            .lock()
            .map(|mut q| q.drain(..).collect::<Vec<_>>())
            .unwrap_or_default();
        for (name, payload) in events {
            match name.as_str() {
                "auth:state-changed" => {
                    if payload.get("status").and_then(Value::as_str) == Some("signed_out") {
                        self.auth = AuthState::SignedOut {
                            reason: payload
                                .get("reason")
                                .filter(|v| !v.is_null())
                                .map(|_| "session_expired"),
                        }
                    }
                }
                "drive:upload-progress" | "drive:download-progress" => {
                    self.progress = payload.get("percent").and_then(Value::as_u64)
                }
                "transcribe:progress" => {
                    let done = payload
                        .get("completed")
                        .and_then(Value::as_u64)
                        .unwrap_or(0);
                    let total = payload
                        .get("total")
                        .and_then(Value::as_u64)
                        .unwrap_or(1)
                        .max(1);
                    self.progress = Some(done.saturating_mul(100) / total)
                }
                _ => {}
            }
        }
        let levels = self
            .audio_events
            .lock()
            .map(|mut q| q.drain(..).collect::<Vec<_>>())
            .unwrap_or_default();
        for event in levels {
            let _ = self.update(Message::AudioEvent(event));
        }
        if let Some(playback) = &self.playback {
            self.position = playback.position();
            let failed = playback.take_error();
            if playback.finished() {
                self.playback = None;
                self.position = 0;
            }
            if failed {
                self.fail(ErrorKey::UnsupportedMedia.into());
            }
        }
        let live = self.live_task();
        let save = if self.dirty()
            && self.failed_revision != Some(self.revision)
            && !self.composing
            && !self.saving
            && Instant::now() >= self.save_after
        {
            self.save()
        } else {
            Task::none()
        };
        Task::batch([live, save])
    }

    fn live_task(&mut self) -> Task<Message> {
        let (Some(services), Some(session), Some(meeting)) = (
            self.services.clone(),
            self.audio_status.as_ref(),
            self.selected.as_ref(),
        ) else {
            return Task::none();
        };
        if !self.live_enabled
            || self.live_busy
            || session.session.state != SessionState::Recording
            || self.position < self.live_cursor.saturating_add(4500)
            || Instant::now() < self.live_retry
        {
            return Task::none();
        }
        let session_id = session.session.session_id.clone();
        let meeting_id = meeting.card.id.clone();
        let language = meeting.card.spoken_language;
        let cursor = self.live_cursor;
        self.live_busy = true;
        Task::perform(
            async move {
                let result=ai_client::transcribe_live_wasapi(services.clone(),Some(json!({"meetingId":meeting_id,"sessionId":session_id,"fromMs":cursor,"minMs":4500,"language":language}))).await?;
                let speaker = match language {
                    SpokenLanguage::ViVn => UiLanguage::Vi,
                    SpokenLanguage::EnUs => UiLanguage::En,
                    SpokenLanguage::JaJp => UiLanguage::Ja,
                };
                let segments = result
                    .segments
                    .into_iter()
                    .map(|s| LiveSegmentInput {
                        id: s.id,
                        start_ms: s.start_ms,
                        end_ms: s.end_ms,
                        text: s.text,
                        language: match s.language {
                            SegmentLanguage::Vi => UiLanguage::Vi,
                            SegmentLanguage::En => UiLanguage::En,
                            SegmentLanguage::Ja => UiLanguage::Ja,
                            SegmentLanguage::Und => speaker,
                        },
                        recording_id: Some(session_id.clone()),
                        translated_text: s.translated_text,
                    })
                    .collect::<Vec<_>>();
                let mut saved = Vec::new();
                for chunk in segments.chunks(100) {
                    let input = SaveSegmentsInput {
                        meeting_id: meeting_id.clone(),
                        segments: chunk.to_vec(),
                    };
                    saved.extend(
                        services
                            .db()
                            .run(move |c, r| Database::save_transcript_segments(c, r, input))
                            .await?,
                    );
                }
                Ok((session_id, result.next_ms, saved))
            },
            Message::LiveTranscribed,
        )
    }
}

pub fn timestamp(ms: u64) -> String {
    let seconds = ms / 1000;
    if seconds >= 3600 {
        format!(
            "{:02}:{:02}:{:02}",
            seconds / 3600,
            seconds / 60 % 60,
            seconds % 60
        )
    } else {
        format!("{:02}:{:02}", seconds / 60, seconds % 60)
    }
}
fn parse_timestamp(text: &str) -> Option<u64> {
    let text = text.trim_matches(|c| c == '[' || c == ']');
    let parts = text
        .split(':')
        .map(str::parse::<u64>)
        .collect::<std::result::Result<Vec<_>, _>>()
        .ok()?;
    match parts.as_slice() {
        [m, s] if *s < 60 => Some((m * 60 + s) * 1000),
        [h, m, s] if *m < 60 && *s < 60 => Some((h * 3600 + m * 60 + s) * 1000),
        _ => None,
    }
}
