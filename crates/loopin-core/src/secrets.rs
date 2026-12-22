use crate::ipc::{ErrorKey, Result};
use keyring::{Entry, Error};

fn entry(name: &str) -> Result<Entry> {
    #[cfg(any(windows, target_os = "macos", target_os = "ios"))]
    return Entry::new("com.loopin.app", name).map_err(|_| ErrorKey::CredentialsUnavailable.into());
    #[cfg(not(any(windows, target_os = "macos", target_os = "ios")))]
    {
        let _ = name;
        Err(ErrorKey::CredentialsUnavailable.into())
    }
}

pub fn read(name: &str) -> Result<Option<String>> {
    match entry(name)?.get_password() {
        Ok(value) => Ok(Some(value)),
        Err(Error::NoEntry) => Ok(None),
        Err(_) => Err(ErrorKey::CredentialsUnavailable.into()),
    }
}

pub fn write(name: &str, value: &str) -> Result<()> {
    entry(name)?
        .set_password(value)
        .map_err(|_| ErrorKey::CredentialsUnavailable.into())
}

pub fn delete(name: &str) -> Result<()> {
    match entry(name)?.delete_credential() {
        Ok(()) | Err(Error::NoEntry) => Ok(()),
        Err(_) => Err(ErrorKey::CredentialsUnavailable.into()),
    }
}
