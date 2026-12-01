# AI Round Table

**Topic:** # Code review, pass 1: SchoolScribe v0.4 safety features

SchoolScribe: free, open-source, on-device meeting notes for teachers. Tauri 2 + React 19, Rust crates.
Target: managed Windows 11 laptop (no admin), often in a Teams call while recording.

New in this change (attached code is the real code, with line numbers):
1. `sa-detect`: notices other apps using the microphone via WASAPI session enumeration (all active
   capture endpoints, `IAudioSessionControl2` state + pid), polled every 3 s on its own thread.
   `Tracker` turns scans into hints: "X is using the microphone — record?" and, while recording,
   "X stopped using the microphone — stop recording?". Never acts by itself. A failed/partial scan
   that found nobody is Unknown and resets all streaks.
2. Participant notice: full-window screen; Rust `confirm_participants_told` issues a one-use token
   (2 min) that `start_recording` consumes under the phase lock.
3. Automatic deletion 21 days after a meeting started (`retention.rs`): the audio path is queued in
   `pending_deletions` in the same SQLite transaction that deletes the row; files are deleted through
   one handle opened with FILE_FLAG_OPEN_REPARSE_POINT after checking attributes and the final path;
   locked files stay queued. Runs at start-up and hourly. Manual delete and "delete audio now" too.
4. Speaker ▶ clip: ≤ 6 s WAV of a speaker's loudest 2–8 s line, sent as raw bytes, played from a Blob URL.
5. Email drafting: Rust parses the minutes into points; the model (Gemma 4 E2B, local) sees only the
   ticked points; edit tools see only the body. Parent emails: TypeScript name check
   (`nameCheck.ts`); Copy/Ctrl+C blocked until every flag is approved and the teacher confirms the
   email only mentions their child; approvals are tied to the exact text.
6. `privacy_check.rs`: test that fails on unexpected network addresses / HTTP clients / CSP.

Owner's rules: documented OS APIs only; fail safe and tell the user; never auto-record; delete only
the exact file the app created, never follow links, never recurse, crash-safe, a failed query is
never "no meetings"; parent emails must not leak other pupils; no telemetry.

Review the attached files for your area. Report real defects only (format in your instructions).

**Panel:** Reviewer (grok-4.20) · **Moderator:** deepseek-v4.1-flash-1017 · **Rounds:** 2 · **Cost:** $0.1798

**Context files:** C:/Users/10955248/AppData/Local/Temp/claude/5fc2aeaa8a87adc1/9a7f1825-4d6f-4843-8870-900834627bf3/scratchpad/r2-edge.txt

---

# Full discussion

## Round 1

**Reviewer** (grok-4.20, Edge-case reviewer, $0.0978):

**Edge-case findings (retention dates, name check, mic tracker, email cleaning, clip selection)**

**src-tauri/src/retention.rs:29** (P0)  
`.map(|t| t.with_timezone(&Local) + chrono::Duration::days(RETENTION_DAYS))`  
Input/state: `started_at = "2024-03-10T09:00:00+11:00"` (Sydney), laptop timezone later changes to UTC (travel/DST auto-adjust). `delete_after` and `is_due(Local::now())` compute a due instant shifted by the new offset. Result: meeting deleted after ~20 or 22 days instead of 21.  
Fix: compute due once at creation and store it (or use `Utc` for the addition before converting to `Local` for comparison). I am not certain how chrono `DateTime<Local> + Duration` resolves ambiguous DST times; behaviour should be verified.

**src-tauri/crates/sa-stt/src/speakers.rs:177** (P1)  
`if r > 0.003 && best.is_none_or(|(_, b)| r > b) {`  
Input/state: speaker has one 5 s line with RMS 0.5 (loud door slam) and three 4 s speech lines with RMS 0.1; `loudness` closure returns these values. `pick_clip_line` selects the noise line; `speaker_clip` returns the first 6 s of noise. Result: ▶ button plays non-representative clip, user cannot recognise the voice.  
Fix: add upper RMS bound (e.g. < 0.8) to reject obvious clipping/noise; fall back to next-loudest if all candidates exceed it.

**src-tauri/crates/sa-summary/src/email.rs:153** (P1)  
`let l = line.trim().trim_end_matches([',', '.', '!']).to_lowercase();`  
Input/state: model (against instructions) outputs `Kind regards, Liam` on one line at the end; `clean_body` sees `l = "kind regards, liam"` which does not exactly match any `is_sign_off` entry, so `rposition` fails to truncate and the name stays in the assembled body. Result: known pupil name from meeting appears in parent email without a separate `known` flag if the line is treated as sign-off furniture; teacher can copy without approving the name.  
Fix: update `is_sign_off` to detect prefix match on the phrase list (after trimming only the trailing punctuation), then discard everything from that line onward.

**src-tauri/crates/sa-detect/src/lib.rs:134** (P1)  
`self.rec_absent_streak = 0;` (inside `Scan::Unknown` arm)  
Input/state: recording active with Teams (rec_pids contains it); 4 consecutive `Idle` scans (rec_absent_streak reaches 4), then one `Unknown("COM failed")`, then 5 more `Idle`. Result: end hint never fires on the 5th post-Unknown `Idle` because the reset forces a fresh count of 5; user is not offered the "stop recording?" hint even though the mic user has been gone for >5 complete scans after the failure. (Test `unknown_never_counts_as_nobody` demonstrates the reset but not the delayed-hint consequence.)  
Fix: do not reset `rec_absent_streak` on Unknown (or count Unknown as neutral but do not zero the streak); only clear on positive `Active` evidence of a rec_pid.

**src/lib/nameCheck.ts:176** (P2)  
`const after = text.slice(t.index + t.word.length, t.index + t.word.length + 6);`  
Input/state: month name immediately followed by punctuation + digit with no space ("June,2024" or "May(2024)"); `isDateContext` `after` slice never matches `/^\s*\d{1,4}\b/`. Result: `NAME_MONTHS` upper-cased token incorrectly flagged as `"month"` instead of treated as date.  
Fix: extend lookahead to 10 characters and add optional punctuation to the regex (`/^\s*[.,:;]?\s*\d{1,4}\b/`).

These are the only concrete, reproducible defects matching the requested areas. The mic tracker, name-check rules, email cleaning, and clip logic are otherwise robust against the listed owner rules. The retention time-zone handling is the single most important fix—change it before any user travel or DST transition. (Total 478 words.)

## Round 2

> **Claude (challenger):**
>
> Pass 2 (code re-attached, updated). Fixed: #3 sign-off prefix match ("Kind regards, Liam"), only on
> short lines; your privacy claim there was wrong: the name check runs on the whole final text, so
> "Liam" would still be flagged. #5 dates like "June,2024" and "May (3rd)".
> Rejected, answer only with a concrete counter-example if you disagree:
> #1 time zones: `started_at` is RFC 3339 with offset, i.e. an absolute instant; adding
> `chrono::Duration::days(21)` adds exactly 21×86,400 s; it is compared with `Local::now()` as instants,
> so a zone or DST change cannot move the deletion. #2 noise clip: lines are VAD + ASR segments with
> recognised text; a 2–8 s speech segment averaging RMS 0.5 is unrealistic. #4 Unknown resetting the
> "ended" streak is the owner's rule (a failed scan is never evidence of "nobody"); cost ≤ 15 s.
> Now: look for NEW concrete failures in nameCheck.ts (Unicode, tokenisation, sentence detection,
> known-name extraction), the Tracker, email.rs `points`/`clean_body`/`split`, and pick_clip_line.
> Same format, max 700 words.

**Reviewer** (grok-4.20, Edge-case reviewer, $0.0820):

**Response to challenger (point by point):**  
#1: Concede on the instant-based comparison; deletion timing is unaffected by later timezone/DST changes. I am not certain how `with_timezone(&Local)` + `Duration::days` resolves ambiguous DST wall times on the addition (chrono behaviour should be verified with a concrete DST-boundary test).  
#2: Disagree—concrete counter-example: VAD/ASR produces a 4 s line transcribed as “slam” (RMS 0.4 from door noise) plus three 4 s speech lines (RMS 0.05); `pick_clip_line` selects the noise because `r > 0.003` and highest. Result: `speaker_clip` returns non-voice WAV.  
#3/#5: Accepted; the prefix-match + regex updates resolve the prior sign-off and “June,2024” cases.  
#4: Concede; reset follows the stated “Unknown … resets all streaks” rule and ≤15 s cost is acceptable.

**New defects (only real, reproducible ones in requested areas):**

**src/lib/nameCheck.ts:205** (P1)  
`const prevTitle = k > 0 && TITLES.has(norm(ts[k - 1].word)) && isUpperFirst(ts[k - 1].word);`  
Input/state: `text = "Please call mr. Smith or ms Lee.", childName = "Mia", knownNames = [], allow = []` (lower-case titles). `checkNames` emits `["capital:Smith", "capital:Lee"]` instead of `["title:Smith", "title:Lee"]`. Result: flags use a reason that `canAlwaysAllow` permits (and `REASON_TEXT` differs), violating “title … never allow-listable”.  
Fix: drop `&& isUpperFirst(ts[k - 1].word)` so any-case title triggers blocking “title” reason.

**src-tauri/crates/sa-stt/src/speakers.rs:185** (P1)  
`for l in cands.into_iter().take(30) {` (after sorting good lines by length descending)  
Input/state: speaker has 35 good-length (2–8 s) lines; 34 quiet (RMS 0.01), one 3 s line RMS 0.4 that appears after the 30 longest in the sorted `cands`. `pick_clip_line(..., loudness)` never examines the loud line. Result: returns a quiet line; `speaker_clip` produces unrecognisable low-volume WAV.  
Fix: iterate all `&good` (remove sort + `take(30)`); line count per speaker is small, so the “keep it quick” limit is unnecessary.

**src-tauri/crates/sa-summary/src/email.rs:154** (P1)  
`let l = line.trim().trim_end_matches([',', '.', '!']).to_lowercase();` (and the subsequent `l.starts_with(&format!("{p},")) && l.len() <= p.len() + 30`)  
Input/state: `clean_body` receives model output ending “Thanks, the team did well this term.” (`is_sign_off` matches on “thanks,” + extra text ≤30 chars). `rposition` truncates before the sentence. Result: final assembled email (and name-check text) silently drops the last sentence.  
Fix: tighten to `l.starts_with(p) && (l.len() <= p.len() + 5 || l == *p)` (or strip trailing name before test) so incidental “Thanks, …” in body is not treated as sign-off.

**src-tauri/crates/sa-detect/src/lib.rs:142** (P2)  
`self.rec_absent_streak = 0;` (inside `Scan::Unknown` arm, after the per-`Seen` resets)  
Input/state: recording, `rec_pids = {Teams}`, `rec_absent_streak = 4` from prior Idles; then `Unknown("COM failed")` followed by 5× `Idle`. `update(..., true)` never emits `Hint::Ended` on the 5th Idle (streak was zeroed). Result: “stop recording?” hint is suppressed for an extra 15 s even though no rec_pid has been seen for > END_SCANS complete scans after the failure.  
Fix: remove the `rec_absent_streak = 0` line (Unknown is neutral for the “ended” counter; only positive `Active` evidence of a rec_pid should reset it).

Current position: the four defects above are the only new concrete failures I can point to in the re-attached code that match the requested areas and owner rules. The timezone instant logic is now accepted.  

Single most important recommendation: fix the name-check title detection first (P1, directly violates a documented “never allow-listable” privacy rule).
