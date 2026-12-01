//! SchoolScribe audio capture.
//!
//! CONTRACT (used by the app crate; keep these signatures):
//! - `list_microphones()` lists input devices, flags virtual ones, and marks the one we'd pick by default.
//! - `Capture::start` opens the microphone and (optionally) system audio via WASAPI loopback,
//!   resamples both to 16 kHz mono, mixes them, appends the mix to a crash-safe WAV file and sends
//!   the mix plus each source on its own in ~100 ms `AudioChunk`s on `tx` for live transcription.
//! - `pause`/`resume` stop/restart writing + sending (streams may stay open).
//! - `stop` closes the streams, finalises the WAV and returns its path.

mod dsp;

use std::fs::File;
use std::io::BufWriter;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex};
use std::thread::JoinHandle;
use std::time::{Duration, Instant};

use anyhow::{anyhow, Context, Result};
use cpal::traits::{DeviceTrait, HostTrait, StreamTrait};
use cpal::{Device, FromSample, Sample as _,SampleFormat, SizedSample, Stream, StreamConfig};
use crossbeam_channel::{Sender, TrySendError};
use serde::Serialize;

use dsp::{downmix_into, is_virtual_name, mix_block, recommend_index, to_i16, MonoResampler};

pub const SAMPLE_RATE: u32 = 16_000;

/// Samples per emitted chunk (100 ms at 16 kHz).
const CHUNK: usize = 1_600;
const TICK: Duration = Duration::from_millis(100);
const FLUSH_EVERY: Duration = Duration::from_secs(5);
/// Maximum system-audio backlog (samples at 16 kHz) kept while waiting for the mic clock.
const MAX_SYS_BACKLOG: usize = 8_000;

/// ~100 ms of 16 kHz mono audio (mic + system mixed, and each source alone), plus the loudness of each source in this chunk.
#[derive(Debug, Clone)]
pub struct AudioChunk {
    pub samples: Vec<f32>,
    /// RMS of the microphone signal in this chunk (0.0..=1.0).
    pub mic_rms: f32,
    /// RMS of the system/loopback signal in this chunk (0.0..=1.0). 0 if system audio is off.
    pub system_rms: f32,
    /// The microphone alone (same length as `samples`), for transcribing it as its own track.
    pub mic: Vec<f32>,
    /// The system/loopback audio alone (same length as `samples`; zeros if system audio is off).
    pub system: Vec<f32>,
    /// Samples written to the WAV but NOT sent live just before this chunk (the receiver was full).
    /// The consumer should advance its timeline by this much so timestamps match the WAV.
    pub skipped_samples: usize,
}

#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct DeviceInfo {
    pub name: String,
    /// The Windows default input device.
    pub is_system_default: bool,
    /// Looks like a virtual/screen-share device (e.g. "Microphone (Sharing Audio)").
    pub is_virtual: bool,
    /// The device SchoolScribe uses when the user hasn't chosen one.
    pub is_recommended: bool,
}

#[derive(Debug, Clone)]
pub struct CaptureConfig {
    /// None = recommended microphone.
    pub mic_name: Option<String>,
    /// Also capture what the PC plays (the other side of a Teams/Zoom call).
    pub capture_system: bool,
    /// Where to write the 16 kHz mono 16-bit WAV.
    pub wav_path: PathBuf,
}

// ---------------------------------------------------------------------------------------------
// Devices
// ---------------------------------------------------------------------------------------------

fn dev_name(d: &Device) -> String {
    d.description()
        .map(|desc| desc.name().to_string())
        .or_else(|_| d.id().map(|i| i.to_string()))
        .unwrap_or_else(|_| "Unknown device".to_string())
}

/// All input devices as (device, name), in enumeration order.
fn input_devices() -> Result<Vec<(Device, String)>> {
    let host = cpal::default_host();
    let devs = host
        .input_devices()
        .map_err(|e| anyhow!("Could not list microphones: {e}"))?;
    Ok(devs
        .map(|d| {
            let n = dev_name(&d);
            (d, n)
        })
        .collect())
}

pub fn list_microphones() -> anyhow::Result<Vec<DeviceInfo>> {
    let host = cpal::default_host();
    let devices = input_devices()?;
    let default_name = host.default_input_device().map(|d| dev_name(&d));
    let names: Vec<String> = devices.iter().map(|(_, n)| n.clone()).collect();
    let rec = recommend_index(&names, default_name.as_deref());
    Ok(names
        .iter()
        .enumerate()
        .map(|(i, n)| DeviceInfo {
            name: n.clone(),
            is_system_default: default_name.as_deref() == Some(n.as_str()),
            is_virtual: is_virtual_name(n),
            is_recommended: rec == Some(i),
        })
        .collect())
}

fn pick_mic(wanted: Option<&str>) -> Result<(Device, String)> {
    let host = cpal::default_host();
    let mut devices = input_devices()?;
    if devices.is_empty() {
        return Err(anyhow!(
            "No microphone was found. Plug one in, or allow microphone access (Windows: Settings > Privacy > Microphone; Mac: System Settings > Privacy & Security > Microphone)."
        ));
    }
    if let Some(w) = wanted {
        return match devices.iter().position(|(_, n)| n == w) {
            Some(i) => Ok(devices.swap_remove(i)),
            None => Err(anyhow!(
                "The microphone \"{w}\" isn't available. It may be unplugged or disabled; pick another microphone."
            )),
        };
    }
    let default_name = host.default_input_device().map(|d| dev_name(&d));
    let names: Vec<String> = devices.iter().map(|(_, n)| n.clone()).collect();
    let i = recommend_index(&names, default_name.as_deref()).unwrap_or(0);
    Ok(devices.swap_remove(i))
}

// ---------------------------------------------------------------------------------------------
// Streams (live on their own thread)
// ---------------------------------------------------------------------------------------------

type SharedBuf = Arc<Mutex<Vec<f32>>>;

fn build_typed<T>(
    dev: &Device,
    cfg: StreamConfig,
    buf: SharedBuf,
    label: &'static str,
) -> Result<Stream>
where
    T: SizedSample + Send + 'static,
    f32: FromSample<T>,
{
    let channels = cfg.channels as usize;
    let mut scratch: Vec<f32> = Vec::new();
    let mut tmp: Vec<f32> = Vec::new();
    dev.build_input_stream(
        cfg,
        move |data: &[T], _: &_| {
            scratch.clear();
            // Reuse buffers: this runs on the real-time audio thread ~100×/s.
            tmp.clear();
            tmp.extend(data.iter().map(|&s| f32::from_sample(s)));
            downmix_into(&tmp, channels, &mut scratch);
            let mut g = buf.lock().unwrap_or_else(|p| p.into_inner());
            g.extend_from_slice(&scratch);
        },
        move |e: cpal::Error| log::warn!("{label} audio stream error: {e}"),
        None,
    )
    .map_err(|e| anyhow!("{e}"))
}

/// Build an input stream on `dev` (for an output device on Windows this is WASAPI loopback).
fn open_stream(
    dev: &Device,
    sc: &cpal::SupportedStreamConfig,
    buf: SharedBuf,
    label: &'static str,
) -> Result<(Stream, u32)> {
    let rate = sc.sample_rate();
    let cfg: StreamConfig = sc.config();
    let stream = match sc.sample_format() {
        SampleFormat::F32 => build_typed::<f32>(dev, cfg, buf, label)?,
        SampleFormat::I16 => build_typed::<i16>(dev, cfg, buf, label)?,
        SampleFormat::I32 => build_typed::<i32>(dev, cfg, buf, label)?,
        SampleFormat::I8 => build_typed::<i8>(dev, cfg, buf, label)?,
        SampleFormat::U8 => build_typed::<u8>(dev, cfg, buf, label)?,
        SampleFormat::U16 => build_typed::<u16>(dev, cfg, buf, label)?,
        SampleFormat::F64 => build_typed::<f64>(dev, cfg, buf, label)?,
        other => return Err(anyhow!("unsupported sample format {other}")),
    };
    stream.play().map_err(|e| anyhow!("{e}"))?;
    Ok((stream, rate))
}

/// Loopback capture of the current Windows default output device: (stream, rate, device name).
fn open_loopback(buf: SharedBuf) -> Result<(Stream, u32, String)> {
    let out = cpal::default_host()
        .default_output_device()
        .ok_or_else(|| anyhow!("no default output device"))?;
    let name = dev_name(&out);
    let sc = out.default_output_config().map_err(|e| anyhow!("{e}"))?;
    let (stream, rate) = open_stream(&out, &sc, buf, "system")?;
    Ok((stream, rate, name))
}

/// Stream thread → mixer: the loopback device changed.
enum SysSwitch {
    Opened(u32, String),
    Failed(String),
}

struct StreamInfo {
    mic_name: String,
    mic_rate: u32,
    sys_rate: Option<u32>,
}

// ---------------------------------------------------------------------------------------------
// WAV sink
// ---------------------------------------------------------------------------------------------

struct WavSink {
    w: hound::WavWriter<BufWriter<File>>,
    last_flush: Instant,
}

impl WavSink {
    fn create(path: &Path) -> Result<Self> {
        if let Some(parent) = path.parent() {
            if !parent.as_os_str().is_empty() {
                std::fs::create_dir_all(parent)
                    .with_context(|| format!("Could not create the recordings folder {}", parent.display()))?;
            }
        }
        let spec = hound::WavSpec {
            channels: 1,
            sample_rate: SAMPLE_RATE,
            bits_per_sample: 16,
            sample_format: hound::SampleFormat::Int,
        };
        let w = hound::WavWriter::create(path, spec)
            .with_context(|| format!("Could not create the recording file {}", path.display()))?;
        Ok(Self { w, last_flush: Instant::now() })
    }

    fn write(&mut self, samples: &[f32]) -> Result<()> {
        for &s in samples {
            self.w.write_sample(to_i16(s))?;
        }
        Ok(())
    }

    fn flush(&mut self) -> Result<()> {
        self.w.flush()?;
        self.last_flush = Instant::now();
        Ok(())
    }

    fn maybe_flush(&mut self) -> Result<()> {
        if self.last_flush.elapsed() >= FLUSH_EVERY {
            self.flush()?;
        }
        Ok(())
    }

    fn finalize(self) -> Result<()> {
        self.w.finalize()?;
        Ok(())
    }
}

// ---------------------------------------------------------------------------------------------
// Worker (drain, resample, mix, write, send)
// ---------------------------------------------------------------------------------------------

struct Shared {
    paused: AtomicBool,
    stop: AtomicBool,
    /// Latest problem the app should show the user (taken by `Capture::take_problem`).
    problem: Mutex<Option<String>>,
}

impl Shared {
    fn report(&self, msg: impl Into<String>) {
        let msg = msg.into();
        log::warn!("{msg}");
        *self.problem.lock().unwrap_or_else(|p| p.into_inner()) = Some(msg);
    }
}

/// If the mic delivers nothing for this long, keep the recording going with silence.
const MIC_STALL: Duration = Duration::from_millis(1_000);
/// ...and tell the user after this long.
const MIC_LOST_WARNING: Duration = Duration::from_secs(3);

struct Worker {
    shared: Arc<Shared>,
    tx: Sender<AudioChunk>,
    mic_buf: SharedBuf,
    sys_buf: Option<SharedBuf>,
    mic_rs: MonoResampler,
    sys_rs: Option<MonoResampler>,
    mic16: Vec<f32>,
    sys16: Vec<f32>,
    wav: WavSink,
    path: PathBuf,
    /// First WAV write/flush error; returned from `run` so a broken file is never reported as fine.
    write_error: Option<String>,
    /// Samples written but not sent live since the last successful send.
    dropped: usize,
    mic_empty_since: Option<Instant>,
    mic_lost_reported: bool,
    /// The loopback buffer (kept even while system audio is off, for a later switch).
    sys_buf_all: SharedBuf,
    sys_switch: crossbeam_channel::Receiver<SysSwitch>,
}

impl Worker {
    fn drain_source(buf: &SharedBuf, rs: &mut MonoResampler, out: &mut Vec<f32>) {
        let raw = std::mem::take(&mut *buf.lock().unwrap_or_else(|p| p.into_inner()));
        if !raw.is_empty() {
            if let Err(e) = rs.process(&raw, out) {
                log::warn!("resampling error: {e}");
            }
        }
    }

    fn record_write_error(&mut self, what: &str, e: impl std::fmt::Display) {
        if self.write_error.is_none() {
            let msg = format!("Could not {what} the recording file: {e}");
            self.shared.report(format!("{msg}. Free some disk space; the audio after this point may be missing."));
            self.write_error = Some(msg);
        }
    }

    fn write_and_send(&mut self, k: usize) {
        let mixed = mix_block(&mut self.mic16, &mut self.sys16, k);
        if let Err(e) = self.wav.write(&mixed.samples) {
            self.record_write_error("write to", e);
        }
        let len = mixed.samples.len();
        let chunk = AudioChunk {
            samples: mixed.samples,
            mic_rms: mixed.mic_rms,
            system_rms: mixed.system_rms,
            mic: mixed.mic,
            system: mixed.system,
            skipped_samples: self.dropped,
        };
        match self.tx.try_send(chunk) {
            Ok(()) => self.dropped = 0,
            Err(TrySendError::Disconnected(_)) => {}
            Err(TrySendError::Full(_)) => {
                if self.dropped == 0 {
                    log::warn!("live transcription is behind; skipping live audio (the WAV is unaffected)");
                }
                self.dropped += len;
            }
        }
    }

    fn emit(&mut self, final_flush: bool) {
        // Normally the microphone is the clock. If it stops delivering (unplugged, driver crash),
        // keep recording at real time with silence for the mic so system audio and the WAV continue.
        if self.mic16.is_empty() && !final_flush {
            let since = *self.mic_empty_since.get_or_insert_with(Instant::now);
            if since.elapsed() >= MIC_LOST_WARNING && !self.mic_lost_reported {
                self.mic_lost_reported = true;
                self.shared.report(
                    "The microphone stopped sending audio (unplugged or turned off?). Recording continues, but your voice may be missing.",
                );
            }
            if since.elapsed() >= MIC_STALL {
                self.write_and_send(CHUNK); // one tick (~100 ms) of padded audio
            }
        } else if !self.mic16.is_empty() {
            if self.mic_lost_reported {
                self.shared.report("The microphone is sending audio again.");
            }
            self.mic_empty_since = None;
            self.mic_lost_reported = false;
        }

        loop {
            let n = if final_flush {
                self.mic16.len().max(self.sys16.len())
            } else {
                self.mic16.len()
            };
            if n == 0 {
                break;
            }
            if !final_flush && n < CHUNK / 2 {
                break;
            }
            self.write_and_send(n.min(CHUNK));
        }
        // The loopback can run ahead of the mic clock; don't let the backlog grow.
        if self.sys16.len() > MAX_SYS_BACKLOG {
            let extra = self.sys16.len() - MAX_SYS_BACKLOG;
            self.sys16.drain(..extra);
        }
    }

    fn apply_switches(&mut self) {
        while let Ok(sw) = self.sys_switch.try_recv() {
            match sw {
                SysSwitch::Opened(rate, name) => match MonoResampler::new(rate) {
                    Ok(rs) => {
                        self.sys_rs = Some(rs);
                        self.sys16.clear();
                        self.sys_buf_all.lock().unwrap_or_else(|p| p.into_inner()).clear();
                        self.sys_buf = Some(self.sys_buf_all.clone());
                        self.shared.report(format!("Call audio now comes from {name}."));
                    }
                    Err(e) => log::warn!("could not set up resampling for {name}: {e:#}"),
                },
                SysSwitch::Failed(name) => {
                    self.sys_buf = None;
                    self.sys_rs = None;
                    self.sys16.clear();
                    self.shared.report(format!(
                        "Couldn't switch call audio to {name}; your microphone is still recording."
                    ));
                }
            }
        }
    }

    fn run(mut self) -> Result<PathBuf> {
        loop {
            self.apply_switches();
            let stopping = self.shared.stop.load(Ordering::SeqCst);
            Self::drain_source(&self.mic_buf, &mut self.mic_rs, &mut self.mic16);
            if let (Some(b), Some(r)) = (&self.sys_buf, self.sys_rs.as_mut()) {
                Self::drain_source(b, r, &mut self.sys16);
            }
            if self.shared.paused.load(Ordering::SeqCst) {
                self.mic16.clear();
                self.sys16.clear();
            } else {
                self.emit(stopping);
            }
            if let Err(e) = self.wav.maybe_flush() {
                self.record_write_error("save", e);
            }
            if stopping {
                break;
            }
            std::thread::sleep(TICK);
        }
        let path = self.path.clone();
        let write_error = self.write_error.take();
        self.wav.finalize().context("Could not finish the recording file")?;
        // `self.tx` is dropped here, which ends the receiver loop.
        match write_error {
            Some(e) => Err(anyhow!("{e}. The recording may be incomplete.")),
            None => Ok(path),
        }
    }
}

// ---------------------------------------------------------------------------------------------
// Public Capture
// ---------------------------------------------------------------------------------------------

pub struct Capture {
    shared: Arc<Shared>,
    mic_name: String,
    stream_stop: Option<Sender<()>>,
    stream_thread: Option<JoinHandle<()>>,
    worker: Option<JoinHandle<Result<PathBuf>>>,
    path: PathBuf,
}

impl Capture {
    pub fn start(cfg: CaptureConfig, tx: Sender<AudioChunk>) -> anyhow::Result<Capture> {
        let wav = WavSink::create(&cfg.wav_path)?;
        let mic_buf: SharedBuf = Arc::new(Mutex::new(Vec::new()));
        let sys_buf: SharedBuf = Arc::new(Mutex::new(Vec::new()));

        let (ready_tx, ready_rx) = crossbeam_channel::bounded::<Result<StreamInfo>>(1);
        let (stop_tx, stop_rx) = crossbeam_channel::bounded::<()>(1);
        let (mb, sb) = (mic_buf.clone(), sys_buf.clone());
        let (switch_tx, switch_rx) = crossbeam_channel::bounded::<SysSwitch>(8);
        let mic_wanted = cfg.mic_name.clone();
        let want_sys = cfg.capture_system;

        let stream_thread = std::thread::Builder::new()
            .name("sa-audio-streams".into())
            .spawn(move || {
                // Streams may be !Send, so they are created, kept and dropped on this thread.
                let opened = (|| -> Result<(Vec<Stream>, StreamInfo, Option<String>)> {
                    let (mic_dev, mic_name) = pick_mic(mic_wanted.as_deref())?;
                    let sc = mic_dev
                        .default_input_config()
                        .map_err(|e| anyhow!("Could not read the settings of \"{mic_name}\": {e}"))?;
                    let (mic_stream, mic_rate) = open_stream(&mic_dev, &sc, mb, "microphone")
                        .with_context(|| format!("Could not open the microphone \"{mic_name}\". Is another app using it exclusively, or is microphone access blocked in your computer's privacy settings?"))?;
                    let mut streams = vec![mic_stream];
                    let mut sys_rate = None;
                    let mut sys_name: Option<String> = None;
                    if want_sys {
                        match open_loopback(sb.clone()) {
                            Ok((s, r, name)) => {
                                streams.push(s);
                                sys_rate = Some(r);
                                sys_name = Some(name);
                            }
                            Err(e) => log::warn!("System audio unavailable, recording microphone only: {e:#}"),
                        }
                    }
                    Ok((streams, StreamInfo { mic_name, mic_rate, sys_rate }, sys_name))
                })();
                match opened {
                    Ok((mut streams, info, mut sys_name)) => {
                        let had_sys = info.sys_rate.is_some();
                        let _ = ready_tx.send(Ok(info));
                        // Follow the Windows default output (headset/Bluetooth switches mid-call).
                        let mut sys_stream: Option<Stream> = if had_sys { streams.pop() } else { None };
                        let mut failed_name: Option<String> = None;
                        loop {
                            match stop_rx.recv_timeout(Duration::from_secs(3)) {
                                Err(crossbeam_channel::RecvTimeoutError::Timeout) => {}
                                _ => break,
                            }
                            if !want_sys {
                                continue;
                            }
                            let Some(now) = cpal::default_host().default_output_device().map(|d| dev_name(&d)) else { continue };
                            if sys_name.as_deref() == Some(now.as_str()) || failed_name.as_deref() == Some(now.as_str()) {
                                continue;
                            }
                            drop(sys_stream.take()); // stop listening to the old device first
                            match open_loopback(sb.clone()) {
                                Ok((s, rate, name)) => {
                                    log::info!("call audio switched to \"{name}\" @ {rate} Hz");
                                    sys_stream = Some(s);
                                    sys_name = Some(name.clone());
                                    failed_name = None;
                                    let _ = switch_tx.send(SysSwitch::Opened(rate, name));
                                }
                                Err(e) => {
                                    log::warn!("could not switch call audio to \"{now}\": {e:#}");
                                    sys_name = None;
                                    failed_name = Some(now.clone());
                                    let _ = switch_tx.send(SysSwitch::Failed(now));
                                }
                            }
                        }
                        drop(sys_stream);
                        drop(streams);
                    }
                    Err(e) => {
                        let _ = ready_tx.send(Err(e));
                    }
                }
            })
            .context("Could not start the audio thread")?;

        let stop_streams = |stop_tx: &Sender<()>, th: JoinHandle<()>| {
            let _ = stop_tx.send(());
            let _ = th.join();
        };

        let info = match ready_rx.recv() {
            Ok(Ok(i)) => i,
            Ok(Err(e)) => {
                let _ = stream_thread.join();
                drop(wav);
                let _ = std::fs::remove_file(&cfg.wav_path);
                return Err(e);
            }
            Err(_) => {
                let _ = stream_thread.join();
                return Err(anyhow!("The audio thread stopped unexpectedly"));
            }
        };

        let built = (|| -> Result<(MonoResampler, Option<MonoResampler>)> {
            let m = MonoResampler::new(info.mic_rate)?;
            let s = match info.sys_rate {
                Some(r) => Some(MonoResampler::new(r)?),
                None => None,
            };
            Ok((m, s))
        })();
        let (mic_rs, sys_rs) = match built {
            Ok(v) => v,
            Err(e) => {
                stop_streams(&stop_tx, stream_thread);
                return Err(e);
            }
        };

        let shared = Arc::new(Shared {
            paused: AtomicBool::new(false),
            stop: AtomicBool::new(false),
            problem: Mutex::new(None),
        });
        let worker = Worker {
            shared: shared.clone(),
            tx,
            mic_buf,
            sys_buf: info.sys_rate.map(|_| sys_buf.clone()),
            sys_buf_all: sys_buf,
            sys_switch: switch_rx,
            mic_rs,
            sys_rs,
            mic16: Vec::new(),
            sys16: Vec::new(),
            wav,
            path: cfg.wav_path.clone(),
            write_error: None,
            dropped: 0,
            mic_empty_since: None,
            mic_lost_reported: false,
        };
        let worker = match std::thread::Builder::new()
            .name("sa-audio-mixer".into())
            .spawn(move || worker.run())
        {
            Ok(h) => h,
            Err(e) => {
                stop_streams(&stop_tx, stream_thread);
                return Err(anyhow!("Could not start the audio mixer: {e}"));
            }
        };

        log::info!(
            "audio capture started: mic \"{}\" @ {} Hz, system audio: {}",
            info.mic_name,
            info.mic_rate,
            info.sys_rate.map(|r| format!("{r} Hz")).unwrap_or_else(|| "off".into())
        );
        Ok(Capture {
            shared,
            mic_name: info.mic_name,
            stream_stop: Some(stop_tx),
            stream_thread: Some(stream_thread),
            worker: Some(worker),
            path: cfg.wav_path,
        })
    }

    pub fn pause(&self) {
        self.shared.paused.store(true, Ordering::SeqCst);
    }

    pub fn resume(&self) {
        self.shared.paused.store(false, Ordering::SeqCst);
    }

    /// Name of the microphone actually opened.
    pub fn mic_name(&self) -> String {
        self.mic_name.clone()
    }

    /// A handle another thread can poll for problems to show the user (write failure, mic lost/back).
    pub fn problem_feed(&self) -> ProblemFeed {
        ProblemFeed(self.shared.clone())
    }
}

/// See [`Capture::problem_feed`].
#[derive(Clone)]
pub struct ProblemFeed(Arc<Shared>);

impl ProblemFeed {
    /// The latest problem since the last call, if any.
    pub fn take(&self) -> Option<String> {
        self.0.problem.lock().unwrap_or_else(|p| p.into_inner()).take()
    }
}

impl Capture {

    pub fn stop(mut self) -> anyhow::Result<PathBuf> {
        self.shutdown()
    }

    fn shutdown(&mut self) -> Result<PathBuf> {
        if let Some(s) = self.stream_stop.take() {
            let _ = s.send(());
        }
        if let Some(t) = self.stream_thread.take() {
            let _ = t.join();
        }
        self.shared.stop.store(true, Ordering::SeqCst);
        match self.worker.take() {
            Some(w) => w
                .join()
                .map_err(|_| anyhow!("The audio mixer crashed"))?,
            None => Ok(self.path.clone()),
        }
    }
}

impl Drop for Capture {
    fn drop(&mut self) {
        if self.worker.is_some() {
            let _ = self.shutdown();
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn capture_is_send() {
        fn assert_send<T: Send>() {}
        assert_send::<Capture>();
    }

    #[test]
    fn wav_valid_after_flush() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("sub").join("t.wav");
        let mut sink = WavSink::create(&path).unwrap();
        let samples: Vec<f32> = (0..16_000).map(|i| (i as f32 * 0.05).sin() * 0.5).collect();
        sink.write(&samples).unwrap();
        sink.flush().unwrap();
        // Read while the writer is still open (as after a crash).
        let r = hound::WavReader::open(&path).unwrap();
        assert_eq!(r.spec().channels, 1);
        assert_eq!(r.spec().sample_rate, 16_000);
        assert_eq!(r.spec().bits_per_sample, 16);
        assert_eq!(r.duration(), 16_000);
        sink.finalize().unwrap();
        let r = hound::WavReader::open(&path).unwrap();
        assert_eq!(r.duration(), 16_000);
    }
}
