// @vitest-environment jsdom
import { act, createElement } from "react";
import { createRoot } from "react-dom/client";
import { expect, it, vi } from "vitest";
import { dictionaries, detectUiLanguage } from "../../i18n";
import { tauriApi } from "../../services/tauriApi";
import { ExportControls } from "../ExportControls";
import { meeting } from "./meetingFixture";

it.each(["md", "txt"] as const)("requests .%s export for the latest saved revision", async (format) => {
  vi.stubGlobal("IS_REACT_ACT_ENVIRONMENT", true);
  const container = document.createElement("div");
  document.body.append(container);
  const root = createRoot(container);
  const onPending = vi.fn();
  const current = { ...meeting, card: { ...meeting.card, updatedAt: 22 } };
  const fileName = `Biên bản 議事録.${format}`;
  const getMeeting = vi.spyOn(tauriApi, "get_meeting").mockResolvedValue(current);
  const exportMeeting = vi.spyOn(tauriApi, "exportMeeting").mockResolvedValue({ format, fileName });
  try {
    await act(async () => root.render(createElement(ExportControls, { meeting, locked: false, onPending })));
    const label = dictionaries[detectUiLanguage()].export[format];
    const button = [...container.querySelectorAll("button")].find((candidate) => candidate.textContent === label);
    expect(button).toBeDefined();
    await act(async () => button!.click());
    expect(getMeeting).toHaveBeenCalledExactlyOnceWith({ meetingId: meeting.card.id });
    expect(exportMeeting).toHaveBeenCalledExactlyOnceWith({
      meetingId: meeting.card.id, format, expectedUpdatedAt: current.card.updatedAt,
    });
    expect(container.querySelector('[role="status"]')?.textContent).toContain(fileName);
    expect(onPending.mock.calls).toEqual([[true], [false]]);
  } finally {
    await act(async () => root.unmount());
    container.remove();
    vi.restoreAllMocks();
    vi.unstubAllGlobals();
  }
});
