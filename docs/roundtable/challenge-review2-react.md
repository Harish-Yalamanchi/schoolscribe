Pass 2 (code re-attached, updated). Both your findings are fixed: Speakers.tsx uses a request sequence
(`seq`) so late clips are dropped and Blob URLs revoked; NoticeScreen ignores Escape while busy and
registers its key handler once (it used to re-run every render because `onCancel` is a new function,
which also stole focus). Also new: changing the email audience clears the draft (a parent draft can't
be copied as a colleague email to skip the name check); approvals are tied to a signature of
(meeting, audience, child, text) computed during render.
Now: (1) verify those fixes; (2) look again at EmailCard (copy blocking, approvals, insert action
items at the cursor, busy states), MicHintBanner (stale hints), RecordView (notice flow,
wantNotice/onNoticeHandled), MeetingsView refresh on "meetings-changed". Real defects only, same
format, max 700 words.
