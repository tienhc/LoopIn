import {
  forwardRef,
  useCallback,
  useEffect,
  useImperativeHandle,
  useMemo,
  useRef,
  useState,
} from "react";
import type { ClipboardEvent, DragEvent, KeyboardEvent as ReactKeyboardEvent } from "react";
import Markdown from "react-markdown";
import remarkGfm from "remark-gfm";
import {
  Clock3, Code2, Columns3, FileCode2, Heading1, Heading2, Heading3,
  ImagePlus, List, ListChecks, ListOrdered, Minus, Pilcrow, Plus,
  Quote, Rows3, Table, Trash2,
} from "lucide-react";
import { useTranslation } from "../i18n";
import {
  computeNumberedLabels,
  detectInlinePrefixShortcut,
  isListBlock,
  isTextBlock,
  makeBlockId,
  parseMarkdownBlocks,
  serializeMarkdownBlocks,
  type NoteBlock,
} from "../lib/markdownBlocks";
import {
  detectActiveFormats,
  toggleInlineWrap,
  type ActiveFormats,
  type InlineMarker,
} from "../lib/markdownCommands";
import { resolveLocalImageSrc } from "../lib/noteImages";
import { isImeKey } from "../lib/useDraft";
import { timestampMs, timestampPattern } from "../lib/timestamps";
import type { Element, ElementContent, Root, RootContent, Text } from "hast";

export type VisualBlockCommandType =
  | "paragraph"
  | "h1"
  | "h2"
  | "h3"
  | "bullet"
  | "numbered"
  | "checklist"
  | "quote"
  | "code"
  | "table"
  | "divider";

export interface VisualBlockEditorHandle {
  applyBlockType: (type: VisualBlockCommandType) => void;
  applyInlineFormat: (marker: InlineMarker) => void;
  insertText: (snippet: string) => void;
  insertImage: (alt: string, url: string) => void;
  insertMarkdown: (markdown: string) => void;
}

interface SlashState {
  blockId: string;
  start: number;
  end: number;
  query: string;
}

const emptyActiveFormats: ActiveFormats = {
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

function linkInlineTimestamps() {
  function splitText(node: Text): (Text | Element)[] {
    const result: (Text | Element)[] = [];
    let offset = 0;
    for (const match of node.value.matchAll(timestampPattern())) {
      const ms = timestampMs(match[0]);
      if (ms === null) continue;
      if (match.index > offset) result.push({ type: "text", value: node.value.slice(offset, match.index) });
      result.push({
        type: "element",
        tagName: "a",
        properties: { href: "loopin-time:" + ms },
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

function detectBlockSlash(text: string, caret: number): Omit<SlashState, "blockId"> | null {
  const before = text.slice(0, caret);
  const match = /(?:^|\s)\/([^\s/]*)$/.exec(before);
  if (!match) return null;
  const query = match[1];
  return {
    start: caret - query.length - 1,
    end: caret,
    query: query.toLowerCase(),
  };
}

function hasRichInlineTokens(text: string): boolean {
  return /(\*\*[^*]+\*\*|\*[^*]+\*|~~[^~]+~~|`[^`]+`|\[\d{1,3}:\d{2}(?::\d{2})?\])/.test(text);
}

function autoResizeTextarea(el: HTMLTextAreaElement | null) {
  if (!el) return;
  el.style.height = "auto";
  if (el.scrollHeight > 0) {
    el.style.height = `${el.scrollHeight}px`;
  }
}

export const VisualBlockEditor = forwardRef<VisualBlockEditorHandle, {
  value: string;
  imagesDir?: string | null;
  onChange: (markdown: string) => void;
  onComposingChange: (composing: boolean) => void;
  onActiveFormatsChange: (formats: ActiveFormats) => void;
  onRequestImagePick: () => Promise<void> | void;
  onImageFile: (file: File) => Promise<void> | void;
  onSeekTimestamp: (ms: number) => void;
  getTimestampText: () => string;
  onInsertBookmarkShortcut: () => void;
  extractImageFile: (data: DataTransfer | null) => File | null;
}>(function VisualBlockEditor(
  {
    value,
    imagesDir,
    onChange,
    onComposingChange,
    onActiveFormatsChange,
    onRequestImagePick,
    onImageFile,
    onSeekTimestamp,
    getTimestampText,
    onInsertBookmarkShortcut,
    extractImageFile,
  },
  ref,
) {
  const { t } = useTranslation();
  const [blocks, setBlocks] = useState<NoteBlock[]>(() => parseMarkdownBlocks(value));
  const lastSerializedRef = useRef<string>(value);
  const blocksRef = useRef(blocks);
  blocksRef.current = blocks;

  const [focusedId, setFocusedId] = useState<string | null>(blocks[0]?.id ?? null);
  const activeBlockIdRef = useRef<string | null>(blocks[0]?.id ?? null);
  const selectionMapRef = useRef<Map<string, { start: number; end: number }>>(new Map());
  const textRefs = useRef<Map<string, HTMLTextAreaElement>>(new Map());
  const composingRef = useRef(false);

  const [slash, setSlash] = useState<SlashState | null>(null);
  const [slashIndex, setSlashIndex] = useState(0);
  const [draggingOver, setDraggingOver] = useState(false);

  useEffect(() => {
    if (value !== lastSerializedRef.current && !composingRef.current) {
      const reparsed = parseMarkdownBlocks(value, blocksRef.current);
      lastSerializedRef.current = value;
      setBlocks(reparsed);
      if (activeBlockIdRef.current && !reparsed.some((b) => b.id === activeBlockIdRef.current)) {
        activeBlockIdRef.current = reparsed[0]?.id ?? null;
        setFocusedId(activeBlockIdRef.current);
      }
    }
  }, [value]);

  const computeAndEmitFormats = useCallback((blockId: string | null, currentBlocks: NoteBlock[]) => {
    const block = currentBlocks.find((item) => item.id === blockId) ?? null;
    if (!block || !isTextBlock(block)) {
      onActiveFormatsChange(emptyActiveFormats);
      return;
    }
    const sel = selectionMapRef.current.get(block.id) ?? { start: block.text.length, end: block.text.length };
    const inline = detectActiveFormats(block.text, sel.start, sel.end);
    onActiveFormatsChange({
      h1: block.type === "h1",
      h2: block.type === "h2",
      h3: block.type === "h3",
      bullet: block.type === "bullet",
      numbered: block.type === "numbered",
      checklist: block.type === "checklist",
      quote: block.type === "quote",
      bold: inline.bold,
      italic: inline.italic,
      strikethrough: inline.strikethrough,
      code: inline.code,
    });
  }, [onActiveFormatsChange]);

  const commitBlocks = useCallback((nextBlocks: NoteBlock[]) => {
    const ensured = nextBlocks.length > 0
      ? nextBlocks
      : [{ id: makeBlockId(), type: "paragraph" as const, text: "" }];
    blocksRef.current = ensured;
    setBlocks(ensured);
    const serialized = serializeMarkdownBlocks(ensured);
    lastSerializedRef.current = serialized;
    onChange(serialized);
    computeAndEmitFormats(activeBlockIdRef.current, ensured);
  }, [computeAndEmitFormats, onChange]);

  const focusBlock = useCallback((id: string, caret?: number, endCaret?: number) => {
    activeBlockIdRef.current = id;
    setFocusedId(id);
    requestAnimationFrame(() => {
      const el = textRefs.current.get(id);
      if (!el) return;
      el.focus();
      const pos = caret === undefined ? el.value.length : Math.max(0, Math.min(caret, el.value.length));
      const endPos = endCaret === undefined ? pos : Math.max(pos, Math.min(endCaret, el.value.length));
      el.setSelectionRange(pos, endPos);
      selectionMapRef.current.set(id, { start: pos, end: endPos });
      autoResizeTextarea(el);
      computeAndEmitFormats(id, blocksRef.current);
    });
  }, [computeAndEmitFormats]);

  const convertBlockType = useCallback((blockId: string, nextType: VisualBlockCommandType, toggleOffToParagraph = true) => {
    const current = blocksRef.current;
    const idx = current.findIndex((b) => b.id === blockId);
    if (idx === -1) return;
    const target = current[idx];

    if (nextType === "divider" || nextType === "table" || nextType === "code") {
      const newBlock: NoteBlock = nextType === "divider"
        ? { id: makeBlockId(), type: "divider" }
        : nextType === "table"
          ? { id: makeBlockId(), type: "table", headers: ["A", "B", "C"], rows: [["", "", ""]] }
          : { id: makeBlockId(), type: "code", text: isTextBlock(target) ? target.text : "", language: "" };

      const replaceInPlace = isTextBlock(target) && target.text.trim() === "" && nextType !== "code";
      const next = [...current];
      if (nextType === "code" && isTextBlock(target)) {
        next[idx] = newBlock;
        commitBlocks(next);
        focusBlock(newBlock.id, newBlock.type === "code" ? newBlock.text.length : 0);
        return;
      }
      if (replaceInPlace) {
        next.splice(idx, 1, newBlock);
      } else {
        next.splice(idx + 1, 0, newBlock);
      }
      let nextFocusId = newBlock.id;
      if (nextType === "divider") {
        const below = next[replaceInPlace ? idx + 1 : idx + 2];
        if (!below || !isTextBlock(below)) {
          const para: NoteBlock = { id: makeBlockId(), type: "paragraph", text: "" };
          next.splice(replaceInPlace ? idx + 1 : idx + 2, 0, para);
          nextFocusId = para.id;
        } else {
          nextFocusId = below.id;
        }
      }
      commitBlocks(next);
      if (nextType === "divider") focusBlock(nextFocusId, 0);
      return;
    }

    if (!isTextBlock(target)) return;
    const resolvedType = toggleOffToParagraph && target.type === nextType ? "paragraph" : nextType;
    const text = target.text;
    const indent = isListBlock(target) ? target.indent : 0;
    const replacement: NoteBlock = resolvedType === "bullet" || resolvedType === "numbered"
      ? { id: target.id, type: resolvedType, text, indent }
      : resolvedType === "checklist"
        ? { id: target.id, type: "checklist", text, checked: false, indent }
        : { id: target.id, type: resolvedType, text };

    const next = [...current];
    next[idx] = replacement;
    commitBlocks(next);
    const sel = selectionMapRef.current.get(target.id);
    focusBlock(target.id, sel?.start, sel?.end);
  }, [commitBlocks, focusBlock]);

  useImperativeHandle(ref, () => ({
    applyBlockType(type) {
      if (composingRef.current) return;
      const targetId = activeBlockIdRef.current ?? blocksRef.current.at(-1)?.id;
      if (!targetId) return;
      const target = blocksRef.current.find((b) => b.id === targetId);
      if (!target || (!isTextBlock(target) && type !== "divider" && type !== "table")) {
        const para: NoteBlock = { id: makeBlockId(), type: "paragraph", text: "" };
        const next = [...blocksRef.current, para];
        commitBlocks(next);
        activeBlockIdRef.current = para.id;
        convertBlockType(para.id, type, true);
        return;
      }
      convertBlockType(targetId, type, true);
    },
    applyInlineFormat(marker) {
      if (composingRef.current) return;
      const targetId = activeBlockIdRef.current;
      const idx = blocksRef.current.findIndex((b) => b.id === targetId);
      const block = idx >= 0 ? blocksRef.current[idx] : null;
      if (!block || !isTextBlock(block) || block.type === "code") return;
      const sel = selectionMapRef.current.get(block.id) ?? { start: block.text.length, end: block.text.length };
      const res = toggleInlineWrap(block.text, sel.start, sel.end, marker);
      const next = [...blocksRef.current];
      next[idx] = { ...block, text: res.value };
      commitBlocks(next);
      focusBlock(block.id, res.start, res.end);
    },
    insertText(snippet) {
      if (composingRef.current) return;
      const targetId = activeBlockIdRef.current ?? blocksRef.current.at(-1)?.id;
      const idx = blocksRef.current.findIndex((b) => b.id === targetId);
      const block = idx >= 0 ? blocksRef.current[idx] : null;
      if (block && isTextBlock(block)) {
        const sel = selectionMapRef.current.get(block.id) ?? { start: block.text.length, end: block.text.length };
        const nextText = block.text.slice(0, sel.start) + snippet + block.text.slice(sel.end);
        const next = [...blocksRef.current];
        next[idx] = { ...block, text: nextText };
        commitBlocks(next);
        focusBlock(block.id, sel.start + snippet.length);
        return;
      }
      const para: NoteBlock = { id: makeBlockId(), type: "paragraph", text: snippet };
      commitBlocks([...blocksRef.current, para]);
      focusBlock(para.id, snippet.length);
    },
    insertImage(alt, url) {
      if (composingRef.current) return;
      const current = blocksRef.current;
      const targetIdx = current.findIndex((b) => b.id === activeBlockIdRef.current);
      const insertAt = targetIdx >= 0 ? targetIdx : current.length - 1;
      const active = insertAt >= 0 ? current[insertAt] : null;
      const imageBlock: NoteBlock = { id: makeBlockId(), type: "image", alt, url };
      const next = [...current];
      if (active && active.type === "paragraph" && active.text.trim() === "") {
        next.splice(insertAt, 1, imageBlock);
      } else {
        next.splice(insertAt + 1, 0, imageBlock);
      }
      const trailingPara: NoteBlock = { id: makeBlockId(), type: "paragraph", text: "" };
      const imgIdx = next.findIndex((b) => b.id === imageBlock.id);
      if (imgIdx === next.length - 1) {
        next.push(trailingPara);
      }
      commitBlocks(next);
      focusBlock(next[imgIdx + 1]?.id ?? imageBlock.id, 0);
    },
    insertMarkdown(markdown) {
      if (composingRef.current) return;
      const current = blocksRef.current;
      const parsed = parseMarkdownBlocks(markdown);
      const isSingleEmpty = current.length === 1 && current[0].type === "paragraph" && current[0].text === "";
      const next = isSingleEmpty ? parsed : [...current, ...parsed];
      commitBlocks(next);
      const lastText = [...next].reverse().find(isTextBlock);
      if (lastText) focusBlock(lastText.id, lastText.text.length);
    },
  }), [commitBlocks, convertBlockType, focusBlock]);

  const numberedLabels = useMemo(() => computeNumberedLabels(blocks), [blocks]);

  const slashItems = useMemo(() => [
    { id: "paragraph", label: t.noteEditor.paragraph, icon: Pilcrow, keywords: ["text", "paragraph", "van ban", "p"] },
    { id: "h1", label: t.noteEditor.heading1, icon: Heading1, keywords: ["h1", "heading", "title"] },
    { id: "h2", label: t.noteEditor.heading2, icon: Heading2, keywords: ["h2", "heading"] },
    { id: "h3", label: t.noteEditor.heading3, icon: Heading3, keywords: ["h3", "heading"] },
    { id: "checklist", label: t.noteEditor.checklist, icon: ListChecks, keywords: ["todo", "task", "check", "viec"] },
    { id: "bullet", label: t.noteEditor.bulletList, icon: List, keywords: ["ul", "list", "bullet"] },
    { id: "numbered", label: t.noteEditor.numberedList, icon: ListOrdered, keywords: ["ol", "number"] },
    { id: "quote", label: t.noteEditor.quote, icon: Quote, keywords: ["quote", "blockquote"] },
    { id: "code", label: t.noteEditor.codeBlock, icon: FileCode2, keywords: ["code", "pre"] },
    { id: "table", label: t.noteEditor.table, icon: Table, keywords: ["table", "grid", "bang"] },
    { id: "divider", label: t.noteEditor.divider, icon: Minus, keywords: ["hr", "line", "divider"] },
    { id: "image", label: t.noteEditor.insertImage, icon: ImagePlus, keywords: ["img", "image", "photo", "anh"] },
    { id: "time", label: t.noteEditor.insertTimestamp, icon: Clock3, keywords: ["time", "timestamp", "moc"] },
  ] as const, [t]);

  const filteredSlash = useMemo(() => {
    if (!slash) return [];
    if (!slash.query) return [...slashItems];
    return slashItems.filter((item) =>
      item.label.toLowerCase().includes(slash.query)
      || item.keywords.some((kw) => kw.includes(slash.query)));
  }, [slash, slashItems]);

  function runSlashCommand(index: number) {
    if (!slash || !filteredSlash[index]) return;
    const item = filteredSlash[index];
    const currentSlash = slash;
    setSlash(null);
    setSlashIndex(0);

    const blockIdx = blocksRef.current.findIndex((b) => b.id === currentSlash.blockId);
    const block = blockIdx >= 0 ? blocksRef.current[blockIdx] : null;
    if (!block || !isTextBlock(block)) return;

    const cleanedText = block.text.slice(0, currentSlash.start) + block.text.slice(currentSlash.end);
    const next = [...blocksRef.current];
    next[blockIdx] = { ...block, text: cleanedText };
    blocksRef.current = next;
    selectionMapRef.current.set(block.id, { start: currentSlash.start, end: currentSlash.start });

    if (item.id === "time") {
      const ts = getTimestampText();
      const withTime = cleanedText.slice(0, currentSlash.start) + ts + cleanedText.slice(currentSlash.start);
      next[blockIdx] = { ...block, text: withTime };
      commitBlocks(next);
      focusBlock(block.id, currentSlash.start + ts.length);
      return;
    }
    if (item.id === "image") {
      commitBlocks(next);
      activeBlockIdRef.current = block.id;
      void onRequestImagePick();
      return;
    }

    commitBlocks(next);
    convertBlockType(block.id, item.id, false);
  }

  function insertNewBlockAfter(index: number, block: NoteBlock, focusId?: string) {
    const next = [...blocksRef.current];
    next.splice(index + 1, 0, block);
    commitBlocks(next);
    focusBlock(focusId ?? block.id, 0);
  }

  function deleteBlockAt(index: number) {
    const current = blocksRef.current;
    if (current.length === 1) {
      const reset: NoteBlock = { id: current[0].id, type: "paragraph", text: "" };
      commitBlocks([reset]);
      focusBlock(reset.id, 0);
      return;
    }
    const next = current.filter((_, i) => i !== index);
    commitBlocks(next);
    const fallback = next[Math.max(0, index - 1)];
    if (fallback && isTextBlock(fallback)) {
      focusBlock(fallback.id, fallback.text.length);
    }
  }

  function handleBlockTextChange(blockId: string, nextValue: string, caret: number, isEventComposing: boolean) {
    const idx = blocksRef.current.findIndex((b) => b.id === blockId);
    if (idx === -1) return;
    const block = blocksRef.current[idx];
    if (!isTextBlock(block)) return;

    const composing = composingRef.current || isEventComposing;
    if (!composing && block.type === "paragraph") {
      const shortcut = detectInlinePrefixShortcut(nextValue);
      if (shortcut) {
        if (shortcut.type === "divider") {
          const next = [...blocksRef.current];
          const divider: NoteBlock = { id: makeBlockId(), type: "divider" };
          const para: NoteBlock = { id: makeBlockId(), type: "paragraph", text: "" };
          next.splice(idx, 1, divider, para);
          commitBlocks(next);
          setSlash(null);
          focusBlock(para.id, 0);
          return;
        }
        const converted: NoteBlock = shortcut.type === "bullet" || shortcut.type === "numbered"
          ? { id: block.id, type: shortcut.type, text: shortcut.rest, indent: 0 }
          : shortcut.type === "checklist"
            ? { id: block.id, type: "checklist", text: shortcut.rest, checked: false, indent: 0 }
            : { id: block.id, type: shortcut.type, text: shortcut.rest };
        const next = [...blocksRef.current];
        next[idx] = converted;
        commitBlocks(next);
        setSlash(null);
        focusBlock(converted.id, 0);
        return;
      }
    }

    const next = [...blocksRef.current];
    next[idx] = { ...block, text: nextValue };
    blocksRef.current = next;
    setBlocks(next);
    selectionMapRef.current.set(blockId, { start: caret, end: caret });

    const serialized = serializeMarkdownBlocks(next);
    lastSerializedRef.current = serialized;
    onChange(serialized);

    if (!composing && block.type !== "code") {
      const found = detectBlockSlash(nextValue, caret);
      setSlash(found ? { ...found, blockId } : null);
      setSlashIndex(0);
    } else {
      setSlash(null);
    }
    computeAndEmitFormats(blockId, next);
  }

  function handleBlockKeyDown(event: ReactKeyboardEvent<HTMLTextAreaElement>, index: number) {
    if (isImeKey(event.nativeEvent) || composingRef.current) return;
    const block = blocksRef.current[index];
    if (!block || !isTextBlock(block)) return;

    // 1. Slash menu navigation
    if (slash && slash.blockId === block.id && filteredSlash.length > 0) {
      if (event.key === "ArrowDown") {
        event.preventDefault();
        setSlashIndex((i) => (i + 1) % filteredSlash.length);
        return;
      }
      if (event.key === "ArrowUp") {
        event.preventDefault();
        setSlashIndex((i) => (i - 1 + filteredSlash.length) % filteredSlash.length);
        return;
      }
      if (event.key === "Enter" && !event.shiftKey && !event.ctrlKey) {
        event.preventDefault();
        runSlashCommand(Math.min(slashIndex, filteredSlash.length - 1));
        return;
      }
      if (event.key === "Escape") {
        event.preventDefault();
        event.stopPropagation();
        setSlash(null);
        return;
      }
    }

    // 2. Formatting shortcuts inside visual block (Ctrl+Shift+B/X/7/8/9, Ctrl+I, Ctrl+E)
    if (event.ctrlKey && !event.altKey) {
      const lower = event.key.toLowerCase();
      if (event.shiftKey && lower === "b") {
        event.preventDefault();
        if (!event.repeat && block.type !== "code") {
          const sel = { start: event.currentTarget.selectionStart, end: event.currentTarget.selectionEnd };
          const res = toggleInlineWrap(block.text, sel.start, sel.end, "**");
          const next = [...blocksRef.current];
          next[index] = { ...block, text: res.value };
          commitBlocks(next);
          focusBlock(block.id, res.start, res.end);
        }
        return;
      }
      if (!event.shiftKey && lower === "i" && block.type !== "code") {
        event.preventDefault();
        if (!event.repeat) {
          const sel = { start: event.currentTarget.selectionStart, end: event.currentTarget.selectionEnd };
          const res = toggleInlineWrap(block.text, sel.start, sel.end, "*");
          const next = [...blocksRef.current];
          next[index] = { ...block, text: res.value };
          commitBlocks(next);
          focusBlock(block.id, res.start, res.end);
        }
        return;
      }
      if (event.shiftKey && lower === "x" && block.type !== "code") {
        event.preventDefault();
        if (!event.repeat) {
          const sel = { start: event.currentTarget.selectionStart, end: event.currentTarget.selectionEnd };
          const res = toggleInlineWrap(block.text, sel.start, sel.end, "~~");
          const next = [...blocksRef.current];
          next[index] = { ...block, text: res.value };
          commitBlocks(next);
          focusBlock(block.id, res.start, res.end);
        }
        return;
      }
      if (!event.shiftKey && lower === "e" && block.type !== "code") {
        event.preventDefault();
        if (!event.repeat) {
          const sel = { start: event.currentTarget.selectionStart, end: event.currentTarget.selectionEnd };
          const res = toggleInlineWrap(block.text, sel.start, sel.end, "`");
          const next = [...blocksRef.current];
          next[index] = { ...block, text: res.value };
          commitBlocks(next);
          focusBlock(block.id, res.start, res.end);
        }
        return;
      }
    }

    const start = event.currentTarget.selectionStart;
    const end = event.currentTarget.selectionEnd;

    // 3. Code block Enter inserts newline; Ctrl+Enter exits to new paragraph
    if (block.type === "code") {
      if (event.key === "Enter" && event.ctrlKey) {
        event.preventDefault();
        insertNewBlockAfter(index, { id: makeBlockId(), type: "paragraph", text: "" });
      }
      return;
    }

    // 4. Tab / Shift+Tab indents or outdents list & checklist blocks
    if (event.key === "Tab" && isListBlock(block)) {
      event.preventDefault();
      const nextIndent = event.shiftKey
        ? Math.max(0, block.indent - 1)
        : Math.min(4, block.indent + 1);
      if (nextIndent !== block.indent) {
        const next = [...blocksRef.current];
        next[index] = { ...block, indent: nextIndent };
        commitBlocks(next);
        focusBlock(block.id, start, end);
      }
      return;
    }

    // 5. Enter creates continuation or exits empty list item (Shift+Enter inserts soft newline inside block)
    if (event.key === "Enter" && !event.shiftKey && !event.ctrlKey && !event.altKey) {
      event.preventDefault();

      // Convert `---` on Enter
      if (block.type === "paragraph" && block.text.trim() === "---") {
        const next = [...blocksRef.current];
        const divider: NoteBlock = { id: makeBlockId(), type: "divider" };
        const para: NoteBlock = { id: makeBlockId(), type: "paragraph", text: "" };
        next.splice(index, 1, divider, para);
        commitBlocks(next);
        focusBlock(para.id, 0);
        return;
      }

      // Empty list / checklist / quote -> outdent or revert to paragraph
      if (block.text.trim() === "" && (isListBlock(block) || block.type === "quote")) {
        if (isListBlock(block) && block.indent > 0) {
          const next = [...blocksRef.current];
          next[index] = { ...block, indent: block.indent - 1 };
          commitBlocks(next);
          focusBlock(block.id, 0);
          return;
        }
        const next = [...blocksRef.current];
        next[index] = { id: block.id, type: "paragraph", text: "" };
        commitBlocks(next);
        focusBlock(block.id, 0);
        return;
      }

      const beforeText = block.text.slice(0, start);
      const afterText = block.text.slice(end);
      const next = [...blocksRef.current];
      next[index] = { ...block, text: beforeText };

      let newBlock: NoteBlock;
      if (block.type === "bullet" || block.type === "numbered") {
        newBlock = { id: makeBlockId(), type: block.type, text: afterText, indent: block.indent };
      } else if (block.type === "checklist") {
        newBlock = { id: makeBlockId(), type: "checklist", text: afterText, checked: false, indent: block.indent };
      } else if (block.type === "quote") {
        newBlock = { id: makeBlockId(), type: "quote", text: afterText };
      } else {
        // paragraph or heading (Enter after heading starts a normal paragraph)
        newBlock = { id: makeBlockId(), type: "paragraph", text: afterText };
      }
      next.splice(index + 1, 0, newBlock);
      commitBlocks(next);
      focusBlock(newBlock.id, 0);
      return;
    }

    // 6. Backspace at start of block: outdent, convert to paragraph, or merge with previous text block
    if (event.key === "Backspace" && start === 0 && end === 0) {
      if (isListBlock(block) && block.indent > 0) {
        event.preventDefault();
        const next = [...blocksRef.current];
        next[index] = { ...block, indent: block.indent - 1 };
        commitBlocks(next);
        focusBlock(block.id, 0);
        return;
      }
      if (block.type !== "paragraph") {
        event.preventDefault();
        const next = [...blocksRef.current];
        next[index] = { id: block.id, type: "paragraph", text: block.text };
        commitBlocks(next);
        focusBlock(block.id, 0);
        return;
      }
      if (index > 0) {
        event.preventDefault();
        const prev = blocksRef.current[index - 1];
        if (prev.type === "divider") {
          const next = blocksRef.current.filter((_, i) => i !== index - 1);
          commitBlocks(next);
          focusBlock(block.id, 0);
          return;
        }
        if (isTextBlock(prev)) {
          const mergeAt = prev.text.length;
          const next = blocksRef.current.filter((_, i) => i !== index);
          next[index - 1] = { ...prev, text: prev.text + block.text };
          commitBlocks(next);
          focusBlock(prev.id, mergeAt);
          return;
        }
      }
    }

    // 7. ArrowUp / ArrowDown across adjacent blocks at boundaries
    if (event.key === "ArrowUp" && !event.shiftKey && !event.altKey) {
      if (!block.text.slice(0, start).includes("\n")) {
        for (let i = index - 1; i >= 0; i--) {
          const candidate = blocksRef.current[i];
          if (isTextBlock(candidate)) {
            event.preventDefault();
            focusBlock(candidate.id, candidate.text.length);
            return;
          }
        }
      }
    }
    if (event.key === "ArrowDown" && !event.shiftKey && !event.altKey) {
      if (!block.text.slice(end).includes("\n")) {
        for (let i = index + 1; i < blocksRef.current.length; i++) {
          const candidate = blocksRef.current[i];
          if (isTextBlock(candidate)) {
            event.preventDefault();
            focusBlock(candidate.id, 0);
            return;
          }
        }
      }
    }
  }

  function handlePaste(event: ClipboardEvent<HTMLDivElement>, blockId: string) {
    if (composingRef.current) return;
    const file = extractImageFile(event.clipboardData);
    if (!file) return;
    event.preventDefault();
    activeBlockIdRef.current = blockId;
    void onImageFile(file);
  }

  function handleDrop(event: DragEvent<HTMLDivElement>) {
    setDraggingOver(false);
    if (composingRef.current) return;
    const file = extractImageFile(event.dataTransfer);
    if (!file) return;
    event.preventDefault();
    void onImageFile(file);
  }

  function placeholderFor(block: Extract<NoteBlock, { text: string }>, index: number): string {
    switch (block.type) {
      case "h1":
      case "h2":
      case "h3":
        return t.noteEditor.headingPlaceholder;
      case "bullet":
      case "numbered":
        return t.noteEditor.listPlaceholder;
      case "checklist":
        return t.noteEditor.checklistPlaceholder;
      case "quote":
        return t.noteEditor.quotePlaceholder;
      case "code":
        return t.noteEditor.codePlaceholder;
      case "paragraph":
        return index === 0 ? t.noteEditor.blockPlaceholder : "";
    }
  }

  return (
    <div
      className="visual-editor"
      data-dragging={draggingOver ? "true" : "false"}
      onDragOver={(event) => {
        if (event.dataTransfer?.types.includes("Files")) {
          event.preventDefault();
          setDraggingOver(true);
        }
      }}
      onDragLeave={() => setDraggingOver(false)}
      onDrop={handleDrop}
      onKeyDown={(event) => {
        if (isImeKey(event.nativeEvent) || composingRef.current) return;
        if (event.ctrlKey && !event.altKey && !event.shiftKey && event.key.toLowerCase() === "b") {
          event.preventDefault();
          if (!event.repeat) onInsertBookmarkShortcut();
        }
      }}
    >
      {blocks.map((block, index) => {
        const indentStyle = isListBlock(block)
          ? { paddingInlineStart: `${block.indent * 22}px` }
          : undefined;
        const showSlash = slash && slash.blockId === block.id && filteredSlash.length > 0;
        const numberLabel = block.type === "numbered" ? (numberedLabels.get(block.id) ?? 1) : null;

        return (
          <div
            key={block.id}
            className={`visual-block block-type-${block.type}`}
            data-focused={focusedId === block.id ? "true" : "false"}
            style={indentStyle}
            onPaste={(event) => handlePaste(event, block.id)}
          >
            <div className="block-gutter no-print">
              <button
                type="button"
                className="block-gutter-btn"
                aria-label={t.noteEditor.addBlock}
                title={t.noteEditor.addBlock}
                onClick={() => insertNewBlockAfter(index, { id: makeBlockId(), type: "paragraph", text: "" })}
              >
                <Plus size={13} aria-hidden="true" />
              </button>
              <button
                type="button"
                className="block-gutter-btn block-gutter-delete"
                aria-label={t.noteEditor.deleteBlock}
                title={t.noteEditor.deleteBlock}
                onClick={() => deleteBlockAt(index)}
              >
                <Trash2 size={12} aria-hidden="true" />
              </button>
            </div>

            <div className="visual-block-body">
              {showSlash && (
                <div className="slash-menu" role="listbox" aria-label={t.noteEditor.slashHint}>
                  <div className="slash-menu-title">{t.noteEditor.slashHint}</div>
                  {filteredSlash.map((item, idx) => {
                    const Icon = item.icon;
                    return (
                      <button
                        key={item.id}
                        type="button"
                        role="option"
                        aria-selected={idx === Math.min(slashIndex, filteredSlash.length - 1)}
                        className="popover-item"
                        onMouseDown={(event) => {
                          event.preventDefault();
                          runSlashCommand(idx);
                        }}
                      >
                        <Icon size={14} aria-hidden="true" />
                        <span>{item.label}</span>
                      </button>
                    );
                  })}
                </div>
              )}

              {block.type === "divider" ? (
                <hr className="visual-divider" />
              ) : block.type === "image" ? (
                <figure className="visual-image-block">
                  {(() => {
                    const src = resolveLocalImageSrc(block.url, imagesDir ?? undefined);
                    return src ? (
                      <img className="note-image" src={src} alt={block.alt || t.noteEditor.imageAlt} />
                    ) : (
                      <span className="workspace-hint">{block.alt || block.url}</span>
                    );
                  })()}
                  <input
                    className="visual-caption-input"
                    value={block.alt}
                    placeholder={t.noteEditor.captionPlaceholder}
                    aria-label={t.noteEditor.captionPlaceholder}
                    onFocus={() => {
                      activeBlockIdRef.current = block.id;
                      setFocusedId(block.id);
                      computeAndEmitFormats(block.id, blocksRef.current);
                    }}
                    onCompositionStart={() => {
                      composingRef.current = true;
                      onComposingChange(true);
                    }}
                    onCompositionEnd={(event) => {
                      composingRef.current = false;
                      onComposingChange(false);
                      const next = [...blocksRef.current];
                      next[index] = { ...block, alt: event.currentTarget.value };
                      commitBlocks(next);
                    }}
                    onChange={(event) => {
                      const next = [...blocksRef.current];
                      next[index] = { ...block, alt: event.currentTarget.value };
                      if (composingRef.current || (event.nativeEvent as InputEvent).isComposing) {
                        blocksRef.current = next;
                        setBlocks(next);
                      } else {
                        commitBlocks(next);
                      }
                    }}
                  />
                </figure>
              ) : block.type === "table" ? (
                <div className="visual-table-block">
                  <table>
                    <thead>
                      <tr>
                        {block.headers.map((header, colIdx) => (
                          <th key={colIdx}>
                            <input
                              className="visual-table-input"
                              value={header}
                              aria-label={`${t.noteEditor.table} ${colIdx + 1}`}
                              placeholder={t.noteEditor.emptyTableCell}
                              onFocus={() => {
                                activeBlockIdRef.current = block.id;
                                setFocusedId(block.id);
                                computeAndEmitFormats(block.id, blocksRef.current);
                              }}
                              onCompositionStart={() => {
                                composingRef.current = true;
                                onComposingChange(true);
                              }}
                              onCompositionEnd={(event) => {
                                composingRef.current = false;
                                onComposingChange(false);
                                const nextHeaders = [...block.headers];
                                nextHeaders[colIdx] = event.currentTarget.value;
                                const next = [...blocksRef.current];
                                next[index] = { ...block, headers: nextHeaders };
                                commitBlocks(next);
                              }}
                              onChange={(event) => {
                                const nextHeaders = [...block.headers];
                                nextHeaders[colIdx] = event.currentTarget.value;
                                const next = [...blocksRef.current];
                                next[index] = { ...block, headers: nextHeaders };
                                if (composingRef.current || (event.nativeEvent as InputEvent).isComposing) {
                                  blocksRef.current = next;
                                  setBlocks(next);
                                } else {
                                  commitBlocks(next);
                                }
                              }}
                            />
                          </th>
                        ))}
                      </tr>
                    </thead>
                    <tbody>
                      {block.rows.map((row, rowIdx) => (
                        <tr key={rowIdx}>
                          {row.map((cell, colIdx) => (
                            <td key={colIdx}>
                              <input
                                className="visual-table-input"
                                value={cell}
                                aria-label={`${t.noteEditor.table} ${rowIdx + 1}:${colIdx + 1}`}
                                onFocus={() => {
                                  activeBlockIdRef.current = block.id;
                                  setFocusedId(block.id);
                                  computeAndEmitFormats(block.id, blocksRef.current);
                                }}
                                onCompositionStart={() => {
                                  composingRef.current = true;
                                  onComposingChange(true);
                                }}
                                onCompositionEnd={(event) => {
                                  composingRef.current = false;
                                  onComposingChange(false);
                                  const nextRows = block.rows.map((r, ri) =>
                                    ri === rowIdx ? r.map((c, ci) => (ci === colIdx ? event.currentTarget.value : c)) : r);
                                  const next = [...blocksRef.current];
                                  next[index] = { ...block, rows: nextRows };
                                  commitBlocks(next);
                                }}
                                onChange={(event) => {
                                  const nextRows = block.rows.map((r, ri) =>
                                    ri === rowIdx ? r.map((c, ci) => (ci === colIdx ? event.currentTarget.value : c)) : r);
                                  const next = [...blocksRef.current];
                                  next[index] = { ...block, rows: nextRows };
                                  if (composingRef.current || (event.nativeEvent as InputEvent).isComposing) {
                                    blocksRef.current = next;
                                    setBlocks(next);
                                  } else {
                                    commitBlocks(next);
                                  }
                                }}
                              />
                            </td>
                          ))}
                        </tr>
                      ))}
                    </tbody>
                  </table>
                  <div className="visual-table-actions no-print">
                    <button
                      type="button"
                      className="ghost-button"
                      onClick={() => {
                        const next = [...blocksRef.current];
                        next[index] = {
                          ...block,
                          rows: [...block.rows, new Array(block.headers.length).fill("")],
                        };
                        commitBlocks(next);
                      }}
                    >
                      <Rows3 size={13} aria-hidden="true" />
                      <span>{t.noteEditor.addRow}</span>
                    </button>
                    <button
                      type="button"
                      className="ghost-button"
                      onClick={() => {
                        const next = [...blocksRef.current];
                        next[index] = {
                          ...block,
                          headers: [...block.headers, String.fromCharCode(65 + Math.min(25, block.headers.length))],
                          rows: block.rows.map((r) => [...r, ""]),
                        };
                        commitBlocks(next);
                      }}
                    >
                      <Columns3 size={13} aria-hidden="true" />
                      <span>{t.noteEditor.addColumn}</span>
                    </button>
                    {block.rows.length > 1 && (
                      <button
                        type="button"
                        className="ghost-button"
                        onClick={() => {
                          const next = [...blocksRef.current];
                          next[index] = { ...block, rows: block.rows.slice(0, -1) };
                          commitBlocks(next);
                        }}
                      >
                        {t.noteEditor.removeRow}
                      </button>
                    )}
                    {block.headers.length > 1 && (
                      <button
                        type="button"
                        className="ghost-button"
                        onClick={() => {
                          const next = [...blocksRef.current];
                          next[index] = {
                            ...block,
                            headers: block.headers.slice(0, -1),
                            rows: block.rows.map((r) => r.slice(0, -1)),
                          };
                          commitBlocks(next);
                        }}
                      >
                        {t.noteEditor.removeColumn}
                      </button>
                    )}
                  </div>
                </div>
              ) : block.type === "code" ? (
                <div className="visual-code-block">
                  <div className="visual-code-header no-print">
                    <Code2 size={13} aria-hidden="true" />
                    <input
                      className="visual-code-lang"
                      value={block.language}
                      placeholder="text"
                      aria-label={t.noteEditor.codeBlock}
                      onFocus={() => {
                        activeBlockIdRef.current = block.id;
                        setFocusedId(block.id);
                      }}
                      onChange={(event) => {
                        const next = [...blocksRef.current];
                        next[index] = { ...block, language: event.currentTarget.value.replace(/\s+/g, "") };
                        commitBlocks(next);
                      }}
                    />
                  </div>
                  <textarea
                    ref={(el) => {
                      if (el) {
                        textRefs.current.set(block.id, el);
                        autoResizeTextarea(el);
                      } else {
                        textRefs.current.delete(block.id);
                      }
                    }}
                    className="visual-textarea visual-code-input"
                    rows={1}
                    value={block.text}
                    placeholder={placeholderFor(block, index)}
                    onFocus={() => {
                      activeBlockIdRef.current = block.id;
                      setFocusedId(block.id);
                      computeAndEmitFormats(block.id, blocksRef.current);
                    }}
                    onCompositionStart={() => {
                      composingRef.current = true;
                      onComposingChange(true);
                    }}
                    onCompositionEnd={(event) => {
                      composingRef.current = false;
                      onComposingChange(false);
                      handleBlockTextChange(block.id, event.currentTarget.value, event.currentTarget.selectionStart, false);
                    }}
                    onChange={(event) => {
                      const composing = (event.nativeEvent as InputEvent).isComposing;
                      if (composing) {
                        composingRef.current = true;
                        onComposingChange(true);
                      }
                      handleBlockTextChange(block.id, event.currentTarget.value, event.currentTarget.selectionStart, composing);
                      autoResizeTextarea(event.currentTarget);
                    }}
                    onKeyDown={(event) => handleBlockKeyDown(event, index)}
                  />
                </div>
              ) : (
                <div className={`visual-line-row visual-row-${block.type}`} data-checked={block.type === "checklist" && block.checked ? "true" : "false"}>
                  {block.type === "bullet" && (
                    <span className="visual-bullet-marker" aria-hidden="true">•</span>
                  )}
                  {block.type === "numbered" && (
                    <span className="visual-number-marker" aria-hidden="true">{numberLabel}.</span>
                  )}
                  {block.type === "checklist" && (
                    <input
                      type="checkbox"
                      className="visual-checkbox"
                      checked={block.checked}
                      aria-label={block.text || t.noteEditor.checklistPlaceholder}
                      onChange={(event) => {
                        const next = [...blocksRef.current];
                        next[index] = { ...block, checked: event.currentTarget.checked };
                        commitBlocks(next);
                      }}
                    />
                  )}
                  <div className="visual-line-content">
                    {focusedId !== block.id && block.text.trim() !== "" && hasRichInlineTokens(block.text) ? (
                      <div
                        className="visual-inline-view"
                        onClick={() => focusBlock(block.id, block.text.length)}
                      >
                        <Markdown
                          skipHtml
                          remarkPlugins={[remarkGfm]}
                          rehypePlugins={[linkInlineTimestamps]}
                          urlTransform={(val) => /^loopin-time:\d+$/.test(val) ? val : ""}
                          components={{
                            p: ({ children }) => <span>{children}</span>,
                            a: ({ href, children }) => {
                              const m = /^loopin-time:(\d+)$/.exec(href ?? "");
                              const ms = m ? Number(m[1]) : NaN;
                              return Number.isSafeInteger(ms)
                                ? (
                                  <button
                                    type="button"
                                    className="timestamp"
                                    onClick={(event) => {
                                      event.stopPropagation();
                                      onSeekTimestamp(ms);
                                    }}
                                  >
                                    {children}
                                  </button>
                                )
                                : <span>{children}</span>;
                            },
                          }}
                        >
                          {block.text}
                        </Markdown>
                      </div>
                    ) : (
                      <textarea
                        ref={(el) => {
                          if (el) {
                            textRefs.current.set(block.id, el);
                            autoResizeTextarea(el);
                          } else {
                            textRefs.current.delete(block.id);
                          }
                        }}
                        className={`visual-textarea visual-text-${block.type}`}
                        rows={1}
                        aria-label={block.type === "paragraph" ? t.noteEditor.title : undefined}
                        value={block.text}
                        placeholder={placeholderFor(block, index)}
                        onFocus={(event) => {
                          activeBlockIdRef.current = block.id;
                          setFocusedId(block.id);
                          selectionMapRef.current.set(block.id, {
                            start: event.currentTarget.selectionStart,
                            end: event.currentTarget.selectionEnd,
                          });
                          computeAndEmitFormats(block.id, blocksRef.current);
                        }}
                        onSelect={(event) => {
                          selectionMapRef.current.set(block.id, {
                            start: event.currentTarget.selectionStart,
                            end: event.currentTarget.selectionEnd,
                          });
                          computeAndEmitFormats(block.id, blocksRef.current);
                        }}
                        onCompositionStart={() => {
                          composingRef.current = true;
                          onComposingChange(true);
                          setSlash(null);
                        }}
                        onCompositionEnd={(event) => {
                          composingRef.current = false;
                          onComposingChange(false);
                          handleBlockTextChange(
                            block.id,
                            event.currentTarget.value,
                            event.currentTarget.selectionStart,
                            false,
                          );
                          autoResizeTextarea(event.currentTarget);
                        }}
                        onChange={(event) => {
                          const composing = (event.nativeEvent as InputEvent).isComposing;
                          if (composing) {
                            composingRef.current = true;
                            onComposingChange(true);
                          }
                          handleBlockTextChange(
                            block.id,
                            event.currentTarget.value,
                            event.currentTarget.selectionStart,
                            composing,
                          );
                          autoResizeTextarea(event.currentTarget);
                        }}
                        onKeyDown={(event) => handleBlockKeyDown(event, index)}
                        onClick={(event) => {
                          if (!event.ctrlKey || composingRef.current) return;
                          const at = event.currentTarget.selectionStart;
                          for (const match of block.text.matchAll(timestampPattern())) {
                            if (at < match.index || at > match.index + match[0].length) continue;
                            const ms = timestampMs(match[0]);
                            if (ms !== null) onSeekTimestamp(ms);
                            break;
                          }
                        }}
                      />
                    )}
                  </div>
                </div>
              )}
            </div>
          </div>
        );
      })}

      <div
        className="visual-trailing-pad"
        onClick={() => {
          const last = blocksRef.current.at(-1);
          if (last && isTextBlock(last) && last.type !== "code") {
            focusBlock(last.id, last.text.length);
          } else {
            const para: NoteBlock = { id: makeBlockId(), type: "paragraph", text: "" };
            commitBlocks([...blocksRef.current, para]);
            focusBlock(para.id, 0);
          }
        }}
      />
    </div>
  );
});
