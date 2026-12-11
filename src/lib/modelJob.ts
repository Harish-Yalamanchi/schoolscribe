// The summary model's current job (writing, rewriting or translating a meeting's minutes), kept outside
// the meeting page so it survives opening another meeting and coming back. The model runs one job at a
// time, so there is at most one running; finished results wait here until their meeting is shown again.
import { useSyncExternalStore } from "react";
import { api, events, type SummaryProgress } from "../api";

export type JobKind = "summary" | "rewrite";

export interface ModelJob {
  kind: JobKind;
  meetingId: string;
  /** For rewrites: "shorten", "formal", "clarity" or "translate". */
  tool?: string;
  /** For translations: the language id. */
  language?: string;
  /** For rewrites: the text being rewritten, shown (locked) while it runs. */
  source?: string;
  startedAt: number;
  progress: SummaryProgress | null;
  /** Cancel was pressed; the model stops at its next check (a few seconds at most). */
  stopping?: boolean;
}

export type JobResult = { job: ModelJob; ok: true; text: string } | { job: ModelJob; ok: false; error: unknown };

let running: ModelJob | null = null;
const finished = new Map<string, JobResult>();
const listeners = new Set<() => void>();
let version = 0;

function changed() {
  version += 1;
  listeners.forEach((l) => l());
}

let listening = false;
function listenOnce() {
  if (listening) return;
  listening = true;
  void events.onSummaryProgress((p) => {
    if (!running) return;
    running = { ...running, progress: p };
    changed();
  });
}

/** Starts a job unless one is running. Its result is kept for `job.meetingId` until `takeResult`. */
export function startJob(job: Omit<ModelJob, "startedAt" | "progress">, work: () => Promise<string>): boolean {
  listenOnce();
  if (running) return false;
  const started: ModelJob = { ...job, startedAt: Date.now(), progress: null };
  running = started;
  finished.delete(job.meetingId);
  changed();
  work().then(
    (text) => finished.set(job.meetingId, { job: started, ok: true, text }),
    (error) => finished.set(job.meetingId, { job: started, ok: false, error }),
  ).finally(() => {
    running = null;
    changed();
  });
  return true;
}

/** The finished result for this meeting, removed from the store (null if there is none). */
export function takeResult(meetingId: string): JobResult | null {
  const r = finished.get(meetingId) ?? null;
  if (r) finished.delete(meetingId);
  return r;
}

/** Asks the model to stop. Nothing is saved: the summary or text stays as it was. */
export function stopJob() {
  if (!running || running.stopping) return;
  running = { ...running, stopping: true };
  changed();
  void api.cancelSummary();
}

/** The error of a job stopped with Cancel (sa_summary::CANCELLED). */
export function wasStopped(error: unknown): boolean {
  return String(error).includes("Stopped. Nothing was changed.");
}

export function runningJob(): ModelJob | null {
  return running;
}

const subscribe = (l: () => void) => {
  listenOnce();
  listeners.add(l);
  return () => listeners.delete(l);
};

/** Re-renders when the job changes. Returns the running job (for any meeting) and whether this meeting has
 * a result waiting. */
export function useModelJob(meetingId: string): { job: ModelJob | null; mine: ModelJob | null; resultWaiting: boolean } {
  useSyncExternalStore(subscribe, () => version);
  const mine = running && running.meetingId === meetingId ? running : null;
  return { job: running, mine, resultWaiting: finished.has(meetingId) };
}

