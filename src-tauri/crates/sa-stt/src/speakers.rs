//! "Who spoke": after a meeting, group transcript lines by voice.
//!
//! For every line long enough to judge (≥ 1 s), a WeSpeaker ResNet34 voice embedding is computed
//! from the recording (sherpa-onnx `SpeakerEmbeddingExtractor`). Embeddings are grouped with
//! average-linkage clustering on cosine similarity; short lines take the speaker of the nearest
//! judged line. Speakers are numbered by first appearance ("Speaker 1", "Speaker 2", …).

use std::path::Path;

use anyhow::{Context, anyhow, bail};
use sherpa_onnx::{SpeakerEmbeddingExtractor, SpeakerEmbeddingExtractorConfig};

pub const SPEAKER_MODEL_FILE: &str = "wespeaker_en_voxceleb_resnet34_LM.onnx";
pub const SPEAKER_MODEL_URL: &str =
    "https://github.com/k2-fsa/sherpa-onnx/releases/download/speaker-recongition-models/wespeaker_en_voxceleb_resnet34_LM.onnx";
pub const SPEAKER_MODEL_BYTES: u64 = 26_530_550;
pub const SPEAKER_MODEL_SHA256: &str = "e9848563da86f263117134dfd7ad63c92355b37de492b55e325400c9d9c39012";

const SAMPLE_RATE: usize = 16_000;
const MIN_JUDGE_MS: u64 = 1_000;
/// Two groups are the same person when their average cosine similarity is at least this.
const SAME_SPEAKER: f32 = 0.55;

/// A transcript line to place: its id and where it is in the recording.
#[derive(Debug, Clone, Copy)]
pub struct Line {
    pub id: i64,
    pub start_ms: u64,
    pub end_ms: u64,
}

pub fn speaker_model_path(app_data: &Path) -> std::path::PathBuf {
    crate::models::models_dir(app_data).join(SPEAKER_MODEL_FILE)
}

/// Returns (line id, speaker number starting at 1). `threads` caps CPU use.
pub fn identify(model: &Path, wav: &Path, lines: &[Line], threads: i32) -> anyhow::Result<Vec<(i64, usize)>> {
    if lines.is_empty() {
        return Ok(Vec::new());
    }
    let audio = read_wav_16k(wav)?;
    let cfg = SpeakerEmbeddingExtractorConfig {
        model: Some(model.to_str().ok_or_else(|| anyhow!("model path is not valid UTF-8"))?.to_string()),
        num_threads: threads.max(1),
        debug: false,
        provider: Some("cpu".into()),
    };
    let ex = SpeakerEmbeddingExtractor::create(&cfg)
        .ok_or_else(|| anyhow!("Could not load the speaker model; try downloading it again"))?;

    // Embed every line that is long enough.
    let mut judged: Vec<(usize, Vec<f32>)> = Vec::new(); // (index into lines, embedding)
    for (i, l) in lines.iter().enumerate() {
        if l.end_ms.saturating_sub(l.start_ms) < MIN_JUDGE_MS {
            continue;
        }
        let a = (l.start_ms as usize * SAMPLE_RATE / 1000).min(audio.len());
        let b = (l.end_ms as usize * SAMPLE_RATE / 1000).min(audio.len());
        if b <= a + SAMPLE_RATE / 2 {
            continue;
        }
        let stream = ex.create_stream().ok_or_else(|| anyhow!("speaker model stream failed"))?;
        stream.accept_waveform(SAMPLE_RATE as i32, &audio[a..b]);
        stream.input_finished();
        if !ex.is_ready(&stream) {
            continue;
        }
        if let Some(e) = ex.compute(&stream) {
            judged.push((i, normalise(e)));
        }
    }
    if judged.is_empty() {
        bail!("The lines are too short to tell voices apart.");
    }

    let groups = cluster(&judged.iter().map(|(_, e)| e.clone()).collect::<Vec<_>>(), SAME_SPEAKER);
    let mut speaker_of_line: Vec<Option<usize>> = vec![None; lines.len()];
    for (k, (i, _)) in judged.iter().enumerate() {
        speaker_of_line[*i] = Some(groups[k]);
    }
    // Short lines: copy the nearest judged line in time.
    for i in 0..lines.len() {
        if speaker_of_line[i].is_none() {
            let nearest = judged
                .iter()
                .min_by_key(|(j, _)| lines[*j].start_ms.abs_diff(lines[i].start_ms))
                .map(|(j, _)| *j);
            speaker_of_line[i] = nearest.and_then(|j| speaker_of_line[j]);
        }
    }
    Ok(number_by_first_appearance(lines, &speaker_of_line))
}

fn number_by_first_appearance(lines: &[Line], groups: &[Option<usize>]) -> Vec<(i64, usize)> {
    let mut order: Vec<usize> = Vec::new();
    let mut idx: Vec<usize> = (0..lines.len()).collect();
    idx.sort_by_key(|&i| lines[i].start_ms);
    let mut out = Vec::new();
    for i in idx {
        if let Some(g) = groups[i] {
            let n = match order.iter().position(|&x| x == g) {
                Some(p) => p + 1,
                None => {
                    order.push(g);
                    order.len()
                }
            };
            out.push((lines[i].id, n));
        }
    }
    out
}

fn normalise(mut v: Vec<f32>) -> Vec<f32> {
    let n = v.iter().map(|x| x * x).sum::<f32>().sqrt();
    if n > 0.0 {
        v.iter_mut().for_each(|x| *x /= n);
    }
    v
}

fn cos(a: &[f32], b: &[f32]) -> f32 {
    a.iter().zip(b).map(|(x, y)| x * y).sum()
}

/// Average-linkage agglomerative clustering of unit vectors; returns a group id per vector.
fn cluster(v: &[Vec<f32>], threshold: f32) -> Vec<usize> {
    let mut groups: Vec<Vec<usize>> = (0..v.len()).map(|i| vec![i]).collect();
    loop {
        let mut best: Option<(usize, usize, f32)> = None;
        for a in 0..groups.len() {
            for b in a + 1..groups.len() {
                let mut s = 0.0;
                for &i in &groups[a] {
                    for &j in &groups[b] {
                        s += cos(&v[i], &v[j]);
                    }
                }
                let avg = s / (groups[a].len() * groups[b].len()) as f32;
                if best.is_none_or(|(_, _, bs)| avg > bs) {
                    best = Some((a, b, avg));
                }
            }
        }
        match best {
            Some((a, b, s)) if s >= threshold => {
                let merged = groups.remove(b);
                groups[a].extend(merged);
            }
            _ => break,
        }
    }
    let mut out = vec![0; v.len()];
    for (g, members) in groups.iter().enumerate() {
        for &i in members {
            out[i] = g;
        }
    }
    out
}

/// Longest clip played by the ▶ button.
pub const CLIP_MAX_MS: u64 = 6_000;

/// Picks the line that best represents a speaker for a short ▶ clip: among lines of 2–8 s, the
/// loudest (a quiet or noisy line is useless for recognising a voice); else the longest line.
/// `loudness(line)` returns the RMS of that line's audio (None if it can't be read).
pub fn pick_clip_line(lines: &[Line], loudness: &mut dyn FnMut(&Line) -> Option<f32>) -> Option<Line> {
    let good: Vec<&Line> = lines.iter().filter(|l| (2_000..=8_000).contains(&l.end_ms.saturating_sub(l.start_ms))).collect();
    let mut best: Option<(Line, f32)> = None;
    // Every candidate (a speaker rarely has more than a few hundred lines; each read is ≤ 8 s).
    for l in good.into_iter().take(500) {
        if let Some(r) = loudness(l) {
            if r > 0.003 && best.is_none_or(|(_, b)| r > b) {
                best = Some((*l, r));
            }
        }
    }
    best.map(|(l, _)| l).or_else(|| lines.iter().max_by_key(|l| l.end_ms.saturating_sub(l.start_ms)).copied())
}

/// A short WAV (16 kHz mono, 16-bit, ≤ 6 s) of one speaker, cut from the meeting recording, in
/// memory (nothing is written to disk).
pub fn speaker_clip(wav: &Path, lines: &[Line]) -> anyhow::Result<Vec<u8>> {
    let mut r = hound::WavReader::open(wav).with_context(|| "Could not open the recording (it may have been deleted)".to_string())?;
    let spec = r.spec();
    if spec.sample_rate as usize != SAMPLE_RATE || spec.channels != 1 || spec.bits_per_sample != 16 {
        bail!("The recording has an unexpected format");
    }
    let total = r.duration() as u64;
    let read = |r: &mut hound::WavReader<std::io::BufReader<std::fs::File>>, start_ms: u64, end_ms: u64| -> Option<Vec<i16>> {
        let a = (start_ms * SAMPLE_RATE as u64 / 1000).min(total);
        let b = (end_ms * SAMPLE_RATE as u64 / 1000).min(total);
        if b <= a {
            return None;
        }
        r.seek(a as u32).ok()?;
        // A read error (truncated or damaged file) means no clip, not a silent or short one.
        let s: Vec<i16> = r.samples::<i16>().take((b - a) as usize).collect::<Result<_, _>>().ok()?;
        (!s.is_empty()).then_some(s)
    };
    let line = pick_clip_line(lines, &mut |l| {
        let s = read(&mut r, l.start_ms, l.end_ms)?;
        if s.is_empty() {
            return None;
        }
        let sq: f64 = s.iter().map(|&x| (x as f64 / 32768.0).powi(2)).sum();
        Some((sq / s.len() as f64).sqrt() as f32)
    })
    .ok_or_else(|| anyhow!("This speaker has no lines to play."))?;
    let end = line.end_ms.min(line.start_ms + CLIP_MAX_MS);
    let samples = read(&mut r, line.start_ms, end).ok_or_else(|| anyhow!("That part of the recording is missing."))?;
    let mut out = std::io::Cursor::new(Vec::new());
    {
        let mut w = hound::WavWriter::new(&mut out, hound::WavSpec { channels: 1, sample_rate: SAMPLE_RATE as u32, bits_per_sample: 16, sample_format: hound::SampleFormat::Int })?;
        for s in samples {
            w.write_sample(s)?;
        }
        w.finalize()?;
    }
    Ok(out.into_inner())
}

fn read_wav_16k(path: &Path) -> anyhow::Result<Vec<f32>> {
    let mut r = hound::WavReader::open(path).with_context(|| format!("Could not open the recording {}", path.display()))?;
    let spec = r.spec();
    if spec.sample_rate as usize != SAMPLE_RATE || spec.channels != 1 {
        bail!("The recording has an unexpected format ({} Hz, {} channels)", spec.sample_rate, spec.channels);
    }
    Ok(r.samples::<i16>().filter_map(Result::ok).map(|s| s as f32 / 32768.0).collect())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn clusters_two_voices() {
        let a = normalise(vec![1.0, 0.1, 0.0]);
        let a2 = normalise(vec![0.9, 0.2, 0.0]);
        let b = normalise(vec![0.0, 0.1, 1.0]);
        let b2 = normalise(vec![0.1, 0.0, 0.9]);
        let g = cluster(&[a, b.clone(), a2, b2], SAME_SPEAKER);
        assert_eq!(g[0], g[2]);
        assert_eq!(g[1], g[3]);
        assert_ne!(g[0], g[1]);
    }

    /// Needs models: SA_MODELS_APPDATA (app data dir with speech + speaker models), SA_TEST_WAV.
    #[test]
    #[ignore]
    fn integration_two_voices() {
        let app = std::path::PathBuf::from(std::env::var("SA_MODELS_APPDATA").unwrap());
        let wav = std::path::PathBuf::from(std::env::var("SA_TEST_WAV").unwrap());
        let mut t = crate::LiveTranscriber::new(&crate::models::paths(&app).unwrap()).unwrap();
        let audio = read_wav_16k(&wav).unwrap();
        let mut segs = Vec::new();
        for c in audio.chunks(1600) {
            segs.extend(t.push(c).unwrap());
        }
        segs.extend(t.finish().unwrap());
        let lines: Vec<Line> =
            segs.iter().enumerate().map(|(i, s)| Line { id: i as i64, start_ms: s.start_ms, end_ms: s.end_ms }).collect();
        let started = std::time::Instant::now();
        let who = identify(&speaker_model_path(&app), &wav, &lines, 2).unwrap();
        println!("identify took {:.2}s", started.elapsed().as_secs_f32());
        for (id, n) in &who {
            println!("Speaker {n}: {}", segs[*id as usize].text);
        }
    }

    #[test]
    fn clip_prefers_a_loud_mid_length_line() {
        let l = |id, a, b| Line { id, start_ms: a, end_ms: b };
        let lines = [l(1, 0, 30_000), l(2, 40_000, 43_000), l(3, 50_000, 55_000), l(4, 60_000, 60_500)];
        // Line 3 is the loudest of the 2–8 s lines; line 1 is long but excluded; line 4 too short.
        let mut loud = |x: &Line| Some(if x.id == 3 { 0.2 } else { 0.05 });
        assert_eq!(pick_clip_line(&lines, &mut loud).unwrap().id, 3);
        // All candidates silent → fall back to the longest line.
        let mut silent = |_: &Line| Some(0.0);
        assert_eq!(pick_clip_line(&lines, &mut silent).unwrap().id, 1);
        assert!(pick_clip_line(&[], &mut silent).is_none());
    }

    #[test]
    fn clip_is_a_short_valid_wav() {
        let dir = tempfile::tempdir().unwrap();
        let p = dir.path().join("m.wav");
        let spec = hound::WavSpec { channels: 1, sample_rate: 16_000, bits_per_sample: 16, sample_format: hound::SampleFormat::Int };
        let mut w = hound::WavWriter::create(&p, spec).unwrap();
        for i in 0..16_000 * 20 {
            w.write_sample(((i as f32 * 0.05).sin() * 8000.0) as i16).unwrap();
        }
        w.finalize().unwrap();
        let bytes = speaker_clip(&p, &[Line { id: 1, start_ms: 2_000, end_ms: 12_000 }]).unwrap();
        let r = hound::WavReader::new(std::io::Cursor::new(bytes)).unwrap();
        assert_eq!(r.duration(), 16_000 * 6, "capped at 6 s");
        assert!(speaker_clip(&dir.path().join("gone.wav"), &[Line { id: 1, start_ms: 0, end_ms: 3000 }]).is_err());
    }

    #[test]
    fn numbers_by_first_appearance() {
        let lines: Vec<Line> = (0..4).map(|i| Line { id: i, start_ms: i as u64 * 1000, end_ms: 0 }).collect();
        let r = number_by_first_appearance(&lines, &[Some(7), Some(3), Some(7), None]);
        assert_eq!(r, vec![(0, 1), (1, 2), (2, 1)]);
    }
}
