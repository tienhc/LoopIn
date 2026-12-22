use crate::{
    app::{timestamp, App, Dialog, Message, Operation, RecorderMode, SecretText, UpdaterStatus},
    theme,
    visual_notes::NoteMode,
};
use iced::{
    border, color,
    widget::{
        button, checkbox, column, container, markdown, opaque, progress_bar, responsive, row, rule,
        scrollable, slider, space, stack, svg, text, text_editor, text_input, tooltip,
    },
    Center, Color, Element, Fill, Font, Length, Theme,
};
use loopin_core::{google_auth::AuthState, i18n::Key, model::*};

fn label<'a>(value: impl iced::widget::text::IntoFragment<'a>) -> iced::widget::Text<'a> {
    text(value)
        .size(14)
        .shaping(iced::widget::text::Shaping::Advanced)
}

fn muted<'a>(value: impl iced::widget::text::IntoFragment<'a>) -> iced::widget::Text<'a> {
    label(value)
        .size(12)
        .style(|theme| iced::widget::text::Style {
            color: Some(theme::muted(theme)),
        })
}

fn icon<'a>(name: &str) -> svg::Svg<'a> {
    macro_rules! asset {
        ($name:literal) => {
            include_bytes!(concat!(
                env!("CARGO_MANIFEST_DIR"),
                "/assets/icons/",
                $name,
                ".svg"
            ))
            .as_slice()
        };
    }
    let bytes = match name {
        "audio" => asset!("AudioLines"),
        "file" => asset!("FileText"),
        "disk" => asset!("HardDrive"),
        "moon" => asset!("Moon"),
        "sun" => asset!("Sun"),
        "collapse" => asset!("PanelLeftClose"),
        "expand" => asset!("PanelLeftOpen"),
        "plus" => asset!("Plus"),
        "search" => asset!("Search"),
        "settings" => asset!("Settings"),
        "trash" => asset!("Trash2"),
        "close" => asset!("X"),
        "sync" => asset!("CloudUpload"),
        "restore" => asset!("CloudDownload"),
        "login" => asset!("LogIn"),
        "logout" => asset!("LogOut"),
        "folder" => asset!("FolderOpen"),
        "ai" => asset!("Sparkles"),
        "inspector" => asset!("PanelRight"),
        "mic" => asset!("Mic"),
        "screen" => asset!("Monitor"),
        "play" => asset!("Play"),
        "pause" => asset!("Pause"),
        "stop" => asset!("Square"),
        "export" => asset!("Download"),
        "bookmark" => asset!("Bookmark"),
        "left" => asset!("ChevronLeft"),
        "right" => asset!("ChevronRight"),
        "bold" => asset!("Bold"),
        "italic" => asset!("Italic"),
        "list" => asset!("List"),
        "checklist" => asset!("CheckSquare"),
        "clock" => asset!("Clock"),
        _ => asset!("FileText"),
    };
    svg(svg::Handle::from_memory(bytes))
        .width(16)
        .height(16)
        .style(|theme: &Theme, _| svg::Style {
            color: Some(theme.palette().text),
        })
}

fn flat(theme: &Theme, status: button::Status) -> button::Style {
    let background = match status {
        button::Status::Hovered | button::Status::Pressed => {
            Some(theme.extended_palette().background.weak.color.into())
        }
        _ => None,
    };
    button::Style {
        background,
        text_color: theme.palette().text,
        border: border::rounded(5),
        ..Default::default()
    }
}
fn selected(theme: &Theme, status: button::Status) -> button::Style {
    let mut style = flat(theme, status);
    style.background = Some(theme.extended_palette().background.strong.color.into());
    style
}
fn primary(theme: &Theme, status: button::Status) -> button::Style {
    let dark = theme.palette().background.r < 0.5;
    let mut style = flat(theme, status);
    style.background = Some(
        (if dark {
            color!(0xe5e5e4)
        } else {
            color!(0x2f2f2f)
        })
        .into(),
    );
    style.text_color = if dark { color!(0x191919) } else { Color::WHITE };
    if matches!(status, button::Status::Disabled) {
        style.background = Some(theme.extended_palette().background.strong.color.into());
        style.text_color = theme::muted(theme)
    }
    style
}
fn action<'a>(title: &'static str, name: &str, message: Option<Message>) -> Element<'a, Message> {
    button(row![icon(name), label(title)].align_y(Center).spacing(6))
        .style(flat)
        .padding([7, 9])
        .on_press_maybe(message)
        .into()
}
fn icon_button<'a>(
    title: &'static str,
    name: &str,
    message: Option<Message>,
) -> Element<'a, Message> {
    tooltip(
        button(icon(name))
            .style(flat)
            .padding(7)
            .on_press_maybe(message),
        title,
        tooltip::Position::Bottom,
    )
    .into()
}

pub fn window_view(app: &App, id: iced::window::Id) -> Element<'_, Message> {
    if app.hud_window == Some(id) {
        recording_hud(app)
    } else {
        view(app)
    }
}

fn recording_hud(app: &App) -> Element<'_, Message> {
    let paused = app
        .audio_status
        .as_ref()
        .is_some_and(|status| status.session.state == SessionState::Paused);
    let grip = iced::widget::mouse_area(icon("audio")).on_press(Message::DragHud);
    let mut body = column![
        row![
            grip,
            label(timestamp(app.position)).font(Font::MONOSPACE),
            icon_button(
                app.t(if paused {
                    Key::RecorderResume
                } else {
                    Key::RecorderPause
                }),
                if paused { "play" } else { "pause" },
                (!app.audio_busy).then_some(Message::PauseAudio)
            ),
            icon_button(
                app.t(Key::RecorderStop),
                "stop",
                (!app.audio_busy).then_some(Message::StopAudio)
            ),
            icon_button(
                app.t(Key::RecorderMic),
                "mic",
                (!app.audio_busy).then_some(Message::Mic(!app.mic))
            ),
            icon_button(
                app.t(Key::RecorderSystemAudio),
                "audio",
                (!app.audio_busy).then_some(Message::Loopback(!app.loopback))
            ),
            icon_button(
                app.t(Key::RecorderHudNotes),
                "file",
                Some(Message::ToggleHudNotes)
            ),
            icon_button(
                app.t(Key::RecorderHudOpenMain),
                "expand",
                Some(Message::OpenMain)
            ),
            icon_button(
                app.t(Key::RecorderHudHide),
                "close",
                Some(Message::ToggleHud)
            ),
        ]
        .align_y(Center)
        .spacing(3),
        row![
            muted(app.t(if app.screen_source.is_some() {
                Key::RecorderHudScreen
            } else {
                Key::RecorderHudAudio
            })),
            space::horizontal(),
            progress_bar(
                0.0..=1.0,
                app.levels
                    .as_ref()
                    .and_then(|level| level.mic_rms)
                    .unwrap_or(0.0)
            )
            .length(65),
            progress_bar(
                0.0..=1.0,
                app.levels
                    .as_ref()
                    .and_then(|level| level.loopback_rms)
                    .unwrap_or(0.0)
            )
            .length(65)
        ]
        .align_y(Center)
        .spacing(6)
    ]
    .spacing(8);
    if app.hud_expanded {
        body = body.push(
            row![
                icon_button(
                    app.t(Key::NoteEditorInsertTimestamp),
                    "clock",
                    Some(Message::Insert(format!("[{}]", timestamp(app.position))))
                ),
                icon_button(
                    app.t(Key::BookmarksShortcut),
                    "bookmark",
                    Some(Message::Operation(Operation::Bookmark))
                ),
            ]
            .spacing(4),
        );
        body = body.push(
            text_editor(&app.editor)
                .placeholder(app.t(Key::NoteEditorPlaceholder))
                .on_action(Message::Edit)
                .key_binding(move |key| match text_editor::Binding::from_key_press(key) {
                    Some(text_editor::Binding::Paste) if app.composing => None,
                    Some(text_editor::Binding::Paste) => {
                        Some(text_editor::Binding::Custom(Message::PasteNoteContent))
                    }
                    binding => binding,
                })
                .height(Fill)
                .padding(6)
                .size(14),
        );
    }
    container(body)
        .width(Fill)
        .height(Fill)
        .padding(9)
        .style(panel_style)
        .into()
}
fn panel_style(theme: &Theme) -> container::Style {
    container::Style {
        background: Some(theme::surface(theme).into()),
        border: border::color(theme::line(theme)).width(1),
        ..Default::default()
    }
}
fn canvas_style(theme: &Theme) -> container::Style {
    container::Style {
        background: Some(theme.palette().background.into()),
        ..Default::default()
    }
}
fn line_style(theme: &Theme) -> rule::Style {
    rule::Style {
        color: theme::line(theme),
        ..rule::default(theme)
    }
}
fn date(ms: u64) -> String {
    chrono::DateTime::from_timestamp_millis(ms as i64)
        .map(|d| d.format("%Y-%m-%d").to_string())
        .unwrap_or_default()
}
fn sync_key(status: SyncStatus) -> Key {
    match status {
        SyncStatus::LocalOnly => Key::DriveSyncLocalOnly,
        SyncStatus::Syncing => Key::DriveSyncSyncing,
        SyncStatus::Synced => Key::DriveSyncSynced,
        SyncStatus::SyncError => Key::DriveSyncSyncError,
    }
}

pub fn view(app: &App) -> Element<'_, Message> {
    let workspace = workspace(app);
    let base: Element<'_, Message> = if app.sidebar {
        row![sidebar(app), workspace]
            .width(Fill)
            .height(Fill)
            .into()
    } else {
        workspace
    };
    if let Some(dialog) = &app.dialog {
        let content = dialog_view(app, dialog);
        stack![
            base,
            opaque(container(content).center(Fill).style(|_| container::Style {
                background: Some(Color::from_rgba(0.0, 0.0, 0.0, 0.28).into()),
                ..Default::default()
            }))
        ]
        .width(Fill)
        .height(Fill)
        .into()
    } else {
        base
    }
}

fn sidebar(app: &App) -> Element<'_, Message> {
    let brand = row![
        icon("audio"),
        label(app.t(Key::CommonAppName)).font(Font {
            weight: iced::font::Weight::Bold,
            ..Font::DEFAULT
        }),
        space::horizontal(),
        icon_button(
            app.t(Key::SidebarCollapseSidebar),
            "collapse",
            Some(Message::ToggleSidebar)
        )
    ]
    .align_y(Center)
    .spacing(8);
    let search = row![
        icon("search"),
        text_input(app.t(Key::SidebarSearch), &app.query)
            .on_input(Message::Query)
            .size(13)
            .padding(8)
    ]
    .spacing(5)
    .align_y(Center);
    let new = button(
        row![icon("plus"), label(app.t(Key::SidebarNewMeeting))]
            .spacing(8)
            .align_y(Center),
    )
    .width(Fill)
    .padding(9)
    .style(flat)
    .on_press_maybe((app.settings.is_some() && !app.locked()).then_some(Message::New));
    let mut list = column![muted(app.t(Key::SidebarMeetings))]
        .spacing(4)
        .width(Fill);
    for meeting in &app.cards {
        let is_selected = app
            .selected
            .as_ref()
            .is_some_and(|m| m.card.id == meeting.id);
        let title = row![icon("file"), label(meeting.title.clone()).size(13)]
            .spacing(6)
            .align_y(Center);
        let meta = row![
            muted(date(meeting.created_at)),
            muted(timestamp(meeting.duration_ms)),
            text("●").size(8).style(move |_| iced::widget::text::Style {
                color: Some(if meeting.sync_status == SyncStatus::Synced {
                    color!(0x0f7b6c)
                } else {
                    color!(0x999999)
                })
            })
        ]
        .spacing(6)
        .align_y(Center);
        let card = button(column![title, meta].spacing(4).width(Fill))
            .style(if is_selected { selected } else { flat })
            .padding(7)
            .width(Fill)
            .on_press_maybe((!app.locked()).then(|| Message::Select(meeting.id.clone())));
        list = list.push(
            row![
                card,
                icon_button(
                    app.t(Key::SidebarDeleteLabel),
                    "trash",
                    (!app.locked()).then(|| Message::DeleteDialog(meeting.id.clone()))
                )
            ]
            .align_y(Center),
        );
    }
    if app.cards.is_empty() {
        list = list.push(muted(app.t(if app.query.is_empty() {
            Key::SidebarEmpty
        } else {
            Key::SidebarNoResults
        })));
    }
    if app.list_cursor.is_some() || app.search_cursor.is_some() {
        list = list.push(action(app.t(Key::SidebarMore), "plus", Some(Message::More)))
    }
    let auth: Element<'_, Message> = match &app.auth {
        AuthState::SignedIn { email, name, .. } => column![
            label(name.clone().unwrap_or_else(|| email.clone())).size(13),
            muted(email.clone()),
            row![
                icon_button(
                    app.t(Key::DriveSyncRestore),
                    "restore",
                    (!app.cloud_busy).then_some(Message::DrivePull)
                ),
                icon_button(
                    app.t(Key::Phase5SignOut),
                    "logout",
                    (!app.auth_busy).then_some(Message::AuthLogout)
                )
            ]
            .spacing(4)
        ]
        .spacing(3)
        .into(),
        AuthState::SigningIn => column![
            muted(app.t(Key::Phase5SigningIn)),
            action(app.t(Key::CommonCancel), "close", Some(Message::AuthCancel))
        ]
        .into(),
        AuthState::SignedOut { reason } => {
            let mut c = column![];
            if reason.is_some() {
                c = c.push(muted(app.t(Key::Phase5Reauth)))
            }
            c.push(action(
                app.t(Key::Phase5SignIn),
                "login",
                (!app.auth_busy && app.settings.is_some()).then_some(Message::AuthLogin),
            ))
            .into()
        }
    };
    let languages = row![
        language_button(app, UiLanguage::Vi, Key::LanguageButtonsVi),
        language_button(app, UiLanguage::En, Key::LanguageButtonsEn),
        language_button(app, UiLanguage::Ja, Key::LanguageButtonsJa),
        space::horizontal(),
        icon_button(
            app.t(Key::SettingsTitle),
            "settings",
            Some(Message::OpenSettings)
        ),
        icon_button(
            app.t(Key::SettingsTheme),
            if app
                .settings
                .as_ref()
                .is_some_and(|s| s.theme == loopin_core::model::Theme::Dark)
            {
                "sun"
            } else {
                "moon"
            },
            Some(Message::ToggleTheme)
        )
    ]
    .align_y(Center)
    .spacing(2);
    let bottom = column![
        rule::horizontal(1).style(line_style),
        auth,
        languages,
        action(
            app.t(Key::SidebarOffline),
            "disk",
            app.store.is_some().then_some(Message::OpenStorage(None))
        )
    ]
    .spacing(8);
    container(
        column![brand, search, new, scrollable(list).height(Fill), bottom]
            .spacing(12)
            .padding(12)
            .height(Fill),
    )
    .width(248)
    .height(Fill)
    .style(panel_style)
    .into()
}

fn language_button<'a>(app: &App, lang: UiLanguage, key: Key) -> Element<'a, Message> {
    button(label(app.t(key)).size(12))
        .padding([5, 6])
        .style(if app.language() == lang {
            selected
        } else {
            flat
        })
        .on_press(Message::Setting(SettingInput::UiLanguage { value: lang }))
        .into()
}

fn workspace_toolbar(app: &App, compact: bool) -> Element<'_, Message> {
    let toolbar_action = |title, icon, message| {
        if compact {
            icon_button(title, icon, message)
        } else {
            action(title, icon, message)
        }
    };
    let mut top = row![].align_y(Center).spacing(7);
    if !app.sidebar {
        top = top.push(icon_button(
            app.t(Key::SidebarExpandSidebar),
            "expand",
            Some(Message::ToggleSidebar),
        ));
    }
    if let Some(meeting) = &app.selected {
        top = top.push(icon("file")).push(
            label(meeting.card.title.clone())
                .size(13)
                .width(Fill)
                .wrapping(iced::widget::text::Wrapping::None),
        );
        top = top.push(toolbar_action(
            app.t(sync_key(meeting.card.sync_status)),
            "disk",
            Some(Message::OpenStorage(
                meeting.media.as_ref().and_then(|m| m.playback_path.clone()),
            )),
        ));
        let logged = matches!(app.auth, AuthState::SignedIn { .. });
        top = top.push(toolbar_action(
            app.t(if logged {
                Key::DriveSyncSyncNow
            } else {
                Key::Phase5SignIn
            }),
            if logged { "sync" } else { "login" },
            (!app.cloud_busy && !app.locked()).then_some(if logged {
                Message::DriveOpen
            } else {
                Message::AuthLogin
            }),
        ));
        top = top
            .push(toolbar_action(
                app.t(Key::WorkspaceToggleAi),
                "ai",
                Some(Message::ToggleAi),
            ))
            .push(toolbar_action(
                app.t(Key::WorkspaceToggleInspector),
                "inspector",
                Some(Message::ToggleInspector),
            ))
            .push(toolbar_action(
                app.t(Key::ExportTitle),
                "export",
                (!app.locked()).then_some(Message::OpenExport),
            ));
    }
    container(top.width(Fill).height(Fill))
        .padding([8, 14])
        .width(Fill)
        .height(Fill)
        .into()
}

fn workspace(app: &App) -> Element<'_, Message> {
    let mut page = column![
        responsive(move |size| workspace_toolbar(app, size.width < 900.0)).height(48),
        rule::horizontal(1).style(line_style)
    ]
    .width(Fill)
    .height(Fill);
    if let Some(error) = &app.error {
        page = page.push(
            container(label(i18n_error(app, error)).style(|theme| text::Style {
                color: Some(theme.palette().danger),
            }))
            .padding(10),
        );
    }
    if let Some(notice) = &app.notice {
        page = page.push(container(muted(notice.clone())).padding(8));
    }
    for recovery in &app.recovery {
        match recovery {
            loopin_core::recording::RecoveryEntry::Recovered { saved, .. } => {
                page = page.push(
                    container(muted(
                        app.t(Key::RecorderRecovered)
                            .replace("{title}", &saved.meeting.title),
                    ))
                    .padding(8),
                );
            }
            loopin_core::recording::RecoveryEntry::Failed { error, .. } => {
                page = page.push(
                    container(
                        row![
                            column![
                                label(app.t(Key::RecorderRecoveryFailed)),
                                muted(i18n_error(app, error))
                            ],
                            button(label(app.t(Key::RecorderRetryRecovery)))
                                .style(flat)
                                .on_press_maybe(
                                    (!app.locked() && !app.cloud_busy)
                                        .then_some(Message::RecoverRecordings)
                                )
                        ]
                        .spacing(12)
                        .align_y(Center),
                    )
                    .padding(8),
                );
            }
            _ => {}
        }
    }
    if let Some(percent) = app.progress {
        page = page.push(progress_bar(0.0..=100., percent as f32));
    }
    if app.selected.is_some() {
        let mut body = row![scrollable(document(app)).width(Fill).height(Fill)].height(Fill);
        if app.inspector {
            body = body.push(inspector(app))
        }
        page = page.push(body);
    } else {
        let content = if app.store.is_none() {
            column![
                label(if app.error.is_some() {
                    app.t(Key::CommonRetry)
                } else {
                    app.t(Key::CommonLoading)
                }),
                action(
                    app.t(Key::CommonRetry),
                    "file",
                    app.error.is_some().then_some(Message::Retry)
                )
            ]
            .align_x(Center)
            .spacing(12)
        } else {
            column![
                container(icon("file")).padding(14).style(panel_style),
                label(app.t(Key::WorkspaceEmptyTitle)).size(24).font(Font {
                    weight: iced::font::Weight::Bold,
                    ..Font::DEFAULT
                }),
                muted(app.t(Key::WorkspaceEmptyBody)).size(14),
                button(
                    row![icon("plus"), label(app.t(Key::SidebarNewMeeting))]
                        .spacing(7)
                        .align_y(Center)
                )
                .padding([10, 18])
                .style(primary)
                .on_press(Message::New)
            ]
            .align_x(Center)
            .spacing(14)
        };
        page = page.push(container(content).center(Fill));
    }
    container(page)
        .width(Fill)
        .height(Fill)
        .style(canvas_style)
        .into()
}

fn i18n_error(app: &App, error: &IpcError) -> &'static str {
    loopin_core::i18n::error(app.language(), error)
}

struct NoteViewer<'a> {
    app: &'a App,
    tasks: &'a [usize],
    task_cursor: std::cell::Cell<usize>,
}
impl<'a> NoteViewer<'a> {
    fn new(app: &'a App, tasks: &'a [usize]) -> Self {
        Self {
            app,
            tasks,
            task_cursor: std::cell::Cell::new(0),
        }
    }
    fn task(&self, done: bool) -> Element<'a, Message> {
        let index = self.task_cursor.get();
        self.task_cursor.set(index + 1);
        let marker = self
            .tasks
            .get(index)
            .copied()
            .filter(|_| !self.app.composing && !self.app.operation_busy);
        checkbox(done)
            .on_toggle_maybe(
                marker.map(|offset| move |value| Message::ToggleNoteTask(offset, value)),
            )
            .into()
    }
}
impl<'a> markdown::Viewer<'a, Message> for NoteViewer<'a> {
    fn on_link_click(uri: markdown::Uri) -> Message {
        Message::MarkdownLink(uri)
    }

    fn image(
        &self,
        settings: markdown::Settings,
        url: &'a markdown::Uri,
        _title: &'a str,
        alt: &markdown::Text,
    ) -> Element<'a, Message> {
        if let Some(image) = self.app.note_images.get(&url.to_string()) {
            return iced::widget::image(image.clone())
                .width(Fill)
                .height(Length::Shrink)
                .content_fit(iced::ContentFit::Contain)
                .into();
        }
        iced::widget::rich_text(alt.spans(settings.style))
            .on_link_click(Message::MarkdownLink)
            .into()
    }

    fn unordered_list(
        &self,
        settings: markdown::Settings,
        bullets: &'a [markdown::Bullet],
    ) -> Element<'a, Message> {
        column(bullets.iter().map(|bullet| {
            let (marker, items) = match bullet {
                markdown::Bullet::Point { items } => (label("•").into(), items),
                markdown::Bullet::Task { done, items } => (self.task(*done), items),
            };
            row![marker, markdown::view_with(items, settings, self)]
                .spacing(7)
                .into()
        }))
        .spacing(5)
        .padding([0, 8])
        .into()
    }

    fn ordered_list(
        &self,
        settings: markdown::Settings,
        start: u64,
        bullets: &'a [markdown::Bullet],
    ) -> Element<'a, Message> {
        column(bullets.iter().enumerate().map(|(index, bullet)| {
            let (marker, items) = match bullet {
                markdown::Bullet::Point { items } => {
                    (label(format!("{}.", start + index as u64)).into(), items)
                }
                markdown::Bullet::Task { done, items } => (self.task(*done), items),
            };
            row![marker, markdown::view_with(items, settings, self)]
                .spacing(7)
                .into()
        }))
        .spacing(5)
        .padding([0, 8])
        .into()
    }
}

fn visual_editor(app: &App) -> Element<'_, Message> {
    let mut blocks = column![].spacing(8).width(Fill);
    for (index, block) in app.visual_notes.blocks.iter().enumerate() {
        if let Some(active) = app
            .visual_notes
            .active
            .as_ref()
            .filter(|active| active.index == index)
        {
            let editable = text_editor(&active.content)
                .id("note-block-editor")
                .placeholder(app.t(Key::NoteEditorBlockPlaceholder))
                .on_action(Message::EditBlock)
                .key_binding(move |key| match text_editor::Binding::from_key_press(key) {
                    Some(text_editor::Binding::Paste) if app.composing => None,
                    Some(text_editor::Binding::Paste) => {
                        Some(text_editor::Binding::Custom(Message::PasteNoteContent))
                    }
                    binding => binding,
                })
                .height(Length::Fixed(
                    (active.content.line_count() as f32 * 24.0 + 30.0).clamp(86.0, 260.0),
                ))
                .size(15)
                .padding(8);
            let move_up = tooltip(
                button(label("↑")).style(flat).on_press_maybe(
                    (index > 0 && !app.composing).then_some(Message::MoveBlock(index, true)),
                ),
                app.t(Key::NoteEditorMoveUp),
                tooltip::Position::Bottom,
            );
            let move_down = tooltip(
                button(label("↓")).style(flat).on_press_maybe(
                    (index + 1 < app.visual_notes.blocks.len() && !app.composing)
                        .then_some(Message::MoveBlock(index, false)),
                ),
                app.t(Key::NoteEditorMoveDown),
                tooltip::Position::Bottom,
            );
            blocks = blocks.push(
                container(
                    column![
                        editable,
                        row![
                            move_up,
                            move_down,
                            icon_button(
                                app.t(Key::NoteEditorDeleteBlock),
                                "trash",
                                (!app.composing).then_some(Message::RemoveBlock(index))
                            ),
                            space::horizontal(),
                            action(
                                app.t(Key::CommonSave),
                                "file",
                                (!app.composing).then_some(Message::FinishBlock)
                            )
                        ]
                        .align_y(Center)
                        .spacing(3)
                    ]
                    .spacing(4),
                )
                .padding(6)
                .width(Fill)
                .style(panel_style),
            );
        } else {
            blocks = blocks.push(
                row![
                    container(icon_button(
                        app.t(Key::NoteEditorEditBlock),
                        "file",
                        (!app.composing && !app.operation_busy)
                            .then_some(Message::BeginBlock(index))
                    ))
                    .id(format!("note-block-{index}")),
                    container(markdown::view_with(
                        &block.preview,
                        markdown::Settings::from(app.theme()),
                        &NoteViewer::new(app, &block.tasks)
                    ))
                    .width(Fill)
                    .padding([4, 0]),
                ]
                .spacing(5)
                .align_y(iced::Alignment::Start),
            );
        }
    }
    blocks = blocks.push(action(
        app.t(Key::NoteEditorAddBlock),
        "plus",
        (!app.composing && !app.operation_busy).then_some(Message::AddBlock),
    ));
    container(blocks).width(Fill).padding(8).into()
}

#[derive(Debug, Clone, PartialEq, Eq)]
struct NoteFormat {
    title: &'static str,
    prefix: &'static str,
    suffix: &'static str,
}
impl std::fmt::Display for NoteFormat {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str(self.title)
    }
}

fn document(app: &App) -> Element<'_, Message> {
    let meeting = app.selected.as_ref().unwrap();
    let title = text_input(app.t(Key::NoteEditorTitle), &app.title)
        .size(30)
        .padding([5, 8])
        .on_input(Message::DraftTitle)
        .style(|theme, status| {
            let mut s = text_input::default(theme, status);
            s.background = theme.palette().background.into();
            s.border = border::rounded(4);
            s
        });
    let properties = column![
        row![
            muted(app.t(Key::WorkspaceCreated)),
            label(date(meeting.card.created_at))
        ]
        .spacing(24),
        row![
            muted(app.t(Key::WorkspaceDuration)),
            label(timestamp(meeting.card.duration_ms))
        ]
        .spacing(24),
        row![
            muted(app.t(Key::WorkspaceStatus)),
            label(app.t(sync_key(meeting.card.sync_status)))
        ]
        .spacing(24),
        text_input(app.t(Key::NoteEditorTagsHint), &app.tags)
            .on_input(Message::DraftTags)
            .size(13)
            .padding(6)
    ]
    .spacing(5);
    let mut doc = column![
        title,
        properties,
        rule::horizontal(1).style(line_style),
        recorder(app)
    ]
    .spacing(12)
    .width(Fill)
    .max_width(850);
    if !meeting.recordings.is_empty() || meeting.media.is_some() {
        doc = doc.push(player(app));
    }
    let mut modes = row![].spacing(4).align_y(Center);
    for (mode, key) in [
        (NoteMode::Visual, Key::NoteEditorVisual),
        (NoteMode::Markdown, Key::NoteEditorEdit),
        (NoteMode::Preview, Key::NoteEditorPreview),
    ] {
        modes = modes.push(
            button(label(app.t(key)))
                .style(if app.note_mode == mode {
                    selected
                } else {
                    flat
                })
                .on_press_maybe(
                    (!app.composing && !app.operation_busy)
                        .then_some(Message::ChangeNoteMode(mode)),
                ),
        );
    }
    modes = modes.push(space::horizontal()).push(action(
        app.t(Key::CommonSave),
        "file",
        Some(Message::SaveDraft),
    ));
    let formats = [
        (Key::NoteEditorHeading1, "# ", ""),
        (Key::NoteEditorHeading2, "## ", ""),
        (Key::NoteEditorHeading3, "### ", ""),
        (Key::NoteEditorNumberedList, "\n1. ", ""),
        (Key::NoteEditorQuote, "\n> ", ""),
        (Key::NoteEditorStrikethrough, "~~", "~~"),
        (Key::NoteEditorInlineCode, "`", "`"),
        (Key::NoteEditorCodeBlock, "\n```\n", "\n```\n"),
        (
            Key::NoteEditorTable,
            "\n|  |  |\n| --- | --- |\n|  |  |\n",
            "",
        ),
        (Key::NoteEditorDivider, "\n---\n", ""),
    ]
    .map(|(key, prefix, suffix)| NoteFormat {
        title: app.t(key),
        prefix,
        suffix,
    });
    let toolbar = row![
        iced::widget::pick_list(formats, None::<NoteFormat>, |format| Message::Format(
            format.prefix.into(),
            format.suffix.into()
        ))
        .placeholder(app.t(Key::NoteEditorParagraph))
        .padding(6)
        .text_size(13),
        icon_button(
            app.t(Key::NoteEditorBold),
            "bold",
            Some(Message::Format("**".into(), "**".into()))
        ),
        icon_button(
            app.t(Key::NoteEditorItalic),
            "italic",
            Some(Message::Format("*".into(), "*".into()))
        ),
        icon_button(
            app.t(Key::NoteEditorBulletList),
            "list",
            Some(Message::Insert("\n- ".into()))
        ),
        icon_button(
            app.t(Key::NoteEditorChecklist),
            "checklist",
            Some(Message::Insert("\n- [ ] ".into()))
        ),
        icon_button(
            app.t(Key::NoteEditorInsertImage),
            "folder",
            (!app.operation_busy && !app.composing).then_some(Message::PickNoteImage),
        ),
        icon_button(
            app.t(Key::NoteEditorInsertTimestamp),
            "clock",
            Some(Message::Insert(format!("[{}]", timestamp(app.position))))
        ),
    ]
    .align_y(Center)
    .spacing(3);
    let templates = row![
        action(
            app.t(Key::TemplatesDailyStandup),
            "file",
            Some(Message::Template(Key::TemplateContentDailyStandup))
        ),
        action(
            app.t(Key::TemplatesClientMeeting),
            "file",
            Some(Message::Template(Key::TemplateContentClientMeeting))
        ),
        action(
            app.t(Key::TemplatesOneOnOne),
            "file",
            Some(Message::Template(Key::TemplateContentOneOnOne))
        ),
        action(
            app.t(Key::TemplatesProjectReview),
            "file",
            Some(Message::Template(Key::TemplateContentProjectReview))
        )
    ]
    .spacing(2)
    .wrap()
    .vertical_spacing(4);
    let editor: Element<'_, Message> = if app.note_mode == NoteMode::Visual {
        visual_editor(app)
    } else if app.note_mode == NoteMode::Preview {
        container(markdown::view_with(
            &app.preview,
            markdown::Settings::from(app.theme()),
            &NoteViewer::new(app, &[]),
        ))
        .padding(10)
        .width(Fill)
        .into()
    } else {
        text_editor(&app.editor)
            .placeholder(app.t(Key::NoteEditorPlaceholder))
            .on_action(Message::Edit)
            .key_binding(move |key| match text_editor::Binding::from_key_press(key) {
                Some(text_editor::Binding::Paste) if app.composing => None,
                Some(text_editor::Binding::Paste) => {
                    Some(text_editor::Binding::Custom(Message::PasteNoteContent))
                }
                binding => binding,
            })
            .height(350)
            .size(15)
            .padding(12)
            .into()
    };
    doc = doc.push(column![modes, toolbar, templates, editor].spacing(8));
    if app.note_mode == NoteMode::Markdown && !app.note_images.is_empty() {
        let images = app
            .note_image_refs
            .iter()
            .filter_map(|uri| app.note_images.get(uri))
            .map(|image| {
                iced::widget::image(image.clone())
                    .width(100)
                    .height(80)
                    .content_fit(iced::ContentFit::Contain)
                    .into()
            })
            .collect::<Vec<Element<'_, Message>>>();
        doc = doc.push(
            column![
                muted(app.t(Key::NoteEditorAttachedImages)),
                scrollable(row(images).spacing(8)).direction(scrollable::Direction::Horizontal(
                    scrollable::Scrollbar::new()
                ))
            ]
            .spacing(6),
        );
    }
    if app.ai_open {
        doc = doc.push(ai_panel(app));
    }
    container(doc).center_x(Fill).padding([20, 40]).into()
}

fn recorder(app: &App) -> Element<'_, Message> {
    let enabled = !app.audio_busy && !app.playback_busy && app.audio_status.is_none();
    let buttons = if let Some(status) = &app.audio_status {
        row![
            label(timestamp(
                app.levels
                    .as_ref()
                    .map_or(status.session.active_ms, |l| l.active_ms)
            ))
            .font(Font::MONOSPACE),
            action(
                app.t(if status.session.state == SessionState::Paused {
                    Key::RecorderResume
                } else {
                    Key::RecorderPause
                }),
                if status.session.state == SessionState::Paused {
                    "play"
                } else {
                    "pause"
                },
                (!app.audio_busy).then_some(Message::PauseAudio)
            ),
            action(
                app.t(Key::RecorderStop),
                "stop",
                (!app.audio_busy).then_some(Message::StopAudio)
            ),
            icon_button(
                app.t(if app.hud_window.is_some() {
                    Key::RecorderHudHide
                } else {
                    Key::RecorderHudShow
                }),
                "inspector",
                Some(Message::ToggleHud)
            )
        ]
        .spacing(8)
        .align_y(Center)
    } else {
        let mut modes = row![].spacing(3).align_y(Center);
        for (mode, key, symbol) in [
            (RecorderMode::Screen, Key::RecorderScreen, "screen"),
            (RecorderMode::Audio, Key::RecorderAudio, "mic"),
            (RecorderMode::Import, Key::RecorderImportAudio, "folder"),
        ] {
            modes = modes.push(
                button(
                    row![icon(symbol), label(app.t(key)).size(12)]
                        .spacing(4)
                        .align_y(Center),
                )
                .style(if app.recorder_mode == mode {
                    selected
                } else {
                    flat
                })
                .padding([6, 6])
                .on_press_maybe(enabled.then_some(Message::ChooseRecorderMode(mode))),
            );
        }
        let (key, start) = match app.recorder_mode {
            RecorderMode::Screen => (Key::RecorderStart, Message::SelectScreen),
            RecorderMode::Audio => (Key::RecorderStart, Message::StartAudio),
            RecorderMode::Import => (
                Key::RecorderImportAudio,
                Message::Operation(Operation::Import),
            ),
        };
        modes.push(
            button(
                label(app.t(if app.audio_busy {
                    Key::RecorderStarting
                } else {
                    key
                }))
                .size(13),
            )
            .style(primary)
            .padding([7, 10])
            .on_press_maybe(enabled.then_some(start)),
        )
    };
    let mic = app.levels.as_ref().and_then(|l| l.mic_rms).unwrap_or(0.);
    let system = app
        .levels
        .as_ref()
        .and_then(|l| l.loopback_rms)
        .unwrap_or(0.);
    let levels = row![
        column![
            checkbox(app.mic)
                .label(app.t(Key::RecorderMic))
                .on_toggle(Message::Mic)
                .size(14),
            row![
                slider(0.0..=1., app.mic_gain, Message::MicGain).step(0.01_f32),
                progress_bar(0.0..=1., mic).length(46).girth(5)
            ]
            .align_y(Center)
            .spacing(8)
        ]
        .width(Fill)
        .spacing(4),
        column![
            checkbox(app.loopback)
                .label(app.t(Key::RecorderSystemAudio))
                .on_toggle(Message::Loopback)
                .size(14),
            row![
                slider(0.0..=1., app.system_gain, Message::SystemGain).step(0.01_f32),
                progress_bar(0.0..=1., system).length(46).girth(5)
            ]
            .align_y(Center)
            .spacing(8)
        ]
        .width(Fill)
        .spacing(4)
    ]
    .spacing(18);
    let speech_modes = row![
        button(label(app.t(Key::SpeechOffline)))
            .style(if app.speech_local { selected } else { flat })
            .on_press_maybe((!app.live_busy).then_some(Message::ChooseSpeech(true))),
        button(label(app.t(Key::SpeechCloud)))
            .style(if app.speech_local { flat } else { selected })
            .on_press_maybe((!app.live_busy).then_some(Message::ChooseSpeech(false))),
    ]
    .spacing(5)
    .wrap();
    let speech_ready = !app.speech_local || (app.speech_helper && app.speech_model);
    let mut live_controls = row![
        tooltip(
            checkbox(app.live_enabled)
                .label(app.t(Key::TranscriptLive))
                .on_toggle_maybe(speech_ready.then_some(Message::ToggleLive))
                .size(14),
            app.t(if app.speech_local {
                Key::SpeechOfflineDescription
            } else {
                Key::TranscriptConsent
            }),
            tooltip::Position::Bottom
        ),
        icon_button(
            app.t(Key::RecorderAudioOptions),
            "settings",
            Some(Message::ToggleRecorderOptions)
        )
    ]
    .spacing(4)
    .align_y(Center);
    if app.speech_local && app.speech_helper && !app.speech_model {
        live_controls = live_controls.push(action(
            app.t(if app.speech_downloading {
                Key::SpeechDownloading
            } else {
                Key::SpeechDownloadModel
            }),
            "export",
            (!app.speech_downloading && !app.locked()).then_some(Message::DownloadSpeechModel),
        ));
    }
    let mut live = column![
        speech_modes,
        muted(app.t(if app.speech_local {
            Key::SpeechOfflineDescription
        } else {
            Key::TranscriptConsent
        }))
    ]
    .spacing(4);
    if app.speech_local {
        if !app.speech_helper {
            live = live.push(muted(app.t(Key::SpeechHelperMissing)));
        }
    }
    let mut body = column![buttons.wrap().vertical_spacing(5)].spacing(8);
    if app.recorder_mode != RecorderMode::Import {
        body = body.push(levels).push(live_controls.wrap());
        if app.recorder_options {
            body = body.push(live);
        }
    }
    if let Some(source) = &app.screen_source {
        body = body.push(
            row![
                label(&source.title),
                button(label(app.t(Key::RecorderSwitchWindow)))
                    .style(flat)
                    .on_press_maybe((!app.audio_busy).then_some(Message::SelectScreen)),
                button(label(app.t(if app.show_screen_preview {
                    Key::MediaPlayerHideVideo
                } else {
                    Key::MediaPlayerShowVideo
                })))
                .style(flat)
                .on_press(Message::ToggleScreenPreview)
            ]
            .spacing(8)
            .align_y(Center)
            .wrap(),
        );
        if app.show_screen_preview {
            if let Some(frame) = &app.screen_preview {
                body = body.push(
                    iced::widget::image(frame.clone())
                        .width(Fill)
                        .height(Length::Fixed(180.0))
                        .content_fit(iced::ContentFit::Contain),
                );
            }
        }
    }
    container(body.padding(9))
        .width(Fill)
        .style(|theme| container::Style {
            border: border::color(theme::line(theme)).width(1).rounded(8),
            ..Default::default()
        })
        .into()
}

fn player(app: &App) -> Element<'_, Message> {
    let meeting = app.selected.as_ref().unwrap();
    let mut clips = row![].spacing(4);
    for (index, _) in meeting.recordings.iter().enumerate() {
        clips = clips.push(
            button(label(format!("{}", index + 1)))
                .style(if index == app.clip { selected } else { flat })
                .on_press(Message::ChooseClip(index)),
        )
    }
    let media = meeting
        .recordings
        .get(app.clip)
        .map(|c| &c.media)
        .or(meeting.media.as_ref());
    let duration = meeting
        .recordings
        .get(app.clip)
        .map_or(meeting.card.duration_ms, |c| c.duration_ms);
    let path = media.and_then(|m| m.playback_path.clone());
    let controls = row![
        action(
            app.t(if app.playback.as_ref().is_some_and(|p| p.playing()) {
                Key::MediaPlayerPause
            } else {
                Key::MediaPlayerPlay
            }),
            if app.playback.as_ref().is_some_and(|p| p.playing()) {
                "pause"
            } else {
                "play"
            },
            (path.is_some() && !app.playback_busy && !app.audio_busy && app.audio_status.is_none())
                .then_some(Message::TogglePlayback)
        ),
        icon_button(
            app.t(Key::MediaPlayerBack),
            "left",
            Some(Message::Seek(app.position.saturating_sub(10_000)))
        ),
        label(timestamp(app.position)).font(Font::MONOSPACE),
        slider(
            0.0..=duration.max(1) as f64,
            app.position.min(duration) as f64,
            |value| Message::Seek(value as u64)
        ),
        label(timestamp(duration)).font(Font::MONOSPACE),
        icon_button(
            app.t(Key::MediaPlayerForward),
            "right",
            Some(Message::Seek(
                app.position.saturating_add(10_000).min(duration)
            ))
        ),
        icon_button(
            app.t(Key::MediaPlayerRevealRecording),
            "folder",
            Some(Message::OpenStorage(path))
        )
    ]
    .spacing(8)
    .align_y(Center);
    let mut content = column![clips].spacing(8);
    if media.is_some_and(|m| {
        matches!(
            m.mime,
            MediaMime::VideoWebm | MediaMime::VideoMp4 | MediaMime::VideoQuicktime
        )
    }) {
        content = content.push(
            button(label(app.t(if app.show_video {
                Key::MediaPlayerHideVideo
            } else {
                Key::MediaPlayerShowVideo
            })))
            .style(flat)
            .on_press(Message::ToggleVideo),
        );
        if app.show_video {
            if let Some(frame) = &app.video_frame {
                content = content.push(
                    iced::widget::image(frame.clone())
                        .width(Fill)
                        .height(Length::Fixed(240.0))
                        .content_fit(iced::ContentFit::Contain),
                );
            }
        }
    }
    if let Some(peaks) = &app.waveform {
        let mut waveform = row![].width(Fill).align_y(Center).spacing(1);
        let count = peaks.len().max(1) as u64;
        for (index, peak) in peaks.iter().enumerate() {
            let ms = duration.saturating_mul(index as u64) / count;
            let played = ms <= app.position;
            let bar = container(space::vertical())
                .width(Fill)
                .height(Length::Fixed(2.0 + 30.0 * peak))
                .style(move |theme: &Theme| container::Style {
                    background: Some(
                        if played {
                            theme.palette().primary
                        } else {
                            theme::muted(theme)
                        }
                        .into(),
                    ),
                    border: border::rounded(2),
                    ..Default::default()
                });
            waveform = waveform.push(
                button(container(bar).center_y(Length::Fixed(34.0)))
                    .width(Fill)
                    .padding(0)
                    .style(flat)
                    .on_press(Message::Seek(ms)),
            );
        }
        content = content.push(waveform);
    }
    content = content.push(controls);
    let mut speeds = row![].spacing(5);
    for speed in [1.0_f32, 1.25, 1.5, 2.0] {
        speeds = speeds.push(
            button(label(format!("{speed}x")).size(12))
                .style(if app.playback_speed == speed {
                    selected
                } else {
                    flat
                })
                .on_press(Message::PlaybackSpeed(speed)),
        );
    }
    content = content.push(speeds);
    if let Some(clip) = meeting.recordings.get(app.clip) {
        content = content.push(action(
            app.t(Key::MediaPlayerDeleteRecording),
            "trash",
            (!app.locked())
                .then(|| Message::Operation(Operation::DeleteRecording(clip.id.clone()))),
        ));
    }
    container(content.padding(12))
        .width(Fill)
        .style(panel_style)
        .into()
}

fn inspector(app: &App) -> Element<'_, Message> {
    let meeting = app.selected.as_ref().unwrap();
    let mut entries = column![
        label(app.t(Key::TranscriptTitle)).size(17),
        action(
            app.t(Key::Phase5Transcribe),
            "ai",
            (!app.cloud_busy && !app.locked() && !meeting.recordings.is_empty())
                .then_some(Message::Operation(Operation::Transcribe(false)))
        )
    ]
    .spacing(9);
    if meeting.transcript_segments.is_empty() {
        entries = entries.push(muted(app.t(Key::TranscriptEmpty)));
    }
    for segment in &meeting.transcript_segments {
        entries = entries
            .push(
                button(label(timestamp(segment.start_ms)).size(12))
                    .style(flat)
                    .on_press(Message::SeekRecording(
                        segment.recording_id.clone(),
                        segment.start_ms,
                    )),
            )
            .push(label(segment.text.clone()));
        if let Some(translated) = &segment.translated_text {
            entries = entries.push(muted(translated.clone()));
        }
    }
    entries = entries
        .push(rule::horizontal(1).style(line_style))
        .push(label(app.t(Key::BookmarksTitle)).size(17));
    entries = entries.push(
        row![
            text_input(app.t(Key::BookmarksLabel), &app.bookmark_label)
                .on_input(Message::BookmarkLabel)
                .padding(6)
                .size(13),
            icon_button(
                app.t(Key::BookmarksAdd),
                "plus",
                Some(Message::Operation(Operation::Bookmark))
            )
        ]
        .spacing(3)
        .align_y(Center),
    );
    if meeting.bookmarks.is_empty() {
        entries = entries.push(muted(app.t(Key::BookmarksEmpty)));
    }
    for b in &meeting.bookmarks {
        entries = entries.push(
            row![
                button(label(timestamp(b.timestamp_ms)))
                    .style(flat)
                    .on_press(Message::SeekRecording(
                        b.recording_id.clone(),
                        b.timestamp_ms
                    )),
                label(b.label.clone().unwrap_or_default()),
                space::horizontal(),
                icon_button(
                    app.t(Key::CommonDelete),
                    "trash",
                    Some(Message::Operation(Operation::DeleteBookmark(b.id.clone())))
                )
            ]
            .align_y(Center)
            .spacing(4),
        );
    }
    container(scrollable(entries).height(Fill).width(Fill))
        .width(318)
        .height(Fill)
        .padding(14)
        .style(panel_style)
        .into()
}

fn ai_panel(app: &App) -> Element<'_, Message> {
    let meeting = app.selected.as_ref().unwrap();
    let mut content = column![row![
        label(app.t(Key::AiSummaryTitle)).size(18),
        space::horizontal(),
        action(
            app.t(Key::AiSummaryGenerate),
            "ai",
            (!app.cloud_busy && !app.locked()).then_some(Message::Operation(Operation::Summary))
        )
    ]
    .align_y(Center)]
    .spacing(11);
    if let Some(summary) = &meeting.ai_summary {
        content = content
            .push(label(app.t(Key::AiSummaryExecutiveSummary)).size(15))
            .push(label(summary.executive_summary.clone()))
            .push(label(app.t(Key::AiSummaryKeyDecisions)).size(15));
        for decision in &summary.key_decisions {
            content = content.push(label(decision.clone()))
        }
    }
    content = content.push(label(app.t(Key::AiSummaryActionItems)).size(15));
    for item in &meeting.action_items {
        content = content.push(
            row![
                checkbox(item.completed).label(&item.text).on_toggle({
                    let item = item.clone();
                    move |_| Message::Operation(Operation::ToggleAction(item.clone()))
                }),
                space::horizontal(),
                icon_button(
                    app.t(Key::CommonDelete),
                    "trash",
                    Some(Message::Operation(Operation::DeleteAction(item.id.clone())))
                )
            ]
            .align_y(Center)
            .spacing(4),
        )
    }
    content = content.push(
        row![
            text_input(app.t(Key::Phase5ActionText), &app.action_text)
                .on_input(Message::ActionText)
                .padding(8),
            action(
                app.t(Key::Phase5AddAction),
                "plus",
                (!app.action_text.trim().is_empty())
                    .then(|| Message::Operation(Operation::AddAction(app.action_text.clone())))
            )
        ]
        .spacing(5)
        .align_y(Center),
    );
    container(content.padding(14))
        .style(panel_style)
        .width(Fill)
        .into()
}

fn dialog_view<'a>(app: &'a App, dialog: &Dialog) -> Element<'a, Message> {
    let title = match dialog {
        Dialog::Create => Key::SidebarNewMeeting,
        Dialog::Delete(_) => Key::SidebarDeleteTitle,
        Dialog::Settings => Key::SettingsTitle,
        Dialog::Drive => Key::DriveSyncChooseFolder,
        Dialog::Export => Key::ExportTitle,
        Dialog::CloseRecording => Key::RecorderCloseCapture,
        Dialog::ScreenSource => Key::RecorderScreen,
    };
    let mut content = column![row![
        label(app.t(title)).size(20),
        space::horizontal(),
        icon_button(
            app.t(Key::CommonDismiss),
            "close",
            Some(Message::CloseDialog)
        )
    ]
    .align_y(Center)]
    .spacing(16);
    match dialog {
        Dialog::Create => {
            content = content
                .push(
                    text_input(app.t(Key::SidebarUntitled), &app.dialog_text)
                        .on_input(Message::DialogText)
                        .padding(10),
                )
                .push(
                    row![
                        space::horizontal(),
                        action(
                            app.t(Key::CommonCancel),
                            "close",
                            Some(Message::CloseDialog)
                        ),
                        button(label(app.t(Key::CommonSave)))
                            .style(primary)
                            .padding([9, 16])
                            .on_press(Message::ConfirmDialog)
                    ]
                    .spacing(8),
                )
        }
        Dialog::Delete(_) => {
            content = content.push(label(app.t(Key::SidebarDeleteBody))).push(
                row![
                    space::horizontal(),
                    action(
                        app.t(Key::CommonCancel),
                        "close",
                        Some(Message::CloseDialog)
                    ),
                    button(label(app.t(Key::CommonDelete)))
                        .style(button::danger)
                        .padding([9, 16])
                        .on_press(Message::ConfirmDialog)
                ]
                .spacing(8),
            )
        }
        Dialog::ScreenSource => {
            let mut sources = column![].spacing(6);
            if app.screen_sources.is_empty() {
                sources = sources.push(muted(app.t(Key::CommonLoading)));
            }
            for source in &app.screen_sources {
                let kind = match source.kind {
                    loopin_core::recording::screen::SourceKind::Display => {
                        Key::RecorderSurfaceMonitor
                    }
                    loopin_core::recording::screen::SourceKind::Window => {
                        Key::RecorderSurfaceWindow
                    }
                };
                sources = sources.push(
                    button(column![muted(app.t(kind)), label(&source.title)].spacing(4))
                        .width(Fill)
                        .style(flat)
                        .on_press(Message::StartScreen(source.clone())),
                );
            }
            content = content.push(scrollable(sources).height(Length::Fixed(320.0)));
        }
        Dialog::CloseRecording => {
            content = content.push(row![
                space::horizontal(),
                action(
                    app.t(Key::CommonCancel),
                    "close",
                    Some(Message::CloseDialog)
                ),
                action(
                    app.t(Key::RecorderStop),
                    "stop",
                    Some(Message::ConfirmDialog)
                )
            ])
        }
        Dialog::Settings => {
            content = content.push(settings(app));
        }
        Dialog::Export => {
            for (format, key) in [
                (ExportFormat::Md, Key::ExportMd),
                (ExportFormat::Txt, Key::ExportTxt),
                (ExportFormat::Pdf, Key::ExportPdf),
            ] {
                content = content.push(action(
                    app.t(key),
                    "export",
                    Some(Message::Operation(Operation::Export(format))),
                ));
            }
        }
        Dialog::Drive => {
            if let Some(folders) = &app.drive_folders {
                content = content.push(
                    row![
                        action(
                            app.t(Key::DriveSyncMyDrive),
                            "left",
                            Some(Message::DriveBrowse(None))
                        ),
                        label(folders.parent.name.clone())
                    ]
                    .spacing(8)
                    .align_y(Center),
                );
                let mut children = column![].spacing(4);
                for folder in &folders.folders {
                    children = children.push(
                        button(
                            row![
                                icon("folder"),
                                label(folder.name.clone()),
                                space::horizontal(),
                                icon("right")
                            ]
                            .spacing(8)
                            .align_y(Center),
                        )
                        .width(Fill)
                        .padding(8)
                        .style(flat)
                        .on_press(Message::DriveBrowse(Some(folder.id.clone()))),
                    );
                }
                content = content
                    .push(scrollable(children).height(230))
                    .push(
                        row![
                            text_input(
                                app.t(Key::DriveSyncFolderNamePlaceholder),
                                &app.dialog_text
                            )
                            .on_input(Message::DialogText)
                            .padding(8),
                            action(
                                app.t(Key::DriveSyncCreateFolder),
                                "plus",
                                (!app.cloud_busy && !app.dialog_text.trim().is_empty())
                                    .then_some(Message::DriveCreate)
                            )
                        ]
                        .spacing(6),
                    )
                    .push(
                        checkbox(app.drive_default)
                            .label(app.t(Key::DriveSyncSaveAsDefault))
                            .on_toggle(|_| Message::DriveDefault),
                    )
                    .push(
                        row![
                            action(
                                app.t(Key::DriveSyncSaveFolder),
                                "folder",
                                (!app.cloud_busy)
                                    .then(|| Message::DriveSaveFolder(folders.parent.clone()))
                            ),
                            button(label(app.t(Key::DriveSyncSyncHere)))
                                .padding([9, 16])
                                .style(primary)
                                .on_press_maybe(
                                    (!app.cloud_busy)
                                        .then(|| Message::DriveChoose(folders.parent.clone()))
                                )
                        ]
                        .spacing(8),
                    )
            } else {
                content = content.push(label(app.t(Key::CommonLoading)))
            }
        }
    }
    container(content.padding(24))
        .width(if matches!(dialog, Dialog::Settings) {
            Length::Fixed(620.)
        } else {
            Length::Fixed(480.)
        })
        .style(|theme| container::Style {
            background: Some(theme.palette().background.into()),
            border: border::color(theme::line(theme)).width(1).rounded(10),
            ..Default::default()
        })
        .into()
}

fn settings(app: &App) -> Element<'_, Message> {
    let Some(s) = &app.settings else {
        return label(app.t(Key::CommonLoading)).into();
    };
    let mut content = column![
        updater_panel(app),
        rule::horizontal(1).style(line_style),
        label(app.t(Key::SettingsUiLanguage)),
        row![
            language_button(app, UiLanguage::Vi, Key::LanguageNamesVi),
            language_button(app, UiLanguage::En, Key::LanguageNamesEn),
            language_button(app, UiLanguage::Ja, Key::LanguageNamesJa)
        ]
        .spacing(8),
        label(app.t(Key::SettingsTheme)),
        row![
            button(label(app.t(Key::SettingsLight)))
                .style(if s.theme == loopin_core::model::Theme::Light {
                    selected
                } else {
                    flat
                })
                .on_press(Message::Setting(SettingInput::Theme {
                    value: loopin_core::model::Theme::Light
                })),
            button(label(app.t(Key::SettingsDark)))
                .style(if s.theme == loopin_core::model::Theme::Dark {
                    selected
                } else {
                    flat
                })
                .on_press(Message::Setting(SettingInput::Theme {
                    value: loopin_core::model::Theme::Dark
                }))
        ]
        .spacing(8),
        rule::horizontal(1).style(line_style),
        label(app.t(Key::SettingsSpokenLanguage))
    ]
    .spacing(12);
    let mut spoken = row![].spacing(7);
    for (value, key) in [
        (SpokenLanguage::ViVn, Key::SpokenLanguageNamesViVN),
        (SpokenLanguage::EnUs, Key::SpokenLanguageNamesEnUS),
        (SpokenLanguage::JaJp, Key::SpokenLanguageNamesJaJP),
    ] {
        spoken = spoken.push(
            button(label(app.t(key)))
                .style(if value == s.spoken_language {
                    selected
                } else {
                    flat
                })
                .on_press(Message::Setting(SettingInput::SpokenLanguage { value })),
        );
    }
    content = content
        .push(spoken)
        .push(label(app.t(Key::SettingsWhisperLanguage)));
    let mut whisper = row![].spacing(5);
    for (value, key) in [
        (WhisperLanguage::Auto, Key::SettingsAuto),
        (WhisperLanguage::Vi, Key::LanguageNamesVi),
        (WhisperLanguage::En, Key::LanguageNamesEn),
        (WhisperLanguage::Ja, Key::LanguageNamesJa),
    ] {
        whisper = whisper.push(
            button(label(app.t(key)))
                .style(if s.whisper_language == value {
                    selected
                } else {
                    flat
                })
                .on_press(Message::Setting(SettingInput::WhisperLanguage { value })),
        );
    }
    content = content
        .push(whisper)
        .push(label(app.t(Key::SettingsSummaryLanguage)));
    let mut summary = row![].spacing(5);
    for (value, key) in [
        (SummaryLanguage::MatchUi, Key::SettingsMatchUi),
        (SummaryLanguage::Vi, Key::LanguageNamesVi),
        (SummaryLanguage::En, Key::LanguageNamesEn),
        (SummaryLanguage::Ja, Key::LanguageNamesJa),
    ] {
        summary = summary.push(
            button(label(app.t(key)))
                .style(if s.summary_language == value {
                    selected
                } else {
                    flat
                })
                .on_press(Message::Setting(SettingInput::SummaryLanguage { value })),
        );
    }
    content = content
        .push(summary)
        .push(label(app.t(Key::SettingsAiProvider)));
    let mut providers = row![].spacing(5);
    for (value, key) in [
        (AiProvider::Gemini, Key::Phase5Gemini),
        (AiProvider::Groq, Key::Phase5Groq),
        (AiProvider::Openai, Key::Phase5Openai),
        (AiProvider::Custom, Key::Phase5Custom),
    ] {
        providers = providers.push(
            button(label(app.t(key)))
                .style(if s.ai_provider == value {
                    selected
                } else {
                    flat
                })
                .on_press(Message::Setting(SettingInput::AiProvider { value })),
        );
    }
    content = content
        .push(providers)
        .push(label(app.t(Key::SettingsWhisperProvider)));
    let mut providers = row![].spacing(5);
    for (value, key) in [
        (WhisperProvider::Gemini, Key::Phase5Gemini),
        (WhisperProvider::Groq, Key::Phase5Groq),
        (WhisperProvider::Openai, Key::Phase5Openai),
    ] {
        providers = providers.push(
            button(label(app.t(key)))
                .style(if s.whisper_provider == value {
                    selected
                } else {
                    flat
                })
                .on_press(Message::Setting(SettingInput::WhisperProvider { value })),
        );
    }
    content = content
        .push(providers)
        .push(label(app.t(Key::SettingsApiKey)))
        .push(
            row![
                text_input(app.t(Key::SettingsApiKey), &app.api_key)
                    .secure(true)
                    .on_input(|s| Message::ApiKey(SecretText(s)))
                    .padding(8),
                action(app.t(Key::Phase5SaveKey), "file", Some(Message::SaveApiKey)),
                action(
                    app.t(Key::Phase5RemoveKey),
                    "trash",
                    Some(Message::RemoveApiKey)
                )
            ]
            .spacing(6),
        )
        .push(rule::horizontal(1).style(line_style))
        .push(label(app.t(Key::SettingsModel)))
        .push(
            row![
                text_input(app.t(Key::Phase5UseDefaultModel), &app.summary_model)
                    .on_input(Message::SummaryModel)
                    .padding(8),
                action(
                    app.t(Key::CommonSave),
                    "file",
                    Some(Message::SaveSummaryModel)
                )
            ]
            .spacing(6),
        );
    if s.ai_provider == AiProvider::Custom {
        content = content
            .push(label(app.t(Key::SettingsBaseUrl)))
            .push(
                text_input(app.t(Key::SettingsBaseUrl), &app.endpoint_url)
                    .on_input(Message::EndpointUrl)
                    .padding(8),
            )
            .push(label(app.t(Key::SettingsModel)))
            .push(
                text_input(app.t(Key::SettingsModel), &app.endpoint_model)
                    .on_input(Message::EndpointModel)
                    .padding(8),
            )
            .push(action(
                app.t(Key::Phase5SaveProvider),
                "file",
                Some(Message::SaveEndpoint),
            ));
    }
    content = content.push(label(app.t(Key::SettingsLocalStorage)));
    if let Some(store) = &app.store {
        content = content
            .push(muted(
                store.database.data_dir().to_string_lossy().to_string(),
            ))
            .push(action(
                app.t(Key::SettingsOpenFolder),
                "folder",
                Some(Message::OpenStorage(None)),
            ));
    }
    scrollable(content).height(580).into()
}

fn updater_panel(app: &App) -> Element<'_, Message> {
    let status = match &app.updater_status {
        UpdaterStatus::Idle => None,
        UpdaterStatus::Checking => Some(app.t(Key::UpdaterChecking).to_owned()),
        UpdaterStatus::UpToDate => Some(app.t(Key::UpdaterUpToDate).to_owned()),
        UpdaterStatus::NoRelease => Some(app.t(Key::UpdaterNoNativeRelease).to_owned()),
        UpdaterStatus::Available(update) => Some(
            app.t(Key::UpdaterAvailable)
                .replace("{version}", &update.version),
        ),
        UpdaterStatus::Downloading => Some(
            app.t(Key::UpdaterDownloadingProgress)
                .replace("{percent}", &app.update_percent.to_string()),
        ),
        UpdaterStatus::Installing => Some(app.t(Key::UpdaterInstalling).to_owned()),
        UpdaterStatus::Failed(_) => Some(app.t(Key::UpdaterFailed).to_owned()),
    };
    let mut controls = row![
        label(app.t(Key::UpdaterTitle)).size(16),
        space::horizontal(),
    ]
    .align_y(Center)
    .spacing(6);
    if matches!(app.updater_status, UpdaterStatus::Available(_)) {
        controls = controls.push(action(
            app.t(Key::UpdaterInstall),
            "export",
            (!app.locked() && !app.cloud_busy && !app.live_busy).then_some(Message::InstallUpdate),
        ));
    }
    controls = controls.push(action(
        app.t(Key::UpdaterCheck),
        "restore",
        (!app.updater_status.busy()).then_some(Message::CheckUpdate),
    ));
    let mut panel = column![
        controls,
        muted(
            app.t(Key::UpdaterCurrentVersion)
                .replace("{version}", env!("CARGO_PKG_VERSION"))
        ),
    ]
    .spacing(6);
    if let Some(status) = status {
        panel = panel.push(label(status));
    }
    if let UpdaterStatus::Failed(error) = &app.updater_status {
        panel = panel.push(muted(i18n_error(app, error)));
    }
    if matches!(app.updater_status, UpdaterStatus::Downloading) {
        panel = panel.push(progress_bar(0.0..=100.0, app.update_percent as f32).girth(5));
    }
    container(panel.padding(10))
        .width(Fill)
        .style(panel_style)
        .into()
}
