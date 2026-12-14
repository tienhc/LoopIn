---
name: tauri-v2-desktop
description: Implement or review MeetLite's Tauri v2 configuration, Windows WebView2 capture, recording IPC, local media playback, and NSIS or MSI packaging.
---

# Tauri v2 desktop

Read the repository `AGENTS.md` and PRD §§2, 4.1, and 4.3.

## Configuration and permissions

- In `src-tauri/tauri.conf.json`, use the Tauri v2 schema `https://schema.tauri.app/config/2`. Put Vite integration under `build` using `beforeDevCommand`, `devUrl`, `beforeBuildCommand`, and `frontendDist`. Match the dev URL to Vite and use `../dist` for its default production output. Put window definitions under `app.windows` and packaging under `bundle`.
- In `src-tauri/capabilities/default.json`, use `../gen/schemas/desktop-schema.json`, identifier `default`, and the exact labels of the trusted local app windows or webviews that need access. Keep remote access disabled. Grant only the required core or plugin permission identifiers from the generated schema. Scope any filesystem access to its operation and path. Use the dialog-selected path for import or export and verify it in Rust before I/O. Register each used v2 plugin in Rust.
- Enable Tauri's Cargo feature `protocol-asset`. Set `app.security.assetProtocol.enable` to `true` and `app.security.assetProtocol.scope` to exactly `["$APPLOCALDATA/recordings/**"]`. Allow `asset:` and Windows `http://asset.localhost` in the CSP's `media-src`. Keep the database and other contents of app-local data outside this scope. Resolve recording IDs to checked paths beneath `app_local_data_dir()/recordings/` in Rust, then pass the resolved paths to `convertFileSrc` from `@tauri-apps/api/core`.

See [Tauri v2 configuration](https://v2.tauri.app/reference/config/), [capabilities](https://v2.tauri.app/security/capabilities/), and [asset protocol scope](https://v2.tauri.app/security/asset-protocol/).

## Windows capture

- In Windows-only Rust setup, use `WebviewWindow::with_webview` and the WebView2 controller to obtain `CoreWebView2` on its owning thread. Use bindings compatible with the pinned Tauri/Wry versions. Handle `PermissionRequested` for microphone requests from the trusted app origin and leave consent to the WebView2 prompt or explicit per-origin user choice. Leave unrelated permissions at their normal defaults. Keep the requester checks valid for both development and packaged origins. Request the microphone separately with `getUserMedia({ audio: true, video: false })` and handle denial, missing hardware, and Windows privacy restrictions with localized feedback.
- Use `ICoreWebView2_27::add_ScreenCaptureStarting` where supported to gate `getDisplayMedia` to the trusted app frame. Allow its native picker to proceed for eligible requests and cancel untrusted requests. Check runtime interface availability and preserve the native picker when the hook is unavailable. Start capture or reselect from a focused user gesture each time. Use `video: { displaySurface: "window", frameRate: 30 }` and `audio: true`, with `systemAudio: "include"` and `selfBrowserSurface: "exclude"` where supported. Treat the options as hints and keep the available window, tab, and screen choices.
- Keep the 1280×720 letterboxed canvas and mixed audio destination stable when switching windows. Drive the canvas with a timer and feed `captureStream(30)` to `MediaRecorder`. Select `video/webm;codecs=vp8,opus` when supported and otherwise try `video/webm`. Mix microphone and system audio with independent gains and metering. Handle missing display audio with video plus mic and a localized hint. When the source ends, fall back to audio-only or pause and offer localized window reselection. Keep the native `cpal` WASAPI audio-only mode writing mixed loopback and microphone to WAV.
- Import `.mp3`, `.wav`, `.webm`, and `.m4a` through the v2 file dialog and copy accepted media into the recordings directory before attaching it to a meeting.

See [Tauri native WebView access](https://docs.rs/tauri/latest/tauri/webview/struct.WebviewWindow.html), [WebView2 screen capture events](https://learn.microsoft.com/en-us/microsoft-edge/webview2/reference/win32/icorewebview2_27?view=webview2-1.0.4370.26), and [display capture requirements](https://developer.mozilla.org/en-US/docs/Web/API/MediaDevices/getDisplayMedia).

## Binary recording IPC and Windows bundles

- Request `MediaRecorder` chunks every 5 seconds. Convert each blob asynchronously to an `ArrayBuffer` and send it as the raw payload of `invoke("append_recording_chunk", bytes, { headers })` from `@tauri-apps/api/core`. Carry recording ID and sequence in headers. Read `tauri::ipc::Request` with `InvokeBody::Raw` in the registered Rust command. Send media as bytes and reserve events or channels for small progress and state messages.
- Validate the active session, sequence, and chunk size in Rust. Serialize appends per recording, cap pending work, and handle backpressure or disk failure with a recoverable stop and localized error. Write and flush off the UI thread. Acknowledge only after the chunk is committed to disk and make retries safe against duplicate appends. On stop, drain the final `dataavailable` chunk before marking the file complete. Keep partial files recoverable after interruption.
- Set `bundle.active` to `true` and `bundle.targets` to `["nsis", "msi"]`. Build on Windows with the Tauri v2 CLI. Expect an NSIS setup `.exe` and a WiX Toolset v3 `.msi`. Configure WebView2 deployment under `bundle.windows.webviewInstallMode`. Use `offlineInstaller` for self-contained installation on Windows machines without WebView2 or internet access. Verify installation, capture consent, cancellation, playback, and final chunk handling on Windows.

See [raw command IPC](https://v2.tauri.app/develop/calling-rust/) and [Windows installers](https://v2.tauri.app/distribute/windows-installer/).
