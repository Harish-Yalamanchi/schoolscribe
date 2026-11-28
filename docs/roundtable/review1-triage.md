# Code review pass 1 — triage (Claude, checked against the code)

Reviewers (one model each, own code bundle): Rust/Windows = GPT 6.2 Sol Pro, React = Gemini 4
Hydrogen, Security/privacy = Gemini 4 Carbon (Kimi K2.6 failed twice: spent its whole token budget
thinking), Edge cases = Grok 4.20. Transcripts: `review1-*.md`. Spend ≈ US$0.36.
Note: the CLI truncates context at 90,000 characters; the Rust bundle (107k) was cut, so the tail
(store/speakers/session diffs) is re-sent in pass 2.

## Fixed
| # | From | Finding | Fix |
|---|---|---|---|
| R2 | GPT | Recordings folder swapped for a junction between the check and `canonicalize` | Real path of the folder resolved once and cached; later junction swaps fail the final-path check |
| R3 | GPT | Status "idle" before any successful scan | `Tracker` reports "unknown" until a complete scan (new test) |
| R4 | GPT | `file_pending` used the purge-wide count | Checks this meeting's own queued path |
| F1 | Gemini H | Late clip after unmount / switching speaker plays and leaks a Blob URL | Request sequence guard |
| F2 | Gemini H | Escape closes the notice while starting | Ignored while busy; also my own find: the effect re-ran each render (inline `onCancel`) and stole focus — now registered once |
| S1 | Gemini C | Missing recordings folder → queued deletion marked done → WAV kept forever | Missing folder = error, stays queued and retried (new test renames the folder away and back) |
| S2 | Gemini C | Lower-case known names that are also words skipped; names only seen at sentence start never "known" | Exemption list cut to words common in lower case in school email; sentence-start words that never appear in lower case become known names (2 new tests) |
| S3 | Gemini C | Switch audience parent → colleague, Ctrl+C copies the parent draft unchecked | Changing the audience clears the draft (disabled while drafting) |
| S4 | Gemini C | `delete_audio` didn't checkpoint the WAL | Added |
| S5 | Gemini C | Delete a meeting while its recording is still starting | Refused when the row's status is "recording" (retention already skipped those rows) |
| S6 | Gemini C | `speaker_clip` reads whatever path is stored | Same shape check as deletion (directly in the recordings folder, .wav) |
| S7 | Gemini C | Privacy test missed transitive deps, raw sockets; CSP lacked `form-action` | Lock-file scan (found 2, both explained: tauri's reqwest is Android/iOS-only, sherpa-onnx-sys's ureq is a build script), socket scan, CSP `form-action/base-uri/object-src/frame-src 'none'` asserted |
| E3 | Grok | "Kind regards, Liam" on one line not removed | Sign-off prefix match (short lines only); the claimed privacy leak was wrong — the name check runs on the whole final text |
| E5 | Grok | "June,2024" not seen as a date | Lookahead accepts punctuation |

## Rejected (with reasons)
| # | From | Claim | Why rejected |
|---|---|---|---|
| R1 | GPT | Store volume/file IDs; a different WAV could take the queued name | Same as the research round: only the same user/app writes there; names are second-resolution timestamps + title, so the app can't recreate one 21 days later; refusing a restored copy would keep pupil audio past 21 days |
| E1 | Grok | P0: time-zone/DST change shifts the 21 days | Wrong: `started_at` is RFC 3339 with offset → an absolute instant; `+ Duration::days(21)` adds exactly 21×24 h and is compared with `now` as instants; the zone doesn't matter |
| E2 | Grok | Loud noise line picked for the clip | Lines are VAD+ASR speech segments with text; a 2–8 s segment averaging RMS 0.5 is unrealistic; silent fallback already handled |
| E4 | Grok | Unknown shouldn't reset the "ended" streak | Deliberate owner rule: a failed scan is never evidence of "nobody"; the cost is ≤ 15 s later prompt |
| S8 | Gemini C | Non-Windows delete has a check-then-unlink race | No macOS build yet; noted for the macOS port (use `openat`/`unlinkat` with `O_NOFOLLOW`) |
