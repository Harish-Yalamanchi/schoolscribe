# Minutes tests

Made-up school meetings (no real people) with planted facts and traps, for testing the real writing
model on this computer.

- `holdout.py`: six meetings. `python -X utf8 holdout.py write <dir>`, run the ignored test
  `integration_minutes` with `SA_SUMMARY_MODEL` and `SA_MEETINGS=<dir>`, then
  `python -X utf8 holdout.py score <dir>`.
- `meetings.py`, `run.py`, `f.py`, `prompt-sections.txt`: the nine meetings and scripts used to choose the
  section-by-section method (with the `integration_prompts` test).

Read the minutes as well as the score: the checks are simple patterns, so a "trap" can be a true
statement in other words, and some mistakes match no pattern.

| 7 Dec 2026, Gemma 4 E2B, one run | Facts found (of 68) |
|---|---|
| First version: at most 5 topics a part | 55 |
| Shipped in 0.8.0: at most 8 topics, plus plain offers found by code | 61 |

The second version was changed after seeing the first result, so 61 is not a score on unseen meetings.
Real mistakes left in those minutes include a closing time given as the next meeting's start, and
"nobody answered question four" when three students did.
