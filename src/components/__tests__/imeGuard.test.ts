// @vitest-environment jsdom
import { act, createElement } from "react";
import { createRoot, type Root } from "react-dom/client";
import { afterEach, beforeEach, expect, it, vi } from "vitest";
import { tauriApi } from "../../services/tauriApi";
import { usePlaybackStore } from "../../store/usePlaybackStore";
import { NoteEditor } from "../NoteEditor";
import { meeting } from "./meetingFixture";

let container: HTMLDivElement;
let root: Root;

beforeEach(() => {
  vi.stubGlobal("IS_REACT_ACT_ENVIRONMENT", true);
  container = document.createElement("div");
  document.body.append(container);
  root = createRoot(container);
});

afterEach(async () => {
  await act(async () => root.unmount());
  container.remove();
  usePlaybackStore.setState(usePlaybackStore.getInitialState());
  vi.restoreAllMocks();
  vi.unstubAllGlobals();
});

function press(target: HTMLElement, init: KeyboardEventInit, keyCode = 0) {
  const event = new KeyboardEvent("keydown", { bubbles: true, cancelable: true, ...init });
  Object.defineProperty(event, "keyCode", { value: keyCode });
  target.dispatchEvent(event);
  return event.defaultPrevented;
}

it.each([
  { name: "Ctrl+T", key: "t", ctrlKey: true },
  { name: "Ctrl+B", key: "b", ctrlKey: true },
  { name: "tag Enter", key: "Enter", ctrlKey: false },
])("$name waits for IME composition to finish", async ({ key, ctrlKey }) => {
  const update = vi.spyOn(tauriApi, "update_meeting").mockResolvedValue(meeting);
  vi.spyOn(tauriApi, "list_meetings").mockResolvedValue({ items: [], nextCursor: null });
  const bookmark = vi.spyOn(tauriApi, "upsert_bookmark").mockImplementation(async (input) => ({ ...input, createdAt: 0 }));
  await act(async () => root.render(createElement(NoteEditor, { meeting })));
  const editor = container.querySelector("textarea")!;
  const tag = container.querySelector<HTMLInputElement>(".tag-input")!;
  const target = ctrlKey ? editor : tag;
  if (!ctrlKey) {
    await act(async () => {
      Object.getOwnPropertyDescriptor(HTMLInputElement.prototype, "value")!.set!.call(tag, "議事録");
      tag.dispatchEvent(new Event("input", { bubbles: true }));
    });
  }

  await act(async () => {
    expect(press(target, { key, ctrlKey, isComposing: true })).toBe(false);
    expect(press(target, { key, ctrlKey, isComposing: false }, 229)).toBe(false);
    target.dispatchEvent(new CompositionEvent("compositionstart", { bubbles: true }));
    expect(press(target, { key, ctrlKey, isComposing: false })).toBe(false);
    target.dispatchEvent(new CompositionEvent("compositionend", { bubbles: true }));
  });
  expect(editor.value).toBe("");
  expect(bookmark).not.toHaveBeenCalled();
  expect(update).not.toHaveBeenCalled();
  expect(container.querySelector(".tag")).toBeNull();

  await act(async () => expect(press(target, { key, ctrlKey, isComposing: false })).toBe(true));
  if (key === "t") expect(editor.value).toBe("[00:00] ");
  if (key === "b") {
    expect(bookmark).toHaveBeenCalledExactlyOnceWith({ id: expect.any(String), meetingId: meeting.card.id, timestampMs: 0, label: null });
  }
  if (key === "Enter") {
    expect(container.querySelector(".tag")?.textContent).toBe("議事録");
    expect(tag.value).toBe("");
  }
});

it("renders only note timestamps as seek buttons in multilingual Markdown", async () => {
  const notesMarkdown = "Biên bản [00:00] — reviewed [04:18] — 議事録 [01:01:01]\n\n- [x] Done [link](url) [02:03](url) `skip [05:30]`";
  await act(async () => root.render(createElement(NoteEditor, { meeting: { ...meeting, notesMarkdown } })));
  const links = [...container.querySelectorAll<HTMLButtonElement>(".markdown-preview button.timestamp")];
  expect(links.map((link) => link.textContent)).toEqual(["[00:00]", "[04:18]", "[01:01:01]"]);
  for (const [index, ms] of [0, 258000, 3661000].entries()) {
    await act(async () => links[index].click());
    expect(usePlaybackStore.getState().request).toEqual({ meetingId: meeting.card.id, ms });
  }
});

it("commits notes immediately after IME completion and coalesces edits during a write", async () => {
  let acknowledge!: (saved: typeof meeting) => void;
  const firstWrite = new Promise<typeof meeting>((resolve) => { acknowledge = resolve; });
  const update = vi.spyOn(tauriApi, "update_meeting").mockReturnValueOnce(firstWrite).mockResolvedValue(meeting);
  await act(async () => root.render(createElement(NoteEditor, { meeting })));
  const editor = container.querySelector("textarea")!;
  const type = (value: string) => {
    Object.getOwnPropertyDescriptor(HTMLTextAreaElement.prototype, "value")!.set!.call(editor, value);
    editor.dispatchEvent(new Event("input", { bubbles: true }));
  };
  const values = () => update.mock.calls.map(([{ change }]) => change.value);

  await act(async () => {
    editor.dispatchEvent(new CompositionEvent("compositionstart", { bubbles: true }));
    type("ぎじ");
  });
  expect(values()).toEqual([]);
  await act(async () => {
    type("議事録");
    editor.dispatchEvent(new CompositionEvent("compositionend", { bubbles: true }));
  });
  expect(values()).toEqual(["議事録"]);
  await act(async () => { type("議事録 mô"); type("議事録 một"); });
  expect(values()).toEqual(["議事録"]);
  await act(async () => { acknowledge(meeting); });
  expect(values()).toEqual(["議事録", "議事録 một"]);
});

it("keeps restored HTML, external links and images inert in the notes preview", async () => {
  const notesMarkdown = [
    "**Visible notes**",
    "<script>ignored()</script>",
    "<img src=x onerror='ignored()'>",
    "[external](https://example.invalid) ![image](https://example.invalid/image.png)",
  ].join("\n\n");
  await act(async () => root.render(createElement(NoteEditor, { meeting: { ...meeting, notesMarkdown } })));
  const preview = container.querySelector(".markdown-preview")!;
  expect(preview.querySelector("strong")?.textContent).toBe("Visible notes");
  expect(preview.querySelector("script, img, a, [onerror]")).toBeNull();
});
