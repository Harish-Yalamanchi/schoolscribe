//! Automatic, signed updates (Tauri's official updater plugin).
//!
//! About 2 minutes after start, then once a day, the app fetches the fixed `latest.json` from the
//! project's GitHub releases (HTTPS only, see `plugins.updater` in tauri.conf.json). If it names
//! a newer version, the installer is downloaded in the background and its minisign (ed25519)
//! signature is checked by the plugin against the public key built into the app; the signature
//! must also name the same version (`requireSignedVersion`), so an old release can't be passed
//! off as a new one. Only a verified update is announced ("update-ready"). Nothing is installed
//! until the user clicks "Restart now", and never while recording or writing a summary.
//! The requests carry nothing but what a browser download would: no identifiers, no query
//! parameters, no telemetry. Failures are logged and simply tried again the next day.

use std::sync::atomic::Ordering;
use std::sync::{Arc, Mutex};
use std::time::Duration;

use serde::Serialize;
use tauri::{AppHandle, Emitter, Manager, State};
use tauri_plugin_updater::{Update, UpdaterExt};

use crate::commands::{AppState, Phase};

/// First check a little after start, so start-up stays quick.
const FIRST_CHECK_AFTER: Duration = Duration::from_secs(120);
/// Then once a day.
const CHECK_EVERY: Duration = Duration::from_secs(24 * 60 * 60);
/// Release notes come from latest.json; shown as plain text and kept short.
const MAX_NOTES_CHARS: usize = 600;

#[derive(Debug, Clone, Serialize, PartialEq)]
#[serde(rename_all = "camelCase")]
pub struct UpdateInfo {
    pub version: String,
    pub notes: String,
}

#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct UpdateStatus {
    pub current_version: String,
    /// A downloaded, signature-checked update waiting for "Restart now".
    pub ready: Option<UpdateInfo>,
}

/// A verified update kept in memory until the user installs it (or the app closes).
pub struct Ready {
    update: Update,
    bytes: Vec<u8>,
    info: UpdateInfo,
}

#[derive(Default)]
pub struct UpdaterState {
    ready: Mutex<Option<Arc<Ready>>>,
}

/// Strict "is newer" check (the plugin checks too; this also stops re-downloading the same or an
/// older version than one already waiting). Anything that isn't valid semver is never newer.
pub fn worth_downloading(current: &str, offered: &str, already_ready: Option<&str>) -> bool {
    let parse = |v: &str| semver::Version::parse(v.trim().trim_start_matches('v')).ok();
    let (Some(cur), Some(new)) = (parse(current), parse(offered)) else { return false };
    if new <= cur {
        return false;
    }
    match already_ready {
        None => true,
        Some(r) => parse(r).is_none_or(|r| new > r),
    }
}

/// Why installing has to wait, if it does.
pub fn install_blocker(recording: bool, summarizing: bool) -> Option<&'static str> {
    if recording {
        Some("SchoolScribe will update after the recording has stopped.")
    } else if summarizing {
        Some("SchoolScribe will update after the summary has been written.")
    } else {
        None
    }
}

/// Release notes as short plain text (control characters removed, length capped).
pub fn clean_notes(body: Option<&str>) -> String {
    let text: String = body
        .unwrap_or("")
        .chars()
        .filter(|c| !c.is_control() || *c == '\n')
        .collect();
    let text = text.trim();
    if text.chars().count() <= MAX_NOTES_CHARS {
        return text.to_string();
    }
    let cut: String = text.chars().take(MAX_NOTES_CHARS).collect();
    format!("{}…", cut.trim_end())
}

/// Starts the background checks. Development builds never check.
pub fn spawn(app: AppHandle) {
    if cfg!(debug_assertions) {
        log::info!("automatic updates are off in development builds");
        return;
    }
    tauri::async_runtime::spawn(async move {
        tokio::time::sleep(FIRST_CHECK_AFTER).await;
        loop {
            if let Err(e) = check_once(&app).await {
                log::warn!("update check failed (will try again tomorrow): {e:#}");
            }
            tokio::time::sleep(CHECK_EVERY).await;
        }
    });
}

async fn check_once(app: &AppHandle) -> anyhow::Result<()> {
    let state = app.state::<UpdaterState>();
    let waiting = state.ready.lock().unwrap().as_ref().map(|r| r.info.version.clone());
    let Some(update) = app.updater()?.check().await? else {
        log::info!("SchoolScribe is up to date");
        return Ok(());
    };
    if !worth_downloading(&update.current_version, &update.version, waiting.as_deref()) {
        return Ok(());
    }
    log::info!("downloading SchoolScribe {} in the background", update.version);
    // `download` verifies the signature (and the signed version) before returning the bytes.
    let bytes = update.download(|_, _| {}, || {}).await?;
    let info = UpdateInfo { version: update.version.clone(), notes: clean_notes(update.body.as_deref()) };
    log::info!("SchoolScribe {} downloaded and verified; waiting for Restart now", info.version);
    *state.ready.lock().unwrap() = Some(Arc::new(Ready { update, bytes, info: info.clone() }));
    let _ = app.emit("update-ready", info);
    Ok(())
}

#[tauri::command]
pub fn update_status(app: AppHandle, state: State<'_, UpdaterState>) -> UpdateStatus {
    UpdateStatus {
        current_version: app.package_info().version.to_string(),
        ready: state.ready.lock().unwrap().as_ref().map(|r| r.info.clone()),
    }
}

/// Installs the waiting update and restarts. Only ever called from the user's "Restart now".
#[tauri::command]
pub async fn update_install(app: AppHandle) -> Result<(), String> {
    let ready = app
        .state::<UpdaterState>()
        .ready
        .lock()
        .unwrap()
        .clone()
        .ok_or("No update is ready yet.")?;
    let handle = app.clone();
    tauri::async_runtime::spawn_blocking(move || -> Result<(), String> {
        let state = handle.state::<AppState>();
        // Hold the recording phase while installing so a recording can't start meanwhile, and
        // take the "summarising" flag so no summary can start either.
        let phase = state.phase.lock().unwrap();
        if let Some(why) = install_blocker(*phase != Phase::Idle, state.summarizing.load(Ordering::SeqCst) || state.identifying.load(Ordering::SeqCst)) {
            return Err(why.into());
        }
        if state.summarizing.swap(true, Ordering::SeqCst) {
            return Err(install_blocker(false, true).unwrap_or_default().into());
        }
        log::info!("installing SchoolScribe {}", ready.info.version);
        // Re-verifies the signature, then (Windows) starts the passive installer and exits, or
        // (macOS) replaces the app bundle.
        if let Err(e) = ready.update.install(&ready.bytes) {
            state.summarizing.store(false, Ordering::SeqCst);
            log::warn!("installing the update failed: {e}");
            return Err("The update couldn't be installed. SchoolScribe will try again later.".into());
        }
        drop(phase);
        Ok(())
    })
    .await
    .map_err(|e| e.to_string())??;
    app.restart();
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn only_strictly_newer_versions_are_downloaded() {
        assert!(worth_downloading("0.7.0", "0.7.1", None));
        assert!(worth_downloading("0.7.0", "v1.0.0", None));
        assert!(!worth_downloading("0.7.0", "0.7.0", None));
        assert!(!worth_downloading("0.7.0", "0.6.9", None));
        assert!(!worth_downloading("0.7.0", "0.7.0-beta.1", None));
        assert!(!worth_downloading("0.7.0", "not-a-version", None));
        assert!(!worth_downloading("garbage", "0.8.0", None));
    }

    #[test]
    fn a_waiting_update_is_only_replaced_by_a_newer_one() {
        assert!(!worth_downloading("0.7.0", "0.7.1", Some("0.7.1")));
        assert!(!worth_downloading("0.7.0", "0.7.1", Some("0.7.2")));
        assert!(worth_downloading("0.7.0", "0.7.2", Some("0.7.1")));
    }

    #[test]
    fn install_waits_for_recording_and_summaries() {
        assert!(install_blocker(true, false).is_some());
        assert!(install_blocker(false, true).is_some());
        assert!(install_blocker(true, true).unwrap().contains("recording"));
        assert_eq!(install_blocker(false, false), None);
    }

    #[test]
    fn notes_are_short_plain_text() {
        assert_eq!(clean_notes(None), "");
        assert_eq!(clean_notes(Some("  Fixes\u{7}\r\n- one  ")), "Fixes\n- one");
        let long = "a".repeat(MAX_NOTES_CHARS + 50);
        let out = clean_notes(Some(&long));
        assert_eq!(out.chars().count(), MAX_NOTES_CHARS + 1);
        assert!(out.ends_with('…'));
    }

    #[test]
    fn checks_are_rare() {
        assert!(FIRST_CHECK_AFTER >= Duration::from_secs(60));
        assert_eq!(CHECK_EVERY, Duration::from_secs(86_400));
    }

    /// The app must only ever trust the pinned key and the fixed HTTPS GitHub address.
    #[test]
    fn updater_config_is_pinned_and_strict() {
        let conf = std::fs::read_to_string(concat!(env!("CARGO_MANIFEST_DIR"), "/tauri.conf.json")).unwrap();
        let v: serde_json::Value = serde_json::from_str(&conf).unwrap();
        let u = &v["plugins"]["updater"];
        assert_eq!(
            u["endpoints"],
            serde_json::json!(["https://github.com/Harish-Yalamanchi/schoolscribe/releases/latest/download/latest.json"])
        );
        assert_eq!(
            u["pubkey"],
            "dW50cnVzdGVkIGNvbW1lbnQ6IG1pbmlzaWduIHB1YmxpYyBrZXk6IDdGMzUwNEJGMjM4QUVERTgKUldUbzdZb2p2d1ExZnpnSzM0VGs1ZHMwV2JuSGZET2U0WWkxV0ZtbW8rM0hVL3lwcTUwUTg0TGQK"
        );
        assert_eq!(u["requireSignedVersion"], true);
        assert_eq!(u["windows"]["installMode"], "passive");
        for k in [
            "dangerousInsecureTransportProtocol",
            "dangerousAcceptInvalidCerts",
            "dangerousAcceptInvalidHostnames",
            "allowDowngrades",
        ] {
            assert!(u.get(k).is_none(), "{k} must not be set");
        }
        assert_eq!(v["bundle"]["createUpdaterArtifacts"], true);
    }
}
