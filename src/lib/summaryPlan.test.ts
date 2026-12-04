// Run: npm run test:ts  (compiles to a temp folder with tsc, then node --test)
import { test } from "node:test";
import assert from "node:assert/strict";
import { estimateText, longMeetingNotice, remainingText } from "./summaryPlan.js";

const plan = (minutes: number, singlePass = true, largeContext = false) => ({
  transcriptTokens: 1000,
  singlePass,
  largeContext,
  seconds: minutes * 60,
  minutes,
});

test("estimate before and while running", () => {
  assert.equal(estimateText(plan(1)), "About a minute to write on this computer.");
  assert.equal(estimateText(plan(6)), "About 6 minutes to write on this computer.");
  assert.equal(estimateText(plan(6), 20), "About 6 minutes in total · under a minute so far.");
  assert.equal(estimateText(plan(6), 190), "About 6 minutes in total · 3 min so far.");
  assert.equal(estimateText(plan(6), 8 * 60), "Taking longer than expected (8 min so far) — still working.");
});

test("long-meeting notice only for long meetings", () => {
  assert.equal(longMeetingNotice(plan(2)), null);
  assert.match(longMeetingNotice(plan(7, true, true)) ?? "", /more memory.*about 7 minutes.*16 GB/);
  assert.match(longMeetingNotice(plan(12, false)) ?? "", /about 12 minutes\. You can keep using/);
  assert.doesNotMatch(longMeetingNotice(plan(12, false)) ?? "", /16 GB/);
});

test("time left from progress", () => {
  assert.equal(remainingText(0.01, 30), null, "too early to tell");
  assert.equal(remainingText(0.5, 2), null);
  assert.equal(remainingText(0.5, 300), "About 5 minutes left.");
  assert.equal(remainingText(0.5, 70), "About a minute left.");
  assert.equal(remainingText(0.9, 100), "Almost done.");
  assert.equal(remainingText(1, 100), null);
});
