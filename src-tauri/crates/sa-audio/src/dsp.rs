//! Pure signal-processing helpers (no devices needed, fully unit-tested).

use anyhow::{Context, Result};
use rubato::audioadapter_buffers::direct::InterleavedSlice;
use rubato::{Fft, FixedSync, Resampler};

use crate::SAMPLE_RATE;

/// Name fragments (lower-case) that mark a virtual / screen-share microphone.
const VIRTUAL_PATTERNS: &[&str] = &[
    "sharing audio",
    "virtual",
    "vb-audio",
    "cable output",
    "voicemeeter",
    "eshare",
    "steam streaming",
    "teams audio",
    "zoom audio",
];

pub fn is_virtual_name(name: &str) -> bool {
    let n = name.to_lowercase();
    VIRTUAL_PATTERNS.iter().any(|p| n.contains(p))
}

/// Index of the recommended microphone: the system default if it is real, otherwise the first
/// real microphone, otherwise the default (or the first device when there is no default).
pub fn recommend_index(names: &[String], default_name: Option<&str>) -> Option<usize> {
    if names.is_empty() {
        return None;
    }
    let default_idx = default_name.and_then(|d| names.iter().position(|n| n == d));
    if let Some(i) = default_idx {
        if !is_virtual_name(&names[i]) {
            return Some(i);
        }
    }
    if let Some(i) = names.iter().position(|n| !is_virtual_name(n)) {
        return Some(i);
    }
    Some(default_idx.unwrap_or(0))
}

/// Average interleaved frames down to one channel.
pub fn downmix_into(interleaved: &[f32], channels: usize, out: &mut Vec<f32>) {
    if channels <= 1 {
        out.extend_from_slice(interleaved);
        return;
    }
    let inv = 1.0 / channels as f32;
    out.extend(
        interleaved
            .chunks_exact(channels)
            .map(|f| f.iter().sum::<f32>() * inv),
    );
}

/// Streaming mono resampler to 16 kHz (pass-through when already 16 kHz).
pub struct MonoResampler {
    inner: Option<Fft<f32>>,
    pending: Vec<f32>,
    out_buf: Vec<f32>,
}

impl MonoResampler {
    pub fn new(rate_in: u32) -> Result<Self> {
        if rate_in == SAMPLE_RATE {
            return Ok(Self { inner: None, pending: Vec::new(), out_buf: Vec::new() });
        }
        // ~10 ms input chunks keep latency low.
        let chunk = (rate_in as usize / 100).max(64);
        let rs = Fft::<f32>::new(
            rate_in as usize,
            SAMPLE_RATE as usize,
            chunk,
            1,
            FixedSync::Input,
        )
        .with_context(|| format!("could not create a {rate_in} Hz to 16 kHz resampler"))?;
        let out_buf = vec![0.0f32; rs.output_frames_max()];
        Ok(Self { inner: Some(rs), pending: Vec::new(), out_buf })
    }

    /// Feed mono samples at the input rate; appends all newly available 16 kHz samples to `out`.
    pub fn process(&mut self, input: &[f32], out: &mut Vec<f32>) -> Result<()> {
        let Some(rs) = self.inner.as_mut() else {
            out.extend_from_slice(input);
            return Ok(());
        };
        self.pending.extend_from_slice(input);
        loop {
            let need = rs.input_frames_next();
            if self.pending.len() < need {
                break;
            }
            let in_ad = InterleavedSlice::new(&self.pending[..need], 1, need)
                .map_err(|e| anyhow::anyhow!("resampler input buffer: {e:?}"))?;
            let max = self.out_buf.len();
            let mut out_ad = InterleavedSlice::new_mut(&mut self.out_buf[..], 1, max)
                .map_err(|e| anyhow::anyhow!("resampler output buffer: {e:?}"))?;
            let (read, written) = rs
                .process_into_buffer(&in_ad, &mut out_ad, None)
                .map_err(|e| anyhow::anyhow!("resampling failed: {e}"))?;
            out.extend_from_slice(&self.out_buf[..written]);
            self.pending.drain(..read.max(1).min(self.pending.len()));
        }
        Ok(())
    }
}

/// Soft limiter: linear up to 0.8, then smoothly approaches +/-1.0 (never exceeds it).
pub fn soft_limit(x: f32) -> f32 {
    const KNEE: f32 = 0.8;
    let a = x.abs();
    if a <= KNEE {
        x
    } else {
        x.signum() * (KNEE + (1.0 - KNEE) * ((a - KNEE) / (1.0 - KNEE)).tanh())
    }
}

pub fn rms(s: &[f32]) -> f32 {
    if s.is_empty() {
        return 0.0;
    }
    (s.iter().map(|v| v * v).sum::<f32>() / s.len() as f32).sqrt().min(1.0)
}

/// Result of mixing one block.
pub struct Mixed {
    pub samples: Vec<f32>,
    pub mic_rms: f32,
    pub system_rms: f32,
    /// The two sources before mixing (same length as `samples`), for per-source transcription.
    pub mic: Vec<f32>,
    pub system: Vec<f32>,
}

/// Take `n` samples from the front of each source (the mic is the master clock). A source
/// holding fewer than `n` samples is padded with zeros so the mix never stalls. The two are
/// summed and soft-limited.
pub fn mix_block(mic: &mut Vec<f32>, sys: &mut Vec<f32>, n: usize) -> Mixed {
    let mic_part: Vec<f32> = {
        let k = n.min(mic.len());
        let mut v: Vec<f32> = mic.drain(..k).collect();
        v.resize(n, 0.0);
        v
    };
    let sys_part: Vec<f32> = {
        let k = n.min(sys.len());
        let mut v: Vec<f32> = sys.drain(..k).collect();
        v.resize(n, 0.0);
        v
    };
    let samples = mic_part
        .iter()
        .zip(&sys_part)
        .map(|(a, b)| soft_limit(a + b))
        .collect();
    Mixed { samples, mic_rms: rms(&mic_part), system_rms: rms(&sys_part), mic: mic_part, system: sys_part }
}

#[inline]
pub fn to_i16(x: f32) -> i16 {
    (x.clamp(-1.0, 1.0) * 32767.0).round() as i16
}

#[cfg(test)]
mod tests {
    use super::*;

    fn names(v: &[&str]) -> Vec<String> {
        v.iter().map(|s| s.to_string()).collect()
    }

    #[test]
    fn detects_virtual_names() {
        for n in [
            "Microphone (Sharing Audio)",
            "Virtual Microphone",
            "CABLE Output (VB-Audio Virtual Cable)",
            "Voicemeeter Out B1",
            "EShare Audio",
            "Steam Streaming Microphone",
            "Teams Audio Device",
            "ZOOM AUDIO DEVICE",
        ] {
            assert!(is_virtual_name(n), "{n}");
        }
        assert!(!is_virtual_name("Microphone Array (Realtek(R) Audio)"));
        assert!(!is_virtual_name("NVIDIA Broadcast"));
    }

    #[test]
    fn recommendation_logic() {
        let n = names(&["Mic (Sharing Audio)", "Realtek Mic", "USB Mic"]);
        // Default is virtual -> first real
        assert_eq!(recommend_index(&n, Some("Mic (Sharing Audio)")), Some(1));
        // Default real -> default
        assert_eq!(recommend_index(&n, Some("USB Mic")), Some(2));
        // No default -> first real
        assert_eq!(recommend_index(&n, None), Some(1));
        // All virtual -> the default
        let v = names(&["Virtual A", "Virtual B"]);
        assert_eq!(recommend_index(&v, Some("Virtual B")), Some(1));
        assert_eq!(recommend_index(&v, None), Some(0));
        assert_eq!(recommend_index(&[], None), None);
    }

    #[test]
    fn downmix_stereo_and_mono() {
        let mut out = Vec::new();
        downmix_into(&[1.0, 0.0, 0.5, 0.5], 2, &mut out);
        assert_eq!(out, vec![0.5, 0.5]);
        let mut out = Vec::new();
        downmix_into(&[0.1, 0.2], 1, &mut out);
        assert_eq!(out, vec![0.1, 0.2]);
    }

    fn sine(freq: f32, rate: f32, n: usize) -> Vec<f32> {
        (0..n)
            .map(|i| (2.0 * std::f32::consts::PI * freq * i as f32 / rate).sin() * 0.5)
            .collect()
    }

    fn zero_crossing_freq(s: &[f32], rate: f32) -> f32 {
        let mut c = 0;
        for w in s.windows(2) {
            if w[0] <= 0.0 && w[1] > 0.0 {
                c += 1;
            }
        }
        c as f32 / (s.len() as f32 / rate)
    }

    #[test]
    fn resample_48k_to_16k() {
        for rate in [48_000u32, 44_100] {
            let mut r = MonoResampler::new(rate).unwrap();
            let input = sine(440.0, rate as f32, rate as usize * 2);
            let mut out = Vec::new();
            for c in input.chunks(1000) {
                r.process(c, &mut out).unwrap();
            }
            let expected = 32_000usize;
            assert!(
                out.len() > expected - 2000 && out.len() <= expected + 100,
                "rate {rate}: got {}",
                out.len()
            );
            let body = &out[4000..];
            let f = zero_crossing_freq(body, 16_000.0);
            assert!((f - 440.0).abs() < 10.0, "freq {f}");
            assert!(rms(body) > 0.3);
        }
    }

    #[test]
    fn resample_passthrough_16k() {
        let mut r = MonoResampler::new(16_000).unwrap();
        let mut out = Vec::new();
        r.process(&[0.1, 0.2, 0.3], &mut out).unwrap();
        assert_eq!(out, vec![0.1, 0.2, 0.3]);
    }

    #[test]
    fn mixer_pads_missing_source() {
        let mut mic = vec![0.25; 1600];
        let mut sys: Vec<f32> = vec![];
        let m = mix_block(&mut mic, &mut sys, 1600);
        assert_eq!(m.samples.len(), 1600);
        assert!((m.mic_rms - 0.25).abs() < 1e-6);
        assert_eq!(m.system_rms, 0.0);
        // System shorter than the block: padded
        let mut mic = vec![0.1; 100];
        let mut sys = vec![0.2; 40];
        let m = mix_block(&mut mic, &mut sys, 100);
        assert_eq!(m.samples.len(), 100);
        assert!((m.samples[0] - 0.3).abs() < 1e-6);
        assert_eq!(m.samples[99], 0.1);
        // Each source is also kept on its own, same length, padded the same way.
        assert_eq!((m.mic.len(), m.system.len()), (100, 100));
        assert_eq!((m.mic[0], m.system[0], m.system[50]), (0.1, 0.2, 0.0));
        // Surplus stays queued
        let mut mic = vec![0.0; 10];
        let mut sys = vec![0.1; 30];
        mix_block(&mut mic, &mut sys, 10);
        assert_eq!(sys.len(), 20);
    }

    #[test]
    fn mixer_limits() {
        let mut mic = vec![0.9; 10];
        let mut sys = vec![0.9; 10];
        let m = mix_block(&mut mic, &mut sys, 10);
        assert!(m.samples.iter().all(|s| s.abs() <= 1.0 && *s > 0.9));
        assert!(soft_limit(100.0) <= 1.0);
        assert!(soft_limit(-100.0) >= -1.0);
        assert_eq!(soft_limit(0.5), 0.5);
    }
}
