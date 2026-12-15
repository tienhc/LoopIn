import { expect, it } from "vitest";
import { formatTimestamp, timestampMs, timestampPattern } from "../../lib/timestamps";

it.each([[0, "[00:00]"], [258000, "[04:18]"], [3661000, "[01:01:01]"]] as const)(
  "formats and parses %d milliseconds", (ms, token) => {
    for (const locale of ["vi", "en", "ja"] as const) expect(formatTimestamp(ms, locale)).toBe(token);
    expect(timestampMs(token)).toBe(ms);
  },
);

it("extracts timestamp tokens from mixed-language Markdown", () => {
  const markdown = "## Biên bản [00:00]\n- [x] Reviewed [link](url) [04:18]\n- 議事録 [01:01:01] [01:60]";
  const matches = [...markdown.matchAll(timestampPattern())];
  expect(matches.map(([token]) => token)).toEqual(["[00:00]", "[04:18]", "[01:01:01]"]);
  expect(matches.map(([token]) => timestampMs(token))).toEqual([0, 258000, 3661000]);
  expect(timestampMs("[x]")).toBeNull();
  expect(timestampMs("[link](url)")).toBeNull();
  expect(timestampMs("[01:60]")).toBeNull();
});
