import { useEffect, useMemo, useRef, useState } from "react";
import type { ClipboardEvent, DragEvent, KeyboardEvent as ReactKeyboardEvent, ReactNode } from "react";
import type { Element, ElementContent, Root, RootContent, Text } from "hast";
import Markdown from "react-markdown";
import remarkGfm from "remark-gfm";
import {
  BookmarkPlus, Bold, CalendarDays, ChevronDown, Clock3, Code, FileCode2,
  FileText, Globe, Heading1, Heading2, Heading3, ImagePlus, Italic, List,
  ListChecks, ListOrdered, Minus, Quote, Strikethrough, Table, Tag, X,
} from "lucide-react";
import { useTranslation } from "../i18n";
import { templateIds, templates, type TemplateId } from "../i18n/templates";
import { formatDuration } from "../lib/format";
import { extractLocalImages, LOCAL_IMAGE_URL_PATTERN, resolveLocalImageSrc } from "../lib/noteImages";
import { formatTimestamp, timestampMs, timestampPattern } from "../lib/timestamps";
import { isImeKey, useComposition, useDraft, useTextDraft } from "../lib/useDraft";
import { formatIpcError, normalizeIpcError, tauriApi } from "../services/tauriApi";
import { recorderService, useRecorder } from "../services/recorderService";
import { useMeetingStore } from "../store/useMeetingStore";
import { usePlaybackStore } from "../store/usePlaybackStore";
import { useStorageStore } from "../store/useStorageStore";
import {
  backspaceMarkdownPrefix,
  continueMarkdownOnEnter,
  detectActiveFormats,
  indentMarkdownLines,
  toggleInlineWrap,
  toggleLinePrefix,
  type ActiveFormats,
  type InlineMarker,
  type LinePrefixKind,
} from "../lib/markdownCommands";
import { VisualBlockEditor, type VisualBlockEditorHandle } from "./VisualBlockEditor";
import type { IpcError, Meeting, MeetingChange, SpokenLanguage, UiLanguage } from "../types/meeting";

type EditorMode = "visual" | "edit" | "split" | "preview";
const editorModes = ["visual", "edit", "split", "preview"] as const;
const compactEditorModes = ["visual", "edit", "preview"] as const;
const defaultActiveFormats: ActiveFormats = {
  h1: false,
  h2: false,
  h3: false,
  bullet: false,
  numbered: false,
  checklist: false,
  quote: false,
  bold: false,
  italic: false,
  strikethrough: false,
  code: false,
};
const templateLanguages = ["vi", "en", "ja"] as const;
const spokenLanguages = ["vi-VN", "en-US", "ja-JP"] as const;

interface SlashState {
  start: number;
  end: number;
  query: string;
}

function linkTimestamps() {
  function splitText(node: Text): (Text | Element)[] {
    const result: (Text | Element)[] = [];
    let offset = 0;
    for (const match of node.value.matchAll(timestampPattern())) {
      const ms = timestampMs(match[0]);
      if (ms === null) continue;
      if (match.index > offset) result.push({ type: "text", value: node.value.slice(offset, match.index) });
      result.push({
        type: "element", tagName: "a", properties: { href: "loopin-time:" + ms },
        children: [{ type: "text", value: match[0] }],
      });
      offset = match.index + match[0].length;
    }
    if (!result.length) return [node];
    if (offset < node.value.length) result.push({ type: "text", value: node.value.slice(offset) });
    return result;
  }
  function rewrite<T extends RootContent>(node: T): (T | Text | Element)[] {
    if (node.type === "text") return splitText(node);
    if (node.type === "element" && !["a", "code", "pre", "script", "style"].includes(node.tagName)) {
      node.children = node.children.flatMap(rewrite<ElementContent>);
    }
    return [node];
  }
  return (tree: Root) => { tree.children = tree.children.flatMap(rewrite<RootContent>); };
}

function imageFileFromTransfer(data: DataTransfer | null): File | null {
  if (!data) return null;
  if (data.items) {
    for (const item of Array.from(data.items)) {
      if (item.kind === "file" && item.type.startsWith("image/")) {
        const file = item.getAsFile();
        if (file) return file;
      }
    }
  }
  if (data.files) {
    for (const file of Array.from(data.files)) {
      if (file.type.startsWith("image/")) return file;
    }
  }
  return null;
}

function detectSlash(text: string, caret: number): SlashState | null {
  const before = text.slice(0, caret);
  const match = /(?:^|\s)\/([^\s/]*)$/.exec(before);
  if (!match) return null;
  const query = match[1];
  const start = caret - query.length - 1;
  return { start, end: caret, query: query.toLowerCase() };
}

export function NoteEditor({
  meeting,
  defaultMode = "split",
  mediaSlot,
  compact = false,
  clockOverride,
  recordingIdOverride,
  onMeetingUpdated,
}: {
  meeting: Meeting;
  defaultMode?: EditorMode;
  mediaSlot?: ReactNode;
  compact?: boolean;
  clockOverride?: () => number;
  recordingIdOverride?: () => string | null;
  onMeetingUpdated?: (next: Meeting) => void;
}) {
  const { t, language } = useTranslation();
  const { card } = meeting;
  const [mode, setMode] = useState<EditorMode>(defaultMode);
  const [templateLanguage, setTemplateLanguage] = useState<UiLanguage>(language);
  const [tag, setTag] = useState("");
  const [languagePending, setLanguagePending] = useState(false);
  const [imageBusy, setImageBusy] = useState(false);
  const [draggingImage, setDraggingImage] = useState(false);
  const [slash, setSlash] = useState<SlashState | null>(null);
  const [slashIndex, setSlashIndex] = useState(0);
  const [actionError, setActionError] = useState<IpcError | null>(null);
  const [activeFormats, setActiveFormats] = useState<ActiveFormats>(defaultActiveFormats);
  const recorderStatus = useRecorder((state) => state.status);
  const imagesDir = useStorageStore((state) => state.info?.imagesDir);
  const tagIme = useComposition<HTMLInputElement>(setTag);
  const templateMenu = useRef<HTMLDetailsElement>(null);
  const editor = useRef<HTMLTextAreaElement>(null);
  const visualRef = useRef<VisualBlockEditorHandle>(null);
  const selection = useRef({ start: meeting.notesMarkdown.length, end: meeting.notesMarkdown.length });
  const seek = (ms: number) => usePlaybackStore.getState().seekTo(card.id, ms);
  const clock = () => {
    if (clockOverride) return clockOverride();
    return recorderService.elapsed(card.id) ?? (usePlaybackStore.getState().meetingId === card.id
      ? usePlaybackStore.getState().positionMs : 0);
  };
  const createdDate = new Intl.DateTimeFormat(language, { dateStyle: "medium" }).format(card.createdAt);

  useEffect(() => {
    function onPointerDown(event: PointerEvent) {
      const menu = templateMenu.current;
      if (menu?.open && !menu.contains(event.target as Node)) menu.open = false;
    }
    function onKeyDown(event: KeyboardEvent) {
      if (isImeKey(event)) return;
      if (event.key === "Escape" && templateMenu.current?.open) templateMenu.current.open = false;
    }
    document.addEventListener("pointerdown", onPointerDown);
    document.addEventListener("keydown", onKeyDown);
    return () => {
      document.removeEventListener("pointerdown", onPointerDown);
      document.removeEventListener("keydown", onKeyDown);
    };
  }, []);

  async function persist(change: MeetingChange) {
    const next = await tauriApi.update_meeting({ meetingId: card.id, change });
    const store = useMeetingStore.getState();
    store.applyChange(change, next);
    onMeetingUpdated?.(next);
    if (change.field === "title" || change.field === "tags") void store.refresh();
  }

  const title = useTextDraft<HTMLInputElement>(card.title, (value) => persist({ field: "title", value }));
  const notes = useTextDraft<HTMLTextAreaElement>(meeting.notesMarkdown, (value) => persist({ field: "notes_markdown", value }), 0);
  const tags = useDraft(card.tags, (value) => persist({ field: "tags", value }));
  const notesValueRef = useRef(notes.value);
  notesValueRef.current = notes.value;

  useEffect(() => {
    if (mode === "edit" || mode === "split") {
      setActiveFormats(detectActiveFormats(notes.value, selection.current.start, selection.current.end));
    }
  }, [mode, notes.value]);

  async function changeSpokenLanguage(value: SpokenLanguage) {
    const change = { field: "spoken_language", value } as const;
    setLanguagePending(true);
    setActionError(null);
    try {
      await persist(change);
      recorderService.setLanguage(card.id, value);
    } catch (error) {
      setActionError(normalizeIpcError(error));
    } finally {
      setLanguagePending(false);
    }
  }

  function focusRange(startCaret: number, endCaret = startCaret) {
    selection.current = { start: startCaret, end: endCaret };
    if (mode === "preview") setMode("edit");
    requestAnimationFrame(() => {
      editor.current?.focus();
      editor.current?.setSelectionRange(startCaret, endCaret);
      setActiveFormats(detectActiveFormats(notesValueRef.current, startCaret, endCaret));
    });
  }

  function edit(prefix: string, suffix = "", useSelection = false) {
    if (notes.ime.composing.current || title.ime.composing.current || tagIme.composing.current) return;
    const { start, end } = selection.current;
    const selected = useSelection ? notes.value.slice(start, end) : "";
    const value = notes.value.slice(0, start) + prefix + selected + suffix + notes.value.slice(end);
    notes.change(value);
    focusRange(start + prefix.length + selected.length);
  }

  function applyHeadingOrList(kind: LinePrefixKind) {
    if (notes.ime.composing.current || title.ime.composing.current || tagIme.composing.current) return;
    if (mode === "visual") {
      visualRef.current?.applyBlockType(kind);
      return;
    }
    const { start, end } = selection.current;
    const res = toggleLinePrefix(notes.value, start, end, kind);
    notes.change(res.value);
    focusRange(res.start, res.end);
  }

  function applyInline(marker: InlineMarker) {
    if (notes.ime.composing.current || title.ime.composing.current || tagIme.composing.current) return;
    if (mode === "visual") {
      visualRef.current?.applyInlineFormat(marker);
      return;
    }
    const { start, end } = selection.current;
    const res = toggleInlineWrap(notes.value, start, end, marker);
    notes.change(res.value);
    focusRange(res.start, res.end);
  }

  function applyBlockSnippet(kind: "code" | "table" | "divider") {
    if (notes.ime.composing.current || title.ime.composing.current || tagIme.composing.current) return;
    if (mode === "visual") {
      visualRef.current?.applyBlockType(kind);
      return;
    }
    if (kind === "code") edit("\n```\n", "\n```\n", true);
    else if (kind === "table") edit("\n| A | B | C |\n| --- | --- | --- |\n|  |  |  |\n");
    else edit("\n---\n");
  }

  function insertSnippetAt(atStart: number, atEnd: number, snippet: string) {
    const currentText = notesValueRef.current;
    const safeStart = Math.max(0, Math.min(atStart, currentText.length));
    const safeEnd = Math.max(safeStart, Math.min(atEnd, currentText.length));
    const next = currentText.slice(0, safeStart) + snippet + currentText.slice(safeEnd);
    notes.change(next);
    focusRange(safeStart + snippet.length);
  }

  async function saveDroppedOrPastedImageFile(file: File, atStart?: number, atEnd?: number) {
    if (imageBusy || notes.ime.composing.current) return;
    setImageBusy(true);
    setActionError(null);
    try {
      const buffer = await file.arrayBuffer();
      const saved = await tauriApi.saveNoteImage(new Uint8Array(buffer));
      const baseName = file.name ? file.name.replace(/\.[^.]+$/, "").trim() : "";
      const alt = baseName || t.noteEditor.imageAlt;
      if (mode === "visual") {
        visualRef.current?.insertImage(alt, saved.markdownUrl);
      } else {
        insertSnippetAt(atStart ?? selection.current.start, atEnd ?? selection.current.end, `\n![${alt}](${saved.markdownUrl})\n`);
      }
    } catch (error) {
      setActionError(normalizeIpcError(error));
    } finally {
      setImageBusy(false);
    }
  }

  async function pickAndInsertImage(replaceRange?: { start: number; end: number }) {
    if (imageBusy || notes.ime.composing.current) return;
    setImageBusy(true);
    setActionError(null);
    try {
      const saved = await tauriApi.pickNoteImage();
      if (mode === "visual" && !replaceRange) {
        visualRef.current?.insertImage(t.noteEditor.imageAlt, saved.markdownUrl);
      } else {
        const range = replaceRange ?? selection.current;
        insertSnippetAt(range.start, range.end, `\n![${t.noteEditor.imageAlt}](${saved.markdownUrl})\n`);
      }
    } catch (error) {
      const failure = normalizeIpcError(error);
      if (failure.messageKey !== "cancelled") setActionError(failure);
    } finally {
      setImageBusy(false);
    }
  }

  function applyTemplate(id: TemplateId) {
    if (templateMenu.current) templateMenu.current.open = false;
    const body = templates[templateLanguage][id];
    if (mode === "visual") {
      visualRef.current?.insertMarkdown(body);
    } else {
      edit("\n" + body + "\n");
    }
  }

  function insertTime() {
    const snippet = formatTimestamp(clock(), language) + " ";
    if (mode === "visual") {
      visualRef.current?.insertText(snippet);
    } else {
      edit(snippet);
    }
  }

  async function addBookmark() {
    if (notes.ime.composing.current || title.ime.composing.current || tagIme.composing.current) return;
    try {
      const recorderState = useRecorder.getState();
      const playbackState = usePlaybackStore.getState();
      const recordingId = recordingIdOverride?.()
        ?? (recorderState.meetingId === card.id && recorderState.sessionId
          ? recorderState.sessionId
          : (playbackState.meetingId === card.id ? playbackState.recordingId : null)
            ?? meeting.recordings.at(-1)?.id
            ?? null);
      const bookmark = await tauriApi.upsert_bookmark({
        id: crypto.randomUUID(),
        meetingId: card.id,
        timestampMs: clock(),
        label: null,
        ...(recordingId ? { recordingId } : {}),
      });
      useMeetingStore.getState().applyBookmark(card.id, bookmark.id, bookmark);
      setActionError(null);
    } catch (error) {
      setActionError(normalizeIpcError(error));
    }
  }

  function commitTag() {
    const value = tag.trim();
    if (!value) return;
    if (tags.value.length >= 32 || Array.from(value).length > 64) {
      setActionError({ messageKey: "invalid_input", retryable: false, details: null });
      return;
    }
    if (!tags.value.some((existing) => existing.normalize("NFC") === value.normalize("NFC"))) {
      tags.change([...tags.value, value]);
    }
    setTag("");
    setActionError(null);
  }

  function toggleTaskItem(targetIndex: number) {
    if (notes.ime.composing.current) return;
    let currentIndex = 0;
    const updated = notes.value.replace(/^(\s*(?:[-*+]|\d+\.)\s+\[)([ xX])(\])/gm, (full, prefix, mark, suffix) => {
      if (currentIndex++ !== targetIndex) return full;
      return `${prefix}${mark === " " ? "x" : " "}${suffix}`;
    });
    if (updated !== notes.value) notes.change(updated);
  }

  const slashItems = useMemo(() => [
    { id: "h1", label: t.noteEditor.heading1, icon: Heading1, keywords: ["h1", "heading", "title"], apply: (s: SlashState) => insertSnippetAt(s.start, s.end, "# ") },
    { id: "h2", label: t.noteEditor.heading2, icon: Heading2, keywords: ["h2", "heading"], apply: (s: SlashState) => insertSnippetAt(s.start, s.end, "## ") },
    { id: "h3", label: t.noteEditor.heading3, icon: Heading3, keywords: ["h3", "heading"], apply: (s: SlashState) => insertSnippetAt(s.start, s.end, "### ") },
    { id: "bullet", label: t.noteEditor.bulletList, icon: List, keywords: ["ul", "list", "bullet"], apply: (s: SlashState) => insertSnippetAt(s.start, s.end, "- ") },
    { id: "numbered", label: t.noteEditor.numberedList, icon: ListOrdered, keywords: ["ol", "number"], apply: (s: SlashState) => insertSnippetAt(s.start, s.end, "1. ") },
    { id: "checklist", label: t.noteEditor.checklist, icon: ListChecks, keywords: ["todo", "task", "check"], apply: (s: SlashState) => insertSnippetAt(s.start, s.end, "- [ ] ") },
    { id: "quote", label: t.noteEditor.quote, icon: Quote, keywords: ["quote", "blockquote"], apply: (s: SlashState) => insertSnippetAt(s.start, s.end, "> ") },
    { id: "code", label: t.noteEditor.codeBlock, icon: FileCode2, keywords: ["code", "pre"], apply: (s: SlashState) => insertSnippetAt(s.start, s.end, "```\n\n```") },
    { id: "table", label: t.noteEditor.table, icon: Table, keywords: ["table", "grid"], apply: (s: SlashState) => insertSnippetAt(s.start, s.end, "| A | B | C |\n| --- | --- | --- |\n|  |  |  |\n") },
    { id: "divider", label: t.noteEditor.divider, icon: Minus, keywords: ["hr", "line", "divider"], apply: (s: SlashState) => insertSnippetAt(s.start, s.end, "\n---\n") },
    { id: "image", label: t.noteEditor.insertImage, icon: ImagePlus, keywords: ["img", "image", "photo", "picture"], apply: (s: SlashState) => { void pickAndInsertImage(s); } },
    { id: "time", label: t.noteEditor.insertTimestamp, icon: Clock3, keywords: ["time", "timestamp"], apply: (s: SlashState) => insertSnippetAt(s.start, s.end, formatTimestamp(clock(), language) + " ") },
  ], [t, language]);

  const filteredSlash = useMemo(() => {
    if (!slash) return [];
    if (!slash.query) return slashItems;
    return slashItems.filter((item) =>
      item.label.toLowerCase().includes(slash.query)
      || item.keywords.some((kw) => kw.includes(slash.query)));
  }, [slash, slashItems]);

  function runSlashItem(index: number) {
    if (!slash || !filteredSlash[index]) return;
    const item = filteredSlash[index];
    const currentSlash = slash;
    setSlash(null);
    setSlashIndex(0);
    item.apply(currentSlash);
  }

  function handlePaste(event: ClipboardEvent<HTMLTextAreaElement>) {
    if (notes.ime.composing.current) return;
    const file = imageFileFromTransfer(event.clipboardData);
    if (!file) return;
    event.preventDefault();
    const start = event.currentTarget.selectionStart;
    const end = event.currentTarget.selectionEnd;
    void saveDroppedOrPastedImageFile(file, start, end);
  }

  function handleDragOver(event: DragEvent<HTMLTextAreaElement>) {
    if (event.dataTransfer?.types.includes("Files")) {
      event.preventDefault();
      setDraggingImage(true);
    }
  }

  function handleDrop(event: DragEvent<HTMLTextAreaElement>) {
    setDraggingImage(false);
    if (notes.ime.composing.current) return;
    const file = imageFileFromTransfer(event.dataTransfer);
    if (!file) return;
    event.preventDefault();
    void saveDroppedOrPastedImageFile(file, selection.current.start, selection.current.end);
  }

  function handleTextareaKeyDown(event: ReactKeyboardEvent<HTMLTextAreaElement>) {
    if (isImeKey(event.nativeEvent) || notes.ime.composing.current) return;
    if (slash && filteredSlash.length > 0) {
      if (event.key === "ArrowDown") {
        event.preventDefault();
        setSlashIndex((index) => (index + 1) % filteredSlash.length);
        return;
      }
      if (event.key === "ArrowUp") {
        event.preventDefault();
        setSlashIndex((index) => (index - 1 + filteredSlash.length) % filteredSlash.length);
        return;
      }
      if (event.key === "Enter" && !event.shiftKey && !event.ctrlKey) {
        event.preventDefault();
        runSlashItem(Math.min(slashIndex, filteredSlash.length - 1));
        return;
      }
      if (event.key === "Escape") {
        event.preventDefault();
        event.stopPropagation();
        setSlash(null);
        return;
      }
    }

    if (event.ctrlKey && !event.altKey) {
      const lower = event.key.toLowerCase();
      if (event.shiftKey && lower === "b") {
        event.preventDefault();
        if (!event.repeat) applyInline("**");
        return;
      }
      if (!event.shiftKey && lower === "i") {
        event.preventDefault();
        if (!event.repeat) applyInline("*");
        return;
      }
      if (event.shiftKey && lower === "x") {
        event.preventDefault();
        if (!event.repeat) applyInline("~~");
        return;
      }
      if (!event.shiftKey && lower === "e") {
        event.preventDefault();
        if (!event.repeat) applyInline("`");
        return;
      }
      if (event.shiftKey && (event.key === "7" || event.key === "&")) {
        event.preventDefault();
        if (!event.repeat) applyHeadingOrList("numbered");
        return;
      }
      if (event.shiftKey && (event.key === "8" || event.key === "*")) {
        event.preventDefault();
        if (!event.repeat) applyHeadingOrList("bullet");
        return;
      }
      if (event.shiftKey && (event.key === "9" || event.key === "(")) {
        event.preventDefault();
        if (!event.repeat) applyHeadingOrList("checklist");
        return;
      }
    }

    const start = event.currentTarget.selectionStart;
    const end = event.currentTarget.selectionEnd;

    if (event.key === "Enter" && !event.shiftKey && !event.ctrlKey && !event.altKey) {
      const res = continueMarkdownOnEnter(event.currentTarget.value, start, end);
      if (res) {
        event.preventDefault();
        notes.change(res.value);
        focusRange(res.start, res.end);
        return;
      }
    }

    if (event.key === "Tab" && !event.ctrlKey && !event.altKey) {
      const res = indentMarkdownLines(event.currentTarget.value, start, end, event.shiftKey);
      if (res) {
        event.preventDefault();
        notes.change(res.value);
        focusRange(res.start, res.end);
        return;
      }
    }

    if (event.key === "Backspace" && !event.ctrlKey && !event.altKey && !event.shiftKey) {
      const res = backspaceMarkdownPrefix(event.currentTarget.value, start, end);
      if (res) {
        event.preventDefault();
        notes.change(res.value);
        focusRange(res.start, res.end);
      }
    }
  }

  const attachedImages = useMemo(() => extractLocalImages(notes.value), [notes.value]);
  const error = title.error ?? notes.error ?? tags.error ?? actionError;

  const availableModes = compact ? compactEditorModes : editorModes;

  return (
    <section className="notes-document" data-compact={compact ? "true" : "false"} aria-label={t.noteEditor.title}
      onKeyDown={(event) => {
        if (isImeKey(event.nativeEvent) || notes.ime.composing.current ||
            title.ime.composing.current || tagIme.composing.current || !event.ctrlKey || event.altKey || event.shiftKey) return;
        const key = event.key.toLowerCase();
        if (key === "t" || key === "b") {
          event.preventDefault();
          if (event.repeat) return;
          if (key === "t") insertTime();
          else void addBookmark();
        }
      }}>
      {!compact && (
        <>
          <label className="meeting-title-field">
            <span className="sr-only">{t.searchFields.title}</span>
            <input className="title-input" spellCheck={false} maxLength={512} {...title.bindings} />
          </label>

          <div className="page-properties" role="region" aria-label={t.workspace.properties}>
            <div className="property-meta-row">
              <span className="property-chip" title={t.workspace.created}>
                <CalendarDays size={13} aria-hidden="true" />
                <span>{createdDate}</span>
              </span>
              {card.durationMs > 0 && (
                <span className="property-chip" title={t.workspace.duration}>
                  <Clock3 size={13} aria-hidden="true" />
                  <span>{formatDuration(card.durationMs, language)}</span>
                </span>
              )}
              <label className="property-chip property-select">
                <Globe size={13} aria-hidden="true" />
                <span className="sr-only">{t.settings.spokenLanguage}</span>
                <select value={card.spokenLanguage}
                  disabled={languagePending || recorderStatus === "starting" || recorderStatus === "saving"}
                  onChange={(event) => void changeSpokenLanguage(event.currentTarget.value as SpokenLanguage)}>
                  {spokenLanguages.map((code) => <option value={code} key={code} lang={code}>{t.spokenLanguageNames[code]}</option>)}
                </select>
              </label>
            </div>
            <div className="tag-fields">
              <Tag size={13} aria-hidden="true" className="property-icon" />
              {tags.value.map((value) => (
                <span className="tag" key={value}>{value}<button type="button"
                  aria-label={t.common.delete + " " + value}
                  onClick={() => { if (!tagIme.composing.current) tags.change(tags.value.filter((tag) => tag !== value)); }}>
                  <X size={11} aria-hidden="true" />
                </button></span>
              ))}
              <input className="tag-input" aria-label={t.searchFields.tags}
                placeholder={t.noteEditor.tagsHint} value={tag} onChange={(event) => setTag(event.currentTarget.value)}
                onCompositionStart={tagIme.onCompositionStart} onCompositionEnd={tagIme.onCompositionEnd}
                onKeyDown={(event) => {
                  if (tagIme.active(event) || event.key !== "Enter" || event.ctrlKey || event.repeat) return;
                  event.preventDefault();
                  commitTag();
                }} />
            </div>
          </div>

          {mediaSlot}
        </>
      )}

      <div className="notes-toolbar">
        <div className="notes-tools">
          <button type="button" className="ghost-button" title={t.noteEditor.timestampShortcut}
            aria-keyshortcuts="Control+t" onClick={insertTime}>
            <Clock3 size={14} aria-hidden="true" /><span>{t.noteEditor.insertTimestamp}</span>
          </button>
          <button type="button" className="ghost-button" title={t.bookmarks.shortcut}
            aria-keyshortcuts="Control+b" onClick={() => void addBookmark()}>
            <BookmarkPlus size={14} aria-hidden="true" /><span>{t.bookmarks.add}</span>
          </button>
          <span className="toolbar-divider" aria-hidden="true" />
          <button type="button" className="icon-button" aria-label={t.noteEditor.heading1} title={t.noteEditor.heading1}
            aria-pressed={activeFormats.h1} onClick={() => applyHeadingOrList("h1")}><Heading1 size={15} aria-hidden="true" /></button>
          <button type="button" className="icon-button" aria-label={t.noteEditor.heading2} title={t.noteEditor.heading2}
            aria-pressed={activeFormats.h2} onClick={() => applyHeadingOrList("h2")}><Heading2 size={15} aria-hidden="true" /></button>
          <button type="button" className="icon-button" aria-label={t.noteEditor.heading3} title={t.noteEditor.heading3}
            aria-pressed={activeFormats.h3} onClick={() => applyHeadingOrList("h3")}><Heading3 size={15} aria-hidden="true" /></button>
          <span className="toolbar-divider" aria-hidden="true" />
          <button type="button" className="icon-button" aria-label={t.noteEditor.bold} title={t.noteEditor.bold}
            aria-pressed={activeFormats.bold} onClick={() => applyInline("**")}><Bold size={15} aria-hidden="true" /></button>
          <button type="button" className="icon-button" aria-label={t.noteEditor.italic} title={t.noteEditor.italic}
            aria-pressed={activeFormats.italic} onClick={() => applyInline("*")}><Italic size={15} aria-hidden="true" /></button>
          <button type="button" className="icon-button" aria-label={t.noteEditor.strikethrough} title={t.noteEditor.strikethrough}
            aria-pressed={activeFormats.strikethrough} onClick={() => applyInline("~~")}><Strikethrough size={15} aria-hidden="true" /></button>
          <button type="button" className="icon-button" aria-label={t.noteEditor.inlineCode} title={t.noteEditor.inlineCode}
            aria-pressed={activeFormats.code} onClick={() => applyInline("`")}><Code size={15} aria-hidden="true" /></button>
          <span className="toolbar-divider" aria-hidden="true" />
          <button type="button" className="icon-button" aria-label={t.noteEditor.bulletList} title={t.noteEditor.bulletList}
            aria-pressed={activeFormats.bullet} onClick={() => applyHeadingOrList("bullet")}><List size={15} aria-hidden="true" /></button>
          <button type="button" className="icon-button" aria-label={t.noteEditor.numberedList} title={t.noteEditor.numberedList}
            aria-pressed={activeFormats.numbered} onClick={() => applyHeadingOrList("numbered")}><ListOrdered size={15} aria-hidden="true" /></button>
          <button type="button" className="icon-button" aria-label={t.noteEditor.checklist} title={t.noteEditor.checklist}
            aria-pressed={activeFormats.checklist} onClick={() => applyHeadingOrList("checklist")}><ListChecks size={15} aria-hidden="true" /></button>
          <button type="button" className="icon-button" aria-label={t.noteEditor.quote} title={t.noteEditor.quote}
            aria-pressed={activeFormats.quote} onClick={() => applyHeadingOrList("quote")}><Quote size={15} aria-hidden="true" /></button>
          <button type="button" className="icon-button" aria-label={t.noteEditor.codeBlock} title={t.noteEditor.codeBlock}
            onClick={() => applyBlockSnippet("code")}><FileCode2 size={15} aria-hidden="true" /></button>
          <button type="button" className="icon-button" aria-label={t.noteEditor.table} title={t.noteEditor.table}
            onClick={() => applyBlockSnippet("table")}><Table size={15} aria-hidden="true" /></button>
          <button type="button" className="icon-button" aria-label={t.noteEditor.divider} title={t.noteEditor.divider}
            onClick={() => applyBlockSnippet("divider")}><Minus size={15} aria-hidden="true" /></button>
          <span className="toolbar-divider" aria-hidden="true" />
          <button type="button" className="ghost-button" disabled={imageBusy} aria-label={t.noteEditor.insertImage}
            title={t.noteEditor.insertImage} onClick={() => void pickAndInsertImage()}>
            <ImagePlus size={14} aria-hidden="true" /><span>{t.noteEditor.insertImage}</span>
          </button>
          <details ref={templateMenu} className="toolbar-menu">
            <summary className="ghost-button">
              <FileText size={14} aria-hidden="true" />
              <span>{t.templates.title}</span>
              <ChevronDown size={12} aria-hidden="true" />
            </summary>
            <div className="toolbar-popover template-popover">
              <div className="template-lang-row" role="group" aria-label={t.templates.language}>
                {templateLanguages.map((locale) => (
                  <button key={locale} type="button" aria-pressed={templateLanguage === locale}
                    onClick={() => setTemplateLanguage(locale)}>
                    {t.languageButtons[locale]}
                  </button>
                ))}
              </div>
              {templateIds.map((id) => (
                <button key={id} type="button" className="popover-item" onClick={() => applyTemplate(id)}>
                  {t.templates[id]}
                </button>
              ))}
            </div>
          </details>
        </div>
        <div className="notes-toolbar-right">
          {!error && !title.dirty && !notes.dirty && !tags.dirty && <small className="save-status">{t.noteEditor.saved}</small>}
          <div className="segments">
            {availableModes.map((item) => <button type="button" key={item} aria-pressed={mode === item}
              onClick={() => { if (!notes.ime.composing.current) setMode(item); }}>{t.noteEditor[item]}</button>)}
          </div>
        </div>
      </div>

      {error && <p className="error-text" role="alert">{formatIpcError(error, t, language)}</p>}

      <div className="markdown-panes" data-mode={mode}>
        {mode === "visual" && (
          <VisualBlockEditor
            ref={visualRef}
            value={notes.value}
            imagesDir={imagesDir}
            onChange={(nextMarkdown) => notes.change(nextMarkdown)}
            onComposingChange={(composing) => {
              notes.composing.current = composing;
              notes.ime.composing.current = composing;
            }}
            onActiveFormatsChange={setActiveFormats}
            onRequestImagePick={() => pickAndInsertImage()}
            onImageFile={(file) => saveDroppedOrPastedImageFile(file)}
            onSeekTimestamp={seek}
            getTimestampText={() => formatTimestamp(clock(), language) + " "}
            onInsertBookmarkShortcut={() => void addBookmark()}
            extractImageFile={imageFileFromTransfer}
          />
        )}
        {(mode === "edit" || mode === "split") && (
          <div className="editor-input-wrap" data-dragging={draggingImage ? "true" : "false"}>
            {slash && filteredSlash.length > 0 && (
              <div className="slash-menu" role="listbox" aria-label={t.noteEditor.slashHint}>
                <div className="slash-menu-title">{t.noteEditor.slashHint}</div>
                {filteredSlash.map((item, index) => {
                  const Icon = item.icon;
                  return (
                    <button key={item.id} type="button" role="option"
                      aria-selected={index === Math.min(slashIndex, filteredSlash.length - 1)}
                      className="popover-item"
                      onMouseDown={(event) => {
                        event.preventDefault();
                        runSlashItem(index);
                      }}>
                      <Icon size={14} aria-hidden="true" />
                      <span>{item.label}</span>
                    </button>
                  );
                })}
              </div>
            )}
            <textarea ref={editor} className="note-textarea"
              aria-label={t.noteEditor.title}
              placeholder={t.noteEditor.pasteImageHint}
              title={t.noteEditor.seekInEditor}
              value={notes.bindings.value}
              onFocus={notes.bindings.onFocus}
              onBlur={notes.bindings.onBlur}
              onCompositionStart={() => {
                setSlash(null);
                notes.bindings.onCompositionStart();
              }}
              onCompositionEnd={(event) => {
                notes.bindings.onCompositionEnd(event);
                const nextSlash = detectSlash(event.currentTarget.value, event.currentTarget.selectionStart);
                setSlash(nextSlash);
                setSlashIndex(0);
              }}
              onChange={(event) => {
                notes.bindings.onChange(event);
                if (!notes.ime.composing.current && !(event.nativeEvent as InputEvent).isComposing) {
                  setSlash(detectSlash(event.currentTarget.value, event.currentTarget.selectionStart));
                  setSlashIndex(0);
                } else {
                  setSlash(null);
                }
              }}
              onSelect={(event) => {
                const start = event.currentTarget.selectionStart;
                const end = event.currentTarget.selectionEnd;
                selection.current = { start, end };
                setActiveFormats(detectActiveFormats(event.currentTarget.value, start, end));
                if (!notes.ime.composing.current) {
                  setSlash(start === end ? detectSlash(event.currentTarget.value, start) : null);
                }
              }}
              onKeyDown={handleTextareaKeyDown}
              onPaste={handlePaste}
              onDragOver={handleDragOver}
              onDragLeave={() => setDraggingImage(false)}
              onDrop={handleDrop}
              onClick={(event) => {
                if (!event.ctrlKey || notes.ime.composing.current) return;
                const at = event.currentTarget.selectionStart;
                for (const match of notes.value.matchAll(timestampPattern())) {
                  if (at < match.index || at > match.index + match[0].length) continue;
                  const ms = timestampMs(match[0]);
                  if (ms !== null) seek(ms);
                  break;
                }
              }} />
            {mode === "edit" && imagesDir && attachedImages.length > 0 && (
              <div className="note-image-strip" aria-label={t.noteEditor.attachedImages}>
                {attachedImages.map((img, index) => {
                  const src = resolveLocalImageSrc(img.markdownUrl, imagesDir);
                  if (!src) return null;
                  return (
                    <figure className="note-image-thumb" key={`${img.fileName}-${index}`}>
                      <img src={src} alt={img.alt || t.noteEditor.imageAlt}
                        onClick={() => setMode("preview")} />
                      <figcaption>{img.alt || img.fileName}</figcaption>
                      <button type="button" className="icon-button note-image-remove"
                        aria-label={t.noteEditor.removeImage} title={t.noteEditor.removeImage}
                        onClick={() => {
                          if (!notes.ime.composing.current) {
                            notes.change(notes.value.replace(img.raw, "").replace(/\n{3,}/g, "\n\n").trim());
                          }
                        }}>
                        <X size={12} aria-hidden="true" />
                      </button>
                    </figure>
                  );
                })}
              </div>
            )}
          </div>
        )}
        {(mode === "split" || mode === "preview") && <div className="markdown-preview">
          <Markdown skipHtml remarkPlugins={[remarkGfm]} rehypePlugins={[linkTimestamps]}
            urlTransform={(value) => (/^loopin-time:\d+$/.test(value) || LOCAL_IMAGE_URL_PATTERN.test(value)) ? value : ""}
            components={{
              a: ({ href, children }) => {
                const match = /^loopin-time:(\d+)$/.exec(href ?? "");
                const ms = match ? Number(match[1]) : NaN;
                return Number.isSafeInteger(ms)
                  ? <button type="button" className="timestamp" aria-label={t.mediaPlayer.seek + " " + String(children)}
                      onClick={() => seek(ms)}>{children}</button>
                  : <span>{children}</span>;
              },
              img: ({ src, alt }) => {
                const resolved = resolveLocalImageSrc(src, imagesDir);
                return resolved
                  ? <img className="note-image" src={resolved} alt={alt ?? t.noteEditor.imageAlt} />
                  : <span>{alt}</span>;
              },
              input: ({ type, checked, ...rest }) => {
                if (type !== "checkbox") return <input type={type} checked={checked} {...rest} />;
                return (
                  <input type="checkbox" checked={Boolean(checked)} onChange={(event) => {
                    const container = event.currentTarget.closest(".markdown-preview");
                    if (!container) return;
                    const boxes = [...container.querySelectorAll('input[type="checkbox"]')];
                    const index = boxes.indexOf(event.currentTarget);
                    if (index >= 0) toggleTaskItem(index);
                  }} />
                );
              },
            }}>{notes.value}</Markdown>
        </div>}
      </div>
    </section>
  );
}
