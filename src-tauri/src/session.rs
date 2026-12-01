//! One recording session: audio capture → live transcriber → database → UI events.

use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::thread::JoinHandle;
use std::time::{Duration, Instant};

use anyhow::Context;
use sa_audio::{AudioChunk, Capture, CaptureConfig};
use sa_store::{Meeting, Store};
use sa_stt::{LiveTranscriber, Track};
use serde::Serialize;
use tauri::{AppHandle, Emitter};

use crate::guard::{self, KeepAwake, MicSilenceWatch};

#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct LiveSegment {
    pub meeting_id: String,
    pub start_ms: u64,
    pub end_ms: u64,
    pub text: String,
    pub speaker: Option<String>,
    /// "mic" | "call"
    pub track: &'static str,
}

#[derive(Debug, Clone, Serialize)]
pub struct Levels {
    pub mic: f32,
    pub system: f32,
}

#[derive(Debug, Clone, Serialize)]
pub struct Warning {
    pub kind: &'static str,
    pub message: String,
}

pub fn warn(app: &AppHandle, kind: &'static str, message: impl Into<String>) {
    let message = message.into();
    log::warn!("{kind}: {message}");
    let _ = app.emit("recording-warning", Warning { kind, message });
}

pub struct Session {
    pub meeting: Meeting,
    capture: Capture,
    worker: JoinHandle<()>,
    started: Instant,
    paused_total: Duration,
    paused_at: Option<Instant>,
}

impl Session {
    /// Loads the transcriber, creates the meeting row and starts capturing. Blocking (seconds).
    pub fn start(
        app: AppHandle,
        store: Arc<Store>,
        transcriber: LiveTranscriber,
        recordings_dir: &Path,
        title: &str,
        mic_name: Option<String>,
        capture_system: bool,
        keep_awake: bool,
    ) -> anyhow::Result<Session> {
        if let Some(free) = guard::free_bytes(recordings_dir) {
            if free < guard::MIN_FREE_TO_START {
                anyhow::bail!(
                    "Not enough disk space to record safely ({} MB free, at least 500 MB needed).",
                    free / 1024 / 1024
                );
            }
        }
        std::fs::create_dir_all(recordings_dir)
            .with_context(|| format!("Could not create the recordings folder {}", recordings_dir.display()))?;

        let wav_path = recordings_dir.join(wav_file_name(title));
        let meeting = store.create_meeting(title, &wav_path.to_string_lossy())?;

        let (tx, rx) = crossbeam_channel::bounded::<AudioChunk>(600); // ~60 s of slack
        let capture = match Capture::start(
            CaptureConfig { mic_name, capture_system, wav_path: wav_path.clone() },
            tx,
        ) {
            Ok(c) => c,
            Err(e) => {
                // If this fails the row stays (as "interrupted" after a restart) and is deleted
                // with its file by the 21-day rule, so nothing is kept for ever.
                if let Err(c) = store.delete_meeting(&meeting.id).and_then(|_| crate::retention::purge(&store, recordings_dir)) {
                    log::error!("clean-up after a failed start failed: {c:#}");
                }
                return Err(e.context("Could not start the microphone"));
            }
        };

        let worker = {
            let meeting_id = meeting.id.clone();
            let recordings_dir: PathBuf = recordings_dir.to_path_buf();
            let problems = capture.problem_feed();
            std::thread::Builder::new()
                .name("schoolscribe-session".into())
                .spawn(move || run_worker(app, store, transcriber, rx, problems, meeting_id, recordings_dir, keep_awake, capture_system))
                .context("Could not start the transcription thread")?
        };

        Ok(Session { meeting, capture, worker, started: Instant::now(), paused_total: Duration::ZERO, paused_at: None })
    }

    pub fn mic_name(&self) -> String {
        self.capture.mic_name()
    }

    pub fn is_paused(&self) -> bool {
        self.paused_at.is_some()
    }

    pub fn pause(&mut self) {
        if self.paused_at.is_none() {
            self.capture.pause();
            self.paused_at = Some(Instant::now());
        }
    }

    pub fn resume(&mut self) {
        if let Some(at) = self.paused_at.take() {
            self.paused_total += at.elapsed();
            self.capture.resume();
        }
    }

    /// Recorded time, excluding pauses.
    pub fn elapsed(&self) -> Duration {
        let paused_now = self.paused_at.map(|t| t.elapsed()).unwrap_or_default();
        self.started.elapsed().saturating_sub(self.paused_total + paused_now)
    }

    /// Stops capture, waits for the last segments to be transcribed and saved. Blocking.
    /// A recording whose audio file had problems is kept (with its transcript) but marked
    /// "interrupted" and the user is told — it is never reported as a normal, complete meeting.
    pub fn stop(self, app: &AppHandle, store: &Store) -> anyhow::Result<Meeting> {
        let duration_ms = self.elapsed().as_millis() as u64;
        let id = self.meeting.id.clone();
        let capture_result = self.capture.stop(); // drops the sender → worker drains and exits
        let worker_ok = self.worker.join().is_ok();
        if !worker_ok {
            log::error!("session worker panicked");
        }
        let meeting = store.finish_meeting(&id, duration_ms)?;
        match capture_result {
            Ok(_) if worker_ok => Ok(meeting),
            Ok(_) => {
                warn(app, "transcriber-error", "Live transcription crashed near the end; the audio recording is complete.");
                Ok(meeting)
            }
            Err(e) => {
                warn(app, "audio", format!("This recording has a problem: {e:#}"));
                store.mark_interrupted(&id)
            }
        }
    }
}

#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct LiveDraft {
    pub meeting_id: String,
    /// "mic" | "call": each track has at most one draft at a time.
    pub track: &'static str,
    pub speaker: Option<String>,
    pub start_ms: u64,
    /// Empty = the speech finished; remove this track's draft.
    pub text: String,
}

/// How often the speech still in progress is shown as a greyed draft.
const DRAFT_EVERY: Duration = Duration::from_millis(1_500);

fn track_name(t: Track) -> &'static str {
    match t {
        Track::Mic => "mic",
        Track::Call => "call",
    }
}

fn track_index(t: Track) -> usize {
    match t {
        Track::Mic => 0,
        Track::Call => 1,
    }
}

/// Saves finished lines. Others lines first (the leak check compares against them), then mic lines.
struct Saver<'a> {
    app: &'a AppHandle,
    store: &'a Store,
    meeting_id: &'a str,
    activity: crate::labels::CallActivity,
    envelope: crate::leak::Envelope,
    guard: crate::leak::LeakGuard,
    leaks_dropped: usize,
}

impl Saver<'_> {
    fn save(&self, s: sa_stt::Segment, speaker: Option<&str>) {
        if let Err(e) = self.store.add_segment(self.meeting_id, s.start_ms, s.end_ms, &s.text, speaker) {
            log::error!("could not save segment: {e:#}");
        }
        let _ = self.app.emit(
            "segment",
            LiveSegment {
                meeting_id: self.meeting_id.to_string(),
                start_ms: s.start_ms,
                end_ms: s.end_ms,
                text: s.text,
                speaker: speaker.map(str::to_string),
                track: track_name(s.track),
            },
        );
    }

    fn handle(&mut self, segments: Vec<sa_stt::Segment>, now_ms: u64, finishing: bool) {
        let (call, mic): (Vec<_>, Vec<_>) = segments.into_iter().partition(|s| s.track == Track::Call);
        for s in call {
            self.guard.on_others(&s);
            self.save(s, self.activity.label(Track::Call));
        }
        for s in mic {
            if !self.activity.heard() {
                self.save(s, None); // in-room meeting (or the call hasn't started): no leak possible
                continue;
            }
            let similarity = self.envelope.similarity(s.start_ms, s.end_ms);
            if let Some(keep) = self.guard.on_mic(s, similarity) {
                self.save(keep, self.activity.label(Track::Mic));
            }
        }
        for outcome in self.guard.release(now_ms, finishing) {
            match outcome {
                crate::leak::Outcome::Keep(s) => self.save(s, self.activity.label(Track::Mic)),
                crate::leak::Outcome::Dropped => self.leaks_dropped += 1,
            }
        }
    }
}

#[allow(clippy::too_many_arguments)]
fn run_worker(
    app: AppHandle,
    store: Arc<Store>,
    mut transcriber: LiveTranscriber,
    rx: crossbeam_channel::Receiver<AudioChunk>,
    problems: sa_audio::ProblemFeed,
    meeting_id: String,
    recordings_dir: PathBuf,
    keep_awake: bool,
    two_tracks: bool,
) {
    let _awake = keep_awake.then(KeepAwake::new);
    let mut silence = MicSilenceWatch::default();
    let mut last_levels = Instant::now();
    let mut last_disk_check = Instant::now();
    let mut low_disk_warned = false;
    let mut transcribe_failed = false;

    let mut saver = Saver {
        app: &app,
        store: &store,
        meeting_id: &meeting_id,
        activity: Default::default(),
        envelope: Default::default(),
        guard: Default::default(),
        leaks_dropped: 0,
    };
    let mut last_draft = Instant::now();
    let mut draft_shown = [false, false]; // [mic, call]
    let mut timeline_ms: u64 = 0; // the transcriber's clock (matches the WAV)
    let tracks: &[Track] = if two_tracks { &[Track::Mic, Track::Call] } else { &[Track::Mic] };

    let mut behind_warned = false;
    for chunk in rx.iter() {
        let chunk_ms = (chunk.samples.len() as u64 * 1000) / sa_audio::SAMPLE_RATE as u64;

        if let Some(problem) = problems.take() {
            warn(&app, "audio", problem);
        }
        if chunk.skipped_samples > 0 {
            // Keep transcript timestamps in step with the WAV after live audio was skipped.
            let skipped_ms = (chunk.skipped_samples as u64 * 1000) / sa_audio::SAMPLE_RATE as u64;
            transcriber.advance_time(skipped_ms);
            saver.envelope.skip(skipped_ms);
            timeline_ms += skipped_ms;
            if !behind_warned {
                behind_warned = true;
                warn(&app, "transcription-behind", "This laptop can't keep up with live transcription, so some live text is missing. The audio recording is complete.");
            }
        }

        if last_levels.elapsed() >= Duration::from_millis(150) {
            last_levels = Instant::now();
            let _ = app.emit("levels", Levels { mic: chunk.mic_rms, system: chunk.system_rms });
        }
        if silence.update(chunk.mic_rms, chunk.system_rms, chunk_ms) {
            warn(
                &app,
                "mic-silent",
                "We can hear the call but not your microphone. Check the microphone in Settings → Sound, or pick another one next time.",
            );
        }
        if last_disk_check.elapsed() >= Duration::from_secs(30) {
            last_disk_check = Instant::now();
            if let Some(free) = guard::free_bytes(&recordings_dir) {
                if free < guard::LOW_DISK_WARNING && !low_disk_warned {
                    low_disk_warned = true;
                    warn(&app, "low-disk", format!("Disk space is low ({} MB left). Stop soon to keep the recording safe.", free / 1024 / 1024));
                }
            }
        }

        saver.activity.record(chunk_ms, chunk.system_rms);
        saver.envelope.push(&chunk.mic, &chunk.system);
        timeline_ms += chunk_ms;

        if transcribe_failed {
            continue; // keep recording audio even if transcription broke
        }
        let mut pushed = Vec::new();
        let mut failure = None;
        for &t in tracks {
            let audio = if t == Track::Mic { &chunk.mic } else { &chunk.system };
            match transcriber.push_track(t, audio) {
                Ok(segs) => pushed.extend(segs),
                Err(e) => failure = Some(e),
            }
        }
        if let Some(e) = failure {
            transcribe_failed = true;
            warn(&app, "transcriber-error", format!("Live transcription stopped ({e:#}). The audio is still being recorded."));
            continue;
        }
        let finished_now = !pushed.is_empty();
        saver.handle(pushed, timeline_ms, false);

        // Greyed "being said now" text, never saved. Skipped while audio is waiting to be transcribed.
        for &t in tracks {
            if draft_shown[track_index(t)] && !transcriber.speech_open(t) {
                draft_shown[track_index(t)] = false;
                emit_draft(&app, &meeting_id, t, None, 0, String::new());
            }
        }
        if !finished_now && rx.is_empty() && last_draft.elapsed() >= DRAFT_EVERY {
            last_draft = Instant::now();
            for &t in tracks {
                match transcriber.draft(t) {
                    Ok(Some(d)) => {
                        // Don't show the call leaking into the mic as "You".
                        if t == Track::Mic
                            && saver.activity.heard()
                            && saver.envelope.similarity(d.start_ms, d.end_ms).is_some_and(|s| s >= crate::leak::SUSPECT)
                        {
                            continue;
                        }
                        draft_shown[track_index(t)] = true;
                        emit_draft(&app, &meeting_id, t, saver.activity.label(t), d.start_ms, d.text);
                    }
                    Ok(None) => {}
                    Err(e) => log::warn!("live draft failed: {e:#}"),
                }
            }
        }
    }

    if !transcribe_failed {
        match transcriber.finish() {
            Ok(segments) => saver.handle(segments, timeline_ms, true),
            Err(e) => log::error!("final transcription flush failed: {e:#}"),
        }
    }
    for t in [Track::Mic, Track::Call] {
        if draft_shown[track_index(t)] {
            emit_draft(&app, &meeting_id, t, None, 0, String::new());
        }
    }
    if saver.leaks_dropped > 0 {
        log::info!("removed {} line(s) of call audio picked up by the microphone", saver.leaks_dropped);
    }
}

fn emit_draft(app: &AppHandle, meeting_id: &str, t: Track, speaker: Option<&str>, start_ms: u64, text: String) {
    let _ = app.emit(
        "transcript-draft",
        LiveDraft { meeting_id: meeting_id.to_string(), track: track_name(t), speaker: speaker.map(str::to_string), start_ms, text },
    );
}

/// "2026-11-27_14-05_Staff meeting.wav" with characters Windows doesn't allow removed.
pub fn wav_file_name(title: &str) -> String {
    let stamp = chrono::Local::now().format("%Y-%m-%d_%H-%M-%S");
    let clean: String = title
        .chars()
        .map(|c| if c.is_control() || r#"<>:"/\|?*"#.contains(c) { ' ' } else { c })
        .collect::<String>()
        .split_whitespace()
        .collect::<Vec<_>>()
        .join(" ");
    let clean: String = clean.chars().take(60).collect();
    let clean = clean.trim_end_matches(['.', ' ']);
    if clean.is_empty() { format!("{stamp}.wav") } else { format!("{stamp}_{clean}.wav") }
}

#[cfg(test)]
mod tests {
    use super::wav_file_name;

    #[test]
    fn wav_names_are_safe() {
        let n = wav_file_name("Staff: Year 7 / Term 4?");
        assert!(n.ends_with("_Staff Year 7 Term 4.wav"), "{n}");
        assert!(!wav_file_name("   ").contains('_') || wav_file_name("   ").matches('_').count() == 1);
        assert!(wav_file_name("a.").ends_with("_a.wav"));
    }
}
