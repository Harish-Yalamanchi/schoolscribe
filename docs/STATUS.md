# SchoolScribe (formerly SummaryAI) — build status (1 Dec 2026)

**Renamed to SchoolScribe (1 Dec, owner's choice).** Every visible name changed (window, sidebar,
installer, Mac app, messages, README). Kept on purpose so nothing is lost or re-downloaded: app id
`com.summaryai.app` (data folder with models + database), `summaryai.db`, `~/summaryai-recordings`.
The packages and crates are now named `schoolscribe` too. Because the installer's product name changed, Windows sees SchoolScribe as a
new app: uninstall the old "SummaryAI" afterwards and leave "Delete the application data" unticked.
New private GitHub repo `Harish-Yalamanchi/schoolscribe` (main = this work); the old
`Harish-Yalamanchi/summaryai` repo is left as it was. Older sections below were updated to the new name too.
SchoolScribe 0.6.0 Windows installer: `summaryai-target/release/bundle/nsis/SchoolScribe_0.6.0_x64-setup.exe` (built
before the internal package rename; not yet installed). Mac: first GitHub run compiled and passed all Rust
tests on Apple Silicon (103), then stopped on a Tauri npm/Rust version mismatch; npm packages now pinned.
**Mac build works (1 Dec):** GitHub run 46565920667 built `SchoolScribe-mac-apple-silicon` (.dmg in a
17 MB zip, ad-hoc signed, not notarised) in 7 min, after two fixes: pinned Tauri npm packages and
linking clang's runtime (`build.rs`, needed by llama.cpp's Metal code). Not yet opened on a Mac.
**Release v0.6.0** (GitHub, private repo): `SchoolScribe_0.6.0_x64-setup.exe` (rebuilt from the renamed
code) + `SchoolScribe_0.6.0_aarch64.dmg`. README rewritten with download links and screenshots (sample
data); MIT `LICENSE` (Copyright 2026 Harish Yalamanchi) added — covers our code only.
**Repo polish (1 Dec):** description + 14 topics; README badges (version, platforms, licence, checks);
`CHANGELOG.md`, `CONTRIBUTING.md`, `SECURITY.md` (privacy design + private reporting), issue forms
(bug, feature; blank issues off) and a PR template; `docs/README.md` index; unused `public/logo.png`
removed. pnpm is the package manager (`packageManager: pnpm@9.15.9`, lockfile kept and in sync);
`test:ts` now runs inside `.tstest` (Node 20 and 22). New workflow `ci.yml` (Linux, ~25 s, every push/PR:
typecheck, UI tests, build) passes. The Mac workflow now uses the locked pnpm install and fails on Rust
test failures; it hasn't been re-run since that change.
**Mac microphone fix (1 Dec):** Tauri's hardened runtime (on by default) blocks the mic without the
`com.apple.security.device.audio-input` entitlement, which the first v0.6.0 .dmg lacked. Added
`src-tauri/Entitlements.plist`; rebuilt (run 46572744515, pnpm-locked install, Rust tests required — passed)
and replaced the .dmg on the v0.6.0 release. Checked by decompressing both .dmg images: entitlement
missing in the old one, present in the new one. Optional Developer ID signing + notarisation is wired
into the workflow (six GitHub secrets, `docs/MAC-SIGNING.md`); none set yet. README rewritten for
non-technical staff (download buttons, simple steps, technical details folded).
**Mac app signed + notarised (2 Dec):** Developer ID Application: Harish Yalamanchi (2XPM45SJN5), cert
valid to 31 Dec 2027, made on Windows with openssl (key + CSR in `%USERPROFILE%\schoolscribe-signing`,
not in git). Run 46775895502: "Notarizing Finished with status Accepted", ticket stapled; .dmg replaced
on the v0.6.0 release (17,097,408 bytes; contains the Developer ID signature and mic entitlement). Fixes
on the way: p12 password had a hidden CR from Windows openssl (regenerated as 32 hex chars, 3DES p12),
workflow strips CR/LF from secrets and pre-checks the cert with `security import`; APPLE_ID first held the
wrong value. No secret values in any build log (checked). Not yet opened on a real Mac.
**Better minutes from messy transcripts (2 Dec, not in an installer yet):** the model now reads a tidied
transcript (`sa-summary/src/prepare.rs`: filler-only lines dropped, one speaker's lines merged, no
timestamps; saved transcript unchanged); prompts say the transcript is machine-made and garbled lines
should be skipped; teacher's notes come first as the main source; long meetings: pass 1 = at most 8
factual bullets per section, and "Part N" labels are removed before the final pass; minutes at
temperature 0.2. Chat format checked against the GGUF's own Jinja template (matches). Real Gemma 4 E2B on a
messy sample with notes: "French bag" -> "French enrichment", misheard "equity budget" gone, input 22%
smaller, 67 s -> 36 s. Tried and rejected: pushier "Decisions" wording (model turned a suggestion into an
agreement) and a worked example (copy risk). Not done: Parakeet hotwords (unproven for this model), cloud
model option (owner rule). Long-meeting (chunked) path covered by unit tests only.
**LFM2-2.6B-Transcript tried and removed (2 Dec):** built as 0.6.2 (English minutes from Liquid AI's meeting
model, Gemma for French/emails/Ask); on the messy sample it was more detailed but less careful (kept a
mishearing, misread an ambiguous question). Owner chose to go back; reverted in commit 001074f.
**Staff-meeting prompt v3 (2 Dec):** each section now says what belongs in it: Overview = coverage +
outcomes; Key points = one bold topic per agenda item with days/dates/numbers/names; Decisions = agreed or
confirmed things incl. "X will …" (tasks stay in Action items), excluding "I think/maybe/should";
Follow-ups = unanswered, to check, deferred; note: "You" = recorder, "Speaker 3" is a voice not a name.
A title line before Overview is stripped. Real Gemma, messy sample, no notes: Decisions went from "none" to
both real commitments, key points grouped per topic, no lost action items, speaker mix-up gone; with notes:
similar quality to before plus grouping (one oddly worded decision). v1 and v2 tested on the way.
**All 8 templates get section guidance (2 Dec):** shared Overview / bold-topic / Decisions wording reused
where it fits, specific guidance elsewhere (parent: who raised each concern, school vs family steps;
wellbeing: roles, neutral words; learning plan: one bold goal each; council: motions carried, moved and
seconded); the "You"/"Speaker N" rule now applies to every template. Unit test: every section has guidance.
Real Gemma: parent-teacher sample accurate (one task under the wrong person, reading levels left out).
**Optional Qwen3.5 4B + model choice (2 Dec):** owner's choice. unsloth's GGUF of Qwen/Qwen3.5-4B (Apache 2.0,
Q4_K_M 2,740,937,888 bytes, sha256 00fe7986…11a4) from huggingface.co/unsloth/Qwen3.5-4B-GGUF; engine supports
the `qwen35` architecture. Prompt is our own ChatML with an empty <think> block (thinking off). Settings →
AI models: Download, then "Use for writing" (badge "Used for writing"); the choice (settings.json
`writingModel`, default gemma) drives minutes, emails, Ask and summary tools; falls back to Gemma if the chosen
file is missing; general settings saves can't change it. Each summary shows "Written by Gemma 4 E2B /
Qwen3.5 4B" or "Edited by you" (`summaries.model`, `summary_written_by`). Real comparison (same samples):
Qwen better on the parent meeting (right person per task, who raised concerns), worse on the staff meeting
(repeated topics, "Speaker 4" instead of names, turned an "I think" into a decision), ~2x slower (61-79 s vs
32-38 s). Disk: the laptop ran out of space during the download; the 12 GB debug incremental build cache was
removed (rebuilds itself). Tests: 112 Rust, 25 TS.
**Round table on summary quality (3 Dec, ~US$0.15, OpenRouter; school network now blocks OpenRouter too):**
verdict in cjc-meet `tools/roundtable/runs/summary-quality-verdict.md`. Panel: one extraction pass to
evidence rows (fact/proposal/decision/action/open, cited T#/N#, quotes for decisions/actions/numbers),
code checks (quote recall >=0.7 + digits + names in cited turn ±1; owner = speaker or named nearby;
digits in text must be in the source), render in code, failures to a visible "Needs check"; no
self-refine/self-consistency/7-9B on CPU. Built as an experiment, NOT used by the app:
`sa-summary/src/evidence.rs` (+ `Summarizer::minutes_by_evidence`, `integration_evidence`, 4 unit tests).
Real Gemma, messy sample: valid JSON lines without a grammar; the "I think" suggestion correctly became a
proposal; but topics fragmented (8 topics, mechanical overview), French-program details lost, duplicate
actions (Millie vs "Speaker 4", Eleanor vs "Speaker 2"), two genuine items flagged only because the model
cited the wrong turn number, 81 s vs ~35 s for prose. Next candidate: keep prose minutes and add the code
checks (numbers, owners, hedged "decisions") as a zero-model-time post-check.
**Round table on model choice (3 Dec, ~US$0.12):** unanimous: keep Gemma 4 E2B as the single default, drop
the user-facing Qwen choice (keep Qwen as an internal challenger), no new model or automatic E4B on 16 GB
laptops without measured gains. Gemma 4 E2B/E4B licence verified as Apache 2.0 on the official model cards.
Owner rule added to every template's Action items ("name a person only if the task was given to them or they
said they would do it; otherwise 'owner not confirmed'"); real Gemma on both samples: no change either way.
Verdict: cjc-meet `tools/roundtable/runs/model-choice-verdict.md`.
**Round table on template wording for Gemma (3 Dec, ~US$0.10):** each panelist rewrote two templates
(cjc-meet `tools/roundtable/runs/templates.md`). Tested on Gemma with three made-up meetings (staff, parent,
wellbeing): the longer panel wording did WORSE (invented a "should" decision, lost an owner, dropped a
concern and the reading levels, added speaker labels): more rules dilute a 2B model's attention. Kept the
shorter version-3 templates plus the panel's short shared rules (no invented diagnoses/opinions/agreement;
don't repeat facts across sections except tasks; use each section's own fallback; only the listed headings,
no title) and two safe additions: parent next steps start with **School** / **Family**; council records
movers/seconders and attendance only if stated. Templates stay generic (no meeting-specific words; sample
meetings are test data only). Known gap in both versions: "we could maybe … later" can still become an
action item — candidate for the zero-model-time code check (flag actions/decisions that match a hedged line).

## v0.5.0 (1 Dec) — transcript quality, notes, Ask — built, installer made
Branch `v0.4-safety-features`, nothing committed yet. Installer (owner approved the build):
`%USERPROFILE%\summaryai-target\release\bundle\nsis\SchoolScribe_0.5.0_x64-setup.exe` (11.2 MiB, unsigned,
per-user; same bundled DLLs as 0.4.0). Not yet installed or tried from the installer. Written from scratch (clean room). No new
settings, no cloud services, no new dependencies; default models unchanged (Parakeet v3, Gemma 4 E2B).

| Feature | Where | State |
|---|---|---|
| Clean transcript text: sound tags ("[Music]", "(laughs)"), subtitle boilerplate ("Thanks for watching", "Subtitles by…"), runaway repeats (4+ in a row → one); "Thank you." / "Bye." style one-liners dropped only when the segment is very quiet (< ≈ -42 dBFS) | `sa-stt/src/clean.rs`, applied to every live segment and draft | done; 5 tests |
| You / Others as two tracks: mic and call audio each get their own VAD, one shared Parakeet (no extra model RAM). Call lines = "Others"; mic lines = "You" once 1 s of call audio was heard, otherwise unlabelled. WAV is still the same mix | `sa-audio` (`AudioChunk.mic/.system`), `sa-stt` `LiveTranscriber::push_track`, `src/labels.rs`, `src/session.rs` | done; tests |
| Speaker leak removal: 10 ms loudness of mic vs call, best correlation over -100…+400 ms delay; ≥ 0.6 → held until the call track has the same moment; dropped if ≥ 50 % of its words repeat nearby Others lines, or (no Others text) correlation ≥ 0.9. Lines of ≤ 2 words are never dropped | `src/leak.rs` | done; 6 tests + real-speech test (below) |
| Live drafts: greyed, italic "being said now" text per track every 1.5 s (last ≤ 8 s of the open speech); never saved; skipped when audio is queued or a line just finished; a mic draft that looks like call leak isn't shown | `sa-stt` `draft()`, `session.rs` (`transcript-draft` event), `src/lib/live.ts`, `RecordView.tsx` | done; tests |
| Notes: box beside the live transcript, saved to the meeting 1 s after typing stops and again on Stop; Notes card on each meeting page (autosave); notes go into the summary prompt with the transcript (capped at 1,000 tokens); a meeting with notes but no transcript can be summarised | `sa-store` v6 `notes` table (deleted with the meeting), `save_notes`, `NotesCard.tsx`, `sa-summary` `summarize(.., notes, ..)` | done; tests |
| Ask: one meeting (card on the meeting page) or all kept meetings (new **Ask** item in the sidebar). Local summary model only, never while recording. Passages from transcript / notes / minutes; everything if it fits 12,000 chars, otherwise BM25 best matches (+ minutes). Answers cite [n]; invalid citations are removed; clicking a number or source opens the meeting at that transcript line, the notes or the minutes | `sa-summary/src/ask.rs`, `ask_meetings` (commands.rs), `AskPanel.tsx`, `App.tsx` | done; 7 tests + real Gemma test |

**v0.5.1 (owner request, 1 Dec) — installer `SchoolScribe_0.5.1_x64-setup.exe` (11.2 MiB, same folder),
not yet installed or tried:**
- **Speaker name suggestions** (`src/lib/speakerNames.ts`, Speakers panel): after "Identify speakers"
  (Speaker 1, 2… from voices, as before) or for "Others", names are suggested from what was said —
  self-introductions ("I'm Priya", "my name is…", "this is Mrs Lee", "Jordan here"; strong) and being
  addressed ("Thanks, Priya" / "Priya, could you…" / "…, Sam?") followed by that speaker's reply
  (weak, needs two). Shown as "Is Speaker 1 Priya? [Use Priya] [×]" with the line it came from; never
  applied automatically; one name per speaker. 4 TS tests.
- **Meeting page redesign** (`MeetingDetailView.tsx`): header card (title, date · length · speakers ·
  deletes-on, Copy/.txt/.md, delete actions) and tabs **Summary · Transcript · Notes · Ask · Email**
  (sticky, arrow keys, panels stay mounted so work survives tab switches). Transcript groups lines by
  speaker; Speakers panel sits on the Transcript tab, Fix a name on the Summary tab. Ask sources switch
  to the right tab and highlight the line. Checked in the browser with sample data (not real meetings).
- TS tests now 25 passed; typecheck and build clean.

**After 0.5.1 (owner request, 1 Dec) — not in any installer yet:**
- Email drafts open on **Colleague** (listed first); Parent/carer still has the name check.
- Simpler recording notice. New default: "Hi everyone, is it OK if I record this meeting? It helps me take
  good notes. The recording stays on my laptop, isn't shared with anyone, and is deleted after 21 days.
  Just let me know if you'd rather I didn't." A saved notice still equal to the old default moves to
  the new one; a teacher's own wording is kept (test). Notice screen: "Let everyone know first", tick
  "I've told everyone, and nobody minded."
- **Mac (Apple Silicon only) — prepared, never built or run:**
  - Audio: cpal 0.18 records Mac system audio through a Core Audio process tap (macOS 14.2+), so
    `sa-audio` is unchanged; minimum macOS set to 14.2.
  - sherpa-onnx linked statically on Mac (no dylibs to bundle); `windows-sys` is Windows-only.
  - Keep-awake via `/usr/bin/caffeinate -i -w <pid>`; free disk space via `statvfs`. Not on Mac yet:
    free-RAM check before the summary model (skipped), below-normal priority while summarising,
    mic-activity hints (`sa-detect` says Unknown).
  - Bundle: `tauri.windows.conf.json` (NSIS + DLLs), `tauri.macos.conf.json` (.app + .dmg, ad-hoc
    signed, not notarised), `Info.plist` (microphone + system-audio permission texts).
  - Build: `.github/workflows/macos.yml` on GitHub's Apple Silicon runner (`macos-latest`; `macos-14` is no longer offered), manual start
    only; uploads the .dmg. Needs the code pushed to GitHub (the repo is private; macOS runner minutes
    count 10× on GitHub's free plan). Cross-building from Windows isn't possible (llama.cpp and
    sherpa-onnx need Apple's SDK).
- Windows: `cargo test --workspace` 105 passed; tsc clean; TS tests 25 passed; build OK.

Tests: `cargo test --workspace` **104 passed**, 0 failed, 6 ignored (need models; run by hand below), no
warnings; `npx tsc --noEmit` clean; `npm run test:ts` **21 passed**; `npm run build` passes.

Real-model checks (1 Dec, this laptop):
- **Transcription + drafts** (`sa-stt` `integration_transcribe`, Windows TTS sample, 27 s): 5 correct
  lines; drafts every 1.5 s from the first second, corrected by the final line; the loud "Thank you." kept.
- **Leak removal** (`schoolscribe` `integration_real_speech_leak`): call = TTS voice, mic = the same audio
  150 ms later at ¼ level + hiss, then a second voice on the mic alone. Correlation 0.98–0.997 for the
  leak; all 4 leaked lines dropped; the second voice's lines kept; the leaked "Thank you." (2 words)
  kept by the short-reply rule. Idealised (no room echo, no speaker distortion).
- **Ask with Gemma 4 E2B** (`sa-summary` `integration_ask`): answerable question → cited answer in
  8 s, but it missed that Priya had volunteered (said "two more staff still needed"); unanswerable
  question → "I couldn't find that in the meetings." in 6 s.
- Test exes need the bundled ONNX Runtime: copy the DLLs from
  `summaryai-target\sherpa-onnx-prebuilt\…\lib\` into `summaryai-target\debug\deps\` (Windows' old
  System32 `onnxruntime.dll` 1.17 otherwise crashes the test).

Not verified yet:
- The new UI clicked through in the running app (notes box, drafts, Ask page, source jumps).
- A real Teams/Zoom call through laptop speakers (real echo), and with headphones.
- CPU on a weak laptop with two tracks + drafts during a call (drafts back off when audio queues).
- Exports (.txt/.md/Copy) do **not** include notes yet — owner to decide.

## v0.4.0 (28 Nov) — safety features, built and reviewed
Branch `v0.4-safety-features`. Research round table + two code-review passes (OpenRouter, ≈ US$0.95 in
total). Decisions: `docs/roundtable/verdict-research.md`; reviews: `docs/roundtable/review1-triage.md`,
`review2-triage.md`. Spec: `docs/SPEC.md` → "v0.4 safety features".

| Feature | Where | State |
|---|---|---|
| Mic-activity hints (WASAPI sessions, no app list, Unknown = fail safe) | `crates/sa-detect`, `src/lib.rs` watcher, `MicHintBanner.tsx` | done; 11 tests; **live-tested** (below) |
| Participant notice + one-use 2-min Rust token | `NoticeScreen.tsx`, `commands.rs` (`take_consent`) | done; test |
| 21-day deletion, crash-safe queue, no-follow handle delete, locked-file retry | `src/retention.rs`, `sa-store` v5 | done; 7 tests incl. a real junction, a locked file and a renamed folder |
| Delete audio now / Deletes-on dates / problems in Settings | UI | done |
| Speaker ▶ clips | `sa-stt/speakers.rs`, `Speakers.tsx` | done; 2 tests; not yet heard on a real meeting |
| Email drafting from ticked points; Shorten / Formal / Clarity / Insert action items | `sa-summary/src/email.rs`, `EmailCard.tsx` | done; 4 tests; **real Gemma test** (below) |
| Parent name check (blocks Copy/Ctrl+C/cut/drag/context menu) | `src/lib/nameCheck.ts` | done; 18 TS tests (`npm run test:ts`) |
| No-telemetry check | `src/privacy_check.rs` | done; 5 tests |
| Settings: retention fixed at 21 days, reminder always on, hints switch, allow-list | `settings.rs`, `SettingsView.tsx` | done (old settings files still load) |

Tests: `cargo test --workspace` 82 passed (+5 ignored needing models); `npm run test:ts` 18 passed.

Live checks done:
- **Detector:** `cargo run -p sa-detect --example scan` while a separate process (`sa-audio` example
  `record5s`) held the microphone for 5 s: Idle → `Active([record5s])` on the first scan after it
  opened, hint after 2 scans, Idle on the first scan after it closed; ~7 ms per scan. A session created
  after the scanner started was seen (fresh enumerator each scan), answering the panel's doubt.
- **Email prompts with the real Gemma 4 E2B:** parent and colleague drafts accurate, no invented facts,
  ~6–7 s each on this laptop; "Shorten" first returned the same text, fixed with an explicit word limit
  (now ~40 % shorter, facts kept).

Owner feedback round (28 Nov, afternoon) — done:
- Names: a 100,000-name list was considered and rejected for speech-to-text (hotwords only help with a
  short, relevant list; a huge list pushes ordinary words into names and slows decoding). Instead:
  "Names are often misheard" notices (live transcript, meeting page, email, summary editor) and
  **Fix a name** on the meeting page (replace "Leam" → "Liam" in the summary and, if ticked, the
  transcript; `Store::replace_text`, `fix_name`). Next option if wanted: a short per-class names list
  for hotwords (sherpa-onnx support for Parakeet TDT unverified) + sound-alike fix-up.
- Email: **Tick all / Clear all**; drafts now read "Dear …, Here are the things we discussed (about Mia):
  – bullet per ticked point – Please let me know if you have any questions. Kind regards".
- **Editable summary:** Edit → text box with Shorten / More formal / Fix clarity (model sees only the
  summary; a rewrite that drops a section is refused), Save / Cancel (`save_summary_text`, `rewrite_summary`).
- Real Gemma test: email and all three summary tools correct and kept every section, 5–7 s each.
- Tests: `cargo test --workspace` 84 passed; `npm run test:ts` 18 passed.

Not verified yet (needs a person or real calls):
- Teams / Zoom / Meet-in-browser: does the capture session stay Active while muted? (nobody on the panel knew)
- The whole UI clicked through in the installed app (notice → record → stop hint → email → copy).
- Speaker clips on a real multi-person recording; 21-day deletion over real time (unit-tested only).
- macOS: not started (trait + plan only).

## Earlier history

v0.1 = record mic + call audio → live transcript → saved meetings (read, copy, export, rename, delete).
Written from scratch (clean room — see docs/SPEC.md). No code from the old app.

| Part | Where | State |
|---|---|---|
| Storage (SQLite, export) | `src-tauri/crates/sa-store` | done, 13 tests pass |
| UI (Record, Meetings, Detail, Settings, recording bar) | `src/` | done, `pnpm build` passes; not yet run in the app |
| Speech-to-text (Silero VAD + Parakeet v3 via sherpa-onnx, model download) | `src-tauri/crates/sa-stt` | done, 11 tests pass (+1 ignored needing the real model); never run on real speech yet |
| Audio capture (mic + WASAPI loopback, 16 kHz mix, crash-safe WAV) | `src-tauri/crates/sa-audio` | done, 9 tests pass; real 5 s mic capture worked (skipped the virtual "Sharing Audio" mic); loopback not confirmed |
| App glue (session, commands, keep-awake, disk checks, mic-silent warning, close guard) | `src-tauri/src` | compiles, 5 tests pass |

`cargo test --workspace`: 38 passed, 0 failed (27 Nov).

## Round-table code review (27 Nov) — fix list
Transcript: `cjc-meet/tools/roundtable/runs/2026-11-26T23-27-50-514Z.md`. Checked against the code:

P0 (confirmed in code) — **all four fixed 27 Nov**, 38 tests pass, no warnings; not yet tested in the
running app (no new unit tests for the mic-stall/close paths):
- write/flush errors are kept, shown live ("audio" warning) and returned; the meeting is marked "interrupted";
- mic stall → after 1 s the mixer pads silence at real time, warns after 3 s, says when the mic is back;
- closing waits for Starting/Stopping, stops, then exits; a failed stop keeps the app open with a message;
- `AudioChunk.skipped_samples` → `advance_time`, plus a one-time "transcription-behind" warning.
1. **WAV write/flush errors are only logged** (`sa-audio` `Worker::emit` l.298, `run` l.331) and `run` still
   returns `Ok`. Keep the first error and return it; `Session::stop` calls `finish_meeting` *before*
   checking the capture result → a broken recording is reported as fine. Mark it and warn the user.
2. **Mic is the master clock** (`Worker::emit` l.286–288): if the mic dies/unplugs, nothing is written or
   sent, and all warnings (computed per chunk in `run_worker`) go silent. Drive the mixer by wall clock,
   pad missing sources with silence, surface cpal stream errors as warnings.
3. **Close while recording** (`lib.rs`): dialog shows for any phase ≠ Idle but `stop_current` only accepts
   Active, and the callback calls `app.exit(0)` even if stop failed. Wait for Starting/Stopping to finish;
   never exit after a failed stop.
4. **Dropped live chunks are invisible** (`try_send` Full → `debug!`, l.308): transcript timestamps then drift
   from the WAV. Add a `skipped_samples` count to `AudioChunk`; session calls `transcriber.advance_time`.

P1
5. Loopback opened once; rebuild stream + resampler when the default output device changes (headset/Bluetooth).
6. Model download checks size only: pin SHA-256 per file (compute when the model is first downloaded).
7. `export_meeting` writes any path from the webview: restrict to .txt/.md (UI already uses the save dialog).
8. Sync Tauri commands run on the main thread: make DB/disk commands `#[tauri::command(async)]`.
9. Per-callback `Vec` allocation in `build_typed` (real-time path); `MAX_SYS_BACKLOG` trims 0.5 s at once.

Panel's wrong claim (do NOT do): calling `advance_time` on pause/resume — pause already drops audio from
both the WAV and the transcriber, so they stay in step.
Not reviewed by the panel (context was truncated): `sa-store` SQL, archive extraction safety, CSP, UI.

## First real run (27 Nov)
- Models downloaded with the app's own code (VAD 0.6 MB + Parakeet 487 MB archive → 4 files).
- Real transcription of a 22 s English TTS sample: 5 correct segments in 3.8 s incl. model load;
  the one-word "Thanks." was dropped (VAD min speech/short word — check with real speech).
- **Windows 11 ships an old `onnxruntime.dll` (1.17) in System32.** If our DLLs aren't next to the exe,
  Windows loads that one and sherpa-onnx crashes (API version 28 unavailable, access violation).
  The installer must put `onnxruntime.dll` + `sherpa-onnx-c-api.dll` next to `summaryai.exe`.
- `tauri dev` starts the app and the window opens. Dev URL pinned to 127.0.0.1 (Vite on ::1 only
  otherwise); dev commands use npm because pnpm isn't on the user's PATH.
- Not yet tried by a person: recording, live transcript, meetings list, export.

## Smaller fixes (27 Nov) — done, 38 tests pass
- P1-6: SHA-256 pinned for all 5 model files, checked after download; bad files deleted.
- P1-7: `export_meeting` only writes .txt/.md.
- P1-8: DB/disk commands run off the main thread (`#[tauri::command(async)]`).
- P1-9: no per-callback allocation in the audio callback.
- **Still open: P1-5 loopback rebuild when the default output device changes.**

## v0.2 summaries — plan (next, after the usage reset)
- New crate `sa-summary`: `llama-cpp-2` (latest that supports Gemma 4; builds llama.cpp with CMake,
  CPU only). Model `gemma-4-E2B-it-Q4_K_M.gguf` (Apache 2.0) at `<app_data>/models/summary/`;
  for testing copy the existing file from `%APPDATA%\com.schoolmeetingai.app\models\summary\`
  (the model file is Google's, not the old app's code). Download from the owner's GitHub release later.
- Chat template from the GGUF; context ~8k; long transcripts: summarise chunks, then combine.
- Output Markdown: Overview, Key points, Decisions, Action items (who / what / by when), Follow-ups.
- `sa-store` migration v2: `summaries(meeting_id PK, markdown, model, created_at)`; export includes it.
- Commands `summary_status`, `summarize_meeting(id)` (+ "summary-progress" events); UI: Summary
  section in the meeting page with a Summarise button, progress, safe Markdown (react-markdown).
- Clean-room rule applies (no reading the old app's summary code).

### Progress 27 Nov (stopped at 89% usage)
- Gemma model copied to `%APPDATA%\com.summaryai.app\models\summary\` (sha256 740185b2…34b8 ✓).
- `crates/sa-summary` created (Cargo.toml with llama-cpp-2 =0.1.161, lib.rs is a placeholder);
  llama.cpp builds optimised in dev (`profile.dev.package.llama-cpp-sys-2`). API sheet:
  `cjc-meet/tools/roundtable/runs/llama-cpp-2-api.txt`.
- Round table as code writer **did not work**: the moderator writes a verdict, not files, GLM ran out
  of tokens, Kimi's code was cut off. Verdict notes worth keeping: backend in
  `OnceLock<Result<LlamaBackend,String>>`, per-call context, `LlamaSampler::greedy()`, stop on
  `is_eog`, decode by collecting tokens + `detokenize` once. The headset verdict (`headset-code.md`)
  has the design but no full file either.
- Next: write `sa-summary` + headset patch directly (or a single-model Fireworks script with a big
  token budget), then store migration v2 + commands + UI.

## Prototype v0.2 (27 Nov, afternoon) — built
- **Summaries**: `crates/sa-summary` (llama-cpp-2 0.1.161, Gemma 4 E2B). Gemma 4's chat format isn't
  known to llama.cpp's built-in formatter, so we build `<bos><|turn>user\n…<turn|>\n<|turn>model\n`.
  Real test: correct minutes for a short staff meeting in 23 s incl. load. Chunking 3500/250/800 with
  recursive condensing; long lines split. DB migration v2 (`summaries`), exports include the summary,
  meeting page has Summarise / Rewrite / Cancel / Copy summary (safe Markdown, no HTML).
- **Light on the laptop**: live STT max 2 threads; summaries only when not recording, one at a time,
  whole app at BELOW_NORMAL priority while summarising, model dropped right after, ≥3 GB free RAM check.
- **Headset switch**: the audio thread checks the default output every 3 s and re-opens loopback on the
  new device (resampler rebuilt, user told "Call audio now comes from …"). Not yet tried with a real headset.
- Round table (light-laptop.md) advice applied: smaller batches (n_batch 256, n_ubatch 128), constants.
  Not applied yet: reuse one llama context per summary (perf), flash-attention/q8 KV (API unverified),
  call-ended gate, ~1B fallback model for 8 GB laptops, 60-min benchmark on battery.
- 43 tests pass. **Summary model download in the app works**: two parts from the owner's GitHub release
  (`CJC_Meeting/releases/download/models-v1/gemma-4-E2B-it-Q4_K_M.gguf.part1/.part2`), appended into
  `.installing`, Range resume, SHA-256 checked, then renamed. Real run 27 Nov: 3.1 GB in 11 min, hash ✓.
  Resume after a dropped connection is unit-tested only (offset maths), not yet on a real cut.

## v0.3 speakers + settings (27 Nov, afternoon) — built, 53 tests pass
- **You/Others live** (`src/labels.rs`): per 100 ms chunk, call audio present if loopback RMS > -45 dBFS;
  a line is "Others" when ≥30 % of it had call audio; no labels until 1 s of call audio (room meetings
  stay unlabelled). Stored in `segments.speaker` (DB migration v3), shown as coloured tags live and after.
- **Speaker names** (`sa-stt/src/speakers.rs`): "Identify speakers" on the meeting page → WeSpeaker
  ResNet34 embeddings per line ≥1 s, average-linkage clustering (cosine ≥ 0.55), short lines take the
  nearest speaker; "You" lines kept. Real test with two Windows voices: 8/8 lines correct in 1.2 s.
  Model 26 MB auto-downloaded from sherpa-onnx releases (sha256 e9848563…9012). Click a name to rename
  (renaming onto an existing name merges). Exports and the summary prompt include speaker names.
- **Settings** (round table `settings.md`, panel's 13-item list; first batch): delete recordings after N
  days, delete whole meetings after N days (both default Never — panel suggested 7 days for audio, owner
  to decide), consent reminder (on, editable wording, confirm step before Start), write minutes
  automatically on stop (off), text size 100/125/150 %, keep laptop awake (Advanced). Retention runs at
  start-up and on save; only deletes inside the recordings folder. No performance settings (by design).
- Next from the panel: IT policy via HKLM (locked controls), recordings folder picker, DOCX export,
  troubleshooting logging level, "Capturing: call / mic only" indicator, battery gate for auto-minutes.

## v0.3.0 installer (27 Nov) — built
- `%USERPROFILE%\summaryai-target\release\bundle\nsis\SchoolScribe_0.3.0_x64-setup.exe` (11.1 MB, unsigned,
  per-user install). Bundles next to the exe: sherpa-onnx + ONNX Runtime DLLs (avoids Windows' old
  System32 onnxruntime.dll), VC++ runtime DLLs, THIRD_PARTY_NOTICES.md. Models download in the app.
- Release exe smoke test: starts, 48 MB RAM idle. Not yet installed/tested from the installer.
- Meeting templates (8, `sa-summary/src/templates.rs`): picked on Record ("Type of meeting"), saved per
  meeting (DB migration v4), changeable on the Summary card before Rewrite. 54 tests pass.
- Icon: reuses the owner's School Meeting AI icon for now (`icons/source-icon-1024.png`).
- Build note: first bundle attempt failed downloading NSIS (connection reset); a retry worked.

## Owner feedback (27 Nov, first try)
- Voice/transcription quality "really good", speech detection good.
- **Names are not recognised well** (people's names). Later options, in order:
  1. A "names list" in Settings (staff/students for this meeting) used as **hotwords** — sherpa-onnx
     supports hotwords with `modified_beam_search`; verify it works for the NeMo Parakeet transducer.
  2. Fuzzy-correct transcript words against that list after transcription (cheap, always works).
  3. In v0.2, give the summary model the names list so summaries spell them right.
- "Download model" card didn't appear — expected on this laptop because the models were already
  downloaded during testing. Must still be checked on a PC without models (or after deleting
  `%APPDATA%\com.summaryai.app\models`).

## Next steps
1. Review pass of the agents' code (not yet done) and a first `pnpm tauri dev` run.
2. Bundle sherpa-onnx runtime DLLs next to the exe: `sherpa-onnx-c-api.dll`, `onnxruntime.dll`
   (+ to be safe `onnxruntime_providers_shared.dll`, `sherpa-onnx-cxx-api.dll`) from
   `%USERPROFILE%\summaryai-target\sherpa-onnx-prebuilt\sherpa-onnx-v2.0.3-win-x64-shared-MT-Release-lib\lib\`.
   Also ship the VC++ runtime app-locally (some school PCs lack it).
3. Download the speech model (≈490 MB, needs the owner's OK) and run `pnpm tauri dev` for a real test.
4. App icon (`pnpm tauri icon <png>`), THIRD_PARTY_NOTICES.md, git (git is not installed on this PC).
5. Re-run the round table off the school network: `tools/roundtable/runs/brief.md` in the cjc-meet repo.

Build: `$env:CARGO_TARGET_DIR="$env:USERPROFILE\summaryai-target"` then from `src-tauri`: `cargo test --workspace`;
from the project root: `pnpm tauri dev`.
