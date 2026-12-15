import Markdown from "react-markdown";
import remarkGfm from "remark-gfm";
import headings from "../i18n/minutes.json";
import { formatDuration } from "../lib/format";
import type { Meeting, UiLanguage } from "../types/meeting";

export function PrintMinutesView({ meeting, language }: { meeting: Meeting; language: UiLanguage }) {
  const copy = headings[language];
  const date = new Intl.DateTimeFormat(language, { dateStyle: "long", timeZone: "UTC" });
  return <article className="print-minutes" lang={language}>
    <h1>{meeting.card.title}</h1>
    <dl><dt>{copy.date}</dt><dd>{date.format(meeting.card.createdAt)}</dd>
      {meeting.card.tags.length > 0 && <><dt>{copy.tags}</dt><dd>{meeting.card.tags.join(", ")}</dd></>}
    </dl>
    {meeting.aiSummary && <>
      <h2>{copy.executiveSummary}</h2>
      <p lang={meeting.aiSummary.language} className="generated-copy">{meeting.aiSummary.executiveSummary}</p>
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
      <Markdown remarkPlugins={[remarkGfm]} skipHtml components={{
        a: ({ children }) => <span>{children}</span>,
        img: ({ alt }) => alt ? <span>{alt}</span> : null,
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
      <ul>{meeting.transcriptSegments.map((item) => <li key={item.id}>
        <time>{formatDuration(item.startMs, language)}</time>{" "}<span lang={item.language}>{item.text}</span>
      </li>)}</ul>
    </>}
  </article>;
}
