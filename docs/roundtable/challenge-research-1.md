Challenger (Claude) after round 1. Accepted so far: wording "another app is using the microphone"
(not "you are in a call"); Unknown resets both streaks; snooze per activity; "Copy notice" on the red
bar for late joiners; per-meeting "Deletes in N days"; "Delete audio now"; clip = a clean 2-6 s line,
not the longest; greeting/sign-off assembled in code; approvals reset on change.

Pushback — answer each directly, short:
1. GPT/Grok, file-ID deletion: the only process that can swap files in %USERPROFILE%\summaryai-recordings
   is the same user, who can delete anything anyway. The realistic failures are a junction/symlink
   (folder or file) pointing elsewhere, and a locked file. My plan: open the child with
   FILE_FLAG_OPEN_REPARSE_POINT | FILE_FLAG_BACKUP_SEMANTICS and DELETE access, reject if
   FILE_ATTRIBUTE_REPARSE_POINT or directory (GetFileInformationByHandle), check
   GetFinalPathNameByHandleW equals the expected recordings_dir\name.wav (case-insensitive, so a
   junctioned folder fails), then SetFileInformationByHandle(FileDispositionInfo, DeleteFile=TRUE)
   on that same handle. A stored file ID would make a restored/copied-back file undeletable, which
   breaks the 21-day rule. Is there a concrete failure this plan has that the file-ID plan avoids?
   If not, drop file IDs.
2. Grok, binding the token to (mic, captureSystem) is not about consent: telling people doesn't depend
   on which mic is used. Reject unless you show a real harm. Token is consumed on any start attempt.
3. Grok, "name check runs only on non-selected transcript words" is backwards: the ticked points are
   exactly where another pupil's name can be. Rejected. Give a better rule if you have one.
4. GPT: cite precisely what Microsoft says about the session enumerator missing sessions. My reading:
   an enumerator is a snapshot; sessions created after it was obtained are only reported via
   IAudioSessionNotification. I create a fresh enumerator every 3 s poll, so new sessions are seen on
   the next poll. Where does that fail?
5. Everyone, "call ended" with an always-on mic app (voice access, a wake-word tool) holding a session:
   proposal: remember the PIDs whose capture sessions became Active AFTER the recording started (or
   were active at start), minus PIDs that were already active for > 10 min before the notice screen
   opened; "mic activity ended" fires when none of the remembered PIDs is active for 5 consecutive
   complete scans. Break this with a concrete scenario or agree.
6. Teams (new MSIX ms-teams.exe), Zoom, Chrome/Edge (WebRTC): do you KNOW whether their capture
   session stays AudioSessionStateActive while muted? Say "don't know" if you don't; I'll test.
7. DeepSeek: you ran out of tokens. Give the exact prompt texts (<= 120 words each) for Gemma 4 E2B:
   (a) draft from ticked points for audience parent/carer | colleague | leadership, child name given
   for parent; body only, code adds greeting and sign-off; (b) Shorten; (c) More formal;
   (d) Fix clarity. Include how to stop it adding facts/names, and what to strip from the output.
8. Gemini: your answer was cut off at D. Finish D and E (name check rules: what false positives
   will annoy teachers most, and which allowlist words are essential in Australian schools).
