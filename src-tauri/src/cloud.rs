use crate::ipc::{ErrorKey, IpcError, Result};
use reqwest::{Client, Response, StatusCode};
use serde::de::DeserializeOwned;
use std::time::Duration;

pub fn client(seconds: u64) -> Result<Client> {
    Client::builder()
        .connect_timeout(Duration::from_secs(10))
        .timeout(Duration::from_secs(seconds))
        .redirect(reqwest::redirect::Policy::none())
        .build()
        .map_err(|_| ErrorKey::Internal.into())
}

pub fn network(error: reqwest::Error) -> IpcError {
    if error.is_timeout() {
        ErrorKey::Timeout
    } else {
        ErrorKey::Network
    }
    .into()
}

pub fn status(response: &Response) -> Result<()> {
    let status = response.status();
    if status.is_success() {
        return Ok(());
    }
    Err(match status {
        StatusCode::UNAUTHORIZED => ErrorKey::AuthRequired,
        StatusCode::NOT_FOUND => ErrorKey::NotFound,
        StatusCode::TOO_MANY_REQUESTS => ErrorKey::RateLimited,
        StatusCode::REQUEST_TIMEOUT => ErrorKey::Timeout,
        _ if status.is_server_error() => ErrorKey::Network,
        _ => ErrorKey::ProviderRejected,
    }
    .into())
}

pub async fn bytes(mut response: Response, max: usize) -> Result<Vec<u8>> {
    if response
        .content_length()
        .is_some_and(|size| size > max as u64)
    {
        return Err(ErrorKey::InvalidResponse.into());
    }
    let mut data = Vec::new();
    while let Some(chunk) = response.chunk().await.map_err(network)? {
        if chunk.len() > max - data.len() {
            return Err(ErrorKey::InvalidResponse.into());
        }
        data.extend_from_slice(&chunk);
    }
    Ok(data)
}

pub async fn json<T: DeserializeOwned>(response: Response, max: usize) -> Result<T> {
    serde_json::from_slice(&bytes(response, max).await?)
        .map_err(|_| ErrorKey::InvalidResponse.into())
}
