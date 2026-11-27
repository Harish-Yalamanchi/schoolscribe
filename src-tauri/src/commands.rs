//! Tauri commands. The UI contract is `src/api.ts`.

use std::path::PathBuf;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex};

use sa_audio::DeviceInfo;
use sa_store::{ExportFormat, Meeting, SegmentRow, Store};
use sa_stt::models::{self, ModelStatus};
use serde::Serialize;
use tauri::{AppHandle, Emitter, Manager, State};

use crate::session::Session;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Phase {
    Idle,
    Starting,
    Active,
    Stopping,
}

pub struct AppState {
    pub store: Arc<Store>,
    pub app_data: PathBuf,
    pub recordings_dir: PathBuf,
    pub phase: Mutex<Phase>,
    pub session: Mutex<Option<Session>>,
    pub downloading: AtomicBool,
    pub summarizing: AtomicBool,
    pub cancel_summary: Arc<AtomicBool>,
    pub summary_model_downloading: AtomicBool,
    pub cancel_summary_download: AtomicBool,
    pub settings: Mutex<crate::settings::Settings>,
}

impl AppState {
    pub fn is_recording(&self) -> bool {
        *self.phase.lock().unwrap() != Phase::Idle
    }
}

#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct RecordingState {
    pub state: &'static str,
    pub meeting: Option<Meeting>,
    pub elapsed_ms: u64,
    pub mic_name: Option<String>,
}

fn current_state(state: &AppState) -> RecordingState {
    let phase = *state.phase.lock().unwrap();
    let session = state.session.lock().unwrap();
    let (meeting, elapsed_ms, mic_name, paused) = match session.as_ref() {
        Some(s) => (Some(s.meeting.clone()), s.elapsed().as_millis() as u64, Some(s.mic_name()), s.is_paused()),
        None => (None, 0, None, false),
    };
    let state = match phase {
        Phase::Idle => "idle",
        Phase::Starting => "starting",
        Phase::Stopping => "stopping",
        Phase::Active if paused => "paused",
        Phase::Active => "recording",
    };
    RecordingState { state, meeting, elapsed_ms, mic_name }
}

pub fn emit_state(app: &AppHandle) {
    let state = app.state::<AppState>();
    let _ = app.emit("recording-state", current_state(&state));
    crate::update_window_title(app, state.is_recording());
}

fn err(e: anyhow::Error) -> String {
    log::error!("{e:#}");
    format!("{e:#}")
}

async fn blocking<T: Send + 'static>(f: impl FnOnce() -> anyhow::Result<T> + Send + 'static) -> Result<T, String> {
    tauri::async_runtime::spawn_blocking(f).await.map_err(|e| e.to_string())?.map_err(err)
}

#[tauri::command]
pub async fn list_microphones() -> Result<Vec<DeviceInfo>, String> {
    blocking(sa_audio::list_microphones).await
}

#[tauri::command]
pub fn model_status(state: State<'_, AppState>) -> ModelStatus {
    models::status(&state.app_data)
}

#[tauri::command]
pub async fn download_models(app: AppHandle, state: State<'_, AppState>) -> Result<(), String> {
    if state.downloading.swap(true, Ordering::SeqCst) {
        return Err("The speech model is already downloading.".into());
    }
    let progress_app = app.clone();
    let result = models::download(&state.app_data, move |p| {
        let _ = progress_app.emit("model-download-progress", p);
    })
    .await;
    state.downloading.store(false, Ordering::SeqCst);
    result.map_err(err)
}

#[tauri::command]
pub async fn start_recording(
    app: AppHandle,
    state: State<'_, AppState>,
    title: String,
    mic_name: Option<String>,
    capture_system: bool,
    template: Option<String>,
) -> Result<Meeting, String> {
    {
        let mut phase = state.phase.lock().unwrap();
        if *phase != Phase::Idle {
            return Err("A recording is already running.".into());
        }
        *phase = Phase::Starting;
    }
    emit_state(&app);

    let paths = models::paths(&state.app_data);
    let store = state.store.clone();
    let recordings_dir = state.recordings_dir.clone();
    let keep_awake = state.settings.lock().unwrap().keep_awake;
    let worker_app = app.clone();
    let result = blocking(move || {
        let paths = paths.ok_or_else(|| anyhow::anyhow!("The speech model isn't downloaded yet."))?;
        let transcriber = sa_stt::LiveTranscriber::new(&paths)?;
        Session::start(worker_app, store, transcriber, &recordings_dir, &title, mic_name, capture_system, keep_awake)
    })
    .await;

    let out = match result {
        Ok(mut session) => {
            let t = sa_summary::templates::by_id(template.as_deref()).id;
            if let Err(e) = state.store.set_template(&session.meeting.id, t) {
                log::warn!("could not save the template: {e:#}");
            }
            session.meeting.template = Some(t.to_string());
            let meeting = session.meeting.clone();
            log::info!("recording started: {} (mic: {})", meeting.title, session.mic_name());
            *state.session.lock().unwrap() = Some(session);
            *state.phase.lock().unwrap() = Phase::Active;
            Ok(meeting)
        }
        Err(e) => {
            *state.phase.lock().unwrap() = Phase::Idle;
            Err(e)
        }
    };
    emit_state(&app);
    out
}

#[tauri::command]
pub fn pause_recording(app: AppHandle, state: State<'_, AppState>) -> Result<(), String> {
    state.session.lock().unwrap().as_mut().ok_or("Nothing is recording.")?.pause();
    emit_state(&app);
    Ok(())
}

#[tauri::command]
pub fn resume_recording(app: AppHandle, state: State<'_, AppState>) -> Result<(), String> {
    state.session.lock().unwrap().as_mut().ok_or("Nothing is recording.")?.resume();
    emit_state(&app);
    Ok(())
}

/// Shared by the command and the "close while recording" path.
pub async fn stop_current(app: &AppHandle) -> Result<Meeting, String> {
    let state = app.state::<AppState>();
    let session = {
        let mut phase = state.phase.lock().unwrap();
        if *phase != Phase::Active {
            return Err("Nothing is recording.".into());
        }
        *phase = Phase::Stopping;
        state.session.lock().unwrap().take()
    };
    let Some(session) = session else {
        *state.phase.lock().unwrap() = Phase::Idle;
        return Err("Nothing is recording.".into());
    };
    emit_state(app);
    let store = state.store.clone();
    let stop_app = app.clone();
    let result = blocking(move || session.stop(&stop_app, &store)).await;
    *state.phase.lock().unwrap() = Phase::Idle;
    emit_state(app);
    if let Ok(m) = &result {
        log::info!("recording stopped: {} ({} ms)", m.title, m.duration_ms.unwrap_or(0));
    }
    result
}

#[tauri::command]
pub async fn stop_recording(app: AppHandle) -> Result<Meeting, String> {
    stop_current(&app).await
}

#[tauri::command]
pub fn recording_state(state: State<'_, AppState>) -> RecordingState {
    current_state(&state)
}

#[tauri::command(async)]
pub fn list_meetings(state: State<'_, AppState>) -> Result<Vec<Meeting>, String> {
    state.store.list_meetings().map_err(err)
}

#[derive(Serialize)]
pub struct MeetingWithSegments {
    meeting: Meeting,
    segments: Vec<SegmentRow>,
    summary: Option<String>,
}

#[tauri::command(async)]
pub fn get_meeting(state: State<'_, AppState>, id: String) -> Result<MeetingWithSegments, String> {
    let meeting = state.store.get_meeting(&id).map_err(err)?.ok_or("That meeting no longer exists.")?;
    let segments = state.store.segments(&id).map_err(err)?;
    let summary = state.store.summary(&id).map_err(err)?;
    Ok(MeetingWithSegments { meeting, segments, summary })
}

#[tauri::command(async)]
pub fn rename_meeting(state: State<'_, AppState>, id: String, title: String) -> Result<(), String> {
    state.store.rename_meeting(&id, &title).map_err(err)
}

#[tauri::command(async)]
pub fn delete_meeting(state: State<'_, AppState>, id: String) -> Result<(), String> {
    if let Some(s) = state.session.lock().unwrap().as_ref() {
        if s.meeting.id == id {
            return Err("Stop the recording before deleting this meeting.".into());
        }
    }
    if let Some(audio) = state.store.delete_meeting(&id).map_err(err)? {
        let path = PathBuf::from(audio);
        // Only delete files inside our recordings folder.
        if path.starts_with(&state.recordings_dir) {
            if let Err(e) = std::fs::remove_file(&path) {
                if e.kind() != std::io::ErrorKind::NotFound {
                    log::warn!("could not delete {}: {e}", path.display());
                }
            }
        }
    }
    Ok(())
}

fn render(state: &AppState, id: &str, format: ExportFormat) -> Result<String, String> {
    let meeting = state.store.get_meeting(id).map_err(err)?.ok_or("That meeting no longer exists.")?;
    let segments = state.store.segments(id).map_err(err)?;
    let transcript = sa_store::export(&meeting, &segments, format);
    Ok(match state.store.summary(id).map_err(err)? {
        Some(s) if format == ExportFormat::Markdown => {
            format!("# Summary — {}\n\n{s}\n\n---\n\n{transcript}", meeting.title)
        }
        Some(s) => format!("SUMMARY — {}\n\n{s}\n\n----------------------------------------\n\n{transcript}", meeting.title),
        None => transcript,
    })
}

// ---------------------------------------------------------------------------------------------
// Summaries (run only when not recording; low priority; model loaded only for the summary)
// ---------------------------------------------------------------------------------------------

#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
pub struct SummaryStatus {
    installed: bool,
    model_path: String,
    running: bool,
    downloading: bool,
    download_bytes: u64,
}

#[tauri::command]
pub fn summary_status(state: State<'_, AppState>) -> SummaryStatus {
    let p = sa_summary::model_path(&state.app_data);
    SummaryStatus {
        installed: p.is_file(),
        model_path: p.to_string_lossy().into_owned(),
        running: state.summarizing.load(Ordering::SeqCst),
        downloading: state.summary_model_downloading.load(Ordering::SeqCst),
        download_bytes: sa_summary::download::TOTAL_BYTES,
    }
}

#[tauri::command]
pub async fn summarize_meeting(app: AppHandle, state: State<'_, AppState>, id: String) -> Result<String, String> {
    if state.is_recording() {
        return Err("Summaries run after the recording has stopped, so your laptop stays responsive during the meeting.".into());
    }
    if state.summarizing.swap(true, Ordering::SeqCst) {
        return Err("A summary is already being written.".into());
    }
    state.cancel_summary.store(false, Ordering::SeqCst);
    let result = summarize_inner(&app, &state, &id).await;
    state.summarizing.store(false, Ordering::SeqCst);
    result
}

async fn summarize_inner(app: &AppHandle, state: &AppState, id: &str) -> Result<String, String> {
    {
        let meeting = state.store.get_meeting(id).map_err(err)?.ok_or("That meeting no longer exists.")?;
        let segments = state.store.segments(id).map_err(err)?;
        let transcript: String = segments
            .iter()
            .map(|s| {
                let who = s.speaker.as_deref().map(|n| format!("{n}: ")).unwrap_or_default();
                format!("[{:02}:{:02}] {who}{}\n", s.start_ms / 60_000, (s.start_ms / 1000) % 60, s.text)
            })
            .collect();
        if let Some(free) = crate::guard::free_ram_bytes() {
            if free < crate::guard::MIN_FREE_RAM_FOR_SUMMARY {
                return Err(format!(
                    "Not enough free memory for a summary right now ({:.1} GB free, about 3 GB needed). Close some apps or tabs and try again.",
                    free as f64 / 1e9
                ));
            }
        }
        let model_path = sa_summary::model_path(&state.app_data);
        let progress_app = app.clone();
        let cancel = std::sync::Arc::clone(&state.cancel_summary);
        let markdown = blocking(move || {
            let _low = crate::guard::BackgroundPriority::new();
            let cores = std::thread::available_parallelism().map(|n| n.get()).unwrap_or(2);
            let threads = (cores / 2).clamp(1, 4) as i32;
            let _ = progress_app.emit("summary-progress", sa_summary::Progress { stage: "loading".into(), done: 0, total: 1 });
            let summarizer = sa_summary::Summarizer::load(&model_path, threads)?;
            let out = summarizer.summarize(&meeting.title, &transcript, meeting.template.as_deref(), &cancel, &mut |p| {
                let _ = progress_app.emit("summary-progress", p);
            });
            drop(summarizer); // free the ~3 GB model straight away
            out
        })
        .await?;
        state.store.save_summary(id, &markdown, sa_summary::MODEL_FILE).map_err(err)?;
        Ok(markdown)
    }
}

#[tauri::command]
pub fn cancel_summary(state: State<'_, AppState>) {
    state.cancel_summary.store(true, Ordering::SeqCst);
}

#[tauri::command(async)]
pub fn export_meeting(state: State<'_, AppState>, id: String, format: String, path: String) -> Result<(), String> {
    let format = match format.as_str() {
        "md" => ExportFormat::Markdown,
        "txt" => ExportFormat::Txt,
        other => return Err(format!("Unknown export format: {other}")),
    };
    // Only ever write transcript files: the path comes from the webview (Save dialog).
    let ext = std::path::Path::new(&path)
        .extension()
        .and_then(|e| e.to_str())
        .map(|e| e.to_ascii_lowercase());
    if !matches!(ext.as_deref(), Some("txt") | Some("md")) {
        return Err("Exports can only be saved as .txt or .md files.".into());
    }
    let text = render(&state, &id, format)?;
    std::fs::write(&path, text).map_err(|e| format!("Could not save the file: {e}"))
}

#[tauri::command(async)]
pub fn meeting_text(state: State<'_, AppState>, id: String) -> Result<String, String> {
    render(&state, &id, ExportFormat::Txt)
}

#[tauri::command]
pub fn open_recordings_folder(app: AppHandle, state: State<'_, AppState>) -> Result<(), String> {
    use tauri_plugin_opener::OpenerExt;
    std::fs::create_dir_all(&state.recordings_dir).map_err(|e| e.to_string())?;
    app.opener()
        .open_path(state.recordings_dir.to_string_lossy(), None::<&str>)
        .map_err(|e| e.to_string())
}


#[tauri::command]
pub async fn download_summary_model(app: AppHandle, state: State<'_, AppState>) -> Result<(), String> {
    if state.summary_model_downloading.swap(true, Ordering::SeqCst) {
        return Err("The summary model is already downloading.".into());
    }
    state.cancel_summary_download.store(false, Ordering::SeqCst);
    let progress_app = app.clone();
    let result = sa_summary::download::download_model(&state.app_data, &state.cancel_summary_download, move |p| {
        let _ = progress_app.emit("summary-model-progress", p);
    })
    .await;
    state.summary_model_downloading.store(false, Ordering::SeqCst);
    result.map_err(err)
}

#[tauri::command]
pub fn cancel_summary_model_download(state: State<'_, AppState>) {
    state.cancel_summary_download.store(true, Ordering::SeqCst);
}

// ---------------------------------------------------------------------------------------------
// Speakers: identify voices after the meeting (low priority, never while recording), rename
// ---------------------------------------------------------------------------------------------

#[tauri::command]
pub async fn identify_speakers(app: AppHandle, state: State<'_, AppState>, id: String) -> Result<Vec<SegmentRow>, String> {
    if state.is_recording() {
        return Err("Speakers are identified after the recording has stopped.".into());
    }
    if state.summarizing.swap(true, Ordering::SeqCst) {
        return Err("Please wait for the summary to finish first.".into());
    }
    let result = identify_inner(&app, &state, &id).await;
    state.summarizing.store(false, Ordering::SeqCst);
    result
}

async fn identify_inner(app: &AppHandle, state: &AppState, id: &str) -> Result<Vec<SegmentRow>, String> {
    let meeting = state.store.get_meeting(id).map_err(err)?.ok_or("That meeting no longer exists.")?;
    let segments = state.store.segments(id).map_err(err)?;
    let progress_app = app.clone();
    models::download_speaker_model(&state.app_data, move |p| {
        let _ = progress_app.emit("model-download-progress", p);
    })
    .await
    .map_err(err)?;

    // In a call, "You" lines are already known; only the other voices need telling apart.
    let lines: Vec<sa_stt::speakers::Line> = segments
        .iter()
        .filter(|s| s.speaker.as_deref() != Some("You"))
        .map(|s| sa_stt::speakers::Line { id: s.id, start_ms: s.start_ms, end_ms: s.end_ms })
        .collect();
    if lines.is_empty() {
        return Err("There are no other voices in this meeting to tell apart.".into());
    }
    let model = sa_stt::speakers::speaker_model_path(&state.app_data);
    let wav = PathBuf::from(&meeting.audio_path);
    let found = blocking(move || {
        let _low = crate::guard::BackgroundPriority::new();
        sa_stt::speakers::identify(&model, &wav, &lines, 2)
    })
    .await?;
    let labels: Vec<(i64, String)> = found.into_iter().map(|(line, n)| (line, format!("Speaker {n}"))).collect();
    state.store.set_speakers(id, &labels).map_err(err)?;
    state.store.segments(id).map_err(err)
}

#[tauri::command(async)]
pub fn rename_speaker(state: State<'_, AppState>, id: String, old: String, new: String) -> Result<(), String> {
    state.store.rename_speaker(&id, &old, &new).map_err(err)
}

// ---------------------------------------------------------------------------------------------
// Settings
// ---------------------------------------------------------------------------------------------

#[tauri::command]
pub fn get_settings(state: State<'_, AppState>) -> crate::settings::Settings {
    state.settings.lock().unwrap().clone()
}

#[tauri::command(async)]
pub fn save_settings(state: State<'_, AppState>, settings: crate::settings::Settings) -> Result<crate::settings::Settings, String> {
    let s = settings.validated();
    crate::settings::save(&state.app_data, &s).map_err(err)?;
    *state.settings.lock().unwrap() = s.clone();
    let (audio, meetings) = crate::settings::apply_retention(&state.store, &state.recordings_dir, &s);
    if audio + meetings > 0 {
        log::info!("settings saved; retention removed {audio} recording(s), {meetings} meeting(s)");
    }
    Ok(s)
}

// ---------------------------------------------------------------------------------------------
// AI models overview (Settings): what each model does, size, licence, installed?, download/remove
// ---------------------------------------------------------------------------------------------

#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
pub struct ModelInfo {
    id: &'static str,
    name: &'static str,
    purpose: &'static str,
    licence: &'static str,
    source: &'static str,
    size_bytes: u64,
    installed: bool,
    location: String,
}

fn dir_size(p: &std::path::Path) -> u64 {
    std::fs::read_dir(p)
        .map(|it| it.flatten().filter_map(|e| e.metadata().ok()).filter(|m| m.is_file()).map(|m| m.len()).sum())
        .unwrap_or(0)
}

#[tauri::command(async)]
pub fn models_overview(state: State<'_, AppState>) -> Vec<ModelInfo> {
    let app = &state.app_data;
    let speech = models::status(app);
    let speech_dir = models::models_dir(app).join("parakeet-tdt-0.6b-v3-int8");
    let summary = sa_summary::model_path(app);
    let speaker = sa_stt::speakers::speaker_model_path(app);
    vec![
        ModelInfo {
            id: "speech",
            name: "Speech to text — NVIDIA Parakeet TDT 0.6B v3 (int8)",
            purpose: "Turns speech into text live while you record. English and 24 other European languages (including French); detects the language by itself.",
            licence: "CC-BY-4.0 (NVIDIA), with Silero VAD (MIT) to find when someone is speaking",
            source: "sherpa-onnx releases on GitHub",
            size_bytes: if speech.installed { dir_size(&speech_dir) + 643_854 } else { speech.download_bytes },
            installed: speech.installed,
            location: speech.models_dir,
        },
        ModelInfo {
            id: "summary",
            name: "Minutes — Google Gemma 4 E2B instruct (Q4_K_M)",
            purpose: "Writes the minutes (overview, decisions, action items) after a meeting. Loaded only while writing, then freed.",
            licence: "Apache 2.0 (Google)",
            source: "SummaryAI's GitHub release (two parts)",
            size_bytes: sa_summary::download::TOTAL_BYTES,
            installed: summary.is_file(),
            location: summary.to_string_lossy().into_owned(),
        },
        ModelInfo {
            id: "speaker",
            name: "Speaker recognition — WeSpeaker ResNet34",
            purpose: "Tells voices apart after a meeting so lines can be labelled Speaker 1, 2… Downloaded automatically the first time you use it.",
            licence: "CC-BY-4.0 (WeNet)",
            source: "sherpa-onnx releases on GitHub",
            size_bytes: sa_stt::speakers::SPEAKER_MODEL_BYTES,
            installed: speaker.is_file(),
            location: speaker.to_string_lossy().into_owned(),
        },
    ]
}

#[tauri::command(async)]
pub fn remove_model(state: State<'_, AppState>, id: String) -> Result<(), String> {
    if state.is_recording() || state.summarizing.load(Ordering::SeqCst) {
        return Err("Wait until the recording or summary has finished.".into());
    }
    let app = &state.app_data;
    let result = match id.as_str() {
        "speech" => {
            let dir = models::models_dir(app);
            std::fs::remove_dir_all(dir.join("parakeet-tdt-0.6b-v3-int8"))
                .and_then(|_| std::fs::remove_file(dir.join("silero_vad.onnx")))
        }
        "summary" => std::fs::remove_file(sa_summary::model_path(app)),
        "speaker" => std::fs::remove_file(sa_stt::speakers::speaker_model_path(app)),
        _ => return Err("Unknown model.".into()),
    };
    match result {
        Ok(()) => Ok(()),
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => Ok(()),
        Err(e) => Err(format!("Could not remove the model: {e}")),
    }
}

#[tauri::command]
pub async fn download_speaker_model(app: AppHandle, state: State<'_, AppState>) -> Result<(), String> {
    let progress_app = app.clone();
    models::download_speaker_model(&state.app_data, move |p| {
        let _ = progress_app.emit("model-download-progress", p);
    })
    .await
    .map_err(err)
}

#[tauri::command]
pub fn list_templates() -> Vec<sa_summary::templates::Template> {
    sa_summary::templates::TEMPLATES.to_vec()
}

#[tauri::command(async)]
pub fn set_meeting_template(state: State<'_, AppState>, id: String, template: String) -> Result<(), String> {
    let t = sa_summary::templates::by_id(Some(&template)).id;
    state.store.set_template(&id, t).map_err(err)
}