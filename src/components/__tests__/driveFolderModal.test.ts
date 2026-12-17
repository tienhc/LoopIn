// @vitest-environment jsdom
import { act, createElement } from "react";
import { createRoot, type Root } from "react-dom/client";
import { afterEach, beforeEach, expect, it, vi } from "vitest";
import { dictionaries, detectUiLanguage } from "../../i18n";
import { tauriApi } from "../../services/tauriApi";
import { DriveFolderModal } from "../DriveFolderModal";

const copy = dictionaries[detectUiLanguage()].driveSync;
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

it("browses Drive folders, navigates breadcrumbs, and syncs to selected folder", async () => {
  const listFolders = vi.spyOn(tauriApi, "driveListFolders")
    .mockResolvedValueOnce({
      parent: { id: "root", name: "root" },
      folders: [{ id: "fld-work", name: "Work" }],
    })
    .mockResolvedValueOnce({
      parent: { id: "fld-work", name: "Work" },
      folders: [{ id: "fld-2026", name: "2026" }],
    });
  const onSelectFolder = vi.fn().mockResolvedValue(undefined);
  const onClose = vi.fn();

  await act(async () => root.render(createElement(DriveFolderModal, {
    mode: "sync",
    meetingId: "00000000-0000-4000-8000-000000000001",
    onClose,
    onSelectFolder,
  })));

  expect(listFolders).toHaveBeenCalledWith({ parentId: null });
  const workBtn = [...container.querySelectorAll<HTMLButtonElement>("button.folder-row")].find((b) => b.textContent?.includes("Work"));
  expect(workBtn).toBeDefined();

  await act(async () => workBtn!.click());
  expect(listFolders).toHaveBeenCalledWith({ parentId: "fld-work" });
  expect(container.textContent).toContain("2026");

  const syncBtn = [...container.querySelectorAll("button")].find((b) => b.textContent === copy.syncHere);
  expect(syncBtn).toBeDefined();
  await act(async () => syncBtn!.click());

  expect(onSelectFolder).toHaveBeenCalledExactlyOnceWith(
    { id: "fld-work", name: "Work" },
    true,
    true,
  );
});

it("guards IME composition when creating a new Drive folder", async () => {
  vi.spyOn(tauriApi, "driveListFolders")
    .mockResolvedValueOnce({ parent: { id: "root", name: "root" }, folders: [] })
    .mockResolvedValueOnce({ parent: { id: "fld-new", name: "Họp 会議" }, folders: [] });
  const createFolder = vi.spyOn(tauriApi, "driveCreateFolder")
    .mockResolvedValueOnce({ id: "fld-new", name: "Họp 会議" });
  const onSelectFolder = vi.fn().mockResolvedValue(undefined);

  await act(async () => root.render(createElement(DriveFolderModal, {
    mode: "select",
    onClose: vi.fn(),
    onSelectFolder,
  })));

  const newBtn = [...container.querySelectorAll("button")].find((b) => b.textContent?.includes(copy.newFolder));
  await act(async () => newBtn!.click());

  const input = container.querySelector<HTMLInputElement>(".folder-create-row input")!;
  await act(async () => {
    input.dispatchEvent(new CompositionEvent("compositionstart", { bubbles: true }));
    Object.getOwnPropertyDescriptor(HTMLInputElement.prototype, "value")!.set!.call(input, "Họp 会議");
    input.dispatchEvent(new Event("input", { bubbles: true }));
    input.dispatchEvent(new KeyboardEvent("keydown", { key: "Enter", bubbles: true, cancelable: true }));
  });
  expect(createFolder).not.toHaveBeenCalled();

  await act(async () => {
    input.dispatchEvent(new CompositionEvent("compositionend", { bubbles: true }));
    input.dispatchEvent(new KeyboardEvent("keydown", { key: "Enter", bubbles: true, cancelable: true }));
  });
  expect(createFolder).toHaveBeenCalledExactlyOnceWith({ parentId: null, name: "Họp 会議" });
});
