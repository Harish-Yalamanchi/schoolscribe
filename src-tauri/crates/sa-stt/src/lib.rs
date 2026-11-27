//! SummaryAI speech-to-text.
//!
//! CONTRACT (used by the app crate; keep these signatures):
//! - `models::*` knows where models live under the app data dir, whether they're installed, and
//!   downloads + verifies + extracts them.
//! - `LiveTranscriber` takes 16 kHz mono f32 audio in any chunk size, cuts it into speech segments
//!   with Silero VAD (max ~15 s each), transcribes each with Parakeet TDT v3 and returns finished
//!   segments with their position in the recording.

pub mod models;
pub mod speakers;

use anyhow::{Context, anyhow};
use serde::Serialize;
use sherpa_onnx::{
    OfflineRecognizer, OfflineRecognizerConfig, OfflineTransducerModelConfig,
    SileroVadModelConfig, VadModelConfig, VoiceActivityDetector,
};

pub use models::ModelPaths;

const SAMPLE_RATE: u64 = 16_000;

#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Segment {
    /// Milliseconds from the start of the audio fed to this transcriber.
    pub start_ms: u64,
    pub end_ms: u64,
    pub text: String,
}

/// Converts a sample index (at 16 kHz) to milliseconds, plus a pause offset.
fn samples_to_ms(samples: u64, offset_ms: u64) -> u64 {
    offset_ms + samples * 1000 / SAMPLE_RATE
}

/// Live VAD + recogniser.
///
/// `Send` note: `VoiceActivityDetector` and `OfflineRecognizer` are marked `Send + Sync` by the
/// sherpa-onnx crate itself (`unsafe impl` in its vad.rs / offline_asr.rs). The underlying C++
/// objects carry no thread-local state, they are only unsafe to use from two threads at once,
/// and `LiveTranscriber` needs `&mut self` for every operation, so moving it between threads is
/// sound. No extra wrapper is needed; `live_transcriber_is_send` below asserts this at compile time.
pub struct LiveTranscriber {
    vad: VoiceActivityDetector,
    recognizer: OfflineRecognizer,
    /// Time added for paused stretches (see `advance_time`).
    offset_ms: u64,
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
        let vad = VoiceActivityDetector::create(&vad_config, 60.0)
            .ok_or_else(|| anyhow!("could not load the voice-activity model ({})", paths.vad.display()))?;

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

        Ok(Self { vad, recognizer, offset_ms: 0 })
    }

    /// Feed audio; returns segments that finished in this call (empty text segments are dropped).
    pub fn push(&mut self, samples: &[f32]) -> anyhow::Result<Vec<Segment>> {
        if !samples.is_empty() {
            self.vad.accept_waveform(samples);
        }
        self.drain()
    }

    /// Flush any speech still buffered (call when recording stops).
    pub fn finish(&mut self) -> anyhow::Result<Vec<Segment>> {
        self.vad.flush();
        self.drain()
    }

    /// Skip `ms` of audio time without transcribing (used while paused so timestamps stay in step).
    pub fn advance_time(&mut self, ms: u64) {
        self.offset_ms = self.offset_ms.saturating_add(ms);
    }

    fn drain(&mut self) -> anyhow::Result<Vec<Segment>> {
        let mut out = Vec::new();
        while !self.vad.is_empty() {
            let Some(seg) = self.vad.front() else {
                self.vad.pop();
                continue;
            };
            let samples = seg.samples();
            let start = seg.start().max(0) as u64;
            let len = samples.len() as u64;
            if !samples.is_empty() {
                let stream = self.recognizer.create_stream();
                stream.accept_waveform(SAMPLE_RATE as i32, samples);
                self.recognizer.decode(&stream);
                let text = stream
                    .get_result()
                    .map(|r| r.text.trim().to_string())
                    .unwrap_or_default();
                if !text.is_empty() {
                    out.push(Segment {
                        start_ms: samples_to_ms(start, self.offset_ms),
                        end_ms: samples_to_ms(start + len, self.offset_ms),
                        text,
                    });
                }
            }
            drop(seg);
            self.vad.pop();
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

    /// Needs the real models: set SA_MODELS_APPDATA to the app data dir (the folder containing
    /// `models`). Optionally SA_TEST_WAV to a 16 kHz mono wav; otherwise silence is used and the
    /// test only checks that the pipeline runs and produces no text.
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
        for chunk in samples.chunks(1600) {
            segs.extend(t.push(chunk).unwrap());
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
