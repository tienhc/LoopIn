import type { LoopInEvents } from "../../src/types/meeting";
import { getWebImageUrl } from "./webNoteImages";

export type UnlistenFn = () => void;
export type EventCallback<T> = (event: { event: string; payload: T }) => void;

const bus = new EventTarget();
let unloadCheck: (() => boolean) | null = null;

export function setUnloadGuard(check: () => boolean): void {
  unloadCheck = check;
}

export function isTauri(): boolean {
  return true;
}

export async function invoke<T = unknown>(): Promise<T> {
  throw { messageKey: "internal", retryable: false, details: null };
}

export function convertFileSrc(filePath: string): string {
  if (
    filePath.startsWith("blob:")
    || filePath.startsWith("data:")
    || filePath.startsWith("http://")
    || filePath.startsWith("https://")
  ) {
    return filePath;
  }
  const prefix = "loopin-web/images/";
  if (filePath.startsWith(prefix)) {
    return getWebImageUrl(filePath.slice(prefix.length)) ?? "";
  }
  return filePath;
}

export async function listen<T>(event: string, handler: EventCallback<T>): Promise<UnlistenFn> {
  const listener = (custom: Event) => {
    handler({ event, payload: (custom as CustomEvent<T>).detail });
  };
  bus.addEventListener(event, listener);
  return () => bus.removeEventListener(event, listener);
}

export function emitWebEvent<K extends keyof LoopInEvents>(event: K, payload: LoopInEvents[K]): void {
  bus.dispatchEvent(new CustomEvent(event, { detail: payload }));
}

export function getCurrentWindow() {
  return {
    label: "main",
    async onCloseRequested(
      _handler: (event: { preventDefault: () => void }) => void | Promise<void>,
    ): Promise<UnlistenFn> {
      const onBeforeUnload = (event: BeforeUnloadEvent) => {
        if (unloadCheck?.()) {
          event.preventDefault();
          event.returnValue = "";
        }
      };
      window.addEventListener("beforeunload", onBeforeUnload);
      return () => window.removeEventListener("beforeunload", onBeforeUnload);
    },
  };
}
