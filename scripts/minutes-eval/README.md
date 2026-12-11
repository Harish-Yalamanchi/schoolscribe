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
| 0.9.0: at most 5 facts from shorter parts, grouped by topic | 57 |
| 0.10.0: the whole meeting read once, then questions about it | 62 |

The second version was changed after seeing the first result, so 61 is not a score on unseen meetings.
Real mistakes left in those minutes include a closing time given as the next meeting's start, and
"nobody answered question four" when three students did.

0.9.0 finds 65 of 73 on the nine meetings in `meetings.py` (0.8.0: 63), so 122 of 141 in all (0.8.0: 124), in
7 to 11 short bullets a meeting. These meetings are far denser than real ones. Eight of them joined into one long
meeting give 60 of 95, because longer meetings are read in larger parts. The wording was chosen with these
meetings, so none of this is a score on unseen ones.

The 0.10.0 row is from an early version that wrote about every topic. The released one writes out 5 to 9 topics,
one question each (2 to 5 per half hour of a longer meeting), and names the others, so it leaves facts out on purpose and these scores no longer
measure what it is for. It was chosen by reading the minutes of these meetings and of two real, badly heard ones (not
in this repository): are the important things there, does every line make sense, and is anything made up?

Tried for 0.10.0 and not used: asking the model to check its own minutes (it called every sentence correct), asking
what it had left out (it repeated itself), its thinking mode (slower, no better), showing each third of the meeting
again (twice the time, no better), asking for the quote before the sentence (it copied the quote), writing about every
topic and then picking (vague remarks got as much room as rules), asking for the most important things in one go (all
from one half of the meeting), asking what and why before each sentence (it added advice), asking it to put misheard words right (it
guessed), and LFM2-2.6B-Transcript (116 of 141 facts, and it listed suggestions as decisions).

Gemma 4 E4B was tried on three of the meetings: it chose better topics and mixed up fewer people, but took about twice as
long and about 5.4 GB of memory.

Real mistakes left in the 0.9.0 minutes: "nobody answered question four" (three students did), a motion "lost
because the caretaker won't do weekends" (it was lost on the vote), and some misheard names not marked.
