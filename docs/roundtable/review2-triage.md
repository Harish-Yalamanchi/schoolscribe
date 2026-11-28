# Code review pass 2 — triage (Claude, checked against the code)

Same four reviewers, updated code (bundles kept under the CLI's 90k-character limit; the Rust
reviewer now saw the store/speakers/session diffs it missed in pass 1), plus a challenge listing my
rejections. Transcripts: `review2-*.md`. Pass-2 spend ≈ US$0.35.

## Reviewers' verdicts on pass-1 fixes
- GPT: R3/R4 correct; R2 blocks later junction swaps (not the very first resolution, see below).
- Gemini H (React): both fixes verified; "no further frontend changes needed".
- Gemini C (security): #1, #3, #4, #5, #7 verified; #2 and #6 partly (fixed now, below); #8 deferral accepted.
- Grok: conceded the time-zone claim (#1) and the Unknown-streak rule (#4); kept #2 (noise clip).

## Fixed in pass 2
| From | Finding | Fix |
|---|---|---|
| Grok | "mr. smith" (lower-case title) gave an allow-listable "capital" flag, not "title" | Title in any case; test |
| Grok | "Thanks, the team did well this term." was cut as a sign-off | Sign-off + text only when ≤ 3 capitalised words follow (a name); tests |
| Grok | Clip only looked at the 30 longest lines | Looks at every 2–8 s line (cap 500) |
| Gemini C | "Lily-May" registered only as one word, so "lily" alone wasn't caught | Hyphen parts become known names too; test |
| Gemini C | Given names hidden by the school list (Harmony, Victoria); "April said…" never a known name | Removed them; name-months outside a date context become known names; tests |
| Gemini C | Right-click menu on the draft could bypass the copy block | Context menu blocked while copying is blocked |
| Gemini C | "Always allow" could permanently allow a pupil's name by mistake | Confirm dialog ("only for school words, never a name"); title/known flags were never allow-listable |
| Gemini C | speaker_clip followed links | Refuses if the folder or file is a link |
| GPT | After Unknown, an app that had left showed as "in use" again | `present_now` from the last complete scan; test |
| GPT | Truncated WAV gave an empty clip | Read errors/empty → no clip (error shown) |
| GPT | Failed start: clean-up error ignored | Logged; the row then stays and the 21-day rule deletes it with its file |

## Rejected (with reasons)
| From | Claim | Why |
|---|---|---|
| GPT (P0, 3rd time) | File IDs: teacher moves the queued (locked) WAV away and puts an edited copy back under the same name; we delete the copy | That copy is a file with the app's own name in the app's own folder, belonging to a meeting past 21 days: deleting it is the rule working. The moved original is outside our folder, which we never touch. Refusing would keep pupil audio past 21 days. |
| GPT (P0) | First `canonicalize` could follow a junction planted between the check and the call, or a redirected ancestor | Needs a process racing us as the same user (out of scope); IT-redirected profile folders are legitimate and must keep working. The folder itself is checked for being a link every time. |
| GPT (P0→) | Failed-start clean-up "loses" the file | Not lost: if the row can't be deleted, it stays and the 21-day rule deletes row + file. Now logged. |
| Grok (2nd time) | A 4 s "slam" line could be picked for the clip | Speculative; the clip only helps the teacher recognise a voice and they can play again after renaming. Not worth a heuristic that could reject real loud speakers. |
| Grok (2nd time) | Unknown shouldn't reset the "ended" streak | Owner rule: a failed scan is never evidence of "nobody"; worst case the question comes 15 s later. |
| Gemini C (P2) | Add an `on_navigation` guard | No HTML from untrusted content is ever rendered (minutes are rendered as React elements, not HTML); CSP blocks scripts/forms/frames. Low value; noted. |
| Gemini C | Paths in `pending_deletions` contain titles | They exist only until the file is deleted (stuck ones are shown to the teacher); no path or title is logged. |
