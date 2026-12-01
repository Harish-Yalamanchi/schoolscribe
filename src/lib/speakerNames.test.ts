// Run: npm run test:ts
import { test } from "node:test";
import assert from "node:assert/strict";
import { addressedName, introducedName, suggestNames, type Line } from "./speakerNames.js";

let t = 0;
const l = (speaker: string | null, text: string): Line => ({ speaker, text, startMs: (t += 1000) });

test("finds self-introductions", () => {
  assert.equal(introducedName("Hi everyone, I'm Priya from the maths faculty."), "Priya");
  assert.equal(introducedName("My name is Sam Taylor."), "Sam Taylor");
  assert.equal(introducedName("Hello, this is Mrs Lee speaking."), "Mrs Lee");
  assert.equal(introducedName("Morning, Jordan here."), "Jordan");
  // Not names.
  assert.equal(introducedName("I'm Sorry, I missed that."), null);
  assert.equal(introducedName("I'm going to share my screen."), null);
  assert.equal(introducedName("This is Friday's agenda."), null);
});

test("finds people being addressed", () => {
  assert.equal(addressedName("Thanks, Priya."), "Priya");
  assert.equal(addressedName("What do you think, Sam?"), "Sam");
  assert.equal(addressedName("Jordan, can you take the minutes?"), "Jordan");
  assert.equal(addressedName("Over to you, Mr Brown."), "Mr Brown");
  assert.equal(addressedName("Okay, can we start?"), null);
  assert.equal(addressedName("Is that on Monday?"), null);
});

test("suggests names for generic speakers only, one name per speaker", () => {
  const lines = [
    l("You", "Good morning. Priya, could you start with the excursion?"),
    l("Speaker 1", "Sure. The bus is booked for Friday."),
    l("You", "Thanks, Sam. Anything else?"),
    l("Speaker 2", "Hi, I'm Sam, I can supervise."),
    l("You", "Great, thanks Priya."),
    l("Speaker 1", "No problem."),
  ];
  const hints = suggestNames(lines);
  assert.deepEqual(
    hints.map((h) => [h.speaker, h.name]).sort(),
    [
      ["Speaker 1", "Priya"],
      ["Speaker 2", "Sam"],
    ],
  );
  assert.ok(hints.find((h) => h.name === "Sam")!.evidence.includes("I'm Sam"));
});

test("one weak clue is not enough, and named speakers are left alone", () => {
  const lines = [l("You", "Thanks, Alex."), l("Speaker 1", "Okay."), l("Priya", "I'm Priya.")];
  assert.deepEqual(suggestNames(lines), []);
  // "Others" in a one-to-one call can be named too.
  assert.deepEqual(
    suggestNames([l("Others", "Hi, it's Dana from the office.")]).map((h) => [h.speaker, h.name]),
    [["Others", "Dana"]],
  );
});
