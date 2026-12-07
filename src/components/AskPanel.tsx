import { useState } from "react";
import { FileText, MessageCircleQuestionMark, NotebookPen, ScrollText, Send } from "lucide-react";
import { api, type AskAnswer, type AskSource } from "../api";
import { Button, Card } from "./ui";
import { useToast } from "./Toast";
import { errorMessage, formatStamp } from "../lib/format";
import { splitCitations } from "../lib/askText";

interface Exchange {
  question: string;
  answer: AskAnswer;
}

const KIND_LABEL: Record<AskSource["kind"], string> = {
  transcript: "Transcript",
  notes: "Notes",
  summary: "Minutes",
};

function sourceTitle(s: AskSource, showMeeting: boolean): string {
  const where = s.kind === "transcript" && s.startMs !== null ? `Transcript at ${formatStamp(s.startMs).replace(/[[\]]/g, "")}` : KIND_LABEL[s.kind];
  return showMeeting ? `${s.label} · ${where}` : where;
}

function SourceIcon({ kind }: { kind: AskSource["kind"] }) {
  const cls = "size-4 shrink-0 text-muted";
  if (kind === "notes") return <NotebookPen className={cls} aria-hidden />;
  if (kind === "summary") return <ScrollText className={cls} aria-hidden />;
  return <FileText className={cls} aria-hidden />;
}

function Answer({ ex, showMeeting, onOpen }: { ex: Exchange; showMeeting: boolean; onOpen: (s: AskSource) => void }) {
  const byN = new Map(ex.answer.sources.map((s) => [s.n, s]));
  const parts = splitCitations(ex.answer.answer, new Set(byN.keys()));
  return (
    <div className="space-y-3">
      <p className="text-sm font-semibold">{ex.question}</p>
      <div className="whitespace-pre-wrap text-[15px] leading-relaxed">
        {parts.map((p, i) =>
          p.kind === "text" ? (
            <span key={i}>{p.text}</span>
          ) : (
            p.numbers.map((n) => {
              const s = byN.get(n)!;
              return (
                <button
                  key={`${i}-${n}`}
                  onClick={() => onOpen(s)}
                  title={`Open source ${n}: ${sourceTitle(s, true)}`}
                  className="mx-0.5 inline-flex min-w-6 items-center justify-center rounded-md bg-tint px-1.5 align-baseline text-xs font-semibold text-primary hover:underline"
                >
                  {n}
                </button>
              );
            })
          ),
        )}
      </div>
      {ex.answer.sources.length > 0 ? (
        <ol className="space-y-1.5" aria-label="Sources">
          {ex.answer.sources.map((s) => (
            <li key={s.n}>
              <button
                onClick={() => onOpen(s)}
                className="flex w-full items-start gap-2 rounded-lg border border-line px-3 py-2 text-left text-sm hover:bg-tint"
              >
                <span className="min-w-5 font-semibold text-primary">{s.n}</span>
                <SourceIcon kind={s.kind} />
                <span className="min-w-0 flex-1">
                  <span className="block font-medium">{sourceTitle(s, showMeeting)}</span>
                  <span className="line-clamp-2 block text-xs text-muted">{s.text}</span>
                </span>
              </button>
            </li>
          ))}
        </ol>
      ) : (
        <p className="text-xs text-muted">This answer doesn't point to a source, so check it against the meeting.</p>
      )}
    </div>
  );
}

/** Ask about one meeting (`meetingId`) or all kept meetings (null). Answers come from the summary
 *  model on this laptop, citing numbered sources; clicking a source opens it. */
export function AskPanel({ meetingId, onOpenSource }: { meetingId: string | null; onOpenSource: (s: AskSource) => void }) {
  const toast = useToast();
  const [question, setQuestion] = useState("");
  const [busy, setBusy] = useState(false);
  const [history, setHistory] = useState<Exchange[]>([]);

  const ask = async () => {
    const q = question.trim();
    if (!q || busy) return;
    setBusy(true);
    try {
      const answer = await api.askMeetings(q, meetingId);
      setHistory((h) => [{ question: q, answer }, ...h]);
      setQuestion("");
    } catch (e) {
      toast.error(errorMessage(e, "Couldn't answer that question."));
    } finally {
      setBusy(false);
    }
  };

  return (
    <Card className="mb-5">
      <h2 className="mb-1 flex items-center gap-2 text-sm font-semibold">
        <MessageCircleQuestionMark className="size-4" aria-hidden />
        {meetingId ? "Ask about this meeting" : "Ask about your meetings"}
      </h2>
      <p className="mb-3 text-xs text-muted">
        Answered by the summary model on this laptop from the transcript, your notes and the minutes
        {meetingId ? "" : " of every meeting still kept"}. AI can make mistakes: numbers point to the sources, so check anything important.
      </p>
      <form
        className="flex gap-2"
        onSubmit={(e) => {
          e.preventDefault();
          void ask();
        }}
      >
        <label htmlFor={meetingId ? "ask-one" : "ask-all"} className="sr-only">Question</label>
        <input
          id={meetingId ? "ask-one" : "ask-all"}
          value={question}
          onChange={(e) => setQuestion(e.target.value)}
          maxLength={500}
          placeholder={meetingId ? "e.g. What did we decide about the excursion?" : "e.g. When did we last talk about reports?"}
          className="min-w-0 flex-1 rounded-lg border border-line bg-bg px-3 py-2.5 text-sm placeholder:text-muted"
        />
        <Button type="submit" variant="primary" disabled={busy || !question.trim()}>
          <Send className="size-4" aria-hidden />
          {busy ? "Thinking…" : "Ask"}
        </Button>
      </form>
      {busy && <p className="mt-2 text-xs text-muted" aria-live="polite">Reading the meetings… this can take up to a minute on a laptop.</p>}
      {history.length > 0 && (
        <div className="mt-5 space-y-6 border-t border-line pt-4">
          {history.map((ex, i) => (
            <Answer key={history.length - i} ex={ex} showMeeting={meetingId === null} onOpen={onOpenSource} />
          ))}
        </div>
      )}
    </Card>
  );
}
