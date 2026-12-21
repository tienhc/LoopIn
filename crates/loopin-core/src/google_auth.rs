use crate::services::Services;
use crate::{cloud, ipc::*, secrets};
use base64::{engine::general_purpose::URL_SAFE_NO_PAD, Engine};
use chrono::Utc;
use rand::{rngs::OsRng, TryRngCore};
use reqwest::{Client, Url};
use rusqlite::{params, OptionalExtension};
use serde::{Deserialize, Serialize};
use sha2::{Digest, Sha256};
use std::{
    sync::atomic::{AtomicBool, Ordering},
    sync::Mutex as StdMutex,
    time::Duration,
};
use tokio::{
    io::{AsyncReadExt, AsyncWriteExt},
    net::{TcpListener, TcpStream},
    sync::{oneshot, Mutex},
    time::timeout,
};

const SLOT: &str = "google_oauth_tokens";
const SESSION_IDLE_SECONDS: i64 = 30 * 24 * 60 * 60;
const TOKEN: &str = "https://oauth2.googleapis.com/token";
const DRIVE_SCOPE: &str = "https://www.googleapis.com/auth/drive";
const GEMINI_RETRIEVER_SCOPE: &str =
    "https://www.googleapis.com/auth/generative-language.retriever";
const GEMINI_BROAD_SCOPE: &str = "https://www.googleapis.com/auth/generative-language";
const SCOPE: &str = "openid email profile https://www.googleapis.com/auth/drive https://www.googleapis.com/auth/generative-language.retriever https://www.googleapis.com/auth/cloud-platform";

#[derive(Default)]
pub struct GoogleAuth {
    pub operation: Mutex<()>,
    refresh: Mutex<()>,
    signing_in: AtomicBool,
    cancel_login: StdMutex<Option<oneshot::Sender<()>>>,
    expired: AtomicBool,
    validated: AtomicBool,
}

#[derive(Debug, Clone, Serialize)]
#[serde(tag = "status", rename_all = "snake_case")]
pub enum AuthState {
    SignedOut {
        reason: Option<&'static str>,
    },
    SigningIn,
    SignedIn {
        email: String,
        name: Option<String>,
        picture: Option<String>,
        #[serde(rename = "geminiReady")]
        gemini_ready: bool,
    },
}

#[derive(Deserialize, Serialize)]
struct Profile {
    sub: String,
    email: String,
    email_verified: bool,
    name: Option<String>,
    picture: Option<String>,
}

#[derive(Deserialize, Serialize)]
struct Credentials {
    access_token: String,
    refresh_token: String,
    expires_at: i64,
    #[serde(default)]
    last_active_at: Option<i64>,
    #[serde(default)]
    drive_scope_v2: bool,
    #[serde(default)]
    gemini_scope_v2: bool,
    #[serde(flatten)]
    profile: Profile,
}

fn session_expired(last_active_at: Option<i64>, now: i64) -> bool {
    last_active_at.is_some_and(|last| now.saturating_sub(last) >= SESSION_IDLE_SECONDS)
}

#[derive(Deserialize)]
struct TokenResponse {
    access_token: String,
    refresh_token: Option<String>,
    expires_in: u64,
    scope: Option<String>,
}

fn resolve_env_value(compiled: Option<&str>, runtime: Option<String>) -> Option<String> {
    compiled
        .map(|value| value.trim().to_owned())
        .filter(|value| !value.is_empty())
        .or_else(|| {
            runtime
                .map(|value| value.trim().to_owned())
                .filter(|value| !value.is_empty())
        })
}

fn configured() -> Result<(String, String)> {
    Ok((
        resolve_env_value(
            option_env!("GOOGLE_CLIENT_ID"),
            std::env::var("GOOGLE_CLIENT_ID").ok(),
        )
        .ok_or(ErrorKey::GoogleSetupRequired)?,
        resolve_env_value(
            option_env!("GOOGLE_CLIENT_SECRET"),
            std::env::var("GOOGLE_CLIENT_SECRET").ok(),
        )
        .ok_or(ErrorKey::GoogleSetupRequired)?,
    ))
}

fn read_tokens() -> Result<Option<Credentials>> {
    let Some(pointer) = secrets::read(SLOT)? else {
        return Ok(None);
    };
    let (slot, rest) = pointer
        .split_once(':')
        .ok_or(ErrorKey::CredentialsUnavailable)?;
    let (count, digest) = rest
        .split_once(':')
        .ok_or(ErrorKey::CredentialsUnavailable)?;
    let count = count
        .parse::<usize>()
        .ok()
        .filter(|n| (1..=32).contains(n))
        .ok_or(ErrorKey::CredentialsUnavailable)?;
    if !matches!(slot, "a" | "b") {
        return Err(ErrorKey::CredentialsUnavailable.into());
    }
    let mut data = String::new();
    for index in 0..count {
        data.push_str(
            &secrets::read(&format!("{SLOT}_{slot}_{index}"))?
                .ok_or(ErrorKey::CredentialsUnavailable)?,
        );
    }
    if format!("{:x}", Sha256::digest(data.as_bytes())) != digest {
        return Err(ErrorKey::CredentialsUnavailable.into());
    }
    let data = URL_SAFE_NO_PAD
        .decode(data)
        .map_err(|_| ErrorKey::CredentialsUnavailable)?;
    Ok(Some(
        serde_json::from_slice(&data).map_err(|_| ErrorKey::CredentialsUnavailable)?,
    ))
}

fn clean_slot(slot: &str) {
    for index in 0..32 {
        let _ = secrets::delete(&format!("{SLOT}_{slot}_{index}"));
    }
}

fn write_tokens(tokens: &Credentials) -> Result<()> {
    // Windows Credential Manager limits the size of each generic credential.
    // Publish a pointer only after writing every chunk to the other slot.
    let data = URL_SAFE_NO_PAD.encode(serde_json::to_vec(tokens).map_err(|_| ErrorKey::Internal)?);
    let old = secrets::read(SLOT)?;
    let (current, previous) = if old.as_deref().is_some_and(|value| value.starts_with("a:")) {
        ("b", "a")
    } else {
        ("a", "b")
    };
    let chunks = data.as_bytes().chunks(1024);
    let count = chunks.len();
    if count > 32 {
        return Err(ErrorKey::InvalidResponse.into());
    }
    let result = (|| {
        for (index, chunk) in chunks.enumerate() {
            secrets::write(
                &format!("{SLOT}_{current}_{index}"),
                std::str::from_utf8(chunk).map_err(|_| ErrorKey::Internal)?,
            )?;
        }
        let digest = Sha256::digest(data.as_bytes());
        secrets::write(SLOT, &format!("{current}:{count}:{digest:x}"))
    })();
    clean_slot(if result.is_ok() { previous } else { current });
    result
}

fn clear_tokens() -> Result<()> {
    secrets::delete(SLOT)?;
    clean_slot("a");
    clean_slot("b");
    Ok(())
}

fn random<const N: usize>() -> Result<String> {
    let mut data = [0; N];
    OsRng
        .try_fill_bytes(&mut data)
        .map_err(|_| ErrorKey::Internal)?;
    Ok(URL_SAFE_NO_PAD.encode(data))
}

fn signed_in(tokens: &Credentials) -> AuthState {
    AuthState::SignedIn {
        email: tokens.profile.email.clone(),
        name: tokens.profile.name.clone(),
        picture: tokens.profile.picture.clone(),
        gemini_ready: tokens.gemini_scope_v2,
    }
}

fn has_gemini_scope(scope: Option<&str>) -> bool {
    match scope {
        None => true,
        Some(value) => value
            .split_whitespace()
            .any(|entry| entry == GEMINI_RETRIEVER_SCOPE || entry == GEMINI_BROAD_SCOPE),
    }
}

fn emit(window: &Services, state: &AuthState) {
    let _ = window.emit("auth:state-changed", state);
}

impl GoogleAuth {
    // Call with the refresh lock held so activity cannot overwrite rotated tokens.
    fn active_tokens(&self, window: &Services) -> Result<Option<Credentials>> {
        let Some(mut tokens) = read_tokens()? else {
            return Ok(None);
        };
        let now = Utc::now().timestamp();
        if !tokens.drive_scope_v2 || session_expired(tokens.last_active_at, now) {
            self.invalidate(window)?;
            return Ok(None);
        }
        // Existing credentials had no activity timestamp. Initialize it on first use.
        if tokens
            .last_active_at
            .is_none_or(|last| now.saturating_sub(last) >= 60)
        {
            tokens.last_active_at = Some(now);
            write_tokens(&tokens)?;
        }
        Ok(Some(tokens))
    }

    pub async fn subject(&self, window: &Services) -> Result<String> {
        let _refresh = self.refresh.lock().await;
        self.active_tokens(window)?
            .map(|tokens| tokens.profile.sub)
            .ok_or_else(|| {
                if self.expired.load(Ordering::Acquire) {
                    #[cfg(debug_assertions)]
                    eprintln!("loopin_auth_reauth reason=subject_missing_expired");
                    ErrorKey::ReauthRequired
                } else {
                    ErrorKey::AuthRequired
                }
                .into()
            })
    }

    fn state(&self, window: &Services) -> Result<AuthState> {
        if self.signing_in.load(Ordering::Acquire) {
            return Ok(AuthState::SigningIn);
        }
        Ok(match self.active_tokens(window)? {
            Some(tokens) => signed_in(&tokens),
            None => AuthState::SignedOut {
                reason: self
                    .expired
                    .load(Ordering::Acquire)
                    .then_some("session_expired"),
            },
        })
    }

    async fn get_valid_token_locked(
        &self,
        window: &Services,
        client: &Client,
        rejected: Option<&str>,
        require_gemini: bool,
    ) -> Result<(String, String)> {
        let mut tokens = self.active_tokens(window)?.ok_or_else(|| {
            if self.expired.load(Ordering::Acquire) {
                #[cfg(debug_assertions)]
                eprintln!("loopin_auth_reauth reason=tokens_missing_expired");
                ErrorKey::ReauthRequired
            } else {
                ErrorKey::AuthRequired
            }
        })?;
        if tokens.expires_at > Utc::now().timestamp() + 120
            && rejected != Some(tokens.access_token.as_str())
            && (!require_gemini || tokens.gemini_scope_v2)
        {
            return Ok((tokens.access_token, tokens.profile.sub));
        }
        let (id, secret) = configured()?;
        let response = client
            .post(TOKEN)
            .timeout(Duration::from_secs(30))
            .form(&[
                ("grant_type", "refresh_token"),
                ("refresh_token", &tokens.refresh_token),
                ("client_id", &id),
                ("client_secret", &secret),
            ])
            .send()
            .await
            .map_err(cloud::network)?;
        if !response.status().is_success() {
            let status = response.status();
            if status == reqwest::StatusCode::TOO_MANY_REQUESTS {
                return Err(ErrorKey::RateLimited.into());
            }
            if status.is_client_error() {
                let body: serde_json::Value = cloud::json(response, 65536).await?;
                let oauth_err = body.get("error").and_then(|error| error.as_str());
                if oauth_err == Some("invalid_grant") {
                    #[cfg(debug_assertions)]
                    eprintln!(
                        "loopin_auth_reauth reason=refresh_invalid_grant status={}",
                        status.as_u16()
                    );
                    self.invalidate(window)?;
                    return Err(ErrorKey::ReauthRequired.into());
                }
                #[cfg(debug_assertions)]
                eprintln!(
                    "loopin_auth_refresh_client_error status={} error={}",
                    status.as_u16(),
                    oauth_err.unwrap_or("-")
                );
            } else if status.is_server_error() {
                return Err(ErrorKey::Network.into());
            }
            return Err(ErrorKey::OAuthFailed.into());
        }
        let response: TokenResponse = cloud::json(response, 65536).await?;
        let expires_at = match expiry(&response) {
            Ok(expires_at) => expires_at,
            Err(_) => {
                #[cfg(debug_assertions)]
                eprintln!("loopin_auth_reauth reason=refresh_invalid_expiry_or_scope");
                self.invalidate(window)?;
                return Err(ErrorKey::ReauthRequired.into());
            }
        };
        tokens.expires_at = expires_at;
        tokens.access_token = response.access_token;
        tokens.drive_scope_v2 = true;
        let prev_gemini_scope = tokens.gemini_scope_v2;
        if let Some(scope_str) = response.scope.as_deref().filter(|s| !s.trim().is_empty()) {
            tokens.gemini_scope_v2 = has_gemini_scope(Some(scope_str));
        }
        if let Some(refresh) = response.refresh_token.filter(|value| !value.is_empty()) {
            tokens.refresh_token = refresh;
        }
        write_tokens(&tokens)?;
        self.validated.store(true, Ordering::Release);
        #[cfg(debug_assertions)]
        eprintln!(
            "loopin_auth_scopes stage=refresh drive={} gemini={} scopes={}",
            tokens.drive_scope_v2,
            tokens.gemini_scope_v2,
            response.scope.as_deref().unwrap_or("-")
        );
        if prev_gemini_scope != tokens.gemini_scope_v2 {
            emit(window, &signed_in(&tokens));
        }
        if require_gemini && !tokens.gemini_scope_v2 {
            #[cfg(debug_assertions)]
            eprintln!("loopin_auth_reauth reason=missing_gemini_scope_post_refresh");
            return Err(ErrorKey::ReauthRequired.into());
        }
        Ok((tokens.access_token, tokens.profile.sub))
    }

    pub async fn get_valid_access_token(
        &self,
        window: &Services,
        client: &Client,
        rejected: Option<&str>,
    ) -> Result<(String, String)> {
        let _refresh = self.refresh.lock().await;
        self.get_valid_token_locked(window, client, rejected, false)
            .await
    }

    pub async fn get_valid_gemini_access_token(
        &self,
        window: &Services,
        client: &Client,
        rejected: Option<&str>,
    ) -> Result<String> {
        let _refresh = self.refresh.lock().await;
        let (access_token, _) = self
            .get_valid_token_locked(window, client, rejected, true)
            .await?;
        Ok(access_token)
    }

    pub async fn mark_gemini_scope_missing(&self, window: &Services) -> Result<()> {
        let _refresh = self.refresh.lock().await;
        if let Some(mut tokens) = read_tokens()? {
            if tokens.gemini_scope_v2 {
                tokens.gemini_scope_v2 = false;
                write_tokens(&tokens)?;
                emit(window, &signed_in(&tokens));
            }
        }
        Ok(())
    }

    pub async fn reject_access_token(&self, window: &Services, rejected: &str) -> Result<()> {
        let _refresh = self.refresh.lock().await;
        if read_tokens()?.is_some_and(|tokens| tokens.access_token == rejected) {
            self.invalidate(window)?;
        }
        Ok(())
    }

    fn invalidate(&self, window: &Services) -> Result<()> {
        clear_tokens()?;
        self.expired.store(true, Ordering::Release);
        self.validated.store(false, Ordering::Release);
        emit(
            window,
            &AuthState::SignedOut {
                reason: Some("session_expired"),
            },
        );
        Ok(())
    }
}

fn expiry(response: &TokenResponse) -> Result<i64> {
    if response.access_token.is_empty()
        || response.expires_in == 0
        || response.expires_in > 86400
        || response
            .scope
            .as_ref()
            .is_some_and(|scope| !scope.split_whitespace().any(|entry| entry == DRIVE_SCOPE))
    {
        return Err(ErrorKey::InvalidResponse.into());
    }
    Ok(Utc::now().timestamp() + response.expires_in as i64)
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct CallbackCopy {
    success_title: String,
    success: String,
    error_title: String,
    error: String,
}

async fn reply(stream: &mut TcpStream, lang: &str, status: &str, success: bool) {
    let copy: std::collections::HashMap<String, CallbackCopy> =
        serde_json::from_str(include_str!("i18n/oauth.json")).expect("valid OAuth translations");
    let copy = &copy[lang];
    let (title, body) = if success {
        (&copy.success_title, &copy.success)
    } else {
        (&copy.error_title, &copy.error)
    };
    let html = format!(
        r#"<!doctype html><html lang="{lang}"><meta charset="utf-8"><meta name="viewport" content="width=device-width, initial-scale=1"><title>{title}</title><style>body{{font-family:Segoe UI,Meiryo,sans-serif;max-width:40rem;margin:10vh auto;padding:1.5rem;line-height:1.6;color:#172034}}</style><main><h1>{title}</h1><p>{body}</p></main></html>"#
    );
    let response = format!("HTTP/1.1 {status}\r\nContent-Type: text/html; charset=utf-8\r\nCache-Control: no-store\r\nReferrer-Policy: no-referrer\r\nConnection: close\r\nContent-Length: {}\r\n\r\n{html}", html.len());
    let _ = timeout(Duration::from_secs(2), async {
        stream.write_all(response.as_bytes()).await?;
        stream.shutdown().await
    })
    .await;
}

enum Callback {
    Unrelated,
    Invalid,
    Denied,
    Code(String),
}

fn pkce_challenge(verifier: &str) -> String {
    URL_SAFE_NO_PAD.encode(Sha256::digest(verifier.as_bytes()))
}

async fn read_callback(stream: &mut TcpStream, host: &str, state: &str) -> Callback {
    let mut data = [0; 8192];
    let mut used = 0;
    loop {
        let Ok(count) = stream.read(&mut data[used..]).await else {
            return Callback::Invalid;
        };
        if count == 0 {
            return Callback::Invalid;
        }
        used += count;
        let mut headers = [httparse::EMPTY_HEADER; 32];
        let mut request = httparse::Request::new(&mut headers);
        match request.parse(&data[..used]) {
            Ok(httparse::Status::Partial) if used < data.len() => continue,
            Ok(httparse::Status::Complete(_)) => {}
            _ => return Callback::Invalid,
        }
        let Some((path, query)) = request.path.and_then(|path| path.split_once('?')) else {
            return if request.path == Some("/callback") {
                Callback::Invalid
            } else {
                Callback::Unrelated
            };
        };
        if path != "/callback" {
            return Callback::Unrelated;
        }
        let hosts: Vec<_> = request
            .headers
            .iter()
            .filter(|header| header.name.eq_ignore_ascii_case("host"))
            .collect();
        if request.method != Some("GET") || hosts.len() != 1 || hosts[0].value != host.as_bytes() {
            return Callback::Invalid;
        }
        let Ok(url) = Url::parse(&format!("http://{host}/callback?{query}")) else {
            return Callback::Invalid;
        };
        let mut fields = std::collections::HashMap::new();
        for (key, value) in url.query_pairs() {
            if matches!(key.as_ref(), "state" | "code" | "error")
                && (value.is_empty()
                    || fields
                        .insert(key.into_owned(), value.into_owned())
                        .is_some())
            {
                return Callback::Invalid;
            }
        }
        if fields.get("state").map(String::as_str) != Some(state) {
            return Callback::Invalid;
        }
        return match (fields.remove("code"), fields.contains_key("error")) {
            (Some(code), false) => Callback::Code(code),
            (None, true) => Callback::Denied,
            _ => Callback::Invalid,
        };
    }
}

struct LoginAttempt<'a>(&'a GoogleAuth);

impl Drop for LoginAttempt<'_> {
    fn drop(&mut self) {
        if let Ok(mut sender) = self.0.cancel_login.lock() {
            sender.take();
        }
        self.0.signing_in.store(false, Ordering::Release);
    }
}

async fn wait_for_callback(
    listener: TcpListener,
    host: &str,
    state: &str,
    lang: &str,
    cancelled: oneshot::Receiver<()>,
) -> Result<(TcpStream, Option<String>)> {
    tokio::select! {
        biased;
        _ = cancelled => Err(ErrorKey::Cancelled.into()),
        callback = timeout(Duration::from_secs(180), async {
            loop {
                let (mut stream, _) = listener.accept().await.map_err(|_| ErrorKey::OAuthFailed)?;
                match timeout(Duration::from_secs(2), read_callback(&mut stream, host, state)).await {
                    Ok(Callback::Code(code)) => return Ok::<_, ErrorKey>((stream, Some(code))),
                    Ok(Callback::Denied) => return Ok((stream, None)),
                    Ok(Callback::Unrelated) => reply(&mut stream, lang, "404 Not Found", false).await,
                    _ => reply(&mut stream, lang, "400 Bad Request", false).await,
                }
            }
        }) => Ok(callback.map_err(|_| ErrorKey::Timeout)??),
    }
}

async fn complete_login(
    window: &Services,
    auth: &GoogleAuth,
    lang: &str,
    cancelled: oneshot::Receiver<()>,
) -> Result<AuthState> {
    let (id, secret) = configured()?;
    let verifier = random::<64>()?;
    let state = random::<32>()?;
    let challenge = pkce_challenge(&verifier);
    let listener = TcpListener::bind("127.0.0.1:0")
        .await
        .map_err(|_| ErrorKey::OAuthFailed)?;
    let host = listener
        .local_addr()
        .map_err(|_| ErrorKey::OAuthFailed)?
        .to_string();
    let redirect = format!("http://{host}/callback");
    let mut url = Url::parse("https://accounts.google.com/o/oauth2/v2/auth")
        .map_err(|_| ErrorKey::Internal)?;
    url.query_pairs_mut().extend_pairs([
        ("client_id", id.as_str()),
        ("redirect_uri", &redirect),
        ("response_type", "code"),
        ("scope", SCOPE),
        ("code_challenge", &challenge),
        ("code_challenge_method", "S256"),
        ("state", &state),
        ("access_type", "offline"),
        ("prompt", "consent"),
        ("hl", lang),
    ]);
    open::that_detached(url.as_str()).map_err(|_| ErrorKey::OAuthFailed)?;
    let (mut stream, code) = wait_for_callback(listener, &host, &state, lang, cancelled).await?;
    auth.cancel_login
        .lock()
        .map_err(|_| ErrorKey::Internal)?
        .take();
    let result = async {
        let code = code.ok_or(ErrorKey::Cancelled)?;
        let client = cloud::client(30)?;
        let response = client
            .post(TOKEN)
            .form(&[
                ("grant_type", "authorization_code"),
                ("code", &code),
                ("code_verifier", &verifier),
                ("redirect_uri", &redirect),
                ("client_id", &id),
                ("client_secret", &secret),
            ])
            .send()
            .await
            .map_err(cloud::network)?;
        cloud::status(&response).map_err(|_| ErrorKey::OAuthFailed)?;
        let token: TokenResponse = cloud::json(response, 65536).await?;
        let expires_at = expiry(&token)?;
        let response = client
            .get("https://www.googleapis.com/oauth2/v3/userinfo")
            .bearer_auth(&token.access_token)
            .send()
            .await
            .map_err(cloud::network)?;
        cloud::status(&response).map_err(|_| ErrorKey::OAuthFailed)?;
        let mut profile: Profile = cloud::json(response, 65536).await?;
        if profile.sub.is_empty() || profile.email.is_empty() || !profile.email_verified {
            return Err(ErrorKey::InvalidResponse.into());
        }
        profile.picture = profile.picture.filter(|picture| {
            Url::parse(picture).is_ok_and(|url| {
                url.scheme() == "https"
                    && url
                        .host_str()
                        .is_some_and(|host| host.ends_with(".googleusercontent.com"))
                    && url.username().is_empty()
                    && url.password().is_none()
            })
        });
        let _refresh = auth.refresh.lock().await;
        let previous = read_tokens()?;
        let refresh_token = token
            .refresh_token
            .filter(|token| !token.is_empty())
            .or_else(|| {
                previous
                    .as_ref()
                    .filter(|old| old.profile.sub == profile.sub)
                    .map(|old| old.refresh_token.clone())
            })
            .ok_or(ErrorKey::OAuthFailed)?;
        let sub = profile.sub.clone();
        let gemini_scope_v2 = has_gemini_scope(token.scope.as_deref());
        #[cfg(debug_assertions)]
        eprintln!(
            "loopin_auth_scopes stage=login drive=true gemini={} scopes={}",
            gemini_scope_v2,
            token.scope.as_deref().unwrap_or("-")
        );
        let credentials = Credentials {
            access_token: token.access_token,
            refresh_token,
            expires_at,
            last_active_at: Some(Utc::now().timestamp()),
            drive_scope_v2: true,
            gemini_scope_v2,
            profile,
        };
        write_tokens(&credentials)?;
        let bound = window.db().run(move |db, _| bind_account(db, &sub)).await;
        if let Err(error) = bound {
            match previous {
                Some(previous) => write_tokens(&previous)?,
                None => clear_tokens()?,
            }
            return Err(error);
        }
        auth.expired.store(false, Ordering::Release);
        auth.validated.store(true, Ordering::Release);
        Ok(signed_in(&credentials))
    }
    .await;
    reply(
        &mut stream,
        lang,
        if result.is_ok() {
            "200 OK"
        } else {
            "400 Bad Request"
        },
        result.is_ok(),
    )
    .await;
    result
}

pub fn bind_account(db: &mut rusqlite::Connection, subject: &str) -> Result<()> {
    let tx = db.transaction()?;
    let owner: Option<String> = tx
        .query_row(
            "SELECT account_sub FROM drive_account WHERE singleton=1",
            [],
            |row| row.get(0),
        )
        .optional()?;
    if owner.as_deref() != Some(subject) {
        tx.execute("UPDATE meetings SET drive_folder_id=NULL, drive_meta_file_id=NULL, drive_media_file_id=NULL, last_synced_at=NULL, sync_status='local_only'", [])?;
        tx.execute("INSERT INTO drive_account (singleton, account_sub, root_folder_id, target_folder_id, target_folder_name) VALUES (1, ?1, NULL, NULL, NULL) ON CONFLICT(singleton) DO UPDATE SET account_sub=?1, root_folder_id=NULL, target_folder_id=NULL, target_folder_name=NULL", params![subject])?;
        tx.execute(
            "DELETE FROM app_settings WHERE key='drive_root_folder_id'",
            [],
        )?;
    }
    tx.commit()?;
    Ok(())
}

pub async fn google_login(window: Services, input: Option<serde_json::Value>) -> Result<AuthState> {
    let input: GoogleLoginInput =
        serde_json::from_value(input.unwrap_or_default()).map_err(|_| ErrorKey::InvalidInput)?;
    let auth = window.auth();
    let _operation = auth.operation.try_lock().map_err(|_| ErrorKey::Busy)?;
    let (sender, cancelled) = oneshot::channel();
    *auth.cancel_login.lock().map_err(|_| ErrorKey::Internal)? = Some(sender);
    auth.signing_in.store(true, Ordering::Release);
    let attempt = LoginAttempt(&auth);
    emit(&window, &AuthState::SigningIn);
    let lang = match input.ui_lang {
        UiLanguage::Vi => "vi",
        UiLanguage::En => "en",
        UiLanguage::Ja => "ja",
    };
    let result = complete_login(&window, &auth, lang, cancelled).await;
    drop(attempt);
    let _refresh = auth.refresh.lock().await;
    if let Ok(state) = auth.state(&window) {
        emit(&window, &state);
    }
    result
}

pub fn google_cancel_login(window: Services) -> Result<()> {
    let auth = window.auth();
    if let Some(sender) = auth
        .cancel_login
        .lock()
        .map_err(|_| ErrorKey::Internal)?
        .take()
    {
        let _ = sender.send(());
    }
    Ok(())
}

pub async fn google_get_auth_state(window: Services) -> Result<AuthState> {
    let auth = window.auth();
    if auth.signing_in.load(Ordering::Acquire) {
        return Ok(AuthState::SigningIn);
    }
    let _refresh = auth.refresh.lock().await;
    if let Some(tokens) = auth.active_tokens(&window)? {
        let subject = tokens.profile.sub;
        // Validate stored credentials on first app entry, even if the access token
        // has time left. Later checks refresh only when the access token is due.
        // Offline use keeps the cached account until Google can be reached again.
        let unvalidated =
            (!auth.validated.load(Ordering::Acquire)).then_some(tokens.access_token.as_str());
        if let Err(error) = auth
            .get_valid_token_locked(&window, &cloud::client(10)?, unvalidated, false)
            .await
        {
            if auth.expired.load(Ordering::Acquire) {
                return auth.state(&window);
            }
            if !error.is_network() {
                return Err(error);
            }
        }
        window
            .db()
            .run(move |db, _| bind_account(db, &subject))
            .await?;
    }
    auth.state(&window)
}

pub async fn google_logout(window: Services) -> Result<AuthState> {
    let auth = window.auth();
    let _operation = auth.operation.try_lock().map_err(|_| ErrorKey::Busy)?;
    let _refresh = auth.refresh.lock().await;
    let tokens = read_tokens().ok().flatten();
    clear_tokens()?;
    auth.expired.store(false, Ordering::Release);
    auth.validated.store(false, Ordering::Release);
    let state = AuthState::SignedOut { reason: None };
    emit(&window, &state);
    if let Some(tokens) = tokens {
        if let Ok(client) = cloud::client(5) {
            let _ = client
                .post("https://oauth2.googleapis.com/revoke")
                .form(&[("token", tokens.refresh_token)])
                .send()
                .await;
        }
    }
    Ok(state)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn session_expires_after_thirty_days_without_activity() {
        let last_active = 1_700_000_000;
        let deadline = last_active + SESSION_IDLE_SECONDS;
        assert!(!session_expired(None, deadline));
        assert!(!session_expired(Some(last_active), deadline - 1));
        assert!(session_expired(Some(last_active), deadline));
        assert!(session_expired(Some(last_active), deadline + 1));
        let next_activity = last_active + 20 * 24 * 60 * 60;
        assert!(!session_expired(Some(next_activity), deadline));
        assert!(session_expired(
            Some(next_activity),
            next_activity + SESSION_IDLE_SECONDS
        ));
    }

    #[tokio::test]
    async fn cancelling_sign_in_closes_the_loopback_listener() {
        let listener = TcpListener::bind("127.0.0.1:0").await.unwrap();
        let address = listener.local_addr().unwrap();
        let (cancel, cancelled) = oneshot::channel();
        cancel.send(()).unwrap();
        let error = wait_for_callback(
            listener,
            &address.to_string(),
            "test-state",
            "en",
            cancelled,
        )
        .await
        .unwrap_err();
        assert_eq!(serde_json::json!(error)["messageKey"], "cancelled");
        assert!(TcpStream::connect(address).await.is_err());
    }

    async fn callback(path: &str, host_override: Option<&str>) -> Callback {
        let listener = TcpListener::bind("127.0.0.1:0").await.unwrap();
        let address = listener.local_addr().unwrap();
        let host = address.to_string();
        let mut client = TcpStream::connect(address).await.unwrap();
        let (mut stream, _) = listener.accept().await.unwrap();
        client
            .write_all(
                format!(
                    "GET {path} HTTP/1.1\r\nHost: {}\r\n\r\n",
                    host_override.unwrap_or(&host)
                )
                .as_bytes(),
            )
            .await
            .unwrap();
        read_callback(&mut stream, &host, "expected").await
    }

    #[tokio::test]
    async fn callback_validates_route_host_and_unique_state() {
        assert!(
            matches!(callback("/callback?code=abc&state=expected", None).await, Callback::Code(code) if code == "abc")
        );
        assert!(matches!(
            callback("/callback?error=access_denied&state=expected", None).await,
            Callback::Denied
        ));
        assert!(matches!(
            callback("/callback?code=abc&state=wrong", None).await,
            Callback::Invalid
        ));
        assert!(matches!(
            callback("/callback?error=access_denied&state=wrong", None).await,
            Callback::Invalid
        ));
        assert!(matches!(
            callback("/callback?code=abc&state=expected&state=expected", None).await,
            Callback::Invalid
        ));
        assert!(matches!(
            callback("/callback?code=abc&state=expected", Some("example.org")).await,
            Callback::Invalid
        ));
        assert!(matches!(
            callback("/favicon.ico", None).await,
            Callback::Unrelated
        ));
    }

    #[test]
    fn pkce_matches_rfc_7636_appendix_b() {
        let challenge = pkce_challenge("dBjftJeZ4CVP-mB92K27uhbUJU1p1r_wW1gFWFOEjXk");
        assert_eq!(challenge, "E9Melhoa2OwvFrEMTJguCHaoeK1t8URWbuGJSstw-cM");
        assert!(!challenge.contains('='));
    }

    #[tokio::test]
    async fn callback_renders_localized_utf8_html() {
        let listener = TcpListener::bind("127.0.0.1:0").await.unwrap();
        for (locale, success, error) in [
            ("vi", "Đăng nhập thành công", "Không thể hoàn tất đăng nhập"),
            ("en", "Sign-in successful", "Sign-in could not be completed"),
            ("ja", "ログイン完了", "ログインを完了できませんでした"),
        ] {
            for (ok, text, status) in [(true, success, "200 OK"), (false, error, "400 Bad Request")]
            {
                let mut client = TcpStream::connect(listener.local_addr().unwrap())
                    .await
                    .unwrap();
                let (mut server, _) = listener.accept().await.unwrap();
                reply(&mut server, locale, status, ok).await;
                drop(server);
                let mut response = Vec::new();
                client.read_to_end(&mut response).await.unwrap();
                let response = String::from_utf8(response).unwrap();
                let (headers, html) = response.split_once("\r\n\r\n").unwrap();
                assert!(headers.starts_with(&format!("HTTP/1.1 {status}\r\n")));
                assert!(headers.contains("Content-Type: text/html; charset=utf-8"));
                assert!(headers.contains(&format!("Content-Length: {}", html.len())));
                assert!(html.starts_with(&format!("<!doctype html><html lang=\"{locale}\">")));
                assert!(html.contains(text), "{locale} {status}");
            }
        }
    }

    #[test]
    fn detects_gemini_oauth_scopes() {
        assert!(has_gemini_scope(Some(
            "https://www.googleapis.com/auth/drive https://www.googleapis.com/auth/generative-language.retriever"
        )));
        assert!(has_gemini_scope(Some(
            "https://www.googleapis.com/auth/drive https://www.googleapis.com/auth/generative-language.retriever https://www.googleapis.com/auth/cloud-platform"
        )));
        assert!(has_gemini_scope(Some(
            "https://www.googleapis.com/auth/drive https://www.googleapis.com/auth/generative-language"
        )));
        assert!(!has_gemini_scope(Some(
            "openid email https://www.googleapis.com/auth/drive https://www.googleapis.com/auth/cloud-platform"
        )));
        assert!(!has_gemini_scope(Some(
            "openid email https://www.googleapis.com/auth/drive"
        )));
        assert!(has_gemini_scope(None));
    }

    #[test]
    fn resolve_env_value_trims_whitespace_and_newlines() {
        assert_eq!(
            resolve_env_value(Some("  id-123.apps.googleusercontent.com\r\n "), None).as_deref(),
            Some("id-123.apps.googleusercontent.com")
        );
        assert_eq!(
            resolve_env_value(Some(" \n\t "), Some("  runtime-secret\n".to_string())).as_deref(),
            Some("runtime-secret")
        );
        assert_eq!(resolve_env_value(None, Some("  \r\n ".to_string())), None);
        assert_eq!(resolve_env_value(None, None), None);
    }
}
