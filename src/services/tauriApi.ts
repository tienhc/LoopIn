import { invoke } from "@tauri-apps/api/core";
import { en } from "../i18n/en";
import type { TranslationSchema } from "../i18n/types";
import type {
  ActionItem, ActionItemInput, Bookmark, BookmarkInput, ChildRef, CreateMeetingInput,
  ErrorKey, IpcError, ListInput, Meeting, MeetingPage, MeetingRef, SaveSegmentsInput,
  SearchInput, SearchPage, SettingInput, Settings, TranscriptSegment, UpdateMeetingInput,
} from "../types/meeting";

type Commands = {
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
};
