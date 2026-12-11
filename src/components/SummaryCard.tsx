import { useEffect, useState, type ReactNode } from "react";
import { Copy, Pencil, Save, Sparkles, TriangleAlert, X } from "lucide-react";
import { api, type EmailTool, type SummaryLanguage, type SummaryPlan, type SummaryProgress, type SummaryStatus, type Template } from "../api";
import { startJob, stopJob, takeResult, useModelJob, wasStopped } from "../lib/modelJob";
import { DRAFT_NOTICE, splitMinutes, splitStamp } from "../lib/minutes";
import { estimateText, longMeetingNotice, remainingText } from "../lib/summaryPlan";
import { Button, Card, ProgressBar } from "./ui";
import { useToast } from "./Toast";
import { errorMessage } from "../lib/format";

/** Renders the small Markdown subset the summary model writes (## headings, bullets, **bold**) as
 *  React elements — never as HTML, so transcript text can't inject anything. */
function renderInline(text: string): ReactNode[] {
  return text.split(/(\*\*[^*]+\*\*)/g).map((part, i) =>
    part.startsWith("**") && part.endsWith("**") ? <strong key={i}>{part.slice(2, -2)}</strong> : part,
  );
}

/** One bullet; a time at its end opens that moment in the transcript. */
function Point({ text, onTime }: { text: string; onTime?: (ms: number) => void }) {
  const p = splitStamp(text);
  if (p.stamp === null || p.ms === null) return <li>{renderInline(text)}</li>;
  const ms = p.ms;
  return (
    <li>
      {renderInline(p.text)}{" "}
      {onTime ? (
        <button
          type="button"
          onClick={() => onTime(ms)}
          aria-label={`Show ${p.stamp} in the transcript`}
          title="Show this in the transcript"
          className="rounded px-1 font-mono text-xs text-primary underline-offset-2 hover:underline"
        >
          {p.stamp}
        </button>
      ) : (
        <span className="font-mono text-xs text-muted">{p.stamp}</span>
      )}
    </li>
  );
}

export function SummaryMarkdown({ markdown, onTime }: { markdown: string; onTime?: (ms: number) => void }) {
  const blocks: ReactNode[] = [];
  let bullets: string[] = [];
  const flush = () => {
    if (bullets.length) {
      blocks.push(
        <ul key={blocks.length} className="mb-3 list-disc space-y-1 pl-5">
          {bullets.map((b, i) => <Point key={i} text={b} onTime={onTime} />)}
        </ul>,
      );
      bullets = [];
    }
  };
  for (const raw of markdown.split("\n")) {
    const line = raw.trim();
    if (!line || line === ".") continue;
    const bullet = line.match(/^[-*•]\s+(.*)$/);
    if (bullet) {
      bullets.push(bullet[1]);
      continue;
    }
    flush();
    const heading = line.match(/^(#{1,4})\s+(.*)$/);
    const notice = line.match(/^>\s*(.*)$/);
    if (notice) {
      // "This summary was cut short" (or another quoted note): a warning, not part of the minutes.
      blocks.push(
        <p
          key={blocks.length}
          role="note"
          className="mb-3 rounded-md bg-[#FFEDD5] px-3 py-2 text-sm text-[#9A3412] dark:bg-[#3B2412] dark:text-[#FED7AA]"
        >
          {renderInline(notice[1])}
        </p>,
      );
    } else if (heading) {
      blocks.push(
        heading[1].length > 2 ? (
          <h4 key={blocks.length} className="mb-1 mt-3 text-[15px] font-medium">{heading[2]}</h4>
        ) : (
          <h3 key={blocks.length} className="mb-1.5 mt-5 text-base font-semibold first:mt-0">{heading[2]}</h3>
        ),
      );
    } else {
      blocks.push(<p key={blocks.length} className="mb-3">{renderInline(line)}</p>);
    }
  }
  flush();
  return <div className="text-[15px] leading-relaxed">{blocks}</div>;
}

const STAGE: Record<string, string> = {
  speakers: "Telling the voices apart first…",
  loading: "Loading the summary model…",
  reading: "Reading the transcript…",
  grouping: "Putting the minutes together…",
  writing: "Writing the summary…",
};

const REWRITE_STAGE: Record<string, string> = {
  loading: "Loading the summary model…",
  reading: "Reading your summary…",
  writing: "Rewriting…",
};

const TRANSLATE_STAGE: Record<string, string> = {
  loading: "Loading the summary model…",
  reading: "Reading your summary…",
  writing: "Translating…",
};

/** "Part 2 of 8 · " while a longer meeting is read in parts. */
const partText = (p: SummaryProgress | null) => (p && p.parts > 1 && p.part > 0 ? `Part ${p.part} of ${p.parts} · ` : "");

export function SummaryCard({
  meetingId,
  summary,
  hasTranscript,
  onSummary,
  onTime,
  onNameSpeakers,
  edited = false,
  autoStart = false,
  template: initialTemplate,
}: {
  meetingId: string;
  summary: string | null;
  hasTranscript: boolean;
  onSummary: (markdown: string) => void;
  /** Opens the transcript at this time. */
  onTime?: (ms: number) => void;
  /** Opens the speaker names; only given while some voices have no name. */
  onNameSpeakers?: () => void;
  /** The teacher has edited this summary: copied text no longer says it is a draft. */
  edited?: boolean;
  autoStart?: boolean;
  template: string | null;
}) {
  const [templates, setTemplates] = useState<Template[]>([]);
  const [template, setTemplate] = useState(initialTemplate ?? "staff");
  useEffect(() => {
    api.listTemplates().then(setTemplates).catch(() => {});
  }, []);
  const chooseTemplate = async (t: string) => {
    setTemplate(t);
    try {
      await api.setMeetingTemplate(meetingId, t);
    } catch {
      /* the summary still uses the old layout; not worth interrupting for */
    }
  };
  const toast = useToast();
  const [status, setStatus] = useState<SummaryStatus | null>(null);
  // The model's job lives outside this card, so it carries on, and is shown again, when the teacher opens
  // another meeting and comes back.
  const { job, mine, resultWaiting } = useModelJob(meetingId);
  const busy = mine?.kind === "summary";
  const tool = mine?.kind === "rewrite" ? (mine.tool ?? null) : null;
  const progress = mine?.progress ?? null;
  const startedAt = mine?.startedAt ?? null;
  const otherBusy = job !== null && mine === null;
  const [plan, setPlan] = useState<SummaryPlan | null>(null);
  const [now, setNow] = useState(() => Date.now());
  const [languages, setLanguages] = useState<SummaryLanguage[]>([]);
  useEffect(() => {
    api.summaryLanguages().then(setLanguages).catch(() => {});
  }, []);
  useEffect(() => {
    if (!hasTranscript) return;
    api.summaryPlan(meetingId).then(setPlan).catch(() => setPlan(null));
  }, [meetingId, hasTranscript]);
  useEffect(() => {
    if (startedAt === null) return;
    const t = window.setInterval(() => setNow(Date.now()), 2000);
    return () => window.clearInterval(t);
  }, [startedAt]);
  const notice = plan ? longMeetingNotice(plan) : null;

  useEffect(() => {
    api
      .summaryStatus()
      .then(setStatus)
      .catch(() => setStatus(null));
  }, []);

  const [autoDone, setAutoDone] = useState(false);
  useEffect(() => {
    if (autoStart && !autoDone && status?.installed && !busy) {
      setAutoDone(true);
      void run();
    }
    // eslint-disable-next-line react-hooks/exhaustive-deps
  }, [autoStart, status?.installed]);

  const busyMessage = "The writing model is still working on another meeting. Try again when it has finished.";
  const run = () => {
    setNow(Date.now());
    if (!startJob({ kind: "summary", meetingId }, () => api.summarizeMeeting(meetingId))) toast.error(busyMessage);
  };

  const copy = async () => {
    const { main, also, detail } = splitMinutes(summary ?? "");
    try {
      await navigator.clipboard.writeText(edited ? main : `${DRAFT_NOTICE}\n\n${main}`);
      const left = also ? "Also discussed" : detail ? "More detail" : null;
      toast.success(left ? `Summary copied, without ${left}.` : "Summary copied.");
    } catch (e) {
      toast.error(errorMessage(e, "Couldn't copy the summary."));
    }
  };

  const parts = splitMinutes(summary ?? "");

  // Every model job now reports how far it is (‰ of the expected time); "loading" has no share yet.
  const pct = progress && progress.total > 1 ? progress.done / progress.total : null;
  const elapsed = startedAt === null ? 0 : (now - startedAt) / 1000;

  // Editing: the teacher's own changes, plus Shorten / More formal / Fix clarity (the model sees
  // only this text). Nothing is saved until Save.
  const [editing, setEditing] = useState<string | null>(null);
  const [saving, setSaving] = useState(false);
  // Back on this meeting while a rewrite runs: show the text being rewritten again.
  useEffect(() => {
    if (mine?.kind === "rewrite" && editing === null) setEditing(mine.source ?? summary ?? "");
    // eslint-disable-next-line react-hooks/exhaustive-deps
  }, [mine?.kind]);
  // A job for this meeting finished, possibly while another meeting was open.
  useEffect(() => {
    if (!resultWaiting) return;
    const r = takeResult(meetingId);
    if (!r) return;
    const translating = r.job.tool === "translate";
    const name = languages.find((l) => l.id === r.job.language)?.name ?? "the other language";
    if (r.job.kind === "summary") {
      if (r.ok) {
        onSummary(r.text);
        toast.success("Summary ready.");
      } else if (wasStopped(r.error)) {
        toast.success(summary ? "Stopped. Your previous summary is kept." : "Stopped.");
      } else {
        toast.error(errorMessage(r.error, "Couldn't write the summary."));
      }
      // The speed was just measured on this computer: refresh the estimate.
      api.summaryPlan(meetingId).then(setPlan).catch(() => {});
    } else if (r.ok) {
      setEditing(r.text);
      toast.success(translating ? `Translated into ${name}. Check it, then Save.` : "Rewritten. Check it, then Save.");
    } else {
      // Back to the text as it was before the rewrite or translation.
      setEditing(r.job.source ?? summary ?? "");
      if (wasStopped(r.error)) toast.success("Stopped. Your text is as it was.");
      else toast.error(errorMessage(r.error, translating ? "Couldn't translate the summary." : "Couldn't rewrite the summary."));
    }
    // eslint-disable-next-line react-hooks/exhaustive-deps
  }, [resultWaiting, meetingId]);
  const runTool = (t: EmailTool) => {
    if (editing === null) return;
    const text = editing;
    setNow(Date.now());
    if (!startJob({ kind: "rewrite", meetingId, tool: t, source: text }, () => api.rewriteSummary(text, t))) toast.error(busyMessage);
  };
  /** Translates the text being edited, or the saved summary (opening it for editing). */
  const translate = (language: string) => {
    const text = editing ?? summary;
    if (!language || !text) return;
    setEditing(text);
    setNow(Date.now());
    const started = startJob({ kind: "rewrite", meetingId, tool: "translate", language, source: text }, () => api.translateSummary(text, language));
    if (!started) toast.error(busyMessage);
  };
  const translatingTo = tool === "translate" ? languages.find((l) => l.id === mine?.language)?.name : undefined;
  const languageMenu = (id: string) =>
    languages.length > 0 && (
      <>
        <label htmlFor={id} className="sr-only">Translate the summary</label>
        <select
          id={id}
          value=""
          disabled={tool !== null || saving || otherBusy}
          onChange={(e) => translate(e.target.value)}
          className="rounded-md border border-line bg-surface px-2 py-1 text-sm"
        >
          <option value="">Translate…</option>
          {languages.map((l) => (
            <option key={l.id} value={l.id}>{l.name === l.native ? l.name : `${l.name} · ${l.native}`}</option>
          ))}
        </select>
      </>
    );
  const saveEdit = async () => {
    if (editing === null) return;
    setSaving(true);
    try {
      await api.saveSummaryText(meetingId, editing);
      onSummary(editing.trim());
      setEditing(null);
      toast.success("Summary saved.");
    } catch (e) {
      toast.error(errorMessage(e, "Couldn't save the summary."));
    } finally {
      setSaving(false);
    }
  };
  const stopButton = (
    <Button onClick={stopJob} disabled={mine?.stopping}>
      <X className="size-4" aria-hidden />
      {mine?.stopping ? "Stopping…" : "Cancel"}
    </Button>
  );
  const TOOLS: { id: EmailTool; label: string }[] = [
    { id: "shorten", label: "Shorten" },
    { id: "formal", label: "More formal" },
    { id: "clarity", label: "Fix clarity" },
  ];

  return (
    <Card className="mb-5">
      <div className="mb-3 flex flex-wrap items-center gap-2">
        <h2 className="text-sm font-semibold">Summary</h2>
        {templates.length > 0 && !busy && (
          <>
            <label htmlFor="sum-tpl" className="sr-only">Type of meeting</label>
            <select id="sum-tpl" value={template} onChange={(e) => chooseTemplate(e.target.value)} className="rounded-md border border-line bg-surface px-2 py-1 text-xs">
              {templates.map((t) => <option key={t.id} value={t.id}>{t.name}</option>)}
            </select>
          </>
        )}
        <div className="ml-auto flex gap-2">
          {summary && !busy && editing === null && (
            <Button onClick={() => setEditing(summary)}><Pencil className="size-4" aria-hidden />Edit</Button>
          )}
          {summary && !busy && editing === null && <Button onClick={copy}><Copy className="size-4" aria-hidden />Copy summary</Button>}
          {summary && !busy && editing === null && languageMenu("sum-lang")}
          {editing !== null ? null : busy ? (
            stopButton
          ) : (
            <Button
              variant="primary"
              onClick={run}
              disabled={!hasTranscript || status?.installed === false || otherBusy}
              title={otherBusy ? busyMessage : undefined}
            >
              <Sparkles className="size-4" aria-hidden />
              {summary ? "Rewrite summary" : "Summarise"}
            </Button>
          )}
        </div>
      </div>
      {busy ? (
        <div className="space-y-2">
          <ProgressBar value={pct} label={STAGE[progress?.stage ?? "loading"] ?? "Working…"} />
          <p className="text-xs font-medium">
            {partText(progress)}
            {STAGE[progress?.stage ?? "loading"] ?? "Working…"}
            {pct !== null && ` ${Math.round(pct * 100)}%`}
          </p>
          <p className="text-xs text-muted" aria-live="polite">
            {plan && startedAt !== null ? `${estimateText(plan, elapsed)} ` : ""}
            {pct !== null && remainingText(pct, elapsed) ? `${remainingText(pct, elapsed)} ` : ""}
            Runs on this laptop at low priority, so other apps stay responsive.
          </p>
          {notice && <p className="text-xs text-muted">{notice}</p>}
          <p className="text-xs text-muted">
            {mine?.stopping
              ? "Stopping… this can take up to 10 seconds."
              : summary
                ? "Cancel stops it and keeps your previous summary."
                : "Cancel stops it; nothing is saved."}
          </p>
        </div>
      ) : editing !== null ? (
        <div className="space-y-2">
          <div className="flex flex-wrap gap-2">
            {TOOLS.map((t) => (
              <Button key={t.id} disabled={tool !== null || saving || !editing.trim()} onClick={() => runTool(t.id)}>
                {tool === t.id ? `${t.label}…` : t.label}
              </Button>
            ))}
            {languageMenu("sum-edit-lang")}
            {tool !== null && stopButton}
          </div>
          {tool !== null && (
            <div className="space-y-1">
              <ProgressBar value={pct} label={(tool === "translate" ? TRANSLATE_STAGE : REWRITE_STAGE)[progress?.stage ?? "loading"] ?? "Rewriting…"} />
              <p className="text-xs text-muted" aria-live="polite">
                {translatingTo && progress?.stage === "writing" ? `Translating into ${translatingTo}…` : ((tool === "translate" ? TRANSLATE_STAGE : REWRITE_STAGE)[progress?.stage ?? "loading"] ?? "Rewriting…")}
                {pct !== null && ` ${Math.round(pct * 100)}%`}
                {pct !== null && remainingText(pct, elapsed) ? ` · ${remainingText(pct, elapsed)}` : ""}
              </p>
            </div>
          )}
          <label htmlFor={`sum-edit-${meetingId}`} className="sr-only">Edit the summary</label>
          <textarea
            id={`sum-edit-${meetingId}`}
            value={editing}
            onChange={(e) => setEditing(e.target.value)}
            disabled={tool !== null}
            rows={16}
            className="w-full rounded-lg border border-line bg-bg px-3 py-2 font-mono text-sm leading-relaxed"
          />
          <p className="text-xs text-muted">
            Lines starting with ## are headings, lines starting with - are bullet points. Check names: they are often misheard.
            {tool === null && " A rewrite or translation keeps running if you open another meeting; come back here to check and save it."}
          </p>
          <div className="flex gap-2">
            <Button variant="primary" onClick={saveEdit} disabled={saving || tool !== null || !editing.trim()}>
              <Save className="size-4" aria-hidden />{saving ? "Saving…" : "Save"}
            </Button>
            <Button onClick={() => setEditing(null)} disabled={saving || tool !== null}>Cancel</Button>
          </div>
        </div>
      ) : summary ? (
        <>
          <p role="note" className="mb-4 flex items-start gap-2 rounded-md bg-[#FFEDD5] px-3 py-2 text-sm text-[#9A3412] dark:bg-[#3B2412] dark:text-[#FED7AA]">
            <TriangleAlert className="mt-0.5 size-4 shrink-0" aria-hidden />
            {DRAFT_NOTICE}
          </p>
          <div className={parts.also ? "grid gap-x-6 gap-y-4 lg:grid-cols-[minmax(0,1fr)_14rem]" : undefined}>
            <div className="min-w-0">
              <SummaryMarkdown markdown={parts.main} onTime={onTime} />
            </div>
            {parts.also && (
              <aside aria-labelledby="also-discussed" className="self-start rounded-lg border border-line bg-bg px-4 py-3 text-sm">
                <h3 id="also-discussed" className="mb-2 font-semibold">Also discussed</h3>
                <SummaryMarkdown markdown={parts.also} onTime={onTime} />
                <p className="text-xs text-muted">Smaller topics. Use Ask or the transcript for the details.</p>
              </aside>
            )}
          </div>
          {parts.detail && (
            <details className="mt-4 rounded-lg border border-line px-3 py-2">
              <summary className="cursor-pointer text-sm font-semibold">More detail</summary>
              <div className="mt-2">
                <SummaryMarkdown markdown={parts.detail} onTime={onTime} />
              </div>
            </details>
          )}
        </>
      ) : status?.installed === false ? (
        // Normally impossible: the setup screen installs it before the app opens.
        <p className="text-sm text-muted">
          The writing model is missing, so summaries can't be written right now. Close and reopen SchoolScribe to
          download it again.
        </p>
      ) : !hasTranscript ? (
        <p className="text-sm text-muted">There's no transcript to summarise.</p>
      ) : (
        <div className="space-y-1">
          <p className="text-sm text-muted">
            Create draft minutes: the most important points, decisions, action items and open questions, with smaller topics listed beside them, for you to check. Written privately on this laptop. AI can make mistakes, so check them before you share them.
          </p>
          {onNameSpeakers && (
            <p className="text-sm text-muted">
              Want names on the action items?{" "}
              <button type="button" onClick={onNameSpeakers} className="text-primary underline underline-offset-2">Name the speakers first</button>.
            </p>
          )}
          {plan && <p className="text-xs text-muted">{estimateText(plan)}</p>}
          {notice && <p className="text-xs text-muted">{notice}</p>}
          <p className="text-xs text-muted">
            {mine?.stopping
              ? "Stopping… this can take up to 10 seconds."
              : summary
                ? "Cancel stops it and keeps your previous summary."
                : "Cancel stops it; nothing is saved."}
          </p>
        </div>
      )}
    </Card>
  );
}
