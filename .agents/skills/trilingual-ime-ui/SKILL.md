---
name: trilingual-ime-ui
description: Implement or review MeetLite's Vietnamese, English, and Japanese dictionaries, language controls, React IME behavior, and print-ready PDF views.
---

# Trilingual UI, IME, and print

Read the repository `AGENTS.md` and PRD §§3, 4.2, 4.3, and 4.5.

## Typed dictionaries

- Define `UiLanguage` as `"vi" | "en" | "ja"` and one canonical `TranslationSchema` in `src/i18n/`. Validate each dictionary with `satisfies TranslationSchema` and the locale map with `satisfies Record<UiLanguage, TranslationSchema>`. Use typed keys and named interpolation parameters. Add all three translations together and check interpolation parameter parity.
- Use dictionaries for visible text, accessible names, tooltips, placeholders, validation, status badges, toasts, templates, print headings, and error copy. Resolve Rust IPC message identifiers and typed parameters via the same UI translation layer. Keep all three locale variants of Rust-rendered callback pages in Rust-accessible resources. Render user and AI content as content.
- On first launch, match the OS locale's language subtag against supported UI locales and fall back to `vi`. Persist the selected UI language in SQLite and update the document's `lang` on changes. Apply the corresponding `lang` to transcription or summary content when known.

## Independent language settings

| Setting | Supported values | Consumer |
| --- | --- | --- |
| UI language | `vi`, `en`, `ja` | UI dictionaries, OAuth `hl`, and OAuth callback copy |
| Spoken language | `vi-VN`, `en-US`, `ja-JP` | Live `SpeechRecognition.lang` |
| Post-meeting transcription language | `auto`, `vi`, `en`, `ja` | Whisper request. Omit the language hint for `auto` |
| AI summary language | Match UI, `vi`, `en`, `ja` | Summary prompt. Resolve Match UI to the current UI language at generation time |

Keep selections independent in state. A change to one setting affects its consumer and only changes the summary target through an explicit Match UI selection. If live speech recognition is unavailable, show a localized fallback and preserve access to post-meeting transcription.

## React IME behavior

- Register `onCompositionStart` and `onCompositionEnd` on every text editing surface, including Markdown, titles, bookmark labels, and search. Track composition in a ref so keyboard and editor handlers see updates synchronously. Handle native `compositionstart` and `compositionend` where editor libraries or global listeners use DOM events.
- In React keyboard handlers check the composition ref and `e.nativeEvent.isComposing`. In native or global keyboard handlers check the active editor's composition state and `event.isComposing`. Exit before `preventDefault()`, editor commands, or submit actions when composing. Apply this guard to Enter, Escape, `Ctrl+T`, `Ctrl+B`, and any other application shortcut.
- Keep controlled draft values in sync with the browser during composition. Defer formatting, shortcut edits, normalization, committed autosave, and search dispatch that would interfere until composition ends. Commit from the resulting input value once. Avoid manually appending `compositionend.data` or resetting the caret. Verify Vietnamese Telex and VNI input, Japanese candidate confirmation with Enter, normal shortcuts after committing, and duplicate-free autosave.

[React composition events](https://react.dev/reference/react-dom/components/common) · [KeyboardEvent.isComposing](https://developer.mozilla.org/en-US/docs/Web/API/KeyboardEvent/isComposing)

## Typography and PDF export

- Use the PRD font stack in both screen and print styles: `"Inter", "Segoe UI", "Noto Sans JP", "Yu Gothic UI", "Meiryo", sans-serif`. Ensure needed fonts are available offline via installed fallbacks or packaged assets. Verify Vietnamese tone marks and Japanese Kana/Kanji in generated PDFs.
- Render a dedicated print view and use `@media print` plus `@page` margins. Use readable light colors, remove interactive chrome, expand clipped or scrollable content, wrap long content, and keep headings with the next block. Keep text selectable. Wait for the print view and fonts before calling `window.print()` for interactive printing or PDF selection.
- Use the Tauri v2 Save Dialog for `.md` and `.txt` exports and for direct PDF export to a chosen path. For that PDF path, render the same print view and use WebView2's native `PrintToPdf` API from Rust. The interactive `window.print()` flow uses the system print dialog and has no path argument. Verify multi-page PDF output in all three UI locales.

[Print CSS](https://developer.mozilla.org/en-US/docs/Web/CSS/Guides/Media_queries/Printing) · [WebView2 printing and PDF APIs](https://learn.microsoft.com/en-us/microsoft-edge/webview2/how-to/print)
