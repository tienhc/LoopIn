import { create } from "zustand";

interface Playback {
  meetingId: string | null;
  positionMs: number;
  request: { meetingId: string; ms: number } | null;
  setPosition: (meetingId: string, positionMs: number) => void;
  seekTo: (meetingId: string, ms: number) => void;
}

export const usePlaybackStore = create<Playback>((set) => ({
  meetingId: null,
  positionMs: 0,
  request: null,
  setPosition: (meetingId, positionMs) => set({ meetingId, positionMs }),
  seekTo: (meetingId, ms) => set({ request: { meetingId, ms } }),
}));

