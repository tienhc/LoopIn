import { useEffect, useRef, useState } from "react";
import type { FormEvent, KeyboardEvent } from "react";
import { useTranslation } from "../i18n";
import { formatIpcError, normalizeIpcError } from "../services/tauriApi";
import type { IpcError } from "../types/meeting";

interface Props {
  title: string;
  meetingTitle?: string;
  onClose: () => void;
  onConfirm: (title: string) => Promise<void>;
}

export function MeetingDialog({ title, meetingTitle, onClose, onConfirm }: Props) {
  const { language, t } = useTranslation();
  const dialog = useRef<HTMLDialogElement>(null);
  const titleInput = useRef<HTMLInputElement>(null);
  const composing = useRef(false);
  const imeKeyActive = useRef(false);
  const [draft, setDraft] = useState("");
  const [pending, setPending] = useState(false);
  const [error, setError] = useState<IpcError | null>(null);
  const deleting = meetingTitle !== undefined;

  useEffect(() => {
    const element = dialog.current;
    element?.showModal();
    return () => element?.close();
  }, []);

  function handleKey(event: KeyboardEvent<HTMLInputElement>) {
    if (composing.current || event.nativeEvent.isComposing || event.nativeEvent.keyCode === 229) {
      imeKeyActive.current = true;
      window.setTimeout(() => { imeKeyActive.current = false; }, 0);
    }
  }

  async function submit(event: FormEvent<HTMLFormElement>) {
    event.preventDefault();
    if (composing.current || imeKeyActive.current || pending) return;
    setPending(true);
    setError(null);
    try {
      await onConfirm(titleInput.current?.value.trim() || t.sidebar.untitled);
      onClose();
    } catch (cause) {
      setError(normalizeIpcError(cause));
      setPending(false);
    }
  }

  return (
    <dialog ref={dialog} className="meeting-dialog no-print" aria-labelledby="meeting-dialog-title"
      onCancel={(event) => {
        event.preventDefault();
        if (!pending && !composing.current && !imeKeyActive.current) onClose();
      }}>
      <form className="grid gap-5" onSubmit={(event) => void submit(event)}>
        <h2 id="meeting-dialog-title" className="text-xl font-semibold">{title}</h2>
        {deleting ? (
          <div className="grid gap-2">
            <p className="break-words font-semibold">{meetingTitle}</p>
            <p className="text-sm text-[var(--muted)]">{t.sidebar.deleteBody}</p>
          </div>
        ) : (
          <label className="grid gap-2 text-sm font-medium">
            {t.searchFields.title}
            <input ref={titleInput} autoFocus className="text-input" value={draft} disabled={pending}
              placeholder={t.sidebar.untitled}
              onKeyDown={handleKey}
              onCompositionStart={() => { composing.current = true; }}
              onCompositionEnd={(event) => {
                composing.current = false;
                setDraft(event.currentTarget.value);
              }}
              onChange={(event) => setDraft(event.currentTarget.value)} />
          </label>
        )}
        {error && <p role="alert" className="error-text">{formatIpcError(error, t, language)}</p>}
        <div className="flex justify-end gap-2">
          <button autoFocus={deleting} className="secondary-button" type="button" disabled={pending} onClick={onClose}>
            {t.common.cancel}
          </button>
          <button className={deleting ? "danger-button" : "primary-button"} disabled={pending} type="submit">
            {pending ? t.common.loading : deleting ? t.common.delete : t.sidebar.newMeeting}
          </button>
        </div>
      </form>
    </dialog>
  );
}
