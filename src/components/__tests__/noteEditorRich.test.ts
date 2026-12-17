// @vitest-environment jsdom
import { act, createElement } from "react";
import { createRoot, type Root } from "react-dom/client";
import { afterEach, beforeEach, expect, it, vi } from "vitest";
import { dictionaries, detectUiLanguage } from "../../i18n";
import { tauriApi } from "../../services/tauriApi";
import { useStorageStore } from "../../store/useStorageStore";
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
  useStorageStore.setState({ info: null });
  vi.restoreAllMocks();
  vi.unstubAllGlobals();
});

it("inserts rich Markdown blocks from toolbar buttons", async () => {
  vi.spyOn(tauriApi, "update_meeting").mockResolvedValue(meeting);
  await act(async () => root.render(createElement(NoteEditor, { meeting })));
  const textarea = container.querySelector("textarea")!;

  const clickTool = async (label: string) => {
    const button = container.querySelector<HTMLButtonElement>(`button[aria-label="${label}"]`);
    expect(button).toBeDefined();
    await act(async () => button!.click());
  };

  await clickTool(labels.heading1);
  expect(textarea.value).toBe("# ");

  await clickTool(labels.strikethrough);
  expect(textarea.value).toBe("# ~~~~");
});

it("saves pasted image bytes and renders local loopin-image previews while keeping external images inert", async () => {
  useStorageStore.setState({
    info: { dataDir: "C:/LoopIn", recordingsDir: "C:/LoopIn/recordings", imagesDir: "C:/LoopIn/images" },
  });
  vi.spyOn(tauriApi, "update_meeting").mockResolvedValue(meeting);
  const saveNoteImage = vi.spyOn(tauriApi, "saveNoteImage").mockResolvedValue({
    fileName: "11111111-1111-4111-8111-111111111111.png",
    markdownUrl: "loopin-image:11111111-1111-4111-8111-111111111111.png",
  });

  await act(async () => root.render(createElement(NoteEditor, {
    meeting: { ...meeting, notesMarkdown: "![ext](https://example.invalid/x.png)" },
  })));

  // External image must stay inert
  expect(container.querySelector(".markdown-preview img")).toBeNull();

  const textarea = container.querySelector("textarea")!;
  const bytes = new Uint8Array([0x89, 0x50, 0x4e, 0x47]).buffer;
  const fakeFile = { name: "clip.png", type: "image/png", arrayBuffer: async () => bytes };
  const pasteEvent = new Event("paste", { bubbles: true, cancelable: true }) as unknown as ClipboardEvent;
  Object.defineProperty(pasteEvent, "clipboardData", {
    value: {
      items: [{ kind: "file", type: "image/png", getAsFile: () => fakeFile }],
      files: [fakeFile],
    },
  });

  await act(async () => {
    textarea.dispatchEvent(pasteEvent);
  });

  expect(saveNoteImage).toHaveBeenCalledOnce();
  expect(textarea.value).toContain("![clip](loopin-image:11111111-1111-4111-8111-111111111111.png)");
  const rendered = container.querySelector<HTMLImageElement>(".markdown-preview img.note-image");
  expect(rendered).not.toBeNull();
});

it("guards the Notion slash command menu during IME composition", async () => {
  vi.spyOn(tauriApi, "update_meeting").mockResolvedValue(meeting);
  await act(async () => root.render(createElement(NoteEditor, { meeting })));
  const textarea = container.querySelector("textarea")!;
  const setVal = (value: string) => {
    Object.getOwnPropertyDescriptor(HTMLTextAreaElement.prototype, "value")!.set!.call(textarea, value);
    textarea.selectionStart = value.length;
    textarea.selectionEnd = value.length;
    textarea.dispatchEvent(new Event("input", { bubbles: true }));
  };

  await act(async () => {
    textarea.dispatchEvent(new CompositionEvent("compositionstart", { bubbles: true }));
    setVal("/");
  });
  expect(container.querySelector(".slash-menu")).toBeNull();

  await act(async () => {
    textarea.dispatchEvent(new CompositionEvent("compositionend", { bubbles: true }));
    setVal("/");
  });
  expect(container.querySelector(".slash-menu")).not.toBeNull();
});
