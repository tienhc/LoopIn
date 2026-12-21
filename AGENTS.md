# LoopIn project governance

Read [docs/PRD.md](docs/PRD.md) before changing the project. LoopIn is an offline-first Windows and macOS desktop meeting assistant for screen and audio recording, timestamped Markdown notes, transcription, multilingual AI summaries, and optional Google Drive sync.

## Target tech stack

- Rust and **Iced 0.14.x** for the native desktop UI. Use stable, version-compatible Iced APIs and commit the resolved Cargo lockfile. Use the Elm Architecture (state, message, update, view), `Task`, and `Subscription`, with Tokio for asynchronous work. Verify unfamiliar APIs against [Iced 0.14 documentation](https://docs.rs/iced/0.14.0/iced/).
- Rust-managed SQLite using `rusqlite` with the `bundled` feature. Keep the existing app-local data directory, database, `recordings/` and `images/` paths, and persisted settings. Resolve these paths through native platform APIs.
- Rust `cpal` for microphone and supported system audio capture, WASAPI on Windows, Windows Graphics Capture and macOS ScreenCaptureKit for native screen capture, and suitable native media encoding, playback and export libraries. Evaluate library versions, supported codecs, platforms, licensing and resource usage before adding dependencies.
- Rust `keyring` for Windows Credential Manager and macOS Keychain, `reqwest` for OAuth, Drive and BYOK HTTP requests, and Tokio for background services.

## Hard architecture rules

1. **Iced is the target UI.** Keep `view` declarative and side-effect free. Dispatch user interactions through typed messages and change state through `update`. Run disk, network, encoding, transcription and other blocking or asynchronous operations outside the UI event loop. Use bounded channels, cancellation and orderly shutdown for long-running work. Limit high-frequency preview and meter updates to keep the interface responsive.
2. **Preserve existing behavior during migration.** Extract and reuse the Rust database, media, OAuth, Drive, export and AI logic from `src-tauri`. Separate core service interfaces from the UI and platform adapters. The existing Tauri/React application remains the migration baseline until the native app passes feature, data and release parity checks. Legacy maintenance must continue using Tauri v2 only. New native UI features use Iced. Remove the legacy UI and its dependencies as part of the verified cutover.
3. **Localize every app-authored user-facing string.** Every key must have `vi`, `en` and `ja` values. Render dictionary entries for visible and accessible copy, placeholders, banners, shortcuts, toasts and templates. Core services return stable error/message keys and safe typed parameters. OAuth callback HTML uses Rust locale resources. Render appropriate cross-script fonts for all three languages, including PDF export.
4. **Keep secrets in Rust.** Never hardcode user AI or Whisper keys in source, bundles or binaries. Persist Google OAuth tokens and user BYOK secrets only through `keyring`. Preserve existing credential service names, records and account bindings through updates. Never write secrets to SQLite, frontend storage or logs, including request or error dumps.
5. **Guard IME composition at every input boundary.** Use Iced's native `InputMethod` events and widget behavior, handling preedit and commit correctly. Track composition for the focused editor before running shortcuts, submits, autosave or text transformations. Preserve caret and selection, allow candidate confirmation with Enter, and commit text once. Verify Vietnamese Telex/VNI and Japanese IME on real Windows and macOS installations. Legacy React inputs retain the original composition and `nativeEvent.isComposing` guards during migration.
6. **Preserve local data and recording integrity.** Keep the `com.loopin.app` application identity and existing data paths unless an explicit, verified migration is necessary. Maintain SQLite schema compatibility and existing recording, note, image and sync references. Stream bounded media chunks directly to disk, retain crash recovery, and validate recording paths before playback or opening them. Coordinate concurrent jobs and make retries safe.
7. **Use native platform integration.** Native capture permission prompts, file dialogs, browser launch, Explorer/Finder, printing/export and desktop packaging belong to the platform adapters. Preserve OS consent behavior and keep secrets and remote session URLs within core services. On macOS, open storage through Finder and handle package-like data folder names such as `com.loopin.app`.

## Mandatory verification gate

Before finishing coding work, run all checks applicable to the part being changed, fix every error and report the results. During migration, run the legacy checks when changing the existing Tauri/React app and the native checks when changing the Cargo workspace. Run both sets for changes shared by both applications.

| Target | Working directory | Command |
| --- | --- | --- |
| Native Iced | Cargo workspace root | `cargo fmt --all -- --check` |
| Native Iced | Cargo workspace root | `cargo check --workspace --all-targets` |
| Native Iced | Cargo workspace root | `cargo test --workspace` |
| Native Iced | Cargo workspace root | `cargo build --workspace --release` |
| Legacy | Repository root | `npx --no-install tsc --noEmit` |
| Legacy | Repository root | `npm run build` |
| Legacy | `src-tauri` | `cargo check` |

Use Iced visual tests or screenshots for affected UI behavior. `iced_remote` may be integrated as an optional development/testing feature only. Test native capture, playback, permissions, IME, storage opening and installers on actual Windows and macOS targets before releasing the migration. Record any verification that cannot be completed in the current environment.

## Target directory layout

Introduce the Cargo workspace and migrate feature modules incrementally. The proposed two-crate layout separates reusable Rust services from the native desktop application. Create directories as their features are migrated.

```text
Cargo.toml                    Native Rust workspace
crates/
  loopin-core/
    Cargo.toml
    src/
      lib.rs                  Application service interfaces
      db/                     SQLite, migrations, queries and settings
      meetings/               Meeting models and operations
      recording/              Native capture, media encoding and disk streaming
      playback/               Media decoding, seeking and waveform data
      auth/                   Google OAuth, tokens and session lifecycle
      drive/                  Drive sync, restore and naming
      secrets/                Credential Manager and Keychain
      transcription/          Live and post-meeting transcription services
      summary/                AI summary and action items
      export/                 Markdown, text and PDF generation
      i18n/                   Rust locale resources and callback templates
  loopin-desktop/
    Cargo.toml
    src/
      main.rs                 Iced application entry point
      app.rs                  Application state, messages, update and subscriptions
      components/             Shared widgets, dialogs and controls
      features/               Meetings, recording, playback, notes, AI, sync, settings
      theme/                  Light/dark palettes, typography and spacing
      platform/               Native dialogs, browser/Finder/Explorer and windows
    assets/                   Local fonts, icons and UI assets
```

## Project skills

Read the relevant installed skill before working in its area.

| Skill | Use |
| --- | --- |
| [iced](.agents/skills/iced/SKILL.md) | Application architecture, widgets, layout, tasks and subscriptions |
| [iced-rs](.agents/skills/iced-rs/SKILL.md) | Iced 0.14 API, canonical examples, custom widgets, Canvas and rendering diagnostics |
| [iced-design](.agents/skills/iced-design/SKILL.md) | Native UI design, visual review and optional headless testing |
| [rust-workspace](.agents/skills/rust-workspace/SKILL.md) | Workspace and crate boundaries |
| [rust-concurrency](.agents/skills/rust-concurrency/SKILL.md) | Background tasks, bounded queues, synchronization and shutdown |
| [rust-crate-discovery](.agents/skills/rust-crate-discovery/SKILL.md) | Selection and validation of native Rust dependencies |
| [rust-performance](.agents/skills/rust-performance/SKILL.md) | CPU, memory, latency and binary size measurement |
| [rust-testing](.agents/skills/rust-testing/SKILL.md) | Unit, integration and regression testing |
| [Google Desktop OAuth](.agents/skills/google-desktop-oauth/SKILL.md) | OAuth, PKCE, secure token refresh and Drive sync with native browser-opening integration in Iced |
| [Trilingual UI](.agents/skills/trilingual-ime-ui/SKILL.md) | Locale parity, language independence, IME and print requirements adapted to native Iced |
| [Tauri v2 Desktop](.agents/skills/tauri-v2-desktop/SKILL.md) | Maintenance and migration of the legacy Tauri application |

For Iced API conflicts, use `iced-rs` and version-pinned upstream documentation. Project requirements and the chosen native architecture take precedence over framework-specific legacy examples.
