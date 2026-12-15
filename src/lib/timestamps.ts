export function timestampMs(value: string): number | null {
  const match = /^\[(?:(\d{2,}):)?([0-5]\d):([0-5]\d)\]$/.exec(value);
  if (!match) return null;
  const ms = (Number(match[1] ?? 0) * 3600 + Number(match[2]) * 60 + Number(match[3])) * 1000;
  return Number.isSafeInteger(ms) ? ms : null;
}

export const timestampPattern = () => /\[(?:\d{2,}:)?[0-5]\d:[0-5]\d\]/g;

