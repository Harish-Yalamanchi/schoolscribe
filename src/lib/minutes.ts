/** Shown with every summary, and put in front of copied minutes nobody has edited. */
export const DRAFT_NOTICE = "Draft written by AI. It can make mistakes: check it against the transcript before you share it.";

/** A time at the end of a point ("… [12:34]" or "… [1:02:03]"), as the minutes are saved. */
export function splitStamp(text: string): { text: string; stamp: string | null; ms: number | null } {
  const m = text.match(/^(.*?)\s*\[((?:\d{1,2}:)?\d{1,2}:\d{2})\]\s*$/);
  if (!m) return { text, stamp: null, ms: null };
  const secs = m[2].split(":").reduce((acc, p) => acc * 60 + Number(p), 0);
  return { text: m[1], stamp: m[2], ms: secs * 1000 };
}
