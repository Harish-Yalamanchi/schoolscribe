import { Download, RefreshCw } from "lucide-react";
import { formatBytes, progressFraction, stageLabel } from "../lib/format";
import type { useModels } from "../lib/models";
import { Button, Card, ProgressBar } from "./ui";

type Models = ReturnType<typeof useModels>;

/** Download card (Record screen when the model is missing, Settings re-download). */
export function ModelDownloadCard({ models, reinstall = false }: { models: Models; reinstall?: boolean }) {
  const { status, progress, downloading, error, download } = models;
  const size = status ? formatBytes(status.downloadBytes) : "about 490 MB";
  const fraction = progress && progress.total > 0 ? progressFraction(progress.downloaded, progress.total) : null;

  return (
    <Card>
      {!reinstall && (
        <>
          <h2 className="text-lg font-semibold">One-time setup: download the speech model</h2>
          <p className="mt-2 max-w-prose text-sm text-muted">
            SchoolScribe turns speech into text on this computer, so nothing leaves your device. It needs a speech model
            (about {size}) that is downloaded once. After that, recording works offline.
          </p>
        </>
      )}
      <div className={reinstall ? "" : "mt-4"}>
        {downloading ? (
          <div className="space-y-2" aria-live="polite">
            <p className="text-sm font-medium">
              {progress ? stageLabel(progress.stage) : "Starting download"}
              {progress && progress.total > 0 && progress.stage !== "extracting"
                ? ` — ${formatBytes(progress.downloaded)} of ${formatBytes(progress.total)}`
                : ""}
            </p>
            <ProgressBar value={fraction} label="Download progress" />
          </div>
        ) : (
          <Button variant={reinstall ? "secondary" : "primary"} onClick={download}>
            {reinstall ? <RefreshCw className="size-4" aria-hidden /> : <Download className="size-4" aria-hidden />}
            {reinstall ? "Re-download speech model" : `Download (${size})`}
          </Button>
        )}
        {error && (
          <p role="alert" className="mt-3 text-sm text-danger">
            {error}
          </p>
        )}
      </div>
    </Card>
  );
}
