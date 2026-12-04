// Pure text helpers for the first-start setup screen (unit tested in setupText.test.ts).

/** 3_106_738_272 -> "3.1 GB"; 490_000_000 -> "490 MB" (decimal units, like the model sizes). */
export function sizeText(bytes: number): string {
  if (!Number.isFinite(bytes) || bytes < 0) return "—";
  if (bytes >= 1e9) return `${(bytes / 1e9).toFixed(1)} GB`;
  return `${Math.max(1, Math.round(bytes / 1e6))} MB`;
}

/** "1.2 of 3.6 GB" (both in GB so the numbers are easy to compare). */
export function doneOfTotal(done: number, total: number): string {
  const gb = (n: number) => (Math.max(0, n) / 1e9).toFixed(1);
  return `${gb(done)} of ${gb(total)} GB`;
}

/** 12_400_000 -> "12 MB/s"; 800_000 -> "0.8 MB/s"; null -> null. */
export function speedText(bytesPerSec: number | null): string | null {
  if (bytesPerSec == null || !Number.isFinite(bytesPerSec) || bytesPerSec <= 0) return null;
  const mb = bytesPerSec / 1e6;
  return `${mb >= 10 ? Math.round(mb) : mb.toFixed(1)} MB/s`;
}

/** "about 1 min left", "about 12 min left", "about 1 h 05 min left"; under a minute: "less than a minute left". */
export function timeLeftText(seconds: number | null): string | null {
  if (seconds == null || !Number.isFinite(seconds) || seconds < 0) return null;
  if (seconds < 60) return "less than a minute left";
  const mins = Math.round(seconds / 60);
  if (mins < 60) return `about ${mins} min left`;
  const h = Math.floor(mins / 60);
  return `about ${h} h ${String(mins % 60).padStart(2, "0")} min left`;
}

/** "1.2 of 3.6 GB · 12 MB/s · about 4 min left" (parts that aren't known yet are left out). */
export function overallLine(done: number, total: number, bytesPerSec: number | null, secondsLeft: number | null): string {
  return [doneOfTotal(done, total), speedText(bytesPerSec), timeLeftText(secondsLeft)].filter(Boolean).join(" · ");
}
