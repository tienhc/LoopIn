use crate::{
    cloud,
    db::{self, phase5, validation as valid, Database},
    google_auth::{bind_account, GoogleAuth},
    ipc::*,
    names,
};
use reqwest::{Client, Method, RequestBuilder, Response, StatusCode, Url};
use rusqlite::{params, OptionalExtension};
use serde::{Deserialize, Serialize};
use serde_json::{json, Value};
use sha2::{Digest, Sha256};
use std::{
    path::{Path, PathBuf},
    time::Duration,
};
use tauri::{Emitter, Manager, WebviewWindow};
use tokio::{
    fs::File,
    io::{AsyncReadExt, AsyncSeekExt, AsyncWriteExt},
};
use uuid::Uuid;

const API: &str = "https://www.googleapis.com/drive/v3/files";
const UPLOAD: &str = "https://www.googleapis.com/upload/drive/v3/files";
const FOLDER: &str = "application/vnd.google-apps.folder";
const ROOT: &str = "MeetLite_Data";
const FIELDS: &str = "id,name,mimeType,size,sha256Checksum,parents,trashed,appProperties";
const CHUNK: usize = 4 * 1024 * 1024;
const METADATA_MAX: usize = 32 * 1024 * 1024;

#[derive(Debug, Deserialize)]
#[serde(rename_all = "camelCase")]
struct DriveFile {
    id: String,
    name: String,
    mime_type: String,
    size: Option<String>,
    sha256_checksum: Option<String>,
    #[serde(default)]
    parents: Vec<String>,
    #[serde(default)]
    trashed: bool,
    #[serde(default)]
    app_properties: std::collections::HashMap<String, String>,
}

impl DriveFile {
    fn matches(&self, parent: &str, role: &str, key: Option<&str>) -> bool {
        safe_id(&self.id)
            && !self.trashed
            && (parent == "root" || self.parents.iter().any(|id| id == parent))
            && self.app_properties.get("meetliteRole").map(String::as_str) == Some(role)
            && self.app_properties.get("meetliteId").map(String::as_str) == key
    }

    fn checksum_matches(&self, size: u64, sha: &str) -> bool {
        self.size.as_deref().and_then(|value| value.parse().ok()) == Some(size)
            && self.sha256_checksum.as_deref() == Some(sha)
    }
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct FileList {
    files: Vec<DriveFile>,
    next_page_token: Option<String>,
}

#[derive(Serialize, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
struct Bundle {
    schema_version: u32,
    meeting: BundleMeeting,
    transcript_segments: Vec<TranscriptSegment>,
    bookmarks: Vec<Bookmark>,
    action_items: Vec<ActionItem>,
    media: Option<RemoteMedia>,
}

#[derive(Serialize, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
struct BundleMeeting {
    id: String,
    title: String,
    created_at: Ms,
    updated_at: Ms,
    duration_ms: Ms,
    recording_mode: RecordingMode,
    spoken_language: SpokenLanguage,
    tags: Vec<String>,
    notes_markdown: String,
    ai_summary: Option<AiSummary>,
}

#[derive(Serialize, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
struct RemoteMedia {
    file_id: String,
    mime: MediaMime,
    size_bytes: u64,
    sha256: String,
}

#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
pub struct DriveSyncResult {
    meeting_id: String,
    status: SyncStatus,
    last_synced_at: Ms,
}

#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
pub struct DrivePullResult {
    restored_meeting_ids: Vec<String>,
    skipped_count: u32,
    failures: Vec<PullFailure>,
}

#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
struct PullFailure {
    drive_folder_id: String,
    error: IpcError,
}

#[derive(Clone, Serialize)]
#[serde(rename_all = "camelCase")]
struct Progress<'a> {
    meeting_id: &'a str,
    upload_id: Uuid,
    file: &'a str,
    phase: &'a str,
    uploaded_bytes: u64,
    acknowledged_bytes: u64,
    total_bytes: u64,
    percent: u64,
}

fn emit_progress(
    window: &WebviewWindow,
    key: &str,
    id: Uuid,
    file: &str,
    phase: &str,
    bytes: u64,
    total: u64,
) {
    let _ = window.emit_to(
        "main",
        "drive:upload-progress",
        Progress {
            meeting_id: key,
            upload_id: id,
            file,
            phase,
            uploaded_bytes: bytes,
            acknowledged_bytes: bytes,
            total_bytes: total,
            percent: bytes
                .saturating_mul(100)
                .checked_div(total)
                .unwrap_or(0)
                .min(100),
        },
    );
}

fn safe_id(id: &str) -> bool {
    !id.is_empty()
        && id.len() <= 256
        && id
            .bytes()
            .all(|b| b.is_ascii_alphanumeric() || matches!(b, b'_' | b'-'))
}

fn transient(status: StatusCode) -> bool {
    status.is_server_error()
        || matches!(
            status,
            StatusCode::TOO_MANY_REQUESTS | StatusCode::REQUEST_TIMEOUT
        )
}

async fn backoff(attempt: u32) {
    tokio::time::sleep(Duration::from_millis(
        500 * (1 << attempt.min(4)) + rand::random_range(0..250),
    ))
    .await;
}

struct Drive<'a> {
    window: &'a WebviewWindow,
    auth: &'a GoogleAuth,
    client: Client,
}

impl<'a> Drive<'a> {
    async fn request(&self, build: impl Fn(&Client) -> RequestBuilder) -> Result<Response> {
        let (token, _) = self
            .auth
            .get_valid_access_token(self.window, &self.client, None)
            .await?;
        let response = build(&self.client)
            .bearer_auth(&token)
            .send()
            .await
            .map_err(cloud::network)?;
        if response.status() != StatusCode::UNAUTHORIZED {
            return Ok(response);
        }
        let (fresh, _) = self
            .auth
            .get_valid_access_token(self.window, &self.client, Some(&token))
            .await?;
        let response = build(&self.client)
            .bearer_auth(&fresh)
            .send()
            .await
            .map_err(cloud::network)?;
        if response.status() == StatusCode::UNAUTHORIZED {
            self.auth.reject_access_token(self.window, &fresh).await?;
            return Err(ErrorKey::ReauthRequired.into());
        }
        Ok(response)
    }

    async fn retry(&self, build: impl Fn(&Client) -> RequestBuilder) -> Result<Response> {
        for attempt in 0..=4 {
            match self.request(&build).await {
                Ok(response) if transient(response.status()) && attempt < 4 => {}
                Err(error) if error.is_network() && attempt < 4 => {}
                result => return result,
            }
            backoff(attempt).await;
        }
        unreachable!()
    }

    async fn get(&self, id: &str) -> Result<Option<DriveFile>> {
        if !safe_id(id) {
            return Ok(None);
        }
        let response = self
            .retry(|client| {
                client
                    .get(format!("{API}/{id}"))
                    .query(&[("fields", FIELDS)])
            })
            .await?;
        if response.status() == StatusCode::NOT_FOUND {
            return Ok(None);
        }
        cloud::status(&response)?;
        Ok(Some(cloud::json(response, 65536).await?))
    }

    async fn list(&self, filter: &str) -> Result<Vec<DriveFile>> {
        let mut files = Vec::new();
        let mut page = None::<String>;
        let mut seen = std::collections::HashSet::new();
        loop {
            let response = self
                .retry(|client| {
                    let request = client.get(API).query(&[
                        ("q", filter),
                        ("fields", &format!("nextPageToken,files({FIELDS})")),
                        ("pageSize", "100"),
                        ("spaces", "drive"),
                    ]);
                    if let Some(page) = &page {
                        request.query(&[("pageToken", page)])
                    } else {
                        request
                    }
                })
                .await?;
            cloud::status(&response)?;
            let result: FileList = cloud::json(response, 2 * 1024 * 1024).await?;
            files.extend(result.files);
            let Some(next) = result.next_page_token else {
                break;
            };
            if !seen.insert(next.clone()) {
                return Err(ErrorKey::InvalidResponse.into());
            }
            page = Some(next);
        }
        files.sort_by(|left, right| left.id.cmp(&right.id));
        Ok(files)
    }

    async fn children(
        &self,
        parent: &str,
        role: &str,
        key: Option<&str>,
        mime: Option<&str>,
    ) -> Result<Vec<DriveFile>> {
        if !safe_id(parent) || key.is_some_and(|id| !safe_id(id)) {
            return Err(ErrorKey::InvalidRestore.into());
        }
        let mut filter = format!("'{parent}' in parents and trashed = false and appProperties has {{ key='meetliteRole' and value='{role}' }}");
        if let Some(key) = key {
            filter.push_str(&format!(
                " and appProperties has {{ key='meetliteId' and value='{key}' }}"
            ));
        }
        if let Some(mime) = mime {
            filter.push_str(&format!(" and mimeType = '{mime}'"));
        }
        Ok(self
            .list(&filter)
            .await?
            .into_iter()
            .filter(|file| {
                if role == "meeting" && key.is_none() {
                    let key = file.app_properties.get("meetliteId").map(String::as_str);
                    key.is_some_and(|key| valid::id(key).is_ok()) && file.matches(parent, role, key)
                } else {
                    file.matches(parent, role, key)
                }
            })
            .filter(|file| mime.is_none_or(|mime| file.mime_type == mime))
            .collect())
    }

    async fn reserve_id(&self) -> Result<String> {
        let response = self
            .retry(|client| {
                client
                    .get(format!("{API}/generateIds"))
                    .query(&[("count", "1"), ("space", "drive")])
            })
            .await?;
        cloud::status(&response)?;
        let value: Value = cloud::json(response, 65536).await?;
        value
            .pointer("/ids/0")
            .and_then(Value::as_str)
            .filter(|value| safe_id(value))
            .map(str::to_owned)
            .ok_or(ErrorKey::InvalidResponse.into())
    }

    async fn folder(
        &self,
        parent: &str,
        role: &str,
        key: Option<&str>,
        name: &str,
        existing: Option<DriveFile>,
    ) -> Result<DriveFile> {
        if let Some(file) = existing {
            if file.name == name {
                return Ok(file);
            }
            let response = self
                .retry(|client| {
                    client
                        .patch(format!("{API}/{}", file.id))
                        .query(&[("fields", FIELDS)])
                        .json(&json!({"name": name}))
                })
                .await?;
            cloud::status(&response)?;
            return cloud::json(response, 65536).await;
        }
        let id = self.reserve_id().await?;
        let body = properties(name, FOLDER, parent, role, key, Some(&id));
        let response = self
            .retry(|client| client.post(API).query(&[("fields", FIELDS)]).json(&body))
            .await?;
        if response.status() == StatusCode::CONFLICT {
            return self
                .get(&id)
                .await?
                .filter(|file| file.matches(parent, role, key) && file.mime_type == FOLDER)
                .ok_or(ErrorKey::Conflict.into());
        }
        cloud::status(&response)?;
        cloud::json(response, 65536).await
    }

    async fn root(&self, db: &Database) -> Result<String> {
        let (_, sub) = self
            .auth
            .get_valid_access_token(self.window, &self.client, None)
            .await?;
        let cached = db.run(move |db, _| {
            bind_account(db, &sub)?;
            Ok(db.query_row("SELECT json_extract(value, '$') FROM app_settings WHERE key='drive_root_folder_id'",
                [], |row| row.get::<_, String>(0)).optional()?)
        }).await?;
        let mut candidates = self.children("root", "root", None, Some(FOLDER)).await?;
        let existing = cached
            .as_ref()
            .and_then(|cached| candidates.iter().position(|file| &file.id == cached))
            .map(|index| candidates.remove(index))
            .or_else(|| candidates.into_iter().next());
        let folder = self.folder("root", "root", None, ROOT, existing).await?;
        let id = folder.id.clone();
        db.run(move |db, _| {
            db.execute(
                "INSERT INTO app_settings VALUES ('drive_root_folder_id', json_quote(?1))
                ON CONFLICT(key) DO UPDATE SET value=excluded.value",
                [&id],
            )?;
            Ok(())
        })
        .await?;
        Ok(folder.id)
    }

    async fn metadata(&self, parent: &str, key: &str, body: Vec<u8>) -> Result<String> {
        if body.len() > METADATA_MAX {
            return Err(IpcError::limit(METADATA_MAX as u64));
        }
        let existing = self
            .children(parent, "metadata", Some(key), Some("application/json"))
            .await?
            .into_iter()
            .next();
        let (id, method, url, metadata) = match existing {
            Some(file) => (
                file.id.clone(),
                Method::PATCH,
                format!("{UPLOAD}/{}", file.id),
                json!({"name": "meeting.json"}),
            ),
            None => {
                let id = self.reserve_id().await?;
                let meta = properties(
                    "meeting.json",
                    "application/json",
                    parent,
                    "metadata",
                    Some(key),
                    Some(&id),
                );
                (id, Method::POST, UPLOAD.to_owned(), meta)
            }
        };
        let boundary = format!("meetlite-{}", Uuid::new_v4());
        let mut multipart = format!("--{boundary}\r\nContent-Type: application/json; charset=UTF-8\r\n\r\n{metadata}\r\n--{boundary}\r\nContent-Type: application/json; charset=UTF-8\r\n\r\n").into_bytes();
        multipart.extend_from_slice(&body);
        multipart.extend_from_slice(format!("\r\n--{boundary}--\r\n").as_bytes());
        let response = self
            .retry(|client| {
                client
                    .request(method.clone(), &url)
                    .query(&[("uploadType", "multipart"), ("fields", FIELDS)])
                    .header(
                        "Content-Type",
                        format!("multipart/related; boundary={boundary}"),
                    )
                    .body(multipart.clone())
            })
            .await?;
        let digest = format!("{:x}", Sha256::digest(&body));
        let file = if response.status() == StatusCode::CONFLICT {
            self.get(&id).await?.ok_or(ErrorKey::Conflict)?
        } else {
            cloud::status(&response)?;
            cloud::json(response, 65536).await?
        };
        if file.id != id
            || !file.matches(parent, "metadata", Some(key))
            || !file.checksum_matches(body.len() as u64, &digest)
        {
            return Err(ErrorKey::InvalidResponse.into());
        }
        Ok(id)
    }

    async fn media(&self, parent: &str, key: &str, media: &Media) -> Result<RemoteMedia> {
        let path = media.playback_path.as_ref().ok_or(ErrorKey::NotFound)?;
        let mut file = File::open(path).await.map_err(|_| ErrorKey::DiskIo)?;
        let size = file.metadata().await.map_err(|_| ErrorKey::DiskIo)?.len();
        valid::ms(size)?;
        if size == 0 {
            return Err(ErrorKey::UnsupportedMedia.into());
        }
        let mut hash = Sha256::new();
        let mut buffer = vec![0; CHUNK];
        loop {
            let count = file.read(&mut buffer).await.map_err(|_| ErrorKey::DiskIo)?;
            if count == 0 {
                break;
            }
            hash.update(&buffer[..count]);
        }
        let sha256 = format!("{:x}", hash.finalize());
        let mime = valid::enum_text(media.mime);
        let name = format!("recording.{}", db::media::extension(media.mime));
        let existing = self
            .children(parent, "media", Some(key), None)
            .await?
            .into_iter()
            .next();
        if let Some(existing) = &existing {
            if existing.mime_type == mime && existing.checksum_matches(size, &sha256) {
                return Ok(RemoteMedia {
                    file_id: existing.id.clone(),
                    mime: media.mime,
                    size_bytes: size,
                    sha256,
                });
            }
        }
        let id = match &existing {
            Some(file) => file.id.clone(),
            None => self.reserve_id().await?,
        };
        let mut updating = existing.is_some();
        for restart in 0..=2 {
            let (method, url, metadata) = if updating {
                (
                    Method::PATCH,
                    format!("{UPLOAD}/{id}"),
                    json!({"name": name, "mimeType": mime}),
                )
            } else {
                (
                    Method::POST,
                    UPLOAD.into(),
                    properties(&name, &mime, parent, "media", Some(key), Some(&id)),
                )
            };
            let response = self
                .retry(|client| {
                    client
                        .request(method.clone(), &url)
                        .query(&[("uploadType", "resumable"), ("fields", FIELDS)])
                        .header("X-Upload-Content-Type", &mime)
                        .header("X-Upload-Content-Length", size)
                        .json(&metadata)
                })
                .await?;
            if response.status() == StatusCode::CONFLICT && !updating {
                let remote = self
                    .get(&id)
                    .await?
                    .filter(|file| file.matches(parent, "media", Some(key)))
                    .ok_or(ErrorKey::Conflict)?;
                if remote.mime_type == mime && remote.checksum_matches(size, &sha256) {
                    break;
                }
                updating = true;
                if restart == 2 {
                    return Err(ErrorKey::Conflict.into());
                }
                continue;
            }
            cloud::status(&response)?;
            let session = response
                .headers()
                .get("location")
                .and_then(|value| value.to_str().ok())
                .and_then(|value| Url::parse(value).ok())
                .filter(|url| {
                    url.scheme() == "https"
                        && url.host_str() == Some("www.googleapis.com")
                        && url.port().is_none()
                        && url.username().is_empty()
                        && url.password().is_none()
                        && url.path().starts_with("/upload/drive/v3/files")
                        && url.fragment().is_none()
                })
                .ok_or(ErrorKey::InvalidResponse)?;
            let upload_id = Uuid::new_v4();
            emit_progress(self.window, key, upload_id, "media", "uploading", 0, size);
            let transfer = self
                .upload_chunks(&session, &mut file, key, upload_id, size, &mime)
                .await;
            if let Ok(remote) = transfer {
                if remote.id != id
                    || !remote.matches(parent, "media", Some(key))
                    || remote.mime_type != mime
                    || !remote.checksum_matches(size, &sha256)
                {
                    emit_progress(self.window, key, upload_id, "media", "error", 0, size);
                    return Err(ErrorKey::InvalidResponse.into());
                }
                emit_progress(self.window, key, upload_id, "media", "complete", size, size);
                break;
            }
            let error = transfer.unwrap_err();
            emit_progress(self.window, key, upload_id, "media", "error", 0, size);
            if !error.is_not_found() || restart == 2 {
                return Err(error);
            }
            if let Some(remote) = self
                .get(&id)
                .await?
                .filter(|file| file.matches(parent, "media", Some(key)))
            {
                if remote.mime_type == mime && remote.checksum_matches(size, &sha256) {
                    break;
                }
                updating = true;
            }
        }
        Ok(RemoteMedia {
            file_id: id,
            mime: media.mime,
            size_bytes: size,
            sha256,
        })
    }

    async fn upload_chunks(
        &self,
        url: &Url,
        file: &mut File,
        key: &str,
        upload_id: Uuid,
        size: u64,
        mime: &str,
    ) -> Result<DriveFile> {
        let mut offset = 0;
        let mut failures = 0;
        let mut probe = false;
        let mut max_sent = 0;
        loop {
            let (range, data) = if probe {
                (format!("bytes */{size}"), Vec::new())
            } else {
                let (count, range) = upload_chunk(offset, size);
                let mut data = vec![0; count];
                file.seek(std::io::SeekFrom::Start(offset))
                    .await
                    .map_err(|_| ErrorKey::DiskIo)?;
                file.read_exact(&mut data)
                    .await
                    .map_err(|_| ErrorKey::DiskIo)?;
                max_sent = offset + count as u64;
                (range, data)
            };
            let response = self
                .request(|client| {
                    client
                        .put(url.clone())
                        .header("Content-Range", &range)
                        .header("Content-Length", data.len())
                        .header("Content-Type", mime)
                        .body(data.clone())
                })
                .await;
            let failed = match response {
                Ok(response) if matches!(response.status().as_u16(), 200 | 201) => {
                    return cloud::json(response, 65536).await
                }
                Ok(response) if response.status().as_u16() == 308 => {
                    let next = acknowledged(&response, size)?;
                    if next < offset || next > max_sent {
                        return Err(ErrorKey::InvalidResponse.into());
                    }
                    if next > offset {
                        offset = next;
                        failures = 0;
                        probe = offset == size;
                        emit_progress(
                            self.window,
                            key,
                            upload_id,
                            "media",
                            "uploading",
                            offset,
                            size,
                        );
                        continue;
                    }
                    probe = offset == size || !probe;
                    ErrorKey::Network.into()
                }
                Ok(response) => match cloud::status(&response) {
                    Err(error) if error.is_network() => {
                        probe = true;
                        error
                    }
                    Err(error) => return Err(error),
                    Ok(()) => return Err(ErrorKey::InvalidResponse.into()),
                },
                Err(error) if error.is_network() => {
                    probe = true;
                    error
                }
                Err(error) => return Err(error),
            };
            if failures == 5 {
                return Err(failed);
            }
            backoff(failures).await;
            failures += 1;
        }
    }
}

fn upload_chunk(offset: u64, size: u64) -> (usize, String) {
    let count = (size - offset).min(CHUNK as u64) as usize;
    (
        count,
        format!("bytes {offset}-{}/{size}", offset + count as u64 - 1),
    )
}

fn acknowledged(response: &Response, size: u64) -> Result<u64> {
    let Some(range) = response.headers().get("range") else {
        return Ok(0);
    };
    range
        .to_str()
        .ok()
        .and_then(|range| range.strip_prefix("bytes=0-"))
        .and_then(|last| last.parse::<u64>().ok())
        .filter(|last| *last < size)
        .map(|last| last + 1)
        .ok_or(ErrorKey::InvalidResponse.into())
}

fn properties(
    name: &str,
    mime: &str,
    parent: &str,
    role: &str,
    key: Option<&str>,
    id: Option<&str>,
) -> Value {
    let mut metadata = json!({"name": name, "mimeType": mime, "parents": [parent], "appProperties": {"meetliteRole": role}});
    if let Some(key) = key {
        metadata["appProperties"]["meetliteId"] = json!(key);
    }
    if let Some(id) = id {
        metadata["id"] = json!(id);
    }
    metadata
}

fn sync_event(window: &WebviewWindow, id: &str, status: SyncStatus) {
    let _ = window.emit_to(
        "main",
        "drive:sync-status",
        json!({"meetingId": id, "status": status}),
    );
}

async fn push(
    drive: &Drive<'_>,
    db: &Database,
    meeting: Meeting,
) -> Result<(String, String, Option<String>)> {
    let root = drive.root(db).await?;
    let card = meeting.card;
    let short = &card.id[..8];
    let title = names::sanitize_folder_name(&card.title);
    let name = format!("{}_{title}_{short}", names::meeting_date(card.created_at));
    let existing = drive
        .children(&root, "meeting", Some(&card.id), Some(FOLDER))
        .await?
        .into_iter()
        .next();
    let folder = drive
        .folder(&root, "meeting", Some(&card.id), &name, existing)
        .await?;
    let media = match &meeting.media {
        Some(media) => Some(drive.media(&folder.id, &card.id, media).await?),
        None => None,
    };
    let bundle = Bundle {
        schema_version: 1,
        meeting: BundleMeeting {
            id: card.id.clone(),
            title: card.title,
            created_at: card.created_at,
            updated_at: card.updated_at,
            duration_ms: card.duration_ms,
            recording_mode: card.recording_mode,
            spoken_language: card.spoken_language,
            tags: card.tags,
            notes_markdown: meeting.notes_markdown,
            ai_summary: meeting.ai_summary,
        },
        transcript_segments: meeting.transcript_segments,
        bookmarks: meeting.bookmarks,
        action_items: meeting.action_items,
        media,
    };
    let upload_id = Uuid::new_v4();
    let body = serde_json::to_vec(&bundle).map_err(|_| ErrorKey::Internal)?;
    let total = body.len() as u64;
    emit_progress(
        drive.window,
        &card.id,
        upload_id,
        "metadata",
        "uploading",
        0,
        total,
    );
    let metadata = drive.metadata(&folder.id, &card.id, body).await;
    let (phase, uploaded) = if metadata.is_ok() {
        ("complete", total)
    } else {
        ("error", 0)
    };
    emit_progress(
        drive.window,
        &card.id,
        upload_id,
        "metadata",
        phase,
        uploaded,
        total,
    );
    let metadata = metadata?;
    Ok((folder.id, metadata, bundle.media.map(|media| media.file_id)))
}

#[tauri::command]
pub async fn drive_sync_meeting(
    window: WebviewWindow,
    input: Option<Value>,
) -> Result<DriveSyncResult> {
    check_window(&window)?;
    let input: MeetingRef =
        serde_json::from_value(input.unwrap_or_default()).map_err(|_| ErrorKey::InvalidInput)?;
    valid::id(&input.meeting_id)?;
    let key = input.meeting_id;
    let auth = window.state::<GoogleAuth>();
    let _operation = auth.operation.try_lock().map_err(|_| ErrorKey::Busy)?;
    let drive = Drive {
        window: &window,
        auth: &auth,
        client: cloud::client(120)?,
    };
    let db = window.state::<Database>();
    // Bind the credential owner before changing any meeting sync status.
    let subject = auth.subject()?;
    let work_key = key.clone();
    let meeting = db
        .run(move |db, root| {
            bind_account(db, &subject)?;
            let tx = db.transaction()?;
            let meeting = db::snapshot(&tx, root, &work_key)?;
            let staging: bool = tx.query_row(
                "SELECT EXISTS(SELECT 1 FROM media_staging WHERE meeting_id=?1)",
                [&work_key],
                |row| row.get(0),
            )?;
            if staging {
                return Err(ErrorKey::Busy.into());
            }
            tx.execute(
                "UPDATE meetings SET sync_status='syncing' WHERE id=?1",
                [&work_key],
            )?;
            tx.commit()?;
            Ok(meeting)
        })
        .await?;
    sync_event(&window, &key, SyncStatus::Syncing);
    let updated = meeting.card.updated_at;
    let result = push(&drive, &db, meeting).await;
    let work_key = key.clone();
    let (status, synced_at, failure) = db.run(move |db, _| {
        let current: Option<i64> = db.query_row("SELECT updated_at FROM meetings WHERE id=?1", [&work_key], |row| row.get(0)).optional()?;
        if current != Some(updated as i64) {
            db.execute(
                "UPDATE meetings SET sync_status='local_only' WHERE id=?1 AND sync_status='syncing'",
                [&work_key],
            )?;
            return Ok((SyncStatus::LocalOnly, 0, Some(ErrorKey::Conflict.into())));
        }
        match result {
            Ok((folder, meta, media)) => {
                let now = chrono::Utc::now().timestamp_millis() as u64;
                db.execute("UPDATE meetings SET drive_folder_id=?2, drive_meta_file_id=?3, drive_media_file_id=?4,
                    last_synced_at=?5, sync_status='synced' WHERE id=?1", params![work_key, folder, meta, media, now as i64])?;
                Ok((SyncStatus::Synced, now, None))
            }
            Err(error) => {
                db.execute("UPDATE meetings SET sync_status='sync_error' WHERE id=?1", [&work_key])?;
                Ok((SyncStatus::SyncError, 0, Some(error)))
            }
        }
    }).await?;
    sync_event(&window, &key, status);
    if let Some(error) = failure {
        return Err(error);
    }
    Ok(DriveSyncResult {
        meeting_id: key,
        status,
        last_synced_at: synced_at,
    })
}

async fn download(
    drive: &Drive<'_>,
    root: &Path,
    meeting_id: &str,
    remote: &RemoteMedia,
) -> Result<tempfile::NamedTempFile> {
    let pending = tempfile::Builder::new()
        .prefix(&format!("restore-{}-", Uuid::new_v4()))
        .suffix(".part")
        .tempfile_in(root)
        .map_err(|_| ErrorKey::DiskIo)?;
    let mut output = File::from_std(pending.reopen().map_err(|_| ErrorKey::DiskIo)?);
    let mut response = drive
        .retry(|client| {
            client
                .get(format!("{API}/{}", remote.file_id))
                .query(&[("alt", "media")])
        })
        .await?;
    cloud::status(&response)?;
    if response
        .content_length()
        .is_some_and(|size| size != remote.size_bytes)
    {
        return Err(ErrorKey::InvalidRestore.into());
    }
    let mut received = 0;
    let mut hash = Sha256::new();
    let mut last_percent = 0;
    let progress = |received: u64| {
        let percent = received.saturating_mul(100) / remote.size_bytes;
        let _ = drive.window.emit_to(
            "main",
            "drive:download-progress",
            json!({
                "meetingId": meeting_id, "downloadedBytes": received,
                "totalBytes": remote.size_bytes, "percent": percent,
            }),
        );
        percent
    };
    progress(0);
    while let Some(chunk) = response.chunk().await.map_err(cloud::network)? {
        received += chunk.len() as u64;
        if received > remote.size_bytes {
            return Err(ErrorKey::InvalidRestore.into());
        }
        hash.update(&chunk);
        output
            .write_all(&chunk)
            .await
            .map_err(|_| ErrorKey::DiskIo)?;
        if received.saturating_mul(100) / remote.size_bytes > last_percent {
            last_percent = progress(received);
        }
    }
    output.sync_all().await.map_err(|_| ErrorKey::DiskIo)?;
    drop(output);
    if received != remote.size_bytes || format!("{:x}", hash.finalize()) != remote.sha256 {
        return Err(ErrorKey::InvalidRestore.into());
    }
    Ok(pending)
}

fn validate_bundle(bundle: &Bundle, key: &str) -> Result<()> {
    let meeting = &bundle.meeting;
    if bundle.schema_version != 1 || meeting.id != key || meeting.updated_at < meeting.created_at {
        return Err(ErrorKey::InvalidRestore.into());
    }
    valid::id(key)?;
    valid::text_len(meeting.title.trim(), 1, 256)?;
    for time in [meeting.created_at, meeting.updated_at, meeting.duration_ms] {
        valid::ms(time)?;
    }
    valid::notes(&meeting.notes_markdown)?;
    if valid::normalize_tags(meeting.tags.clone())? != meeting.tags {
        return Err(ErrorKey::InvalidRestore.into());
    }
    if let Some(summary) = &meeting.ai_summary {
        phase5::validate_summary(summary)?;
    }
    match (&bundle.media, meeting.recording_mode) {
        (None, RecordingMode::None) if meeting.duration_ms == 0 => {}
        (Some(media), mode) => {
            let compatible = match mode {
                RecordingMode::Screen => media.mime == MediaMime::VideoWebm,
                RecordingMode::Wasapi => media.mime == MediaMime::AudioWav,
                RecordingMode::Import => media.mime != MediaMime::VideoWebm,
                RecordingMode::None => false,
            };
            if !compatible
                || !safe_id(&media.file_id)
                || media.size_bytes == 0
                || media.sha256.len() != 64
                || !media
                    .sha256
                    .bytes()
                    .all(|byte| byte.is_ascii_digit() || (b'a'..=b'f').contains(&byte))
            {
                return Err(ErrorKey::InvalidRestore.into());
            }
            valid::ms(media.size_bytes)?;
        }
        _ => return Err(ErrorKey::InvalidRestore.into()),
    }
    if bundle
        .transcript_segments
        .iter()
        .any(|item| item.meeting_id != key)
        || bundle.bookmarks.iter().any(|item| item.meeting_id != key)
        || bundle
            .action_items
            .iter()
            .any(|item| item.meeting_id != key)
    {
        return Err(ErrorKey::InvalidRestore.into());
    }
    Ok(())
}

fn insert_restore(
    db: &mut rusqlite::Connection,
    root: &Path,
    folder: String,
    meta: String,
    bundle: Bundle,
    pending: Option<tempfile::NamedTempFile>,
) -> Result<bool> {
    let meeting = bundle.meeting;
    // Keep an existing local copy, including edits made while the download was in flight.
    let exists: bool = db.query_row(
        "SELECT EXISTS(SELECT 1 FROM meetings WHERE id=?1)",
        [&meeting.id],
        |row| row.get(0),
    )?;
    if exists {
        return Ok(false);
    }
    let root = db::media::checked_root(root).map_err(|_| ErrorKey::DiskIo)?;
    let mut name = None;
    let mut mime = None;
    let mut media_id = None;
    if let Some(media) = &bundle.media {
        name = Some(format!(
            "{}.{}",
            Uuid::new_v4(),
            db::media::extension(media.mime)
        ));
        mime = Some(valid::enum_text(media.mime));
        media_id = Some(&media.file_id);
        // Commit the orphan cleanup before publishing; remove it with the attachment commit.
        db.execute("INSERT INTO media_cleanup VALUES (?1)", [&name])?;
    }
    let tx = db.transaction()?;
    tx.execute("INSERT INTO meetings (id,title,created_at,updated_at,duration_ms,recording_mode,media_path,media_mime,
        spoken_language,notes_markdown,ai_summary_json,tags_json,sync_status,drive_folder_id,drive_meta_file_id,drive_media_file_id,last_synced_at)
        VALUES (?1,?2,?3,?4,?5,?6,?7,?8,?9,?10,?11,?12,'synced',?13,?14,?15,?16)", params![
            meeting.id, meeting.title, meeting.created_at as i64, meeting.updated_at as i64, meeting.duration_ms as i64, valid::enum_text(meeting.recording_mode),
            name, mime, valid::enum_text(meeting.spoken_language), meeting.notes_markdown, meeting.ai_summary.as_ref().map(valid::json).transpose()?,
            valid::json(&meeting.tags)?, folder, meta, media_id, chrono::Utc::now().timestamp_millis()
        ])?;
    for segment in &bundle.transcript_segments {
        phase5::insert_segment(&tx, segment)?;
    }
    for action in &bundle.action_items {
        phase5::insert_action(&tx, action)?;
    }
    for bookmark in &bundle.bookmarks {
        valid::id(&bookmark.id)?;
        valid::ms(bookmark.timestamp_ms)?;
        valid::ms(bookmark.created_at)?;
        valid::optional_text(bookmark.label.as_deref(), 256)?;
        tx.execute(
            "INSERT INTO bookmarks VALUES (?1,?2,?3,?4,?5)",
            params![
                bookmark.id,
                bookmark.meeting_id,
                bookmark.timestamp_ms as i64,
                bookmark.label,
                bookmark.created_at as i64
            ],
        )?;
    }
    let published = if let (Some(pending), Some(name)) = (pending, &name) {
        tx.execute("DELETE FROM media_cleanup WHERE media_path=?1", [name])?;
        let destination = root.join(name);
        pending
            .persist_noclobber(&destination)
            .map_err(|_| ErrorKey::DiskIo)?;
        Some(destination)
    } else {
        None
    };
    if let Err(error) = tx.commit() {
        if let Some(path) = published {
            let _ = std::fs::remove_file(path);
        }
        return Err(error.into());
    }
    Ok(true)
}

async fn pull_folder(
    drive: &Drive<'_>,
    db: &Database,
    folder: DriveFile,
) -> Result<Option<String>> {
    let key = folder
        .app_properties
        .get("meetliteId")
        .cloned()
        .ok_or(ErrorKey::InvalidRestore)?;
    let meta = drive
        .children(&folder.id, "metadata", Some(&key), Some("application/json"))
        .await?
        .into_iter()
        .find(|file| file.name == "meeting.json")
        .ok_or(ErrorKey::InvalidRestore)?;
    let response = drive
        .retry(|client| {
            client
                .get(format!("{API}/{}", meta.id))
                .query(&[("alt", "media")])
        })
        .await?;
    cloud::status(&response)?;
    let bytes = cloud::bytes(response, METADATA_MAX).await?;
    let bundle: Bundle = serde_json::from_slice(&bytes).map_err(|_| ErrorKey::InvalidRestore)?;
    validate_bundle(&bundle, &key).map_err(|_| ErrorKey::InvalidRestore)?;
    let db_key = key.clone();
    let remote_revision = bundle.meeting.updated_at as i64;
    let (local_revision, root) = db
        .run(move |db, root| {
            let revision: Option<i64> = db
                .query_row(
                    "SELECT updated_at FROM meetings WHERE id=?1",
                    [&db_key],
                    |row| row.get(0),
                )
                .optional()?;
            Ok((revision, PathBuf::from(root)))
        })
        .await?;
    if local_revision.is_some_and(|revision| revision >= remote_revision) {
        return Ok(None);
    }
    // Restore is additive. A newer remote copy still leaves an existing local copy intact.
    if local_revision.is_some() {
        return Ok(None);
    }
    let pending = if let Some(remote) = &bundle.media {
        let mime = valid::enum_text(remote.mime);
        let matching = drive
            .children(&folder.id, "media", Some(&key), Some(&mime))
            .await?
            .into_iter()
            .any(|file| {
                file.id == remote.file_id
                    && file.name == format!("recording.{}", db::media::extension(remote.mime))
                    && file.checksum_matches(remote.size_bytes, &remote.sha256)
            });
        if !matching {
            return Err(ErrorKey::InvalidRestore.into());
        }
        let root = db::media::checked_root(&root).map_err(|_| ErrorKey::DiskIo)?;
        let file = download(drive, &root, &key, remote).await?;
        let (mime, size, saved_duration) =
            (remote.mime, remote.size_bytes, bundle.meeting.duration_ms);
        Some(
            tokio::task::spawn_blocking(move || -> Result<_> {
                let input = file.reopen().map_err(|_| ErrorKey::DiskIo)?;
                let duration = if mime == MediaMime::VideoWebm {
                    crate::recording::containers::validate_webm(input, size, &root)?
                } else {
                    crate::recording::containers::audio_duration(input, mime)
                        .map_err(|_| ErrorKey::InvalidRestore)?
                };
                if duration.abs_diff(saved_duration) > 250 {
                    return Err(ErrorKey::InvalidRestore.into());
                }
                Ok(file)
            })
            .await
            .map_err(|_| ErrorKey::Internal)??,
        )
    } else {
        None
    };
    let restored = db
        .run(move |db, root| insert_restore(db, root, folder.id, meta.id, bundle, pending))
        .await?;
    Ok(restored.then_some(key))
}

#[tauri::command]
pub async fn drive_pull_meetings(window: WebviewWindow) -> Result<DrivePullResult> {
    check_window(&window)?;
    let auth = window.state::<GoogleAuth>();
    let _operation = auth.operation.try_lock().map_err(|_| ErrorKey::Busy)?;
    let db = window.state::<Database>();
    let drive = Drive {
        window: &window,
        auth: &auth,
        client: cloud::client(120)?,
    };
    let root = drive.root(&db).await?;
    let mut result = DrivePullResult {
        restored_meeting_ids: Vec::new(),
        skipped_count: 0,
        failures: Vec::new(),
    };
    for folder in drive.children(&root, "meeting", None, Some(FOLDER)).await? {
        let id = folder.id.clone();
        match pull_folder(&drive, &db, folder).await {
            Ok(Some(key)) => result.restored_meeting_ids.push(key),
            Ok(None) => result.skipped_count += 1,
            Err(error) => result.failures.push(PullFailure {
                drive_folder_id: id,
                error,
            }),
        }
    }
    Ok(result)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn upload_ranges_align_nonfinal_chunks_and_stop_at_the_last_byte() {
        let size = 8_388_625;
        for (start, expected) in [
            (0, "bytes 0-4194303/8388625"),
            (4_194_304, "bytes 4194304-8388607/8388625"),
        ] {
            let (length, range) = upload_chunk(start, size);
            assert_eq!(length, 4_194_304);
            assert_eq!(length % (256 * 1024), 0);
            assert_eq!(range, expected);
        }
        assert_eq!(
            upload_chunk(8_388_608, size),
            (17, "bytes 8388608-8388624/8388625".into())
        );
        assert_eq!(
            upload_chunk(0, 4_194_304),
            (4_194_304, "bytes 0-4194303/4194304".into())
        );
    }

    fn bundle(id: &str, title: &str, revision: Ms) -> Bundle {
        Bundle {
            schema_version: 1,
            meeting: BundleMeeting {
                id: id.into(),
                title: title.into(),
                created_at: 1,
                updated_at: revision,
                duration_ms: 0,
                recording_mode: RecordingMode::None,
                spoken_language: SpokenLanguage::JaJp,
                tags: vec!["設計".into()],
                notes_markdown: "Quyết định".into(),
                ai_summary: None,
            },
            action_items: vec![],
            bookmarks: vec![],
            transcript_segments: vec![],
            media: None,
        }
    }

    #[test]
    fn restore_keeps_existing_edits_and_rolls_back_invalid_children() {
        let directory = tempfile::tempdir().unwrap();
        let database = Database::open(directory.path().into()).unwrap();
        database
            .run_blocking(|db, root| {
                let id = Uuid::new_v4().to_string();
                let original = bundle(&id, "Định kỳ 会議", 2);
                validate_bundle(&original, &id)?;
                assert!(insert_restore(
                    db,
                    root,
                    "folder1".into(),
                    "meta1".into(),
                    original,
                    None
                )?);
                let newer = bundle(&id, "Remote change", 5);
                assert!(!insert_restore(
                    db,
                    root,
                    "folder1".into(),
                    "meta1".into(),
                    newer,
                    None
                )?);
                assert_eq!(db::snapshot(db, root, &id)?.card.title, "Định kỳ 会議");

                let other = Uuid::new_v4().to_string();
                let mut invalid = bundle(&other, "Bad child", 3);
                invalid.action_items.push(ActionItem {
                    id: Uuid::new_v4().to_string(),
                    meeting_id: other.clone(),
                    text: "Review".into(),
                    assignee: None,
                    due_date: Some("2026-02-30".into()),
                    completed: false,
                    sort_order: 0,
                });
                assert!(
                    insert_restore(db, root, "folder2".into(), "meta2".into(), invalid, None)
                        .is_err()
                );
                assert!(db::snapshot(db, root, &other).unwrap_err().is_not_found());
                Ok(())
            })
            .unwrap();
    }
}
