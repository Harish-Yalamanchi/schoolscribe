//! User settings (settings.json in the app data folder) and the retention clean-up they drive.
//! Deliberately no performance knobs: threads, models and priorities are automatic.

use std::path::{Path, PathBuf};

use serde::{Deserialize, Serialize};

pub const DEFAULT_CONSENT: &str = "Hi everyone, is it OK if I record this meeting? It helps me take good notes. The recording stays on my laptop, isn't shared with anyone, and is deleted after 21 days. Just let me know if you'd rather I didn't.";
/// Earlier default wordings: a saved notice still equal to one of these moves to the new default.
const OLD_DEFAULT_CONSENTS: &[&str] = &["Before we start: I'd like to record this meeting so I can write accurate notes. The recording and transcript stay on my laptop, are not shared, and are deleted automatically after 21 days. This includes anyone joining online. Please tell me now if you'd rather not be recorded."];

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq)]
#[serde(rename_all = "camelCase", default)]
pub struct Settings {
    /// The notice read aloud / pasted into the call chat before every recording (always shown).
    pub consent_text: String,
    /// Write the minutes automatically after a recording stops.
    pub auto_summary: bool,
    /// 100, 125 or 150 (%).
    pub text_size: u32,
    pub keep_awake: bool,
    /// Words the teacher marked "always allow" in the parent-email name check (school terms).
    /// They never override a known meeting name or a "Mr/Ms X" title.
    pub name_check_allow: Vec<String>,
    /// Offer to record when another app starts using the microphone.
    pub mic_activity_hints: bool,
    /// Which model writes minutes, emails, answers and summary edits (Settings → AI models).
    pub writing_model: sa_summary::WritingModel,
}

impl Default for Settings {
    fn default() -> Self {
        Self {
            consent_text: DEFAULT_CONSENT.to_string(),
            auto_summary: false,
            text_size: 100,
            keep_awake: true,
            name_check_allow: Vec::new(),
            mic_activity_hints: true,
            writing_model: sa_summary::WritingModel::Gemma,
        }
    }
}

impl Settings {
    /// Clamps anything a hand-edited file could get wrong.
    pub fn validated(mut self) -> Self {
        if ![100, 125, 150].contains(&self.text_size) {
            self.text_size = 100;
        }
        if self.consent_text.trim().is_empty() || OLD_DEFAULT_CONSENTS.contains(&self.consent_text.trim()) {
            self.consent_text = DEFAULT_CONSENT.to_string();
        }
        self.consent_text = self.consent_text.chars().take(1000).collect();
        let mut words: Vec<String> = self
            .name_check_allow
            .iter()
            .map(|w| w.trim().chars().take(40).collect::<String>())
            .filter(|w| !w.is_empty() && !w.contains(char::is_whitespace))
            .collect();
        words.sort_by_key(|w| w.to_lowercase());
        words.dedup_by_key(|w| w.to_lowercase());
        words.truncate(500);
        self.name_check_allow = words;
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

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn old_default_notice_moves_to_the_new_wording() {
        let s = Settings { consent_text: OLD_DEFAULT_CONSENTS[0].into(), ..Settings::default() }.validated();
        assert_eq!(s.consent_text, DEFAULT_CONSENT);
        // A teacher's own wording is kept.
        let s = Settings { consent_text: "We're recording, OK?".into(), ..Settings::default() }.validated();
        assert_eq!(s.consent_text, "We're recording, OK?");
    }

    #[test]
    fn defaults_and_validation() {
        let s = Settings {
            text_size: 130,
            consent_text: "  ".into(),
            name_check_allow: vec!["NAPLAN".into(), "naplan".into(), " ".into(), "two words".into(), "IEP".into()],
            ..Default::default()
        }
        .validated();
        assert_eq!(s.text_size, 100);
        assert_eq!(s.consent_text, DEFAULT_CONSENT);
        assert_eq!(s.name_check_allow, vec!["IEP", "NAPLAN"]);
        assert!(s.keep_awake && !s.auto_summary && s.mic_activity_hints);
    }

    #[test]
    fn old_settings_files_still_load() {
        // v0.3 files had retention and reminder switches; they are ignored now (21 days, always on).
        let s: Settings = serde_json::from_str(
            r#"{"autoSummary": true, "deleteMeetingsAfterDays": 0, "consentReminder": false}"#,
        )
        .unwrap();
        assert!(s.auto_summary);
        assert_eq!(s.text_size, 100);
        assert_eq!(s.writing_model, sa_summary::WritingModel::Gemma, "files from before the model choice use Gemma");
        let q: Settings = serde_json::from_str(r#"{"writingModel": "qwen"}"#).unwrap();
        assert_eq!(q.writing_model, sa_summary::WritingModel::Qwen);
    }
}
