import { invoke } from "@tauri-apps/api/core";
import { en } from "../i18n/en";
import type { TranslationSchema } from "../i18n/types";
import type {
  ActionItem, ActionItemInput, Bookmark, BookmarkInput, ChildRef, CreateMeetingInput,
  ErrorKey, IpcError, ListInput, Meeting, MeetingPage, MeetingRef, SaveSegmentsInput,
  SearchInput, SearchPage, SettingInput, Settings, TranscriptSegment, UpdateMeetingInput,
  ChunkAck, ChunkHeaders, FinalizeScreenInput, RecordingSession, RecoveryEntry,
  SavedRecording, SessionRef, StartScreenInput, StartWasapiInput, WasapiStarted,
  AuthState, DriveSyncResult, DrivePullResult, UiLanguage, SaveApiKeyInput, KeyRef,
  TranscribeInput, SummaryInput, ExportInput, ExportResult,
} from "../types/meeting";

type Commands = {
  google_login: [{ uiLang: UiLanguage }, AuthState];
  google_cancel_login: [undefined, null];
  google_logout: [undefined, AuthState];
  google_get_auth_state: [undefined, AuthState];
  drive_sync_meeting: [MeetingRef, DriveSyncResult];
  drive_pull_meetings: [undefined, DrivePullResult];
  save_api_key: [SaveApiKeyInput, null];
  has_api_key: [KeyRef, boolean];
  delete_api_key: [KeyRef, null];
  transcribe_meeting_whisper: [TranscribeInput, TranscriptSegment[]];
  generate_meeting_summary: [SummaryInput, Meeting];
  export_meeting_file: [ExportInput, ExportResult];
  list_meetings: [ListInput, MeetingPage];
  get_meeting: [MeetingRef, Meeting];
  create_meeting: [CreateMeetingInput, Meeting];
  update_meeting: [UpdateMeetingInput, Meeting];
  delete_meeting: [MeetingRef, null];
  search_meetings: [SearchInput, SearchPage];
  save_transcript_segments: [SaveSegmentsInput, TranscriptSegment[]];
  upsert_bookmark: [BookmarkInput, Bookmark];
  delete_bookmark: [ChildRef, null];
  upsert_action_item: [ActionItemInput, ActionItem];
  delete_action_item: [ChildRef, null];
  get_settings: [undefined, Settings];
  set_setting: [SettingInput, Settings];
  start_recording_session: [StartScreenInput, RecordingSession];
  finalize_recording_session: [FinalizeScreenInput, SavedRecording];
  recover_incomplete_recordings: [undefined, RecoveryEntry[]];
  start_wasapi_recording: [StartWasapiInput, WasapiStarted];
  pause_wasapi_recording: [SessionRef, RecordingSession];
  resume_wasapi_recording: [SessionRef, RecordingSession];
  stop_wasapi_recording: [SessionRef, SavedRecording];
  set_wasapi_gains: [SessionRef & { mic: number; system: number }, null];
  import_audio_file: [MeetingRef, SavedRecording];
};

export function normalizeIpcError(error: unknown): IpcError {
  const fallback: IpcError = { messageKey: "internal", retryable: false, details: null };
  if (typeof error !== "object" || error === null) return fallback;

  const { messageKey, retryable, details } = error as Partial<IpcError>;
  if (typeof messageKey !== "string" || !Object.hasOwn(en.errors, messageKey)
      || typeof retryable !== "boolean") return fallback;

  if (messageKey === "out_of_order") {
    if (details?.kind !== "sequence" || !Number.isSafeInteger(details.expectedSequence)
        || details.expectedSequence < 0 || details.expectedSequence > 0xffffffff) return fallback;
    return { messageKey, retryable, details: { kind: "sequence", expectedSequence: details.expectedSequence } };
  }
  if (messageKey === "limit_exceeded") {
    if (details?.kind !== "limit" || !Number.isSafeInteger(details.max) || details.max < 0) return fallback;
    return { messageKey, retryable, details: { kind: "limit", max: details.max } };
  }
  return details === null ? { messageKey: messageKey as ErrorKey, retryable, details: null } : fallback;
}

export function formatIpcError(error: unknown, t: TranslationSchema, locale: string): string {
  const { messageKey, details } = normalizeIpcError(error);
  const message = t.errors[messageKey];
  const number = new Intl.NumberFormat(locale);
  if (details?.kind === "sequence") return message.replace("{expectedSequence}", number.format(details.expectedSequence));
  if (details?.kind === "limit") return message.replace("{max}", number.format(details.max));
  return message;
}

async function call<K extends keyof Commands>(command: K, input: Commands[K][0]): Promise<Commands[K][1]> {
  try {
    return await invoke<Commands[K][1]>(command, input === undefined ? undefined : { input });
  } catch (error) {
    throw normalizeIpcError(error);
  }
}

export const tauriApi = {
  googleLogin: (uiLang: UiLanguage) => call("google_login", { uiLang }),
  googleCancelLogin: () => call("google_cancel_login", undefined),
  googleLogout: () => call("google_logout", undefined),
  googleAuthState: () => call("google_get_auth_state", undefined),
  driveSync: (input: MeetingRef) => call("drive_sync_meeting", input),
  drivePull: () => call("drive_pull_meetings", undefined),
  saveApiKey: (input: SaveApiKeyInput) => call("save_api_key", input),
  hasApiKey: (input: KeyRef) => call("has_api_key", input),
  deleteApiKey: (input: KeyRef) => call("delete_api_key", input),
  transcribe: (input: TranscribeInput) => call("transcribe_meeting_whisper", input),
  generateSummary: (input: SummaryInput) => call("generate_meeting_summary", input),
  exportMeeting: (input: ExportInput) => call("export_meeting_file", input),
  list_meetings: (input: ListInput) => call("list_meetings", input),
  get_meeting: (input: MeetingRef) => call("get_meeting", input),
  create_meeting: (input: CreateMeetingInput) => call("create_meeting", input),
  update_meeting: (input: UpdateMeetingInput) => call("update_meeting", input),
  delete_meeting: (input: MeetingRef) => call("delete_meeting", input),
  search_meetings: (input: SearchInput) => call("search_meetings", input),
  save_transcript_segments: (input: SaveSegmentsInput) => call("save_transcript_segments", input),
  upsert_bookmark: (input: BookmarkInput) => call("upsert_bookmark", input),
  delete_bookmark: (input: ChildRef) => call("delete_bookmark", input),
  upsert_action_item: (input: ActionItemInput) => call("upsert_action_item", input),
  delete_action_item: (input: ChildRef) => call("delete_action_item", input),
  get_settings: () => call("get_settings", undefined),
  set_setting: (input: SettingInput) => call("set_setting", input),
  startRecordingSession: (input: StartScreenInput) => call("start_recording_session", input),
  async appendRecordingChunk(bytes: Uint8Array<ArrayBuffer>, input: ChunkHeaders) {
    try {
      return await invoke<ChunkAck>("append_recording_chunk", bytes.buffer, { headers: {
        "x-meetlite-session-id": input.sessionId,
        "x-meetlite-sequence": String(input.sequence),
        "x-meetlite-active-ms": String(input.activeMs),
      } });
    } catch (error) {
      throw normalizeIpcError(error);
    }
  },
  finalizeRecordingSession: (input: FinalizeScreenInput) => call("finalize_recording_session", input),
  recoverIncompleteRecordings: () => call("recover_incomplete_recordings", undefined),
  startWasapi: (input: StartWasapiInput) => call("start_wasapi_recording", input),
  pauseWasapi: (input: SessionRef) => call("pause_wasapi_recording", input),
  resumeWasapi: (input: SessionRef) => call("resume_wasapi_recording", input),
  stopWasapi: (input: SessionRef) => call("stop_wasapi_recording", input),
  setWasapiGains: (input: Commands["set_wasapi_gains"][0]) => call("set_wasapi_gains", input),
  importAudio: (input: MeetingRef) => call("import_audio_file", input),
};
