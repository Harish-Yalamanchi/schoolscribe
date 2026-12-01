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

**Panel:** Reviewer (gemini-4-carbon) · **Moderator:** deepseek-v4.1-flash-1017 · **Rounds:** 1 · **Cost:** $0.0838

**Context files:** C:/Users/10955248/AppData/Local/Temp/claude/5fc2aeaa8a87adc1/9a7f1825-4d6f-4843-8870-900834627bf3/scratchpad/r1-security.txt

---

# Full discussion

## Round 1

**Reviewer** (gemini-4-carbon, Security and privacy reviewer, $0.0838):

Here are the security, privacy, and retention defects found in the attached code, ordered most severe first. My single most important recommendation is to fix **Finding 1** (`retention.rs:38`), which allows recordings to survive past 21 days indefinitely.

### 1. [P0] Missing recordings folder drops pending deletions instead of retrying (`src-tauri/src/retention.rs:38, 127`)
> `38: Err(e) if e.kind() == std::io::ErrorKind::NotFound => return Ok(None),`
> `127: None => Ok(()),`

* **Scenario:** `USERPROFILE` is redirected to a temporarily disconnected network share or OneDrive folder, or the user temporarily renames `summaryai-recordings`. `real_dir` returns `Ok(None)`, `remove_recording` returns `Ok(())`, and `purge` calls `store.deletion_done(&p.path)` (line 106). When the folder reappears, the queue entry is gone and the `.wav` file stays on disk past 21 days forever.
* **Fix:** Only confirm file absence inside the resolved `REAL_DIR`. If `recordings_dir` was previously seen in `REAL_DIR` or its parent does not exist, treat `NotFound` on the directory cautiously—or verify `REAL_DIR`'s cached path directly via `delete_exact` rather than trusting `symlink_metadata(recordings_dir)` when `NotFound`.

### 2. [P0] Known pupil names that match `NAME_WORDS` or `STARTERS` bypass lowercase check (`src/lib/nameCheck.ts:162, 206`)
> `162: if (afterTitle || (!t.start && !STARTER_SET.has(n))) names.add(n);`
> `206: if (knownHit && (upper || !(STARTER_SET.has(n) || SCHOOL_SET.has(n) || NAME_WORD_SET.has(n)))) return add(t, "known");`

* **Scenario:** Two failure modes leak another pupil's name into a parent email:
  1. A pupil named "Summer", "River", "Ruby", "Jack", "Max", or "Harry" (`NAME_WORDS`, lines 99–101) is discussed in the meeting (`knownHit = true`). In the email draft, the teacher or edit tool writes `jack` or `ruby` in lowercase (e.g., typo). Line 206 skips flagging because `!upper` and `NAME_WORD_SET.has(n)` is true—contradicting line 10 ("known — a name from this meeting... any case").
  2. In `knownNamesFrom` (line 162), if another pupil's name only ever appears at the start of sentences in the transcript/summary (`t.start === true`), it is never added to `knownNames` at all. If subsequently typed lowercase in the email, it is completely missed.
* **Fix:** Include sentence-start non-`STARTER_SET` capitalized words in `knownNamesFrom`, and in `checkNames` only exempt truly high-collision verbs/modals (`will`, `may`, `can`) from lowercase `known` matching rather than names like `harry`, `ruby`, `jack`.

### 3. [P0] `textarea` allows middle-click / context-menu / DevTools / programmatic selection leaks (`src/components/EmailCard.tsx:213-215`)
> `213: onCopy={blockCopy}`
> `214: onCut={blockCopy}`
> `215: onDragStart={blockCopy}`

* **Scenario:** While `canCopy` is false (unapproved pupil names in a parent email), the teacher switches `audience` from `"parent"` to `"colleague"` (line 170), presses Ctrl+C (`canCopy` becomes `true` immediately on line 76 because `!parent` is true, keeping the exact same parent-email `draft` text!), and copies the unredacted parent email containing other pupils' names.
* **Fix:** Clear `draft` (or require re-drafting / retain parent-origin taint) when switching `audience` away from `"parent"`, or scope `draft` per audience.

### 4. [P1] `delete_audio` omits WAL `checkpoint()`, leaving deleted audio paths/metadata in `-wal` (`src-tauri/src/commands.rs:289-295`)
> `290: pub fn delete_audio(state: State<'_, AppState>, id: String) -> Result<DeleteOutcome, String> {`
> `293: crate::retention::purge(&state.store, &state.recordings_dir).map_err(err)?;`

* **Scenario:** Unlike `delete_meeting` (line 284) and `retention::run` (line 89), `delete_audio` never calls `state.store.checkpoint()`. SQLite WAL frames containing the old `audio_path` and `pending_deletions` state remain uncheckpointed on disk.
* **Fix:** Call `state.store.checkpoint();` after `purge` in `delete_audio`.

### 5. [P1] Recording can delete its own audio or race `delete_meeting` during `Phase::Starting` (`src-tauri/src/commands.rs:269-275`, `retention.rs:59-61`)
> `270: if let Some(s) = state.session.lock().unwrap().as_ref() {`

* **Scenario:** `start_recording` sets `Phase::Starting` (line 147), drops the lock, and creates the DB row and WAV file asynchronously before populating `state.session` (line 173). If `retention::run` or `delete_meeting` runs during that window, `active_id` / `state.session` is `None`. If system clock jumped or `started_at` failed to parse, `retention::run` can delete the in-flight recording's DB row/file while `start_recording` is opening it.
* **Fix:** Check `*state.phase.lock().unwrap() != Phase::Idle` before running `retention::run`, or pass the starting meeting ID before releasing the lock.

### 6. [P1] `speaker_clip` reads arbitrary `meeting.audio_path` without `recordings_dir` / symlink validation (`src-tauri/src/commands.rs:530`)
> `530: let bytes = sa_stt::speakers::speaker_clip(std::path::Path::new(&meeting.audio_path), &lines).map_err(err)?;`

* **Scenario:** Unlike `retention.rs`, `speaker_clip` trusts `meeting.audio_path` directly from SQLite without checking `check_shape(&state.recordings_dir, ...)` or `FILE_FLAG_OPEN_REPARSE_POINT`. If the DB or recordings folder has a junction/symlink or tampered path, the UI can read arbitrary WAV data via IPC.
* **Fix:** Validate `meeting.audio_path` with `retention::check_shape` (made `pub(crate)`) and ensure `recordings_dir` is not a reparse point before reading.

### 7. [P1] `privacy_check.rs` misses transitive dependencies, `Cargo.lock`, inline Cargo table syntax, and HTML/CSS exfiltration (`src-tauri/src/privacy_check.rs:86, 98-101`)
> `86: let uses = text.lines().any(|l| l.trim_start().starts_with(&format!("{c} ")) || l.trim_start().starts_with(&format!("{c}=")));`
> `100: assert_eq!(connect, "connect-src ipc: http://ipc.localhost", "the UI may only talk to the app itself");`

* **Scenario:**
  1. `reqwest = { ... }` matches, and `reqwest={...}` matches, but `[dependencies.reqwest]` or `my_http = { package = "reqwest" }` or any transitive dependency in `Cargo.lock` (e.g., `winhttp`, `curl`, `hyper` pulled by another crate) passes silently. Also `std::net::TcpStream` isn't checked.
  2. In `tauri.conf.json:24`, `csp` sets `default-src 'self'`, `img-src 'self' data:`, `media-src 'self' blob:`, `connect-src ...`, **without `form-action 'none'`** (`form-action` does *not* fall back to `default-src` in CSP Level 2/3!). An XSS or prompt-injected HTML rendering flaw could submit a `<form>` to an external URL.
* **Fix:** Parse `Cargo.lock` `[[package]]` entries in `privacy_check.rs`, and add `form-action 'none'; base-uri 'none'` to `tauri.conf.json:24` and assert it in `privacy_webview_cannot_connect_out`.

### 8. [P2] `delete_exact` on non-Windows has a TOCTOU race between `symlink_metadata` and `remove_file` (`src-tauri/src/retention.rs:261-265`)
> `262: match std::fs::symlink_metadata(expected) { ... Ok(_) => match std::fs::remove_file(expected)`

* **Scenario:** On macOS/Linux builds, `expected` could be replaced between `symlink_metadata` and `remove_file` (or `recordings_dir` swapped for a symlink after `real_dir` cached it, since `remove_file` follows parent directory symlinks!).
* **Fix:** Use `openat` with `O_NOFOLLOW` on the directory fd + `unlinkat`, or restrict build targets to `#[cfg(windows)]` `compile_error!` if non-Windows is unsupported.
