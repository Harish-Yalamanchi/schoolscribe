//! Records 5 s (mic + system audio) to a temp WAV and prints RMS stats.
use sa_audio::{Capture, CaptureConfig};

fn main() -> anyhow::Result<()> {
    for d in sa_audio::list_microphones()? {
        println!("mic: {:?}", d);
    }
    let path = std::env::temp_dir().join("sa-audio-record5s.wav");
    let (tx, rx) = crossbeam_channel::unbounded();
    let cap = Capture::start(
        CaptureConfig { mic_name: None, capture_system: true, wav_path: path },
        tx,
    )?;
    println!("opened mic: {}", cap.mic_name());
    let t = std::thread::spawn(move || {
        let (mut n, mut chunks, mut mic_max, mut sys_max) = (0usize, 0usize, 0f32, 0f32);
        let (mut mic_sq, mut sys_sq) = (0f64, 0f64);
        for c in rx.iter() {
            n += c.samples.len();
            chunks += 1;
            mic_max = mic_max.max(c.mic_rms);
            sys_max = sys_max.max(c.system_rms);
            mic_sq += (c.mic_rms as f64).powi(2);
            sys_sq += (c.system_rms as f64).powi(2);
        }
        let k = chunks.max(1) as f64;
        println!(
            "chunks={chunks} samples={n} ({:.2}s) mic_rms avg={:.5} max={:.5} | system_rms avg={:.5} max={:.5}",
            n as f32 / 16000.0,
            (mic_sq / k).sqrt(),
            mic_max,
            (sys_sq / k).sqrt(),
            sys_max
        );
    });
    std::thread::sleep(std::time::Duration::from_secs(5));
    let p = cap.stop()?;
    t.join().unwrap();
    let r = hound::WavReader::open(&p)?;
    println!("wav: {} ({} samples, {:?})", p.display(), r.duration(), r.spec());
    Ok(())
}
