// Pure formatting helpers (no DOM / Tauri access) so they are easy to unit test.

const pad2 = (n: number) => String(n).padStart(2, "0");

/** 65_000 -> "01:05"; 3_725_000 -> "1:02:05". Negative / NaN -> "00:00". */
export function formatClock(ms: number): string {
  const total = Number.isFinite(ms) && ms > 0 ? Math.floor(ms / 1000) : 0;
  const h = Math.floor(total / 3600);
  const m = Math.floor((total % 3600) / 60);
  const s = total % 60;
  return h > 0 ? `${h}:${pad2(m)}:${pad2(s)}` : `${pad2(m)}:${pad2(s)}`;
}

/** Transcript line prefix: "[01:05]". */
export function formatStamp(ms: number): string {
  return `[${formatClock(ms)}]`;
}

/** Human duration: "45 s", "12 min", "1 h 05 min". null -> "—". */
export function formatDuration(ms: number | null | undefined): string {
  if (ms == null || !Number.isFinite(ms) || ms < 0) return "—";
  const total = Math.round(ms / 1000);
  if (total < 60) return `${total} s`;
  const h = Math.floor(total / 3600);
  const m = Math.floor((total % 3600) / 60);
  if (h > 0) return `${h} h ${pad2(m)} min`;
  return `${m} min`;
}

/** "27 Nov 2026, 14:05" in the user's locale; falls back to the raw string. */
export function formatDateTime(iso: string, locale?: string): string {
  const d = new Date(iso);
  if (Number.isNaN(d.getTime())) return iso;
  return d.toLocaleString(locale, {
    day: "numeric",
    month: "short",
    year: "numeric",
    hour: "2-digit",
    minute: "2-digit",
  });
}

/** 487_211_443 -> "465 MB"; 1536 -> "1.5 KB". */
export function formatBytes(bytes: number): string {
  if (!Number.isFinite(bytes) || bytes < 0) return "—";
  const units = ["B", "KB", "MB", "GB"];
  let v = bytes;
  let i = 0;
  while (v >= 1024 && i < units.length - 1) {
    v /= 1024;
    i++;
  }
  return `${v >= 100 || i === 0 ? Math.round(v) : v.toFixed(1)} ${units[i]}`;
}

/** Fraction 0..1 (clamped); total 0 -> 0. */
export function progressFraction(downloaded: number, total: number): number {
  if (!(total > 0)) return 0;
  return Math.min(1, Math.max(0, downloaded / total));
}

export function stageLabel(stage: string): string {
  switch (stage) {
    case "speech":
      return "Downloading speech model";
    case "vad":
      return "Downloading voice detector";
    case "extracting":
      return "Unpacking files";
    default:
      return "Preparing";
  }
}

/** Safe default filename for exports: "Staff meeting: 3/4" -> "Staff meeting 3-4.txt". */
export function exportFileName(title: string, ext: "txt" | "md"): string {
  const base =
    title
      .replace(/[\\/:*?"<>|]+/g, "-")
      .replace(/\s+/g, " ")
      .trim()
      .slice(0, 80) || "Meeting";
  return `${base}.${ext}`;
}

/** Turns an unknown thrown value (Tauri rejects with strings) into a short message. */
/** "Deletes 12 Dec" — the automatic-deletion date of a meeting. */
export function deletesOn(startedAt: string, days: number, locale?: string): string {
  const d = new Date(startedAt);
  if (Number.isNaN(d.getTime())) return "Deletes soon";
  d.setDate(d.getDate() + days);
  return `Deletes ${d.toLocaleDateString(locale, { day: "numeric", month: "short" })}`;
}

export function errorMessage(e: unknown, fallback = "Something went wrong. Please try again."): string {
  if (typeof e === "string" && e.trim()) return e;
  if (e instanceof Error && e.message) return e.message;
  return fallback;
}
