// SchoolScribe UI <-> Rust contract. The ONLY file that calls invoke/listen.
// Rust side: src-tauri/src/commands.rs (command names are snake_case; args camelCase).
import { invoke } from "@tauri-apps/api/core";
import { listen, type UnlistenFn } from "@tauri-apps/api/event";

export interface DeviceInfo {
  name: string;
  isSystemDefault: boolean;
  isVirtual: boolean;
  isRecommended: boolean;
}

export interface ModelStatus {
  installed: boolean;
  modelsDir: string;
  downloadBytes: number;
}

export interface DownloadProgress {
  stage: "speech" | "vad" | "extracting" | string;
  downloaded: number;
  total: number;
}

export interface Meeting {
  id: string;
  title: string;
  startedAt: string;
  endedAt: string | null;
  durationMs: number | null;
  audioPath: string;
  status: "recording" | "done" | "interrupted";
  template: string | null;
}

export interface SegmentRow {
  id: number;
  startMs: number;
  endMs: number;
  text: string;
  speaker: string | null;
}

export interface RecordingState {
  state: "idle" | "starting" | "recording" | "paused" | "stopping";
  meeting: Meeting | null;
  elapsedMs: number;
  micName: string | null;
}

export type TrackName = "mic" | "call";

export interface LiveSegment {
  meetingId: string;
  startMs: number;
  endMs: number;
  text: string;
  speaker: string | null;
  /** Which audio it came from: the microphone or the call. */
  track: TrackName;
}

/** Greyed "being said now" text; never saved. Empty text = that track's draft is over. */
export interface LiveDraft {
  meetingId: string;
  track: TrackName;
  speaker: string | null;
  startMs: number;
  text: string;
}

export type AskSourceKind = "transcript" | "notes" | "summary";

export interface AskSource {
  /** The number the answer cites, e.g. 2 for "[2]". */
  n: number;
  meetingId: string;
  label: string;
  kind: AskSourceKind;
  startMs: number | null;
  text: string;
}

export interface AskAnswer {
  answer: string;
  /** Only the sources the answer cites. */
  sources: AskSource[];
}

export interface Levels {
  mic: number; // 0..1
  system: number; // 0..1
}

export interface RecordingWarning {
  kind: "mic-silent" | "low-disk" | "transcriber-error" | "audio" | "transcription-behind";
  message: string;
}

export interface SummaryStatus {
  installed: boolean;
  modelPath: string;
  running: boolean;
  downloading: boolean;
  downloadBytes: number;
}

/** How long a meeting's summary should take on this computer, and in how many parts it is read. */
export interface SummaryPlan {
  parts: number;
  seconds: number;
  minutes: number;
}

export interface SummaryProgress {
  stage: "loading" | "reading" | "writing" | string;
  done: number;
  total: number;
  /** Which part of the meeting is being read (from 1), out of `parts`; 0 when it doesn't apply. */
  part: number;
  parts: number;
}

export interface Settings {
  /** The notice read aloud / pasted in the call chat before every recording. */
  consentText: string;
  autoSummary: boolean;
  textSize: number;
  keepAwake: boolean;
  /** Words always allowed by the parent-email name check (school terms). */
  nameCheckAllow: string[];
  /** Offer to record when another app starts using the microphone. */
  micActivityHints: boolean;
}

/** Meetings (rows + audio) are deleted automatically this many days after they were recorded. */
export const RETENTION_DAYS = 21;

export interface DeleteOutcome {
  /** The audio file couldn't be deleted yet (open in another program); it will be retried. */
  filePending: boolean;
}

export interface PendingDeletion {
  path: string;
  attempts: number;
  lastError: string | null;
}

export interface MicStatus {
  state: "in-use" | "idle" | "unknown" | "off";
  apps: string[];
  reason: string | null;
}

export type MicHint = { kind: "started"; apps: string[] } | { kind: "ended"; apps: string[] };

export interface SummaryPoint {
  id: number;
  section: string;
  text: string;
}

export type Audience = "parent" | "colleague" | "leadership";
export type EmailTool = "shorten" | "formal" | "clarity";

/** A language the minutes can be translated into. */
export interface SummaryLanguage {
  id: string;
  name: string;
  native: string;
}

export interface ModelInfo {
  id: "speech" | "summary" | "speaker" | string;
  name: string;
  purpose: string;
  licence: string;
  source: string;
  sizeBytes: number;
  installed: boolean;
  location: string;
  /** Needed before the app can be used (downloaded on first start). */
  required: boolean;
}

export interface Template {
  id: string;
  name: string;
  description: string;
}

export type SetupStepId = "speech" | "writing";

export interface SetupStep {
  id: SetupStepId;
  name: string;
  sizeBytes: number;
  /** Still to download (less than sizeBytes when a partial download resumes). */
  remainingBytes: number;
  installed: boolean;
}

/** First-start setup: are the required models (speech, writing) on this computer? */
export interface SetupStatus {
  ready: boolean;
  /** Both required steps in download order, installed ones included. */
  steps: SetupStep[];
  bytesNeeded: number;
  /** Free space the download needs (incl. unpacking and a 500 MB margin). */
  diskNeeded: number;
  /** Free space on the app-data drive, or null if unknown. */
  freeBytes: number | null;
  enoughSpace: boolean;
  /** How much to free up (0 when there is enough). */
  shortfallBytes: number;
  /** A setup download is running right now. */
  running: boolean;
}

export interface SetupProgress {
  step: SetupStepId;
  phase: "downloading" | "unpacking" | "checking" | "done";
  stepIndex: number;
  stepCount: number;
  stepDone: number;
  stepTotal: number;
  overallDone: number;
  overallTotal: number;
  /** Smoothed speed, or null until it can be measured. */
  bytesPerSec: number | null;
  secondsLeft: number | null;
}

/** A downloaded, signature-checked update waiting for "Restart now". */
export interface UpdateInfo {
  version: string;
  /** Short plain-text release notes (may be empty). */
  notes: string;
}

export interface UpdateStatus {
  currentVersion: string;
  ready: UpdateInfo | null;
}

export const api = {
  /** The running version and any verified update waiting to be installed. */
  updateStatus: () => invoke<UpdateStatus>("update_status"),
  /** Installs the waiting update and restarts. Refused while recording or writing a summary. */
  updateInstall: () => invoke<void>("update_install"),
  listTemplates: () => invoke<Template[]>("list_templates"),
  setMeetingTemplate: (id: string, template: string) => invoke<void>("set_meeting_template", { id, template }),
  modelsOverview: () => invoke<ModelInfo[]>("models_overview"),
  removeModel: (id: string) => invoke<void>("remove_model", { id }),
  downloadSpeakerModel: () => invoke<void>("download_speaker_model"),
  getSettings: () => invoke<Settings>("get_settings"),
  saveSettings: (settings: Settings) => invoke<Settings>("save_settings", { settings }),
  listMicrophones: () => invoke<DeviceInfo[]>("list_microphones"),
  modelStatus: () => invoke<ModelStatus>("model_status"),
  downloadModels: () => invoke<void>("download_models"),

  /** The teacher confirmed they told everyone; returns a one-use token (valid 2 minutes). */
  confirmParticipantsTold: () => invoke<string>("confirm_participants_told"),
  startRecording: (args: {
    title: string;
    micName: string | null;
    captureSystem: boolean;
    template: string | null;
    consentToken: string;
  }) => invoke<Meeting>("start_recording", args),
  pauseRecording: () => invoke<void>("pause_recording"),
  resumeRecording: () => invoke<void>("resume_recording"),
  stopRecording: () => invoke<Meeting>("stop_recording"),
  recordingState: () => invoke<RecordingState>("recording_state"),

  listMeetings: () => invoke<Meeting[]>("list_meetings"),
  getMeeting: (id: string) =>
    invoke<{ meeting: Meeting; segments: SegmentRow[]; summary: string | null; notes: string | null }>("get_meeting", { id }),
  /** Saves the teacher's notes (also while recording). Empty text removes them. */
  saveNotes: (id: string, text: string) => invoke<void>("save_notes", { id, text }),
  /** Asks the local summary model about one meeting, or all kept meetings when meetingId is null. */
  askMeetings: (question: string, meetingId: string | null) => invoke<AskAnswer>("ask_meetings", { question, meetingId }),
  summaryStatus: () => invoke<SummaryStatus>("summary_status"),
  /** Writes (or rewrites) the meeting's summary; resolves with the Markdown. Minutes for long meetings. */
  summarizeMeeting: (id: string) => invoke<string>("summarize_meeting", { id }),
  cancelSummary: () => invoke<void>("cancel_summary"),
  summaryPlan: (id: string) => invoke<SummaryPlan>("summary_plan", { id }),
  downloadSummaryModel: () => invoke<void>("download_summary_model"),
  /** "Written by Gemma 4 E4B" / "Edited by you", or null if the meeting has no summary. */
  summaryWrittenBy: (id: string) => invoke<string | null>("summary_written_by", { id }),
  cancelSummaryModelDownload: () => invoke<void>("cancel_summary_model_download"),
  identifySpeakers: (id: string) => invoke<SegmentRow[]>("identify_speakers", { id }),
  renameSpeaker: (id: string, old: string, next: string) => invoke<void>("rename_speaker", { id, old, new: next }),
  renameMeeting: (id: string, title: string) => invoke<void>("rename_meeting", { id, title }),
  deleteMeeting: (id: string) => invoke<DeleteOutcome>("delete_meeting", { id }),
  deleteAudio: (id: string) => invoke<DeleteOutcome>("delete_audio", { id }),
  deletionProblems: () => invoke<PendingDeletion[]>("deletion_problems"),
  micActivity: () => invoke<MicStatus>("mic_activity"),
  /** A short WAV of one speaker (raw bytes). */
  speakerClip: (id: string, speaker: string) => invoke<ArrayBuffer>("speaker_clip", { id, speaker }),
  summaryPoints: (id: string) => invoke<SummaryPoint[]>("summary_points", { id }),
  draftEmail: (id: string, pointIds: number[], audience: Audience, childName: string | null) =>
    invoke<string>("draft_email", { id, pointIds, audience, childName }),
  rewriteEmail: (draft: string, tool: EmailTool) => invoke<string>("rewrite_email", { draft, tool }),
  /** Saves the teacher's edited minutes. */
  saveSummaryText: (id: string, markdown: string) => invoke<void>("save_summary_text", { id, markdown }),
  /** Shorten / More formal / Fix clarity on unsaved minutes text; returns the new text. */
  rewriteSummary: (markdown: string, tool: EmailTool) => invoke<string>("rewrite_summary", { markdown, tool }),
  /** The minutes in another language (unsaved); the teacher's own notes stay as typed. */
  translateSummary: (markdown: string, language: string) => invoke<string>("translate_summary", { markdown, language }),
  summaryLanguages: () => invoke<SummaryLanguage[]>("summary_languages"),
  /** Replaces a misheard name in the minutes (and the transcript if asked). */
  fixName: (id: string, wrong: string, right: string, inTranscript: boolean) =>
    invoke<{ summary: string | null; segments: SegmentRow[]; summaryChanged: boolean; linesChanged: number }>("fix_name", {
      id,
      wrong,
      right,
      inTranscript,
    }),
  /** Writes the export to `path` (chosen with the dialog plugin's save()). */
  exportMeeting: (id: string, format: "txt" | "md", path: string) =>
    invoke<void>("export_meeting", { id, format, path }),
  /** Returns the transcript as text (for "Copy"). */
  meetingText: (id: string) => invoke<string>("meeting_text", { id }),
  openRecordingsFolder: () => invoke<void>("open_recordings_folder"),
  /** Which required models are missing, and whether there is room to download them. */
  setupStatus: () => invoke<SetupStatus>("setup_status"),
  /** Downloads the missing required models (speech, then writing); progress via events.onSetupProgress. */
  runSetup: () => invoke<void>("run_setup"),
};

export const events = {
  onSegment: (cb: (s: LiveSegment) => void): Promise<UnlistenFn> =>
    listen<LiveSegment>("segment", (e) => cb(e.payload)),
  onDraft: (cb: (d: LiveDraft) => void): Promise<UnlistenFn> =>
    listen<LiveDraft>("transcript-draft", (e) => cb(e.payload)),
  onLevels: (cb: (l: Levels) => void): Promise<UnlistenFn> => listen<Levels>("levels", (e) => cb(e.payload)),
  onRecordingState: (cb: (s: RecordingState) => void): Promise<UnlistenFn> =>
    listen<RecordingState>("recording-state", (e) => cb(e.payload)),
  onWarning: (cb: (w: RecordingWarning) => void): Promise<UnlistenFn> =>
    listen<RecordingWarning>("recording-warning", (e) => cb(e.payload)),
  onSummaryModelProgress: (cb: (p: DownloadProgress) => void): Promise<UnlistenFn> =>
    listen<DownloadProgress>("summary-model-progress", (e) => cb(e.payload)),
  onSummaryProgress: (cb: (p: SummaryProgress) => void): Promise<UnlistenFn> =>
    listen<SummaryProgress>("summary-progress", (e) => cb(e.payload)),
  onDownloadProgress: (cb: (p: DownloadProgress) => void): Promise<UnlistenFn> =>
    listen<DownloadProgress>("model-download-progress", (e) => cb(e.payload)),
  onMicActivity: (cb: (s: MicStatus) => void): Promise<UnlistenFn> => listen<MicStatus>("mic-activity", (e) => cb(e.payload)),
  onMicHint: (cb: (h: MicHint) => void): Promise<UnlistenFn> => listen<MicHint>("mic-hint", (e) => cb(e.payload)),
  /** Automatic deletion removed meetings. */
  onMeetingsChanged: (cb: () => void): Promise<UnlistenFn> => listen("meetings-changed", () => cb()),
  /** Speakers were told apart for a meeting (runs by itself after each recording). */
  onSpeakersUpdated: (cb: (meetingId: string) => void): Promise<UnlistenFn> =>
    listen<string>("speakers-updated", (e) => cb(e.payload)),
  /** A newer version was downloaded and verified in the background. */
  onUpdateReady: (cb: (u: UpdateInfo) => void): Promise<UnlistenFn> => listen<UpdateInfo>("update-ready", (e) => cb(e.payload)),
  onSetupProgress: (cb: (p: SetupProgress) => void): Promise<UnlistenFn> =>
    listen<SetupProgress>("setup-progress", (e) => cb(e.payload)),
};
