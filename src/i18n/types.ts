import type { ErrorKey, SpokenLanguage, UiLanguage } from "../types/meeting";

export type { UiLanguage };

export interface TranslationSchema {
  common: {
    appName: string;
    cancel: string;
    retry: string;
    loading: string;
    dismiss: string;
    save: string;
    delete: string;
  };
  sidebar: {
    library: string;
    meetings: string;
    newMeeting: string;
    untitled: string;
    search: string;
    searchLabel: string;
    clearSearch: string;
    empty: string;
    noResults: string;
    more: string;
    deleteTitle: string;
    deleteBody: string;
    deleteLabel: string;
    offline: string;
  };
  workspace: {
    emptyTitle: string;
    emptyBody: string;
    selectedTitle: string;
    selectedBody: string;
    overview: string;
    created: string;
    duration: string;
    status: string;
  };
  searchFields: {
    title: string;
    tags: string;
    notes: string;
    transcript: string;
  };
  recorder: {
    screen: string;
    audio: string;
    importAudio: string;
    start: string;
    pause: string;
    resume: string;
    stop: string;
    preview: string;
    mic: string;
    systemAudio: string;
    mute: string;
    unmute: string;
    volume: string;
    switchWindow: string;
    activeSource: string;
    surfaceWindow: string;
    surfaceMonitor: string;
    surfaceBrowser: string;
    surfaceUnknown: string;
    saving: string;
    starting: string;
    recovered: string;
    recoveryFailed: string;
    retryRecovery: string;
    closeCapture: string;
    closeBusy: string;
  };
  audioWarnings: {
    noSystemAudio: string;
    micDenied: string;
    micUnavailable: string;
    sourceEnded: string;
    reselectWindow: string;
  };
  noteEditor: {
    title: string;
    placeholder: string;
    edit: string;
    preview: string;
    heading: string;
    bold: string;
    italic: string;
    checklist: string;
    insertTimestamp: string;
    timestampShortcut: string;
    saved: string;
    split: string;
    tagsHint: string;
    seekInEditor: string;
    selectTemplate: string;
  };
  transcript: {
    title: string;
    live: string;
    postMeeting: string;
    processing: string;
    empty: string;
    unavailable: string;
    consent: string;
  };
  bookmarks: {
    title: string;
    add: string;
    shortcut: string;
    label: string;
    empty: string;
  };
  mediaPlayer: {
    title: string;
    play: string;
    pause: string;
    back: string;
    forward: string;
    speed: string;
    seek: string;
    waveform: string;
    unavailable: string;
  };
  templates: {
    title: string;
    apply: string;
    dailyStandup: string;
    clientMeeting: string;
    oneOnOne: string;
    projectReview: string;
    language: string;
  };
  googleAuth: {
    signIn: string;
    signOut: string;
    signing_in: string;
    signed_in: string;
    signed_out: string;
    reauth_required: string;
  };
  driveSync: {
    local_only: string;
    syncing: string;
    synced: string;
    sync_error: string;
    syncNow: string;
    restore: string;
    uploadMedia: string;
    uploadMetadata: string;
  };
  aiSummary: {
    title: string;
    generate: string;
    generating: string;
    executiveSummary: string;
    keyDecisions: string;
    actionItems: string;
    assignee: string;
    dueDate: string;
    completed: string;
  };
  settings: {
    title: string;
    uiLanguage: string;
    spokenLanguage: string;
    whisperLanguage: string;
    summaryLanguage: string;
    auto: string;
    matchUi: string;
    theme: string;
    light: string;
    dark: string;
    enableLight: string;
    enableDark: string;
    aiProvider: string;
    whisperProvider: string;
    apiKey: string;
    baseUrl: string;
    model: string;
    custom: string;
  };
  languageButtons: {
    vi: string;
    en: string;
    ja: string;
  };
  languageNames: {
    vi: string;
    en: string;
    ja: string;
  };
  spokenLanguageNames: Record<SpokenLanguage, string>;
  export: {
    title: string;
    md: string;
    txt: string;
    pdf: string;
    print: string;
  };
  errors: Record<ErrorKey, string>;
}
