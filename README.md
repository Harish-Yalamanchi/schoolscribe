# SchoolScribe

Private, on-device meeting notes for schools. SchoolScribe records the microphone and call audio,
transcribes live, and writes minutes with a local AI model. Nothing leaves the computer except the
one-off model downloads.

- Live transcript with "You" / "Others" on calls, greyed live text, and your own notes beside it
- Minutes from the transcript and your notes (Gemma 4 E2B, on the laptop)
- Ask questions about one meeting or all kept meetings, with clickable sources
- Speaker separation with name suggestions you confirm
- Email drafts from ticked points (copy only, never sent)
- A recording notice before every recording; meetings are deleted after 21 days

Windows 10/11 (x64) and Apple Silicon Macs (macOS 14.2+; Mac build not yet tested).

## Build

Windows (build output outside the project):

```powershell
$env:CARGO_TARGET_DIR = "$env:USERPROFILE\summaryai-target"
$env:CARGO_BUILD_JOBS = 4
cd src-tauri; cargo test --workspace; cd ..
npm install; npx tauri build
```

Mac: GitHub → Actions → "Mac build (Apple Silicon)" → Run workflow; the `.dmg` is attached to the run.

Status and decisions: `docs/STATUS.md`. Third-party models and libraries: `THIRD_PARTY_NOTICES.md`.
