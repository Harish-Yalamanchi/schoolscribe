# Research brief: new SchoolScribe features (design review before building)

SchoolScribe is a free, open-source, on-device meeting-notes app for teachers. Tauri 2 (Rust) + React 19.
Target: managed Windows 11 school laptop, Core Ultra 5 125U (15 W), 16 GB RAM, no admin rights,
usually in a Teams call while recording. Later a macOS version.

## What exists today (real code)
- `sa-audio`: cpal 0.18 mic + WASAPI loopback, 16 kHz mono mix, crash-safe WAV at
  `%USERPROFILE%\summaryai-recordings\<stamp>_<title>.wav` (the only file a meeting owns).
- `sa-stt`: Silero VAD + Parakeet TDT v3 live (2 threads). Post-meeting speaker grouping: WeSpeaker
  ResNet34 embeddings per line >= 1 s, average-linkage clustering, cosine >= 0.55 -> "Speaker 1..";
  lines already known as "You" (mic-only while call audio silent) are kept.
- `sa-store`: SQLite (rusqlite, WAL, foreign_keys ON). `meetings(id, title, started_at RFC3339 local
  with offset, ended_at, duration_ms, audio_path, status recording|done|interrupted, template)`,
  `segments(... speaker)`, `summaries(meeting_id, markdown)`. `delete_meeting` returns audio_path,
  caller removes the file if `path.starts_with(recordings_dir)`.
- `sa-summary`: llama-cpp-2, Gemma 4 E2B Q4_K_M, loaded per job (~3 GB) then dropped, 8k ctx,
  temp 0.3, only when not recording, below-normal priority.
- Commands run in Tauri; `start_recording(title, mic, captureSystem, template)` today has no consent
  check in Rust; UI shows an optional confirm. A red bar with Pause/Stop shows on every page.

## Owner's hard rules
1. Must survive Windows/macOS updates: documented stable OS APIs only; if something can fail, fail
   safe and tell the user (never silently record wrong or stop).
2. Detect online meetings without an app-name list. Never auto-record. Offer "call ended, stop
   recording?" when the call ends. A failed or partial scan counts as UNKNOWN, never "nobody on the mic".
3. Participant notice before every recording; Start disabled until the teacher confirms they told
   everyone; enforced in Rust too (one-use, short expiry).
4. Delete every meeting automatically after 21 days (rows + audio), at startup and periodically;
   manual delete removes files too; delete only exact files the app created; never follow
   symlinks/junctions; never recurse; crash-safe; a failed query never means "no live meetings";
   retry locked files.
5. No calendar import. No encryption keys/passphrases.
6. Speaker identification from voices only, post-meeting; teacher names speakers helped by a ▶ clip.
7. No chat. Only email drafting from a meeting (details below). Copy only, never send.
8. One summary model, no telemetry (verifiably), small app, Parakeet stays.

## Proposed designs — attack these

### A. Call detector (new crate `sa-detect`, trait `CallDetector { fn scan(&self) -> Scan }`)
Windows impl (windows-rs 0.62, already in the lock file via cpal). Dedicated thread, COM MTA,
poll every 3 s: `IMMDeviceEnumerator::EnumAudioEndpoints(eCapture, DEVICE_STATE_ACTIVE)` -> each
endpoint `Activate::<IAudioSessionManager2>` -> `GetSessionEnumerator` -> each `IAudioSessionControl`
cast to `IAudioSessionControl2`: skip `IsSystemSoundsSession`==S_OK, skip our own PID, take
`GetState()==AudioSessionStateActive` + `GetProcessId()`. Label = FileDescription from
`GetFileVersionInfoW` of `QueryFullProcessImageNameW(PROCESS_QUERY_LIMITED_INFORMATION)`, else exe stem.
Scan result: `Active(labels)` if >= 1 foreign active capture session (even if some endpoint failed),
`Idle` only if every step succeeded and none found, else `Unknown(reason)`.
Hysteresis: InCall after 2 consecutive Active scans; NoCall after 5 consecutive Idle (~15 s); Unknown
scans don't advance either streak; > 30 s of Unknown -> state Unknown shown in the UI.
UI: not recording + InCall -> banner "You seem to be in a call (Microsoft Teams). Record it?" ->
opens the notice screen (never starts). Recording + InCall->NoCall -> banner "The call seems to have
ended. Stop recording?" [Stop] [Keep recording] and taskbar flash (`request_user_attention`).
Questions: Does Teams/Zoom/Chrome keep the capture session Active while muted? Do some apps keep a
mic session active permanently (false prompts)? Is polling every 3 s light enough, or should we use
`IAudioSessionNotification`/`IAudioSessionEvents`? Pitfalls with MSIX Teams, Chrome's audio service
utility process, exclusive mode, virtual mics, Bluetooth hands-free endpoints?
macOS 14.2+: `kAudioHardwarePropertyProcessObjectList` + `kAudioProcessPropertyIsRunningInput` +
`kAudioProcessPropertyPID` — is that right and documented?

### B. Participant notice
Full-window screen "Recording is off. Tell everyone first." with an editable script (Read aloud /
Copy for the call chat), a checkbox "I have told everyone in the room and on the call", Start
disabled until ticked. Rust: `confirm_participants_told() -> token` (uuid v4, kept in AppState with
Instant, expires after 120 s, single use); `start_recording(..., consent_token)` rejects missing,
expired, reused. Remove the existing "reminder on/off" setting (always on).

### C. 21-day deletion
New table `pending_deletions(path TEXT PRIMARY KEY, queued_at)`. Delete = one transaction: insert
audio_path into pending_deletions, delete the meeting row (cascades segments/summary). Then
`purge_pending`: for each path, refuse unless (a) parent == recordings_dir exactly (no deeper),
(b) extension .wav, (c) `symlink_metadata` is a regular file and has no FILE_ATTRIBUTE_REPARSE_POINT,
(d) recordings_dir itself isn't a reparse point; remove; NotFound = done; sharing violation = keep
for retry; refused paths are dropped with a log line. Retention: parse ended_at||started_at in Rust,
age >= 21 days, status != recording and id != active session; list failure -> skip this round, retry.
Runs at startup and every hour. Also `PRAGMA secure_delete=ON` + WAL checkpoint after deletes, and
remove meeting titles from log lines (titles can contain pupil names and logs outlive 21 days).

### D. Speaker ▶ clip
`speaker_clip(meeting_id, speaker) -> tauri::ipc::Response(bytes)`: a WAV (<= 6 s) cut from that
speaker's longest line; UI plays it from a Blob URL (CSP gains `media-src blob:`).

### E. Email drafting (no chat)
Rust parses the stored summary Markdown into points `{id, section, text}`. Teacher ticks points,
picks audience (parent/carer, colleague, leadership); for parent also types the child's name.
`draft_email(meeting_id, point_ids, audience, child_name)` builds the prompt ONLY from those points
(model never sees the transcript), refuses while recording. Editable textarea with tools: Shorten,
More formal, Fix clarity (model sees only the current draft), Insert action items (no AI).
Parent name check (pure TS, unit-tested), runs on every change; Copy (and Ctrl+C/cut/drag) blocked
until every flag is approved and the teacher ticks "This email only mentions <child>". Flags:
(1) any word with an uppercase first letter (Unicode \p{Lu}) not at sentence start and not in a
school allowlist (days, Term, Year, Maths, NAPLAN...); (2) sentence-start capitalised words not in a
~400-word common-starter list; (3) word after Mr/Mrs/Ms/Miss/Mx/Dr with or without "."; (4) ALL-CAPS
words not in the allowlist; (5) month names that are also names (April, May, June, August) unless
next to a day number; (6) any case-insensitive match (incl. possessive 's) of "known names":
speaker names + capitalised non-allowlist words from the transcript. Child's name parts and the
teacher's sign-off are allowed. Approvals reset on any edit, audience or meeting change.
Prompts for Gemma 4 E2B: what format makes a 2B model reliable (greeting, 3-6 sentences, no
invented facts, no names except the child's)?

Answer per section A-E: what is wrong, what is missing, concrete fixes. Rank the top 5 risks.
