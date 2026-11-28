Pass 2 (code re-attached, updated; last time the CLI cut your context at 90k chars, so you never saw
the sa-store / speakers / session diffs — they are included now).
Fixed from your list: #2 the real path of the recordings folder is now resolved once and cached
(`real_dir`), so a later junction swap fails the final-path check; #3 Tracker reports "unknown" until
a complete scan; #4 `file_pending` checks this meeting's own queued path (`still_pending`).
Also: a missing recordings folder now keeps entries queued instead of "done".
Rejected #1 (file IDs), again: only the same user/app writes to %USERPROFILE%\summaryai-recordings;
names are "<yyyy-mm-dd_hh-mm-ss>_<title>.wav", so the app cannot recreate a queued name; refusing a
restored copy would keep pupil audio past 21 days, which breaks the owner's rule. If you still disagree,
give a concrete, realistic sequence on a school laptop (not an attacker running as the same user).
Now: (1) verify the three fixes are correct; (2) review the parts you didn't see (sa-store transaction
in delete_meeting/delete_audio, speaker_clip seek/read, session cleanup); (3) any remaining P0/P1.
Same format, max 700 words.
