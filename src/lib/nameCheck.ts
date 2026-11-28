// Parent/carer email name check. Pure logic (no React), unit-tested in nameCheck.test.ts.
//
// Goal: stop a parent email from naming another pupil by mistake. It is strict on purpose: it
// flags anything that could be a name, and the teacher approves each flag. It is a safety net
// against slips, not a guarantee: a name typed in lower case that never appeared in the meeting
// can't be recognised.
//
// Rules (a "token" is a run of Unicode letters, with ' ’ - inside):
//  title      — the word after Mr/Mrs/Ms/Miss/Mx/Dr (with or without ".")        never allow-listable
//  known      — a name from this meeting (speakers, capitalised words in the     never allow-listable
//               transcript/minutes), any case, also with 's
//  month      — April/May/June/August… (also names) unless used as a date
//  capital    — a capitalised word mid-sentence that isn't a known school word
//  start      — a capitalised word starting a sentence that isn't a common word
//  caps       — an ALL-CAPS word that isn't a known school term
//  number     — a number that isn't in the ticked points (advisory, doesn't block)
// The child's own name (each part, any case) is never flagged.

export type Reason = "title" | "known" | "month" | "capital" | "start" | "caps" | "number";

export interface Flag {
  /** The word as written. */
  word: string;
  /** Position in the text. */
  index: number;
  reason: Reason;
  /** Approving a flag approves every flag with the same key (the same word, any rule). */
  key: string;
  /** Must be approved before the email can be copied. */
  blocking: boolean;
}

export interface CheckInput {
  text: string;
  childName: string;
  /** Names seen in this meeting (see knownNamesFrom). */
  knownNames: string[];
  /** Words the teacher chose to always allow (school terms). Never overrides title/known. */
  allow: string[];
  /** The ticked points (numbers that appear in them aren't flagged). */
  points: string[];
}

const TITLES = new Set(["mr", "mrs", "ms", "miss", "mx", "dr", "sir", "madam", "mister", "master", "prof"]);

/** Months that are also common first names. */
const NAME_MONTHS = new Set(["april", "may", "june", "july", "august", "january"]);
const MONTHS = new Set([
  "january", "february", "march", "april", "may", "june", "july", "august", "september", "october", "november", "december",
  "jan", "feb", "mar", "apr", "jun", "jul", "aug", "sep", "sept", "oct", "nov", "dec",
]);
const DATE_WORDS = new Set(["in", "of", "on", "since", "until", "till", "by", "from", "before", "after", "during", "early", "late", "mid", "this", "next", "last", "every", "throughout"]);
const PRONOUNS = new Set(["i", "we", "you", "he", "she", "they", "it"]);

// Words that are fine with a capital letter anywhere: days, non-name months, school words,
// Australian curriculum/admin/platform terms, email furniture.
const SCHOOL = `
monday tuesday wednesday thursday friday saturday sunday mon tue tues wed thu thur thurs fri sat sun
february march september october november december feb mar sep sept oct nov dec
term semester week year years prep kindy kindergarten reception foundation stage grade class classes
english maths mathematics math science history geography art arts music drama dance pe pdhpe hpe health
physical education languages language french japanese italian indonesian chinese mandarin spanish german
technologies technology digital design civics citizenship economics business religion religious
numeracy literacy reading writing spelling phonics wellbeing assessment report reports homework camp
excursion carnival assembly library canteen oshc office principal deputy assistant coordinator leader
leadership team school college primary secondary high junior senior campus department parent parents
carer carers guardian guardians family families student students teacher teachers staff dear kind regards
naplan acara vce vcal hsc qce wace sace tce atar olna pat icas eal eald ead vet stem steam hass lote
iep ilp plp ncd nccd sso slso lso esso rff kla p&c p&f pbl pbs sel nap ib ap ib dp
compass sentral seesaw xuno daymap seqta canvas google microsoft teams onenote outlook word excel
powerpoint zoom webex classroom mathletics reading-eggs literacy-planet sora clickview edrolo
australia australian victorian nsw queensland qld tasmania wa sa nt act aboriginal torres strait islander
anzac christmas easter ramadan eid diwali lunar naidoc reconciliation
ok okay i tbc tba asap fyi n/a am pm
`;

// Common words that often start a sentence in an email (and are not names).
const STARTERS = `
a about above according actually after afterwards again all also although always an and another any anything
are as at attached because before being below best both but by can could currently dear did do does doing
during each either even every everyone everything first following for from further good great had has have
having he hello her here hi his how however i if in including is it its just kind last lastly let looking
many may maybe meanwhile might more moreover most my next no not nothing now of on once one only or other
otherwise our over overall please plus regarding regards since so some something sometimes soon still such
thank thanks that the their them then there therefore these they this those though through thursday to today
together tomorrow unfortunately until up we well were what when where whether which while who why will with
within without would yes yesterday yet you your yours sincerely warm cheers apologies sorry fortunately
hopefully additionally finally firstly secondly thirdly recently overall currently importantly also
our ours us note notes action actions decision decisions agreed agreement update updates reminder follow
following summary minutes meeting meetings goal goals target targets plan plans support next steps step
progress concern concerns strength strengths area areas focus feedback attendance behaviour behavior
learning work works working results result session sessions time times date dates day days lunch recess
ask call contact see check remember keep make try bring send enjoy welcome congratulations well just
great unfortunately happily sadly luckily she her him they it's we're we'll i'm i'll i've there's that's
`;

// Everyday words that are also first names AND common in lower case in school emails: a known name
// like this only counts when capitalised. Kept short on purpose (rarer ones like "ruby" always count).
const NAME_WORDS = `
will may can mark bill hope joy rose grant chase drew guy frank max sunny summer autumn spring art star
faith patience rich bob sue pat
`;

const SCHOOL_SET = wordSet(SCHOOL);
const NAME_WORD_SET = wordSet(NAME_WORDS);
const STARTER_SET = wordSet(STARTERS);

function wordSet(s: string): Set<string> {
  return new Set(s.split(/\s+/).filter(Boolean).map(norm));
}

/** Unicode-normalised, lower-cased, without a possessive 's / ’s. */
export function norm(w: string): string {
  return w.normalize("NFC").toLocaleLowerCase().replace(/['’]s$/u, "").replace(/['’]$/u, "");
}

const TOKEN = /[\p{L}\p{M}](?:[\p{L}\p{M}'’-]*[\p{L}\p{M}])?(?:['’]s)?/gu;

interface Token {
  word: string;
  index: number;
  start: boolean; // starts a sentence
}

function isUpperFirst(w: string): boolean {
  const c = w.charAt(0);
  return c !== c.toLocaleLowerCase() && c === c.toLocaleUpperCase();
}

function isAllCaps(w: string): boolean {
  const letters = w.replace(/[^\p{L}]/gu, "");
  return letters.length >= 2 && letters === letters.toLocaleUpperCase() && letters !== letters.toLocaleLowerCase();
}

export function tokens(text: string): Token[] {
  const out: Token[] = [];
  for (const m of text.matchAll(TOKEN)) {
    const index = m.index ?? 0;
    // Sentence start: only spaces, quotes, brackets, bullets or digits since . ! ? : ; newline or the start.
    let i = index - 1;
    while (i >= 0 && /[\s"“”'‘’([{\-–—•*\d)]/u.test(text[i]) && text[i] !== "\n") i--;
    const start = i < 0 || /[.!?:;\n]/u.test(text[i]);
    out.push({ word: m[0], index, start });
  }
  return out;
}

/** Candidate names from the meeting: speaker names and capitalised words mid-sentence in the
 *  transcript/minutes that aren't school words or common words. */
export function knownNamesFrom(texts: string[], speakers: string[]): string[] {
  const names = new Set<string>();
  for (const s of speakers) {
    if (!s || s === "You" || s === "Others" || /^Speaker \d+$/.test(s)) continue;
    for (const t of tokens(s)) {
      const n = norm(t.word);
      names.add(n);
      for (const part of n.split("-")) if (part.length > 1) names.add(part);
    }
  }
  // Words that also appear in lower case somewhere are ordinary words ("Reading is…" / "reading").
  const lower = new Set<string>();
  for (const text of texts) for (const t of tokens(text)) if (!isUpperFirst(t.word)) lower.add(norm(t.word));
  for (const text of texts) {
    const ts = tokens(text);
    ts.forEach((t, k) => {
      const n = norm(t.word);
      if (!isUpperFirst(t.word) || TITLES.has(n)) return;
      const afterTitle = k > 0 && TITLES.has(norm(ts[k - 1].word));
      // "April said…" is a name; "in April" / "3 June" is a date.
      const nameMonth = NAME_MONTHS.has(n) && !isDateContext(ts, k, text);
      if (!afterTitle && !nameMonth && (SCHOOL_SET.has(n) || MONTHS.has(n))) return;
      const startOnlyName = t.start && !STARTER_SET.has(n) && !lower.has(n);
      if (afterTitle || nameMonth || startOnlyName || (!t.start && !STARTER_SET.has(n))) {
        names.add(n);
        // "Lily-May" → also "lily" and "may", so either part alone is caught.
        for (const part of n.split("-")) if (part.length > 1) names.add(part);
      }
    });
  }
  return [...names].filter((n) => n.length > 1).sort();
}

function childParts(child: string): Set<string> {
  return new Set(tokens(child).map((t) => norm(t.word)));
}

function isDateContext(ts: Token[], k: number, text: string): boolean {
  const prev = k > 0 ? norm(ts[k - 1].word) : "";
  const next = k + 1 < ts.length ? norm(ts[k + 1].word) : "";
  const t = ts[k];
  const after = text.slice(t.index + t.word.length, t.index + t.word.length + 10);
  const before = text.slice(Math.max(0, t.index - 6), t.index);
  if (/^\s*[.,:;(]?\s*\d{1,4}/.test(after) || /\b\d{1,2}(st|nd|rd|th)?\s*(of\s*)?$/i.test(before)) return true;
  if (!t.start && DATE_WORDS.has(prev)) return true;
  // "May we…", "May I…": the verb, not a name.
  if (ts[k].start && PRONOUNS.has(next)) return true;
  return false;
}

export function checkNames(input: CheckInput): Flag[] {
  const { text } = input;
  const child = childParts(input.childName);
  const known = new Set(input.knownNames.map(norm).filter((n) => !child.has(n)));
  const allow = new Set(input.allow.map(norm));
  const ts = tokens(text);
  const flags: Flag[] = [];
  const add = (t: Token, reason: Reason, blocking = true) =>
    flags.push({ word: t.word, index: t.index, reason, key: `name:${norm(t.word)}`, blocking });

  ts.forEach((t, k) => {
    const n = norm(t.word);
    if (child.has(n)) return;
    // Hyphenated names: check each part too ("Mary-Jane").
    const parts = n.split("-").filter(Boolean);
    const upper = isUpperFirst(t.word);
    // Any case: "mr. smith" is still a title + name.
    const prevTitle = k > 0 && TITLES.has(norm(ts[k - 1].word));

    if (prevTitle && (upper || !STARTER_SET.has(n))) return add(t, "title");
    const knownHit = parts.some((p) => known.has(p)) || known.has(n);
    // A known name that is also an everyday word ("Will", "Grace") only counts when capitalised.
    if (knownHit && (upper || !(STARTER_SET.has(n) || SCHOOL_SET.has(n) || NAME_WORD_SET.has(n)))) return add(t, "known");
    if (TITLES.has(n)) return; // the title itself
    if (allow.has(n)) return;
    if (NAME_MONTHS.has(n) && upper) {
      if (!isDateContext(ts, k, text)) add(t, "month");
      return;
    }
    if (isAllCaps(t.word)) {
      if (!SCHOOL_SET.has(n) && !STARTER_SET.has(n) && !MONTHS.has(n)) add(t, "caps");
      return;
    }
    if (!upper) return;
    if (SCHOOL_SET.has(n) || MONTHS.has(n) || parts.every((p) => SCHOOL_SET.has(p))) return;
    if (t.start) {
      if (!STARTER_SET.has(n)) add(t, "start");
    } else {
      add(t, "capital");
    }
  });

  // Numbers not in the ticked points (advisory: the model may have invented a date or time).
  const pointNumbers = new Set((input.points.join(" ").match(/\d+/g) ?? []));
  for (const m of text.matchAll(/\d+/g)) {
    if (!pointNumbers.has(m[0])) {
      flags.push({ word: m[0], index: m.index ?? 0, reason: "number", key: `number:${m[0]}`, blocking: false });
    }
  }
  return flags.sort((a, b) => a.index - b.index);
}

/** Unique blocking keys still waiting for approval. */
export function unapproved(flags: Flag[], approved: ReadonlySet<string>): string[] {
  return [...new Set(flags.filter((f) => f.blocking && !approved.has(f.key)).map((f) => f.key))];
}

export const REASON_TEXT: Record<Reason, string> = {
  title: "follows Mr/Ms/Dr — a person's name",
  known: "a name from this meeting",
  month: "a month that is also a name",
  capital: "capitalised — could be a name",
  start: "starts a sentence — could be a name",
  caps: "in capitals — could be a name",
  number: "number not in your ticked points — check it",
};

/** Allow-listing is offered only for rules a school word can trigger. */
export function canAlwaysAllow(r: Reason): boolean {
  return r === "capital" || r === "start" || r === "caps" || r === "month";
}
