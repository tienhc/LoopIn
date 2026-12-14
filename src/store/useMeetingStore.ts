import { create } from "zustand";
import { normalizeIpcError, tauriApi } from "../services/tauriApi";
import type {
  CreateMeetingInput, Id, IpcError, ListCursor, Meeting, MeetingCard, SearchCursor, SearchField,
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
  createMeeting: (input: CreateMeetingInput) => Promise<void>;
  deleteMeeting: (id: Id) => Promise<void>;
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
  };
});
