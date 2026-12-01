# Contributing to SchoolScribe

Thanks for helping. SchoolScribe is used by school staff, so the guiding rules are: **private, simple,
and light on the laptop**.

## Ground rules

- **Everything stays on the device.** No cloud services, accounts, analytics or new network addresses.
  The privacy test (`cargo test -p schoolscribe privacy`) must keep passing.
- **Keep Settings minimal.** Prefer a good default over a new option.
- **Light on the laptop.** Teachers are often in a Teams call while recording: live transcription uses
  at most 2 threads, and heavy work (minutes, Ask, speakers) runs only after recording stops.
- **Original code only.** Don't copy code from other meeting apps. Third-party models and libraries
  go in `THIRD_PARTY_NOTICES.md` with their licence.
- **Plain, friendly wording** in the app. Many users aren't technical.

## Project layout

```
src/                 React + TypeScript UI (src/api.ts is the only file that talks to Rust)
src-tauri/src/       App: commands, recording session, leak removal, retention, settings
src-tauri/crates/
  sa-audio/          Microphone + system audio capture, 16 kHz, crash-safe WAV
  sa-stt/            Voice detection + Parakeet speech-to-text, transcript cleaning, speakers
  sa-store/          SQLite storage and export
  sa-summary/        Local Gemma model: minutes, emails, Ask
  sa-detect/         Which apps use the microphone (Windows)
docs/                Spec, status log, design reviews
```

## Development

Requirements: Rust (stable), Node.js 22, CMake, and a C/C++ toolchain (Visual Studio Build Tools on
Windows, Xcode on Mac).

```powershell
corepack enable                        # once: provides pnpm (version pinned in package.json)
pnpm install
pnpm tauri dev                         # run the app
pnpm exec tsc --noEmit; pnpm test:ts   # UI typecheck + unit tests
cd src-tauri; cargo test --workspace   # Rust tests
```

On Windows, keep build output outside OneDrive (`$env:CARGO_TARGET_DIR`), and limit parallel jobs on
laptops (`$env:CARGO_BUILD_JOBS = 4`).

Some tests need the real AI models and are marked `#[ignore]`; see the comment on each test for the
environment variables it needs.

## Pull requests

- One topic per pull request, with tests for new behaviour.
- Describe what changed for the user and how you checked it.
- Update `CHANGELOG.md` under an "Unreleased" heading.
