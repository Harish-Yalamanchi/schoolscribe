// Run: npm run test:ts  (compiles to a temp folder with tsc, then node --test)
import { test } from "node:test";
import assert from "node:assert/strict";
import { splitStamp } from "./minutes.js";

test("times at the end of a point become links", () => {
  assert.deepEqual(splitStamp("**Bus** — Friday. [12:34]"), { text: "**Bus** — Friday.", stamp: "12:34", ms: 754_000 });
  assert.deepEqual(splitStamp("Late item [1:02:03]"), { text: "Late item", stamp: "1:02:03", ms: 3_723_000 });
});

test("other brackets and times inside a sentence are left alone", () => {
  for (const t of ["Mia [Year 4]", "Meet at [9:30] sharp", "No time here", "[inaudible]"]) {
    assert.deepEqual(splitStamp(t), { text: t, stamp: null, ms: null });
  }
});
