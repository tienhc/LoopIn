import { useCallback, useEffect, useRef, useState } from "react";
import type { FocusEvent, KeyboardEvent, CompositionEvent } from "react";
import { normalizeIpcError } from "../services/tauriApi";
import type { IpcError } from "../types/meeting";

type TextControl = HTMLInputElement | HTMLTextAreaElement;
const pendingFlushes = new Set<() => Promise<boolean>>();

export function isImeKey(event: globalThis.KeyboardEvent): boolean {
  return event.isComposing || event.keyCode === 229;
}

export async function flushDrafts() {
  const results = await Promise.all([...pendingFlushes].map((flush) => flush()));
  return results.every(Boolean);
}

export function useComposition<T extends TextControl>(onEnd?: (value: string) => void) {
  const composing = useRef(false);
  return {
    composing,
    active: (event: KeyboardEvent<T> | FocusEvent<T>) =>
      composing.current || ("keyCode" in event.nativeEvent && isImeKey(event.nativeEvent)),
    onCompositionStart: () => { composing.current = true; },
    onCompositionEnd: (event: CompositionEvent<T>) => {
      composing.current = false;
      onEnd?.(event.currentTarget.value);
    },
  };
}

export function useDraft<T>(initialValue: T, save: (value: T) => Promise<void>, debounceMs = 500) {
  const [value, setValue] = useState(initialValue);
  const [error, setError] = useState<IpcError | null>(null);
  const [dirty, setDirty] = useState(false);
  const current = useRef(initialValue);
  const saved = useRef(initialValue);
  const queued = useRef(initialValue);
  const saveRef = useRef(save);
  const mounted = useRef(false);
  const composing = useRef(false);
  const timer = useRef<ReturnType<typeof setTimeout>>();
  const chain = useRef(Promise.resolve());
  const saving = useRef(false);
  saveRef.current = save;

  const flush = useCallback(async () => {
    clearTimeout(timer.current);
    const snapshot = current.current;
    if (composing.current) return false;
    if (!Object.is(snapshot, queued.current)) {
      queued.current = snapshot;
      chain.current = chain.current.then(async () => {
        try {
          if (!Object.is(snapshot, saved.current)) await saveRef.current(snapshot);
          saved.current = snapshot;
          if (mounted.current) setError(null);
        } catch (error) {
          if (Object.is(snapshot, queued.current)) queued.current = saved.current;
          if (mounted.current) setError(normalizeIpcError(error));
        } finally {
          if (mounted.current) setDirty(!Object.is(current.current, saved.current));
        }
      });
    }
    await chain.current;
    return Object.is(current.current, saved.current);
  }, []);

  const flushLatest = useCallback(async () => {
    if (saving.current || composing.current) return;
    saving.current = true;
    try {
      while (!composing.current && !Object.is(current.current, saved.current)) {
        const attempted = current.current;
        const committed = await flush();
        if (!committed && Object.is(attempted, current.current)) break;
      }
    } finally {
      saving.current = false;
    }
  }, [flush]);

  useEffect(() => {
    if (
      !composing.current
      && !saving.current
      && Object.is(current.current, saved.current)
      && Object.is(queued.current, saved.current)
      && !Object.is(initialValue, saved.current)
    ) {
      current.current = initialValue;
      saved.current = initialValue;
      queued.current = initialValue;
      setValue(initialValue);
      setDirty(false);
    }
  }, [initialValue]);

  useEffect(() => {
    mounted.current = true;
    pendingFlushes.add(flush);
    return () => {
      mounted.current = false;
      pendingFlushes.delete(flush);
      void flush();
    };
  }, [flush]);

  function change(next: T) {
    current.current = next;
    setValue(next);
    setDirty(!Object.is(next, saved.current));
    clearTimeout(timer.current);
    if (composing.current) return;
    if (debounceMs === 0) void flushLatest();
    else timer.current = setTimeout(() => void flush(), debounceMs);
  }

  return { value, change, flush, dirty, error, composing };
}

export function useTextDraft<T extends TextControl>(initial: string, save: (value: string) => Promise<void>, debounceMs?: number) {
  const draft = useDraft(initial, save, debounceMs);
  const ime = useComposition<T>((value) => {
    draft.composing.current = false;
    draft.change(value);
    if (blurred.current) void draft.flush();
  });
  const blurred = useRef(false);
  return {
    ...draft, ime,
    bindings: {
      value: draft.value,
      onChange: (event: React.ChangeEvent<T>) => {
        if ((event.nativeEvent as InputEvent).isComposing) draft.composing.current = true;
        draft.change(event.currentTarget.value);
      },
      onCompositionStart: () => {
        draft.composing.current = true;
        ime.onCompositionStart();
      },
      onCompositionEnd: ime.onCompositionEnd,
      onFocus: () => { blurred.current = false; },
      onBlur: (event: FocusEvent<T>) => {
        blurred.current = true;
        if (!ime.active(event)) void draft.flush();
      },
    },
  };
}

