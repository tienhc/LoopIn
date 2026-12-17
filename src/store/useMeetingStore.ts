import { create } from "zustand";
import { normalizeIpcError, tauriApi } from "../services/tauriApi";
import type {
  Bookmark, CreateMeetingInput, Id, IpcError, ListCursor, Meeting, MeetingCard, MeetingChange,
  SavedRecording, SearchCursor, SearchField, TranscriptSegment,
} from "../types/meeting";

type LibraryItem = { meeting: MeetingCard; field: SearchField | null };
const pageLimit = 50;

interface MeetingState {
  query: string;
  items: LibraryItem[];
  listCursor: ListCursor | null;
  searchCursor: SearchCursor | null;
  listPending: boolean;
  listError: IpcError | null;
  selectedId: Id | null;
  selected: Meeting | null;
  selectionError: IpcError | null;
  setQuery: (query: string) => void;
  refresh: () => Promise<void>;
  loadMore: () => Promise<void>;
  select: (id: Id) => Promise<void>;
  reloadSelected: () => Promise<void>;
  createMeeting: (input: CreateMeetingInput) => Promise<void>;
  deleteMeeting: (id: Id) => Promise<void>;
  applyChange: (change: MeetingChange, meeting: Meeting) => void;
  applyMeeting: (meeting: Meeting) => void;
  applyRecording: (saved: SavedRecording) => void;
  applySegments: (id: Id, segments: TranscriptSegment[]) => void;
  applyBookmark: (meetingId: Id, id: Id, bookmark: Bookmark | null) => void;
}

export const useMeetingStore = create<MeetingState>((set, get) => {
  let listGeneration = 0;
  let detailGeneration = 0;
  let debounce: ReturnType<typeof setTimeout> | undefined;

  async function fetchPage(append: boolean) {
    const { query, listCursor, searchCursor, items } = get();
    const generation = ++listGeneration;
    set({ listPending: true, listError: null });
    try {
      if (query) {
        const page = await tauriApi.search_meetings({ query, limit: pageLimit, cursor: append ? searchCursor : null });
        if (generation !== listGeneration) return;
        set({ items: append ? [...items, ...page.items] : page.items, searchCursor: page.nextCursor, listCursor: null });
      } else {
        const page = await tauriApi.list_meetings({ limit: pageLimit, cursor: append ? listCursor : null });
        if (generation !== listGeneration) return;
        const cards = page.items.map((meeting) => ({ meeting, field: null }));
        set({ items: append ? [...items, ...cards] : cards, listCursor: page.nextCursor, searchCursor: null });
      }
    } catch (error) {
      if (generation === listGeneration) set({ listError: normalizeIpcError(error) });
    } finally {
      if (generation === listGeneration) set({ listPending: false });
    }
  }

  return {
    query: "", items: [], listCursor: null, searchCursor: null, listPending: true, listError: null,
    selectedId: null, selected: null, selectionError: null,
    setQuery(value) {
      const query = value.trim();
      if (query === get().query) return;
      ++listGeneration;
      clearTimeout(debounce);
      set({ query, items: [], listCursor: null, searchCursor: null, listPending: true, listError: null });
      debounce = setTimeout(() => void fetchPage(false), 150);
    },
    async refresh() {
      clearTimeout(debounce);
      set({ listCursor: null, searchCursor: null });
      await fetchPage(false);
    },
    async loadMore() {
      const { listPending, listCursor, searchCursor } = get();
      if (!listPending && (listCursor || searchCursor)) await fetchPage(true);
    },
    async select(id) {
      const generation = ++detailGeneration;
      set({ selectedId: id, selected: null, selectionError: null });
      try {
        const selected = await tauriApi.get_meeting({ meetingId: id });
        if (generation === detailGeneration) set({ selected });
      } catch (error) {
        if (generation === detailGeneration) set({ selectionError: normalizeIpcError(error) });
      }
    },
    async reloadSelected() {
      const original = get().selected;
      if (!original) return;
      const generation = detailGeneration;
      const selected = await tauriApi.get_meeting({ meetingId: original.card.id }).catch(() => null);
      const current = get().selected;
      if (selected && current && detailGeneration === generation && selected.card.updatedAt >= current.card.updatedAt) {
        set({ selected });
      }
    },
    async createMeeting(input) {
      const selected = await tauriApi.create_meeting(input);
      ++detailGeneration;
      set({ selected, selectedId: selected.card.id, selectionError: null });
      await get().refresh();
    },
    async deleteMeeting(id) {
      await tauriApi.delete_meeting({ meetingId: id });
      if (get().selectedId === id) {
        ++detailGeneration;
        set({ selected: null, selectedId: null, selectionError: null });
      }
      await get().refresh();
    },
    applyChange(change, meeting) {
      const selected = get().selected;
      if (selected?.card.id !== meeting.card.id) return;
      const card = { ...selected.card, syncStatus: meeting.card.syncStatus, updatedAt: Math.max(selected.card.updatedAt, meeting.card.updatedAt) };
      if (change.field === "title") card.title = meeting.card.title;
      if (change.field === "tags") card.tags = meeting.card.tags;
      if (change.field === "spoken_language") card.spokenLanguage = meeting.card.spokenLanguage;
      set({ items: get().items.map((item) => item.meeting.id === card.id ? { ...item, meeting: card } : item), selected: {
        ...selected, card,
        notesMarkdown: change.field === "notes_markdown" ? meeting.notesMarkdown : selected.notesMarkdown,
      } });
    },
    applyMeeting(meeting) {
      const selected = get().selected;
      if (selected?.card.id === meeting.card.id) {
        set({
          selected: meeting,
          items: get().items.map((item) => item.meeting.id === meeting.card.id
            ? { ...item, meeting: meeting.card }
            : item),
        });
      }
      void get().refresh();
    },
    applyRecording({ meeting, media, recording }) {
      const selected = get().selected;
      if (selected?.card.id === meeting.id) {
        const recordings = [
          ...selected.recordings.filter((item) => item.id !== recording.id),
          recording,
        ].sort((a, b) => a.sortOrder - b.sortOrder || a.createdAt - b.createdAt || a.id.localeCompare(b.id));
        set({ selected: { ...selected, media, recordings, card: {
          ...selected.card, durationMs: meeting.durationMs, recordingMode: meeting.recordingMode,
          syncStatus: meeting.syncStatus,
          updatedAt: Math.max(selected.card.updatedAt, meeting.updatedAt),
        } } });
      }
      void get().refresh();
    },
    applySegments(id, segments) {
      const selected = get().selected;
      if (selected?.card.id !== id) return;
      const byId = new Map(selected.transcriptSegments.map((segment) => [segment.id, segment]));
      for (const segment of segments) byId.set(segment.id, segment);
      const recordingOrder = new Map(selected.recordings.map((clip, idx) => [clip.id, clip.sortOrder ?? idx]));
      const transcriptSegments = [...byId.values()].sort((a, b) => {
        const orderA = a.recordingId ? (recordingOrder.get(a.recordingId) ?? 2147483647) : 2147483647;
        const orderB = b.recordingId ? (recordingOrder.get(b.recordingId) ?? 2147483647) : 2147483647;
        return orderA - orderB || a.startMs - b.startMs || a.endMs - b.endMs || a.id.localeCompare(b.id);
      });
      set({ selected: { ...selected, transcriptSegments } });
    },
    applyBookmark(meetingId, id, bookmark) {
      const selected = get().selected;
      if (selected?.card.id !== meetingId) return;
      const bookmarks = selected.bookmarks.filter((item) => item.id !== id);
      if (bookmark) bookmarks.push(bookmark);
      bookmarks.sort((a, b) => a.timestampMs - b.timestampMs || a.createdAt - b.createdAt || a.id.localeCompare(b.id));
      set({ selected: { ...selected, bookmarks } });
      void get().reloadSelected();
      void get().refresh();
    },
  };
});
