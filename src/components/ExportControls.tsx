import { useState } from "react";
import { flushSync } from "react-dom";
import { Printer } from "lucide-react";
import { useTranslation } from "../i18n";
import { phase5 } from "../i18n/phase5";
import { flushDrafts } from "../lib/useDraft";
import { formatIpcError, normalizeIpcError, tauriApi } from "../services/tauriApi";
import type { ExportFormat, IpcError, Meeting } from "../types/meeting";
import { PrintMinutesView } from "./PrintMinutesView";

export function ExportControls({ meeting, locked, onPending }: {
  meeting: Meeting; locked: boolean; onPending: (pending: boolean) => void;
}) {
  const { t, language } = useTranslation();
  const copy = phase5[language];
  const [snapshot, setSnapshot] = useState<Meeting | null>(null);
  const [pending, setPending] = useState(false);
  const [error, setError] = useState<IpcError | null>(null);
  const [saved, setSaved] = useState<string | null>(null);
  async function exportFile(format: ExportFormat | "print") {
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
      if (format === "print") {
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
    <div className="phase-actions export-controls no-print" aria-label={t.export.title} role="group">
      {(["md", "txt", "pdf", "print"] as const).map((format) => <button key={format} type="button" className="tool-button"
        disabled={locked || pending} onClick={() => void exportFile(format)}>
        {format === "print" && <Printer size={16} aria-hidden="true" />}{t.export[format]}
      </button>)}
      {error && <p role="alert" className="error-text">{formatIpcError(error, t, language)}</p>}
      {saved && <p role="status">{copy.exportSaved.replace("{file}", () => saved)}</p>}
    </div>
    <PrintMinutesView meeting={snapshot ?? meeting} language={language} />
  </>;
}
