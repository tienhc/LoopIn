pub mod ai_client;
pub mod cloud;
pub mod db;
pub mod export;
pub mod google_auth;
pub mod google_drive;
pub mod i18n;
pub mod images;
pub mod model;
pub mod names;
pub mod notes;
#[cfg(feature = "native-playback")]
pub mod playback;
pub mod recording;
pub mod secrets;
pub mod services;
#[cfg(feature = "native-playback")]
pub mod speech;
pub mod storage;
#[cfg(feature = "native-updater")]
pub mod updater;

// The wire model remains shared with the legacy UI while it is migrated.
pub use model as ipc;
