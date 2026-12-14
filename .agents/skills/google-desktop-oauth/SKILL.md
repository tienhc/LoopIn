---
name: google-desktop-oauth
description: Implement or review MeetLite's Google Desktop OAuth loopback flow, token refresh, Drive v3 resumable sync and restore, and Windows-safe Drive names.
---

# Google Desktop OAuth and Drive

Read the repository `AGENTS.md` and PRD §4.4. Keep OAuth and Drive requests in Rust.

## Sign-in and callback

1. Use a Google OAuth **Desktop app** client. Read `GOOGLE_CLIENT_ID` and `GOOGLE_CLIENT_SECRET` with compile-time `option_env!` and allow a local, untracked `.env` fallback in development only. Treat desktop client credentials as distributable and rely on PKCE and state for the flow's security. Keep user tokens and BYOK keys out of build inputs.
2. Bind `tokio::net::TcpListener` to `127.0.0.1:0` before launching the browser. Read the assigned port and use `http://127.0.0.1:<port>/callback` verbatim as `redirect_uri` in authorization and token exchange. Generate a fresh cryptographic random verifier (43–128 RFC 7636 unreserved characters) and independent state per attempt. Compute `code_challenge` as unpadded base64url of SHA-256 over the verifier, with `code_challenge_method=S256`.
3. Build and URL-encode the Google authorization request to `https://accounts.google.com/o/oauth2/v2/auth` with `response_type=code`, `access_type=offline`, the redirect URI, PKCE challenge, state, and exactly `openid email profile https://www.googleapis.com/auth/drive.file`. Use `hl=<lang>` with the current UI locale (`vi`, `en`, or `ja`). Open it in the external default browser via Rust `tauri_plugin_opener::OpenerExt` and `app.opener().open_url(url, None::<&str>)`. Keep Google sign-in outside the WebView.
4. Accept only GET on `/callback` with the expected loopback host and port. Bound request size and wait time. Ignore unrelated requests, reject missing, duplicate, mismatched, or replayed state, and consume the attempt once on a valid code or matching OAuth error. Exchange the code and original verifier with Google via `reqwest` at `https://oauth2.googleapis.com/token`. Close the listener on completion, cancellation, launch failure, or timeout.
5. Serve the result as `text/html; charset=utf-8` with `Cache-Control: no-store`, matching HTML `lang`, and localized title and body from Rust resources. Report success only once exchange and credential persistence succeed. Render localized error text on denial or failure. Keep codes, state, tokens, raw provider diagnostics, and callback query values out of HTML and logs.

[Google Desktop OAuth](https://developers.google.com/identity/protocols/oauth2/native-app) · [Tauri v2 Opener](https://v2.tauri.app/plugin/opener/)

## Credentials and refresh

- Persist OAuth tokens and expiry metadata with Rust `keyring` in Windows Credential Manager. Key records by app/service and account. Keep credentials and authorization headers inside Rust. Preserve the existing refresh token if the provider omits it and replace it if the provider rotates it.
- Refresh silently when the access token is expired or a Drive request receives HTTP `401`. Coordinate concurrent refreshes per account and reuse an already-refreshed token where possible. Retry a replayable request once with the fresh token. For an upload with uncertain progress, probe and resume at the server-confirmed offset. On revoked credentials or `invalid_grant`, stop the retry loop and surface a localized sign-in action. Surface other failures through localized message keys.

[Drive error handling](https://developers.google.com/workspace/drive/api/guides/handle-errors)

## Drive v3 sync and restore

- Create or reuse the app-managed `MeetLite_Data` folder and per-meeting folder `<YYYY-MM-DD>_<SanitizedTitle>_<ShortId>`. Store `meeting.json` and the recording with their correct MIME types and parent IDs. Reuse Drive IDs so repeat sync updates the same items. Pull/Restore must validate metadata and destination paths and stage files before committing locally.
- Initiate both file uploads with `uploadType=resumable` via `POST` for creates or `PATCH` for updates. Capture the returned `Location` as a sensitive session URL. Stream bounded file chunks with `PUT`, `Content-Length`, and `Content-Range: bytes <start>-<end>/<total>`. Use multiples of 256 KiB except for the final chunk. Handle `308` by reading the acknowledged `Range` and continuing at its last byte plus one, or at zero if absent.
- After a connection interruption or transient server error, apply bounded backoff and send an empty `PUT` with `Content-Range: bytes */<total>` to check progress. Restart an expired session (`404`). Record completion only on `200` or `201`, and mark the meeting synced only after both files succeed. Emit progress using acknowledged bytes and stable status values for the localized Local Only, Syncing, Synced, and Error states. Keep the session URL out of logs, IPC progress events, and plaintext persistence.

[Drive resumable uploads](https://developers.google.com/workspace/drive/api/guides/manage-uploads)

## Unicode-safe names

- Preserve the original title in metadata. For file and folder names, normalize to NFC and preserve Vietnamese accents, Japanese characters, and other valid Unicode. Replace Windows-forbidden characters (`< > : " / \ | ? *`), NUL, and control characters. Strip trailing spaces and periods, neutralize empty names and dot segments, and guard Windows device names case-insensitively even with extensions (`CON`, `PRN`, `AUX`, `NUL`, `COM1`–`COM9`, `LPT1`–`LPT9`, and their superscript-digit aliases).
- Budget Windows component and destination path lengths in UTF-16 code units. Truncate the title portion at a grapheme boundary, reserving room for the date, short ID, and any extension. Use stable IDs for uniqueness and apply the same component validation to names received from Drive. Join each validated component under the intended local root and verify containment before writing.

[Microsoft Windows file naming](https://learn.microsoft.com/windows/win32/fileio/naming-a-file)
