#![cfg_attr(all(not(debug_assertions), windows), windows_subsystem = "windows")]

mod app;
mod platform;
mod theme;
mod view;

fn main() -> iced::Result {
    #[cfg(debug_assertions)]
    if std::env::var_os("LOOPIN_NATIVE_TEST_DATA").is_none() {
        let _ = dotenvy::dotenv();
    }
    let application = iced::application(app::App::new, app::App::update, view::view)
        .title("LoopIn")
        .font(loopin_core::export::DOCUMENT_FONT)
        .theme(app::App::theme)
        .subscription(app::App::subscription)
        .window(iced::window::Settings {
            size: iced::Size::new(1280.0, 800.0),
            min_size: Some(iced::Size::new(960.0, 640.0)),
            exit_on_close_request: false,
            ..Default::default()
        });
    #[cfg(all(debug_assertions, feature = "remote"))]
    return iced_remote::Remote::new(application)
        .heartbeat(|message| matches!(message, app::Message::Tick))
        .run();
    #[cfg(not(all(debug_assertions, feature = "remote")))]
    application.run()
}
