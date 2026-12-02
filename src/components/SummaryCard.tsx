import { useEffect, useState, type ReactNode } from "react";
import { Copy, Download, Pencil, Save, Sparkles, X } from "lucide-react";
import { api, events, type DownloadProgress, type EmailTool, type SummaryProgress, type SummaryStatus, type Template } from "../api";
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

export function SummaryMarkdown({ markdown }: { markdown: string }) {
  const blocks: ReactNode[] = [];
  let bullets: string[] = [];
  const flush = () => {
    if (bullets.length) {
      blocks.push(
        <ul key={blocks.length} className="mb-3 list-disc space-y-1 pl-5">
          {bullets.map((b, i) => <li key={i}>{renderInline(b)}</li>)}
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
    const heading = line.match(/^#{1,4}\s+(.*)$/);
    if (heading) {
      blocks.push(<h3 key={blocks.length} className="mb-1.5 mt-4 text-sm font-semibold first:mt-0">{heading[1]}</h3>);
    } else {
      blocks.push(<p key={blocks.length} className="mb-3">{renderInline(line)}</p>);
    }
  }
  flush();
  return <div className="text-[15px] leading-relaxed">{blocks}</div>;
}

const STAGE: Record<string, string> = {
  downloading: "Downloading the minutes model (one time, about 1.6 GB)…",
  loading: "Loading the summary model…",
  reading: "Reading the transcript…",
  writing: "Writing the summary…",
};

export function SummaryCard({
  meetingId,
  summary,
  hasTranscript,
  onSummary,
  autoStart = false,
  template: initialTemplate,
}: {
  meetingId: string;
  summary: string | null;
  hasTranscript: boolean;
  onSummary: (markdown: string) => void;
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
  const [busy, setBusy] = useState(false);
  const [progress, setProgress] = useState<SummaryProgress | null>(null);

  const [dl, setDl] = useState<DownloadProgress | null>(null);
  const [downloading, setDownloading] = useState(false);

  useEffect(() => {
    api
      .summaryStatus()
      .then((s) => {
        setStatus(s);
        setDownloading(s.downloading);
      })
      .catch(() => setStatus(null));
    const un = events.onSummaryProgress(setProgress);
    const un2 = events.onSummaryModelProgress(setDl);
    return () => {
      un.then((f) => f());
      un2.then((f) => f());
    };
  }, []);

  const download = async () => {
    setDownloading(true);
    try {
      await api.downloadSummaryModel();
      setStatus(await api.summaryStatus());
      toast.success("Summary model installed.");
    } catch (e) {
      toast.error(errorMessage(e, "Couldn't download the summary model."));
    } finally {
      setDownloading(false);
      setDl(null);
    }
  };

  const gb = (n: number) => (n / 1e9).toFixed(1);

  const [autoDone, setAutoDone] = useState(false);
  useEffect(() => {
    if (autoStart && !autoDone && status?.installed && !busy) {
      setAutoDone(true);
      void run();
    }
    // eslint-disable-next-line react-hooks/exhaustive-deps
  }, [autoStart, status?.installed]);

  const run = async () => {
    setBusy(true);
    setProgress(null);
    try {
      onSummary(await api.summarizeMeeting(meetingId));
      toast.success("Summary ready.");
    } catch (e) {
      toast.error(errorMessage(e, "Couldn't write the summary."));
    } finally {
      setBusy(false);
      setProgress(null);
    }
  };

  const copy = async () => {
    try {
      await navigator.clipboard.writeText(summary ?? "");
      toast.success("Summary copied.");
    } catch (e) {
      toast.error(errorMessage(e, "Couldn't copy the summary."));
    }
  };

  const pct = progress && progress.total > 0 ? progress.done / progress.total : null;

  // Editing: the teacher's own changes, plus Shorten / More formal / Fix clarity (the model sees
  // only this text). Nothing is saved until Save.
  const [editing, setEditing] = useState<string | null>(null);
  const [tool, setTool] = useState<EmailTool | null>(null);
  const [saving, setSaving] = useState(false);
  const runTool = async (t: EmailTool) => {
    if (editing === null) return;
    setTool(t);
    try {
      setEditing(await api.rewriteSummary(editing, t));
    } catch (e) {
      toast.error(errorMessage(e, "Couldn't rewrite the summary."));
    } finally {
      setTool(null);
    }
  };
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
          {editing !== null ? null : busy ? (
            <Button onClick={() => api.cancelSummary()}><X className="size-4" aria-hidden />Cancel</Button>
          ) : (
            <Button
              variant="primary"
              onClick={run}
              disabled={!hasTranscript || status?.installed === false}
            >
              <Sparkles className="size-4" aria-hidden />
              {summary ? "Rewrite summary" : "Summarise"}
            </Button>
          )}
        </div>
      </div>
      {busy ? (
        <div className="space-y-2">
          <ProgressBar
            value={progress?.stage === "reading" ? pct : null}
            label={STAGE[progress?.stage ?? "loading"] ?? "Working…"}
          />
          <p className="text-xs text-muted">
            Runs on this laptop at low priority, so other apps stay responsive. Long meetings take a few minutes.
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
            {tool !== null && <Button onClick={() => api.cancelSummary()}><X className="size-4" aria-hidden />Cancel</Button>}
          </div>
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
          </p>
          <div className="flex gap-2">
            <Button variant="primary" onClick={saveEdit} disabled={saving || tool !== null || !editing.trim()}>
              <Save className="size-4" aria-hidden />{saving ? "Saving…" : "Save"}
            </Button>
            <Button onClick={() => setEditing(null)} disabled={saving || tool !== null}>Cancel</Button>
          </div>
        </div>
      ) : summary ? (
        <SummaryMarkdown markdown={summary} />
      ) : status?.installed === false ? (
        downloading ? (
          <div className="space-y-2">
            <ProgressBar
              value={dl && dl.stage === "downloading" ? dl.downloaded / dl.total : null}
              label={
                dl?.stage === "checking"
                  ? "Checking the download…"
                  : dl
                    ? `Downloading the summary model… ${gb(dl.downloaded)} of ${gb(dl.total)} GB`
                    : "Starting the download…"
              }
            />
            <div className="flex items-center gap-3">
              <p className="flex-1 text-xs text-muted">
                You can keep using SchoolScribe. If the connection drops, it continues where it stopped.
              </p>
              <Button onClick={() => api.cancelSummaryModelDownload()}><X className="size-4" aria-hidden />Pause</Button>
            </div>
          </div>
        ) : (
          <div className="flex flex-wrap items-center gap-3">
            <p className="flex-1 text-sm text-muted">
              Summaries need a one-time download of the summary model (Gemma 4, {gb(status.downloadBytes)} GB). It
              then runs privately on this laptop.
            </p>
            <Button variant="primary" onClick={download}><Download className="size-4" aria-hidden />Download summary model</Button>
          </div>
        )
      ) : !hasTranscript ? (
        <p className="text-sm text-muted">There's no transcript to summarise.</p>
      ) : (
        <p className="text-sm text-muted">
          Create minutes with an overview, decisions and action items — written privately on this laptop.
        </p>
      )}
    </Card>
  );
}
