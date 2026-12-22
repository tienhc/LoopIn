use crate::visual_notes::{self, NoteMode, VisualNotes};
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
    recording::{self, screen, wasapi},
    services::Services,
    speech,
    storage::{self, LocalStore},
    updater,
};
use serde_json::{json, Value};
use std::{
    collections::{HashMap, VecDeque},
    fmt,
    sync::{
        atomic::{AtomicBool, AtomicU64, Ordering},
        Arc, Mutex,
    },
    time::{Duration, Instant},
};
use uuid::Uuid;

type Events = Arc<Mutex<VecDeque<(String, Value)>>>;
type Audio = Arc<tokio::sync::Mutex<Option<wasapi::Native>>>;
type Screen = Arc<tokio::sync::Mutex<Option<screen::Screen>>>;

#[derive(Debug, Clone)]
pub struct Boot {
    store: Arc<LocalStore>,
    services: Services,
    settings: Settings,
    page: MeetingPage,
    recovery: Vec<recording::RecoveryEntry>,
    events: Events,
    speech_helper: bool,
    speech_model: bool,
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
    ScreenSource,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum RecorderMode {
    Screen,
    Audio,
    Import,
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
    InstallUpdate(updater::Update),
    Close,
}

#[derive(Debug, Clone)]
pub enum UpdaterStatus {
    Idle,
    Checking,
    UpToDate,
    NoRelease,
    Available(updater::Update),
    Downloading,
    Installing,
    Failed(IpcError),
}

impl UpdaterStatus {
    pub fn busy(&self) -> bool {
        matches!(self, Self::Checking | Self::Downloading | Self::Installing)
    }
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
    CheckUpdate,
    UpdateChecked(Result<updater::Check>),
    InstallUpdate,
    UpdateInstalled(Result<()>),
    WindowOpened,
    ToggleHud,
    ToggleHudNotes,
    DragHud,
    OpenMain,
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
    ChangeNoteMode(NoteMode),
    BeginBlock(usize),
    EditBlock(text_editor::Action),
    FinishBlock,
    AddBlock,
    RemoveBlock(usize),
    MoveBlock(usize, bool),
    ToggleNoteTask(usize, bool),
    PickNoteImage,
    PasteNoteContent,
    NoteContentPasted(Result<loopin_core::images::ClipboardContent>),
    NoteImagePicked(Result<SavedImage>),
    NoteImagesLoaded(u64, Vec<(String, iced::widget::image::Handle)>),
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
    Event(Event, window::Id),
    Close(window::Id),
    BookmarkLabel(String),
    ActionText(String),
    BookmarkSaved(Result<Bookmark>),
    ChildDeleted(Result<()>),
    ActionSaved(Result<ActionItem>),
    FileImported(Result<SavedRecording>),
    Exported(Result<ExportResult>),
    OpenStorage(Option<String>),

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
    ChooseRecorderMode(RecorderMode),
    SelectScreen,
    ScreenSources(Result<Vec<screen::Source>>),
    StartScreen(screen::Source),
    ScreenSwitched(Result<()>, screen::Source),
    AudioStarted(Result<WasapiStarted>),
    PauseAudio,
    AudioPaused(Result<WasapiStarted>),
    StopAudio,
    AudioStopped(Result<SavedRecording>),
    RecoverRecordings,
    RecordingsRecovered(Result<Vec<recording::RecoveryEntry>>),
    Mic(bool),
    Loopback(bool),
    MicGain(f32),
    SystemGain(f32),
    AudioEvent(wasapi::RecordingEvent),
    ToggleLive(bool),
    ChooseSpeech(bool),
    DownloadSpeechModel,
    SpeechModelDownloaded(Result<()>),
    LiveTranscribed(Result<(String, u64, Vec<TranscriptSegment>)>),
    ChooseClip(usize),
    Seek(u64),
    SeekRecording(Option<String>, u64),
    MarkdownLink(markdown::Uri),
    TogglePlayback,
    PlaybackStarted(Result<Arc<loopin_core::playback::Playback>>),
    PlaybackSpeed(f32),
    ToggleVideo,
    ToggleScreenPreview,
    ToggleRecorderOptions,
}

pub struct App {
    pub updater_status: UpdaterStatus,
    pub update_percent: u64,
    update_progress: Arc<AtomicU64>,
    pub main_window: window::Id,
    focused_window: window::Id,
    pub hud_window: Option<window::Id>,
    pub hud_expanded: bool,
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
    pub note_mode: NoteMode,
    pub visual_notes: VisualNotes,
    pub note_image_refs: Vec<String>,
    pub note_images: HashMap<String, iced::widget::image::Handle>,
    image_generation: u64,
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
    screen: Screen,
    pub screen_source: Option<screen::Source>,
    pub screen_sources: Vec<screen::Source>,
    pub screen_preview: Option<iced::widget::image::Handle>,
    capture_preview: Option<Arc<Mutex<Option<loopin_core::playback::Frame>>>>,
    screen_failed: Arc<AtomicBool>,
    pub show_screen_preview: bool,
    pub audio_status: Option<WasapiStarted>,
    pub audio_busy: bool,
    pub recorder_mode: RecorderMode,
    pub recorder_options: bool,
    pub mic: bool,
    pub loopback: bool,
    pub mic_gain: f32,
    pub system_gain: f32,
    pub levels: Option<WasapiLevelEvent>,
    pub live_enabled: bool,
    pub speech_local: bool,
    pub speech_helper: bool,
    pub speech_model: bool,
    pub speech_downloading: bool,
    pub live_busy: bool,
    live_cursor: u64,
    live_retry: Instant,
    audio_events: Arc<Mutex<VecDeque<wasapi::RecordingEvent>>>,
    pub clip: usize,
    pub position: u64,
    pub playback: Option<Arc<loopin_core::playback::Playback>>,
    pub video_frame: Option<iced::widget::image::Handle>,
    pub waveform: Option<Vec<f32>>,
    pub show_video: bool,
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
                let recovery = screen::recover(&store.database)?;
                let speech_helper = speech::helper_available();
                let speech_model = speech::model_ready(&store.database);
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
                    speech_helper,
                    speech_model,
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
        let (main_window, open) = window::open(window::Settings {
            size: iced::Size::new(1280.0, 800.0),
            min_size: Some(iced::Size::new(960.0, 640.0)),
            icon: crate::platform::app_icon(),
            exit_on_close_request: false,
            ..Default::default()
        });
        (
            Self {
                updater_status: UpdaterStatus::Idle,
                update_percent: 0,
                update_progress: Arc::new(AtomicU64::new(0)),
                main_window,
                focused_window: main_window,
                hud_window: None,
                hud_expanded: false,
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
                note_mode: NoteMode::Visual,
                visual_notes: VisualNotes::default(),
                note_image_refs: vec![],
                note_images: HashMap::new(),
                image_generation: 0,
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
                screen: Arc::new(tokio::sync::Mutex::new(None)),
                screen_source: None,
                screen_sources: vec![],
                screen_preview: None,
                capture_preview: None,
                screen_failed: Arc::new(AtomicBool::new(false)),
                show_screen_preview: true,
                audio_status: None,
                audio_busy: false,
                recorder_mode: RecorderMode::Screen,
                recorder_options: false,
                mic: true,
                loopback: true,
                mic_gain: 1.,
                system_gain: 1.,
                levels: None,
                live_enabled: false,
                speech_local: true,
                speech_helper: false,
                speech_model: false,
                speech_downloading: false,
                live_busy: false,
                live_cursor: 0,
                live_retry: Instant::now(),
                audio_events: Arc::new(Mutex::new(VecDeque::new())),
                clip: 0,
                position: 0,
                playback: None,
                video_frame: None,
                waveform: None,
                show_video: true,
                playback_speed: 1.0,
                playback_busy: false,
                close_after_audio: None,
            },
            Task::batch([open.map(|_| Message::WindowOpened), bootstrap()]),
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
    fn show_hud(&mut self) -> Task<Message> {
        if self.hud_window.is_some() || self.audio_status.is_none() {
            return Task::none();
        }
        self.hud_expanded = false;
        let (id, open) = window::open(window::Settings {
            size: iced::Size::new(410.0, 76.0),
            position: window::Position::SpecificWith(|size, screen| {
                iced::Point::new((screen.width - size.width - 24.0).max(0.0), 24.0)
            }),
            resizable: false,
            decorations: false,
            minimizable: false,
            level: window::Level::AlwaysOnTop,
            icon: crate::platform::app_icon(),
            exit_on_close_request: false,
            ..Default::default()
        });
        self.hud_window = Some(id);
        open.map(|_| Message::WindowOpened)
    }

    fn hide_hud(&mut self) -> Task<Message> {
        self.hud_expanded = false;
        self.hud_window
            .take()
            .map_or_else(Task::none, window::close)
    }
    pub fn locked(&self) -> bool {
        self.audio_status.is_some() || self.audio_busy || self.operation_busy || self.playback_busy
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
            || self.live_busy
            || self.updater_status.busy();
        Subscription::batch([
            event::listen_with(|event, _, id| Some(Message::Event(event, id))),
            window::close_requests().map(Message::Close),
            if needs_timer {
                iced::time::every(Duration::from_millis(if self.playback.is_some() {
                    50
                } else {
                    150
                }))
                .map(|_| Message::Tick)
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
        self.preview = visual_notes::preview(&meeting.notes_markdown);
        self.visual_notes.rebuild(&meeting.notes_markdown);
        self.note_image_refs.clear();
        self.note_images.clear();
        self.image_generation += 1;
        self.playback = None;
        self.video_frame = None;
        self.waveform = None;
        self.clip = 0;
        self.position = 0;
        self.saved_revision = self.revision;
        self.title_edited = false;
        self.notes_edited = false;
        self.tags_edited = false;
        self.failed_revision = None;
        self.selected = Some(meeting);
    }

    fn replace_notes(&mut self, notes: String, rebuild: bool) {
        self.editor = text_editor::Content::with_text(&notes);
        self.notes_edited = true;
        self.changed();
        if rebuild {
            self.visual_notes.rebuild(&notes);
        }
        if self.note_mode == NoteMode::Preview {
            self.preview = visual_notes::preview(&notes);
        }
    }

    fn use_visual_editor(&self) -> bool {
        self.note_mode == NoteMode::Visual && self.focused_window == self.main_window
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
    fn load_note_images(&mut self) -> Task<Message> {
        let Some(db) = self.db() else {
            return Task::none();
        };
        let references = loopin_core::images::references(&self.editor.text());
        if references == self.note_image_refs {
            return Task::none();
        }
        self.note_images.retain(|uri, _| references.contains(uri));
        self.note_image_refs = references;
        let missing = self
            .note_image_refs
            .iter()
            .filter(|uri| !self.note_images.contains_key(*uri))
            .cloned()
            .collect::<Vec<_>>();
        self.image_generation += 1;
        let generation = self.image_generation;
        if missing.is_empty() {
            return Task::none();
        }
        Task::perform(
            async move {
                tokio::task::spawn_blocking(move || {
                    missing
                        .into_iter()
                        .filter_map(|uri| {
                            let (width, height, pixels) =
                                loopin_core::images::preview(db.images_dir(), &uri).ok()?;
                            Some((
                                uri,
                                iced::widget::image::Handle::from_rgba(width, height, pixels),
                            ))
                        })
                        .collect::<Vec<_>>()
                })
                .await
                .unwrap_or_default()
            },
            move |images| Message::NoteImagesLoaded(generation, images),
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
            if let Operation::Close = op {
                return iced::exit();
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
            Operation::Close => iced::exit(),
            Operation::InstallUpdate(update) => {
                if self.locked()
                    || self.cloud_busy
                    || self.live_busy
                    || self.speech_downloading
                    || self.auth_busy
                {
                    self.notice = Some(self.t(Key::UpdaterBusyRecording).to_owned());
                    return Task::none();
                }
                self.playback = None;
                self.operation_busy = true;
                self.update_percent = 0;
                self.update_progress = Arc::new(AtomicU64::new(0));
                self.updater_status = UpdaterStatus::Downloading;
                Task::perform(
                    updater::download_and_install(db, update, self.update_progress.clone()),
                    Message::UpdateInstalled,
                )
            }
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
            Message::CheckUpdate => {
                if self.updater_status.busy() {
                    return Task::none();
                }
                self.updater_status = UpdaterStatus::Checking;
                Task::perform(
                    updater::check(env!("CARGO_PKG_VERSION").to_owned()),
                    Message::UpdateChecked,
                )
            }
            Message::UpdateChecked(result) => {
                self.updater_status = match result {
                    Ok(updater::Check::UpToDate) => UpdaterStatus::UpToDate,
                    Ok(updater::Check::NoRelease) => UpdaterStatus::NoRelease,
                    Ok(updater::Check::Available(update)) => UpdaterStatus::Available(update),
                    Err(error) => UpdaterStatus::Failed(error),
                };
                Task::none()
            }
            Message::InstallUpdate => {
                if self.locked()
                    || self.cloud_busy
                    || self.live_busy
                    || self.speech_downloading
                    || self.auth_busy
                {
                    self.notice = Some(self.t(Key::UpdaterBusyRecording).to_owned());
                    return Task::none();
                }
                if let UpdaterStatus::Available(update) = &self.updater_status {
                    return self.request(Operation::InstallUpdate(update.clone()));
                }
                Task::none()
            }
            Message::UpdateInstalled(result) => {
                self.operation_busy = false;
                match result {
                    Ok(()) => iced::exit(),
                    Err(error) => {
                        self.updater_status = UpdaterStatus::Failed(error);
                        Task::none()
                    }
                }
            }
            Message::WindowOpened => Task::none(),
            Message::ToggleHud => {
                if self.hud_window.is_some() {
                    self.hide_hud()
                } else {
                    self.show_hud()
                }
            }
            Message::ToggleHudNotes => {
                if let Some(id) = self.hud_window {
                    self.hud_expanded = !self.hud_expanded;
                    return window::resize(
                        id,
                        iced::Size::new(410.0, if self.hud_expanded { 285.0 } else { 76.0 }),
                    );
                }
                Task::none()
            }
            Message::DragHud => self.hud_window.map_or_else(Task::none, window::drag),
            Message::OpenMain => Task::batch([
                window::minimize(self.main_window, false),
                window::gain_focus(self.main_window),
            ]),
            Message::Booted(Ok(boot)) => {
                self.store = Some(boot.store);
                self.services = Some(boot.services);
                self.settings = Some(boot.settings);
                self.cards = boot.page.items;
                self.list_cursor = boot.page.next_cursor;
                self.events = boot.events;
                self.recovery = boot.recovery;
                self.speech_helper = boot.speech_helper;
                self.speech_model = boot.speech_model;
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
                    if self.note_mode == NoteMode::Preview {
                        self.preview = visual_notes::preview(&self.editor.text());
                    } else if self.note_mode == NoteMode::Visual {
                        self.visual_notes.rebuild(&self.editor.text());
                    }
                }
                Task::none()
            }
            Message::Insert(value) => {
                if self.composing || self.operation_busy {
                    return Task::none();
                }
                if self.note_mode == NoteMode::Preview && self.focused_window == self.main_window {
                    self.note_mode = NoteMode::Visual;
                    self.visual_notes.rebuild(&self.editor.text());
                }
                if self.use_visual_editor() {
                    if self.visual_notes.active.is_none() {
                        self.visual_notes.add(&self.editor.text());
                    }
                    let action =
                        text_editor::Action::Edit(text_editor::Edit::Paste(Arc::new(value)));
                    return self.update(Message::EditBlock(action));
                }
                self.editor
                    .perform(text_editor::Action::Edit(text_editor::Edit::Paste(
                        Arc::new(value),
                    )));
                self.notes_edited = true;
                self.changed();
                self.preview = visual_notes::preview(&self.editor.text());
                if self.note_mode == NoteMode::Visual {
                    self.visual_notes.rebuild(&self.editor.text());
                }
                self.load_note_images()
            }
            Message::Format(prefix, suffix) => {
                let selection = if self.use_visual_editor() {
                    self.visual_notes
                        .active
                        .as_ref()
                        .and_then(|active| active.content.selection())
                } else {
                    self.editor.selection()
                };
                let value = format!("{prefix}{}{suffix}", selection.unwrap_or_default());
                self.update(Message::Insert(value))
            }
            Message::Template(key) => self.update(Message::Insert(format!("\n{}\n", self.t(key)))),
            Message::ChangeNoteMode(mode) => {
                if self.composing || self.operation_busy {
                    return Task::none();
                }
                self.note_mode = mode;
                let notes = self.editor.text();
                self.visual_notes.rebuild(&notes);
                self.preview = visual_notes::preview(&notes);
                self.load_note_images()
            }
            Message::BeginBlock(index) => {
                if !self.composing && !self.operation_busy {
                    self.visual_notes.begin(&self.editor.text(), index);
                    return iced::widget::operation::focus("note-block-editor");
                }
                Task::none()
            }
            Message::EditBlock(action) => {
                if self.operation_busy {
                    return Task::none();
                }
                if let Some(notes) = self.visual_notes.edit(&self.editor.text(), action) {
                    self.replace_notes(notes, false);
                    return self.load_note_images();
                }
                Task::none()
            }
            Message::FinishBlock => {
                if !self.composing {
                    self.visual_notes.rebuild(&self.editor.text());
                }
                Task::none()
            }
            Message::AddBlock => {
                if !self.composing && !self.operation_busy {
                    self.visual_notes.add(&self.editor.text());
                    return iced::widget::operation::focus("note-block-editor");
                }
                Task::none()
            }
            Message::RemoveBlock(index) => {
                if !self.composing && !self.operation_busy {
                    if let Some(notes) = self.visual_notes.remove(&self.editor.text(), index) {
                        self.replace_notes(notes, false);
                        return self.load_note_images();
                    }
                }
                Task::none()
            }
            Message::MoveBlock(index, up) => {
                if !self.composing && !self.operation_busy {
                    if let Some(notes) =
                        self.visual_notes.move_block(&self.editor.text(), index, up)
                    {
                        self.replace_notes(notes, false);
                    }
                }
                Task::none()
            }
            Message::ToggleNoteTask(offset, done) => {
                if !self.composing && !self.operation_busy {
                    if let Some(notes) =
                        loopin_core::notes::set_task(&self.editor.text(), offset, done)
                    {
                        self.replace_notes(notes, true);
                    }
                }
                Task::none()
            }
            Message::PickNoteImage => {
                if self.operation_busy || self.composing || self.selected.is_none() {
                    return Task::none();
                }
                let Some(db) = self.db() else {
                    return Task::none();
                };
                self.operation_busy = true;
                Task::perform(
                    async move {
                        let path = rfd::AsyncFileDialog::new()
                            .add_filter(
                                "PNG / JPEG / WebP / GIF",
                                &["png", "jpg", "jpeg", "webp", "gif"],
                            )
                            .pick_file()
                            .await
                            .ok_or(ErrorKey::Cancelled)?
                            .path()
                            .to_path_buf();
                        recording::worker(move || {
                            loopin_core::images::import_path(db.images_dir(), &path)
                        })
                        .await
                    },
                    Message::NoteImagePicked,
                )
            }
            Message::PasteNoteContent => {
                if self.operation_busy || self.composing || self.selected.is_none() {
                    return Task::none();
                }
                #[cfg(debug_assertions)]
                if std::env::var_os("LOOPIN_NATIVE_TEST_DATA").is_some() {
                    return iced::clipboard::read().map(|text| {
                        Message::NoteContentPasted(
                            text.map(loopin_core::images::ClipboardContent::Text)
                                .ok_or_else(|| ErrorKey::Cancelled.into()),
                        )
                    });
                }
                let Some(db) = self.db() else {
                    return Task::none();
                };
                self.operation_busy = true;
                Task::perform(
                    recording::worker(move || loopin_core::images::paste(db.images_dir())),
                    Message::NoteContentPasted,
                )
            }
            Message::NoteContentPasted(result) => {
                self.operation_busy = false;
                match result {
                    Ok(loopin_core::images::ClipboardContent::Image(saved)) => {
                        self.update(Message::NoteImagePicked(Ok(saved)))
                    }
                    Ok(loopin_core::images::ClipboardContent::Text(text)) => {
                        self.update(Message::Insert(text))
                    }
                    Err(error) => {
                        self.fail(error);
                        Task::none()
                    }
                }
            }
            Message::NoteImagePicked(result) => {
                self.operation_busy = false;
                match result {
                    Ok(saved) => self.update(Message::Insert(format!(
                        "\n![{}]({})\n",
                        self.t(Key::NoteEditorImageAlt),
                        saved.markdown_url
                    ))),
                    Err(error) => {
                        self.fail(error);
                        Task::none()
                    }
                }
            }
            Message::NoteImagesLoaded(generation, images) => {
                if generation == self.image_generation {
                    self.note_images.extend(images);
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
                        Task::batch([
                            self.refresh(false),
                            self.load_note_images(),
                            self.continue_pending(),
                        ])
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
                Task::batch([self.refresh(false), self.load_note_images()])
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
            Message::StartAudio => self.start_audio(None),
            Message::ChooseRecorderMode(mode) => {
                if !self.audio_busy && self.audio_status.is_none() {
                    self.recorder_mode = mode;
                }
                Task::none()
            }
            Message::ToggleRecorderOptions => {
                self.recorder_options = !self.recorder_options;
                Task::none()
            }
            Message::SelectScreen => {
                if self.audio_busy {
                    return Task::none();
                }
                self.screen_sources.clear();
                self.dialog = Some(Dialog::ScreenSource);
                Task::perform(recording::worker(screen::sources), Message::ScreenSources)
            }
            Message::ScreenSources(result) => {
                if matches!(self.dialog, Some(Dialog::ScreenSource)) {
                    match result {
                        Ok(sources) => self.screen_sources = sources,
                        Err(error) => {
                            self.dialog = None;
                            self.fail(error);
                        }
                    }
                }
                Task::none()
            }
            Message::StartScreen(source) => {
                self.dialog = None;
                if self.screen_source.is_some() {
                    let screen = self.screen.clone();
                    let requested = source.clone();
                    self.audio_busy = true;
                    return Task::perform(
                        async move {
                            screen
                                .lock()
                                .await
                                .as_ref()
                                .ok_or(ErrorKey::NotFound)?
                                .switch(requested)
                                .await
                        },
                        move |result| Message::ScreenSwitched(result, source.clone()),
                    );
                }
                self.start_audio(Some(source))
            }
            Message::ScreenSwitched(result, source) => {
                self.audio_busy = false;
                match result {
                    Ok(()) => self.screen_source = Some(source),
                    Err(error) => self.fail(error),
                }
                Task::none()
            }
            Message::ToggleScreenPreview => {
                self.show_screen_preview = !self.show_screen_preview;
                Task::none()
            }
            Message::AudioStarted(result) => {
                self.audio_busy = false;
                match result {
                    Ok(status) => {
                        self.audio_status = Some(status);
                        return self.show_hud();
                    }
                    Err(e) => {
                        self.screen_source = None;
                        self.capture_preview = None;
                        self.fail(e);
                    }
                }
                Task::none()
            }
            Message::PauseAudio => {
                let audio = self.audio.clone();
                let screen = self.screen.clone();
                let pause = self
                    .audio_status
                    .as_ref()
                    .is_some_and(|a| a.session.state == SessionState::Recording);
                self.audio_busy = true;
                Task::perform(
                    async move {
                        let video = screen.lock().await;
                        if let Some(video) = video.as_ref() {
                            video.pause(pause).await?;
                        }
                        let result = audio
                            .lock()
                            .await
                            .as_ref()
                            .ok_or(ErrorKey::NotFound)?
                            .pause(pause)
                            .await;
                        if result.is_err() {
                            if let Some(video) = video.as_ref() {
                                let _ = video.pause(!pause).await;
                            }
                        }
                        result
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
                let session = self
                    .audio_status
                    .as_ref()
                    .map(|status| status.session.clone());
                self.audio_busy = false;
                self.audio_status = None;
                self.screen_source = None;
                self.screen_preview = None;
                self.capture_preview = None;
                self.levels = None;
                if let Err(e) = result {
                    if let Some(session) = session {
                        if !matches!(e.message_key(), ErrorKey::EmptyRecording) {
                            self.recovery.push(recording::RecoveryEntry::Failed {
                                session_id: session.session_id,
                                meeting_id: session.meeting_id,
                                error: e.clone(),
                            });
                        }
                    }
                    self.fail(e)
                }
                let hud = self.hide_hud();
                let next = if self.close_after_audio.take().is_some() {
                    self.request(Operation::Close)
                } else {
                    self.reload_selected()
                };
                Task::batch([hud, next])
            }
            Message::RecoverRecordings => {
                if self.locked() || self.cloud_busy {
                    return Task::none();
                }
                let Some(db) = self.db() else {
                    return Task::none();
                };
                self.operation_busy = true;
                Task::perform(
                    recording::worker(move || screen::recover(&db)),
                    Message::RecordingsRecovered,
                )
            }
            Message::RecordingsRecovered(result) => {
                self.operation_busy = false;
                match result {
                    Ok(entries) => {
                        self.recovery = entries;
                        self.reload_selected()
                    }
                    Err(error) => {
                        self.fail(error);
                        Task::none()
                    }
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
                if enabled && self.speech_local && !(self.speech_helper && self.speech_model) {
                    return Task::none();
                }
                self.live_enabled = enabled;
                if enabled {
                    self.live_cursor = self.position;
                    self.live_retry = Instant::now();
                }
                Task::none()
            }
            Message::ChooseSpeech(local) => {
                if self.live_busy {
                    return Task::none();
                }
                self.speech_local = local;
                self.live_enabled = false;
                self.live_cursor = self.position;
                Task::none()
            }
            Message::DownloadSpeechModel => {
                if self.speech_downloading || !self.speech_helper || self.locked() {
                    return Task::none();
                }
                let Some(db) = self.db() else {
                    return Task::none();
                };
                self.speech_downloading = true;
                Task::perform(speech::download_model(db), Message::SpeechModelDownloaded)
            }
            Message::SpeechModelDownloaded(result) => {
                self.speech_downloading = false;
                match result {
                    Ok(()) => self.speech_model = true,
                    Err(error) => self.fail(error),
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
                        if self.speech_local || error.is_auth_or_config() {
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
                    self.video_frame = None;
                    self.waveform = None;
                    self.clip = index;
                    self.position = 0;
                }
                Task::none()
            }
            Message::Seek(ms) => {
                if self.audio_status.is_some() || self.audio_busy {
                    return Task::none();
                }
                let duration = self.selected.as_ref().map_or(0, |meeting| {
                    meeting
                        .recordings
                        .get(self.clip)
                        .map_or(meeting.card.duration_ms, |clip| clip.duration_ms)
                });
                let ms = ms.min(duration);
                self.position = ms;
                if let Some(player) = &self.playback {
                    if let Err(error) = player.send(loopin_core::playback::Command::Seek(ms)) {
                        self.fail(error)
                    }
                }
                Task::none()
            }
            Message::SeekRecording(recording, ms) => {
                if self.audio_status.is_some() || self.audio_busy || self.playback_busy {
                    return Task::none();
                }
                if let Some(id) = recording {
                    if let Some(index) = self.selected.as_ref().and_then(|meeting| {
                        meeting.recordings.iter().position(|clip| clip.id == id)
                    }) {
                        if index != self.clip {
                            let _ = self.update(Message::ChooseClip(index));
                        }
                    }
                }
                let _ = self.update(Message::Seek(ms));
                if let Some(player) = &self.playback {
                    if let Err(error) = player.send(loopin_core::playback::Command::Play) {
                        self.fail(error);
                    }
                    Task::none()
                } else {
                    self.update(Message::TogglePlayback)
                }
            }
            Message::MarkdownLink(uri) => {
                if let Some(ms) = loopin_core::notes::parse_timestamp(&uri.to_string()) {
                    self.update(Message::SeekRecording(None, ms))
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
                let mime = media.mime;
                let duration = meeting
                    .recordings
                    .get(self.clip)
                    .map_or(meeting.card.duration_ms, |clip| clip.duration_ms);
                self.video_frame = None;
                self.playback_busy = true;
                let position = self.position;
                Task::perform(
                    loopin_core::playback::Playback::start(
                        db,
                        path.into(),
                        mime,
                        position,
                        duration,
                        self.playback_speed,
                    ),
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
            Message::ToggleVideo => {
                self.show_video = !self.show_video;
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
                if self.hud_window == Some(id) {
                    return self.hide_hud();
                }
                if self.audio_status.is_some() {
                    self.close_after_audio = Some(id);
                    self.dialog = Some(Dialog::CloseRecording);
                    Task::none()
                } else if self.audio_busy || self.operation_busy || self.cloud_busy {
                    self.fail(ErrorKey::Busy.into());
                    Task::none()
                } else {
                    self.request(Operation::Close)
                }
            }
            Message::Event(event, id) => {
                if matches!(event, Event::Window(window::Event::Focused)) {
                    self.focused_window = id;
                }
                self.handle_event(event)
            }
            Message::Tick => self.tick(),
        }
    }

    fn start_audio(&mut self, source: Option<screen::Source>) -> Task<Message> {
        let (Some(db), Some(meeting)) = (self.db(), self.selected.as_ref()) else {
            return Task::none();
        };
        if self.audio_busy || self.audio_status.is_some() || self.playback_busy {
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
        let screen = self.screen.clone();
        self.screen_source = source.clone();
        let preview = Arc::new(Mutex::new(None));
        self.capture_preview = source.as_ref().map(|_| preview.clone());
        self.screen_failed = Arc::new(AtomicBool::new(false));
        let failed = self.screen_failed.clone();
        let mic_gain = if self.mic { self.mic_gain } else { 0. };
        let system_gain = if self.loopback { self.system_gain } else { 0. };
        self.playback = None;
        self.video_frame = None;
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
                let native = if let Some(source) = source {
                    let session = input.session_id.clone();
                    let capture =
                        screen::Screen::start(db.clone(), session.clone(), source, preview, failed)
                            .await?;
                    let native = match wasapi::start_screen_audio(events, db.clone(), input).await {
                        Ok(native) => native,
                        Err(error) => {
                            let _ = capture.stop().await;
                            let _ = screen::discard_video(&db, &session);
                            return Err(error);
                        }
                    };
                    if let Err(error) = capture.pause(false).await {
                        native.stop().await;
                        let _ = capture.stop().await;
                        return Err(error);
                    }
                    *screen.lock().await = Some(capture);
                    native
                } else {
                    wasapi::start(events, db, input).await?
                };
                let _ = native.gain(mic_gain, system_gain);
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
        let screen = self.screen.clone();
        self.audio_busy = true;
        Task::perform(
            async move {
                let native = audio.lock().await.take().ok_or(ErrorKey::NotFound)?;
                let session = native.input.session_id.clone();
                if let Some(capture) = screen.lock().await.take() {
                    native.stop().await;
                    let _ = capture.stop().await;
                    return recording::worker(move || screen::finish(&db, &session)).await;
                }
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
            Event::Keyboard(keyboard::Event::KeyPressed { key, .. })
                if !self.composing
                    && self.dialog.is_some()
                    && key.as_ref() == keyboard::Key::Named(keyboard::key::Named::Escape) =>
            {
                self.update(Message::CloseDialog)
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
        if matches!(self.updater_status, UpdaterStatus::Downloading) {
            self.update_percent = self.update_progress.load(Ordering::Acquire);
            if self.update_percent == updater::INSTALLING {
                self.updater_status = UpdaterStatus::Installing;
                self.update_percent = 100;
            }
        }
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
            if let Some(waveform) = playback.take_waveform() {
                self.waveform = Some(waveform);
            }
            if let Some(frame) = playback.take_frame() {
                self.video_frame = Some(iced::widget::image::Handle::from_rgba(
                    frame.width,
                    frame.height,
                    frame.pixels,
                ));
            }
            let failed = playback.take_error();
            if playback.finished() {
                self.playback = None;
                self.video_frame = None;
                self.position = 0;
            }
            if failed {
                self.fail(ErrorKey::UnsupportedMedia.into());
            }
        }
        if let Some(preview) = &self.capture_preview {
            if let Ok(mut preview) = preview.lock() {
                if let Some(frame) = preview.take() {
                    self.screen_preview = Some(iced::widget::image::Handle::from_rgba(
                        frame.width,
                        frame.height,
                        frame.pixels,
                    ));
                }
            }
        }
        if self.screen_source.is_some()
            && self.audio_status.is_some()
            && !self.audio_busy
            && self.screen_failed.load(Ordering::Acquire)
        {
            self.fail(ErrorKey::CaptureInterrupted.into());
            return self.stop_audio();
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
        let local = self.speech_local;
        self.live_busy = true;
        Task::perform(
            async move {
                let (next_ms, segments) = if local {
                    let db = services.db().clone();
                    let meeting = meeting_id.clone();
                    let session = session_id.clone();
                    recording::worker(move || {
                        speech::transcribe_live(&db, &meeting, &session, cursor, language)
                    })
                    .await?
                } else {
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
                    (result.next_ms, segments)
                };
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
                Ok((session_id, next_ms, saved))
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
