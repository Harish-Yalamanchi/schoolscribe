//! User settings (settings.json in the app data folder) and the retention clean-up they drive.
//! Deliberately no performance knobs: threads, models and priorities are automatic.

use std::path::{Path, PathBuf};

use serde::{Deserialize, Serialize};

pub const DEFAULT_CONSENT: &str = "This meeting is being recorded and transcribed on this laptop to write the minutes. \
Please let everyone know, including anyone joining online.";

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq)]
#[serde(rename_all = "camelCase", default)]
pub struct Settings {
    /// Delete the audio recording of a meeting this many days after it ended (0 = never).
    pub delete_audio_after_days: u32,
    /// Delete the whole meeting (transcript, minutes, audio) after this many days (0 = never).
    pub delete_meetings_after_days: u32,
    pub consent_reminder: bool,
    pub consent_text: String,
    /// Write the minutes automatically after a recording stops.
    pub auto_summary: bool,
    /// 100, 125 or 150 (%).
    pub text_size: u32,
    pub keep_awake: bool,
}

impl Default for Settings {
    fn default() -> Self {
        Self {
            delete_audio_after_days: 0,
            delete_meetings_after_days: 0,
            consent_reminder: true,
            consent_text: DEFAULT_CONSENT.to_string(),
            auto_summary: false,
            text_size: 100,
            keep_awake: true,
        }
    }
}

const ALLOWED_DAYS: [u32; 6] = [0, 1, 7, 30, 90, 365];

impl Settings {
    /// Clamps anything a hand-edited file could get wrong.
    pub fn validated(mut self) -> Self {
        if !ALLOWED_DAYS.contains(&self.delete_audio_after_days) {
            self.delete_audio_after_days = 0;
        }
        if !ALLOWED_DAYS.contains(&self.delete_meetings_after_days) {
            self.delete_meetings_after_days = 0;
        }
        if ![100, 125, 150].contains(&self.text_size) {
            self.text_size = 100;
        }
        if self.consent_text.trim().is_empty() {
            self.consent_text = DEFAULT_CONSENT.to_string();
        }
        self.consent_text = self.consent_text.chars().take(600).collect();
        self
    }
}

fn path(app_data: &Path) -> PathBuf {
    app_data.join("settings.json")
}

pub fn load(app_data: &Path) -> Settings {
    std::fs::read_to_string(path(app_data))
        .ok()
        .and_then(|s| serde_json::from_str::<Settings>(&s).ok())
        .unwrap_or_default()
        .validated()
}

pub fn save(app_data: &Path, s: &Settings) -> anyhow::Result<()> {
    let tmp = path(app_data).with_extension("json.tmp");
    std::fs::write(&tmp, serde_json::to_string_pretty(s)?)?;
    std::fs::rename(&tmp, path(app_data))?;
    Ok(())
}

/// Applies the retention settings. Only touches meetings that have finished and only deletes audio
/// files inside our recordings folder. Returns (audio files deleted, meetings deleted).
pub fn apply_retention(store: &sa_store::Store, recordings_dir: &Path, s: &Settings) -> (usize, usize) {
    if s.delete_audio_after_days == 0 && s.delete_meetings_after_days == 0 {
        return (0, 0);
    }
    let now = chrono::Local::now();
    let age_days = |m: &sa_store::Meeting| -> Option<i64> {
        let end = m.ended_at.as_deref().unwrap_or(&m.started_at);
        chrono::DateTime::parse_from_rfc3339(end).ok().map(|t| (now - t.with_timezone(&chrono::Local)).num_days())
    };
    let remove_audio = |p: &str| -> bool {
        let p = Path::new(p);
        p.starts_with(recordings_dir) && std::fs::remove_file(p).is_ok()
    };
    let (mut audio, mut meetings) = (0, 0);
    let Ok(list) = store.list_meetings() else { return (0, 0) };
    for m in list.iter().filter(|m| m.status != "recording") {
        let Some(age) = age_days(m) else { continue };
        if s.delete_meetings_after_days > 0 && age >= s.delete_meetings_after_days as i64 {
            if let Ok(Some(audio_path)) = store.delete_meeting(&m.id) {
                remove_audio(&audio_path);
            }
            meetings += 1;
        } else if s.delete_audio_after_days > 0 && age >= s.delete_audio_after_days as i64 && remove_audio(&m.audio_path) {
            audio += 1;
        }
    }
    if audio + meetings > 0 {
        log::info!("retention: deleted {audio} recording(s) and {meetings} meeting(s)");
    }
    (audio, meetings)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn defaults_and_validation() {
        let s = Settings { text_size: 130, delete_audio_after_days: 5, consent_text: "  ".into(), ..Default::default() }.validated();
        assert_eq!(s.text_size, 100);
        assert_eq!(s.delete_audio_after_days, 0);
        assert_eq!(s.consent_text, DEFAULT_CONSENT);
        assert!(s.consent_reminder && s.keep_awake && !s.auto_summary);
    }

    #[test]
    fn missing_fields_take_defaults() {
        let s: Settings = serde_json::from_str(r#"{"autoSummary": true}"#).unwrap();
        assert!(s.auto_summary);
        assert_eq!(s.text_size, 100);
    }

    #[test]
    fn retention_deletes_only_old_audio_in_our_folder() {
        let dir = tempfile::tempdir().unwrap();
        let rec = dir.path().join("rec");
        std::fs::create_dir_all(&rec).unwrap();
        let store = sa_store::Store::open(&dir.path().join("t.db")).unwrap();
        let wav = rec.join("a.wav");
        std::fs::write(&wav, b"x").unwrap();
        let m = store.create_meeting("Old", &wav.to_string_lossy()).unwrap();
        store.finish_meeting(&m.id, 1000).unwrap();
        // Just finished: nothing is old enough yet.
        let s = Settings { delete_audio_after_days: 7, ..Default::default() };
        assert_eq!(apply_retention(&store, &rec, &s), (0, 0));
        assert!(wav.exists());
    }
}
