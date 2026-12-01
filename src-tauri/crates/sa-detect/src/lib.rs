//! Notices when another app is using a microphone, so SchoolScribe can *offer* to record a meeting
//! and, while recording, *ask* whether to stop when that app stops using the microphone.
//!
//! This detects microphone use, not meetings: dictation looks the same as a call. It never starts
//! or stops anything itself. There is no list of app names: any app that captures audio counts;
//! names are only used to label the question ("Microsoft Teams is using the microphone").
//!
//! Platform code sits behind [`MicActivitySource`]:
//! - Windows: documented Core Audio session API (`IMMDeviceEnumerator::EnumAudioEndpoints(eCapture)`
//!   → `IAudioSessionManager2::GetSessionEnumerator` → `IAudioSessionControl2` state + process id).
//! - Other systems: not implemented yet, always [`Scan::Unknown`]. macOS plan (14.2+):
//!   `kAudioHardwarePropertyProcessObjectList` + `kAudioProcessPropertyIsRunningInput` +
//!   `kAudioProcessPropertyPID` (to verify on a Mac).
//!
//! Fail-safe rule: a scan that failed, fully or partly, without finding anyone is [`Scan::Unknown`],
//! never "nobody is using the microphone". Unknown scans never move the tracker towards a hint.

use std::collections::{BTreeMap, BTreeSet};

use serde::Serialize;

#[cfg(windows)]
mod windows_impl;

/// A process that has an active capture (microphone) audio session.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct MicUser {
    pub pid: u32,
    /// Label for the UI only ("Microsoft Teams", "Google Chrome", or the exe name).
    pub app: String,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Scan {
    /// At least one other process is capturing (positive evidence, even if another device failed).
    Active(Vec<MicUser>),
    /// Every device and session was read successfully and nobody else is capturing.
    Idle,
    /// The scan failed or was incomplete and found nobody: we don't know.
    Unknown(String),
}

/// Something that can look at who is using the microphone right now.
/// Call `scan` from one thread only (on Windows it initialises COM on that thread).
pub trait MicActivitySource: Send {
    fn scan(&mut self) -> Scan;
}

/// The source for this operating system.
pub fn platform_source() -> Box<dyn MicActivitySource> {
    #[cfg(windows)]
    {
        Box::new(windows_impl::WasapiSessions::new())
    }
    #[cfg(not(windows))]
    {
        Box::new(Unsupported)
    }
}

#[cfg(not(windows))]
struct Unsupported;

#[cfg(not(windows))]
impl MicActivitySource for Unsupported {
    fn scan(&mut self) -> Scan {
        Scan::Unknown("microphone activity detection is not available on this system yet".into())
    }
}

/// A process must be seen in this many consecutive complete scans before we offer to record.
pub const START_SCANS: u32 = 2;
/// The apps seen during a recording must be absent for this many consecutive complete scans before
/// we ask whether to stop.
pub const END_SCANS: u32 = 5;
/// After this many consecutive Unknown scans the status shown to the user becomes "unknown".
pub const UNKNOWN_SCANS: u32 = 10;

/// What the UI shows.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct MicStatus {
    /// "in-use" | "idle" | "unknown"
    pub state: &'static str,
    /// Apps currently using the microphone (labels, sorted, no duplicates).
    pub apps: Vec<String>,
    /// Why it's unknown (for the log / a tooltip).
    pub reason: Option<String>,
}

/// A hint to show. The UI asks; it never acts on its own.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase", tag = "kind")]
pub enum Hint {
    /// A new app started using the microphone ("Record this meeting?").
    Started { apps: Vec<String> },
    /// While recording: every app seen during the recording stopped using the microphone
    /// ("Stop recording?").
    Ended { apps: Vec<String> },
}

#[derive(Debug, Clone)]
struct Seen {
    app: String,
    present_streak: u32,
    absent_streak: u32,
    announced: bool,
    /// Seen in the last complete scan (Unknown scans don't change it).
    present_now: bool,
}

/// Turns raw scans into a stable status and occasional hints (pure logic, unit-tested).
#[derive(Debug, Default)]
pub struct Tracker {
    seen: BTreeMap<u32, Seen>,
    unknown_streak: u32,
    last_reason: Option<String>,
    /// While recording: processes seen capturing since the recording started.
    rec_pids: BTreeSet<u32>,
    rec_labels: BTreeSet<String>,
    rec_absent_streak: u32,
    was_recording: bool,
    /// At least one complete scan (Active or Idle) has been seen.
    observed: bool,
}

impl Tracker {
    pub fn update(&mut self, scan: Scan, recording: bool) -> Vec<Hint> {
        if recording != self.was_recording {
            self.rec_pids.clear();
            self.rec_labels.clear();
            self.rec_absent_streak = 0;
            self.was_recording = recording;
        }
        let users = match scan {
            Scan::Unknown(reason) => {
                // Unknown never counts as present or absent: reset every streak.
                self.unknown_streak += 1;
                self.last_reason = Some(reason);
                for s in self.seen.values_mut() {
                    s.present_streak = 0;
                    s.absent_streak = 0;
                }
                self.rec_absent_streak = 0;
                return Vec::new();
            }
            Scan::Idle => Vec::new(),
            Scan::Active(u) => u,
        };
        self.unknown_streak = 0;
        self.last_reason = None;
        self.observed = true;

        let present: BTreeMap<u32, String> = users.into_iter().map(|u| (u.pid, u.app)).collect();
        let mut started = BTreeSet::new();
        for (pid, app) in &present {
            let s = self.seen.entry(*pid).or_insert(Seen {
                app: app.clone(),
                present_streak: 0,
                absent_streak: 0,
                announced: false,
                present_now: false,
            });
            s.app = app.clone();
            s.present_streak += 1;
            s.absent_streak = 0;
            s.present_now = true;
            if !s.announced && s.present_streak >= START_SCANS {
                s.announced = true;
                started.insert(s.app.clone());
            }
        }
        self.seen.retain(|pid, s| {
            if present.contains_key(pid) {
                return true;
            }
            s.present_streak = 0;
            s.absent_streak += 1;
            s.present_now = false;
            s.absent_streak < END_SCANS
        });

        let mut hints = Vec::new();
        if !started.is_empty() {
            hints.push(Hint::Started { apps: started.into_iter().collect() });
        }
        if recording {
            for (pid, app) in &present {
                self.rec_pids.insert(*pid);
                self.rec_labels.insert(app.clone());
            }
            if !self.rec_pids.is_empty() {
                if self.rec_pids.iter().any(|p| present.contains_key(p)) {
                    self.rec_absent_streak = 0;
                } else {
                    self.rec_absent_streak += 1;
                    if self.rec_absent_streak >= END_SCANS {
                        hints.push(Hint::Ended { apps: std::mem::take(&mut self.rec_labels).into_iter().collect() });
                        self.rec_pids.clear();
                        self.rec_absent_streak = 0;
                    }
                }
            }
        }
        hints
    }

    pub fn status(&self) -> MicStatus {
        // Before any complete scan we know nothing: never report "idle" (nobody on the mic) then.
        if !self.observed || self.unknown_streak >= UNKNOWN_SCANS {
            return MicStatus { state: "unknown", apps: Vec::new(), reason: self.last_reason.clone() };
        }
        let apps: BTreeSet<String> = self.seen.values().filter(|s| s.announced && s.present_now).map(|s| s.app.clone()).collect();
        MicStatus { state: if apps.is_empty() { "idle" } else { "in-use" }, apps: apps.into_iter().collect(), reason: None }
    }
}

/// "ms-teams.exe" → "ms-teams" (used when an exe has no description).
pub fn label_from_path(path: &str) -> String {
    let file = path.rsplit(['\\', '/']).next().unwrap_or(path);
    let stem = file.strip_suffix(".exe").or_else(|| file.strip_suffix(".EXE")).unwrap_or(file);
    if stem.is_empty() { "Another app".to_string() } else { stem.to_string() }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn active(list: &[(u32, &str)]) -> Scan {
        Scan::Active(list.iter().map(|(p, a)| MicUser { pid: *p, app: a.to_string() }).collect())
    }

    #[test]
    fn offers_after_two_scans_once() {
        let mut t = Tracker::default();
        assert!(t.update(active(&[(7, "Teams")]), false).is_empty());
        assert_eq!(t.update(active(&[(7, "Teams")]), false), vec![Hint::Started { apps: vec!["Teams".into()] }]);
        assert!(t.update(active(&[(7, "Teams")]), false).is_empty(), "only once");
        assert_eq!(t.status().state, "in-use");
        assert_eq!(t.status().apps, vec!["Teams"]);
    }

    #[test]
    fn unknown_never_counts_as_nobody() {
        let mut t = Tracker::default();
        t.update(active(&[(7, "Teams")]), true);
        t.update(active(&[(7, "Teams")]), true);
        // Four idle scans, then the scan fails, then idle again: the streak restarts.
        for _ in 0..4 {
            assert!(t.update(Scan::Idle, true).is_empty());
        }
        assert!(t.update(Scan::Unknown("device gone".into()), true).is_empty());
        for _ in 0..4 {
            assert!(t.update(Scan::Idle, true).is_empty(), "streak must restart after Unknown");
        }
        assert_eq!(t.update(Scan::Idle, true), vec![Hint::Ended { apps: vec!["Teams".into()] }]);
    }

    #[test]
    fn unknown_until_a_complete_scan() {
        let mut t = Tracker::default();
        assert_eq!(t.status().state, "unknown");
        t.update(Scan::Unknown("first scan failed".into()), false);
        assert_eq!(t.status().state, "unknown", "a failed first scan must not read as idle");
        t.update(Scan::Idle, false);
        assert_eq!(t.status().state, "idle");
    }

    #[test]
    fn unknown_does_not_bring_back_an_app_that_left() {
        let mut t = Tracker::default();
        t.update(active(&[(7, "Teams")]), false);
        t.update(active(&[(7, "Teams")]), false);
        t.update(Scan::Idle, false);
        t.update(Scan::Unknown("blip".into()), false);
        assert_eq!(t.status().state, "idle");
    }

    #[test]
    fn long_unknown_shows_unknown() {
        let mut t = Tracker::default();
        for _ in 0..UNKNOWN_SCANS {
            t.update(Scan::Unknown("COM failed".into()), false);
        }
        let s = t.status();
        assert_eq!(s.state, "unknown");
        assert_eq!(s.reason.as_deref(), Some("COM failed"));
    }

    #[test]
    fn end_hint_ignores_always_on_apps_started_after_and_fires_once() {
        let mut t = Tracker::default();
        // An always-on app (pid 1) was already there; recording starts during a Teams call (pid 2).
        t.update(active(&[(1, "Voice")]), false);
        t.update(active(&[(1, "Voice")]), false);
        t.update(active(&[(1, "Voice"), (2, "Teams")]), true);
        // Teams leaves; the always-on app stays → no end hint (fail safe: keep recording).
        for _ in 0..10 {
            assert!(t.update(active(&[(1, "Voice")]), true).iter().all(|h| !matches!(h, Hint::Ended { .. })));
        }
    }

    #[test]
    fn end_hint_when_call_app_stops_and_new_app_offer_while_another_runs() {
        let mut t = Tracker::default();
        t.update(active(&[(2, "Teams")]), true);
        t.update(active(&[(2, "Teams")]), true);
        let mut hints = Vec::new();
        for _ in 0..END_SCANS {
            hints.extend(t.update(Scan::Idle, true));
        }
        assert_eq!(hints, vec![Hint::Ended { apps: vec!["Teams".into()] }]);
        // Not recording: a second app starting while the first is still on is offered too.
        let mut t = Tracker::default();
        t.update(active(&[(1, "Voice")]), false);
        t.update(active(&[(1, "Voice")]), false);
        t.update(active(&[(1, "Voice"), (3, "Zoom")]), false);
        assert_eq!(t.update(active(&[(1, "Voice"), (3, "Zoom")]), false), vec![Hint::Started { apps: vec!["Zoom".into()] }]);
    }

    #[test]
    fn flicker_does_not_re_offer() {
        let mut t = Tracker::default();
        t.update(active(&[(2, "Teams")]), false);
        t.update(active(&[(2, "Teams")]), false);
        // Short gap (mute/unmute, device switch) shorter than END_SCANS: still the same activity.
        t.update(Scan::Idle, false);
        t.update(Scan::Idle, false);
        assert!(t.update(active(&[(2, "Teams")]), false).is_empty());
        assert!(t.update(active(&[(2, "Teams")]), false).is_empty());
    }

    #[test]
    fn recording_without_any_other_app_never_asks() {
        let mut t = Tracker::default();
        for _ in 0..20 {
            assert!(t.update(Scan::Idle, true).is_empty());
        }
    }

    #[test]
    fn labels() {
        assert_eq!(label_from_path(r"C:\Program Files\WindowsApps\MSTeams_1\ms-teams.exe"), "ms-teams");
        assert_eq!(label_from_path("zoom"), "zoom");
        assert_eq!(label_from_path(""), "Another app");
    }
}
