import { create } from "zustand";

interface Playback {
  meetingId: string | null;
  recordingId: string | null;
  positionMs: number;
  request: { meetingId: string; ms: number; recordingId?: string | null } | null;
  setPosition: (meetingId: string, positionMs: number, recordingId?: string | null) => void;
  seekTo: (meetingId: string, ms: number, recordingId?: string | null) => void;
}

export const usePlaybackStore = create<Playback>((set) => ({
  meetingId: null,
  recordingId: null,
  positionMs: 0,
  request: null,
  setPosition: (meetingId, positionMs, recordingId) => set((state) => ({
    meetingId,
    positionMs,
    recordingId: recordingId === undefined ? state.recordingId : recordingId,
  })),
  seekTo: (meetingId, ms, recordingId) => set({
    request: recordingId === undefined ? { meetingId, ms } : { meetingId, ms, recordingId },
  }),
}));
