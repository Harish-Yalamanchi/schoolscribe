// Live transcript bookkeeping (pure functions, unit-tested in live.test.ts).
// Kept free of React and Tauri imports so node can test it.

export type Track = "mic" | "call";

export interface LiveLine {
  meetingId: string;
  startMs: number;
  endMs: number;
  text: string;
  speaker: string | null;
  track: Track;
}

export interface Draft {
  meetingId: string;
  track: Track;
  speaker: string | null;
  startMs: number;
  text: string;
}

export type Drafts = Partial<Record<Track, Draft>>;

/** Adds a finished line in time order. Mic lines can arrive a few seconds late (checked for
 *  speaker leak first), so a plain append would put them after later call lines. */
export function insertLine<T extends { startMs: number }>(lines: T[], line: T): T[] {
  let i = lines.length;
  while (i > 0 && lines[i - 1].startMs > line.startMs) i--;
  return [...lines.slice(0, i), line, ...lines.slice(i)];
}

/** Applies a draft event: empty text removes that track's draft. */
export function applyDraft(drafts: Drafts, d: Draft): Drafts {
  const next = { ...drafts };
  if (d.text.trim() === "") delete next[d.track];
  else next[d.track] = d;
  return next;
}

/** A finished line replaces the draft of its track. */
export function clearDraft(drafts: Drafts, track: Track): Drafts {
  if (!drafts[track]) return drafts;
  const next = { ...drafts };
  delete next[track];
  return next;
}

/** Drafts to show, oldest first. */
export function draftList(drafts: Drafts): Draft[] {
  return Object.values(drafts)
    .filter((d): d is Draft => !!d)
    .sort((a, b) => a.startMs - b.startMs);
}
