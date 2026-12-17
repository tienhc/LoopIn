// @vitest-environment jsdom
import { act, createElement } from "react";
import { createRoot, type Root } from "react-dom/client";
import { afterEach, beforeEach, expect, it, vi } from "vitest";
import { dictionaries, detectUiLanguage } from "../../i18n";
import { tauriApi } from "../../services/tauriApi";
import { NoteEditor } from "../NoteEditor";
import { meeting } from "./meetingFixture";

const labels = dictionaries[detectUiLanguage()].noteEditor;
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
  vi.restoreAllMocks();
  vi.unstubAllGlobals();
});

function typeInTextarea(el: HTMLTextAreaElement, value: string) {
  Object.getOwnPropertyDescriptor(HTMLTextAreaElement.prototype, "value")!.set!.call(el, value);
  el.selectionStart = value.length;
  el.selectionEnd = value.length;
  el.dispatchEvent(new Event("input", { bubbles: true }));
}

it("creates next checklist item on Enter, exits on empty Enter, and persists checkbox toggles in visual mode", async () => {
  const updates: string[] = [];
  vi.spyOn(tauriApi, "update_meeting").mockImplementation(async ({ change }) => {
    if (change.field === "notes_markdown") updates.push(change.value);
    return meeting;
  });

  await act(async () => root.render(createElement(NoteEditor, {
    meeting: { ...meeting, notesMarkdown: "- [ ] Việc đầu tiên" },
    defaultMode: "visual",
  })));

  const firstTextarea = container.querySelector<HTMLTextAreaElement>(".visual-editor textarea")!;
  expect(firstTextarea.value).toBe("Việc đầu tiên");

  await act(async () => {
    firstTextarea.focus();
    firstTextarea.selectionStart = firstTextarea.value.length;
    firstTextarea.selectionEnd = firstTextarea.value.length;
    firstTextarea.dispatchEvent(new KeyboardEvent("keydown", { key: "Enter", bubbles: true, cancelable: true }));
  });

  const textareasAfterEnter = container.querySelectorAll<HTMLTextAreaElement>(".visual-editor textarea");
  expect(textareasAfterEnter).toHaveLength(2);
  expect(container.querySelectorAll(".visual-checkbox")).toHaveLength(2);

  // Toggle first checkbox
  const firstCheckbox = container.querySelector<HTMLInputElement>(".visual-checkbox")!;
  await act(async () => firstCheckbox.click());
  expect(updates.at(-1)).toBe("- [x] Việc đầu tiên\n- [ ] ");

  // Empty second checklist item -> Enter exits back to paragraph
  const secondTextarea = container.querySelectorAll<HTMLTextAreaElement>(".visual-editor textarea")[1];
  await act(async () => {
    secondTextarea.focus();
    secondTextarea.dispatchEvent(new KeyboardEvent("keydown", { key: "Enter", bubbles: true, cancelable: true }));
  });
  expect(container.querySelectorAll(".visual-checkbox")).toHaveLength(1);
});

it("converts blocks cleanly from toolbar and guards IME composition in visual mode", async () => {
  const updates: string[] = [];
  vi.spyOn(tauriApi, "update_meeting").mockImplementation(async ({ change }) => {
    if (change.field === "notes_markdown") updates.push(change.value);
    return meeting;
  });

  await act(async () => root.render(createElement(NoteEditor, { meeting, defaultMode: "visual" })));

  let textarea = container.querySelector<HTMLTextAreaElement>(".visual-editor textarea")!;
  await act(async () => {
    textarea.focus();
    typeInTextarea(textarea, "Tiêu đề cuộc họp");
  });

  const h1Button = container.querySelector<HTMLButtonElement>(`button[aria-label="${labels.heading1}"]`)!;
  await act(async () => h1Button.click());
  expect(updates.at(-1)).toBe("# Tiêu đề cuộc họp");
  expect(h1Button.getAttribute("aria-pressed")).toBe("true");

  // Pressing Enter while composing IME must NOT split the block
  textarea = container.querySelector<HTMLTextAreaElement>(".visual-editor textarea")!;
  await act(async () => {
    textarea.dispatchEvent(new CompositionEvent("compositionstart", { bubbles: true }));
    textarea.dispatchEvent(new KeyboardEvent("keydown", { key: "Enter", bubbles: true, cancelable: true }));
    const key229 = new KeyboardEvent("keydown", { key: "Enter", bubbles: true, cancelable: true });
    Object.defineProperty(key229, "keyCode", { value: 229 });
    textarea.dispatchEvent(key229);
    textarea.dispatchEvent(new CompositionEvent("compositionend", { bubbles: true }));
  });
  expect(container.querySelectorAll(".visual-editor textarea")).toHaveLength(1);
});
