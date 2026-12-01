//! SchoolScribe speech-to-text.
//!
//! CONTRACT (used by the app crate; keep these signatures):
//! - `models::*` knows where models live under the app data dir, whether they're installed, and
//!   downloads + verifies + extracts them.
//! - `LiveTranscriber` takes 16 kHz mono f32 audio in any chunk size on one or two tracks (the
//!   microphone and the call audio), cuts each track into speech segments with its own Silero VAD
//!   (max ~15 s each), transcribes each with one shared Parakeet TDT v3 recogniser and returns
//!   finished, cleaned segments (see `clean`) with their position in the recording.
//! - `draft(track)` transcribes the speech still in progress on a track ("being said now"); drafts
//!   are for display only.

pub mod clean;
pub mod models;
pub mod speakers;

use std::collections::VecDeque;

use anyhow::{Context, anyhow};
use serde::Serialize;
use sherpa_onnx::{
    OfflineRecognizer, OfflineRecognizerConfig, OfflineTransducerModelConfig,
    SileroVadModelConfig, VadModelConfig, VoiceActivityDetector,
};

pub use models::ModelPaths;

const SAMPLE_RATE: u64 = 16_000;
/// Audio kept per track for live drafts.
const RECENT_SAMPLES: usize = 20 * SAMPLE_RATE as usize;
/// A draft shows at most the last 8 s of the speech in progress (keeps each draft cheap).
const DRAFT_MAX_SAMPLES: u64 = 8 * SAMPLE_RATE;
/// Shorter speech in progress isn't worth a draft.
const DRAFT_MIN_SAMPLES: u64 = SAMPLE_RATE * 6 / 10;
/// The VAD reports speech a little after it starts; look back this far for the draft's start.
const DETECT_LOOKBACK: u64 = SAMPLE_RATE * 4 / 10;

/// Which audio a segment came from.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub enum Track {
    /// The microphone (you, plus the room).
    Mic,
    /// What the PC plays (the far side of a Teams/Zoom call).
    Call,
}

#[derive(Debug, Clone, PartialEq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Segment {
    /// Milliseconds from the start of the audio fed to this transcriber.
    pub start_ms: u64,
    pub end_ms: u64,
    pub text: String,
    pub track: Track,
    /// Loudness (linear RMS) of the segment's audio.
    pub rms: f32,
}

/// Converts a sample index (at 16 kHz) to milliseconds, plus a pause offset.
fn samples_to_ms(samples: u64, offset_ms: u64) -> u64 {
    offset_ms + samples * 1000 / SAMPLE_RATE
}

fn rms(samples: &[f32]) -> f32 {
    if samples.is_empty() {
        return 0.0;
    }
    (samples.iter().map(|s| s * s).sum::<f32>() / samples.len() as f32).sqrt()
}

/// Where a draft starts, given where the speech in progress started and how much audio is kept.
/// None if there isn't enough speech yet.
fn draft_window(open_from: u64, pushed: u64, recent_start: u64) -> Option<u64> {
    let start = open_from.max(pushed.saturating_sub(DRAFT_MAX_SAMPLES)).max(recent_start);
    (pushed.saturating_sub(start) >= DRAFT_MIN_SAMPLES).then_some(start)
}

/// One track: its own VAD plus the recent audio for drafts.
struct TrackState {
    vad: VoiceActivityDetector,
    /// The last ~20 s of audio pushed; `recent[0]` is sample number `recent_start`.
    recent: VecDeque<f32>,
    recent_start: u64,
    /// Samples pushed so far (the VAD counts the same way).
    pushed: u64,
    /// Where the speech in progress started (sample number), if any.
    open_from: Option<u64>,
    /// End of the last finished segment (sample number).
    last_end: u64,
}

impl TrackState {
    fn remember(&mut self, samples: &[f32]) {
        self.recent.extend(samples.iter().copied());
        self.pushed += samples.len() as u64;
        let extra = self.recent.len().saturating_sub(RECENT_SAMPLES);
        if extra > 0 {
            self.recent.drain(..extra);
            self.recent_start += extra as u64;
        }
    }
}

/// Live VAD + recogniser.
///
/// `Send` note: `VoiceActivityDetector` and `OfflineRecognizer` are marked `Send + Sync` by the
/// sherpa-onnx crate itself (`unsafe impl` in its vad.rs / offline_asr.rs). The underlying C++
/// objects carry no thread-local state, they are only unsafe to use from two threads at once,
/// and `LiveTranscriber` needs `&mut self` for every operation, so moving it between threads is
/// sound. No extra wrapper is needed; `live_transcriber_is_send` below asserts this at compile time.
pub struct LiveTranscriber {
    /// [mic, call]. Both start together so their sample counts share one timeline.
    tracks: [TrackState; 2],
    /// One recogniser for both tracks (loading the model twice would double the memory).
    recognizer: OfflineRecognizer,
    /// Time added for paused stretches (see `advance_time`).
    offset_ms: u64,
}

fn idx(track: Track) -> usize {
    match track {
        Track::Mic => 0,
        Track::Call => 1,
    }
}

impl LiveTranscriber {
    /// Loads VAD + recogniser. Slow (seconds); call off the UI thread.
    pub fn new(paths: &ModelPaths) -> anyhow::Result<Self> {
        let path_str = |p: &std::path::Path| -> anyhow::Result<String> {
            p.to_str()
                .map(str::to_owned)
                .ok_or_else(|| anyhow!("model path is not valid UTF-8: {}", p.display()))
        };

        let vad_config = VadModelConfig {
            silero_vad: SileroVadModelConfig {
                model: Some(path_str(&paths.vad)?),
                threshold: 0.5,
                min_silence_duration: 0.5,
                min_speech_duration: 0.25,
                window_size: 512,
                max_speech_duration: 15.0,
            },
            sample_rate: SAMPLE_RATE as i32,
            num_threads: 1,
            provider: Some("cpu".into()),
            debug: false,
            ..Default::default()
        };
        let make_track = || -> anyhow::Result<TrackState> {
            let vad = VoiceActivityDetector::create(&vad_config, 60.0)
                .ok_or_else(|| anyhow!("could not load the voice-activity model ({})", paths.vad.display()))?;
            Ok(TrackState { vad, recent: VecDeque::new(), recent_start: 0, pushed: 0, open_from: None, last_end: 0 })
        };
        let tracks = [make_track()?, make_track()?];

        let cores = std::thread::available_parallelism().map(|n| n.get()).unwrap_or(2);
        // Light on the laptop: at most 2 threads for live transcription (a call runs at the same time).
        let threads = (cores / 2).clamp(1, 2) as i32;

        let mut config = OfflineRecognizerConfig::default();
        config.model_config.transducer = OfflineTransducerModelConfig {
            encoder: Some(path_str(&paths.encoder)?),
            decoder: Some(path_str(&paths.decoder)?),
            joiner: Some(path_str(&paths.joiner)?),
        };
        config.model_config.tokens = Some(path_str(&paths.tokens)?);
        config.model_config.model_type = Some("nemo_transducer".into());
        config.model_config.num_threads = threads;
        config.model_config.provider = Some("cpu".into());
        config.decoding_method = Some("greedy_search".into());
        let recognizer = OfflineRecognizer::create(&config)
            .context("could not load the speech model; the files may be damaged, try downloading it again")?;

        Ok(Self { tracks, recognizer, offset_ms: 0 })
    }

    /// Feed microphone audio; returns segments that finished in this call.
    pub fn push(&mut self, samples: &[f32]) -> anyhow::Result<Vec<Segment>> {
        self.push_track(Track::Mic, samples)
    }

    /// Feed audio of one track. When both tracks are used, feed both for every chunk (silence
    /// included) so they stay on the same timeline.
    pub fn push_track(&mut self, track: Track, samples: &[f32]) -> anyhow::Result<Vec<Segment>> {
        let t = &mut self.tracks[idx(track)];
        if !samples.is_empty() {
            t.vad.accept_waveform(samples);
            t.remember(samples);
        }
        let out = self.drain(track)?;
        let t = &mut self.tracks[idx(track)];
        if t.vad.detected() {
            if t.open_from.is_none() {
                t.open_from = Some(t.pushed.saturating_sub(DETECT_LOOKBACK).max(t.last_end));
            }
        } else {
            t.open_from = None;
        }
        Ok(out)
    }

    /// Flush any speech still buffered on every track (call when recording stops).
    pub fn finish(&mut self) -> anyhow::Result<Vec<Segment>> {
        let mut out = Vec::new();
        for track in [Track::Mic, Track::Call] {
            let t = &mut self.tracks[idx(track)];
            t.vad.flush();
            t.open_from = None;
            out.extend(self.drain(track)?);
        }
        out.sort_by_key(|s| s.start_ms);
        Ok(out)
    }

    /// Skip `ms` of audio time without transcribing (used while paused so timestamps stay in step).
    pub fn advance_time(&mut self, ms: u64) {
        self.offset_ms = self.offset_ms.saturating_add(ms);
    }

    /// Is someone mid-sentence on this track (speech not finished yet)?
    pub fn speech_open(&self, track: Track) -> bool {
        self.tracks[idx(track)].open_from.is_some()
    }

    /// Transcribes the speech still in progress on `track` (at most its last 8 s). For display
    /// only: the finished segment replaces it. None if nobody is mid-sentence.
    pub fn draft(&mut self, track: Track) -> anyhow::Result<Option<Segment>> {
        let t = &self.tracks[idx(track)];
        let Some(open) = t.open_from else { return Ok(None) };
        let end = t.pushed;
        let Some(start) = draft_window(open, end, t.recent_start) else { return Ok(None) };
        let from = (start - t.recent_start) as usize;
        let audio: Vec<f32> = t.recent.range(from..).copied().collect();
        let loud = rms(&audio);
        let Some(text) = self.decode(&audio).and_then(|raw| clean::clean_segment(&raw, Some(loud))) else {
            return Ok(None);
        };
        Ok(Some(Segment {
            start_ms: samples_to_ms(start, self.offset_ms),
            end_ms: samples_to_ms(end, self.offset_ms),
            text,
            track,
            rms: loud,
        }))
    }

    fn decode(&self, samples: &[f32]) -> Option<String> {
        if samples.is_empty() {
            return None;
        }
        let stream = self.recognizer.create_stream();
        stream.accept_waveform(SAMPLE_RATE as i32, samples);
        self.recognizer.decode(&stream);
        let text = stream.get_result().map(|r| r.text.trim().to_string()).unwrap_or_default();
        (!text.is_empty()).then_some(text)
    }

    fn drain(&mut self, track: Track) -> anyhow::Result<Vec<Segment>> {
        let mut out = Vec::new();
        loop {
            let t = &self.tracks[idx(track)];
            if t.vad.is_empty() {
                break;
            }
            let Some(seg) = t.vad.front() else {
                t.vad.pop();
                continue;
            };
            let samples = seg.samples();
            let start = seg.start().max(0) as u64;
            let len = samples.len() as u64;
            let loud = rms(samples);
            let text = self.decode(samples).and_then(|raw| clean::clean_segment(&raw, Some(loud)));
            drop(seg);
            let t = &mut self.tracks[idx(track)];
            t.vad.pop();
            t.last_end = t.last_end.max(start + len);
            if t.open_from.is_some_and(|o| o < start + len) {
                t.open_from = None; // the speech in progress just finished
            }
            if let Some(text) = text {
                out.push(Segment {
                    start_ms: samples_to_ms(start, self.offset_ms),
                    end_ms: samples_to_ms(start + len, self.offset_ms),
                    text,
                    track,
                    rms: loud,
                });
            }
        }
        Ok(out)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn live_transcriber_is_send() {
        fn assert_send<T: Send>() {}
        assert_send::<LiveTranscriber>();
    }

    #[test]
    fn timestamp_arithmetic() {
        assert_eq!(samples_to_ms(0, 0), 0);
        assert_eq!(samples_to_ms(16_000, 0), 1000);
        assert_eq!(samples_to_ms(8_000, 0), 500);
        assert_eq!(samples_to_ms(16_000 * 3600, 0), 3_600_000);
        // pause offset shifts everything
        assert_eq!(samples_to_ms(16_000, 2500), 3500);
        assert_eq!(samples_to_ms(1, 0), 0);
    }

    #[test]
    fn draft_window_limits() {
        let s = SAMPLE_RATE;
        // Too little speech yet.
        assert_eq!(draft_window(10 * s, 10 * s + s / 2, 0), None);
        // Normal: from where the speech started.
        assert_eq!(draft_window(10 * s, 12 * s, 0), Some(10 * s));
        // Long speech: only the last 8 s.
        assert_eq!(draft_window(0, 14 * s, 0), Some(6 * s));
        // Never before the audio we still have.
        assert_eq!(draft_window(0, 7 * s, 3 * s), Some(3 * s));
    }

    /// Needs the real models: set SA_MODELS_APPDATA to the app data dir (the folder containing
    /// `models`). Optionally SA_TEST_WAV to a 16 kHz mono wav; otherwise silence is used and the
    /// test only checks that the pipeline runs and produces no text. Also prints live drafts.
    #[test]
    #[ignore]
    fn integration_transcribe() {
        let dir = std::env::var("SA_MODELS_APPDATA").expect("set SA_MODELS_APPDATA");
        let paths = models::paths(std::path::Path::new(&dir)).expect("models not installed");
        let mut t = LiveTranscriber::new(&paths).unwrap();
        let samples: Vec<f32> = match std::env::var("SA_TEST_WAV") {
            Ok(p) => {
                let w = sherpa_onnx::Wave::read(&p).expect("read wav");
                assert_eq!(w.sample_rate(), 16000);
                w.samples().to_vec()
            }
            Err(_) => vec![0.0; 16_000 * 3],
        };
        let mut segs = Vec::new();
        for (i, chunk) in samples.chunks(1600).enumerate() {
            segs.extend(t.push(chunk).unwrap());
            if i % 15 == 14 {
                if let Some(d) = t.draft(Track::Mic).unwrap() {
                    println!("draft @{}ms: {}", d.end_ms, d.text);
                }
            }
        }
        segs.extend(t.finish().unwrap());
        println!("{segs:#?}");
        if std::env::var("SA_TEST_WAV").is_ok() {
            assert!(!segs.is_empty());
            assert!(segs.windows(2).all(|w| w[0].end_ms <= w[1].start_ms + 1));
        } else {
            assert!(segs.is_empty());
        }
    }
}
