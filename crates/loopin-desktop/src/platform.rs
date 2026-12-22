use loopin_core::{
    db::Database,
    model::{ErrorKey, Result},
};
use std::path::Path;

pub fn app_icon() -> Option<iced::window::Icon> {
    let pixels = image::load_from_memory(include_bytes!("../assets/app/icon.png"))
        .ok()?
        .into_rgba8();
    let (width, height) = pixels.dimensions();
    iced::window::icon::from_rgba(pixels.into_raw(), width, height).ok()
}

pub fn open_storage(database: &Database, recording: Option<&str>) -> Result<()> {
    let directory = if cfg!(target_os = "macos") {
        database.recordings_dir()
    } else {
        database.data_dir()
    };
    if let Some(path) = recording {
        let path = Path::new(path);
        let root = database
            .recordings_dir()
            .canonicalize()
            .map_err(|_| ErrorKey::DiskIo)?;
        let path = path.canonicalize().map_err(|_| ErrorKey::DiskIo)?;
        if path.parent() != Some(root.as_path()) {
            return Err(ErrorKey::PermissionDenied.into());
        }
        #[cfg(target_os = "macos")]
        {
            if std::process::Command::new("/usr/bin/open")
                .arg("-R")
                .arg(&path)
                .output()
                .is_ok_and(|o| o.status.success())
            {
                return Ok(());
            }
        }
        #[cfg(windows)]
        {
            if std::process::Command::new("explorer.exe")
                .arg("/select,")
                .arg(&path)
                .spawn()
                .is_ok()
            {
                return Ok(());
            }
        }
        return open_folder(&root);
    }
    open_folder(directory)
}

fn open_folder(path: &Path) -> Result<()> {
    #[cfg(target_os = "macos")]
    {
        if std::process::Command::new("/usr/bin/open")
            .args(["-b", "com.apple.finder"])
            .arg(path)
            .output()
            .is_ok_and(|o| o.status.success())
        {
            return Ok(());
        }
    }
    open::that_detached(path).map_err(|_| ErrorKey::DiskIo.into())
}
