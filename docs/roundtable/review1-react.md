# AI Round Table

**Topic:** # Code review, pass 1: SchoolScribe v0.4 safety features

SchoolScribe: free, open-source, on-device meeting notes for teachers. Tauri 2 + React 19, Rust crates.
Target: managed Windows 11 laptop (no admin), often in a Teams call while recording.

New in this change (attached code is the real code, with line numbers):
1. `sa-detect`: notices other apps using the microphone via WASAPI session enumeration (all active
   capture endpoints, `IAudioSessionControl2` state + pid), polled every 3 s on its own thread.
   `Tracker` turns scans into hints: "X is using the microphone — record?" and, while recording,
   "X stopped using the microphone — stop recording?". Never acts by itself. A failed/partial scan
   that found nobody is Unknown and resets all streaks.
2. Participant notice: full-window screen; Rust `confirm_participants_told` issues a one-use token
   (2 min) that `start_recording` consumes under the phase lock.
3. Automatic deletion 21 days after a meeting started (`retention.rs`): the audio path is queued in
   `pending_deletions` in the same SQLite transaction that deletes the row; files are deleted through
   one handle opened with FILE_FLAG_OPEN_REPARSE_POINT after checking attributes and the final path;
   locked files stay queued. Runs at start-up and hourly. Manual delete and "delete audio now" too.
4. Speaker ▶ clip: ≤ 6 s WAV of a speaker's loudest 2–8 s line, sent as raw bytes, played from a Blob URL.
5. Email drafting: Rust parses the minutes into points; the model (Gemma 4 E2B, local) sees only the
   ticked points; edit tools see only the body. Parent emails: TypeScript name check
   (`nameCheck.ts`); Copy/Ctrl+C blocked until every flag is approved and the teacher confirms the
   email only mentions their child; approvals are tied to the exact text.
6. `privacy_check.rs`: test that fails on unexpected network addresses / HTTP clients / CSP.

Owner's rules: documented OS APIs only; fail safe and tell the user; never auto-record; delete only
the exact file the app created, never follow links, never recurse, crash-safe, a failed query is
never "no meetings"; parent emails must not leak other pupils; no telemetry.

Review the attached files for your area. Report real defects only (format in your instructions).

**Panel:** Reviewer (gemini-4-hydrogen) · **Moderator:** deepseek-v4.1-flash-1017 · **Rounds:** 1 · **Cost:** $0.0594

**Context files:** C:/Users/10955248/AppData/Local/Temp/claude/5fc2aeaa8a87adc1/9a7f1825-4d6f-4843-8870-900834627bf3/scratchpad/r1-react.txt

---

# Full discussion

## Round 1

**Reviewer** (gemini-4-hydrogen, React 19 + TypeScript reviewer, $0.0594):

### 1. `src/components/Speakers.tsx:60-75` — P1: Async race in `play()` leaks Blob URLs and plays audio after unmount

```ts
const bytes = await api.speakerClip(meetingId, name);
url.current = URL.createObjectURL(new Blob([bytes], { type: "audio/wav" }));
const a = new Audio(url.current);
audio.current = a;
a.onended = stopClip;
await a.play();
```

**Failure scenario:**
1. The teacher clicks Play on a speaker, then navigates away (unmounting `SpeakersPanel`) before `api.speakerClip` resolves. `stopClip` runs on unmount, then `speakerClip` resolves, creates a Blob URL containing the pupil's voice, and starts playing it—leaking the Blob URL in memory and playing audio off-screen.
2. Similarly, clicking Speaker A then Speaker B before Speaker A's `speakerClip` resolves causes both clips to play simultaneously and leaks the first `url.current` without revoking it.

**Fix:** Track a monotonic `playSeq = useRef(0)` (incremented in `stopClip` and on unmount) and bail out if the request is stale:

```ts
const seq = ++playSeq.current;
const bytes = await api.speakerClip(meetingId, name);
if (playSeq.current !== seq) return;
```

---

### 2. `src/components/NoticeScreen.tsx:25-28` — P1: `Escape` key closes the notice while recording is starting

```ts
const onKey = (e: KeyboardEvent) => e.key === "Escape" && onCancel();
window.addEventListener("keydown", onKey);
return () => window.removeEventListener("keydown", onKey);
```

**Failure scenario:**
The teacher clicks "Start recording" (`busy` becomes `true`, disabling the `Back` button on line 81) and presses `Escape` while `api.confirmParticipantsTold()` / `api.startRecording()` is in flight. `onCancel()` fires and hides `NoticeScreen` even though the recording is still starting.

**Fix:** Guard the key handler with `!busy` and include `busy` in the effect dependencies:

```ts
const onKey = (e: KeyboardEvent) => {
  if (!busy && e.key === "Escape") onCancel();
};
```

---

**Position & top recommendation:** The React 19 + TypeScript layer is generally well-structured—especially the render-time approval signature in `EmailCard.tsx` and the `alive` guards on data-fetching effects. My single most important recommendation is to **add the `playSeq` cancellation guard in `Speakers.tsx`** so pupil voice clips are never leaked in Blob URLs or played after navigation.
