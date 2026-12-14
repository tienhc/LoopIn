# MeetLite project governance

Read [docs/PRD.md](docs/PRD.md) before changing the project. MeetLite is an offline-first Windows desktop meeting assistant for screen and WASAPI audio recording, timestamped Markdown notes, transcription, multilingual AI summaries, and optional sync to the user's Google Drive.

## Immutable tech stack

- Tauri v2 with Rust, `@tauri-apps/api` v2, `@tauri-apps/cli` v2, and the v2 opener, dialog, and filesystem plugins.
- Vite, React 18, TypeScript with `strict: true`, Tailwind CSS, `lucide-react`, and Zustand.
- Rust-managed SQLite using `rusqlite` with the `bundled` feature. Keep the database in `app_local_data_dir()` and persist theme and UI language there. Stream media to `app_local_data_dir()/recordings/`.
- Rust `cpal` with Windows WASAPI for native system loopback and microphone capture, `keyring` with Windows Credential Manager for secrets, and `reqwest` for OAuth, Drive, and BYOK HTTP requests.

## Hard architecture rules

1. **Tauri v2 only.** Keep frontend permissions in `src-tauri/capabilities/default.json`. Use `@tauri-apps/api` v2 modules such as `@tauri-apps/api/core` and v2 `tauri-plugin-*` crates or their `@tauri-apps/plugin-*` packages where needed. Never use the v1 `tauri.conf.json` allowlist, `@tauri-apps/api/tauri`, or `tauri::api::*`. Check unfamiliar APIs against the documentation for the versions in use.
2. **Localize every app-authored user-facing string.** Every key must have a `vi`, `en`, and `ja` value. React components render dictionary entries for visible and accessible copy, including placeholders, banners, shortcuts' labels, toasts, and templates. Rust IPC returns stable message keys and safe typed parameters. Render HTML callback pages and any other Rust-owned user-facing copy from Rust-accessible locale resources. Never surface raw backend errors as UI text.
3. **Keep secrets in Rust.** Never hardcode AI or Whisper API keys in source, bundles, or binaries. Persist Google OAuth tokens and user BYOK secrets only through `keyring`. Never write secrets to SQLite or `localStorage`. Never log OAuth tokens or API keys to stdout, stderr, or the browser console, including through request or error dumps.
4. **Guard IME composition at every input boundary.** Every text input, Markdown editor, and shortcut handler must track composition start/end and check `isComposing` on native events, including `e.nativeEvent.isComposing` in React keyboard handlers. Apply the guard before submit, command, or text-rewriting behavior so Vietnamese Telex/VNI and Japanese IME can commit text normally.

## Mandatory verification gate

Before finishing any coding phase, run all three checks and fix every error. Rerun until all three pass and report their results.

| Working directory | Command |
| --- | --- |
| Repository root | `tsc --noEmit` using the project's local TypeScript compiler, for example `npx --no-install tsc --noEmit` |
| Repository root | `npm run build` |
| `src-tauri` | `cargo check` |

## Directory layout convention

The PRD defines feature boundaries and names specific paths, but provides no source tree. This is the canonical Phase 1 convention derived from those boundaries. Create directories as their features are implemented.

```text
src/
  main.tsx
  App.tsx
  components/                 Shared UI
  features/
    meetings/                 Meeting workspace, library, and Unicode search
    recording/                Display capture, media import, and recording controls
    playback/                 Recorded media, waveform, and seeking
    notes/                    Markdown, templates, timestamps, and bookmarks
    transcription/            Live and post-meeting transcription
    summary/                  AI summary and action items
    sync/                     Google sign-in and Drive sync controls
    export/                   Print view and export controls
    settings/                 Theme, languages, and BYOK settings
  i18n/                       TranslationSchema and vi/en/ja dictionaries
  lib/                        Typed Tauri IPC and shared utilities
  stores/                     Zustand state
  styles/                     Tailwind entry and print CSS
src-tauri/
  Cargo.toml
  build.rs
  tauri.conf.json
  capabilities/
    default.json
  icons/                      Windows bundle icons
  src/
    main.rs
    lib.rs                    Tauri setup and command registration
    commands/                 IPC entry points and response types
    db/                       SQLite schema, migrations, queries, and settings
    recording/                WebView2 setup, WASAPI, import, and disk streaming
    auth/                     Google Desktop OAuth and token lifecycle
    drive/                    Drive v3 sync, restore, and naming
    secrets/                  Windows Credential Manager access
    transcription/            Whisper uploads
    summary/                  OpenAI-compatible client
    export/                   Native export operations
    i18n/                     Rust-owned vi/en/ja resources and callback templates
```

Read the relevant project skill before changing [desktop capture, IPC, or bundling](.agents/skills/tauri-v2-desktop/SKILL.md), [Google OAuth or Drive sync](.agents/skills/google-desktop-oauth/SKILL.md), or [translations, language settings, IME, or print](.agents/skills/trilingual-ime-ui/SKILL.md).
