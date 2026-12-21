# LoopIn — Product Requirements Document (PRD)

## 1. Product Overview
A lightweight, fast, offline-first desktop meeting assistant for Windows and macOS. The target application uses **Rust and Iced 0.14.x** with a native UI, packaged as Windows NSIS/MSI installers and macOS `.app`/`.dmg` bundles. Users can record meetings (selected application windows, displays or audio), take Markdown notes linked to timestamps, transcribe speech to text, generate multilingual AI summaries, and optionally sync data to their personal Google Drive.

The existing Tauri v2/React application is the migration baseline. The native release must preserve its supported features, data and update compatibility before replacing it.

## 2. Tech Stack & Constraints
- **Native UI.** Rust and Iced 0.14.x, using the Elm Architecture, reusable widgets, native windowing, `Task` and `Subscription`. Use a renderer configuration that meets measured CPU, memory, GPU and playback needs. The target UI has no WebView dependency.
- **Application core.** Reuse the Rust services from the existing application through typed Rust interfaces. Keep meeting data, recording, account management, networking and AI services independent of the GUI. Use Tokio and bounded worker queues for disk/network I/O, media processing and progress events.
- **Database.** Embedded SQLite via `rusqlite` (`bundled` feature). Preserve the existing database and schema, migrations and settings, including theme and language. Keep app identity `com.loopin.app` and the existing per-user app-local directory on Windows and macOS so an update opens the user's existing meetings.
- **Media files.** Stream bounded chunks to the existing `recordings/` directory below the app-local data path. Preserve `images/`, referenced attachments and supported stored media formats. Long recordings must remain disk-backed and crash-recoverable.
- **Secret storage.** Rust `keyring` uses Windows Credential Manager and macOS Keychain for Google OAuth tokens and BYOK API keys. Preserve existing service and account identifiers. User AI/Whisper keys must never be embedded in binaries, written to SQLite or logged.
- **Native integrations.** Use `cpal`, native capture APIs, and platform-appropriate media encoding/decoding, dialogs, file viewer, default browser and print/export facilities. Evaluate and pin dependencies for both OS targets before committing to a native backend.
- **Themes.** Light and dark modes, reusable Iced styles, consistent spacing and typography, persisted in SQLite.

## 3. Multilingual & Typography Requirements (`vi` / `en` / `ja`)
- **Supported UI languages.** Vietnamese (`vi`), English (`en`), Japanese (`ja`). Detect OS locale on first launch, fall back to `vi` and persist the selection in SQLite. Spoken, transcription and summary language settings remain independent.
- **Zero hardcoded strings.** Use typed Rust locale resources for all UI text, accessibility labels, banners, toasts, templates and OAuth callback HTML. Services expose stable message keys and safe parameters.
- **Fonts.** Load licensed local fonts that cover Vietnamese, English and Japanese, using appropriate available families such as Inter, Segoe UI, Noto Sans JP, Yu Gothic UI or Meiryo. Validate glyph coverage, fallback, line layout and font embedding in exported PDFs.
- **IME safety.** Use Iced native text input/editor widgets and `InputMethod` events with preedit and commit handling. Note, title, bookmark and search inputs must respect composition before shortcuts, submit or autosave. Test Vietnamese Telex/VNI and Japanese Kanji/Kana conversion using actual OS input methods on both platforms.

## 4. Core Features
### 4.1 Recording Engine (3 Modes)
1. **App window / screen + audio.**
   - Use Windows Graphics Capture and macOS ScreenCaptureKit through native platform backends, with OS permission prompts and supported window/display selection. Support window and whole-display recording. Preserve available browser-tab selection where the platform or capture-source integration supports it.
   - Native capture and encoding workers target 1280x720 at 30 FPS, preserving aspect ratio with letterboxing. Frame capture and recording remain independent of Iced's rendering loop so minimized or unfocused UI windows do not stall recordings. Validate encoders, container finalization and existing WebM VP8/Opus compatibility before choosing additional output formats.
   - Switch the captured window mid-meeting while maintaining a single recording timeline and stable output format.
   - Mix system/display audio and microphone in Rust, with independent mute, gain and level meters. Synchronize audio/video timestamps across capture and source changes.
   - If system audio is unavailable, continue video and microphone recording and show a dismissible localized hint. If the capture source closes or permission is lost, recover to audio-only or pause with a localized reselect-window action.
2. **Audio-only native capture.** Preserve Rust `cpal` microphone capture and Windows WASAPI loopback, with platform-supported system audio capture on macOS. Mix audio to a local `.wav` file and maintain independently controlled levels.
3. **Import existing media.** Use the native file dialog to import `.mp3`, `.wav`, `.webm`, `.m4a` and already-supported video formats such as `.mp4` and `.mov`. Validate and copy files into the existing recordings directory before attaching them to meetings.
4. **Crash-safe saving and live UI.**
   - Stream recording data directly to disk with bounded buffers and durable progress at least every five seconds. Keep partial recordings recoverable and drain final data before committing on stop.
   - Provide a collapsible live video preview, audio level meter, waveform, Pause/Resume and active source badge. Use Iced messages and subscriptions for progress and preview updates without blocking user input.

### 4.2 Multilingual Speech-to-Text (Dual Mode)
- **Live free transcription.** Replace the browser's Web Speech API with a native speech-recognition service abstraction. Evaluate platform recognition and local/offline models for Vietnamese, English and Japanese without introducing an unrequested paid dependency. The independent spoken-language selector (`vi-VN`, `en-US`, `ja-JP`) and timestamped streaming transcript remain available where the recognition backend supports them. Show a localized fallback when live recognition is unavailable and retain post-meeting transcription.
- **Post-meeting high-accuracy transcription (BYOK).** Preserve existing Groq (`whisper-large-v3-turbo`), OpenAI (`whisper-1`) and supported Gemini transcription paths and provider settings. Store user keys in `keyring` and perform uploads through Rust `reqwest`. Retain the independent `auto`, `vi`, `en`, `ja` language selector and localized progress/errors.

### 4.3 Notes, Timestamps, Templates & Media Playback
- **Split-pane workspace.** Preserve the current meeting sidebar, Markdown note editor (preview toggle, checklists, headings, bold/italic and SQLite autosave), live transcript and bookmark panel using Iced widgets. Preserve existing note content and attachments.
- **Timestamp linking.** `Ctrl+T` (with the appropriate macOS equivalent or toolbar button) inserts `[MM:SS]` or `[HH:MM:SS]` past one hour. Clicking a timestamp in notes, transcripts or bookmarks seeks the media to that exact second.
- **Quick bookmark.** `Ctrl+B` with the existing native shortcut equivalent flags key decisions/action items with an automatic timestamp and optional label. Guard both shortcuts against IME composition.
- **Localized templates.** Daily Standup, Client Meeting, 1-on-1 and Project Review in `vi`, `en` and `ja`.
- **Smart media player.** Decode and play validated local recordings through a native media backend integrated into Iced. Support existing audio/video formats and multi-recording meetings, play/pause, speed (`1x`, `1.25x`, `1.5x`, `2x`), skip `-10s`/`+10s` and waveform seeking. Opening local storage uses Explorer on Windows and Finder on macOS, including the package-like `com.loopin.app` directory.
- **Global Unicode search.** Instant SQLite search across Vietnamese, English and Japanese titles, tags, notes and transcripts.

### 4.4 Google Desktop OAuth 2.0 (Loopback + PKCE) & Drive Sync
- **Credentials.** `GOOGLE_CLIENT_ID` and `GOOGLE_CLIENT_SECRET` use compile-time `option_env!` with a development-only `.env` fallback.
- **Scope.** Request `openid email profile` and the Drive/Gemini scopes required by the existing features. Preserve existing account and consent compatibility during the UI migration. Validate a separate scope change before altering the Google authorization contract.
- **Flow (Rust).** Use PKCE (`code_verifier`, `S256` `code_challenge`) and `state`, an ephemeral `tokio::net::TcpListener` on `127.0.0.1:0`, and a native default-browser opener with `hl=<lang>`. Validate `/callback`, return localized HTML success/error pages (`vi`/`en`/`ja`), exchange the code via `reqwest` and store credentials in `keyring`. Refresh expired access tokens silently and handle revoked credentials with a localized sign-in action.
- **Desktop login session.** Preserve the 30-day sliding inactivity window. Check the local expiry and validate stored credentials when entering the app, update the last-use timestamp during use, retain cached sign-in during transient offline failures and clear the local session after 30 inactive days. Provider-enforced expiry, account revocation and explicit logout may end a session earlier.
- **Drive sync.** Auto-create `LoopIn_Data` and per-meeting subfolders `<YYYY-MM-DD>_<SanitizedTitle>_<ShortId>` containing `meeting.json` and recording files. Continue using the Drive v3 resumable upload API with progress events. Retain existing Drive IDs, target-folder selection, account bindings and status badges (`Local Only`, `Syncing...`, `Synced to Drive`, `Sync Error`). Support Sync Now and Pull/Restore from Drive.

### 4.5 AI Summary (BYOK) & Export
- **AI summary.** Preserve configurable OpenAI-compatible endpoints (OpenAI, Groq and Gemini), existing provider selection and supported Google AI access, with user BYOK keys in `keyring`. Selectable output language (`Match UI`, `Tiếng Việt`, `English`, `日本語`). Generate executive summaries, key decisions and interactive action items (assignee, due date, completed toggle).
- **Export.** Export `.md`, `.txt` and print-ready PDF through a native save dialog. Use a native PDF layout/generation approach with Unicode fonts, readable pagination, selectable text and appropriate margins. Preserve Vietnamese/Japanese rendering and print/export behavior across Windows and macOS.

## 5. Migration and Release Acceptance

1. Establish the native Cargo workspace, Iced application shell, reusable theme, locale resources and independent core service interfaces. Keep existing Tauri/React entry points operational during this stage.
2. Migrate the meeting library, search, settings, notes, timestamps and bookmarks. Reuse database migrations and validate existing user data with representative persisted meetings and attachments.
3. Integrate native screen and audio recording, media import, playback, preview, waveform, live speech recognition and PDF export. Validate disk streaming, capture permission/cancellation, source switching, long-running recording and crash recovery on Windows and macOS.
4. Connect existing Google sign-in, session refresh, Drive sync/restore and AI services to Iced tasks/subscriptions. Verify preserved credential storage and account bindings, offline use, progress/error states and retry behavior.
5. Validate native desktop UI in all three languages, including IME on real systems, keyboard navigation, light/dark themes and platform-specific window/file dialogs. Compare startup time, idle memory, recording CPU and sustained responsiveness with the current application.
6. Produce signed/update-compatible Windows NSIS/MSI installers and macOS `.app`/`.dmg` bundles using validated native packaging tooling. Preserve app identity, existing data locations, credentials and supported update behavior. Test install, upgrade and rollback on representative machines before replacing the current release.

Complete the migration only after feature parity and data compatibility are demonstrated, native builds and tests pass, and release packaging is verified on both platforms. Retire the legacy Tauri/React implementation after the native application meets these acceptance conditions.
