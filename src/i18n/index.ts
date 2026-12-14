import { useSettingsStore } from "../store/useSettingsStore";
import { en } from "./en";
import { ja } from "./ja";
import { vi } from "./vi";
import type { TranslationSchema, UiLanguage } from "./types";

export const languages = ["vi", "en", "ja"] as const;

export const dictionaries = { vi, en, ja } satisfies Record<UiLanguage, TranslationSchema>;

export function detectUiLanguage(locale = globalThis.navigator?.language): UiLanguage {
  const language = locale?.toLowerCase().split(/[-_]/)[0];
  return language === "en" || language === "ja" ? language : "vi";
}

export function useTranslation() {
  const persisted = useSettingsStore((state) => state.settings?.uiLanguage);
  // Rust persists the OS locale on first launch. The WebView locale covers initial loading.
  const language = persisted ?? detectUiLanguage();
  return { language, t: dictionaries[language] };
}
