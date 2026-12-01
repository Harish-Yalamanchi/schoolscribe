// Splits an Ask answer into text and citation chips (pure; unit-tested in askText.test.ts).

export type AnswerPart = { kind: "text"; text: string } | { kind: "cite"; numbers: number[] };

/** "Booked [2]. Buses [1, 3]." → text, cite [2], text, cite [1,3], text. Only numbers in
 *  `valid` become chips; anything else in brackets stays as text. */
export function splitCitations(answer: string, valid: Set<number>): AnswerPart[] {
  const parts: AnswerPart[] = [];
  const re = /\[(\s*\d+\s*(?:[,;]\s*\d+\s*)*)\]/g;
  let last = 0;
  for (const m of answer.matchAll(re)) {
    const numbers = m[1]
      .split(/[,;]/)
      .map((x) => Number(x.trim()))
      .filter((n) => valid.has(n));
    if (numbers.length === 0) continue;
    const at = m.index ?? 0;
    if (at > last) parts.push({ kind: "text", text: answer.slice(last, at) });
    parts.push({ kind: "cite", numbers });
    last = at + m[0].length;
  }
  if (last < answer.length) parts.push({ kind: "text", text: answer.slice(last) });
  return parts;
}
