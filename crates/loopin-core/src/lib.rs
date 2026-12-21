pub mod ai_client;
pub mod cloud;
pub mod db;
pub mod export;
pub mod google_auth;
pub mod google_drive;
pub mod i18n;
pub mod model;
pub mod names;
#[cfg(feature = "native-playback")]
pub mod playback;
pub mod recording;
pub mod secrets;
pub mod services;
pub mod storage;

// The wire model remains shared with the legacy UI while it is migrated.
pub use model as ipc;
