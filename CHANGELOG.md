# Changelog

All notable changes to SchoolScribe. Versions follow [semantic versioning](https://semver.org/).

## [0.7.0] — Unreleased

### Added
- **Automatic, signed updates:** SchoolScribe checks GitHub once a day, downloads a new version in the
  background and shows "SchoolScribe x.y.z is ready. Restart now · Later". Nothing installs until you
  click, and never while recording or writing minutes. Every update is checked against the
  maintainer's signing key (and the version it was signed for); unsigned or altered updates are
  refused. Settings shows the current version.
- **Required first-start setup:** the speech and writing models are downloaded on a setup screen before
  first use, with progress, time left and a disk-space check.
- **Direct downloads:** the README buttons always point at the latest installer
  (`SchoolScribe-Windows-setup.exe`, `SchoolScribe-Mac.dmg`).

### Removed
- The optional Qwen3.5 4B writing model. Gemma 4 E2B writes all minutes, emails and answers; required
  models can no longer be removed in Settings.

### Changed
- Better minutes from messy transcripts: the AI reads a tidied copy (no "Yeah."/"Mm." lines, no
  timestamps), is told the transcript is machine-made, treats your notes as the main source, and long
  meetings no longer leak "Part 3" labels into the minutes.
- Clearer minutes for every meeting type: each section says what belongs in it (one bold point per
  agenda item, real decisions instead of "no formal decisions", who raised each concern, and so on).
- Every summary says which model wrote it (or "Edited by you").

## [0.6.0] — 2026-12-01

The first release under the name **SchoolScribe** (formerly SummaryAI). Models, meetings and settings
from SummaryAI are kept.

### Added
- **Mac version** for Apple Silicon (M1–M4), macOS 14.2 or newer, built on GitHub Actions.
- **Ask:** questions about one meeting or all kept meetings, answered by the local model with numbered,
  clickable sources (transcript moment, notes or minutes).
- **Notes:** a notes box beside the live transcript, saved with the meeting, and a Notes tab on every
  meeting. The minutes use your notes as well as the transcript.
- **Live drafts:** greyed "being said now" text while someone is mid-sentence (never saved).
- **You / Others as separate tracks:** the microphone and the call are transcribed separately, so
  overlapping speech isn't lost.
- **Speaker echo removal:** the call heard through laptop speakers isn't written down twice as "You".
  Short replies such as "Yes" are always kept.
- **Speaker name suggestions** from introductions ("Hi, I'm Priya") and being addressed; you confirm each.
- **Meeting page tabs:** Summary · Transcript · Notes · Ask · Email.

### Changed
- Cleaner transcripts: sound tags ("[Music]"), subtitle boilerplate and runaway repeats are removed;
  "Thank you." on its own is dropped only when the audio was very quiet.
- Email drafts start with **Colleague**.
- A shorter, friendlier recording notice. If you never changed the wording, it updates automatically.

## [0.4.0] — 2026-11-28 (as SummaryAI)

### Added
- "Another app is using the microphone" hints (Windows), with an offer to record — never automatic.
- Recording notice before every recording, and a red recording bar.
- Automatic deletion of meetings and audio after 21 days.
- Speaker identification with short voice clips; email drafting from ticked points; parent-email name check.
- Editable minutes with Shorten / More formal / Fix clarity; Fix a misheard name.

## [0.3.0] — 2026-11-27 (as SummaryAI)

### Added
- First installer: record microphone and call audio, live transcript, saved meetings, local minutes,
  export to .txt / .md, meeting templates.

[0.6.0]: https://github.com/Harish-Yalamanchi/schoolscribe/releases/tag/v0.6.0
