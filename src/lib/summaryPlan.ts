/** Same shape as api.ts SummaryPlan (kept here so this file has no app imports and can be unit-tested). */
interface SummaryPlan {
  singlePass: boolean;
  largeContext: boolean;
  minutes: number;
}

const mins = (n: number) => (n <= 1 ? "about a minute" : `about ${n} minutes`);

/** "About N minutes" for the summary panel, plus time so far while it runs. */
export function estimateText(plan: SummaryPlan, elapsedSec?: number): string {
  const total = mins(plan.minutes);
  const head = total.charAt(0).toUpperCase() + total.slice(1);
  if (elapsedSec === undefined) return `${head} to write on this computer.`;
  const sofar = Math.floor(elapsedSec / 60);
  const over = elapsedSec > plan.minutes * 60 + 60;
  if (over) return `Taking longer than expected (${sofar} min so far) — still working.`;
  return `${head} in total · ${sofar < 1 ? "under a minute" : `${sofar} min`} so far.`;
}

/** Long meetings: a plain note about memory and time. Null for ordinary meetings. */
export function longMeetingNotice(plan: SummaryPlan): string | null {
  if (plan.largeContext) {
    return `This is a long meeting, so the summary uses more memory and may take ${mins(plan.minutes)}. It works best on a PC with 16 GB of memory. You can keep using SchoolScribe while it runs.`;
  }
  if (!plan.singlePass || plan.minutes >= 8) {
    return `This is a long meeting, so the summary may take ${mins(plan.minutes)}. You can keep using SchoolScribe while it runs.`;
  }
  return null;
}

/** "About N min left" from how far the model is (0–1) and the time so far. Null until there's
 * enough to go on (the first few seconds, or under 3% done). */
export function remainingText(fraction: number, elapsedSec: number): string | null {
  if (!(fraction >= 0.03) || fraction >= 1 || elapsedSec < 5) return null;
  const left = (elapsedSec * (1 - fraction)) / fraction;
  if (left < 45) return "Almost done.";
  const m = Math.round(left / 60);
  return m <= 1 ? "About a minute left." : `About ${m} minutes left.`;
}
