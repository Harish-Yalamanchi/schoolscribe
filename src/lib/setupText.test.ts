// Run: npm run test:ts  (compiles to a temp folder with tsc, then node --test)
import { test } from "node:test";
import assert from "node:assert/strict";
import { doneOfTotal, overallLine, sizeText, speedText, timeLeftText } from "./setupText.js";

test("sizes", () => {
  assert.equal(sizeText(3_106_738_272), "3.1 GB");
  assert.equal(sizeText(487_855_297), "488 MB");
  assert.equal(sizeText(-1), "—");
  assert.equal(doneOfTotal(1_200_000_000, 3_594_593_569), "1.2 of 3.6 GB");
});

test("speed", () => {
  assert.equal(speedText(null), null);
  assert.equal(speedText(0), null);
  assert.equal(speedText(800_000), "0.8 MB/s");
  assert.equal(speedText(12_400_000), "12 MB/s");
});

test("time left", () => {
  assert.equal(timeLeftText(null), null);
  assert.equal(timeLeftText(30), "less than a minute left");
  assert.equal(timeLeftText(90), "about 2 min left");
  assert.equal(timeLeftText(3_900), "about 1 h 05 min left");
});

test("overall line leaves out unknown parts", () => {
  assert.equal(overallLine(0, 3_600_000_000, null, null), "0.0 of 3.6 GB");
  assert.equal(overallLine(1_200_000_000, 3_600_000_000, 10_000_000, 240), "1.2 of 3.6 GB · 10 MB/s · about 4 min left");
});
