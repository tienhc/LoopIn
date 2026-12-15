# MeetLite

MeetLite is an offline-first Windows desktop meeting assistant. It records a window or screen with audio, captures WASAPI loopback and microphone audio, and imports existing audio. Meetings, recordings, Markdown notes, and timestamps are stored on the PC. Google Drive backup, Whisper transcription, and AI summaries run when requested. The interface supports Vietnamese, English, and Japanese.

## Windows prerequisites

- Windows 10 or 11 x64 with Microsoft Edge WebView2 Evergreen Runtime.
- Node.js LTS x64 and npm. The repository has been developed with Node.js 24.
- Rustup and the x64 MSVC Rust toolchain. Rustup reads the pinned toolchain from `rust-toolchain.toml`.
- Visual Studio 2022 Build Tools with **Desktop development with C++** and a Windows SDK. Enable the Windows **VBScript** optional feature if the WiX MSI build requires it on your Windows version.

Restart your terminal after installing the tools so PowerShell can find Node, npm, and Cargo. [Tauri Windows prerequisites](https://v2.tauri.app/start/prerequisites/)

## Run locally

From the repository root in PowerShell:

```powershell
npm ci
npm run tauri dev
```

Use the Tauri window for native recording, dialogs, Credential Manager, and Google sign-in.

## Connect Google Drive

1. Create or select a project in Google Cloud and enable the **Google Drive API**.
2. Configure the Google Auth Platform branding, audience, and data access. If your app is in Testing, add the Google accounts you will use under **Test users**. Declare the OAuth scopes `openid`, `email`, `profile`, and `https://www.googleapis.com/auth/drive.file`.
3. Create an OAuth client of type **Desktop app**. Copy its client ID and client secret. MeetLite starts a loopback listener on an OS-assigned port during each sign-in.
4. For local development, run `Copy-Item .env.example .env` and fill in both values in the repository-root `.env`. Restart `npm run tauri dev` after changing them. The debug application loads this file.
5. Choose **Sign in with Google** in MeetLite and finish consent in your default browser. Use **Sync now** on a meeting to back it up, or **Restore from Drive** to restore missing meetings and recordings. Existing local meetings and edits are retained during restore.

MeetLite stores its backups under `MeetLite_Data`. Use the same Google account and OAuth app when restoring those backups. OAuth tokens are stored in Windows Credential Manager. [Google Desktop OAuth setup](https://developers.google.com/identity/protocols/oauth2/native-app) · [Drive scope reference](https://developers.google.com/workspace/drive/api/guides/api-specific-auth)

## Configure transcription and summaries

Open **Settings** and configure the provider keys you plan to use. OpenAI and Groq keys can be used for both transcription and summaries. Gemini and custom endpoints are available for summaries. A custom endpoint needs an HTTPS base URL (for example, `https://provider.example/v1`) and model. Save those settings before adding the custom API key. Replace the key after changing the endpoint's origin.

Use **Transcribe with Whisper** on a saved recording and choose automatic language detection, Vietnamese, English, or Japanese. MeetLite checks the 25 MB upload limit before sending the recording. Summaries send the meeting notes and transcript to the selected provider with the requested output language. Generated action items appear alongside manually created ones. Keys are stored in Windows Credential Manager and are never returned to the interface after saving. [OpenAI transcription](https://developers.openai.com/api/docs/guides/speech-to-text) · [Groq transcription](https://console.groq.com/docs/speech-to-text) · [Gemini OpenAI compatibility](https://aistudio.google.com/docs/openai)

The workspace offers Markdown and plain-text exports through the Windows Save Dialog. **PDF** saves the prepared minutes directly through WebView2. **Print** opens the print dialog and can also be used with a PDF printer. [WebView2 printing](https://learn.microsoft.com/en-us/microsoft-edge/webview2/how-to/print)

## Verify and build Windows installers

```powershell
npx --no-install tsc --noEmit
npm run build
Push-Location src-tauri
cargo check
Pop-Location
npm run tauri build
```

For a release with built-in Google sign-in, set `GOOGLE_CLIENT_ID` and `GOOGLE_CLIENT_SECRET` in the build process environment before running `npm run tauri build`. Packaged builds can also read those variables from the process environment. The repository’s debug `.env` loader is disabled in release builds.

The Tauri build writes NSIS and MSI installers under `src-tauri/target/release/bundle/`. The Windows bundle configuration includes the offline WebView2 installer. [Tauri Windows installers](https://v2.tauri.app/distribute/windows-installer/)

## Project references

- [Product requirements](docs/PRD.md)
- [Architecture](docs/ARCHITECTURE.md)
- [IPC contracts](docs/IPC_CONTRACTS.md)
- [SQLite schema](docs/DB_SCHEMA.md)
