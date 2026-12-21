use crate::{
    app::{timestamp, App, Dialog, Message, Operation, SecretText},
    theme,
};
use iced::{
    border, color,
    widget::{
        button, checkbox, column, container, markdown, opaque, progress_bar, row, rule, scrollable,
        slider, space, stack, svg, text, text_editor, text_input, tooltip,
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

fn workspace(app: &App) -> Element<'_, Message> {
    let mut top = row![].align_y(Center).spacing(7);
    if !app.sidebar {
        top = top.push(icon_button(
            app.t(Key::SidebarExpandSidebar),
            "expand",
            Some(Message::ToggleSidebar),
        ));
    }
    if let Some(meeting) = &app.selected {
        top = top
            .push(icon("file"))
            .push(label(meeting.card.title.clone()).size(13))
            .push(space::horizontal());
        top = top.push(action(
            app.t(sync_key(meeting.card.sync_status)),
            "disk",
            Some(Message::OpenStorage(
                meeting.media.as_ref().and_then(|m| m.playback_path.clone()),
            )),
        ));
        let logged = matches!(app.auth, AuthState::SignedIn { .. });
        top = top.push(action(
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
            .push(action(
                app.t(Key::WorkspaceToggleAi),
                "ai",
                Some(Message::ToggleAi),
            ))
            .push(action(
                app.t(Key::WorkspaceToggleInspector),
                "inspector",
                Some(Message::ToggleInspector),
            ))
            .push(action(
                app.t(Key::ExportTitle),
                "export",
                (!app.locked()).then_some(Message::OpenExport),
            ));
    }
    let mut page = column![
        container(top).padding([8, 14]).width(Fill),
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

fn document(app: &App) -> Element<'_, Message> {
    let meeting = app.selected.as_ref().unwrap();
    let title = text_input(app.t(Key::NoteEditorTitle), &app.title)
        .size(30)
        .padding(8)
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
    .spacing(9);
    let mut doc = column![
        title,
        properties,
        rule::horizontal(1).style(line_style),
        recorder(app)
    ]
    .spacing(18)
    .width(Fill)
    .max_width(850);
    if !meeting.recordings.is_empty() || meeting.media.is_some() {
        doc = doc.push(player(app));
    }
    let toolbar = row![
        action(
            app.t(if app.preview_mode {
                Key::NoteEditorEdit
            } else {
                Key::NoteEditorPreview
            }),
            "file",
            Some(Message::TogglePreview)
        ),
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
            app.t(Key::NoteEditorInsertTimestamp),
            "clock",
            Some(Message::Insert(format!("[{}]", timestamp(app.position))))
        ),
        space::horizontal(),
        action(app.t(Key::CommonSave), "file", Some(Message::SaveDraft))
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
    .spacing(2);
    let editor: Element<'_, Message> = if app.preview_mode {
        container(
            markdown::view(&app.preview, markdown::Settings::from(app.theme()))
                .map(Message::MarkdownLink),
        )
        .padding(10)
        .width(Fill)
        .into()
    } else {
        text_editor(&app.editor)
            .placeholder(app.t(Key::NoteEditorPlaceholder))
            .on_action(Message::Edit)
            .height(350)
            .size(15)
            .padding(12)
            .into()
    };
    doc = doc.push(column![toolbar, templates, editor].spacing(8));
    if app.ai_open {
        doc = doc.push(ai_panel(app));
    }
    container(doc).center_x(Fill).padding([28, 40]).into()
}

fn recorder(app: &App) -> Element<'_, Message> {
    let enabled = !app.audio_busy && app.audio_status.is_none();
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
            )
        ]
        .spacing(8)
        .align_y(Center)
    } else {
        row![
            action(
                app.t(Key::RecorderAudio),
                "mic",
                enabled.then_some(Message::StartAudio)
            ),
            action(
                app.t(Key::RecorderScreen),
                "screen",
                enabled.then_some(Message::Done(Err(ErrorKey::CaptureUnavailable.into())))
            ),
            action(
                app.t(Key::RecorderImportAudio),
                "folder",
                enabled.then_some(Message::Operation(Operation::Import))
            )
        ]
        .spacing(8)
        .align_y(Center)
    };
    let mic = app.levels.as_ref().and_then(|l| l.mic_rms).unwrap_or(0.);
    let system = app
        .levels
        .as_ref()
        .and_then(|l| l.loopback_rms)
        .unwrap_or(0.);
    let levels = column![
        row![
            checkbox(app.mic)
                .label(app.t(Key::RecorderMic))
                .on_toggle(Message::Mic)
                .width(170),
            slider(0.0..=1., app.mic_gain, Message::MicGain).step(0.01_f32),
            progress_bar(0.0..=1., mic).length(70)
        ]
        .align_y(Center)
        .spacing(12),
        row![
            checkbox(app.loopback)
                .label(app.t(Key::RecorderSystemAudio))
                .on_toggle(Message::Loopback)
                .width(170),
            slider(0.0..=1., app.system_gain, Message::SystemGain).step(0.01_f32),
            progress_bar(0.0..=1., system).length(70)
        ]
        .align_y(Center)
        .spacing(12)
    ]
    .spacing(9);
    let live = column![
        checkbox(app.live_enabled)
            .label(app.t(Key::TranscriptLive))
            .on_toggle(Message::ToggleLive),
        muted(app.t(Key::TranscriptConsent))
    ]
    .spacing(4);
    container(column![buttons, levels, live].spacing(12).padding(12))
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
        label(timestamp(app.position)).font(Font::MONOSPACE),
        slider(
            0.0..=duration.max(1) as f64,
            app.position.min(duration) as f64,
            |value| Message::Seek(value as u64)
        ),
        label(timestamp(duration)).font(Font::MONOSPACE),
        icon_button(
            app.t(Key::MediaPlayerRevealRecording),
            "folder",
            Some(Message::OpenStorage(path))
        )
    ]
    .spacing(8)
    .align_y(Center);
    let mut content = column![clips, controls].spacing(8);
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
                    .on_press(Message::Seek(segment.start_ms)),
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
                    .on_press(Message::Seek(b.timestamp_ms)),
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
