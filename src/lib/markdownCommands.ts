export type LinePrefixKind = "h1" | "h2" | "h3" | "bullet" | "numbered" | "checklist" | "quote";
export type InlineMarker = "**" | "*" | "~~" | "`";

export interface EditResult {
  value: string;
  start: number;
  end: number;
}

export interface ActiveFormats {
  h1: boolean;
  h2: boolean;
  h3: boolean;
  bullet: boolean;
  numbered: boolean;
  checklist: boolean;
  quote: boolean;
  bold: boolean;
  italic: boolean;
  strikethrough: boolean;
  code: boolean;
}

type ParsedLine = {
  indent: string;
  kind: LinePrefixKind | null;
  prefixLen: number;
  content: string;
  num?: number;
};

function parseLinePrefix(line: string): ParsedLine {
  const heading = /^([ \t]*)(#{1,3})\s+(.*)$/.exec(line);
  if (heading) {
    const level = heading[2].length;
    const kind = level === 1 ? "h1" : level === 2 ? "h2" : "h3";
    return {
      indent: heading[1],
      kind,
      prefixLen: line.length - heading[3].length,
      content: heading[3],
    };
  }
  const bareHeading = /^([ \t]*)(#{1,3})$/.exec(line);
  if (bareHeading) {
    const level = bareHeading[2].length;
    return {
      indent: bareHeading[1],
      kind: level === 1 ? "h1" : level === 2 ? "h2" : "h3",
      prefixLen: line.length,
      content: "",
    };
  }

  const checklist = /^([ \t]*)[-*+]\s+\[( |x|X)\](?:\s+(.*))?$/.exec(line);
  if (checklist) {
    const content = checklist[3] ?? "";
    return {
      indent: checklist[1],
      kind: "checklist",
      prefixLen: line.length - content.length,
      content,
    };
  }

  const bullet = /^([ \t]*)[-*+](?:\s+(.*))?$/.exec(line);
  if (bullet && !/^\s*---\s*$/.test(line)) {
    const content = bullet[2] ?? "";
    return {
      indent: bullet[1],
      kind: "bullet",
      prefixLen: line.length - content.length,
      content,
    };
  }

  const numbered = /^([ \t]*)(\d+)\.(?:\s+(.*))?$/.exec(line);
  if (numbered) {
    const content = numbered[3] ?? "";
    return {
      indent: numbered[1],
      kind: "numbered",
      prefixLen: line.length - content.length,
      content,
      num: Number(numbered[2]),
    };
  }

  const quote = /^([ \t]*)>(?:\s?(.*))?$/.exec(line);
  if (quote) {
    const content = quote[2] ?? "";
    return {
      indent: quote[1],
      kind: "quote",
      prefixLen: line.length - content.length,
      content,
    };
  }

  const plain = /^([ \t]*)(.*)$/.exec(line)!;
  return {
    indent: plain[1],
    kind: null,
    prefixLen: plain[1].length,
    content: plain[2],
  };
}

function isInsideCodeFence(text: string, offset: number): boolean {
  let inFence = false;
  const before = text.slice(0, offset);
  for (const line of before.split("\n")) {
    if (/^\s*```/.test(line)) inFence = !inFence;
  }
  return inFence;
}

function lineBounds(text: string, start: number, end: number) {
  const safeStart = Math.max(0, Math.min(start, text.length));
  const safeEnd = Math.max(safeStart, Math.min(end, text.length));
  const blockStart = text.lastIndexOf("\n", Math.max(0, safeStart - 1)) + 1;
  let searchEnd = safeEnd;
  if (safeEnd > safeStart && text[safeEnd - 1] === "\n") searchEnd -= 1;
  const nextBreak = text.indexOf("\n", searchEnd);
  const blockEnd = nextBreak === -1 ? text.length : nextBreak;
  return { blockStart, blockEnd };
}

function formatLine(indent: string, kind: LinePrefixKind, content: string, number = 1): string {
  switch (kind) {
    case "h1": return `${indent}# ${content}`;
    case "h2": return `${indent}## ${content}`;
    case "h3": return `${indent}### ${content}`;
    case "bullet": return `${indent}- ${content}`;
    case "numbered": return `${indent}${number}. ${content}`;
    case "checklist": return `${indent}- [ ] ${content}`;
    case "quote": return `${indent}> ${content}`;
  }
}

function renumberFollowing(lines: string[], startIndex: number, indent: string, nextNum: number) {
  let num = nextNum;
  for (let i = startIndex; i < lines.length; i++) {
    const match = /^([ \t]*)(\d+)\.(\s+.*)$/.exec(lines[i]);
    if (!match || match[1] !== indent) break;
    lines[i] = `${indent}${num}.${match[3]}`;
    num++;
  }
}

export function continueMarkdownOnEnter(text: string, start: number, end: number): EditResult | null {
  const normalized = start === end
    ? text
    : text.slice(0, start) + text.slice(end);
  const caret = start;
  const lineStart = normalized.lastIndexOf("\n", Math.max(0, caret - 1)) + 1;
  if (isInsideCodeFence(normalized, lineStart)) return null;

  const nextNl = normalized.indexOf("\n", caret);
  const lineEnd = nextNl === -1 ? normalized.length : nextNl;
  const line = normalized.slice(lineStart, lineEnd);
  const parsed = parseLinePrefix(line);
  if (!parsed.kind || parsed.kind === "h1" || parsed.kind === "h2" || parsed.kind === "h3") {
    return null;
  }

  // Only handle Enter if caret is at or after the prefix (not before `- `).
  if (caret < lineStart + parsed.prefixLen) return null;

  const beforeCaretInLine = normalized.slice(lineStart, caret);
  const afterCaretInLine = normalized.slice(caret, lineEnd);

  // Empty item -> outdent if indented list item, or exit list cleanly.
  if (parsed.content.trim().length === 0 && afterCaretInLine.trim().length === 0) {
    if (parsed.indent.length >= 2 && (parsed.kind === "bullet" || parsed.kind === "numbered" || parsed.kind === "checklist")) {
      const outdented = parsed.indent.slice(0, -2);
      const marker = parsed.kind === "checklist"
        ? "- [ ] "
        : parsed.kind === "numbered"
          ? `${parsed.num ?? 1}. `
          : "- ";
      const replacement = outdented + marker;
      const value = normalized.slice(0, lineStart) + replacement + normalized.slice(lineEnd);
      const pos = lineStart + replacement.length;
      return { value, start: pos, end: pos };
    }
    const value = normalized.slice(0, lineStart) + normalized.slice(lineEnd);
    return { value, start: lineStart, end: lineStart };
  }

  let nextPrefix = "";
  if (parsed.kind === "checklist") {
    nextPrefix = `${parsed.indent}- [ ] `;
  } else if (parsed.kind === "bullet") {
    const bulletMarker = /^([ \t]*)([-*+])/.exec(line)?.[2] ?? "-";
    nextPrefix = `${parsed.indent}${bulletMarker} `;
  } else if (parsed.kind === "numbered") {
    nextPrefix = `${parsed.indent}${(parsed.num ?? 1) + 1}. `;
  } else if (parsed.kind === "quote") {
    nextPrefix = `${parsed.indent}> `;
  }

  const trimmedBefore = beforeCaretInLine.replace(/[ \t]+$/, "");
  const trimmedAfter = afterCaretInLine.replace(/^[ \t]+/, "");
  let nextValue =
    normalized.slice(0, lineStart)
    + trimmedBefore
    + "\n"
    + nextPrefix
    + trimmedAfter
    + normalized.slice(lineEnd);
  const newCaret = lineStart + trimmedBefore.length + 1 + nextPrefix.length;

  if (parsed.kind === "numbered") {
    const lines = nextValue.split("\n");
    const insertedLineIdx = nextValue.slice(0, newCaret).split("\n").length - 1;
    renumberFollowing(lines, insertedLineIdx + 1, parsed.indent, (parsed.num ?? 1) + 2);
    nextValue = lines.join("\n");
  }

  return { value: nextValue, start: newCaret, end: newCaret };
}

export function indentMarkdownLines(text: string, start: number, end: number, outdent: boolean): EditResult | null {
  const { blockStart, blockEnd } = lineBounds(text, start, end);
  const selectedBlock = text.slice(blockStart, blockEnd);
  const lines = selectedBlock.split("\n");
  const isMultiLine = lines.length > 1;
  const anyListOrQuote = lines.some((line) => {
    const kind = parseLinePrefix(line).kind;
    return kind === "bullet" || kind === "numbered" || kind === "checklist" || kind === "quote";
  });
  if (!isMultiLine && !anyListOrQuote) return null;

  let firstLineDelta = 0;
  let totalDelta = 0;
  const nextLines = lines.map((line, index) => {
    let nextLine = line;
    if (outdent) {
      if (line.startsWith("  ")) nextLine = line.slice(2);
      else if (line.startsWith("\t") || line.startsWith(" ")) nextLine = line.slice(1);
    } else {
      nextLine = "  " + line;
    }
    const delta = nextLine.length - line.length;
    if (index === 0) firstLineDelta = delta;
    totalDelta += delta;
    return nextLine;
  });

  const value = text.slice(0, blockStart) + nextLines.join("\n") + text.slice(blockEnd);
  if (start === end) {
    const pos = Math.max(blockStart, start + firstLineDelta);
    return { value, start: pos, end: pos };
  }
  return {
    value,
    start: Math.max(blockStart, start + firstLineDelta),
    end: Math.max(blockStart, end + totalDelta),
  };
}

export function backspaceMarkdownPrefix(text: string, start: number, end: number): EditResult | null {
  if (start !== end) return null;
  const lineStart = text.lastIndexOf("\n", Math.max(0, start - 1)) + 1;
  if (start === lineStart || isInsideCodeFence(text, lineStart)) return null;
  const beforeCaret = text.slice(lineStart, start);
  const match = /^([ \t]*)(?:[-*+]\s+\[[ xX]\]\s+|[-*+]\s+|\d+\.\s+|>\s+|#{1,3}\s+)$/.exec(beforeCaret);
  if (!match) return null;

  const indent = match[1];
  if (indent.length >= 2) {
    const nextLinePrefix = beforeCaret.slice(2);
    const value = text.slice(0, lineStart) + nextLinePrefix + text.slice(start);
    const pos = lineStart + nextLinePrefix.length;
    return { value, start: pos, end: pos };
  }

  const value = text.slice(0, lineStart) + indent + text.slice(start);
  const pos = lineStart + indent.length;
  return { value, start: pos, end: pos };
}

export function toggleLinePrefix(text: string, start: number, end: number, kind: LinePrefixKind): EditResult {
  const { blockStart, blockEnd } = lineBounds(text, start, end);
  const block = text.slice(blockStart, blockEnd);
  const lines = block.split("\n");
  const parsed = lines.map(parseLinePrefix);
  const targetLines = parsed.filter((item) => item.content.trim().length > 0 || parsed.length === 1);
  const allMatch = targetLines.length > 0 && targetLines.every((item) => item.kind === kind);

  let numberCounter = 1;
  const nextLines = parsed.map((item, idx) => {
    if (lines.length > 1 && item.kind === null && item.content.trim().length === 0) {
      return lines[idx];
    }
    if (allMatch) {
      return `${item.indent}${item.content}`;
    }
    const formatted = formatLine(item.indent, kind, item.content, numberCounter);
    if (kind === "numbered") numberCounter += 1;
    return formatted;
  });

  const replacement = nextLines.join("\n");
  const value = text.slice(0, blockStart) + replacement + text.slice(blockEnd);
  if (start === end) {
    if (lines.length === 1) {
      const oldParsed = parsed[0];
      const newParsed = parseLinePrefix(nextLines[0]);
      const offsetInContent = Math.max(0, start - blockStart - oldParsed.prefixLen);
      const pos = blockStart + newParsed.prefixLen + offsetInContent;
      return { value, start: pos, end: pos };
    }
    const pos = blockStart + replacement.length;
    return { value, start: pos, end: pos };
  }
  return { value, start: blockStart, end: blockStart + replacement.length };
}

function hasExactSurroundingMarker(text: string, start: number, end: number, marker: InlineMarker): boolean {
  const len = marker.length;
  if (start < len || end + len > text.length) return false;
  if (text.slice(start - len, start) !== marker || text.slice(end, end + len) !== marker) return false;
  if (marker === "*") {
    const leftDouble = start >= 2 && text.slice(start - 2, start) === "**";
    const rightDouble = end + 2 <= text.length && text.slice(end, end + 2) === "**";
    if (leftDouble && rightDouble) return false;
  }
  return true;
}

export function toggleInlineWrap(text: string, start: number, end: number, marker: InlineMarker): EditResult {
  const safeStart = Math.max(0, Math.min(start, text.length));
  const safeEnd = Math.max(safeStart, Math.min(end, text.length));
  const selected = text.slice(safeStart, safeEnd);
  const len = marker.length;

  // Case 1: selection itself includes outer markers
  if (selected.length >= len * 2 && selected.startsWith(marker) && selected.endsWith(marker)) {
    const isItalicOverBold = marker === "*" && selected.startsWith("**") && selected.endsWith("**") && !selected.startsWith("***");
    if (!isItalicOverBold) {
      const inner = selected.slice(len, -len);
      const value = text.slice(0, safeStart) + inner + text.slice(safeEnd);
      return { value, start: safeStart, end: safeStart + inner.length };
    }
  }

  // Case 2: selection or collapsed caret sits directly inside surrounding markers
  if (hasExactSurroundingMarker(text, safeStart, safeEnd, marker)) {
    const value = text.slice(0, safeStart - len) + selected + text.slice(safeEnd + len);
    const nextStart = safeStart - len;
    return { value, start: nextStart, end: nextStart + selected.length };
  }

  // Wrap selection (or place caret inside empty marker pair)
  const value = text.slice(0, safeStart) + marker + selected + marker + text.slice(safeEnd);
  return {
    value,
    start: safeStart + len,
    end: safeEnd + len,
  };
}

function hasInlineEnclosing(line: string, offset: number, marker: InlineMarker): boolean {
  const before = line.slice(0, offset);
  const after = line.slice(offset);
  if (marker === "**" || marker === "~~" || marker === "`") {
    const esc = marker.replace(/[.*+?^${}()|[\]\\]/g, "\\$&");
    const openBefore = before.match(new RegExp(esc, "g"))?.length ?? 0;
    const closeAfter = after.match(new RegExp(esc, "g"))?.length ?? 0;
    return openBefore % 2 === 1 && closeAfter >= 1;
  }
  // Single * excluding ** pairs
  const stripBold = (s: string) => s.replace(/\*\*/g, "");
  const openBefore = (stripBold(before).match(/\*/g) ?? []).length;
  const closeAfter = (stripBold(after).match(/\*/g) ?? []).length;
  return openBefore % 2 === 1 && closeAfter >= 1;
}

export function detectActiveFormats(text: string, start: number, end: number): ActiveFormats {
  const lineStart = text.lastIndexOf("\n", Math.max(0, start - 1)) + 1;
  const nextNl = text.indexOf("\n", start);
  const lineEnd = nextNl === -1 ? text.length : nextNl;
  const line = text.slice(lineStart, lineEnd);
  const kind = parseLinePrefix(line).kind;
  const offsetInLine = Math.max(0, start - lineStart);
  const selected = text.slice(start, end);

  const checkInline = (marker: InlineMarker) =>
    hasExactSurroundingMarker(text, start, end, marker)
    || (selected.length >= marker.length * 2 && selected.startsWith(marker) && selected.endsWith(marker))
    || hasInlineEnclosing(line, offsetInLine, marker);

  return {
    h1: kind === "h1",
    h2: kind === "h2",
    h3: kind === "h3",
    bullet: kind === "bullet",
    numbered: kind === "numbered",
    checklist: kind === "checklist",
    quote: kind === "quote",
    bold: checkInline("**"),
    italic: checkInline("*"),
    strikethrough: checkInline("~~"),
    code: checkInline("`"),
  };
}
