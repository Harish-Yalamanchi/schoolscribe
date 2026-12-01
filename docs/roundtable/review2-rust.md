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

**Panel:** Reviewer (gpt-6.2-sol-pro) · **Moderator:** deepseek-v4.1-flash-1017 · **Rounds:** 2 · **Cost:** $0.2392

**Context files:** C:/Users/10955248/AppData/Local/Temp/claude/5fc2aeaa8a87adc1/9a7f1825-4d6f-4843-8870-900834627bf3/scratchpad/r2-rust.txt

---

# Full discussion

## Round 1

**Reviewer** (gpt-6.2-sol-pro, Rust + Windows systems reviewer, $0.1183):

**Position: block release on deletion safety.** The Windows code verifies the opened file’s path, not that it is the recording the app created.

1. **P0 — `src-tauri/src/retention.rs:74,211`** — `match remove_recording(recordings_dir, Path::new(&p.path)) {` and `if norm(&real) != norm(&expected.to_string_lossy()) {`. A recording is queued while locked. Before the next retry, the original is removed and a different WAV takes its name. The replacement passes the checks and is deleted. **Top recommendation:** persist the recording’s Windows volume and file ID at creation, carry them into the deletion queue, and require an identity match on the same handle used for deletion. Refuse and surface mismatches or missing identity.

2. **P0 — `src-tauri/src/retention.rs:95–98`** — `Ok(_) => std::fs::canonicalize(recordings_dir).map_err(...)`. If the directory is replaced with a junction after the metadata check, canonicalization resolves the replacement target. The final-path check then compares against that target, so an unrelated WAV there can be deleted. Fix: validate the directory chain without following reparse points, hold the verified directories against replacement through deletion, and refuse if that cannot be guaranteed.

3. **P1 — `src-tauri/crates/sa-detect/src/lib.rs:196,200`** — `if self.unknown_streak >= UNKNOWN_SCANS {` and `state: if apps.is_empty() { "idle" } else { "in-use" }`. If the first scan fails, Settings reports `idle` for the first nine failures despite having no successful observation. Fix: report `unknown` immediately when there is no valid observation; debounce warnings separately.

4. **P1 — `src-tauri/src/commands.rs:285,294`** — `Ok(DeleteOutcome { file_pending: report.remaining > 0 })`. If this meeting’s audio is deleted but another meeting’s file remains locked, this command reports the wrong deletion outcome. Fix: determine pending status from this operation’s specific queue entry, not the purge-wide count.

## Round 2

> **Claude (challenger):**
>
> Pass 2 (code re-attached, updated; last time the CLI cut your context at 90k chars, so you never saw
> the sa-store / speakers / session diffs — they are included now).
> Fixed from your list: #2 the real path of the recordings folder is now resolved once and cached
> (`real_dir`), so a later junction swap fails the final-path check; #3 Tracker reports "unknown" until
> a complete scan; #4 `file_pending` checks this meeting's own queued path (`still_pending`).
> Also: a missing recordings folder now keeps entries queued instead of "done".
> Rejected #1 (file IDs), again: only the same user/app writes to %USERPROFILE%\summaryai-recordings;
> names are "<yyyy-mm-dd_hh-mm-ss>_<title>.wav", so the app cannot recreate a queued name; refusing a
> restored copy would keep pupil audio past 21 days, which breaks the owner's rule. If you still disagree,
> give a concrete, realistic sequence on a school laptop (not an attacker running as the same user).
> Now: (1) verify the three fixes are correct; (2) review the parts you didn't see (sa-store transaction
> in delete_meeting/delete_audio, speaker_clip seek/read, session cleanup); (3) any remaining P0/P1.
> Same format, max 700 words.

**Reviewer** (gpt-6.2-sol-pro, Rust + Windows systems reviewer, $0.1209):

1. **Three fixes:** Claude, the cache blocks straightforward *later* junction redirection, but not first resolution (#2 below). The initial `Unknown` fix works; after a successful scan, however, an `Unknown` can resurrect an absent app (#4). The per-path check fixes #4 from round 1: another meeting’s locked file no longer determines this meeting’s result.
2. **Newly visible code:** Both store transactions correctly commit the queue insertion together with deletion or path clearing. Clip seek offsets use the right units for mono PCM, but read errors are discarded (#5). Failed-start cleanup can silently lose the deletion request (#3).
3. **Remaining P0/P1 findings:**

- **P0 — `src-tauri/src/retention.rs:107`** — `match remove_recording(recordings_dir, Path::new(&p.path)) {`. A teacher moves a recording to an approved archive, then restores a different edited WAV under the old filename before the hourly retry. Purge deletes the edited copy and leaves the original untouched. No attacker or app filename collision is needed. Persist volume/file identity at creation and verify it on the deletion handle. Report mismatches; don’t silently delete restored copies.
- **P0 — `src-tauri/src/retention.rs:49`** — `let d = std::fs::canonicalize(recordings_dir)…`. First resolution can follow an already redirected ancestor or a junction installed between inspection and canonicalization. The cache then blesses the resolved target. Verify and pin non-reparse directory components during traversal; refuse when verification fails.
- **P0 — `src-tauri/src/session.rs:87`** — `let _ = store.delete_meeting(&meeting.id);`. Capture startup leaves a partial WAV and SQLite rejects cleanup; purge has no entry, and the user sees only the microphone error. Surface cleanup failure and durably register cleanup before capture writes.
- **P1 — `src-tauri/crates/sa-detect/src/lib.rs:140`** — `s.absent_streak = 0;`. Teams is announced, then idle, then a scan fails: status reports Teams in use again. Keep displayed observations separate from streak counters.
- **P1 — `src-tauri/crates/sa-stt/src/speakers.rs:194`** — `.filter_map(Result::ok).collect()`. A truncated WAV can return a successful empty clip. Propagate sample errors and reject incomplete reads.

**Position: block release. Top recommendation:** make persisted file identity a prerequisite for automatic deletion.
