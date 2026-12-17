import { expect, it } from "vitest";
import {
  backspaceMarkdownPrefix,
  continueMarkdownOnEnter,
  detectActiveFormats,
  indentMarkdownLines,
  toggleInlineWrap,
  toggleLinePrefix,
} from "../markdownCommands";
import { parseMarkdownBlocks, serializeMarkdownBlocks } from "../markdownBlocks";

it("continues bullet, checklist (unchecked), numbered, and quote items on Enter and exits on empty item", () => {
  // Bullet continuation
  expect(continueMarkdownOnEnter("- Đầu mục 1", 11, 11)).toEqual({
    value: "- Đầu mục 1\n- ",
    start: 14,
    end: 14,
  });

  // Checked checklist continues as unchecked
  expect(continueMarkdownOnEnter("- [x] Đã xong", 13, 13)).toEqual({
    value: "- [x] Đã xong\n- [ ] ",
    start: 20,
    end: 20,
  });

  // Numbered list increments and renumbers following lines
  expect(continueMarkdownOnEnter("1. Bước một\n2. Bước ba", 11, 11)).toEqual({
    value: "1. Bước một\n2. \n3. Bước ba",
    start: 15,
    end: 15,
  });

  // Quote continuation
  expect(continueMarkdownOnEnter("> Ghi chú", 9, 9)).toEqual({
    value: "> Ghi chú\n> ",
    start: 12,
    end: 12,
  });

  // Empty item exits list cleanly
  expect(continueMarkdownOnEnter("- Việc 1\n- [ ] ", 15, 15)).toEqual({
    value: "- Việc 1\n",
    start: 9,
    end: 9,
  });

  // Indented empty item outdents first
  expect(continueMarkdownOnEnter("- Cha\n  - [ ] ", 14, 14)).toEqual({
    value: "- Cha\n- [ ] ",
    start: 12,
    end: 12,
  });
});

it("handles Tab indent/outdent and single-key Backspace prefix deletion", () => {
  const indented = indentMarkdownLines("- Việc A", 4, 4, false);
  expect(indented).toEqual({ value: "  - Việc A", start: 6, end: 6 });

  const outdented = indentMarkdownLines(indented!.value, indented!.start, indented!.end, true);
  expect(outdented).toEqual({ value: "- Việc A", start: 4, end: 4 });

  expect(backspaceMarkdownPrefix("- [ ] ", 6, 6)).toEqual({ value: "", start: 0, end: 0 });
  expect(backspaceMarkdownPrefix("  - ", 4, 4)).toEqual({ value: "- ", start: 2, end: 2 });
});

it("smartly converts between headings/lists without stacking and toggles active inline markers", () => {
  // Heading H1 -> H2 -> off (paragraph)
  const h1 = toggleLinePrefix("Tiêu đề", 7, 7, "h1");
  expect(h1).toEqual({ value: "# Tiêu đề", start: 9, end: 9 });
  const h2 = toggleLinePrefix(h1.value, h1.start, h1.end, "h2");
  expect(h2).toEqual({ value: "## Tiêu đề", start: 10, end: 10 });
  const off = toggleLinePrefix(h2.value, h2.start, h2.end, "h2");
  expect(off).toEqual({ value: "Tiêu đề", start: 7, end: 7 });

  // Bullet -> Checklist conversion (must never stack)
  const bul = toggleLinePrefix("- Mục 1", 7, 7, "checklist");
  expect(bul).toEqual({ value: "- [ ] Mục 1", start: 11, end: 11 });

  // Bold wrap & unwrap
  const bold = toggleInlineWrap("Quan trọng", 0, 10, "**");
  expect(bold).toEqual({ value: "**Quan trọng**", start: 2, end: 12 });
  expect(detectActiveFormats(bold.value, bold.start, bold.end).bold).toBe(true);
  const unbold = toggleInlineWrap(bold.value, bold.start, bold.end, "**");
  expect(unbold).toEqual({ value: "Quan trọng", start: 0, end: 10 });
});

it("round-trips rich GFM Markdown through visual blocks cleanly", () => {
  const sample = [
    "# Biên bản cuộc họp",
    "",
    "Đoạn mở đầu với **chữ đậm**.",
    "",
    "- [ ] Việc 1",
    "  - [x] Việc con 1.1",
    "1. Bước một",
    "2. Bước hai",
    "",
    "> Trích dẫn quan trọng",
    "",
    "```ts",
    "const x = 1;",
    "```",
    "",
    "---",
    "",
    "![Ảnh minh họa](loopin-image:00000000-0000-4000-8000-000000000001.png)",
    "",
    "| Cột A | Cột B |",
    "| --- | --- |",
    "| 1 | 2 |",
  ].join("\n");

  const blocks = parseMarkdownBlocks(sample);
  expect(blocks.map((b) => b.type)).toEqual([
    "h1",
    "paragraph",
    "checklist",
    "checklist",
    "numbered",
    "numbered",
    "quote",
    "code",
    "divider",
    "image",
    "table",
  ]);
  expect(serializeMarkdownBlocks(blocks)).toBe(sample);
});
