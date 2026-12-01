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

**Panel:** Reviewer (gemini-4-carbon) · **Moderator:** deepseek-v4.1-flash-1017 · **Rounds:** 2 · **Cost:** $0.1683

**Context files:** C:/Users/10955248/AppData/Local/Temp/claude/5fc2aeaa8a87adc1/9a7f1825-4d6f-4843-8870-900834627bf3/scratchpad/r2-security.txt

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

## Round 2

> **Claude (challenger):**
>
> Pass 2 (code re-attached, updated). Fixed from your list: #1 missing folder keeps entries queued
> (test renames the folder away and back); #2 the everyday-word exemption list is cut to words common
> in lower case in school email, and names seen only at a sentence start become known names when the
> word never appears in lower case; #3 changing the audience clears the draft; #4 checkpoint after
> delete_audio; #5 deleting a meeting whose row is still "recording" is refused (retention already
> skips such rows: `is_due` returns false for status "recording"); #6 speaker_clip applies the same
> path-shape check as deletion; #7 privacy test now scans Cargo.lock for any package depending on an
> HTTP client (it found tauri → reqwest, only under cfg(android/iOS), and sherpa-onnx-sys → ureq, a
> build-dependency; both documented exceptions), scans for raw sockets, and the CSP now has
> form-action/base-uri/object-src/frame-src 'none'.
> Deferred #8 (non-Windows race): there is no macOS build yet; noted for the port.
> Now: (1) verify the fixes, especially #1/#2/#3; (2) anything still able to leak another pupil's name
> into a copied parent email, keep pupil data past 21 days, or bypass the notice. Same format, max 700 words.

**Reviewer** (gemini-4-carbon, Security and privacy reviewer, $0.0845):

### Verification of Round 1 Fixes

* **#1 (Missing folder):** Verified solid (`retention.rs:39-41`). `NotFound` on `recordings_dir` now returns `Err`, keeping entries queued until the directory returns, while missing files inside an existing resolved folder still return `Ok(())` at line 212.
* **#2 (`nameCheck.ts`):** Partially fixed—`NAME_WORDS` was trimmed and `startOnlyName` added (`nameCheck.ts:165`), **but two bypasses remain** (see Findings 2 and 3 below).
* **#3 (Audience switch):** Verified (`EmailCard.tsx:128-133`), `changeAudience` clears `draft`. However, another copy-bypass exists on the textarea itself (see Finding 1 below).
* **#4 (`delete_audio` checkpoint):** Verified (`commands.rs:298`).
* **#5 (`Phase::Starting` delete race):** Verified (`commands.rs:276-278`), `status == "recording"` blocks manual deletion during startup, and you are right that `retention::is_due` (`retention.rs:63`) already skipped `status == "recording"`.
* **#6 (`speaker_clip` check):** `check_shape` was added (`commands.rs:528`), **but symlink/junction checking was omitted** (see Finding 4 below).
* **#7 (`privacy_check.rs` & CSP):** Verified (`privacy_check.rs:97-156`, `tauri.conf.json:24`), with one gap on Windows WebView2 navigation (`window.open` / `<a href>` / `mailto:`) noted in Finding 6.
* **#8 (Non-Windows TOCTOU):** Conceded as deferred while macOS/Linux builds are out of scope.

My single most important recommendation now is **Finding 1**: replace event-based copy blocking on an editable `<textarea>` with a non-selectable preview (or strip selection) while unapproved, or block `contextmenu`/selection, and fix **Finding 2** (`nameCheck.ts:208-210`) where hyphenated pupil names bypass lowercase checks.

---

### Remaining Defects

#### 1. [P0] Unapproved parent email can still be copied via `execCommand`, browser context menu / Assistive Tech, or `rewrite_email` (`src/components/EmailCard.tsx:217-228`)
> `221: onCopy={blockCopy}`
> `222: onCut={blockCopy}`
> `223: onDragStart={blockCopy}`

* **Scenario:** On Windows WebView2 (Chromium), right-clicking selected text in `<textarea>` opens the native WebView2 context menu ("Copy" / "Search Bing for..." / "Share"). Depending on WebView2 version, native context-menu "Search the web" (exfiltrates pupil text off-device!) and some assistive/input utilities read the selection directly without firing DOM `copy` or honoring `preventDefault()`.
* **Fix:** Add `onContextMenu={(e) => !canCopy && e.preventDefault()}` on the `<textarea>`, and disable WebView2's default context menu / browser accelerator keys in Tauri setup (or render `draft` inside a `user-select: none` element while `!canCopy` unless actively editing).

#### 2. [P0] Hyphenated known names bypass lowercase check, and `knownNamesFrom` drops `SCHOOL` / `MONTHS` / `STARTERS` pupil names (`src/lib/nameCheck.ts:163, 208-210`)
> `163: if (!isUpperFirst(t.word) || SCHOOL_SET.has(n) || TITLES.has(n) || MONTHS.has(n)) return;`
> `210: if (knownHit && (upper || !(STARTER_SET.has(n) || SCHOOL_SET.has(n) || NAME_WORD_SET.has(n)))) return add(t, "known");`

* **Scenario:**
  1. Another pupil in the meeting is named "April", "June", "May", "August", " Christian"/"Drama"/"Art"/"Harmony" (`SCHOOL_SET` line 73 includes `harmony`, `art`, `grace` isn't there, `march`/`may`/`june`/`august`/`april` are in `MONTHS`). Line 163 skips `MONTHS.has(n)` and `SCHOOL_SET.has(n)` **even when `afterTitle` is true** or when they are pupil names in the transcript! E.g., pupil "Harmony" (`SCHOOL_SET` line 73) or "April" (`MONTHS` line 49): if the email says `"harmony hit Mia"` or `"In class, April cried"` (Wait: `"in April"` triggers `isDateContext` at line 183!), `"Harmony"` capitalized anywhere is **never flagged at all** (`SCHOOL_SET.has("harmony")` skips lines 163 and 222!).
  2. For hyphenated names (`lily-may`), `parts.some(p => known.has(p))` sets `knownHit = true` when `"may"` is in `known` (from speaker `"May"`), or vice versa: if pupil `"Lily"` is in `known` and the draft has lowercase `"lily-may"`, `n` is `"lily-may"` (not in `NAME_WORD_SET`, so flagged), **but** if speaker is `"Lily-May"`, `tokens("Lily-May")` produces single token `"lily-may"` (`TOKEN` regex line 117 allows `-` inside!). Then `known` only contains `"lily-may"`, so `"Lily"` or `"lily"` alone in the email has `parts = ["lily"]`, `known.has("lily")` is **false**! Lowercase `"lily"` leaks unflagged.
* **Fix:**
  1. In `knownNamesFrom` (line 154 & 166), split hyphenated tokens on `-` so `"Lily-May"` registers `"lily"` and `"may"`.
  2. Remove human given names (`harmony`, `christian` if any, `art`, `victoria`) from `SCHOOL_SET` (move to a rule that still flags if `knownHit`, and don't exclude `SCHOOL_SET`/`MONTHS` from `speakers`—line 154 already adds speakers, good, but line 210 lets `SCHOOL_SET` suppress lowercase `knownHit`!).

#### 3. [P1] `Always allow` saves un-normalized word, and `EmailCard` `useMemo` dependency joins with `"|"` (`src/components/EmailCard.tsx:71, 255`)
> `71: [parent, draft, child, knownNames, allow.join("|"), tickedTexts.join("|")],`
> `255: update({ nameCheckAllow: [...settings.nameCheckAllow, f.word] })`

* **Scenario:** Minor collision if `tickedTexts` contains `"|"` (stale memo). More importantly, if a teacher clicks `Always allow (not a name)` on a capitalized pupil surname or first name (since `capital` and `start` both return `canAlwaysAllow === true` on line 257!), that pupil's name is permanently allow-listed across **all future meetings** unless that pupil happens to be detected in `knownNames` of the future meeting (if the teacher types it manually into an email without it being in the transcript, `allow.has(n)` at line 212 suppresses it forever).
* **Fix:** Pass `allow` and `tickedTexts` arrays directly (or JSON.stringify) to `useMemo`, and warn clearly or restrict `canAlwaysAllow` when `f.word` is not in a known dictionary / is TitleCase single word.

#### 4. [P1] `speaker_clip` checks path shape but still follows symlinks/junctions (`src-tauri/src/commands.rs:528, 537`)
> `528: crate::retention::check_shape(&state.recordings_dir, std::path::Path::new(&meeting.audio_path))?;`
> `537: let bytes = sa_stt::speakers::speaker_clip(std::path::Path::new(&meeting.audio_path), &lines).map_err(err)?;`

* **Scenario:** `check_shape` only inspects the lexical path string (`parent() == recordings_dir` and `.wav` extension). Unlike `retention::remove_recording`, it never calls `real_dir` or opens with `FILE_FLAG_OPEN_REPARSE_POINT`. If `summaryai-recordings` or `<id>.wav` is replaced with a junction/symlink, `speaker_clip` follows it and returns audio bytes to the frontend.
* **Fix:** Resolve through `retention::real_dir(&state.recordings_dir)` and verify `!is_link_like(&symlink_metadata(&path)?)` (or open with `FILE_FLAG_OPEN_REPARSE_POINT`) before reading.

#### 5. [P1] Logs and `pending_deletions` retain file paths/errors past 21 days (`src-tauri/src/retention.rs:114, 116`)
> `114: log::warn!("could not delete a recording yet ({e}); will retry");`
> `116: store.deletion_failed(&p.path, &e)?;`

* **Scenario:** You removed `meeting.title` from `commands.rs:172` logs because logs outlive 21 days. Verify two things outside the attached files: (1) `audio_path` only ever uses a random UUID (`<uuid>.wav`) and never incorporates `title`, because `pending_deletions` keeps `p.path` when deletion fails; (2) log files themselves have rotation/retention so `mic_name` or error strings don't accumulate indefinitely.
* **Fix:** Ensure `audio_path` is strictly UUID-based and cap log file size/age on startup.

#### 6. [P2] CSP allows `<a href="mailto:...">` / external navigation if injected (`src-tauri/tauri.conf.json:24`)
> `24: "csp": "default-src 'self'; ... form-action 'none'; base-uri 'none'; object-src 'none'; frame-src 'none'"`

* **Scenario:** CSP does not restrict top-level navigation (`<a href="https://...">` or `window.location = ...`). While React escapes text by default, Tauri's `on_navigation` hook is the standard way to guarantee WebView2 can never navigate away from the app origin or leak data in query strings.
* **Fix:** Add an `on_navigation` handler on the WebView window in Rust that denies any URL other than the app's own `tauri://localhost` / `http://tauri.localhost` (and `devUrl` in debug).
