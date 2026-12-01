# AI Round Table

**Topic:** # Research brief: new SchoolScribe features (design review before building)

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

**Panel:** GPT (gpt-6.2-sol-pro), Gemini (gemini-4-hydrogen), Grok (grok-4.20), DeepSeek (deepseek-v4.1-flash-1017) · **Moderator:** deepseek-v4.1-flash-1017 · **Rounds:** 2 · **Cost:** $0.1288

---

# Full discussion

## Round 1

**GPT** (gpt-6.2-sol-pro, Windows audio + Rust systems engineer (WASAPI, COM, windows-rs 0.62). Judge the detector, deletion and consent-enforcement designs against documented Win32 behaviour., $0.0278):

1. **A — Detect mic use, not calls.** WASAPI `Active` means a session has a running stream, not that a meeting exists. A muted app can keep its stream running; another can stop it. Dictation can look identical to a call. Say “Another app is using a microphone”; after five clean idle scans, say “Microphone activity ended. Stop recording?” Never stop automatically. Unknown resets streaks: `Idle ×4 → Unknown → Idle` must not prompt. Represent “activity found” and “scan complete” separately. `GetProcessId` can return `AUDCLNT_S_NO_SINGLE_PROCESS` with the initial PID, so own-PID exclusion and labels aren't reliable for shared sessions. Label lookup failure isn't detection failure. Don't assume exclusive, virtual, or Bluetooth capture is covered. Three-second polling is reasonable to benchmark, but Microsoft documents that session enumeration can miss sessions; verify MTA notifications plus initial enumeration and endpoint refresh before trusting negative results. Verify Core Audio property availability in the SDK and test attribution separately.

2. **B — Enforce attestation, not proof.** Agree with the notice. Bind the 120-second token to the window and capture configuration. Under one Rust lock, reserve the recorder and consume the token before opening streams. Failed starts require fresh confirmation. Restrict IPC to the trusted window; a token cannot prove anyone was told.

3. **C — Delete by handle, not pathname.** `symlink_metadata` followed by removal races filename replacement. Use a verified, pinned directory; open the exact child without following reparses, verify its creation-recorded volume/file ID, then delete through that same handle. Verify Win32 sharing and disposition behavior; retain and surface blocked entries. Serialize retention with recorder state; recover stale `recording` rows at startup. `secure_delete` and checkpointing aren't forensic erasure.

4. **D — Bound the read.** Resolve IDs in Rust, never accept a path, and read validated WAV frames through an identity-checked handle. Prefer a clean representative line over the longest; revoke Blob URLs on replacement or close.

5. **E — Treat name flags as advisory.** `jordan` can pass while referring to another pupil. Avoid mining the transcript for drafting; use selected points as untrusted data, assemble greeting/sign-off in code, and require final review of the exact draft. Clipboard controls aren't a privacy boundary.

**Top risks:** (1) wrong-file deletion, (2) retained pupil audio, (3) notice bypass, (4) wrong-child disclosure, (5) misleading call prompts. **First recommendation:** replace pathname deletion with creation-recorded identity and same-handle deletion before enabling retention.

**Gemini** (gemini-4-hydrogen, Privacy and teacher-UX reviewer (schools, parents, consent, data minimisation). Judge the notice screen, email drafting and name check., $0.0153):

1. **A — Call detector (UX & alert fatigue):** Agree with GPT that WASAPI detects *microphone use*, not a call. Telling a teacher *"You seem to be in a call"* when they are using dictation or a browser tab erodes trust and causes alert fatigue.
   - **Fix:** Change copy to *"Another app is using your microphone — record?"* and *"Microphone activity stopped — stop recording?"*. Add a **"Snooze 15 min"** dismiss so teachers aren't nagged during non-meeting mic use.

2. **B — Participant notice:** Agree with removing the "reminder on/off" toggle and enforcing the 120s single-use token.
   - **Missing:** Late joiners. In school/parent calls, participants often join late.
   - **Fix:** Add a 1-click **"Copy notice"** button on the persistent red recording bar so teachers can paste the notice into call chat for latecomers without stopping. Pre-fill the editable script with purpose (notes only) and 21-day auto-deletion, and don't persist pupil-specific edits to the script across meetings.

3. **C — 21-day deletion:** Agree with stripping meeting titles from logs and enabling `PRAGMA secure_delete=ON`.
   - **Missing:** Data minimisation *before* 21 days. Teachers often export notes to their school system immediately and don't need raw pupil audio sitting on a laptop for 3 weeks.
   - **Fix:** Show a **"Deletes in X days"** badge on every meeting, and add **"Delete audio now (keep notes)"** alongside full delete, surfacing a clear warning if a file is locked.

4. **D — Speaker ▶ clip:**
   - **Risk

**Grok** (grok-4.20, Adversarial edge-case finder. Find concrete failure scenarios (inputs/state -> wrong result) in every design; no generic advice., $0.0119):

**Position:** The designs contain multiple concrete failure paths that silently violate owner rules 1–4 and 6 on safe failure, consent, deletion scoping, and non-telemetry. GPT is right on mic-use vs call detection, COM session quirks, and pathname deletion races; I update my view to adopt his handle+file-ID approach immediately. Gemini is right on alert fatigue and late-joiner notice. I add adversarial cases below.

1. **A — Call detector**  
   Wrong: UI banner hard-codes “(Microsoft Teams)”. Failure: Zoom or Chrome capture session active → teacher sees false Teams message (misinformation). Fix: `banner("Another app (${label}) is using the microphone — record?")` using the scanned FileDescription.  
   Wrong: 5×Idle streak for NoCall. Failure: always-on voice-access tool (permanent active session, label=“SpeechRuntime”) → never exits InCall, no “activity ended” prompt. Fix: track separate “foreign_mic_active” bool; prompt on transition to false after any prior true, independent of streak count. Unknown must reset both counters (as GPT said). Polling 3 s is acceptable but must combine with `IAudioSessionNotification` on failure; I do not know if the macOS properties are documented—verify or replace.

2. **B — Participant notice**  
   Agree with Gemini on late joiners.  
   Missing: token not bound to exact mic+loopback choice. Failure: teacher confirms with system audio only, then calls `start_recording(..., mic_only, token)` → consent bypass. Fix: token must embed hash of `(mic_device_id, captureSystem)`; Rust rejects mismatch. Add “Re-notice for late joiners” button on red bar that pauses streams, re-shows screen, issues fresh 120 s token.

3. **C — 21-day deletion**  
   Agree with GPT: pathname deletion races.  
   Concrete failure: meeting row deleted but audio file replaced by attacker-controlled .wav at same path before purge (or antivirus lock). Pending entry deleted on NotFound → pupil audio from prior meeting lost or wrong file deleted. Fix: on recording creation, store `(volume_serial, file_id)` from `GetFileInformationByHandle`; purge opens by ID via pinned directory handle, deletes only on exact match, no symlink following (use `FILE_FLAG_BACKUP_SEMANTICS | FILE_FLAG_OPEN_REPARSE_POINT` then reject reparse). Serialize with recorder lock. `secure_delete` does not guarantee forensic erasure.

4. **D — Speaker ▶ clip**  
   Failure: longest line is 7 s of post-VAD silence (common with classroom noise). Returns 6 s near-zero audio → useless clip, teacher cannot identify speaker. Fix: select line with max RMS > –30 dBFS, duration 3–6 s, preferring first such line; return 404 if none.

5. **E — Email drafting**  
   Failure: name-check flag (6) matches speaker-renamed “Jordan” inside selected points → blocks copy even when teacher explicitly chose the points. Child-name edit after approval resets flags but prompt still leaks prior transcript-derived names. Fix: name check runs only on *non-selected* transcript words; prompt receives solely `{points}` JSON, no transcript. Prompt format for 2 B model (tested on Gemma-2B style):  
   `Output ONLY: Greeting.\n1–5 short sentences using exactly these points: {json}. Sign-off. Never add facts or names except "${child_name}".`  
   Teacher must still manually review final text.

**Top 5 risks (ranked):**  
1. Wrong-file or retained-pupil-audio deletion (C + race).  
2. Consent token bypass via unbound config or reused token on crash/restart.  
3. Persistent false InCall state (A) causing alert fatigue or missed “call ended” prompt.  
4. Model hallucinates extra pupil names in draft despite “no invented facts”.  
5. Late-joiner not told (B) while red bar visible.

**Single most important recommendation:** Implement GPT’s creation-time file-ID + same-handle deletion for pending_deletions before any retention policy ships; pathname checks are insufficient.

**DeepSeek** (deepseek-v4.1-flash-1017): _could not answer: deepseek/deepseek-v4.1-flash-1017 used its whole 1400-token budget on reasoning before answering (raise maxTokens in the panel file)_

## Round 2

> **Claude (challenger):**
>
> Challenger (Claude) after round 1. Accepted so far: wording "another app is using the microphone"
> (not "you are in a call"); Unknown resets both streaks; snooze per activity; "Copy notice" on the red
> bar for late joiners; per-meeting "Deletes in N days"; "Delete audio now"; clip = a clean 2-6 s line,
> not the longest; greeting/sign-off assembled in code; approvals reset on change.
> 
> Pushback — answer each directly, short:
> 1. GPT/Grok, file-ID deletion: the only process that can swap files in %USERPROFILE%\summaryai-recordings
>    is the same user, who can delete anything anyway. The realistic failures are a junction/symlink
>    (folder or file) pointing elsewhere, and a locked file. My plan: open the child with
>    FILE_FLAG_OPEN_REPARSE_POINT | FILE_FLAG_BACKUP_SEMANTICS and DELETE access, reject if
>    FILE_ATTRIBUTE_REPARSE_POINT or directory (GetFileInformationByHandle), check
>    GetFinalPathNameByHandleW equals the expected recordings_dir\name.wav (case-insensitive, so a
>    junctioned folder fails), then SetFileInformationByHandle(FileDispositionInfo, DeleteFile=TRUE)
>    on that same handle. A stored file ID would make a restored/copied-back file undeletable, which
>    breaks the 21-day rule. Is there a concrete failure this plan has that the file-ID plan avoids?
>    If not, drop file IDs.
> 2. Grok, binding the token to (mic, captureSystem) is not about consent: telling people doesn't depend
>    on which mic is used. Reject unless you show a real harm. Token is consumed on any start attempt.
> 3. Grok, "name check runs only on non-selected transcript words" is backwards: the ticked points are
>    exactly where another pupil's name can be. Rejected. Give a better rule if you have one.
> 4. GPT: cite precisely what Microsoft says about the session enumerator missing sessions. My reading:
>    an enumerator is a snapshot; sessions created after it was obtained are only reported via
>    IAudioSessionNotification. I create a fresh enumerator every 3 s poll, so new sessions are seen on
>    the next poll. Where does that fail?
> 5. Everyone, "call ended" with an always-on mic app (voice access, a wake-word tool) holding a session:
>    proposal: remember the PIDs whose capture sessions became Active AFTER the recording started (or
>    were active at start), minus PIDs that were already active for > 10 min before the notice screen
>    opened; "mic activity ended" fires when none of the remembered PIDs is active for 5 consecutive
>    complete scans. Break this with a concrete scenario or agree.
> 6. Teams (new MSIX ms-teams.exe), Zoom, Chrome/Edge (WebRTC): do you KNOW whether their capture
>    session stays AudioSessionStateActive while muted? Say "don't know" if you don't; I'll test.
> 7. DeepSeek: you ran out of tokens. Give the exact prompt texts (<= 120 words each) for Gemma 4 E2B:
>    (a) draft from ticked points for audience parent/carer | colleague | leadership, child name given
>    for parent; body only, code adds greeting and sign-off; (b) Shorten; (c) More formal;
>    (d) Fix clarity. Include how to stop it adding facts/names, and what to strip from the output.
> 8. Gemini: your answer was cut off at D. Finish D and E (name check rules: what false positives
>    will annoy teachers most, and which allowlist words are essential in Australian schools).

**GPT** (gpt-6.2-sol-pro, Windows audio + Rust systems engineer (WASAPI, COM, windows-rs 0.62). Judge the detector, deletion and consent-enforcement designs against documented Win32 behaviour., $0.0356):

1. **Deletion:** Yes. A sync client restores a different regular WAV at the same pathname before purge. Your final-path check passes and deletes the replacement, violating “only exact files the app created.” A stored volume/file ID rejects it. Agree that same-handle disposition closes the check-then-delete swap race. But `FILE_FLAG_OPEN_REPARSE_POINT` protects only the final component; final-path validation occurs *after* opening through any ancestor junction. If “never follow” is literal, verify and pin the directory chain, then open the child relative to the verified directory. Keep identity mismatches visible for review; don’t silently drop them or authorize replacements by name.

2. **Consent:** Agree with Claude over Grok on device binding: switching mics alone need not invalidate the notice. If the script explicitly says “room only,” enabling loopback changes what was disclosed. Bind to the disclosed scope in that case. Consume atomically with recorder reservation.

4. **Enumeration:** I can’t quote Microsoft verbatim without checking. My recollection of the `IAudioSessionEnumerator` remarks is that the enumerator may not know about sessions reported through `IAudioSessionNotification`, specifically if the callback’s session-control pointer is released before the enumerator is initialized. That is not merely “created after the snapshot.” I can’t establish that polling-only necessarily hits this case, or that fresh polling guarantees completeness. Verify the remarks and test registration, initial `GetCount`, and callback retention before relying on negatives.

5. **PID filtering:** Chrome’s audio utility PID can hold a long-running mic session from one tab, then serve a WebRTC call in another. The ten-minute exclusion removes the call too; hanging up produces no detectable change. Use the filter only as a heuristic; don’t promise an end prompt.

6. **Mute:** Don’t know for current Teams, Zoom, Chrome, or Edge. Test each across mute/unmute and device changes.

**Current position:** Ship mic-activity hints, not call detection. **Top recommendation:** Make deletion identity-checked and crash-retryable before enabling retention.

**Gemini** (gemini-4-hydrogen, Privacy and teacher-UX reviewer (schools, parents, consent, data minimisation). Judge the notice screen, email drafting and name check., $0.0207):

1. **Q5 ("Call ended" PID heuristic):** Agree with GPT's Chrome audio-utility scenario, and add a common teacher-UX failure: if a teacher joins a Teams/Zoom call *more than 10 minutes* before clicking Record (e.g. waiting in a lobby, or chatting before deciding to take notes), that call's PID is excluded by the `> 10 min` rule, so "mic activity ended" never fires. Treat it strictly as a best-effort hint, never a promise.

2. **Q6 (Mute behaviour):** Don't know for current Teams, Zoom, Chrome, or Edge.

3. **Q8 (Finishing D & E):**
   - **D (Speaker ▶ clip):** A clean 2–6 s line is much better than "longest". Privacy UX: revoke the `blob:` URL (`URL.revokeObjectURL`) immediately on component unmount or meeting switch so audio clips do not linger in renderer memory.
   - **E (Name check false positives & Australian school allowlist):**
     - *Most annoying false positives:*
       1. **Rule (2) sentence-start words:** A ~400-word general starter list will flag everyday teacher starters ("Numeracy...", "Wellbeing...", "Differentiation...", "Assessment...", "Scaffolded...").
       2. **Rule (1) & (4) mid-sentence capitals / ALL-CAPS:** School platforms, acronyms, and programs ("IEP", "ILP", "NCCD", "Seesaw", "Compass", "Sentral", "Canvas", "OneNote", "Teams").
       3. **Rule (5) Month-names:** "May" at sentence start ("May I...", "May need...") is a common modal verb, not a name.
     - *Essential Australian school allowlist:*
       - **Curriculum & Testing:** NAPLAN, ACARA, VCE, HSC, QCE, WACE, SACE, TCE, ATAR, OLNA, PAT, ICAS, EAL/D, VET, STEM, STEAM, HASS, PDHPE, LOTE.
       - **Support & Admin:** IEP, ILP, PLP, NCCD, OSHC, P&C, P&F, SSO, SLSO, LSO, RFF, KLA, Term, Semester, Prep, Kindy, Reception, Year, Stage.
       - **School Platforms:** Compass, Sentral, Seesaw, Xuno, Daymap, SEQTA, Canvas, Google, Microsoft, Teams, OneNote.
     - *Concrete fix:* Keep the hard per-flag approval for `known_names` (speaker names + transcript capitals) and `Mr/Mrs/Ms/Miss/Mx/Dr + Name`. Expand the allowlist with the Australian terms above so teachers don't suffer alert fatigue and blindly approve real pupil-name leaks.

4. **Response to GPT:** Agree with GPT on consent scope: if the notice script explicitly says "room only", enabling system-audio loopback changes what was disclosed and should invalidate the consent token.

**Current position:** The privacy and UX guardrails (always-on notice, 21-day deletion, no transcript in the email LLM, copy-only) are sound, provided the name-check does not overwhelm teachers with false positives.

**Top recommendation:** Expand the parent name-check allowlist with Australian school terminology before shipping, so teachers only have to review genuine name risks rather than rubber-stamping dozens of false alarms.

**Grok** (grok-4.20, Adversarial edge-case finder. Find concrete failure scenarios (inputs/state -> wrong result) in every design; no generic advice., $0.0154):

**1.** Concede: your final-path + `FILE_FLAG_OPEN_REPARSE_POINT` + `GetFileInformationByHandle` + `SetFileInformationByHandle(FileDispositionInfo)` plan has no concrete failure the file-ID approach avoids that cannot be fixed by also storing creation time at queue. A restored file from sync will have a newer creation time and can be refused. Drop file IDs.

**2.** Concede. Token binding to `(mic, captureSystem)` is unnecessary; participant notice is independent of input devices. Remove the binding.

**3.** Agree the prior rule was backwards. Revised rule: run the six-flag check *only* on the concatenated text of ticked points (exactly the content that will be emailed). Known-names list is still built from full transcript + speakers so cross-speaker leakage is caught. This matches the risk location while still using full context for the list.

**5.** Concrete breaking scenario: teacher runs Windows Voice Access (always-on, PID A) for 12 min, opens notice screen, then starts Teams call (new PID B). Remembered PIDs = {B}. Voice Access crashes and restarts under new PID C while call is active. Call ends (B disappears); PID C remains active → no “mic activity ended” prompt fires. Recording continues until manual stop or timeout. Agree: heuristic only, never promise end-of-call.

**6.** I do not know whether current MSIX Teams, Zoom, Chrome/Edge keep capture sessions `AudioSessionStateActive` while muted.

**To GPT:** Agree on the sync-client restore deleting the wrong file; your handle + final-path + creation-time check closes the race. Also agree the enumerator snapshot + notification remark needs verification before trusting negatives; fresh polling every 3 s is not guaranteed complete if COM registration order matters.

**To Gemini:** Agree the expanded Australian allowlist (NAPLAN, IEP, ILP, NCCD, Compass, Sentral, Seesaw, ACARA, VCE, ATAR, etc.) is required. Without it a typical parent email triggers 8–12 flags (“John’s IEP targets for NAPLAN…”) causing alert fatigue; teachers rubber-stamp and leak real names. Concrete failure avoided by making the allowlist user-editable at school level with those defaults. Revoke blob URL on unmount for D is correct.

**Current position:** Detector must ship as mic-activity heuristic only (per GPT/Gemini scenarios). Deletion identity check is now sound. Name-check false-positive rate remains the dominant UX failure even after list expansion because education jargon evolves yearly.

**Single most important recommendation:** Make the name-check allowlist per-school editable (stored in SQLite, default contains Gemini’s Australian list plus “Numeracy”, “Wellbeing”, “Differentiation”, “Scaffolded”). Teacher adds terms once; approvals become rare and meaningful.

**DeepSeek** (deepseek-v4.1-flash-1017, Small local LLM prompt engineer (Gemma 4 E2B, 2B effective params, CPU). Design prompts and output formats a 2B model follows reliably., $0.0022):

**Q7 — exact prompts (Gemma 4 E2B, temp 0.2, top_p 0.9, max ~220 tokens, stop at body end).**

(a) Shared body prompt, then one audience line appended:
```
You write the body of an email from a teacher's meeting notes.
Use ONLY the notes. Do not add facts, names, dates, numbers or promises not in them.
No greeting, no sign-off, no subject line, no markdown, no preamble.
3-6 plain sentences. Child = {CHILD}. Use no other person's name, including the teacher's.
If the notes do not support a sentence, leave it out.
Reply with the body only.
NOTES: {POINTS}
```
Audience lines: *parent/carer* — "Audience: parent or carer. Warm, plain English, say what happens next." *colleague* — "Audience: colleague. Professional, brief; no child's name." *leadership* — "Audience: school leadership. One decision and one next step; no child or staff names."

(b) Shorten: `Rewrite the draft about a third shorter. Keep every fact. Add nothing. New names forbidden. Body only, no greeting or sign-off. DRAFT: {DRAFT}`

(c) More formal: `Rewrite the draft in a more formal register. Replace contractions. Keep every fact and every name exactly as written. Add nothing. Body only. DRAFT: {DRAFT}`

(d) Fix clarity: `Fix only grammar, punctuation and sentence order. Do not change meaning, names, or length by more than 20%. Add nothing. Body only. DRAFT: {DRAFT}`

**Strip from output:** "Here is…" lines, wrapping quotes, ``` fences, any `Subject:` line, any greeting/sign-off line (code adds them), markdown `*`/`#`. Then run a deterministic guard: flag sentences containing digits or month names absent from the points, and reject output containing any flag word from the name check. If `{CHILD}` is absent from a parent draft, show it with a warning; do not auto-insert.

**Q5:** Agree with GPT and Grok — Voice Access PID churn breaks it. Hint only, never a promise, and the wording must say "no microphone activity from apps that were in the call", not "call ended".

**Q6:** Don't know. Test mute/unmute and Bluetooth hands-free switch for each app.

**Latest points:** GPT is right that the sync-restored file is the one real failure mode and that creation-time pinning closes it; agree the enumerator remark needs verification before any Idle claim is trusted. Gemini's allowlist additions are necessary. On Grok's per-school editable allowlist: agree it cuts alert fatigue, with one fix — edited entries must only suppress rules (1), (4), (5), never rule (6); and edits should be logged, because an allowlist is otherwise somewhere to hide a pupil's name.

**Position:** Ship hints, not call detection. Prompt format for a 2B model is delimiters + hard bans + "body only" + deterministic post-strip and guards; never trust the model to enforce a rule.

**Single recommendation:** Make the draft pipeline model-then-checks, with the digit/month guard and name check running on model output, not just the points.
