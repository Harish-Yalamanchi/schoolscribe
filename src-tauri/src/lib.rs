//! SummaryAI — private, on-device meeting notes.

mod commands;
mod guard;
mod labels;
mod settings;
mod session;

use std::path::PathBuf;
use std::sync::atomic::AtomicBool;
use std::sync::{Arc, Mutex};

use commands::{AppState, Phase};
use tauri::{AppHandle, Manager};
use tauri_plugin_dialog::{DialogExt, MessageDialogButtons};

const APP_TITLE: &str = "SummaryAI";

pub(crate) fn update_window_title(app: &AppHandle, recording: bool) {
    if let Some(w) = app.get_webview_window("main") {
        let title = if recording { format!("● Recording — {APP_TITLE}") } else { APP_TITLE.to_string() };
        let _ = w.set_title(&title);
    }
}

fn recordings_dir() -> PathBuf {
    // Not Documents/Music/Desktop: Defender Controlled Folder Access blocks unknown apps there.
    let home = std::env::var_os("USERPROFILE").map(PathBuf::from).unwrap_or_else(std::env::temp_dir);
    home.join("summaryai-recordings")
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
                        .message(format!("The recording could not be stopped cleanly: {e}\n\nSummaryAI will stay open."))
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
        .setup(|app| {
            let app_data = app.path().app_data_dir()?;
            std::fs::create_dir_all(&app_data)?;
            let store = sa_store::Store::open(&app_data.join("summaryai.db"))?;
            let user_settings = settings::load(&app_data);
            settings::apply_retention(&store, &recordings_dir(), &user_settings);
            log::info!("SummaryAI {} starting; data in {}", env!("CARGO_PKG_VERSION"), app_data.display());
            app.manage(AppState {
                store: Arc::new(store),
                app_data,
                recordings_dir: recordings_dir(),
                phase: Mutex::new(Phase::Idle),
                session: Mutex::new(None),
                downloading: AtomicBool::new(false),
                summarizing: AtomicBool::new(false),
                cancel_summary: Arc::new(AtomicBool::new(false)),
                summary_model_downloading: AtomicBool::new(false),
                cancel_summary_download: AtomicBool::new(false),
                settings: Mutex::new(user_settings),
            });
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
                    .message("A meeting is still being recorded. Stop the recording and close SummaryAI?")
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
        ])
        .run(tauri::generate_context!())
        .expect("error while running SummaryAI");
}
