# SchoolScribe — v0.1 spec

## Rules for everyone writing code here
- **Clean room.** SchoolScribe is written from scratch. Do **not** open, read, search or copy anything
  from the older app in `C:\Users\10955248\Downloads\cjc-meet` (or any other meeting-app source).
  Use only this spec, library documentation (docs.rs, official repos/examples) and your own knowledge.
- Only edit the files your task owns. Contracts (public signatures in `crates/*/src/lib.rs`,
  `src/api.ts`) don't change without the integrator.
- Build output goes outside the project: `$env:CARGO_TARGET_DIR="$env:USERPROFILE\summaryai-target"`.
- Errors: Rust `anyhow::Result` with human-readable context; UI shows friendly messages.

## v0.1 scope (start simple)
Record mic + system audio → live transcript on screen → stop → meeting saved and listed → open a
meeting to read, copy, export (.txt/.md), rename, delete. Download the speech model from the app.
Later: v0.2 local summaries (llama.cpp + Gemma), v0.3 You/Others + speaker names, v0.4 installer
that downloads models.

## Architecture
```
src-tauri/
  src/            app crate: lib.rs (setup), commands.rs (Tauri commands), session.rs
                  (recording session: audio → transcriber → store → events), guard.rs
                  (keep-awake, disk space)
  crates/
    sa-audio/     capture mic + WASAPI loopback, resample to 16 kHz mono, mix, crash-safe WAV
    sa-stt/       Silero VAD + Parakeet TDT v3 (sherpa-onnx), model download
    sa-store/     SQLite (rusqlite, bundled), export, deletion queue
    sa-summary/   llama.cpp + Gemma 4 E2B: minutes, email drafts (email.rs)
    sa-detect/    which other apps use the microphone (trait MicActivitySource; Windows: WASAPI
                  sessions; other systems: Unknown until ported)
src/              React + Vite + TypeScript UI; src/api.ts is the only invoke/listen caller
```

## Data locations (Windows)
- App data: `%APPDATA%\com.summaryai.app\` → `summaryai.db`, `models\`
- Recordings: `%USERPROFILE%\summaryai-recordings\<yyyy-mm-dd_hh-mm>_<title>.wav`
  (not Documents: Defender Controlled Folder Access blocks unknown apps there).

## Behaviour requirements
- Skip virtual microphones by default (names containing e.g. "Sharing Audio", "Virtual", "VB-Audio",
  "CABLE", "Voicemeeter", "EShare", "Teams Audio", "Steam Streaming", "NVIDIA Broadcast" is NOT virtual
  for this purpose). Prefer the Windows default if it's real; otherwise the first real mic.
- Warn ("recording-warning" kind "mic-silent") if call audio is present for 45 s while the mic stays
  near-silent.
- Keep the PC awake while recording; refuse to start under 500 MB free; warn under 200 MB.
- WAV is flushed (header updated) every ~5 s so a crash keeps the audio.
- Closing the window while recording asks first (doesn't silently stop).
- Recording indicator always visible while recording.

## Light on the laptop (owner requirement, 27 Nov)
School laptops must never freeze because of SchoolScribe (a Teams call runs at the same time).
- Live transcription: at most 2 CPU threads, thread priority below normal.
- Summaries run only after a recording has stopped, never during one; at most half the cores
  (max 4), below-normal priority, cancellable; the Gemma model (~3 GB RAM) is loaded only for the
  summary and freed straight after.
- Check free RAM before loading a model (Gemma needs ~4 GB free); otherwise explain and don't load.
- Free the speech model after a recording stops; nothing heavy runs while the app is idle.
- Measure CPU/RAM during a 1-hour test recording before each release.

## Models (sherpa-onnx releases on GitHub)
- `https://github.com/k2-fsa/sherpa-onnx/releases/download/asr-models/sherpa-onnx-nemo-parakeet-tdt-0.6b-v3-int8.tar.bz2`
  (487,211,443 bytes) → encoder.int8.onnx, decoder.int8.onnx, joiner.int8.onnx, tokens.txt. CC-BY-4.0 (NVIDIA).
- `https://github.com/k2-fsa/sherpa-onnx/releases/download/asr-models/silero_vad.onnx` (643,854 bytes). MIT.

## v0.4 safety features (owner requirements, 28 Nov)
Design and decisions: `docs/roundtable/verdict-research.md`; reviews: `docs/roundtable/review*-triage.md`.
- **OS APIs:** documented, stable APIs only (Core Audio sessions, CreateFileW/GetFinalPathNameByHandleW/
  SetFileInformationByHandle, version resources). No registry or window scraping. Anything that can
  fail fails safe and says so.
- **Microphone activity hints** (`sa-detect`): every 3 s, every active capture endpoint →
  `IAudioSessionManager2` → active `IAudioSessionControl2` sessions of other processes. No app-name
  list; names (FileDescription / exe name) only label the question. Failed or partial scans that find
  nobody are *Unknown* and reset all streaks. Offer to record after 2 scans; while recording, ask
  "stop?" when every app seen during the recording has been absent for 5 complete scans. Never records
  or stops by itself. Wording says "is using the microphone", not "you are in a call". Can be turned off.
- **Participant notice:** full-window "Recording is off. Tell everyone first." before *every* recording,
  editable script (read aloud / copy for the call chat), Start disabled until ticked. Rust enforces a
  one-use, 2-minute token in `start_recording` (consumed under the phase lock). Red bar on every page
  while recording, with Stop and "Copy notice" for late joiners.
- **21-day deletion** (`retention.rs`): every meeting is deleted 21 days after it started (rows + audio),
  at start-up and hourly. Audio paths are queued in `pending_deletions` in the same transaction as the
  row delete; files are deleted only if exactly `<recordings>\<name>.wav`, through one handle opened
  without following reparse points, after checking it is a plain file whose real path is inside the
  (cached real) recordings folder. Locked/missing → stays queued, shown in Settings. SQLite
  `secure_delete=ON` + WAL checkpoint; no titles in logs. Manual "Delete" and "Delete audio now".
- **No calendar import. No encryption keys or passphrases.**
- **Speakers:** voices only, after the meeting; ▶ plays a ≤ 6 s clip (loudest 2–8 s line, in memory).
- **Email drafting (no chat):** tick points from the minutes (parsed in Rust; the model sees only those
  points, edit tools only the draft body), audience parent/carer · colleague · leadership, local model
  drafts, Shorten / More formal / Fix clarity / Insert action items (no AI). Copy only, never send.
  Parent emails: name check (`src/lib/nameCheck.ts`) + "only mentions <child>" confirmation before Copy;
  Ctrl+C, cut, drag and the context menu are blocked until then; approvals tied to the exact text.
- **No telemetry, verifiably:** `cargo test -p schoolscribe privacy` checks source URLs, HTTP clients in
  Cargo.lock, raw sockets and the CSP.
- **macOS later:** implement `MicActivitySource` with `kAudioHardwarePropertyProcessObjectList` +
  `kAudioProcessPropertyIsRunningInput` (14.2+), audio capture via Core Audio process taps, and a
  no-follow `openat`/`unlinkat` delete.
