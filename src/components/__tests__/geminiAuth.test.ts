// @vitest-environment jsdom
import { act, createElement } from "react";
import { createRoot, type Root } from "react-dom/client";
import { afterEach, beforeEach, describe, expect, it, vi } from "vitest";
import { AiMinutesPanel } from "../AiMinutesPanel";
import { SettingsModal } from "../SettingsModal";
import { meeting as baseMeeting } from "./meetingFixture";
import { tauriApi } from "../../services/tauriApi";
import { useAuthStore } from "../../store/useAuthStore";
import { useSettingsStore } from "../../store/useSettingsStore";
import type { Meeting, RecordingClip } from "../../types/meeting";

const clip: RecordingClip = {
  id: "00000000-0000-4000-8000-000000000301",
  meetingId: baseMeeting.card.id,
  sortOrder: 0,
  recordingMode: "wasapi",
  media: { playbackPath: "rec.wav", mime: "audio/wav" },
  durationMs: 10_000,
  createdAt: 1,
};

const meetingWithClip: Meeting = {
  ...baseMeeting,
  media: clip.media,
  recordings: [clip],
};

describe("Zero-setup Google Gemini auth UX", () => {
  let container: HTMLDivElement;
  let root: Root;

  beforeEach(() => {
    vi.stubGlobal("IS_REACT_ACT_ENVIRONMENT", true);
    if (!HTMLDialogElement.prototype.showModal) {
      HTMLDialogElement.prototype.showModal = function showModal() {
        this.setAttribute("open", "");
      };
    }
    if (!HTMLDialogElement.prototype.close) {
      HTMLDialogElement.prototype.close = function close() {
        this.removeAttribute("open");
      };
    }
    container = document.createElement("div");
    document.body.append(container);
    root = createRoot(container);
    useSettingsStore.setState({
      settings: {
        theme: "light",
        uiLanguage: "en",
        spokenLanguage: "en-US",
        whisperLanguage: "auto",
        summaryLanguage: "match_ui",
        summaryEndpoint: null,
        summaryModel: null,
        aiProvider: "gemini",
        whisperProvider: "gemini",
      },
      pending: false,
      error: null,
    });
  });

  afterEach(async () => {
    await act(async () => root.unmount());
    container.remove();
    useAuthStore.setState(useAuthStore.getInitialState());
    vi.restoreAllMocks();
    vi.unstubAllGlobals();
  });

  it("shows Gemini transcription label and inline Google sign-in button on auth_required", async () => {
    vi.spyOn(tauriApi, "transcribe").mockRejectedValueOnce({
      messageKey: "auth_required",
      retryable: false,
      details: null,
    });
    const loginSpy = vi.spyOn(useAuthStore.getState(), "login").mockResolvedValue();

    await act(async () => {
      root.render(createElement(AiMinutesPanel, { meeting: meetingWithClip, locked: false }));
    });

    const buttons = [...container.querySelectorAll<HTMLButtonElement>("button.tool-button")];
    const transcribeBtn = buttons.find((btn) => btn.textContent?.includes("Transcribe with Gemini"));
    expect(transcribeBtn).toBeDefined();

    await act(async () => {
      transcribeBtn!.click();
    });

    expect(container.querySelector('[role="alert"]')?.textContent).toContain("Sign in");
    const signInBtn = [...container.querySelectorAll<HTMLButtonElement>("button.tool-button")]
      .find((btn) => btn.textContent?.includes("Sign in with Google"));
    expect(signInBtn).toBeDefined();

    await act(async () => {
      signInBtn!.click();
    });
    expect(loginSpy).toHaveBeenCalledWith("en");
  });

  it("auto-switches empty providers to Gemini after Google sign-in with geminiReady", async () => {
    useSettingsStore.setState({
      settings: {
        theme: "light",
        uiLanguage: "en",
        spokenLanguage: "en-US",
        whisperLanguage: "auto",
        summaryLanguage: "match_ui",
        summaryEndpoint: null,
        summaryModel: null,
        aiProvider: "openai",
        whisperProvider: "openai",
      },
    });

    vi.spyOn(tauriApi, "googleLogin").mockResolvedValue({
      status: "signed_in",
      email: "user@example.com",
      name: "User",
      picture: null,
      geminiReady: true,
    });
    vi.spyOn(tauriApi, "driveGetTargetFolder").mockResolvedValue(null);
    vi.spyOn(tauriApi, "hasApiKey").mockResolvedValue(false);
    const saveSetting = vi.spyOn(tauriApi, "set_setting").mockImplementation(async (input) => {
      const prev = useSettingsStore.getState().settings!;
      if (input.key === "ai_provider") return { ...prev, aiProvider: input.value };
      if (input.key === "whisper_provider") return { ...prev, whisperProvider: input.value };
      return prev;
    });
    vi.spyOn(tauriApi, "list_meetings").mockResolvedValue({ items: [], nextCursor: null });

    await act(async () => {
      await useAuthStore.getState().login("en");
    });

    expect(saveSetting).toHaveBeenCalledWith({ key: "ai_provider", value: "gemini" });
    expect(saveSetting).toHaveBeenCalledWith({ key: "whisper_provider", value: "gemini" });
  });

  it("displays signed-in Google Gemini status and optional API key badge in SettingsModal", async () => {
    vi.spyOn(tauriApi, "hasApiKey").mockResolvedValue(false);
    useAuthStore.setState({
      auth: {
        status: "signed_in",
        email: "demo@gmail.com",
        name: "Demo",
        picture: null,
        geminiReady: true,
      },
    });

    await act(async () => {
      root.render(createElement(SettingsModal, { onClose: vi.fn() }));
    });

    expect(container.textContent).toContain("demo@gmail.com");
    expect(container.textContent).toContain("Optional when signed in with Google");
  });

  it("keeps SettingsModal zero-setup for Gemini while showing model field for Groq", async () => {
    vi.spyOn(tauriApi, "hasApiKey").mockResolvedValue(false);

    await act(async () => {
      root.render(createElement(SettingsModal, { onClose: vi.fn() }));
    });
    expect(container.querySelector("fieldset.phase-grid")).toBeNull();

    await act(async () => {
      useSettingsStore.setState({
        settings: {
          ...useSettingsStore.getState().settings!,
          aiProvider: "groq",
        },
      });
    });
    expect(container.querySelector("fieldset.phase-grid input")).not.toBeNull();
  });

  it("shows googleAiNeedsReauth when signed in without Gemini permission and clears alert once granted", async () => {
    useAuthStore.setState({
      auth: {
        status: "signed_in",
        email: "user@example.com",
        name: "User",
        picture: null,
        geminiReady: false,
      },
    });
    vi.spyOn(tauriApi, "transcribe").mockRejectedValueOnce({
      messageKey: "reauth_required",
      retryable: false,
      details: null,
    });

    await act(async () => {
      root.render(createElement(AiMinutesPanel, { meeting: meetingWithClip, locked: false }));
    });

    const transcribeBtn = [...container.querySelectorAll<HTMLButtonElement>("button.tool-button")]
      .find((btn) => btn.textContent?.includes("Transcribe with Gemini"));
    expect(transcribeBtn).toBeDefined();

    await act(async () => {
      transcribeBtn!.click();
    });

    expect(container.querySelector('[role="alert"]')?.textContent)
      .toContain("Sign in with Google again and allow all requested permissions (including Gemini & Google Cloud) to use Gemini AI.");

    await act(async () => {
      useAuthStore.setState({
        auth: {
          status: "signed_in",
          email: "user@example.com",
          name: "User",
          picture: null,
          geminiReady: true,
        },
      });
    });

    expect(container.querySelector('[role="alert"]')).toBeNull();
  });
});
