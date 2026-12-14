import type { TranslationSchema } from "./types";

export const en = {
  "common": {
    "appName": "MeetLite",
    "cancel": "Cancel",
    "retry": "Retry",
    "loading": "Loading…",
    "dismiss": "Dismiss",
    "save": "Save",
    "delete": "Delete"
  },
  "sidebar": {
    "library": "Meeting library",
    "meetings": "Meetings",
    "newMeeting": "New meeting",
    "untitled": "Untitled meeting",
    "search": "Search meetings…",
    "searchLabel": "Search meetings",
    "clearSearch": "Clear search",
    "empty": "No meetings yet.",
    "noResults": "No matching meetings.",
    "more": "Load more",
    "deleteTitle": "Delete meeting?",
    "deleteBody": "This will delete the meeting and its recording from this device.",
    "deleteLabel": "Delete meeting",
    "offline": "On-device storage"
  },
  "workspace": {
    "emptyTitle": "Start a meeting",
    "emptyBody": "Create a meeting or choose one from your library.",
    "selectedTitle": "Meeting workspace",
    "selectedBody": "Your meeting is saved on this device.",
    "overview": "Overview",
    "created": "Created",
    "duration": "Duration",
    "status": "Storage status"
  },
  "searchFields": {
    "title": "Title",
    "tags": "Tags",
    "notes": "Notes",
    "transcript": "Transcript"
  },
  "recorder": {
    "screen": "Record screen",
    "audio": "Record audio only",
    "importAudio": "Import audio",
    "start": "Start recording",
    "pause": "Pause recording",
    "resume": "Resume recording",
    "stop": "Stop recording",
    "preview": "Preview",
    "mic": "Microphone",
    "systemAudio": "System audio",
    "mute": "Mute",
    "unmute": "Unmute",
    "volume": "Volume",
    "switchWindow": "Switch window",
    "activeSource": "Active source"
  },
  "audioWarnings": {
    "noSystemAudio": "The selected window is not sharing system audio. Video and any available microphone audio will still be recorded.",
    "micDenied": "Allow MeetLite to use the microphone in Windows privacy settings.",
    "micUnavailable": "No microphone is available.",
    "sourceEnded": "Window sharing ended.",
    "reselectWindow": "Choose a window again"
  },
  "noteEditor": {
    "title": "Notes",
    "placeholder": "Write meeting notes…",
    "edit": "Edit",
    "preview": "Preview",
    "heading": "Heading",
    "bold": "Bold",
    "italic": "Italic",
    "checklist": "Checklist",
    "insertTimestamp": "Insert timestamp",
    "timestampShortcut": "Insert timestamp (Ctrl+T)",
    "saved": "Saved"
  },
  "transcript": {
    "title": "Transcript",
    "live": "Live transcription",
    "postMeeting": "Transcribe recording",
    "processing": "Transcribing…",
    "empty": "No transcript yet.",
    "unavailable": "Live transcription is unavailable. You can transcribe the recording after the meeting."
  },
  "bookmarks": {
    "title": "Bookmarks",
    "add": "Add bookmark",
    "shortcut": "Add bookmark (Ctrl+B)",
    "label": "Bookmark label",
    "empty": "No bookmarks yet."
  },
  "mediaPlayer": {
    "title": "Recording",
    "play": "Play",
    "pause": "Pause playback",
    "back": "Back 10 seconds",
    "forward": "Forward 10 seconds",
    "speed": "Playback speed",
    "seek": "Playback position",
    "waveform": "Audio waveform",
    "unavailable": "The recording file is unavailable on this device."
  },
  "templates": {
    "title": "Note templates",
    "apply": "Apply template",
    "dailyStandup": "Daily standup",
    "clientMeeting": "Client meeting",
    "oneOnOne": "1-on-1",
    "projectReview": "Project review"
  },
  "googleAuth": {
    "signIn": "Sign in with Google",
    "signOut": "Sign out",
    "signing_in": "Signing in…",
    "signed_in": "Signed in",
    "signed_out": "Signed out",
    "reauth_required": "Sign in again to continue."
  },
  "driveSync": {
    "local_only": "Local only",
    "syncing": "Syncing",
    "synced": "Synced to Drive",
    "sync_error": "Sync error",
    "syncNow": "Sync now",
    "restore": "Restore from Drive",
    "uploadMedia": "Uploading recording…",
    "uploadMetadata": "Uploading meeting data…"
  },
  "aiSummary": {
    "title": "AI summary",
    "generate": "Generate summary",
    "generating": "Generating summary…",
    "executiveSummary": "Executive summary",
    "keyDecisions": "Key decisions",
    "actionItems": "Action items",
    "assignee": "Assignee",
    "dueDate": "Due date",
    "completed": "Completed"
  },
  "settings": {
    "title": "Settings",
    "uiLanguage": "Interface language",
    "spokenLanguage": "Spoken language",
    "whisperLanguage": "Transcription language",
    "summaryLanguage": "Summary language",
    "auto": "Auto detect",
    "matchUi": "Match interface",
    "theme": "Theme",
    "light": "Light",
    "dark": "Dark",
    "enableLight": "Switch to light theme",
    "enableDark": "Switch to dark theme",
    "aiProvider": "AI provider",
    "whisperProvider": "Whisper provider",
    "apiKey": "API key",
    "baseUrl": "Base URL",
    "model": "Model",
    "custom": "Custom"
  },
  "languageButtons": {
    "vi": "VI",
    "en": "EN",
    "ja": "日本語"
  },
  "languageNames": {
    "vi": "Vietnamese",
    "en": "English",
    "ja": "Japanese"
  },
  "export": {
    "title": "Export meeting",
    "md": "Markdown (.md)",
    "txt": "Plain text (.txt)",
    "pdf": "PDF (.pdf)",
    "print": "Print"
  },
  "errors": {
    "invalid_input": "Some of the information entered is invalid.",
    "not_found": "The requested item could not be found.",
    "conflict": "The data changed. Reload it and try again.",
    "busy": "MeetLite is finishing another operation. Please try again.",
    "cancelled": "The operation was canceled.",
    "permission_denied": "MeetLite does not have permission to do this.",
    "unsupported_media": "This media format is unsupported.",
    "capture_unavailable": "Could not start recording.",
    "capture_degraded": "One recording source is unavailable.",
    "capture_interrupted": "Recording was interrupted.",
    "empty_recording": "The recording contains no data.",
    "out_of_order": "Expected recording chunk {expectedSequence}.",
    "limit_exceeded": "The limit of {max} was exceeded.",
    "disk_io": "Could not read or write a local file.",
    "database": "Could not access the meeting database.",
    "credentials_unavailable": "Could not access saved credentials.",
    "auth_required": "Sign in to continue.",
    "reauth_required": "Sign in again to continue.",
    "oauth_failed": "Could not sign in with Google.",
    "timeout": "The operation timed out. Try again.",
    "key_missing": "Add an API key in Settings.",
    "provider_rejected": "The provider rejected the request.",
    "invalid_response": "The provider returned an invalid response.",
    "rate_limited": "Too many requests. Wait a moment and try again.",
    "network": "Could not connect. Check your connection and try again.",
    "invalid_restore": "The backup data is invalid.",
    "print_failed": "Could not prepare the print output.",
    "internal": "Something went wrong. Please try again."
  }
} satisfies TranslationSchema;
