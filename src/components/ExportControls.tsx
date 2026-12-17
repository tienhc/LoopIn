import { useEffect, useRef, useState } from "react";
import { isTauri } from "@tauri-apps/api/core";
import { flushSync } from "react-dom";
import { ChevronDown, Download, Printer, X } from "lucide-react";
import { useTranslation } from "../i18n";
import { phase5 } from "../i18n/phase5";
import { flushDrafts, isImeKey } from "../lib/useDraft";
import { formatIpcError, normalizeIpcError, tauriApi } from "../services/tauriApi";
import type { ExportFormat, IpcError, Meeting } from "../types/meeting";
import { PrintMinutesView } from "./PrintMinutesView";

export function ExportControls({ meeting, locked, onPending }: {
  meeting: Meeting; locked: boolean; onPending: (pending: boolean) => void;
}) {
  const { t, language } = useTranslation();
  const copy = phase5[language];
  const menuRef = useRef<HTMLDetailsElement>(null);
  const [snapshot, setSnapshot] = useState<Meeting | null>(null);
  const [pending, setPending] = useState(false);
  const [error, setError] = useState<IpcError | null>(null);
  const [saved, setSaved] = useState<string | null>(null);

  useEffect(() => {
    function onPointerDown(event: PointerEvent) {
      const menu = menuRef.current;
      if (menu?.open && !menu.contains(event.target as Node)) menu.open = false;
    }
    function onKeyDown(event: KeyboardEvent) {
      if (isImeKey(event)) return;
      if (event.key === "Escape" && menuRef.current?.open) menuRef.current.open = false;
    }
    document.addEventListener("pointerdown", onPointerDown);
    document.addEventListener("keydown", onKeyDown);
    return () => {
      document.removeEventListener("pointerdown", onPointerDown);
      document.removeEventListener("keydown", onKeyDown);
    };
  }, []);

  async function exportFile(format: ExportFormat | "print") {
    if (menuRef.current) menuRef.current.open = false;
    setPending(true);
    onPending(true);
    setSaved(null);
    setError(null);
    try {
      if (!await flushDrafts()) return;
      const current = await tauriApi.get_meeting({ meetingId: meeting.card.id });
      if (format === "pdf" || format === "print") {
        flushSync(() => setSnapshot(current));
        await document.fonts.ready;
      }
      const isMacDesktop = isTauri()
        && /Mac/i.test(navigator.platform || navigator.userAgent)
        && !("ontouchend" in document);
      if (format === "print" || (format === "pdf" && isMacDesktop)) {
        window.print();
      } else {
        const result = await tauriApi.exportMeeting({ meetingId: current.card.id, format, expectedUpdatedAt: current.card.updatedAt });
        setSaved(result.fileName);
      }
    } catch (error) {
      const failure = normalizeIpcError(error);
      if (failure.messageKey !== "cancelled") setError(failure);
    } finally {
      setPending(false);
      setSnapshot(null);
      onPending(false);
    }
  }

  return <>
    <div className="export-controls no-print" aria-label={t.export.title}>
      <details ref={menuRef} className="toolbar-menu">
        <summary className="ghost-button">
          <Download size={15} aria-hidden="true" />
          <span>{t.export.title}</span>
          <ChevronDown size={13} aria-hidden="true" />
        </summary>
        <div className="toolbar-popover toolbar-popover-end" role="group" aria-label={t.export.title}>
          {(["md", "txt", "pdf", "print"] as const).map((format) => (
            <button key={format} type="button" className="popover-item"
              disabled={locked || pending} onClick={() => void exportFile(format)}>
              {format === "print" && <Printer size={14} aria-hidden="true" />}{t.export[format]}
            </button>
          ))}
        </div>
      </details>
      {(error || saved) && (
        <div className="export-feedback">
          {error && <p role="alert" className="error-text">{formatIpcError(error, t, language)}</p>}
          {saved && <p role="status">{copy.exportSaved.replace("{file}", () => saved)}</p>}
          <button type="button" className="icon-button" aria-label={t.common.dismiss}
            onClick={() => { setError(null); setSaved(null); }}>
            <X size={13} aria-hidden="true" />
          </button>
        </div>
      )}
    </div>
    <PrintMinutesView meeting={snapshot ?? meeting} language={language} />
  </>;
}
