import { useEffect, useState } from "react";
import { Mic, X } from "lucide-react";
import { events, type MicHint } from "../api";
import { appList } from "../lib/mic";
import { useRecording } from "../lib/recording";
import { Button } from "./ui";

/** Asks, never acts: "Teams is using the microphone. Record this meeting?" when not recording, and
 *  "Teams stopped using the microphone. Stop recording?" while recording. */
export function MicHintBanner({ onSetUp, onStop }: { onSetUp: () => void; onStop: () => void }) {
  const { active, rec } = useRecording();
  const [hint, setHint] = useState<MicHint | null>(null);

  useEffect(() => {
    const un = events.onMicHint(setHint);
    return () => {
      un.then((f) => f()).catch(() => undefined);
    };
  }, []);

  // A started-hint is stale once recording; an ended-hint is stale once stopped.
  useEffect(() => {
    if (hint?.kind === "started" && active) setHint(null);
    if (hint?.kind === "ended" && !active) setHint(null);
  }, [active, hint]);

  if (!hint) return null;
  const apps = appList(hint.apps);
  const recording = rec.state === "recording" || rec.state === "paused";

  return (
    <div role="alert" className="flex flex-wrap items-center gap-3 border-b border-line bg-tint px-5 py-3 text-sm">
      <Mic className="size-5 shrink-0 text-primary" aria-hidden />
      {hint.kind === "started" ? (
        <>
          <p className="flex-1 font-medium">{apps} is using the microphone. Are you in a meeting you want to record?</p>
          <Button
            variant="primary"
            onClick={() => {
              setHint(null);
              onSetUp();
            }}
          >
            Set up recording
          </Button>
          <Button onClick={() => setHint(null)}>Not now</Button>
        </>
      ) : (
        <>
          <p className="flex-1 font-medium">
            {apps} stopped using the microphone. Has the call ended? The recording is still running.
          </p>
          <Button
            variant="danger"
            disabled={!recording}
            onClick={() => {
              setHint(null);
              onStop();
            }}
          >
            Stop recording
          </Button>
          <Button onClick={() => setHint(null)}>Keep recording</Button>
        </>
      )}
      <button onClick={() => setHint(null)} aria-label="Dismiss" className="rounded p-0.5 text-muted hover:text-ink">
        <X className="size-4" />
      </button>
    </div>
  );
}
