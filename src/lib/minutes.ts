/** Shown with every summary, and put in front of copied minutes nobody has edited. */
export const DRAFT_NOTICE = "Draft written by AI. It can make mistakes: check it against the transcript before you share it.";

/** Sections shown apart from the minutes: "Also discussed" beside them, and "More detail" (older minutes) folded up. */
const APART: Record<string, "also" | "detail" | undefined> = {
  "Also discussed": "also",
  "More detail": "detail",
  // "Also discussed" in the languages minutes can be translated into (sa-summary languages.rs).
  "Également abordé": "also",
  "Discusso anche": "also",
  "También se habló de": "also",
  "Außerdem besprochen": "also",
  "Συζητήθηκαν επίσης": "also",
  "Cũng đã thảo luận": "also",
  "其他讨论": "also",
  "نوقش أيضًا": "also",
};

/** The minutes without those sections, and each one's text (null when there is none). */
export function splitMinutes(markdown: string): { main: string; also: string | null; detail: string | null } {
  const parts: Record<"main" | "also" | "detail", string[]> = { main: [], also: [], detail: [] };
  let at: keyof typeof parts = "main";
  for (const line of markdown.split("\n")) {
    const h = line.trim().match(/^##\s+(.*)$/);
    if (h) {
      at = APART[h[1].trim()] ?? "main";
      if (at !== "main") continue;
    }
    parts[at].push(line);
  }
  const text = (p: keyof typeof parts) => parts[p].join("\n").trim();
  return { main: text("main"), also: text("also") || null, detail: text("detail") || null };
}

/** A time at the end of a point ("… [12:34]" or "… [1:02:03]"), as minutes from 0.8 and 0.9 have them. */
export function splitStamp(text: string): { text: string; stamp: string | null; ms: number | null } {
  const m = text.match(/^(.*?)\s*\[((?:\d{1,2}:)?\d{1,2}:\d{2})\]\s*$/);
  if (!m) return { text, stamp: null, ms: null };
  const secs = m[2].split(":").reduce((acc, p) => acc * 60 + Number(p), 0);
  return { text: m[1], stamp: m[2], ms: secs * 1000 };
}
