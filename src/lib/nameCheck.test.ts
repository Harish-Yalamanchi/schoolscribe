// Run: npm run test:ts  (compiles to a temp folder with tsc, then node --test)
import { test } from "node:test";
import assert from "node:assert/strict";
import { checkNames, knownNamesFrom, unapproved, type CheckInput } from "./nameCheck.js";

const base: CheckInput = { text: "", childName: "Mia", knownNames: [], allow: [], points: [] };
const words = (i: Partial<CheckInput>) => checkNames({ ...base, ...i }).filter((f) => f.blocking).map((f) => `${f.reason}:${f.word}`);

test("the child's own name is fine, any case and possessive", () => {
  assert.deepEqual(words({ text: "Mia did well. mia's reading improved. MIA tried hard." }), []);
});

test("other pupils mid-sentence and at sentence start are flagged", () => {
  assert.deepEqual(words({ text: "Mia and Liam worked together. Noah helped." }), ["capital:Liam", "start:Noah"]);
});

test("titles flag the following name, with or without a dot", () => {
  assert.deepEqual(words({ text: "Please call Mr. Smith or Ms Lee." }), ["title:Smith", "title:Lee"]);
});

test("lower-case titles still flag the name, as a title (never allow-listable)", () => {
  assert.deepEqual(words({ text: "Please call mr. Smith or ms lee.", allow: ["smith", "lee"] }), ["title:Smith", "title:lee"]);
  assert.deepEqual(words({ text: "We miss you." }), [], "the verb 'miss' + an ordinary word is fine");
});

test("hyphenated names register each part; name-months from the meeting are known", () => {
  const knownNames = knownNamesFrom(["Lily-May read well. April said she likes maths. We start in May."], ["Jo-Anne"]);
  for (const n of ["lily-may", "lily", "may", "april", "jo-anne", "anne"]) assert.ok(knownNames.includes(n), n);
  assert.deepEqual(words({ text: "Mia sat with lily and anne.", knownNames }), ["known:lily", "known:anne"]);
});

test("given names are not hidden by the school word list", () => {
  assert.deepEqual(words({ text: "Mia helped Harmony and Victoria." }), ["capital:Harmony", "capital:Victoria"]);
});

test("all-caps names are flagged but school acronyms are not", () => {
  assert.deepEqual(words({ text: "Her NAPLAN and IEP results were shared with JACK." }), ["caps:JACK"]);
});

test("months that are names: dates are fine, names are not", () => {
  assert.deepEqual(words({ text: "We will meet on 3 June. In May we start. May said yes." }), ["month:May"]);
  assert.deepEqual(words({ text: "May I ask you to sign the form by 12 August?" }), []);
  assert.deepEqual(words({ text: "Thanks to April for her help." }), ["month:April"]);
  assert.deepEqual(words({ text: "Mia started in June,2024 and again May (3rd)." }), []);
});

test("known names from the meeting are caught in any case", () => {
  const knownNames = knownNamesFrom(["[00:01] Today we discussed Liam and Zoë's progress with Mr Patel."], ["Priya", "You", "Speaker 2"]);
  assert.ok(knownNames.includes("liam") && knownNames.includes("zoë") && knownNames.includes("priya") && knownNames.includes("patel"));
  assert.ok(!knownNames.includes("today"));
  assert.deepEqual(words({ text: "mia sat with liam and zoë's group.", knownNames }), ["known:liam", "known:zoë's"]);
});

test("Unicode names (accents, Māori macrons, non-Latin) are flagged", () => {
  assert.deepEqual(words({ text: "Mia sat next to Zoë, Ngāio and Αλέξης." }), ["capital:Zoë", "capital:Ngāio", "capital:Αλέξης"]);
});

test("hyphenated and apostrophe names", () => {
  assert.deepEqual(words({ text: "Mia worked with Mary-Jane and O'Brien." }), ["capital:Mary-Jane", "capital:O'Brien"]);
});

test("names only seen at the start of a sentence are still known names", () => {
  const knownNames = knownNamesFrom(["Liam was late. Reading is going well and reading logs help."], []);
  assert.ok(knownNames.includes("liam"));
  assert.ok(!knownNames.includes("reading"), "seen in lower case too, so an ordinary word");
  assert.deepEqual(words({ text: "mia and liam read together.", knownNames }), ["known:liam"]);
});

test("rarer word-names count in any case", () => {
  assert.deepEqual(words({ text: "Mia sat with ruby.", knownNames: ["ruby"] }), ["known:ruby"]);
});

test("a known name that is also a word only counts when capitalised", () => {
  const knownNames = ["will", "hope"];
  assert.deepEqual(words({ text: "We will meet again. Mia shows hope.", knownNames }), []);
  assert.deepEqual(words({ text: "Mia and Will met.", knownNames }), ["known:Will"]);
});

test("school words, greetings and sign-offs don't annoy", () => {
  const text = "Dear Parent/Carer,\n\nMia's Year 5 Maths and English reports are on Compass. Term 3 starts Monday.\n\nKind regards,\n[Your name]";
  assert.deepEqual(words({ text }), []);
});

test("teacher's always-allow list suppresses capital words but never titles or known names", () => {
  assert.deepEqual(words({ text: "Mia joined Scaffolded Reading.", allow: ["scaffolded"] }), []);
  assert.deepEqual(words({ text: "Ask Ms Lee.", allow: ["lee"] }), ["title:Lee"]);
  assert.deepEqual(words({ text: "Mia and liam met.", knownNames: ["liam"], allow: ["liam"] }), ["known:liam"]);
});

test("numbers not in the ticked points are advisory only", () => {
  const f = checkNames({ ...base, text: "Mia reads 15 minutes on 20 March.", points: ["Read 15 min a night"] });
  const nums = f.filter((x) => x.reason === "number");
  assert.deepEqual(nums.map((x) => x.word), ["20"]);
  assert.ok(nums.every((x) => !x.blocking));
});

test("unapproved lists each blocking key once", () => {
  const f = checkNames({ ...base, text: "Liam and Liam's friend Noah." });
  assert.deepEqual(unapproved(f, new Set()), ["name:liam", "name:noah"]);
  assert.deepEqual(unapproved(f, new Set(["name:liam"])), ["name:noah"]);
});
