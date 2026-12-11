// Run: npm run test:ts  (compiles to a temp folder with tsc, then node --test)
import { test } from "node:test";
import assert from "node:assert/strict";
import { splitMinutes, splitStamp } from "./minutes.js";

test("times at the end of a point become links", () => {
  assert.deepEqual(splitStamp("**Bus** — Friday. [12:34]"), { text: "**Bus** — Friday.", stamp: "12:34", ms: 754_000 });
  assert.deepEqual(splitStamp("Late item [1:02:03]"), { text: "Late item", stamp: "1:02:03", ms: 3_723_000 });
});

test("other brackets and times inside a sentence are left alone", () => {
  for (const t of ["Mia [Year 4]", "Meet at [9:30] sharp", "No time here", "[inaudible]"]) {
    assert.deepEqual(splitStamp(t), { text: t, stamp: null, ms: null });
  }
});

test("Also discussed and More detail are split off, and everything after them stays", () => {
  const md = "## Key points\n- Bus\n\n## Also discussed\n- Hall\n\n## More detail\n### Hall\n- Painted\n\n## From your notes\n- ask Priya";
  assert.deepEqual(splitMinutes(md), { main: "## Key points\n- Bus\n\n## From your notes\n- ask Priya", also: "- Hall", detail: "### Hall\n- Painted" });
  assert.deepEqual(splitMinutes("## Key points\n- Bus"), { main: "## Key points\n- Bus", also: null, detail: null });
});

test("translated minutes still put the smaller topics beside them", () => {
  const md = "## Points clés\n- Bus\n\n## Également abordé\n- Salle\n\n## Vos notes\n- appeler Priya";
  assert.deepEqual(splitMinutes(md), { main: "## Points clés\n- Bus\n\n## Vos notes\n- appeler Priya", also: "- Salle", detail: null });
});
