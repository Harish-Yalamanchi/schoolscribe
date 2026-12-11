//! SchoolScribe — private, on-device meeting notes.

mod commands;
mod guard;
mod labels;
mod leak;
#[cfg(test)]
mod privacy_check;
mod retention;
mod settings;
mod session;
mod setup;
mod updater;

use std::sync::atomic::AtomicBool;
use std::sync::{Arc, Mutex};

use commands::{AppState, Phase};
use tauri::{AppHandle, Emitter, Manager};
use tauri_plugin_dialog::{DialogExt, MessageDialogButtons};

const APP_TITLE: &str = "SchoolScribe";

pub(crate) fn update_window_title(app: &AppHandle, recording: bool) {
    if let Some(w) = app.get_webview_window("main") {
        let title = if recording { format!("● Recording — {APP_TITLE}") } else { APP_TITLE.to_string() };
        let _ = w.set_title(&title);
    }
}

/// Start-up and then hourly: delete meetings older than 21 days and retry queued file deletions.
/// Runs off the main thread; a failed round is logged and simply tried again next hour.
fn spawn_retention(app: AppHandle) {
    tauri::async_runtime::spawn(async move {
        loop {
            let state = app.state::<AppState>();
            let store = state.store.clone();
            let dir = state.recordings_dir.clone();
            let active = state.session.lock().unwrap().as_ref().map(|s| s.meeting.id.clone());
            let res = tauri::async_runtime::spawn_blocking(move || retention::run(&store, &dir, active.as_deref())).await;
            match res {
                Ok(Ok((removed, _))) if removed > 0 => {
                    let _ = app.emit("meetings-changed", ());
                }
                Ok(Ok(_)) => {}
                Ok(Err(e)) => log::error!("retention round failed (will retry): {e:#}"),
                Err(e) => log::error!("retention task failed (will retry): {e}"),
            }
            tokio::time::sleep(std::time::Duration::from_secs(3600)).await;
        }
    });
}

/// Watches which other apps use the microphone (every 3 s, ~10 ms per scan) and emits
/// "mic-activity" (status) and "mic-hint" (a question for the UI). It never starts or stops a
/// recording. Turned off in Settings → no scanning at all.
fn spawn_mic_watch(app: AppHandle) {
    let spawned = std::thread::Builder::new().name("schoolscribe-mic-watch".into()).spawn(move || {
        let mut source = sa_detect::platform_source();
        let mut tracker = sa_detect::Tracker::default();
        let mut last: Option<sa_detect::MicStatus> = None;
        loop {
            let state = app.state::<AppState>();
            let enabled = state.settings.lock().unwrap().mic_activity_hints;
            if enabled {
                let recording = state.is_recording();
                let scan = source.scan();
                if let sa_detect::Scan::Unknown(reason) = &scan {
                    log::debug!("mic activity scan incomplete: {reason}");
                }
                for hint in tracker.update(scan, recording) {
                    if let Some(w) = app.get_webview_window("main") {
                        let _ = w.request_user_attention(Some(tauri::UserAttentionType::Informational));
                    }
                    let _ = app.emit("mic-hint", hint);
                }
                let status = tracker.status();
                if last.as_ref() != Some(&status) {
                    if status.state == "unknown" {
                        log::warn!("can't tell which apps use the microphone: {}", status.reason.as_deref().unwrap_or("?"));
                    }
                    *state.mic.lock().unwrap() = status.clone();
                    let _ = app.emit("mic-activity", status.clone());
                    last = Some(status);
                }
            } else if last.is_some() {
                tracker = sa_detect::Tracker::default();
                let off = sa_detect::MicStatus { state: "off", apps: Vec::new(), reason: None };
                *state.mic.lock().unwrap() = off.clone();
                let _ = app.emit("mic-activity", off);
                last = None;
            }
            std::thread::sleep(std::time::Duration::from_secs(3));
        }
    });
    if let Err(e) = spawned {
        log::error!("could not start the microphone-activity watch: {e}");
    }
}

/// Closes the app only once the recording is safely stopped and saved. A recording that is still
/// starting is allowed to start (then stopped); one that is already stopping is waited for.
async fn stop_then_exit(app: AppHandle) {
    let deadline = std::time::Instant::now() + std::time::Duration::from_secs(120);
    loop {
        let phase = *app.state::<AppState>().phase.lock().unwrap();
        match phase {
            Phase::Idle => break,
            Phase::Active => {
                if let Err(e) = commands::stop_current(&app).await {
                    log::error!("stop on close failed: {e}");
                    // Don't vanish after a failed stop: tell the user and keep the window.
                    if let Some(w) = app.get_webview_window("main") {
                        let _ = w.show();
                    }
                    app.dialog()
                        .message(format!("The recording could not be stopped cleanly: {e}\n\nSchoolScribe will stay open."))
                        .title("Could not stop the recording")
                        .show(|_| {});
                    return;
                }
            }
            Phase::Starting | Phase::Stopping => {
                if std::time::Instant::now() > deadline {
                    log::error!("gave up waiting for the recording to start/stop before closing");
                    return;
                }
                tokio::time::sleep(std::time::Duration::from_millis(200)).await;
            }
        }
    }
    app.exit(0);
}

#[cfg_attr(mobile, tauri::mobile_entry_point)]
pub fn run() {
    tauri::Builder::default()
        .plugin(
            tauri_plugin_log::Builder::new()
                .level(log::LevelFilter::Info)
                .max_file_size(5_000_000)
                .build(),
        )
        .plugin(tauri_plugin_opener::init())
        .plugin(tauri_plugin_dialog::init())
        .plugin(tauri_plugin_updater::Builder::new().build())
        .manage(updater::UpdaterState::default())
        .setup(|app| {
            let app_data = app.path().app_data_dir()?;
            std::fs::create_dir_all(&app_data)?;
            let store = sa_store::Store::open(&app_data.join("summaryai.db"))?;
            let user_settings = settings::load(&app_data);
            log::info!("SchoolScribe {} starting; data in {}", env!("CARGO_PKG_VERSION"), app_data.display());
            // An earlier version's model, left behind if the app closed right after the new one arrived.
            sa_summary::download::remove_old_model(&app_data);
            app.manage(AppState {
                store: Arc::new(store),
                app_data,
                recordings_dir: retention::recordings_dir(),
                consent: Mutex::new(None),
                mic: Mutex::new(sa_detect::MicStatus { state: "unknown", apps: Vec::new(), reason: None }),
                phase: Mutex::new(Phase::Idle),
                session: Mutex::new(None),
                downloading: AtomicBool::new(false),
                summarizing: AtomicBool::new(false),
                identifying: AtomicBool::new(false),
                cancel_summary: Arc::new(AtomicBool::new(false)),
                summary_model_downloading: AtomicBool::new(false),
                cancel_summary_download: AtomicBool::new(false),
                settings: Mutex::new(user_settings),
            });
            spawn_retention(app.handle().clone());
            spawn_mic_watch(app.handle().clone());
            updater::spawn(app.handle().clone());
            Ok(())
        })
        .on_window_event(|window, event| {
            if let tauri::WindowEvent::CloseRequested { api, .. } = event {
                let app = window.app_handle().clone();
                if !app.state::<AppState>().is_recording() {
                    return;
                }
                // Never stop a recording silently: ask first.
                api.prevent_close();
                app.dialog()
                    .message("A meeting is still being recorded. Stop the recording and close SchoolScribe?")
                    .title("Recording in progress")
                    .buttons(MessageDialogButtons::OkCancelCustom(
                        "Stop and close".into(),
                        "Keep recording".into(),
                    ))
                    .show(move |stop| {
                        if stop {
                            tauri::async_runtime::spawn(stop_then_exit(app));
                        }
                    });
            }
        })
        .invoke_handler(tauri::generate_handler![
            commands::list_microphones,
            commands::model_status,
            commands::download_models,
            commands::start_recording,
            commands::pause_recording,
            commands::resume_recording,
            commands::stop_recording,
            commands::recording_state,
            commands::list_meetings,
            commands::get_meeting,
            commands::rename_meeting,
            commands::delete_meeting,
            commands::delete_audio,
            commands::deletion_problems,
            commands::confirm_participants_told,
            commands::mic_activity,
            commands::speaker_clip,
            commands::summary_points,
            commands::draft_email,
            commands::rewrite_email,
            commands::save_summary_text,
            commands::rewrite_summary,
            commands::translate_summary,
            commands::summary_languages,
            commands::fix_name,
            commands::export_meeting,
            commands::meeting_text,
            commands::open_recordings_folder,
            commands::summary_status,
            commands::summarize_meeting,
            commands::cancel_summary,
            commands::download_summary_model,
            commands::identify_speakers,
            commands::get_settings,
            commands::list_templates,
            commands::set_meeting_template,
            commands::models_overview,
            commands::remove_model,
            commands::download_speaker_model,
            commands::save_settings,
            commands::rename_speaker,
            commands::cancel_summary_model_download,
            commands::save_notes,
            commands::summary_written_by,
            commands::summary_plan,
            commands::ask_meetings,
            setup::setup_status,
            setup::run_setup,
            updater::update_status,
            updater::update_install,
        ])
        .run(tauri::generate_context!())
        .expect("error while running SchoolScribe");
}
