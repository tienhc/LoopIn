import type { UiLanguage } from "../types/meeting";

export function formatDuration(milliseconds: number, locale: UiLanguage): string {
  const seconds = Math.floor(milliseconds / 1000);
  const groups = [Math.floor(seconds / 60) % 60, seconds % 60];
  if (seconds >= 3600) groups.unshift(Math.floor(seconds / 3600));
  const format = new Intl.NumberFormat(locale, { minimumIntegerDigits: 2, useGrouping: false });
  return groups.map((value) => format.format(value)).join(":");
}
