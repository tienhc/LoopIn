# LoopIn

LoopIn is an offline-first Windows and macOS desktop meeting assistant. It records a window or screen with audio, captures system and microphone audio, and imports existing audio. Meetings, recordings, Markdown notes, and timestamps are stored locally. Google Drive backup, Whisper transcription, and AI summaries run when requested. The interface supports Vietnamese, English, and Japanese.

## Existing Tauri application prerequisites on Windows

- Windows 10 or 11 x64 with Microsoft Edge WebView2 Evergreen Runtime.
- Node.js LTS x64 and npm. The repository has been developed with Node.js 24.
- Rustup and the x64 MSVC Rust toolchain. Rustup reads the pinned toolchain from `rust-toolchain.toml`.
- Visual Studio 2022 Build Tools with **Desktop development with C++** and a Windows SDK. Enable the Windows **VBScript** optional feature if the WiX MSI build requires it on your Windows version.

Restart your terminal after installing the tools so PowerShell can find Node, npm, and Cargo. [Tauri Windows prerequisites](https://v2.tauri.app/start/prerequisites/)

## Native Iced migration preview

The native Rust workspace is under `crates/loopin-core` and `crates/loopin-desktop`. Run the Iced application on Windows or macOS from the repository root with `cargo run -p loopin-desktop`. It uses the same app-local database, recordings directory, credential identifiers and single-instance lock as the current desktop app. Close the existing LoopIn instance before opening the native preview.

For an isolated development preview on Windows, set `$env:LOOPIN_NATIVE_TEST_DATA = "$PWD\target\native-preview"` before running Cargo. The debug build skips Google session validation in that isolated mode.

Current migration work includes shared storage and services, meeting library, Markdown editing with local image attachments and clipboard images, bookmarks, settings, Google and AI integration, media import, native audio recording and playback, native screen/window capture (Windows Graphics Capture and ScreenCaptureKit), streaming VP8/Opus WebM finalization, video playback, seeking and waveform, an always-on-top recording HUD with notes, and optional offline live speech recognition. Visual mode supports editing individual Markdown blocks, moving or removing blocks, toggling checklists and clicking timestamp links. Audio and video staging files are retained until the final recording has been published in SQLite. Rich block interactions such as direct table cell editing and the slash menu remain in progress. Capture, permissions, IME, recognition, playback, signed installer upgrades and rollback still require interactive acceptance on Windows and macOS. The existing installers remain the supported release path until the native app meets the PRD acceptance criteria.

Screen recording and video/WebM playback use a local FFmpeg executable supporting VP8, Opus and the existing video/audio formats. For development, place FFmpeg on PATH or set `LOOPIN_FFMPEG` to its absolute executable path in a debug build. A packaged preview can place it in `media-tools/` alongside the executable (macOS bundles may use `Contents/Resources/media-tools/`). The executable is launched directly, without a shell, and media remains local. Standalone installers must include the appropriate platform build and associated license notices and source distribution arrangements. [FFmpeg downloads](https://ffmpeg.org/download.html) · [FFmpeg licensing](https://ffmpeg.org/legal.html)

Free offline live recognition uses `whisper-cli` from whisper.cpp 1.8.3 or a compatible version, located in the same helper directory or on PATH. Debug builds also recognize `LOOPIN_WHISPER`. Select free offline recognition and download the 78 MB multilingual tiny model from the recorder. The downloaded model is verified by SHA-256 and stored under the existing application data directory. Vietnamese, English and Japanese recognition run locally. Cloud AI live recognition remains an explicit alternative. [Whisper.cpp CLI](https://github.com/ggml-org/whisper.cpp/tree/v1.8.3/examples/cli) · [Multilingual model](https://huggingface.co/ggerganov/whisper.cpp/blob/main/ggml-tiny.bin)

To exercise encoding and recovery without recording your screen or using an audio device, run the synthetic media tests with FFmpeg available.

```powershell
cargo test --workspace -- --ignored --skip chromium_screen_and_audio_fixtures --skip recognizes_a_local_audio_fixture --skip captures_fixture_window --skip verifies_signed_release_fixture
```

### Native installer candidates

The native packaging script uses the standalone cargo-packager CLI and preserves the existing product name, application identifier, Windows executable name, MSI upgrade code and installer language choices. It produces Windows NSIS/MSI packages or macOS app/DMG bundles without requiring WebView2. For a local preview, prepare a `media-tools/` directory containing FFmpeg and whisper.cpp helpers alongside the release binary, then run:

```powershell
npm run package:native
```

Pass `-- --media-dir <path>` to use another verified helper directory, or `-- --skip-build` to package an existing native release executable. Packages are placed under `target/native-installers/<target-triple>/`. The reproducible helper builder `scripts/build-native-media.sh` builds pinned FFmpeg, libvpx, Opus and Whisper.cpp sources and includes their licenses and source references. It is designed for the macOS and MSYS2 UCRT64 build environments in the manual **Native Iced installer candidates** workflow.

The workflow can build unsigned candidates or use the existing updater signing key and macOS signing credentials to produce signed artifacts and the two update manifests. It does not publish a GitHub release. Native clients read `latest-native.json` using the existing Minisign public key; legacy clients retain `latest.json`. Native updates stream to a local staging file, verify the signature, preserve the existing data directory and restart from the installed application. Publish native manifests only after both-platform release acceptance.

The Windows migration preview has passed the native formatting, compilation, unit tests and synthetic video/audio and local speech fixtures. Headless UI checks exercised an isolated database, Markdown edits and checklist persistence, all three interface languages, light/dark themes, the minimum window size and the update check. Windows NSIS/MSI candidates were packaged with development media helpers, and the MSI metadata and embedded file list were checked. The interactive Windows capture fixture could not locate a visible test window in this environment. Physical capture and playback, OS permissions, real IME composition, Google sign-in and Drive synchronization, installer installation/upgrades/rollback, signed updater fixtures, source-built media helpers and macOS runtime acceptance remain to be verified. The complete existing Tauri/React verification suite also passes on Windows.

## Run the existing Tauri application locally

From the repository root in PowerShell:

```powershell
npm ci
npm run tauri dev
```

Use the Tauri window for native recording, dialogs, Credential Manager, and Google sign-in.

To check audio before packaging, close any running LoopIn window, start `npm run tauri dev`, and open **Settings → Audio test**. Use **Test microphone** and speak to check the input meter. Use **Test speakers** to play a short tone through the default Windows output.

## Connect Google Drive

1. Create or select a project in Google Cloud and enable the **Google Drive API**.
2. Configure the Google Auth Platform branding, audience, and data access. If your app is in Testing, add the Google accounts you will use under **Test users**. Declare the OAuth scopes `openid`, `email`, `profile`, and `https://www.googleapis.com/auth/drive`.
3. Create an OAuth client of type **Desktop app**. Copy its client ID and client secret. LoopIn starts a loopback listener on an OS-assigned port during each sign-in.
4. For local development, run `Copy-Item .env.example .env` and fill in both values in the repository-root `.env`. Restart `npm run tauri dev` after changing them. The debug application loads this file.
5. Choose **Sign in with Google** in LoopIn and finish consent in your default browser. Choose any Drive folder (or create one) when syncing, and use **Sync now** to back up a meeting or **Restore from Drive** to restore missing meetings and recordings. Existing local meetings and edits are retained during restore.

LoopIn remembers your selected Drive destination folder per account (or creates `LoopIn_Data` if none is chosen). Use the same Google account and OAuth app when restoring those backups. OAuth tokens are stored in Windows Credential Manager. [Google Desktop OAuth setup](https://developers.google.com/identity/protocols/oauth2/native-app) · [Drive scope reference](https://developers.google.com/workspace/drive/api/guides/api-specific-auth)

## Configure transcription and summaries

Open **Settings** and configure the provider keys you plan to use. OpenAI and Groq keys can be used for both transcription and summaries. Gemini and custom endpoints are available for summaries. A custom endpoint needs an HTTPS base URL (for example, `https://provider.example/v1`) and model. Save those settings before adding the custom API key. Replace the key after changing the endpoint's origin.

Use **Transcribe with Whisper** on a saved recording and choose automatic language detection, Vietnamese, English, or Japanese. LoopIn checks the 25 MB upload limit before sending the recording. Summaries send the meeting notes and transcript to the selected provider with the requested output language. Generated action items appear alongside manually created ones. Keys are stored in Windows Credential Manager and are never returned to the interface after saving. [OpenAI transcription](https://developers.openai.com/api/docs/guides/speech-to-text) · [Groq transcription](https://console.groq.com/docs/speech-to-text) · [Gemini OpenAI compatibility](https://aistudio.google.com/docs/openai)

The workspace offers Markdown and plain-text exports through the Windows Save Dialog. **PDF** saves the prepared minutes directly through WebView2. **Print** opens the print dialog and can also be used with a PDF printer. [WebView2 printing](https://learn.microsoft.com/en-us/microsoft-edge/webview2/how-to/print)

## Verify the project

```powershell
npx --no-install tsc --noEmit
npm test
npm run build
Push-Location src-tauri
cargo check
cargo test
Pop-Location
```

## Distribution & Production Release

### Publish the Google OAuth consent screen

1. In the release Google Cloud project, enable the Google Drive API and create a **Desktop app** OAuth client. In **Google Auth Platform**, complete **Branding** with LoopIn's app details and support information. Under **Data Access**, declare `openid`, `email`, `profile`, and `https://www.googleapis.com/auth/drive`.
2. For public distribution, open **Audience**, select **External**, choose **Publish app**, and confirm that the publishing status reads **In production**. Complete any verification Google requests in **Verification Center**. Test sign-in with a Google account outside the testing list. [Google Auth Platform audience settings](https://support.google.com/cloud/answer/15549945) · [Google OAuth production readiness](https://developers.google.com/identity/protocols/oauth2/production-readiness/overview)

### Build the installers

From the repository root, run the following in PowerShell. Paste the release Desktop app client values when prompted, or inject the same two environment variables from your CI secret store before calling the helper.

```powershell
npm ci
$env:GOOGLE_CLIENT_ID = Read-Host 'Google Desktop client ID'
$env:GOOGLE_CLIENT_SECRET = [System.Net.NetworkCredential]::new('', (Read-Host 'Google Desktop client secret' -AsSecureString)).Password
.\scripts\build-release.ps1
```

Rust reads these values when compiling the release binary. The `.env` loader runs only in debug builds. Installed copies can use the embedded Desktop app client credentials without any local setup. LoopIn stores the OAuth tokens it receives at sign-in and the AI keys users enter in Windows Credential Manager.

The helper runs the TypeScript check and both test suites before invoking Tauri. It prints the full path and size in bytes of `LoopIn_0.1.0_x64-setup.exe`. By default, the helper puts the `.exe` in `src-tauri/target/x86_64-pc-windows-msvc/release/bundle/nsis/` and the `.msi` alongside it under `bundle/msi/`. The NSIS wizard offers English, Vietnamese, and Japanese and lets the user choose the installation directory. Both installers need internet access to download WebView2 on machines where the runtime is missing. [Tauri Windows installers](https://v2.tauri.app/distribute/windows-installer/)

### Verify the NSIS installer in Windows Sandbox

1. Enable **Windows Sandbox** on a supported Windows edition and open a fresh session with networking enabled. Copy only the generated `*-setup.exe` into the sandbox. A read-only mapped folder is another way to share it. [Install Windows Sandbox](https://learn.microsoft.com/en-us/windows/security/application-security/application-isolation/windows-sandbox/windows-sandbox-install/) · [Configure Windows Sandbox](https://learn.microsoft.com/en-us/windows/security/application-security/application-isolation/windows-sandbox/windows-sandbox-configure-using-wsb-file)
2. Run the installer interactively. Check the language selector and choose a custom directory writable by the current user. Confirm LoopIn launches from that directory without development tools or a `.env` file. Repeat in a fresh session for each installer language.
3. Create a meeting, save notes, record and play back a short clip where the sandbox exposes the required devices, then restart LoopIn and confirm the meeting is still present. Sign in with a release test account, sync the sample meeting, and confirm it appears in Drive. Check that Windows **Installed apps** can uninstall LoopIn.
4. If WebView2 is already present in the sandbox, repeat the install on a clean Windows 10 VM without the runtime and with internet access. Confirm setup downloads and installs WebView2 and that LoopIn launches afterward.

## Project references

- [Product requirements](docs/PRD.md)
- [Architecture](docs/ARCHITECTURE.md)
- [IPC contracts](docs/IPC_CONTRACTS.md)
- [SQLite schema](docs/DB_SCHEMA.md)
