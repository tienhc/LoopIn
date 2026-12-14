# MeetLite — Product Requirements Document (PRD)

## 1. Product Overview
A super-lightweight, fast, offline-first Windows Desktop Meeting Assistant built with **Tauri v2 (Rust + React/TypeScript)** and packaged as a standalone Windows `.exe` installer (NSIS & MSI). Users can record meetings (specific application window or native WASAPI audio), take Markdown notes linked to timestamps, transcribe speech to text, generate multilingual AI summaries, and sign in with their own Google account to sync data to their personal Google Drive.

## 2. Tech Stack & Constraints
- **Framework:** Tauri v2 (`@tauri-apps/api`, `@tauri-apps/cli`, `tauri-plugin-opener`, `tauri-plugin-dialog`, `tauri-plugin-fs`). Use Tauri v2 `capabilities/default.json` only (zero Tauri v1 APIs).
- **Frontend:** Vite + React 18 + TypeScript (strict mode) + Tailwind CSS + `lucide-react` + Zustand.
- **Database:** Embedded SQLite in Rust via `rusqlite` (`bundled` feature) stored in `app_local_data_dir()`.
- **Media Files:** Streamed in chunks directly to `app_local_data_dir()/recordings/` so multi-hour recordings consume minimal RAM.
- **Secret Storage:** Rust `keyring` crate (Windows Credential Manager) for Google OAuth tokens and user BYOK API keys. **Zero hardcoded AI/Whisper keys in binary or source.**
- **Themes:** Dark & Light mode persisted in SQLite.

## 3. Multilingual & Typography Requirements (`vi` / `en` / `ja`)
- **Supported UI Languages:** Vietnamese (`vi`), English (`en`), Japanese (`ja`).
- **Auto-Detection:** Detect OS locale on first launch; fallback to `vi`; persist user selection in SQLite.
- **Zero Hardcoded Strings:** All UI text, banners, toasts, templates, and OAuth HTML callback pages must be localized across `vi`, `en`, and `ja`.
- **Fonts:** Cross-script font stack (`"Inter", "Segoe UI", "Noto Sans JP", "Yu Gothic UI", "Meiryo", sans-serif`) for crisp Vietnamese diacritics and Japanese Kanji/Kana in UI and printed PDFs.
- **IME Safety:** Note editor, title inputs, bookmarks, and search bars must properly guard IME composition (`compositionstart` / `compositionend` / `e.nativeEvent.isComposing`) so Vietnamese Telex/VNI and Japanese Kanji conversion never trigger unintended shortcuts or duplicate characters.

## 4. Core Features
### 4.1 Recording Engine (3 Modes)
1. **App Window / Screen + Audio:**
   - WebView2 media & display-capture permissions enabled in Rust setup.
   - Call `navigator.mediaDevices.getDisplayMedia({ video: { displaySurface: "window", frameRate: 30 }, audio: true })` (with `systemAudio: "include"`, `selfBrowserSurface: "exclude"` where supported) to default to open application windows while still allowing Tab or Entire Screen.
   - Route video through an offscreen `<canvas>` compositor (1280x720, aspect-ratio preserved with letterboxing, driven by a timer loop rather than `requestAnimationFrame` so unfocused/minimized windows do not stall frame capture) feeding `canvas.captureStream(30)` into `MediaRecorder` (`video/webm;codecs=vp8,opus`, fallback `video/webm`).
   - **Mid-Meeting Switch App Window:** Swap captured window without stopping or splitting the recording.
   - **Audio Mixing:** Merge display/system audio + microphone via `Web Audio API` (`AudioContext` + `GainNode` per source + `AnalyserNode` + `MediaStreamAudioDestinationNode`) with independent Mic/System mute & volume controls.
   - **Edge Cases:** If `displayStream.getAudioTracks().length === 0`, continue recording video + mic and show a dismissible localized hint banner. On `videoTrack.onended` (app closed / user clicked Stop Sharing), cleanly fall back to audio-only or pause with a localized toast and "Re-select Window" action.
2. **Audio-Only Native Capture (Windows WASAPI):**
   - Rust `cpal` module capturing Windows WASAPI loopback (system audio) + default microphone mixed cleanly to a local `.wav` file on disk.
3. **Import Existing Audio:**
   - Import `.mp3`, `.wav`, `.webm`, `.m4a` via Tauri file dialog, copy into local recordings folder, and attach to a meeting.
4. **Crash-Safe Saving & Live UI:**
   - Flush `MediaRecorder` chunks every 5 seconds via Rust IPC `append_recording_chunk`.
   - Collapsible live video preview, live audio level meter / waveform, Pause/Resume, and active source badge.

### 4.2 Multilingual Speech-to-Text (Dual Mode)
- **Live Free Transcription:** `Web Speech API` (`SpeechRecognition`) with an independent **Spoken Language selector** (`vi-VN`, `en-US`, `ja-JP`), streaming timestamped segments into the transcript panel (with graceful localized fallback banner if WebView2 lacks SpeechRecognition).
- **Post-Meeting High-Accuracy Transcription (BYOK):** User-provided **Groq API Key** (`whisper-large-v3-turbo`) or **OpenAI API Key** (`whisper-1`) stored in `keyring`. Language selector: `auto`, `vi`, `en`, `ja`. Uploaded via Rust `reqwest` multipart.

### 4.3 Notes, Timestamps, Templates & Media Playback
- **Split-Pane Workspace:** Left/Center Markdown Editor (live preview toggle, checklists, headings, bold/italic, auto-save to SQLite); Right panel for Live Transcript & Bookmarks.
- **Timestamp Linking:** `Ctrl+T` (or toolbar button) inserts `[MM:SS]` (or `[HH:MM:SS]` past 1 hour). Clicking any timestamp in notes, transcripts, or bookmarks seeks the media player to that exact second.
- **Quick Bookmark:** `Ctrl+B` flags key decisions/action items with automatic timestamp and optional label.
- **Localized Templates (`vi` / `en` / `ja`):** Daily Standup, Client Meeting, 1-on-1, Project Review.
- **Smart Media Player:** Playback via Tauri `convertFileSrc` (scoped asset protocol), speed controls (`1x`, `1.25x`, `1.5x`, `2x`), skip `-10s`/`+10s`, waveform scrubber.
- **Global Unicode Search:** Instant SQLite search across Vietnamese, English, and Japanese titles, tags, notes, and transcripts.

### 4.4 Google Desktop OAuth 2.0 (Loopback + PKCE) & Drive Sync
- **Credentials:** `GOOGLE_CLIENT_ID` and `GOOGLE_CLIENT_SECRET` loaded via compile-time `option_env!` with `.env` dev fallback.
- **Scope:** `openid email profile https://www.googleapis.com/auth/drive.file`.
- **Flow (Rust):** PKCE (`code_verifier`, `S256` `code_challenge`) + `state`, ephemeral `tokio::net::TcpListener` on `127.0.0.1:0`, open external system browser via `tauri-plugin-opener` with `hl=<lang>`, handle `/callback`, return localized HTML success/error page (`vi`/`en`/`ja`), exchange code via `reqwest`, store tokens in `keyring`, auto-refresh silently when expired.
- **Drive Sync:** Auto-create `MeetLite_Data` root folder; per-meeting subfolder `<YYYY-MM-DD>_<SanitizedTitle>_<ShortId>` containing `meeting.json` + recording file uploaded via Drive v3 **Resumable Upload API** emitting progress events. Status badges: `Local Only`, `Syncing...`, `Synced to Drive`, `Sync Error`. Support "Sync Now" and "Pull/Restore from Drive".

### 4.5 AI Summary (BYOK) & Export
- **AI Summary:** Configurable OpenAI-compatible endpoint (OpenAI / Groq / Gemini OpenAI-compat) with BYOK key in `keyring`. Selectable output language: `Match UI`, `Tiếng Việt`, `English`, `日本語`. Generates Executive Summary, Key Decisions, and interactive Action Items (Assignee, Due Date, Completed toggle).
- **Export:** `.md`, `.txt`, and print-ready PDF (`window.print()` with `@media print` CSS and proper Vietnamese/Japanese fonts) via Tauri Save Dialog.