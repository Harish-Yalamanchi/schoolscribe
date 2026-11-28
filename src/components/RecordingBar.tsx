import { Copy, Pause, Play, Square } from "lucide-react";
import { useToast } from "./Toast";
import { formatClock } from "../lib/format";
import { useRecording } from "../lib/recording";
import { Button } from "./ui";

/** Sticky bar shown on every view while a recording is in progress. */
export function RecordingBar({ onStop, noticeText }: { onStop: () => void; noticeText: string }) {
  const { rec, active, elapsedMs, pause, resume, busy } = useRecording();
  const toast = useToast();
  // For people who join late: paste the notice into the call chat again.
  const copyNotice = async () => {
    try {
      await navigator.clipboard.writeText(noticeText);
      toast.success("Notice copied. Paste it into the call chat for anyone who joined late.");
    } catch {
      toast.error("Couldn't copy the notice.");
    }
  };
  if (!active) return null;
  const paused = rec.state === "paused";
  const transitioning = rec.state === "starting" || rec.state === "stopping";

  return (
    <div
      role="status"
      className="sticky top-0 z-30 flex items-center gap-4 bg-danger px-5 py-2.5 text-on-danger shadow"
    >
      <span
        aria-hidden
        className={`size-3 shrink-0 rounded-full bg-on-danger ${paused || transitioning ? "" : "rec-dot"}`}
      />
      <span className="text-sm font-semibold">
        {paused ? "Paused — " : ""}Recording
      </span>
      <span className="font-mono text-sm tabular-nums" aria-label="Elapsed time">
        {formatClock(elapsedMs)}
      </span>
      <div className="ml-auto flex gap-2">
        <Button
          className="!bg-on-danger/15 !text-on-danger hover:!bg-on-danger/25"
          onClick={copyNotice}
          disabled={!noticeText}
          title="Copy the recording notice for people who joined late"
        >
          <Copy className="size-4" aria-hidden />
          Copy notice
        </Button>
        <Button
          className="!bg-on-danger/15 !text-on-danger hover:!bg-on-danger/25"
          disabled={busy || transitioning}
          onClick={paused ? resume : pause}
        >
          {paused ? <Play className="size-4" aria-hidden /> : <Pause className="size-4" aria-hidden />}
          {paused ? "Resume" : "Pause"}
        </Button>
        <Button className="!bg-on-danger !text-danger hover:!opacity-90" disabled={busy || transitioning} onClick={onStop}>
          <Square className="size-4" aria-hidden />
          Stop
        </Button>
      </div>
    </div>
  );
}
