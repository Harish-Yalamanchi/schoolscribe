import { useCallback, useEffect, useRef, useState, type ReactNode } from "react";
import { CircleCheck, CircleDashed, HardDrive, LoaderCircle, RefreshCw, ShieldCheck, TriangleAlert } from "lucide-react";
import { api, events, type SetupProgress, type SetupStatus, type SetupStep } from "../api";
import { errorMessage } from "../lib/format";
import { overallLine, sizeText } from "../lib/setupText";
import { Button, ProgressBar } from "./ui";

type Mode = "checking" | "running" | "space" | "error" | "done";

const ORDER: Record<string, number> = { speech: 0, writing: 1 };
const sleep = (ms: number) => new Promise((r) => setTimeout(r, ms));

/** Shows the app only once every required model is on this computer. Checked on every start, so a
 *  deleted model brings the setup screen back. There is deliberately no way to skip it. */
export function SetupGate({ children }: { children: ReactNode }) {
  const [state, setState] = useState<"checking" | "setup" | "ready">("checking");
  const [initial, setInitial] = useState<SetupStatus | null>(null);

  useEffect(() => {
    let alive = true;
    api
      .setupStatus()
      .then((s) => {
        if (!alive) return;
        setInitial(s);
        setState(s.ready ? "ready" : "setup");
      })
      .catch(() => alive && setState("setup"));
    return () => {
      alive = false;
    };
  }, []);

  if (state === "ready") return <>{children}</>;
  if (state === "checking") return <div className="h-full bg-bg" aria-busy="true" />;
  return <SetupScreen initial={initial} onReady={() => setState("ready")} />;
}

/** Full-window first-start setup: downloads the speech and writing models, with progress. */
export function SetupScreen({ initial, onReady }: { initial: SetupStatus | null; onReady: () => void }) {
  const [status, setStatus] = useState<SetupStatus | null>(initial);
  const [mode, setMode] = useState<Mode>("checking");
  const [progress, setProgress] = useState<SetupProgress | null>(null);
  const [error, setError] = useState<string | null>(null);
  const alive = useRef(true);
  const started = useRef(false);
  const readyRef = useRef(onReady);
  readyRef.current = onReady;

  useEffect(() => {
    alive.current = true;
    let un: (() => void) | undefined;
    events
      .onSetupProgress((p) => alive.current && setProgress(p))
      .then((u) => (alive.current ? (un = u) : u()))
      .catch(() => undefined);
    return () => {
      alive.current = false;
      un?.();
    };
  }, []);

  const check = async (): Promise<SetupStatus | null> => {
    try {
      const s = await api.setupStatus();
      if (alive.current) setStatus(s);
      return s;
    } catch {
      return null;
    }
  };

  /** Another run is already downloading (e.g. the window was reloaded): wait for it. */
  const waitWhileRunning = async () => {
    for (;;) {
      await sleep(2000);
      if (!alive.current) return;
      const s = await check();
      if (!s || !s.running) return;
    }
  };

  const go = useCallback(async () => {
    setError(null);
    setMode("checking");
    const s = await check();
    if (!alive.current) return;
    if (!s) {
      setError("SchoolScribe couldn't check its AI models. Please press Try again.");
      setMode("error");
      return;
    }
    if (s.ready) return finish();
    if (!s.enoughSpace) return setMode("space");

    setProgress(null);
    setMode("running");
    if (s.running) {
      await waitWhileRunning();
    } else {
      try {
        await api.runSetup();
      } catch (e) {
        const again = await check();
        if (again?.running) {
          await waitWhileRunning();
        } else {
          if (!alive.current) return;
          setError(errorMessage(e, "The download didn't finish. Check your internet connection and press Try again."));
          setMode(again && !again.enoughSpace ? "space" : "error");
          return;
        }
      }
    }
    const after = await check();
    if (!alive.current) return;
    if (after?.ready) return finish();
    setError("Something is still missing. Please press Try again; the download carries on where it stopped.");
    setMode("error");
    // eslint-disable-next-line react-hooks/exhaustive-deps
  }, []);

  const finish = () => {
    setMode("done");
    setTimeout(() => alive.current && readyRef.current(), 1500);
  };

  // Starts by itself (once, also under React's development double-mount).
  useEffect(() => {
    if (started.current) return;
    started.current = true;
    void go();
  }, [go]);

  const steps = status?.steps ?? [];
  const current = progress && mode === "running" ? steps.find((s) => s.id === progress.step) : undefined;
  const overallTotal = progress?.overallTotal ?? status?.bytesNeeded ?? 0;
  const overallDone = progress?.overallDone ?? 0;

  const liveText =
    mode === "checking"
      ? "Checking what's needed…"
      : mode === "done"
        ? "All set."
        : mode === "space"
          ? "Not enough free disk space."
          : mode === "error"
            ? "The download stopped."
            : current && progress
              ? `Step ${progress.stepIndex + 1} of ${progress.stepCount}: ${phaseText(progress, current)}`
              : "Starting the download…";

  return (
    <div
      role="dialog"
      aria-modal="true"
      aria-labelledby="setup-title"
      aria-describedby="setup-intro"
      className="fixed inset-0 z-50 flex items-center justify-center overflow-y-auto bg-bg p-6"
    >
      <div className="w-full max-w-xl space-y-6">
        <div className="flex items-center gap-4">
          <span className="flex size-14 shrink-0 items-center justify-center rounded-full bg-tint">
            <ShieldCheck className="size-7 text-primary" aria-hidden />
          </span>
          <div>
            <h1 id="setup-title" className="text-3xl font-bold">SchoolScribe</h1>
            <p id="setup-intro" className="mt-1 text-muted">
              Getting SchoolScribe ready. This one-time download lets everything run privately on this computer —
              nothing you record leaves it.
            </p>
          </div>
        </div>

        <p className="sr-only" aria-live="polite" aria-atomic="true">{liveText}</p>

        {mode === "done" ? (
          <div className="flex items-center gap-3 rounded-xl border border-line bg-surface p-5">
            <CircleCheck className="size-8 shrink-0 text-primary" aria-hidden />
            <div>
              <p className="text-lg font-semibold">All set</p>
              <p className="text-sm text-muted">Opening SchoolScribe…</p>
            </div>
          </div>
        ) : (
          <>
            <ol className="divide-y divide-line rounded-xl border border-line bg-surface">
              {steps.map((s) => (
                <StepRow key={s.id} step={s} state={stepState(s, progress, mode)} />
              ))}
            </ol>

            {mode === "space" && status && (
              <div role="alert" className="space-y-3 rounded-xl border border-line border-l-4 border-l-danger bg-surface p-5">
                <div className="flex items-start gap-3">
                  <HardDrive className="mt-0.5 size-5 shrink-0 text-danger" aria-hidden />
                  <div className="space-y-1 text-sm">
                    <p className="text-base font-semibold">Not enough free space</p>
                    <p>
                      SchoolScribe needs about {sizeText(status.diskNeeded)} free on this drive
                      {status.freeBytes != null ? `, and ${sizeText(status.freeBytes)} is free now` : ""}. Please free up
                      about <strong>{sizeText(status.shortfallBytes)}</strong> — for example by emptying the Recycle Bin or
                      deleting large files you no longer need — then check again.
                    </p>
                  </div>
                </div>
                <Button variant="primary" onClick={() => void go()}>
                  <RefreshCw className="size-4" aria-hidden />Check again
                </Button>
              </div>
            )}

            {mode === "error" && (
              <div className="space-y-3 rounded-xl border border-line border-l-4 border-l-danger bg-surface p-5">
                <div role="alert" className="flex items-start gap-3 text-sm">
                  <TriangleAlert className="mt-0.5 size-5 shrink-0 text-danger" aria-hidden />
                  <p className="break-words">{error}</p>
                </div>
                <Button variant="primary" onClick={() => void go()}>
                  <RefreshCw className="size-4" aria-hidden />Try again
                </Button>
              </div>
            )}

            {(mode === "running" || mode === "checking") && (
              <div className="space-y-4">
                <div className="space-y-1.5">
                  <div className="flex items-baseline justify-between gap-3 text-sm">
                    <span className="font-medium">Overall</span>
                    <span className="text-muted tabular-nums">
                      {mode === "running" ? overallLine(overallDone, overallTotal, progress?.bytesPerSec ?? null, progress?.secondsLeft ?? null) : "Checking…"}
                    </span>
                  </div>
                  <ProgressBar
                    value={mode === "running" && overallTotal > 0 ? Math.min(1, overallDone / overallTotal) : null}
                    label="Overall download progress"
                  />
                </div>
                {current && progress && (
                  <div className="space-y-1.5">
                    <p className="text-sm text-muted">{phaseText(progress, current)}</p>
                    <ProgressBar
                      value={progress.phase === "downloading" && progress.stepTotal > 0 ? progress.stepDone / progress.stepTotal : null}
                      label={`${current.name} progress`}
                    />
                  </div>
                )}
                <p className="text-xs text-muted">
                  Keep SchoolScribe open. If the connection drops, the download carries on where it stopped.
                </p>
              </div>
            )}
          </>
        )}
      </div>
    </div>
  );
}

type StepState = "done" | "active" | "waiting" | "failed";

function stepState(step: SetupStep, p: SetupProgress | null, mode: Mode): StepState {
  if (step.installed || mode === "done") return "done";
  if (!p) return "waiting";
  if (p.phase === "done" || ORDER[step.id] < ORDER[p.step]) return "done";
  if (p.step === step.id) return mode === "running" ? "active" : mode === "error" ? "failed" : "waiting";
  return "waiting";
}

function phaseText(p: SetupProgress, step: SetupStep): string {
  switch (p.phase) {
    case "unpacking":
      return `Unpacking ${step.name.toLowerCase()}…`;
    case "checking":
      return "Checking the download…";
    default:
      return `Downloading ${step.name.toLowerCase()} — ${sizeText(p.stepDone)} of ${sizeText(p.stepTotal)}`;
  }
}

function StepRow({ step, state }: { step: SetupStep; state: StepState }) {
  const icon =
    state === "done" ? (
      <CircleCheck className="size-5 text-primary" aria-hidden />
    ) : state === "active" ? (
      <LoaderCircle className="size-5 animate-spin text-primary" aria-hidden />
    ) : state === "failed" ? (
      <TriangleAlert className="size-5 text-danger" aria-hidden />
    ) : (
      <CircleDashed className="size-5 text-muted" aria-hidden />
    );
  const label = { done: "Ready", active: "Downloading", waiting: "Waiting", failed: "Stopped" }[state];
  return (
    <li className="flex items-center gap-3 p-4">
      {icon}
      <div className="min-w-0 flex-1">
        <p className="text-sm font-semibold">{step.name}</p>
        <p className="text-xs text-muted">
          {step.id === "speech" ? "Turns speech into text while you record" : "Writes minutes, email drafts and answers"} ·{" "}
          {sizeText(step.sizeBytes)}
        </p>
      </div>
      <span className={`text-xs font-medium ${state === "failed" ? "text-danger" : state === "done" ? "text-primary" : "text-muted"}`}>
        {label}
      </span>
    </li>
  );
}
