import Markdown from "react-markdown";
import remarkGfm from "remark-gfm";
import headings from "../i18n/minutes.json";
import { formatDuration } from "../lib/format";
import { LOCAL_IMAGE_URL_PATTERN, resolveLocalImageSrc } from "../lib/noteImages";
import { useStorageStore } from "../store/useStorageStore";
import type { Meeting, UiLanguage } from "../types/meeting";

export function PrintMinutesView({ meeting, language }: { meeting: Meeting; language: UiLanguage }) {
  const copy = headings[language];
  const imagesDir = useStorageStore((state) => state.info?.imagesDir);
  const date = new Intl.DateTimeFormat(language, { dateStyle: "long", timeZone: "UTC" });
  return <article className="print-minutes" lang={language}>
    <h1>{meeting.card.title}</h1>
    <dl><dt>{copy.date}</dt><dd>{date.format(meeting.card.createdAt)}</dd>
      {meeting.card.tags.length > 0 && <><dt>{copy.tags}</dt><dd>{meeting.card.tags.join(", ")}</dd></>}
    </dl>
    {meeting.aiSummary && <>
      <h2>{copy.executiveSummary}</h2>
      <p lang={meeting.aiSummary.language} className="generated-copy">{meeting.aiSummary.executiveSummary}</p>
      {meeting.aiSummary.recordingSummaries && meeting.aiSummary.recordingSummaries.length > 0 && <>
        <h2>{copy.recordingSummaries}</h2>
        <ul lang={meeting.aiSummary.language}>{meeting.aiSummary.recordingSummaries.map((item) => {
          const idx = meeting.recordings.findIndex((rec) => rec.id === item.recordingId);
          const prefix = idx >= 0 ? copy.recordingLabel.replace("{n}", String(idx + 1)) + ": " : "";
          return <li key={item.recordingId}>{prefix}{item.summary}</li>;
        })}</ul>
      </>}
      {meeting.aiSummary.keyDecisions.length > 0 && <>
        <h2>{copy.keyDecisions}</h2>
        <ul lang={meeting.aiSummary.language}>{meeting.aiSummary.keyDecisions.map((item, index) => <li key={index}>{item}</li>)}</ul>
      </>}
    </>}
    {meeting.actionItems.length > 0 && <>
      <h2>{copy.actionItems}</h2>
      <ul>{meeting.actionItems.map((item) => <li key={item.id} className="print-action">
        <span>{item.completed ? "☑" : "☐"} {item.text}</span>
        {item.assignee && <small>{copy.assignee} · {item.assignee}</small>}
        {item.dueDate && <small>{copy.dueDate} · {item.dueDate}</small>}
      </li>)}</ul>
    </>}
    {meeting.notesMarkdown && <>
      <h2>{copy.notes}</h2>
      <Markdown remarkPlugins={[remarkGfm]} skipHtml
        urlTransform={(value) => LOCAL_IMAGE_URL_PATTERN.test(value) ? value : ""}
        components={{
          a: ({ children }) => <span>{children}</span>,
          img: ({ src, alt }) => {
            const resolved = resolveLocalImageSrc(src, imagesDir);
            return resolved ? <img src={resolved} alt={alt ?? ""} /> : (alt ? <span>{alt}</span> : null);
          },
        }}>{meeting.notesMarkdown}</Markdown>
    </>}
    {meeting.bookmarks.length > 0 && <>
      <h2>{copy.bookmarks}</h2>
      <ul>{meeting.bookmarks.map((item) => <li key={item.id}>
        <time>{formatDuration(item.timestampMs, language)}</time> {item.label}
      </li>)}</ul>
    </>}
    {meeting.transcriptSegments.length > 0 && <>
      <h2>{copy.transcript}</h2>
      <ul>{meeting.transcriptSegments.map((item) => {
        const idx = meeting.recordings.length > 1 && item.recordingId
          ? meeting.recordings.findIndex((rec) => rec.id === item.recordingId)
          : -1;
        return <li key={item.id}>
          <time>{idx >= 0 ? `#${idx + 1} · ` : ""}{formatDuration(item.startMs, language)}</time>{" "}
          <span lang={item.language}>{item.text}</span>
        </li>;
      })}</ul>
    </>}
  </article>;
}
