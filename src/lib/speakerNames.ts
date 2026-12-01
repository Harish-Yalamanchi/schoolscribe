// Suggests real names for "Speaker 1", "Speaker 2", "Others" from what was said in the meeting
// (pure; unit-tested in speakerNames.test.ts). Suggestions are only offered, never applied.
//
// Evidence, strongest first:
//  - the speaker introduces themselves: "I'm Priya", "my name is Priya", "this is Priya", "Priya here";
//  - someone addresses a person by name ("Thanks, Priya", "Priya, what do you think?", "…, Priya?")
//    and the next line is said by a different speaker.
// A suggestion needs an introduction or two separate address clues, and one name is never
// suggested for two speakers.

export interface Line {
  speaker: string | null;
  text: string;
  startMs: number;
}

export interface NameHint {
  speaker: string;
  name: string;
  /** The line that gave the clue (shown as the reason). */
  evidence: string;
}

const INTRO_SCORE = 3;
const ADDRESS_SCORE = 1;
const MIN_SCORE = 2;

/** Capitalised words that are not names (sentence starts, fillers, calendar words…). */
const NOT_NAMES = new Set(
  (
    "okay ok yes yeah no so well right thanks thank sorry look now alright great good sure hi hello hey also and but then next " +
    "first actually anyway everyone everybody guys team all folks morning afternoon evening just going not here there " +
    "happy glad back done ready fine afraid sure really very still also only new year term week today tomorrow yesterday " +
    "monday tuesday wednesday thursday friday saturday sunday january february march april may june july august " +
    "september october november december i you we they he she it this that what who how why when where which " +
    "mr mrs ms miss dr sir madam the a an please maybe absolutely exactly perfect cool lovely brilliant"
  ).split(" "),
);
const TITLES = new Set(["mr", "mrs", "ms", "miss", "dr"]);

/** "Priya", "Mrs Lee", "Sam Taylor": capitalised words, not common words. */
function asName(words: string[]): string | null {
  const clean = words.map((w) => w.replace(/[^\p{L}'-]/gu, "")).filter(Boolean);
  if (clean.length === 0) return null;
  // "This is Friday's agenda": a possessive is never the name being given.
  if (/'s$/i.test(clean[0]) || (clean[1] && /'s$/i.test(clean[1]))) return null;
  const isCap = (w: string) => /^\p{Lu}[\p{Ll}'-]{1,19}$/u.test(w);
  const first = clean[0];
  if (TITLES.has(first.toLowerCase().replace(".", "")) && clean[1] && isCap(clean[1]) && !NOT_NAMES.has(clean[1].toLowerCase())) {
    return `${first.replace(".", "")} ${clean[1]}`;
  }
  if (!isCap(first) || NOT_NAMES.has(first.toLowerCase())) return null;
  if (clean[1] && isCap(clean[1]) && !NOT_NAMES.has(clean[1].toLowerCase())) return `${first} ${clean[1]}`;
  return first;
}

function after(text: string, re: RegExp): string | null {
  const m = text.match(re);
  return m ? asName(m[1].trim().split(/\s+/).slice(0, 2)) : null;
}

/** A name the line's speaker gives for themselves. */
export function introducedName(text: string): string | null {
  return (
    after(text, /\b(?:I'm|I am|[Mm]y name is|[Mm]y name's|[Tt]his is|[Ii]t's)\s+((?:(?:Mr|Mrs|Ms|Miss|Dr)\.?\s+)?\p{Lu}[\p{L}'-]+(?:\s+\p{Lu}[\p{L}'-]+)?)/u) ??
    after(text, /^(?:[Hh]i|[Hh]ello|[Hh]ey|[Mm]orning)?[,\s]*(\p{Lu}[\p{L}'-]+)\s+here\b/u)
  );
}

/** A person the line speaks to by name. */
export function addressedName(text: string): string | null {
  const t = text.trim();
  return (
    after(t, /\b(?:[Tt]hanks|[Tt]hank you|[Cc]heers|[Oo]ver to you|[Gg]o ahead|[Ww]elcome|[Hh]i|[Hh]ello|[Mm]orning),?\s+((?:(?:Mr|Mrs|Ms|Miss|Dr)\.?\s+)?\p{Lu}[\p{L}'-]+)/u) ??
    after(t, /,\s*((?:(?:Mr|Mrs|Ms|Miss|Dr)\.?\s+)?\p{Lu}[\p{L}'-]+)\s*\?$/u) ??
    after(t, /(?:^|[.!?]\s+)(\p{Lu}[\p{L}'-]+),\s+(?:can|could|would|do|did|what|how|are|is|will)\b/u)
  );
}

/** Generic labels that a real name could replace. */
export function isGeneric(speaker: string): boolean {
  return speaker === "Others" || /^Speaker \d+$/.test(speaker);
}

export function suggestNames(lines: Line[]): NameHint[] {
  // speaker → name → { score, evidence }
  const votes = new Map<string, Map<string, { score: number; evidence: string; addressLines: Set<number> }>>();
  const vote = (speaker: string, name: string, score: number, evidence: string, lineIdx?: number) => {
    const byName = votes.get(speaker) ?? new Map();
    votes.set(speaker, byName);
    const v = byName.get(name) ?? { score: 0, evidence, addressLines: new Set<number>() };
    if (lineIdx !== undefined) {
      if (v.addressLines.has(lineIdx)) return;
      v.addressLines.add(lineIdx);
    }
    if (score > ADDRESS_SCORE && v.score < INTRO_SCORE) v.evidence = evidence;
    v.score += score;
    byName.set(name, v);
  };
  const known = new Set(lines.map((l) => l.speaker).filter((s): s is string => !!s && !isGeneric(s) && s !== "You"));

  lines.forEach((l, i) => {
    if (!l.speaker) return;
    const own = introducedName(l.text);
    if (own && isGeneric(l.speaker)) vote(l.speaker, own, INTRO_SCORE, l.text);
    const to = addressedName(l.text);
    if (to && to !== own) {
      const next = lines.slice(i + 1).find((n) => n.speaker && n.speaker !== l.speaker);
      if (next?.speaker && isGeneric(next.speaker)) vote(next.speaker, to, ADDRESS_SCORE, l.text, i);
    }
  });

  const candidates: Array<NameHint & { score: number }> = [];
  for (const [speaker, byName] of votes) {
    const best = [...byName.entries()].sort((a, b) => b[1].score - a[1].score)[0];
    if (!best) continue;
    const [name, v] = best;
    if (v.score >= MIN_SCORE && !known.has(name)) candidates.push({ speaker, name, evidence: v.evidence, score: v.score });
  }
  // One name, one speaker: the best-supported claim wins.
  candidates.sort((a, b) => b.score - a.score);
  const used = new Set<string>();
  const out: NameHint[] = [];
  for (const c of candidates) {
    if (used.has(c.name)) continue;
    used.add(c.name);
    out.push({ speaker: c.speaker, name: c.name, evidence: c.evidence });
  }
  return out;
}
