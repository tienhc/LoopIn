#![cfg_attr(all(not(debug_assertions), windows), windows_subsystem = "windows")]

mod app;
mod platform;
mod theme;
mod view;
mod visual_notes;

fn main() -> iced::Result {
    #[cfg(debug_assertions)]
    if std::env::var_os("LOOPIN_NATIVE_TEST_DATA").is_none() {
        let _ = dotenvy::dotenv();
    }
    let application = iced::daemon(app::App::new, app::App::update, view::window_view)
        .title(|app: &app::App, id| {
            if app.hud_window == Some(id) {
                app.t(loopin_core::i18n::Key::RecorderHudTitle).to_owned()
            } else {
                "LoopIn".to_owned()
            }
        })
        .font(loopin_core::export::DOCUMENT_FONT)
        .theme(|app: &app::App, _| app.theme())
        .subscription(app::App::subscription);
    #[cfg(all(debug_assertions, feature = "remote"))]
    return iced_remote::Remote::new(application)
        .heartbeat(|message| matches!(message, app::Message::Tick))
        .run();
    #[cfg(not(all(debug_assertions, feature = "remote")))]
    application.run()
}
