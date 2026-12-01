// Run: npm run test:ts
import { test } from "node:test";
import assert from "node:assert/strict";
import { applyDraft, clearDraft, draftList, insertLine, type Draft } from "./live.js";
import { splitCitations } from "./askText.js";

const line = (startMs: number, text: string) => ({ startMs, text });

test("lines stay in time order when a mic line arrives late", () => {
  let lines = [line(0, "a"), line(5000, "c")];
  lines = insertLine(lines, line(3000, "b"));
  assert.deepEqual(lines.map((l) => l.text), ["a", "b", "c"]);
  lines = insertLine(lines, line(9000, "d"));
  assert.deepEqual(lines.map((l) => l.text), ["a", "b", "c", "d"]);
  // Same start: after the existing one.
  lines = insertLine(lines, line(5000, "c2"));
  assert.deepEqual(lines.map((l) => l.text), ["a", "b", "c", "c2", "d"]);
});

test("drafts: one per track, cleared by an empty draft or a finished line", () => {
  const d = (track: "mic" | "call", startMs: number, text: string): Draft => ({ meetingId: "m", track, speaker: null, startMs, text });
  let drafts = applyDraft({}, d("call", 2000, "so the plan"));
  drafts = applyDraft(drafts, d("mic", 1000, "I think"));
  drafts = applyDraft(drafts, d("call", 2000, "so the plan is"));
  assert.deepEqual(draftList(drafts).map((x) => x.text), ["I think", "so the plan is"]);
  drafts = clearDraft(drafts, "mic");
  assert.deepEqual(draftList(drafts).map((x) => x.text), ["so the plan is"]);
  drafts = applyDraft(drafts, d("call", 0, ""));
  assert.deepEqual(draftList(drafts), []);
  assert.equal(clearDraft(drafts, "mic"), drafts, "no change keeps the same object");
});

test("citations become chips only for real sources", () => {
  const parts = splitCitations("Booked [2]. Buses [1, 3]. Not [9]. Keep [this].", new Set([1, 2, 3]));
  assert.deepEqual(parts, [
    { kind: "text", text: "Booked " },
    { kind: "cite", numbers: [2] },
    { kind: "text", text: ". Buses " },
    { kind: "cite", numbers: [1, 3] },
    { kind: "text", text: ". Not [9]. Keep [this]." },
  ]);
  assert.deepEqual(splitCitations("No sources.", new Set()), [{ kind: "text", text: "No sources." }]);
});
