//! First-start setup: the required AI models (speech, then writing) must be on this computer
//! before the app can be used. The UI shows a full-window setup screen whenever `setup_status`
//! says something is missing (on every start, so a deleted model comes back).
//!
//! The downloads themselves are the existing, resuming and verified ones in `sa_stt::models` and
//! `sa_summary::download`; this module only orders them and turns their progress into one
//! combined "setup-progress" event with a smoothed speed and time left.

use std::path::Path;
use std::sync::Mutex;
use std::sync::atomic::{AtomicBool, Ordering};
use std::time::Instant;

use serde::Serialize;
use tauri::{AppHandle, Emitter, State};

use crate::commands::AppState;
use sa_stt::models;

/// Kept free on top of what the models need, so the computer isn't left with a full drive.
pub const SPACE_MARGIN: u64 = 500_000_000;
/// Size of the unpacked speech model files. The archive is unpacked next to itself and then
/// deleted, so for a moment both are on disk.
const SPEECH_UNPACKED_BYTES: u64 = 700_000_000;
/// At most this many progress events per second.
const EVENTS_PER_SEC: f64 = 4.0;
/// Weight of the newest speed sample (exponential smoothing).
const SPEED_ALPHA: f64 = 0.2;
/// Shortest interval used for a speed sample (shorter ones are too noisy).
const MIN_SAMPLE_SECS: f64 = 0.2;

static SETUP_RUNNING: AtomicBool = AtomicBool::new(false);

#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct SetupStep {
    /// "speech" | "writing"
    pub id: &'static str,
    pub name: &'static str,
    /// Full download size.
    pub size_bytes: u64,
    /// Still to download (0 when installed; less than the size when a partial download resumes).
    pub remaining_bytes: u64,
    pub installed: bool,
}

#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct SetupStatus {
    /// Every required model is installed.
    pub ready: bool,
    /// Both required steps, in download order (installed ones included, for the ticks).
    pub steps: Vec<SetupStep>,
    /// Bytes still to download.
    pub bytes_needed: u64,
    /// Free disk space needed for the download (incl. unpacking and the safety margin).
    pub disk_needed: u64,
    /// Free space on the app-data drive (None if it couldn't be read).
    pub free_bytes: Option<u64>,
    /// True when there is enough space, or when the free space is unknown.
    pub enough_space: bool,
    /// How much more space must be freed (0 when there is enough).
    pub shortfall_bytes: u64,
    /// A setup download is running right now.
    pub running: bool,
}

#[derive(Debug, Clone, Serialize, PartialEq)]
#[serde(rename_all = "camelCase")]
pub struct SetupProgress {
    /// "speech" | "writing"
    pub step: &'static str,
    /// "downloading" | "unpacking" | "checking" | "done"
    pub phase: &'static str,
    pub step_index: usize,
    pub step_count: usize,
    pub step_done: u64,
    pub step_total: u64,
    pub overall_done: u64,
    pub overall_total: u64,
    /// Smoothed download speed (None until it can be measured).
    pub bytes_per_sec: Option<f64>,
    pub seconds_left: Option<u64>,
}

// ---------------------------------------------------------------------------------------------
// Pure parts (unit tested)
// ---------------------------------------------------------------------------------------------

/// Exponentially smoothed download speed from (time, bytes done) samples.
#[derive(Debug, Default)]
pub struct SpeedMeter {
    last: Option<(f64, u64)>,
    rate: Option<f64>,
}

impl SpeedMeter {
    /// Adds a sample at `t` seconds with `done` bytes; returns the smoothed bytes per second.
    pub fn update(&mut self, t: f64, done: u64) -> Option<f64> {
        match self.last {
            None => self.last = Some((t, done)),
            Some((t0, d0)) => {
                let dt = t - t0;
                if dt >= MIN_SAMPLE_SECS {
                    // A restarted part can make `done` go back; that counts as no progress.
                    let sample = done.saturating_sub(d0) as f64 / dt;
                    self.rate = Some(match self.rate {
                        None => sample,
                        Some(r) => r + SPEED_ALPHA * (sample - r),
                    });
                    self.last = Some((t, done));
                }
            }
        }
        self.rate
    }

    /// The byte counter jumps (a new step, or a resumed file): start a new baseline, keep the speed.
    pub fn rebase(&mut self) {
        self.last = None;
    }
}

/// Seconds left at `rate` bytes/s (None while the speed is unknown or near zero).
pub fn seconds_left(remaining: u64, rate: Option<f64>) -> Option<u64> {
    rate.filter(|r| *r >= 1.0).map(|r| (remaining as f64 / r).ceil() as u64)
}

/// (enough space?, bytes to free). Unknown free space is treated as enough: the downloads
/// themselves fail cleanly if the drive fills up.
pub fn space_check(free: Option<u64>, need: u64, margin: u64) -> (bool, u64) {
    match free {
        None => (true, 0),
        Some(f) => {
            let want = need.saturating_add(margin);
            (f >= want, want.saturating_sub(f))
        }
    }
}

/// Disk space a download needs: the speech archive plus its unpacked files, and whatever is left
/// of the writing model (it grows in place and is renamed in the same folder).
pub fn disk_needed(speech_missing: bool, speech_download: u64, writing_remaining: u64) -> u64 {
    let speech = if speech_missing { speech_download + SPEECH_UNPACKED_BYTES } else { 0 };
    speech + writing_remaining
}

/// Lets an event through at most `EVENTS_PER_SEC` times a second (always when forced).
#[derive(Debug, Default)]
pub struct Throttle {
    last: Option<f64>,
}

impl Throttle {
    pub fn due(&mut self, t: f64, force: bool) -> bool {
        let ok = force || self.last.is_none_or(|l| t - l >= 1.0 / EVENTS_PER_SEC);
        if ok {
            self.last = Some(t);
        }
        ok
    }
}

/// Turns the per-download callbacks into combined setup progress.
struct Tracker {
    started: Instant,
    speed: SpeedMeter,
    throttle: Throttle,
    /// (id, total bytes) of each step that runs, in order.
    plan: Vec<(&'static str, u64)>,
    index: usize,
    phase: &'static str,
}

impl Tracker {
    fn new(plan: Vec<(&'static str, u64)>) -> Self {
        Self { started: Instant::now(), speed: SpeedMeter::default(), throttle: Throttle::default(), plan, index: 0, phase: "" }
    }

    fn start_step(&mut self, index: usize) {
        self.index = index;
        self.phase = "";
        self.speed.rebase();
    }

    fn progress(&mut self, phase: &'static str, step_done: u64) -> Option<SetupProgress> {
        let t = self.started.elapsed().as_secs_f64();
        let changed = phase != self.phase;
        self.phase = phase;
        let (step, step_total) = self.plan[self.index];
        let step_done = step_done.min(step_total);
        let before: u64 = self.plan[..self.index].iter().map(|s| s.1).sum();
        let overall_total: u64 = self.plan.iter().map(|s| s.1).sum();
        let overall_done = before + step_done;
        let rate = if phase == "downloading" { self.speed.update(t, overall_done) } else { self.speed.rate };
        if !self.throttle.due(t, changed) {
            return None;
        }
        Some(SetupProgress {
            step,
            phase,
            step_index: self.index,
            step_count: self.plan.len(),
            step_done,
            step_total,
            overall_done,
            overall_total,
            bytes_per_sec: rate,
            seconds_left: seconds_left(overall_total - overall_done, rate),
        })
    }
}

// ---------------------------------------------------------------------------------------------
// Commands
// ---------------------------------------------------------------------------------------------

fn status_for(app_data: &Path) -> SetupStatus {
    let speech = models::status(app_data);
    let writing_installed = sa_summary::model_path(app_data).is_file();
    let gemma = &sa_summary::download::GEMMA;
    let writing_remaining =
        if writing_installed { 0 } else { gemma.total - sa_summary::download::partial_bytes(app_data, gemma) };
    let steps = vec![
        SetupStep {
            id: "speech",
            name: "Speech to text",
            size_bytes: speech.download_bytes,
            remaining_bytes: if speech.installed { 0 } else { speech.download_bytes },
            installed: speech.installed,
        },
        SetupStep {
            id: "writing",
            name: "Writing minutes and emails",
            size_bytes: gemma.total,
            remaining_bytes: writing_remaining,
            installed: writing_installed,
        },
    ];
    let bytes_needed = steps.iter().map(|s| s.remaining_bytes).sum();
    let disk = disk_needed(!speech.installed, speech.download_bytes, writing_remaining);
    let free = crate::guard::free_bytes(app_data);
    let (enough_space, shortfall_bytes) =
        if disk == 0 { (true, 0) } else { space_check(free, disk, SPACE_MARGIN) };
    SetupStatus {
        ready: steps.iter().all(|s| s.installed),
        steps,
        bytes_needed,
        disk_needed: if disk == 0 { 0 } else { disk + SPACE_MARGIN },
        free_bytes: free,
        enough_space,
        shortfall_bytes,
        running: SETUP_RUNNING.load(Ordering::SeqCst),
    }
}

#[tauri::command(async)]
pub fn setup_status(state: State<'_, AppState>) -> SetupStatus {
    status_for(&state.app_data)
}

fn friendly(what: &str, e: anyhow::Error) -> String {
    log::error!("setup: {what} download failed: {e:#}");
    format!(
        "The {what} didn't finish downloading. Check the internet connection and press Try again; \
         it carries on where it can. (Details: {e:#})"
    )
}

/// Downloads the missing required models (speech, then writing), emitting "setup-progress".
#[tauri::command]
pub async fn run_setup(app: AppHandle, state: State<'_, AppState>) -> Result<(), String> {
    const BUSY: &str = "A model is already downloading. Please wait for it to finish.";
    if SETUP_RUNNING.swap(true, Ordering::SeqCst) {
        return Err(BUSY.into());
    }
    if state.downloading.swap(true, Ordering::SeqCst) {
        SETUP_RUNNING.store(false, Ordering::SeqCst);
        return Err(BUSY.into());
    }
    if state.summary_model_downloading.swap(true, Ordering::SeqCst) {
        state.downloading.store(false, Ordering::SeqCst);
        SETUP_RUNNING.store(false, Ordering::SeqCst);
        return Err(BUSY.into());
    }
    let result = run_inner(&app, &state).await;
    state.summary_model_downloading.store(false, Ordering::SeqCst);
    state.downloading.store(false, Ordering::SeqCst);
    SETUP_RUNNING.store(false, Ordering::SeqCst);
    result
}

async fn run_inner(app: &AppHandle, state: &AppState) -> Result<(), String> {
    let app_data = &state.app_data;
    let status = status_for(app_data);
    if status.ready {
        return Ok(());
    }
    if !status.enough_space {
        return Err(format!(
            "There isn't enough free disk space. Please free up about {:.1} GB and try again.",
            status.shortfall_bytes as f64 / 1e9
        ));
    }
    let plan: Vec<(&'static str, u64)> =
        status.steps.iter().filter(|s| !s.installed).map(|s| (s.id, s.size_bytes)).collect();
    let tracker = Mutex::new(Tracker::new(plan.clone()));
    let emit = |p: Option<SetupProgress>| {
        if let Some(p) = p {
            let _ = app.emit("setup-progress", p);
        }
    };

    for (index, (id, total)) in plan.iter().copied().enumerate() {
        tracker.lock().unwrap().start_step(index);
        match id {
            "speech" => {
                emit(tracker.lock().unwrap().progress("downloading", 0));
                let res = models::download(app_data, |p| {
                    let (phase, done) = match p.stage.as_str() {
                        "vad" => ("downloading", p.downloaded),
                        // The speech archive comes after the small voice detector.
                        "speech" => ("downloading", total.saturating_sub(p.total) + p.downloaded),
                        _ => ("unpacking", total),
                    };
                    emit(tracker.lock().unwrap().progress(phase, done));
                })
                .await;
                res.map_err(|e| friendly("speech model", e))?;
                if !models::status(app_data).installed {
                    return Err("The speech model couldn't be installed. Please press Try again.".into());
                }
            }
            _ => {
                let already = sa_summary::download::partial_bytes(app_data, &sa_summary::download::GEMMA);
                emit(tracker.lock().unwrap().progress("downloading", already));
                state.cancel_summary_download.store(false, Ordering::SeqCst);
                let res = sa_summary::download::download_model(app_data, &state.cancel_summary_download, |p| {
                    let phase = if p.stage == "checking" { "checking" } else { "downloading" };
                    emit(tracker.lock().unwrap().progress(phase, p.downloaded));
                })
                .await;
                res.map_err(|e| friendly("writing model", e))?;
                if !sa_summary::model_path(app_data).is_file() {
                    return Err("The writing model couldn't be installed. Please press Try again.".into());
                }
            }
        }
    }
    let last = plan.len() - 1;
    let mut t = tracker.lock().unwrap();
    t.start_step(last);
    let total = plan[last].1;
    emit(t.progress("done", total));
    log::info!("setup: all required models installed");
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn speed_needs_two_samples_then_smooths() {
        let mut s = SpeedMeter::default();
        assert_eq!(s.update(0.0, 0), None);
        // Too short an interval: ignored.
        assert_eq!(s.update(0.1, 1_000_000), None);
        assert_eq!(s.update(1.0, 10_000_000), Some(10_000_000.0));
        // A 20 MB/s second only moves the average part of the way.
        let r = s.update(2.0, 30_000_000).unwrap();
        assert!((r - 12_000_000.0).abs() < 1.0, "{r}");
        // A stall pulls it down but not to zero.
        let r2 = s.update(3.0, 30_000_000).unwrap();
        assert!(r2 > 0.0 && r2 < r);
    }

    #[test]
    fn speed_rebase_keeps_rate_and_ignores_jumps() {
        let mut s = SpeedMeter::default();
        s.update(0.0, 0);
        s.update(1.0, 5_000_000);
        s.rebase();
        // A resumed file starts at 1 GB: not counted as a burst of speed.
        assert_eq!(s.update(2.0, 1_000_000_000), Some(5_000_000.0));
        // Going backwards (a part restarted) counts as no progress, not a panic.
        let r = s.update(3.0, 999_000_000).unwrap();
        assert!(r < 5_000_000.0);
    }

    #[test]
    fn time_left() {
        assert_eq!(seconds_left(100, None), None);
        assert_eq!(seconds_left(100, Some(0.0)), None);
        assert_eq!(seconds_left(100, Some(10.0)), Some(10));
        assert_eq!(seconds_left(101, Some(10.0)), Some(11));
        assert_eq!(seconds_left(0, Some(10.0)), Some(0));
        assert_eq!(seconds_left(3_000_000_000, Some(5_000_000.0)), Some(600));
    }

    #[test]
    fn space_maths() {
        const GB: u64 = 1_000_000_000;
        assert_eq!(space_check(None, 4 * GB, SPACE_MARGIN), (true, 0));
        assert_eq!(space_check(Some(10 * GB), 4 * GB, SPACE_MARGIN), (true, 0));
        // Exactly enough including the margin.
        assert_eq!(space_check(Some(4 * GB + SPACE_MARGIN), 4 * GB, SPACE_MARGIN), (true, 0));
        assert_eq!(space_check(Some(4 * GB), 4 * GB, SPACE_MARGIN), (false, SPACE_MARGIN));
        assert_eq!(space_check(Some(0), 4 * GB, SPACE_MARGIN), (false, 4 * GB + SPACE_MARGIN));
        assert_eq!(space_check(Some(1), u64::MAX, SPACE_MARGIN), (false, u64::MAX - 1));
    }

    #[test]
    fn disk_needed_counts_unpacking() {
        assert_eq!(disk_needed(false, 490, 0), 0);
        assert_eq!(disk_needed(true, 490, 0), 490 + SPEECH_UNPACKED_BYTES);
        assert_eq!(disk_needed(false, 490, 3_000), 3_000);
        assert_eq!(disk_needed(true, 490, 3_000), 490 + SPEECH_UNPACKED_BYTES + 3_000);
    }

    #[test]
    fn throttle_four_per_second_unless_forced() {
        let mut t = Throttle::default();
        assert!(t.due(0.0, false));
        assert!(!t.due(0.1, false));
        assert!(t.due(0.1, true));
        assert!(!t.due(0.3, false));
        assert!(t.due(0.4, false));
    }

    #[test]
    fn tracker_combines_steps() {
        let mut tr = Tracker::new(vec![("speech", 100), ("writing", 900)]);
        let p = tr.progress("downloading", 50).unwrap();
        assert_eq!((p.step, p.step_index, p.step_count, p.overall_done, p.overall_total), ("speech", 0, 2, 50, 1000));
        tr.start_step(1);
        let p = tr.progress("downloading", 2_000).unwrap(); // clamped to the step size
        assert_eq!((p.step, p.step_done, p.step_total, p.overall_done), ("writing", 900, 900, 1000));
        assert_eq!(p.seconds_left.unwrap_or(0), 0);
    }

    #[test]
    fn status_of_empty_folder_lists_both_steps() {
        let tmp = tempfile::tempdir().unwrap();
        let s = status_for(tmp.path());
        assert!(!s.ready);
        assert_eq!(s.steps.iter().map(|s| s.id).collect::<Vec<_>>(), ["speech", "writing"]);
        assert_eq!(s.bytes_needed, s.steps[0].size_bytes + s.steps[1].size_bytes);
        assert!(s.disk_needed > s.bytes_needed);
    }
}
