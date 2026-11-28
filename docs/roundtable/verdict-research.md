# Research verdict (written by Claude as challenger, 28 Nov 2026)

Panel: GPT 6.2 Sol Pro, Gemini 4 Hydrogen, Grok 4.20, DeepSeek V4.1 Flash. 2 rounds, ~US$0.17.
Transcript: `research.md`. Brief: `brief-research.md`. Challenge: `challenge-research-1.md`.

## Decisions

### A. Microphone-activity detector (`sa-detect`)
- Keep the documented WASAPI session scan (fresh `IMMDeviceEnumerator` → every active capture endpoint
  → fresh `IAudioSessionManager2` → `GetSessionEnumerator` every 3 s). Panel agreed it is the right API.
- **Wording changed (all four agreed):** it detects *another app using the microphone*, not a call.
  "Microsoft Teams is using the microphone. Record this meeting?" / "Microsoft Teams stopped using the
  microphone. Stop recording?". Never starts or stops anything by itself.
- Scan = `Active(apps)` (positive evidence even if another endpoint failed) / `Idle` (every step
  succeeded, nothing found) / `Unknown`. **Unknown resets both streaks** (GPT). Start hint after 2
  Active scans; end hint after 5 complete Idle scans of the apps seen during the recording.
- Rejected my "ignore PIDs active > 10 min before the notice" idea: Gemini (lobby wait) and GPT
  (Chrome audio utility serving two tabs) broke it. Without it, an always-on mic app just means no end
  hint — fail-safe: recording continues, red bar stays.
- "Not now" snoozes until that activity ends.
- GPT's enumerator-snapshot concern: unverified either way; **tested live** instead (see STATUS).
  A missed session can only cause a wrong *question*, never an action.
- Mute behaviour of Teams/Zoom/browsers: nobody knew. To test with real calls (owner).
- macOS: trait + stub returning Unknown; plan for `kAudioHardwarePropertyProcessObjectList` +
  `kAudioProcessPropertyIsRunningInput` (14.2+), to verify on a Mac.

### B. Participant notice
- Full-window notice, Start disabled until ticked; Rust token (uuid v4, 120 s, single use, consumed
  atomically with the recorder reservation under the phase lock, also on a failed start).
- Rejected Grok's binding to (mic, captureSystem): telling people doesn't depend on the device; GPT and
  Grok then agreed. Our script already says online participants are recorded.
- Accepted (Gemini): "Copy notice" on the red bar for late joiners; script mentions the 21-day deletion.

### C. Deletion
- Accepted: crash-safe queue table in the same transaction as the row delete; retry locked files;
  surface files that can't be deleted.
- Delete through one handle: open with `FILE_FLAG_OPEN_REPARSE_POINT | FILE_FLAG_BACKUP_SEMANTICS`,
  reject reparse points/directories, check `GetFinalPathNameByHandleW` == canonical recordings
  folder + exact name, then `SetFileInformationByHandle(FileDispositionInfo)` on that handle.
- **Rejected file IDs** (GPT's "sync client restores a different WAV at the same name"): the folder is
  not synced, the name is the app's own timestamped name, and refusing a restored copy would keep
  pupil audio past 21 days — worse than deleting it. Grok conceded.
- `secure_delete=ON`, WAL checkpoint after deletes, titles removed from logs (not forensic erasure;
  said so in docs). "Delete audio now (keep notes)" per meeting (Gemini). "Deletes on …" in the list.

### D. Speaker clip
- Pick a clean 2–8 s line (highest RMS), cut ≤ 6 s; id-based (no paths from the UI); Blob URL revoked
  on replace/unmount (Gemini, GPT).

### E. Email drafting
- Model sees only the ticked points (point ids resolved in Rust from the stored summary).
- Greeting and sign-off added in code; output stripped of preambles/fences/Subject/greetings (DeepSeek).
- Prompts: DeepSeek's (adapted). Temperature 0.2.
- Name check runs on the final draft (what is copied) and also marks ticked points in parent mode.
  Rejected Grok's first rule (check only non-selected words) — backwards; he withdrew it.
- Allowlist with Australian school terms (Gemini's list) + "Always allow" words saved in settings;
  these never suppress title+name ("Mr X") or known meeting names (DeepSeek).
- Extra deterministic guard: numbers/months in the draft that are not in the ticked points are flagged.
- Clipboard blocking is a speed bump against mistakes, not a security boundary (GPT) — documented.
