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
    /// Speakers are being told apart; a summary waits for this so it gets the names.
    pub identifying: AtomicBool,
    pub cancel_summary: Arc<AtomicBool>,
    pub summary_model_downloading: AtomicBool,
    pub cancel_summary_download: AtomicBool,
    pub settings: Mutex<crate::settings::Settings>,
    /// One-use participant-notice confirmation: (token, when issued).
    pub consent: Mutex<Option<(String, std::time::Instant)>>,
    /// Latest microphone-activity status (other apps), for the UI.
    pub mic: Mutex<sa_detect::MicStatus>,
}

/// How long a "I've told everyone" confirmation is valid for.
pub const CONSENT_VALID: std::time::Duration = std::time::Duration::from_secs(120);

/// Checks and consumes the confirmation. Any attempt uses it up, valid or not.
pub fn take_consent(
    slot: &mut Option<(String, std::time::Instant)>,
    token: &str,
    now: std::time::Instant,
) -> Result<(), &'static str> {
    match slot.take() {
        Some((t, at)) if t == token && !token.is_empty() && now.saturating_duration_since(at) <= CONSENT_VALID => Ok(()),
        Some((t, _)) if t == token && !token.is_empty() => {
            Err("The confirmation is more than 2 minutes old. Please confirm again that you've told everyone.")
        }
        _ => Err("Please confirm on the notice screen that you've told everyone before recording."),
    }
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
    consent_token: String,
) -> Result<Meeting, String> {
    {
        // Reserve the recorder and use up the confirmation together, under the phase lock.
        let mut phase = state.phase.lock().unwrap();
        if *phase != Phase::Idle {
            return Err("A recording is already running.".into());
        }
        take_consent(&mut state.consent.lock().unwrap(), &consent_token, std::time::Instant::now())?;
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
            // No titles in the log: they can contain pupils' names and logs outlive the 21 days.
            log::info!("recording started (mic: {})", session.mic_name());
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
        log::info!("recording stopped ({} ms)", m.duration_ms.unwrap_or(0));
        spawn_identify(app.clone(), m.id.clone());
    }
    result
}

/// Tells the voices apart straight after a recording, in the background at low priority.
fn spawn_identify(app: AppHandle, id: String) {
    tauri::async_runtime::spawn(async move {
        let state = app.state::<AppState>();
        if state.summarizing.load(Ordering::SeqCst) || state.identifying.swap(true, Ordering::SeqCst) {
            return;
        }
        let started = std::time::Instant::now();
        let result = identify_inner(&app, &state, &id).await;
        state.identifying.store(false, Ordering::SeqCst);
        match result {
            Ok(_) => {
                log::info!("speakers identified in {:.0} s", started.elapsed().as_secs_f32());
                let _ = app.emit("speakers-updated", &id);
            }
            Err(e) => log::warn!("identifying speakers after the recording failed: {e}"),
        }
    });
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
    notes: Option<String>,
}

#[tauri::command(async)]
pub fn get_meeting(state: State<'_, AppState>, id: String) -> Result<MeetingWithSegments, String> {
    let meeting = state.store.get_meeting(&id).map_err(err)?.ok_or("That meeting no longer exists.")?;
    let segments = state.store.segments(&id).map_err(err)?;
    let summary = state.store.summary(&id).map_err(err)?;
    let notes = state.store.notes(&id).map_err(err)?;
    Ok(MeetingWithSegments { meeting, segments, summary, notes })
}

/// Longest notes accepted (about 30 pages of typing).
const NOTES_MAX_CHARS: usize = 100_000;

/// Saves the teacher's notes for a meeting (also while it is being recorded). Empty = no notes.
#[tauri::command(async)]
pub fn save_notes(state: State<'_, AppState>, id: String, text: String) -> Result<(), String> {
    if text.chars().count() > NOTES_MAX_CHARS {
        return Err("These notes are too long to save.".into());
    }
    state.store.save_notes(&id, &text).map_err(err)
}

#[tauri::command(async)]
pub fn rename_meeting(state: State<'_, AppState>, id: String, title: String) -> Result<(), String> {
    state.store.rename_meeting(&id, &title).map_err(err)
}

#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
pub struct DeleteOutcome {
    /// The audio file couldn't be deleted yet (e.g. open in another program); it stays queued.
    file_pending: bool,
}

fn refuse_if_recording(state: &AppState, id: &str) -> Result<(), String> {
    if let Some(s) = state.session.lock().unwrap().as_ref() {
        if s.meeting.id == id {
            return Err("Stop the recording before deleting this meeting.".into());
        }
    }
    // Also covers a recording that is still starting (row exists, session not stored yet).
    if state.store.get_meeting(id).map_err(err)?.is_some_and(|m| m.status == "recording") {
        return Err("Stop the recording before deleting this meeting.".into());
    }
    Ok(())
}

/// Deletes the meeting and its audio file (queued first, so a crash can't forget the file).
#[tauri::command(async)]
pub fn delete_meeting(state: State<'_, AppState>, id: String) -> Result<DeleteOutcome, String> {
    refuse_if_recording(&state, &id)?;
    let path = state.store.delete_meeting(&id).map_err(err)?.unwrap_or_default();
    crate::retention::purge(&state.store, &state.recordings_dir).map_err(err)?;
    state.store.checkpoint();
    Ok(DeleteOutcome { file_pending: crate::retention::still_pending(&state.store, &path).map_err(err)? })
}

/// Deletes only the audio of a meeting; the transcript and minutes stay.
#[tauri::command(async)]
pub fn delete_audio(state: State<'_, AppState>, id: String) -> Result<DeleteOutcome, String> {
    refuse_if_recording(&state, &id)?;
    let path = state.store.delete_audio(&id).map_err(err)?.unwrap_or_default();
    crate::retention::purge(&state.store, &state.recordings_dir).map_err(err)?;
    state.store.checkpoint();
    Ok(DeleteOutcome { file_pending: crate::retention::still_pending(&state.store, &path).map_err(err)? })
}

/// Recordings that are due for deletion but couldn't be deleted yet (shown in Settings).
#[tauri::command(async)]
pub fn deletion_problems(state: State<'_, AppState>) -> Result<Vec<sa_store::PendingDeletion>, String> {
    if let Err(e) = crate::retention::purge(&state.store, &state.recordings_dir) {
        log::warn!("retry of queued deletions failed: {e:#}");
    }
    Ok(state.store.pending_deletions().map_err(err)?.into_iter().filter(|p| p.attempts > 0).collect())
}

/// The teacher ticked "I have told everyone": returns a one-use token for `start_recording`
/// (valid for 2 minutes).
#[tauri::command]
pub fn confirm_participants_told(state: State<'_, AppState>) -> String {
    let token = uuid::Uuid::new_v4().to_string();
    *state.consent.lock().unwrap() = Some((token.clone(), std::time::Instant::now()));
    token
}

fn render(state: &AppState, id: &str, format: ExportFormat) -> Result<String, String> {
    let meeting = state.store.get_meeting(id).map_err(err)?.ok_or("That meeting no longer exists.")?;
    let segments = state.store.segments(id).map_err(err)?;
    let transcript = sa_store::export(&meeting, &segments, format);
    let Some(summary) = state.store.summary(id).map_err(err)? else { return Ok(transcript) };
    // Minutes the teacher has edited are theirs; untouched ones say they are a draft.
    let edited = state.store.summary_model(id).map_err(err)?.as_deref() == Some("edited");
    let draft = if edited { String::new() } else { format!("{}\n\n", sa_summary::DRAFT_NOTICE) };
    Ok(if format == ExportFormat::Markdown {
        format!("# Summary — {}\n\n{draft}{summary}\n\n---\n\n{transcript}", meeting.title)
    } else {
        format!("SUMMARY — {}\n\n{draft}{summary}\n\n----------------------------------------\n\n{transcript}", meeting.title)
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
    // Speakers are still being told apart (just after a recording): wait, so the minutes get them.
    if state.identifying.load(Ordering::SeqCst) {
        let _ = app.emit("summary-progress", sa_summary::Progress::new("speakers", 0, 1));
        let waited = std::time::Instant::now();
        while state.identifying.load(Ordering::SeqCst) && waited.elapsed() < std::time::Duration::from_secs(600) {
            if state.cancel_summary.load(Ordering::SeqCst) {
                state.summarizing.store(false, Ordering::SeqCst);
                return Err(sa_summary::CANCELLED.into());
            }
            tokio::time::sleep(std::time::Duration::from_millis(300)).await;
        }
    }
    let result = summarize_inner(&app, &state, &id).await;
    state.summarizing.store(false, Ordering::SeqCst);
    result
}

/// What the summary model reads for a meeting: the saved lines and the teacher's notes.
fn summary_material(state: &AppState, id: &str) -> Result<(Vec<SegmentRow>, Option<String>), String> {
    let segments = state.store.segments(id).map_err(err)?;
    let notes = state.store.notes(id).map_err(err)?.filter(|n| !n.trim().is_empty());
    Ok((segments, notes))
}

fn model_lines(segments: &[SegmentRow]) -> Vec<sa_summary::prepare::Line<'_>> {
    segments
        .iter()
        .map(|s| sa_summary::prepare::Line { start_ms: Some(s.start_ms), speaker: s.speaker.as_deref(), text: &s.text })
        .collect()
}

/// Measured with Gemma 4 E4B (the file of E2B, "summary_speed.json", is no longer read: E4B is about half as fast).
const SPEED_FILE: &str = "summary_speed_e4b.json";

/// The summary speed measured on this computer (or a cautious default before the first summary).
fn saved_speed(app_data: &std::path::Path) -> sa_summary::estimate::Speed {
    std::fs::read(app_data.join(SPEED_FILE)).ok().and_then(|b| serde_json::from_slice(&b).ok()).unwrap_or_default()
}

fn save_speed(app_data: &std::path::Path, measured: sa_summary::estimate::Speed) {
    let blended = saved_speed(app_data).blend(measured);
    if let Err(e) = serde_json::to_vec(&blended).map_err(anyhow::Error::from).and_then(|b| Ok(std::fs::write(app_data.join(SPEED_FILE), b)?)) {
        log::warn!("could not save the summary speed: {e:#}");
    }
}

#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
pub struct SummaryPlan {
    #[serde(flatten)]
    plan: sa_summary::estimate::Plan,
    /// Rounded up, at least 1.
    minutes: u64,
}

/// How long the summary of this meeting will take (shown before and while it runs).
#[tauri::command(async)]
pub fn summary_plan(state: State<'_, AppState>, id: String) -> Result<SummaryPlan, String> {
    use sa_summary::sections;
    let (segments, notes) = summary_material(&state, &id)?;
    let source = sections::source_lines(&model_lines(&segments));
    // Notes are read by the model only when there is no transcript.
    let chars = if source.is_empty() { notes.map_or(0, |n| n.len()) } else { sections::text_of(&source).len() };
    let plan = sa_summary::estimate::plan(chars, saved_speed(&state.app_data));
    Ok(SummaryPlan { minutes: plan.seconds.div_ceil(60).max(1), plan })
}

async fn summarize_inner(app: &AppHandle, state: &AppState, id: &str) -> Result<String, String> {
    let meeting = state.store.get_meeting(id).map_err(err)?.ok_or("That meeting no longer exists.")?;
    let (segments, notes) = summary_material(state, id)?;
    if let Some(free) = crate::guard::free_ram_bytes() {
        if free < crate::guard::MIN_FREE_RAM_FOR_SUMMARY {
            return Err(format!(
                "Not enough free memory for this summary right now ({:.1} GB free, about {:.1} GB needed). Close some apps or browser tabs and try again.",
                free as f64 / 1e9,
                crate::guard::MIN_FREE_RAM_FOR_SUMMARY as f64 / 1e9,
            ));
        }
    }
    let model_path = sa_summary::model_path(&state.app_data);
    let progress_app = app.clone();
    let cancel = std::sync::Arc::clone(&state.cancel_summary);
    let hint = saved_speed(&state.app_data);
    let (markdown, speed) = blocking(move || {
        let _low = crate::guard::BackgroundPriority::new();
        let cores = std::thread::available_parallelism().map(|n| n.get()).unwrap_or(2);
        let threads = (cores / 2).clamp(1, 4) as i32;
        let _ = progress_app.emit("summary-progress", sa_summary::Progress::new("loading", 0, 1));
        let summarizer = sa_summary::Summarizer::load_unless_cancelled(&model_path, threads, Arc::clone(&cancel))?.with_speed_hint(hint);
        let out = summarizer.summarize(&meeting.title, &model_lines(&segments), notes.as_deref(), meeting.template.as_deref(), &cancel, &mut |p| {
            let _ = progress_app.emit("summary-progress", p);
        });
        let speed = summarizer.measured_speed();
        drop(summarizer); // free the ~5 GB model straight away
        Ok((out?, speed))
    })
    .await?;
    if let Some(s) = speed {
        save_speed(&state.app_data, s);
    }
    state.store.save_summary(id, &markdown, sa_summary::MODEL_FILE).map_err(err)?;
    Ok(markdown)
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

/// "Written by Gemma 4 E4B" / "Edited by you" for a meeting's summary (None if there is no summary).
#[tauri::command(async)]
pub fn summary_written_by(state: State<'_, AppState>, id: String) -> Result<Option<String>, String> {
    Ok(state.store.summary_model(&id).map_err(err)?.map(|m| sa_summary::written_by(&m)))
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
    if state.summarizing.load(Ordering::SeqCst) {
        return Err("Please wait for the summary to finish first.".into());
    }
    if state.identifying.swap(true, Ordering::SeqCst) {
        return Err("The speakers are already being identified; this takes about a minute.".into());
    }
    let result = identify_inner(&app, &state, &id).await;
    state.identifying.store(false, Ordering::SeqCst);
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

    if meeting.audio_path.is_empty() {
        return Err("The audio of this meeting was deleted, so the voices can't be told apart.".into());
    }
    // Every line is split by voice, "You" lines too: in a room the microphone hears everyone.
    // The labels from the recording say which lines were the microphone during a call ("You") and
    // which came from the call itself ("Others"); `names` uses them to find the person recording.
    let you: std::collections::HashSet<i64> = segments.iter().filter(|s| s.speaker.as_deref() == Some("You")).map(|s| s.id).collect();
    let call: std::collections::HashSet<i64> = segments.iter().filter(|s| s.speaker.as_deref() == Some("Others")).map(|s| s.id).collect();
    let lines: Vec<sa_stt::speakers::Line> =
        segments.iter().map(|s| sa_stt::speakers::Line { id: s.id, start_ms: s.start_ms, end_ms: s.end_ms }).collect();
    if lines.is_empty() {
        return Err("This meeting has no transcript lines to tell apart.".into());
    }
    let model = sa_stt::speakers::speaker_model_path(&state.app_data);
    let wav = PathBuf::from(&meeting.audio_path);
    let found = blocking(move || {
        let _low = crate::guard::BackgroundPriority::new();
        sa_stt::speakers::identify(&model, &wav, &lines, 2)
    })
    .await?;
    let labels = sa_stt::speakers::names(&found, &you, &call);
    state.store.set_speakers(id, &labels).map_err(err)?;
    state.store.segments(id).map_err(err)
}

/// A ≤ 6 s WAV of one speaker's voice for the ▶ button (in memory, raw bytes to the UI).
#[tauri::command(async)]
pub fn speaker_clip(state: State<'_, AppState>, id: String, speaker: String) -> Result<tauri::ipc::Response, String> {
    let meeting = state.store.get_meeting(&id).map_err(err)?.ok_or("That meeting no longer exists.")?;
    if meeting.audio_path.is_empty() {
        return Err("The audio of this meeting was deleted, so there is nothing to play.".into());
    }
    // Only ever read the app's own recording file.
    crate::retention::check_shape(&state.recordings_dir, std::path::Path::new(&meeting.audio_path))?;
    for p in [state.recordings_dir.as_path(), std::path::Path::new(&meeting.audio_path)] {
        if std::fs::symlink_metadata(p).is_ok_and(|m| crate::retention::is_link_like(&m)) {
            return Err("The recording is a link; SchoolScribe won't follow it.".into());
        }
    }
    let lines: Vec<sa_stt::speakers::Line> = state
        .store
        .segments(&id)
        .map_err(err)?
        .iter()
        .filter(|s| s.speaker.as_deref() == Some(speaker.as_str()))
        .map(|s| sa_stt::speakers::Line { id: s.id, start_ms: s.start_ms, end_ms: s.end_ms })
        .collect();
    let bytes = sa_stt::speakers::speaker_clip(std::path::Path::new(&meeting.audio_path), &lines).map_err(err)?;
    Ok(tauri::ipc::Response::new(bytes))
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
    /// Needed before the app can be used (downloaded on first start).
    required: bool,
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
            required: true,
        },
        ModelInfo {
            id: "summary",
            name: "Writing — Google Gemma 4 E4B instruct (Q4_K_M)",
            purpose: "Writes the minutes, email drafts and Ask answers, and does Shorten / More formal / Fix clarity / Translate. Loaded only while writing, then freed; needs about 3.5 GB of free memory.",
            licence: "Apache 2.0 (Google)",
            source: "SchoolScribe's GitHub release (unsloth's file, unchanged, checked when downloaded)",
            size_bytes: sa_summary::download::TOTAL_BYTES,
            installed: summary.is_file(),
            location: summary.to_string_lossy().into_owned(),
            required: true,
        },
        ModelInfo {
            id: "speaker",
            name: "Speaker recognition — NVIDIA TitaNet-L",
            purpose: "Tells voices apart after each meeting so lines can be labelled Speaker 1, 2… Downloaded automatically the first time it is needed.",
            licence: "CC-BY-4.0 (NVIDIA)",
            source: "sherpa-onnx releases on GitHub",
            size_bytes: sa_stt::speakers::SPEAKER_MODEL_BYTES,
            installed: speaker.is_file(),
            location: speaker.to_string_lossy().into_owned(),
            required: false,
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
#[cfg(test)]
mod tests {
    use super::*;
    use std::time::{Duration, Instant};

    #[test]
    fn consent_is_single_use_and_expires() {
        let now = Instant::now();
        let mut slot = Some(("abc".to_string(), now));
        assert!(take_consent(&mut slot, "abc", now + Duration::from_secs(5)).is_ok());
        assert!(take_consent(&mut slot, "abc", now + Duration::from_secs(6)).is_err(), "reuse");
        let mut slot = Some(("abc".to_string(), now));
        assert!(take_consent(&mut slot, "zzz", now).is_err(), "wrong token");
        assert!(slot.is_none(), "a wrong guess uses it up too");
        let mut slot = Some(("abc".to_string(), now));
        assert!(take_consent(&mut slot, "abc", now + CONSENT_VALID + Duration::from_secs(1)).is_err(), "expired");
        let mut slot: Option<(String, Instant)> = None;
        assert!(take_consent(&mut slot, "", now).is_err(), "never confirmed");
        let mut slot = Some((String::new(), now));
        assert!(take_consent(&mut slot, "", now).is_err(), "empty token");
    }
}

// ---------------------------------------------------------------------------------------------
// Microphone activity (other apps) and email drafting
// ---------------------------------------------------------------------------------------------

#[tauri::command]
pub fn mic_activity(state: State<'_, AppState>) -> sa_detect::MicStatus {
    state.mic.lock().unwrap().clone()
}

/// The minutes split into points the teacher can tick for an email.
#[tauri::command(async)]
pub fn summary_points(state: State<'_, AppState>, id: String) -> Result<Vec<sa_summary::email::Point>, String> {
    let md = state.store.summary(&id).map_err(err)?.ok_or("Write the summary first; emails are drafted from its points.")?;
    Ok(sa_summary::email::points(&md))
}

/// Loads the summary model for one short job, under the same rules as summaries: never while
/// recording, one model job at a time, enough free RAM, low priority, freed straight after.
async fn with_model<T: Send + 'static>(
    state: &AppState,
    job: impl FnOnce(&sa_summary::Summarizer, &AtomicBool) -> anyhow::Result<T> + Send + 'static,
) -> Result<T, String> {
    with_model_for(state, "Emails are drafted", job).await
}

/// `what` starts the "not while recording" message, e.g. "Emails are drafted".
async fn with_model_for<T: Send + 'static>(
    state: &AppState,
    what: &str,
    job: impl FnOnce(&sa_summary::Summarizer, &AtomicBool) -> anyhow::Result<T> + Send + 'static,
) -> Result<T, String> {
    if state.is_recording() {
        return Err(format!("{what} after the recording has stopped, so your laptop stays responsive during the meeting."));
    }
    if state.summarizing.swap(true, Ordering::SeqCst) {
        return Err("The summary model is busy; please wait for it to finish.".into());
    }
    state.cancel_summary.store(false, Ordering::SeqCst);
    let result = async {
        if let Some(free) = crate::guard::free_ram_bytes() {
            if free < crate::guard::MIN_FREE_RAM_FOR_SUMMARY {
                return Err(format!(
                    "Not enough free memory right now ({:.1} GB free, about {:.1} GB needed). Close some apps or browser tabs and try again.",
                    free as f64 / 1e9,
                    crate::guard::MIN_FREE_RAM_FOR_SUMMARY as f64 / 1e9,
                ));
            }
        }
        let model_path = sa_summary::model_path(&state.app_data);
        let cancel = Arc::clone(&state.cancel_summary);
        blocking(move || {
            let _low = crate::guard::BackgroundPriority::new();
            let cores = std::thread::available_parallelism().map(|n| n.get()).unwrap_or(2);
            let threads = (cores / 2).clamp(1, 4) as i32;
            let model = sa_summary::Summarizer::load_unless_cancelled(&model_path, threads, Arc::clone(&cancel))?;
            let out = job(&model, &cancel);
            drop(model);
            out
        })
        .await
    }
    .await;
    state.summarizing.store(false, Ordering::SeqCst);
    result
}

const EMAIL_MAX_TOKENS: usize = 350;
const EMAIL_TEMPERATURE: f32 = 0.2;

/// Drafts an email from the ticked points only. The model never sees the transcript.
#[tauri::command]
pub async fn draft_email(
    state: State<'_, AppState>,
    id: String,
    point_ids: Vec<usize>,
    audience: sa_summary::email::Audience,
    child_name: Option<String>,
) -> Result<String, String> {
    use sa_summary::email;
    let md = state.store.summary(&id).map_err(err)?.ok_or("Write the summary first.")?;
    let all = email::points(&md);
    let chosen: Vec<String> = all.iter().filter(|p| point_ids.contains(&p.id)).map(|p| p.text.clone()).collect();
    if chosen.is_empty() {
        return Err("Tick at least one point for the email.".into());
    }
    if audience == email::Audience::Parent && child_name.as_deref().map(str::trim).unwrap_or("").is_empty() {
        return Err("Type the child's first name for a parent/carer email.".into());
    }
    let child = child_name.map(|c| c.trim().chars().take(60).collect::<String>());
    let prompt = email::draft_prompt(&chosen.iter().map(String::as_str).collect::<Vec<_>>(), audience, child.as_deref());
    let bullets = with_model(&state, move |m, cancel| m.write(&prompt, EMAIL_MAX_TOKENS, EMAIL_TEMPERATURE, cancel)).await?;
    let bullets = email::clean_body(&bullets);
    if bullets.is_empty() {
        return Err("The model didn't write anything useful. Try again or tick different points.".into());
    }
    let body = email::discussed_body(audience, child.as_deref(), &bullets);
    Ok(email::assemble(email::greeting(audience), &body, email::SIGN_OFF))
}

/// Shorten / More formal / Fix clarity. Only the body of the current draft is sent to the model;
/// the teacher's greeting and sign-off are kept as they are.
#[tauri::command]
pub async fn rewrite_email(state: State<'_, AppState>, draft: String, tool: sa_summary::email::Tool) -> Result<String, String> {
    use sa_summary::email;
    let (greeting, body, sign_off) = email::split(&draft);
    if body.trim().is_empty() {
        return Err("There is no email text to rewrite.".into());
    }
    let prompt = email::tool_prompt(tool, &body);
    let out = with_model(&state, move |m, cancel| m.write(&prompt, EMAIL_MAX_TOKENS, EMAIL_TEMPERATURE, cancel)).await?;
    let out = email::clean_body(&out);
    if out.is_empty() {
        return Err("The model didn't return a rewrite. Your draft is unchanged.".into());
    }
    Ok(email::assemble(&greeting, &out, &sign_off))
}

// ---------------------------------------------------------------------------------------------
// Editing the minutes: save, AI tools (model sees only the minutes), fix a misheard name
// ---------------------------------------------------------------------------------------------

const SUMMARY_MAX_CHARS: usize = 60_000;
/// Longest rewrite of the minutes (a two-hour meeting has about 2,500 tokens of topics).
const REWRITE_MAX_TOKENS: usize = 5000;

/// Saves the teacher's edited minutes.
#[tauri::command(async)]
pub fn save_summary_text(state: State<'_, AppState>, id: String, markdown: String) -> Result<(), String> {
    let md = markdown.trim();
    if md.is_empty() {
        return Err("The summary can't be empty. Use Rewrite summary to start again.".into());
    }
    if md.chars().count() > SUMMARY_MAX_CHARS {
        return Err("The summary is too long to save.".into());
    }
    state.store.get_meeting(&id).map_err(err)?.ok_or("That meeting no longer exists.")?;
    state.store.save_summary(&id, md, "edited").map_err(err)
}

/// Shorten / More formal / Fix clarity on the (unsaved) minutes text. Returns the new text; the
/// teacher saves it. Refused if the model dropped a section.
#[tauri::command]
pub async fn rewrite_summary(
    app: AppHandle,
    state: State<'_, AppState>,
    markdown: String,
    tool: sa_summary::email::Tool,
) -> Result<String, String> {
    use sa_summary::email;
    if markdown.trim().is_empty() {
        return Err("There is no summary text to rewrite.".into());
    }
    // Only the overview and key points are reworded, never decisions, action items or the teacher's notes.
    let (top, before, bottom) = sa_summary::sections::split_for_rewrite(&markdown);
    if before.is_empty() {
        return Err("Only decisions, action items and your own notes are left, and those aren't reworded.".into());
    }
    let prompt = email::summary_tool_prompt(tool, &before);
    let hint = saved_speed(&state.app_data);
    // The rewrite is about as long as the minutes (shorter for Shorten): ~4 characters a token.
    let expected = (before.len() / 4).max(50);
    let max_new = (expected * 3 / 2).clamp(900, REWRITE_MAX_TOKENS);
    let _ = app.emit("summary-progress", sa_summary::Progress::new("loading", 0, 1));
    let out = with_model(&state, move |m, cancel| {
        m.set_speed_hint(hint);
        m.write_with_progress(&prompt, max_new, expected, EMAIL_TEMPERATURE, cancel, &mut |p| {
            let _ = app.emit("summary-progress", p);
        })
    })
    .await?;
    email::check_summary_rewrite(&before, &out)
        .map(|new| [top, new, bottom].into_iter().filter(|s| !s.is_empty()).collect::<Vec<_>>().join("\n\n"))
        .ok_or_else(|| "The model didn't keep all the sections, so your summary is unchanged. Try again or edit it by hand.".into())
}

#[derive(Serialize)]
pub struct Language {
    id: &'static str,
    name: &'static str,
    native: &'static str,
}

/// The languages the minutes can be translated into.
#[tauri::command]
pub fn summary_languages() -> Vec<Language> {
    sa_summary::languages::LANGUAGES.iter().map(|&(id, name, native)| Language { id, name, native }).collect()
}

/// The (unsaved) minutes in another language. The teacher's own notes stay as typed. Returns the new
/// text; the teacher saves it. Refused if the model changed the layout or lost a point.
#[tauri::command]
pub async fn translate_summary(app: AppHandle, state: State<'_, AppState>, markdown: String, language: String) -> Result<String, String> {
    use sa_summary::languages;
    let (minutes, notes) = languages::split_notes(&markdown);
    if minutes.is_empty() {
        return Err("There is no summary text to translate.".into());
    }
    let prompt = languages::translate_prompt(&language, &minutes).ok_or("That language isn't offered.")?;
    let hint = saved_speed(&state.app_data);
    // Other scripts take more tokens than English: Greek, Vietnamese, Chinese and Arabic about twice as many.
    let latin = ["fr", "it", "es", "de"].contains(&language.as_str());
    let expected = (minutes.len() / if latin { 3 } else { 2 }).max(80);
    let max_new = (expected * 3 / 2).clamp(1200, 7000);
    let _ = app.emit("summary-progress", sa_summary::Progress::new("loading", 0, 1));
    let out = with_model_for(&state, "Translations are written", move |m, cancel| {
        m.set_speed_hint(hint);
        m.write_with_progress(&prompt, max_new, expected, EMAIL_TEMPERATURE, cancel, &mut |p| {
            let _ = app.emit("summary-progress", p);
        })
    })
    .await?;
    languages::finish_translation(&language, &minutes, &notes, &out)
        .ok_or_else(|| "The model didn't keep every section and point, so your summary is unchanged. Try again.".into())
}

#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
pub struct FixedName {
    summary: Option<String>,
    segments: Vec<SegmentRow>,
    summary_changed: bool,
    lines_changed: usize,
}

/// Replaces a misheard name ("Leam" → "Liam") in the minutes and, if asked, the transcript.
#[tauri::command(async)]
pub fn fix_name(state: State<'_, AppState>, id: String, wrong: String, right: String, in_transcript: bool) -> Result<FixedName, String> {
    if state.session.lock().unwrap().as_ref().is_some_and(|s| s.meeting.id == id) {
        return Err("Fix names after the recording has stopped.".into());
    }
    let (wrong, right) = (wrong.trim(), right.trim());
    if wrong.is_empty() || right.is_empty() {
        return Err("Type both the wrong spelling and the right one.".into());
    }
    if wrong.chars().count() > 80 || right.chars().count() > 80 {
        return Err("That's too long for a name.".into());
    }
    let (summary_changed, lines_changed) = state.store.replace_text(&id, wrong, right, in_transcript).map_err(err)?;
    Ok(FixedName {
        summary: state.store.summary(&id).map_err(err)?,
        segments: state.store.segments(&id).map_err(err)?,
        summary_changed,
        lines_changed,
    })
}

// ---------------------------------------------------------------------------------------------
// Ask: questions about one meeting or all kept meetings, answered by the local model with sources
// ---------------------------------------------------------------------------------------------

#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
pub struct AskSource {
    /// The number the answer cites, e.g. 2 for "[2]".
    n: usize,
    meeting_id: String,
    label: String,
    kind: sa_summary::ask::SourceKind,
    start_ms: Option<u64>,
    text: String,
}

#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
pub struct AskAnswer {
    answer: String,
    /// Only the sources the answer cites, in the order first cited.
    sources: Vec<AskSource>,
}

/// "Staff meeting (Tue 24 Nov)"
fn meeting_label(m: &Meeting) -> String {
    match chrono::DateTime::parse_from_rfc3339(&m.started_at) {
        Ok(d) => format!("{} ({})", m.title, d.format("%a %-d %b")),
        Err(_) => m.title.clone(),
    }
}

/// Builds the numbered sources for a question (all kept meetings when `meeting_id` is None).
/// A meeting that is still being recorded is left out.
fn ask_sources(store: &Store, meeting_id: Option<&str>, question: &str) -> anyhow::Result<Vec<sa_summary::ask::Passage>> {
    use sa_summary::ask;
    let meetings: Vec<Meeting> = match meeting_id {
        Some(id) => store.get_meeting(id)?.into_iter().collect(),
        None => store.list_meetings()?,
    };
    let mut all = Vec::new();
    for m in meetings.iter().filter(|m| m.status != "recording") {
        let segments = store.segments(&m.id)?;
        let notes = store.notes(&m.id)?;
        let summary = store.summary(&m.id)?;
        let label = meeting_label(m);
        let material = ask::Material {
            meeting_id: &m.id,
            label: &label,
            lines: segments.iter().map(|s| ask::Line { start_ms: s.start_ms, speaker: s.speaker.as_deref(), text: &s.text }).collect(),
            notes: notes.as_deref(),
            summary: summary.as_deref(),
        };
        all.extend(ask::passages(&material));
    }
    Ok(ask::select(all, question, ask::BUDGET_CHARS))
}

/// Answers a question from one meeting (or all kept meetings) with the local summary model only.
#[tauri::command]
pub async fn ask_meetings(state: State<'_, AppState>, question: String, meeting_id: Option<String>) -> Result<AskAnswer, String> {
    use sa_summary::ask;
    let question = question.trim().to_string();
    if question.is_empty() {
        return Err("Type a question first.".into());
    }
    if question.chars().count() > ask::MAX_QUESTION_CHARS {
        return Err("That question is too long; please shorten it.".into());
    }
    let store = state.store.clone();
    let (q, id) = (question.clone(), meeting_id.clone());
    let sources = blocking(move || ask_sources(&store, id.as_deref(), &q)).await?;
    if sources.is_empty() {
        return Err(match meeting_id {
            Some(_) => "This meeting has no transcript, notes or minutes to search yet.".into(),
            None => "Nothing in your meetings matches that question. Try other words.".into(),
        });
    }
    let prompt = ask::prompt(&question, &sources);
    let raw = with_model_for(&state, "Questions are answered", move |m, cancel| m.write(&prompt, ask::ANSWER_MAX_TOKENS, 0.2, cancel)).await?;
    let answer = ask::clean_answer(&raw, sources.len());
    if answer.is_empty() {
        return Err("The model didn't write an answer. Please try again.".into());
    }
    let cited = ask::cited(&answer, sources.len());
    let sources = cited
        .into_iter()
        .map(|n| {
            let p = &sources[n - 1];
            AskSource { n, meeting_id: p.meeting_id.clone(), label: p.label.clone(), kind: p.kind, start_ms: p.start_ms, text: p.text.clone() }
        })
        .collect();
    Ok(AskAnswer { answer, sources })
}

#[cfg(test)]
mod ask_tests {
    use super::*;

    #[test]
    fn sources_skip_a_meeting_still_recording_and_cover_notes() {
        let dir = tempfile::tempdir().unwrap();
        let store = Store::open(&dir.path().join("t.db")).unwrap();
        let done = store.create_meeting("Staff", "a.wav").unwrap();
        store.add_segment(&done.id, 0, 1000, "The museum excursion is on Friday.", Some("Others")).unwrap();
        store.save_notes(&done.id, "Ask Sam about buses").unwrap();
        store.finish_meeting(&done.id, 1000).unwrap();
        let live = store.create_meeting("Live", "b.wav").unwrap();
        store.add_segment(&live.id, 0, 1000, "Secret live text", None).unwrap();

        let all = ask_sources(&store, None, "excursion").unwrap();
        assert!(all.iter().all(|p| p.meeting_id == done.id), "the recording meeting is left out");
        assert!(all.iter().any(|p| p.kind == sa_summary::ask::SourceKind::Notes && p.text.contains("buses")));
        assert!(all.iter().any(|p| p.label.starts_with("Staff (")));
        let one = ask_sources(&store, Some(&done.id), "anything").unwrap();
        assert_eq!(one.len(), 2);
        assert!(ask_sources(&store, Some("missing"), "x").unwrap().is_empty());
    }
}
