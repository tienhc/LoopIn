use crate::{
    db::Database,
    model::{ErrorKey, Result},
};
use std::{
    fs::{self, File, OpenOptions},
    path::{Path, PathBuf},
};

pub const APP_IDENTIFIER: &str = "com.loopin.app";

pub fn data_directory() -> Result<PathBuf> {
    dirs::data_local_dir()
        .map(|root| root.join(APP_IDENTIFIER))
        .ok_or(ErrorKey::DiskIo.into())
}

pub struct LocalStore {
    pub database: Database,
    _instance_lock: File,
}

impl std::fmt::Debug for LocalStore {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("LocalStore")
            .field("directory", &self.database.data_dir())
            .finish()
    }
}

impl LocalStore {
    pub fn open(directory: &Path) -> Result<Self> {
        fs::create_dir_all(directory).map_err(|_| ErrorKey::DiskIo)?;
        let lock = OpenOptions::new()
            .read(true)
            .write(true)
            .create(true)
            .truncate(false)
            .open(directory.join("loopin.lock"))
            .map_err(|_| ErrorKey::DiskIo)?;
        lock.try_lock().map_err(|error| match error {
            std::fs::TryLockError::WouldBlock => ErrorKey::Busy,
            std::fs::TryLockError::Error(_) => ErrorKey::DiskIo,
        })?;
        let database = Database::open(directory.to_path_buf())?;
        Ok(Self {
            database,
            _instance_lock: lock,
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::model::*;

    #[test]
    fn native_app_reopens_existing_database_and_excludes_other_instances() {
        let directory = tempfile::tempdir().unwrap();
        let id = uuid::Uuid::new_v4().to_string();
        let legacy_database = Database::open(directory.path().to_path_buf()).unwrap();
        let input = CreateMeetingInput {
            id: id.clone(),
            title: "Cuộc họp 日本語".into(),
            spoken_language: SpokenLanguage::JaJp,
        };
        let meeting = legacy_database
            .run_blocking(|db, root| {
                Database::create_meeting(db, root, input)?;
                Database::set_setting(
                    db,
                    root,
                    SettingInput::UiLanguage {
                        value: UiLanguage::Ja,
                    },
                )?;
                Database::update_meeting(
                    db,
                    root,
                    UpdateMeetingInput {
                        meeting_id: id.clone(),
                        change: MeetingChange::NotesMarkdown {
                            value: "# Ghi chú\n[00:42] 決定".into(),
                        },
                    },
                )
            })
            .unwrap();
        drop(legacy_database);
        let native = LocalStore::open(directory.path()).unwrap();
        assert!(matches!(
            LocalStore::open(directory.path())
                .unwrap_err()
                .message_key(),
            ErrorKey::Busy
        ));
        let (loaded, settings) = native
            .database
            .run_blocking(|db, root| {
                Ok((
                    Database::get_meeting(db, root, MeetingRef { meeting_id: id })?,
                    Database::get_settings(db)?,
                ))
            })
            .unwrap();
        assert_eq!(meeting, loaded);
        assert_eq!(settings.ui_language, UiLanguage::Ja);
        drop(native);
        assert!(LocalStore::open(directory.path()).is_ok());
    }
}
