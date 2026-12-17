export type NoteBlock =
  | { id: string; type: "paragraph" | "h1" | "h2" | "h3" | "quote"; text: string }
  | { id: string; type: "bullet" | "numbered"; text: string; indent: number }
  | { id: string; type: "checklist"; text: string; checked: boolean; indent: number }
  | { id: string; type: "code"; text: string; language: string }
  | { id: string; type: "divider" }
  | { id: string; type: "image"; alt: string; url: string }
  | { id: string; type: "table"; headers: string[]; rows: string[][] };

export type TextBlockType = "paragraph" | "h1" | "h2" | "h3" | "bullet" | "numbered" | "checklist" | "quote";
type DistributeOmit<T, K extends PropertyKey> = T extends unknown ? Omit<T, K> : never;
type RawNoteBlock = DistributeOmit<NoteBlock, "id">;

export function makeBlockId(): string {
  return typeof crypto !== "undefined" && typeof crypto.randomUUID === "function"
    ? crypto.randomUUID()
    : `blk-${Math.random().toString(36).slice(2, 11)}`;
}

export function isListBlock(block: NoteBlock): block is Extract<NoteBlock, { type: "bullet" | "numbered" | "checklist" }> {
  return block.type === "bullet" || block.type === "numbered" || block.type === "checklist";
}

export function isTextBlock(block: NoteBlock): block is Extract<NoteBlock, { text: string }> {
  return block.type !== "divider" && block.type !== "image" && block.type !== "table";
}

function indentLevel(whitespace: string): number {
  const expanded = whitespace.replace(/\t/g, "  ");
  return Math.min(4, Math.floor(expanded.length / 2));
}

function splitTableRow(line: string): string[] {
  const trimmed = line.trim().replace(/^\|/, "").replace(/\|$/, "");
  return trimmed.split("|").map((cell) => cell.trim());
}

function isTableSeparator(line: string): boolean {
  const trimmed = line.trim();
  if (!trimmed.includes("-")) return false;
  const cells = splitTableRow(trimmed);
  return cells.length > 0 && cells.every((cell) => /^:?-{3,}:?$/.test(cell));
}

function normalizeRow(cells: string[], colCount: number): string[] {
  const next = cells.slice(0, colCount);
  while (next.length < colCount) next.push("");
  return next;
}

export function parseMarkdownBlocks(markdown: string, previous?: NoteBlock[]): NoteBlock[] {
  const normalized = markdown.replace(/\r\n/g, "\n");
  if (normalized === "") {
    return [{ id: previous?.[0]?.id ?? makeBlockId(), type: "paragraph", text: "" }];
  }

  const lines = normalized.split("\n");
  const raw: RawNoteBlock[] = [];
  let i = 0;

  while (i < lines.length) {
    const line = lines[i];

    // 1. Blank lines separate blocks cleanly (collapse consecutive blank lines between blocks).
    if (line.trim() === "") {
      i++;
      continue;
    }

    // 2. Fenced code block
    const fence = /^\s*```([^\s`]*)\s*$/.exec(line);
    if (fence) {
      const language = fence[1] ?? "";
      const codeLines: string[] = [];
      i++;
      while (i < lines.length && !/^\s*```\s*$/.test(lines[i])) {
        codeLines.push(lines[i]);
        i++;
      }
      if (i < lines.length) i++;
      raw.push({ type: "code", language, text: codeLines.join("\n") });
      continue;
    }

    // 3. Divider
    if (/^\s*(?:-\s*-\s*-+|\*\s*\*\s*\*+|_\s*_\s*_+)\s*$/.test(line)) {
      raw.push({ type: "divider" });
      i++;
      continue;
    }

    // 4. Headings
    const heading = /^\s*(#{1,3})(?:\s+(.*))?$/.exec(line);
    if (heading) {
      const level = heading[1].length;
      raw.push({
        type: level === 1 ? "h1" : level === 2 ? "h2" : "h3",
        text: heading[2] ?? "",
      });
      i++;
      continue;
    }

    // 5. Standalone image
    const image = /^\s*!\[([^\]]*)\]\(([^)\s]+)\)\s*$/.exec(line);
    if (image) {
      raw.push({ type: "image", alt: image[1], url: image[2] });
      i++;
      continue;
    }

    // 6. GFM Table
    if (line.trim().startsWith("|") && i + 1 < lines.length && isTableSeparator(lines[i + 1])) {
      const headers = splitTableRow(line);
      const colCount = Math.max(1, headers.length);
      const rows: string[][] = [];
      i += 2;
      while (i < lines.length && lines[i].trim().startsWith("|")) {
        rows.push(normalizeRow(splitTableRow(lines[i]), colCount));
        i++;
      }
      raw.push({
        type: "table",
        headers: normalizeRow(headers, colCount),
        rows: rows.length > 0 ? rows : [new Array(colCount).fill("")],
      });
      continue;
    }

    // 7. Checklist
    const checklist = /^([ \t]*)[-*+]\s+\[( |x|X)\](?:\s+(.*))?$/.exec(line);
    if (checklist) {
      raw.push({
        type: "checklist",
        indent: indentLevel(checklist[1]),
        checked: checklist[2].toLowerCase() === "x",
        text: checklist[3] ?? "",
      });
      i++;
      continue;
    }

    // 8. Bullet
    const bullet = /^([ \t]*)[-*+](?:\s+(.*))?$/.exec(line);
    if (bullet) {
      raw.push({
        type: "bullet",
        indent: indentLevel(bullet[1]),
        text: bullet[2] ?? "",
      });
      i++;
      continue;
    }

    // 9. Numbered
    const numbered = /^([ \t]*)\d+\.(?:\s+(.*))?$/.exec(line);
    if (numbered) {
      raw.push({
        type: "numbered",
        indent: indentLevel(numbered[1]),
        text: numbered[2] ?? "",
      });
      i++;
      continue;
    }

    // 10. Quote (group consecutive quote lines)
    const quote = /^\s*>(?:\s?(.*))?$/.exec(line);
    if (quote) {
      const quoteLines = [quote[1] ?? ""];
      i++;
      while (i < lines.length) {
        const nextQuote = /^\s*>(?:\s?(.*))?$/.exec(lines[i]);
        if (!nextQuote) break;
        quoteLines.push(nextQuote[1] ?? "");
        i++;
      }
      raw.push({ type: "quote", text: quoteLines.join("\n") });
      continue;
    }

    // 11. Paragraph (each single non-empty line, or keep soft breaks if non-structural lines run together)
    raw.push({ type: "paragraph", text: line });
    i++;
  }

  if (raw.length === 0) {
    return [{ id: previous?.[0]?.id ?? makeBlockId(), type: "paragraph", text: "" }];
  }

  return raw.map((item, idx) => ({
    ...item,
    id: previous?.[idx]?.id ?? makeBlockId(),
  } as NoteBlock));
}

export function computeNumberedLabels(blocks: NoteBlock[]): Map<string, number> {
  const labels = new Map<string, number>();
  const counters = new Map<number, number>();
  for (const block of blocks) {
    if (block.type === "numbered") {
      for (const level of [...counters.keys()]) {
        if (level > block.indent) counters.delete(level);
      }
      const next = (counters.get(block.indent) ?? 0) + 1;
      counters.set(block.indent, next);
      labels.set(block.id, next);
    } else if (isListBlock(block)) {
      for (const level of [...counters.keys()]) {
        if (level >= block.indent) counters.delete(level);
      }
    } else {
      counters.clear();
    }
  }
  return labels;
}

function serializeBlock(block: NoteBlock, numberLabel?: number): string {
  switch (block.type) {
    case "paragraph":
      return block.text;
    case "h1":
      return `# ${block.text}`;
    case "h2":
      return `## ${block.text}`;
    case "h3":
      return `### ${block.text}`;
    case "bullet":
      return `${"  ".repeat(block.indent)}- ${block.text}`;
    case "numbered":
      return `${"  ".repeat(block.indent)}${numberLabel ?? 1}. ${block.text}`;
    case "checklist":
      return `${"  ".repeat(block.indent)}- [${block.checked ? "x" : " "}] ${block.text}`;
    case "quote":
      return block.text.split("\n").map((line) => `> ${line}`).join("\n");
    case "code":
      return `\`\`\`${block.language}\n${block.text}\n\`\`\``;
    case "divider":
      return "---";
    case "image":
      return `![${block.alt}](${block.url})`;
    case "table": {
      const cleanCell = (cell: string) => cell.replace(/\|/g, "\\|").replace(/\n/g, " ");
      const header = `| ${block.headers.map(cleanCell).join(" | ")} |`;
      const sep = `| ${block.headers.map(() => "---").join(" | ")} |`;
      const body = block.rows.map((row) => `| ${normalizeRow(row, block.headers.length).map(cleanCell).join(" | ")} |`);
      return [header, sep, ...body].join("\n");
    }
  }
}

export function serializeMarkdownBlocks(blocks: NoteBlock[]): string {
  if (blocks.length === 0) return "";
  if (blocks.length === 1 && blocks[0].type === "paragraph" && blocks[0].text === "") return "";
  const numbers = computeNumberedLabels(blocks);
  let output = "";
  for (let i = 0; i < blocks.length; i++) {
    const curr = blocks[i];
    const line = serializeBlock(curr, numbers.get(curr.id));
    if (i === 0) {
      output = line;
      continue;
    }
    const prev = blocks[i - 1];
    const sameListFlow = isListBlock(prev) && isListBlock(curr);
    output += (sameListFlow ? "\n" : "\n\n") + line;
  }
  return output;
}

export function detectInlinePrefixShortcut(text: string): {
  type: TextBlockType | "divider";
  rest: string;
} | null {
  if (text === "--- ") return { type: "divider", rest: "" };
  const h = /^(#{1,3}) (.*)$/.exec(text);
  if (h) {
    const level = h[1].length;
    return { type: level === 1 ? "h1" : level === 2 ? "h2" : "h3", rest: h[2] };
  }
  const chk = /^\[([ xX]?)\] (.*)$/.exec(text);
  if (chk) return { type: "checklist", rest: chk[2] };
  const bul = /^[-*+] (.*)$/.exec(text);
  if (bul) return { type: "bullet", rest: bul[1] };
  const num = /^1\. (.*)$/.exec(text);
  if (num) return { type: "numbered", rest: num[1] };
  const qt = /^> (.*)$/.exec(text);
  if (qt) return { type: "quote", rest: qt[1] };
  return null;
}
