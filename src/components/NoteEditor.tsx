import { useRef, useState } from "react";
import type { Element, ElementContent, Root, RootContent, Text } from "hast";
import Markdown from "react-markdown";
import remarkGfm from "remark-gfm";
import { BookmarkPlus, Bold, Clock3, Heading2, ListChecks, X } from "lucide-react";
import { useTranslation } from "../i18n";
import { templateIds, templates, type TemplateId } from "../i18n/templates";
import { formatDuration } from "../lib/format";
import { timestampMs, timestampPattern } from "../lib/timestamps";
import { useComposition, useDraft, useTextDraft } from "../lib/useDraft";
import { formatIpcError, normalizeIpcError, tauriApi } from "../services/tauriApi";
import { recorderService } from "../services/recorderService";
import { useMeetingStore } from "../store/useMeetingStore";
import { usePlaybackStore } from "../store/usePlaybackStore";
import type { IpcError, Meeting, MeetingChange, UiLanguage } from "../types/meeting";

type EditorMode = "edit" | "split" | "preview";
const editorModes = ["edit", "split", "preview"] as const;
const templateLanguages = ["vi", "en", "ja"] as const;

function linkTimestamps() {
  function splitText(node: Text): (Text | Element)[] {
    const result: (Text | Element)[] = [];
    let offset = 0;
    for (const match of node.value.matchAll(timestampPattern())) {
      const ms = timestampMs(match[0]);
      if (ms === null) continue;
      if (match.index > offset) result.push({ type: "text", value: node.value.slice(offset, match.index) });
      result.push({
        type: "element", tagName: "a", properties: { href: "meetlite-time:" + ms },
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

export function NoteEditor({ meeting }: { meeting: Meeting }) {
  const { t, language } = useTranslation();
  const { card } = meeting;
  const [mode, setMode] = useState<EditorMode>("split");
  const [templateLanguage, setTemplateLanguage] = useState<UiLanguage>(language);
  const [template, setTemplate] = useState<TemplateId | "">("");
  const [tag, setTag] = useState("");
  const [actionError, setActionError] = useState<IpcError | null>(null);
  const tagIme = useComposition<HTMLInputElement>(setTag);
  const editor = useRef<HTMLTextAreaElement>(null);
  const selection = useRef({ start: meeting.notesMarkdown.length, end: meeting.notesMarkdown.length });
  const seek = (ms: number) => usePlaybackStore.getState().seekTo(card.id, ms);
  const clock = () => recorderService.elapsed(card.id) ?? (usePlaybackStore.getState().meetingId === card.id
    ? usePlaybackStore.getState().positionMs : 0);

  async function persist(change: MeetingChange) {
    const next = await tauriApi.update_meeting({ meetingId: card.id, change });
    const store = useMeetingStore.getState();
    store.applyChange(change, next);
    if (change.field === "title" || change.field === "tags") void store.refresh();
  }

  const title = useTextDraft<HTMLInputElement>(card.title, (value) => persist({ field: "title", value }));
  const notes = useTextDraft<HTMLTextAreaElement>(meeting.notesMarkdown, (value) => persist({ field: "notes_markdown", value }));
  const tags = useDraft(card.tags, (value) => persist({ field: "tags", value }));

  function edit(prefix: string, suffix = "", useSelection = false) {
    if (notes.ime.composing.current || title.ime.composing.current || tagIme.composing.current) return;
    const { start, end } = selection.current;
    const selected = useSelection ? notes.value.slice(start, end) : "";
    const value = notes.value.slice(0, start) + prefix + selected + suffix + notes.value.slice(end);
    notes.change(value);
    const caret = start + prefix.length + selected.length;
    selection.current = { start: caret, end: caret };
    if (mode === "preview") setMode("edit");
    requestAnimationFrame(() => {
      editor.current?.focus();
      editor.current?.setSelectionRange(caret, caret);
    });
  }

  function insertTime() {
    edit("[" + formatDuration(clock(), language) + "] ");
  }

  async function addBookmark() {
    if (notes.ime.composing.current || title.ime.composing.current || tagIme.composing.current) return;
    try {
      const bookmark = await tauriApi.upsert_bookmark({
        id: crypto.randomUUID(), meetingId: card.id, timestampMs: clock(), label: null,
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

  const error = title.error ?? notes.error ?? tags.error ?? actionError;

  return (
    <section className="meeting-panel notes-panel" aria-label={t.noteEditor.title}
      onKeyDown={(event) => {
        if (event.nativeEvent.isComposing || notes.ime.composing.current ||
            title.ime.composing.current || tagIme.composing.current || !event.ctrlKey || event.altKey || event.shiftKey) return;
        const key = event.key.toLowerCase();
        if (key === "t" || key === "b") {
          event.preventDefault();
          if (event.repeat) return;
          if (key === "t") insertTime();
          else void addBookmark();
        }
      }}>
      <label className="meeting-title-field">
        <span className="sr-only">{t.searchFields.title}</span>
        <input className="title-input" spellCheck={false} maxLength={512} {...title.bindings} />
      </label>
      <div className="tag-fields">
        {tags.value.map((value) => (
          <span className="tag" key={value}>{value}<button type="button"
            aria-label={t.common.delete + " " + value}
            onClick={() => { if (!tagIme.composing.current) tags.change(tags.value.filter((tag) => tag !== value)); }}>
            <X size={12} aria-hidden="true" />
          </button></span>
        ))}
        <input className="text-input tag-input" aria-label={t.searchFields.tags}
          placeholder={t.noteEditor.tagsHint} value={tag} onChange={(event) => setTag(event.currentTarget.value)}
          onCompositionStart={tagIme.onCompositionStart} onCompositionEnd={tagIme.onCompositionEnd}
          onKeyDown={(event) => {
            if (tagIme.active(event) || event.key !== "Enter" || event.ctrlKey || event.repeat) return;
            event.preventDefault();
            commitTag();
          }} />
      </div>
      <div className="panel-title">
        <h2>{t.noteEditor.title}</h2>
        {!error && !title.dirty && !notes.dirty && !tags.dirty && <small>{t.noteEditor.saved}</small>}
        <div className="segments">
          {editorModes.map((item) => <button type="button" key={item} aria-pressed={mode === item}
            onClick={() => { if (!notes.ime.composing.current) setMode(item); }}>{t.noteEditor[item]}</button>)}
        </div>
      </div>
      <div className="notes-tools">
        <button type="button" className="tool-button" title={t.noteEditor.timestampShortcut}
          aria-keyshortcuts="Control+t" onClick={insertTime}><Clock3 size={15} aria-hidden="true" />{t.noteEditor.insertTimestamp}</button>
        <button type="button" className="tool-button" title={t.bookmarks.shortcut}
          aria-keyshortcuts="Control+b" onClick={() => void addBookmark()}><BookmarkPlus size={15} aria-hidden="true" />{t.bookmarks.add}</button>
        <button type="button" className="icon-button" aria-label={t.noteEditor.heading} title={t.noteEditor.heading}
          onClick={() => edit("\n## ", "", true)}><Heading2 size={16} aria-hidden="true" /></button>
        <button type="button" className="icon-button" aria-label={t.noteEditor.bold} title={t.noteEditor.bold}
          onClick={() => edit("**", "**", true)}><Bold size={16} aria-hidden="true" /></button>
        <button type="button" className="icon-button" aria-label={t.noteEditor.checklist} title={t.noteEditor.checklist}
          onClick={() => edit("\n- [ ] ", "", true)}><ListChecks size={16} aria-hidden="true" /></button>
      </div>
      <div className="notes-tools">
        <select aria-label={t.templates.language} value={templateLanguage}
          onChange={(event) => setTemplateLanguage(event.currentTarget.value as UiLanguage)}>
          {templateLanguages.map((locale) => <option value={locale} key={locale}>{t.languageNames[locale]}</option>)}
        </select>
        <select aria-label={t.templates.title} value={template} onChange={(event) => setTemplate(event.currentTarget.value as TemplateId | "")}>
          <option value="">{t.noteEditor.selectTemplate}</option>
          {templateIds.map((id) => <option value={id} key={id}>{t.templates[id]}</option>)}
        </select>
        <button className="tool-button" type="button" disabled={!template}
          onClick={() => { if (template) edit("\n" + templates[templateLanguage][template] + "\n"); }}>{t.templates.apply}</button>
      </div>
      {error && <p className="error-text" role="alert">{formatIpcError(error, t, language)}</p>}
      <div className="markdown-panes" data-mode={mode}>
        {mode !== "preview" && <textarea ref={editor} className="text-input note-textarea"
          aria-label={t.noteEditor.title} placeholder={t.noteEditor.placeholder}
          title={t.noteEditor.seekInEditor}
          {...notes.bindings} onSelect={(event) => {
            selection.current = { start: event.currentTarget.selectionStart, end: event.currentTarget.selectionEnd };
          }}
          onClick={(event) => {
            if (!event.ctrlKey || notes.ime.composing.current) return;
            const at = event.currentTarget.selectionStart;
            for (const match of notes.value.matchAll(timestampPattern())) {
              if (at < match.index || at > match.index + match[0].length) continue;
              const ms = timestampMs(match[0]);
              if (ms !== null) seek(ms);
              break;
            }
          }} />}
        {mode !== "edit" && <div className="markdown-preview">
          <Markdown skipHtml remarkPlugins={[remarkGfm]} rehypePlugins={[linkTimestamps]}
            urlTransform={(value) => /^meetlite-time:\d+$/.test(value) ? value : ""}
            components={{
              a: ({ href, children }) => {
                const match = /^meetlite-time:(\d+)$/.exec(href ?? "");
                const ms = match ? Number(match[1]) : NaN;
                return Number.isSafeInteger(ms)
                  ? <button type="button" className="timestamp" aria-label={t.mediaPlayer.seek + " " + String(children)}
                      onClick={() => seek(ms)}>{children}</button>
                  : <span>{children}</span>;
              },
              img: ({ alt }) => <span>{alt}</span>,
            }}>{notes.value}</Markdown>
        </div>}
      </div>
    </section>
  );
}

