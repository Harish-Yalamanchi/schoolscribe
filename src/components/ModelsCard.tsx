import { useEffect, useState } from "react";
import { CheckCircle2, Download, FolderOpen, HardDrive, PenLine, Trash2 } from "lucide-react";
import { api, events, type DownloadProgress, type ModelInfo } from "../api";
import { Button, Card, ProgressBar } from "./ui";
import { useToast } from "./Toast";
import { errorMessage } from "../lib/format";

const size = (n: number) => (n >= 1e9 ? `${(n / 1e9).toFixed(1)} GB` : `${Math.round(n / 1e6)} MB`);

/** Settings → AI models: what each model does, its size and licence, and download / remove. */
export function ModelsCard() {
  const toast = useToast();
  const [list, setList] = useState<ModelInfo[] | null>(null);
  const [working, setWorking] = useState<string | null>(null);
  const [progress, setProgress] = useState<DownloadProgress | null>(null);
  const [confirm, setConfirm] = useState<string | null>(null);

  const refresh = () => api.modelsOverview().then(setList).catch(() => setList([]));

  useEffect(() => {
    refresh();
    const a = events.onDownloadProgress(setProgress);
    const b = events.onSummaryModelProgress(setProgress);
    return () => {
      a.then((f) => f());
      b.then((f) => f());
    };
  }, []);

  const useForWriting = async (m: ModelInfo) => {
    try {
      await api.setWritingModel(m.id === "qwen" ? "qwen" : "gemma");
      toast.success(`${m.id === "qwen" ? "Qwen3.5 4B" : "Gemma 4 E2B"} now writes your minutes, emails and answers.`);
      refresh();
    } catch (e) {
      toast.error(errorMessage(e, "Couldn't switch the writing model."));
    }
  };

  const download = async (id: string) => {
    setWorking(id);
    setProgress(null);
    try {
      if (id === "speech") await api.downloadModels();
      else if (id === "summary") await api.downloadSummaryModel();
      else if (id === "qwen") await api.downloadQwenModel();
      else await api.downloadSpeakerModel();
      toast.success("Model installed.");
    } catch (e) {
      toast.error(errorMessage(e, "Couldn't download the model."));
    } finally {
      setWorking(null);
      setProgress(null);
      refresh();
    }
  };

  const remove = async (id: string) => {
    setConfirm(null);
    try {
      await api.removeModel(id);
      toast.success("Model removed. You can download it again at any time.");
    } catch (e) {
      toast.error(errorMessage(e, "Couldn't remove the model."));
    } finally {
      refresh();
    }
  };

  const total = (list ?? []).filter((m) => m.installed).reduce((s, m) => s + m.sizeBytes, 0);

  return (
    <Card>
      <div className="mb-1 flex flex-wrap items-center gap-2">
        <h2 className="text-lg font-semibold">AI models</h2>
        <span className="ml-auto inline-flex items-center gap-1.5 text-xs text-muted">
          <HardDrive className="size-4" aria-hidden />
          {size(total)} used on this laptop
        </span>
      </div>
      <p className="mb-4 text-sm text-muted">
        All three models run on this laptop. Nothing you record is sent anywhere; the internet is only used to
        download a model once.
      </p>
      {!list ? (
        <p className="text-sm text-muted">Checking…</p>
      ) : (
        <ul className="divide-y divide-line">
          {list.map((m) => (
            <li key={m.id} className="py-4 first:pt-0 last:pb-0">
              <div className="flex flex-wrap items-start gap-3">
                <div className="min-w-0 flex-1">
                  <p className="text-sm font-semibold">{m.name}</p>
                  <p className="mt-0.5 text-sm text-muted">{m.purpose}</p>
                  <p className="mt-1 text-xs text-muted">
                    {size(m.sizeBytes)} · Licence: {m.licence} · From: {m.source}
                  </p>
                </div>
                <div className="flex items-center gap-2">
                  {m.installed ? (
                    <>
                      {m.writing && m.inUse ? (
                        <span className="inline-flex items-center gap-1 rounded-md bg-tint px-2 py-1 text-sm font-semibold text-primary">
                          <PenLine className="size-4" aria-hidden />Used for writing
                        </span>
                      ) : m.writing ? (
                        <Button onClick={() => useForWriting(m)} disabled={working !== null}>
                          <PenLine className="size-4" aria-hidden />Use for writing
                        </Button>
                      ) : (
                        <span className="inline-flex items-center gap-1 text-sm font-medium text-primary">
                          <CheckCircle2 className="size-4" aria-hidden />Installed
                        </span>
                      )}
                      <Button variant="ghost" onClick={() => setConfirm(m.id)} disabled={working !== null} aria-label={`Remove ${m.name}`}>
                        <Trash2 className="size-4" aria-hidden />
                      </Button>
                    </>
                  ) : working === m.id ? null : (
                    <Button onClick={() => download(m.id)} disabled={working !== null}>
                      <Download className="size-4" aria-hidden />Download
                    </Button>
                  )}
                </div>
              </div>
              {working === m.id && (
                <div className="mt-3">
                  <ProgressBar
                    value={progress && progress.total > 0 ? progress.downloaded / progress.total : null}
                    label={
                      progress?.stage === "extracting" || progress?.stage === "checking"
                        ? "Checking and unpacking…"
                        : progress
                          ? `Downloading… ${size(progress.downloaded)} of ${size(progress.total)}`
                          : "Starting…"
                    }
                  />
                </div>
              )}
              {confirm === m.id && (
                <div role="alertdialog" aria-label="Remove model" className="mt-3 flex flex-wrap items-center gap-2 rounded-lg border border-danger p-3 text-sm">
                  <p className="flex-1">
                    Remove this model to free {size(m.sizeBytes)}? {m.id === "speech" ? "You can't record until it's downloaded again." : "You can download it again later."}
                  </p>
                  <Button onClick={() => setConfirm(null)}>Keep</Button>
                  <Button variant="danger" onClick={() => remove(m.id)}>Remove</Button>
                </div>
              )}
              <p className="mt-1 flex items-center gap-1 break-all font-mono text-[11px] text-muted">
                <FolderOpen className="size-3 shrink-0" aria-hidden />{m.location}
              </p>
            </li>
          ))}
        </ul>
      )}
    </Card>
  );
}
