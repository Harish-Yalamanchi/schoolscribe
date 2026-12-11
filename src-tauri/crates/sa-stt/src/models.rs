//! Model files: location, status, download.
//!
//! Layout under `<app_data>/models/`:
//!   parakeet-tdt-0.6b-v3-int8/{encoder.int8.onnx, decoder.int8.onnx, joiner.int8.onnx, tokens.txt}
//!   silero_vad.onnx

use std::io::Read;
use std::path::{Path, PathBuf};
use std::time::{Duration, Instant};

use anyhow::{Context, anyhow, bail};
use futures_util::StreamExt;
use serde::Serialize;
use tokio::io::AsyncWriteExt;

const SPEECH_URL: &str = "https://github.com/k2-fsa/sherpa-onnx/releases/download/asr-models/sherpa-onnx-nemo-parakeet-tdt-0.6b-v3-int8.tar.bz2";
const SPEECH_BYTES: u64 = 487_211_443;
const VAD_URL: &str = "https://github.com/k2-fsa/sherpa-onnx/releases/download/asr-models/silero_vad.onnx";
const VAD_BYTES: u64 = 643_854;

const SPEECH_DIR: &str = "parakeet-tdt-0.6b-v3-int8";
const VAD_FILE: &str = "silero_vad.onnx";
const SPEECH_FILES: [&str; 4] = [
    "encoder.int8.onnx",
    "decoder.int8.onnx",
    "joiner.int8.onnx",
    "tokens.txt",
];
const USER_AGENT: &str = "SchoolScribe/0.6";
const MAX_ATTEMPTS: u32 = 3;

#[derive(Debug, Clone)]
pub struct ModelPaths {
    pub encoder: PathBuf,
    pub decoder: PathBuf,
    pub joiner: PathBuf,
    pub tokens: PathBuf,
    pub vad: PathBuf,
}

#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct ModelStatus {
    pub installed: bool,
    pub models_dir: String,
    /// Approximate total download size in bytes (for the UI).
    pub download_bytes: u64,
}

#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct DownloadProgress {
    /// "speech" or "vad" (what is downloading now), or "extracting".
    pub stage: String,
    pub downloaded: u64,
    pub total: u64,
}

pub fn models_dir(app_data: &Path) -> PathBuf {
    app_data.join("models")
}

fn non_empty_file(p: &Path) -> bool {
    std::fs::metadata(p).map(|m| m.is_file() && m.len() > 0).unwrap_or(false)
}

fn speech_installed(dir: &Path) -> bool {
    SPEECH_FILES.iter().all(|f| non_empty_file(&dir.join(SPEECH_DIR).join(f)))
}

fn vad_installed(dir: &Path) -> bool {
    non_empty_file(&dir.join(VAD_FILE))
}

pub fn status(app_data: &Path) -> ModelStatus {
    let dir = models_dir(app_data);
    ModelStatus {
        installed: speech_installed(&dir) && vad_installed(&dir),
        models_dir: dir.to_string_lossy().into_owned(),
        download_bytes: SPEECH_BYTES + VAD_BYTES,
    }
}

/// Some(paths) when every file is present.
pub fn paths(app_data: &Path) -> Option<ModelPaths> {
    let dir = models_dir(app_data);
    if !(speech_installed(&dir) && vad_installed(&dir)) {
        return None;
    }
    let s = dir.join(SPEECH_DIR);
    Some(ModelPaths {
        encoder: s.join(SPEECH_FILES[0]),
        decoder: s.join(SPEECH_FILES[1]),
        joiner: s.join(SPEECH_FILES[2]),
        tokens: s.join(SPEECH_FILES[3]),
        vad: dir.join(VAD_FILE),
    })
}

/// Downloads whatever is missing. Writes to temporary names and only renames into place after the
/// size check and extraction succeed, so a cancelled/failed download never looks installed.
pub async fn download(
    app_data: &Path,
    on_progress: impl Fn(DownloadProgress) + Send + Sync,
) -> anyhow::Result<()> {
    let dir = models_dir(app_data);
    tokio::fs::create_dir_all(&dir)
        .await
        .with_context(|| format!("could not create the models folder {}", dir.display()))?;
    let client = reqwest::Client::builder()
        .user_agent(USER_AGENT)
        .connect_timeout(Duration::from_secs(30))
        .read_timeout(Duration::from_secs(60))
        .build()
        .context("could not set up the network client")?;

    if !vad_installed(&dir) {
        let part = dir.join(format!("{VAD_FILE}.part"));
        let result = download_file(&client, VAD_URL, &part, VAD_BYTES, &|d, t| {
            on_progress(DownloadProgress { stage: "vad".into(), downloaded: d, total: t })
        })
        .await;
        if let Err(e) = result {
            let _ = tokio::fs::remove_file(&part).await;
            return Err(e.context("downloading the voice-activity model failed"));
        }
        tokio::fs::rename(&part, dir.join(VAD_FILE))
            .await
            .context("could not move the voice-activity model into place")?;
        let vad_dir = dir.clone();
        tokio::task::spawn_blocking(move || verify_hashes(&vad_dir, &[VAD_SHA256]))
            .await
            .map_err(|e| anyhow!("checking the voice-activity model failed: {e}"))??;
    }

    if !speech_installed(&dir) {
        let archive = dir.join("parakeet-tdt-0.6b-v3-int8.tar.bz2.part");
        let result = download_file(&client, SPEECH_URL, &archive, SPEECH_BYTES, &|d, t| {
            on_progress(DownloadProgress { stage: "speech".into(), downloaded: d, total: t })
        })
        .await;
        if let Err(e) = result {
            let _ = tokio::fs::remove_file(&archive).await;
            return Err(e.context("downloading the speech model failed"));
        }
        on_progress(DownloadProgress { stage: "extracting".into(), downloaded: 0, total: 1 });
        let (a, d) = (archive.clone(), dir.clone());
        let extracted = tokio::task::spawn_blocking(move || install_archive(&a, &d))
            .await
            .map_err(|e| anyhow!("extraction task failed: {e}"))
            .and_then(|r| r);
        let _ = tokio::fs::remove_file(&archive).await;
        extracted.context("unpacking the speech model failed")?;
        let speech_dir = dir.join(SPEECH_DIR);
        tokio::task::spawn_blocking(move || verify_hashes(&speech_dir, &SPEECH_SHA256))
            .await
            .map_err(|e| anyhow!("checking the speech model failed: {e}"))??;
        on_progress(DownloadProgress { stage: "extracting".into(), downloaded: 1, total: 1 });
    }
    Ok(())
}

/// Extracts the archive into a temp dir inside `models_dir`, then moves the four files into place.
fn install_archive(archive: &Path, models_dir: &Path) -> anyhow::Result<()> {
    let tmp = models_dir.join(".extract-tmp");
    let _ = std::fs::remove_dir_all(&tmp);
    std::fs::create_dir_all(&tmp)?;
    let result = (|| -> anyhow::Result<()> {
        let f = std::fs::File::open(archive).context("could not open the downloaded archive")?;
        extract_needed(f, &tmp)?;
        let final_dir = models_dir.join(SPEECH_DIR);
        std::fs::create_dir_all(&final_dir)?;
        for name in SPEECH_FILES {
            let dest = final_dir.join(name);
            let _ = std::fs::remove_file(&dest);
            std::fs::rename(tmp.join(name), &dest)
                .with_context(|| format!("could not move {name} into place"))?;
        }
        Ok(())
    })();
    let _ = std::fs::remove_dir_all(&tmp);
    result
}

/// Reads a tar.bz2 stream and writes only the needed model files (flat, by file name) into
/// `out_dir`; `test_wavs` and everything else are skipped. Fails if a needed file is missing or empty.
fn extract_needed<R: Read>(reader: R, out_dir: &Path) -> anyhow::Result<()> {
    let mut tar = tar::Archive::new(bzip2::read::BzDecoder::new(reader));
    let mut found = [false; 4];
    for entry in tar.entries().context("the archive is not readable")? {
        let mut entry = entry.context("the archive is damaged")?;
        if !entry.header().entry_type().is_file() {
            continue;
        }
        let path = entry.path()?.into_owned();
        if path.components().any(|c| c.as_os_str() == "test_wavs") {
            continue;
        }
        let Some(name) = path.file_name().and_then(|n| n.to_str()) else { continue };
        let Some(idx) = SPEECH_FILES.iter().position(|f| *f == name) else { continue };
        let mut out = std::fs::File::create(out_dir.join(name))?;
        let n = std::io::copy(&mut entry, &mut out)?;
        if n == 0 {
            bail!("{name} in the archive is empty");
        }
        found[idx] = true;
    }
    for (i, ok) in found.iter().enumerate() {
        if !ok {
            bail!("{} was not found in the archive", SPEECH_FILES[i]);
        }
    }
    Ok(())
}

/// Downloads the 101 MB speaker model (for "who spoke") if it isn't there yet, then removes the
/// one used before 0.10.0.
pub async fn download_speaker_model(
    app_data: &Path,
    on_progress: impl Fn(DownloadProgress) + Send + Sync,
) -> anyhow::Result<()> {
    use crate::speakers::{OLD_SPEAKER_MODEL_FILE, SPEAKER_MODEL_BYTES, SPEAKER_MODEL_FILE, SPEAKER_MODEL_SHA256, SPEAKER_MODEL_URL};
    let dir = models_dir(app_data);
    if non_empty_file(&dir.join(SPEAKER_MODEL_FILE)) {
        let _ = std::fs::remove_file(dir.join(OLD_SPEAKER_MODEL_FILE));
        return Ok(());
    }
    tokio::fs::create_dir_all(&dir).await?;
    let client = reqwest::Client::builder()
        .user_agent(USER_AGENT)
        .connect_timeout(Duration::from_secs(30))
        .read_timeout(Duration::from_secs(60))
        .build()?;
    let part = dir.join(format!("{SPEAKER_MODEL_FILE}.part"));
    let result = download_file(&client, SPEAKER_MODEL_URL, &part, SPEAKER_MODEL_BYTES, &|d, t| {
        on_progress(DownloadProgress { stage: "speaker".into(), downloaded: d, total: t })
    })
    .await;
    if let Err(e) = result {
        let _ = tokio::fs::remove_file(&part).await;
        return Err(e.context("downloading the speaker model failed"));
    }
    tokio::fs::rename(&part, dir.join(SPEAKER_MODEL_FILE)).await?;
    let check = dir.clone();
    tokio::task::spawn_blocking(move || verify_hashes(&check, &[(SPEAKER_MODEL_FILE, SPEAKER_MODEL_SHA256)]))
        .await
        .map_err(|e| anyhow!("checking the speaker model failed: {e}"))??;
    let _ = tokio::fs::remove_file(dir.join(OLD_SPEAKER_MODEL_FILE)).await;
    Ok(())
}

/// SHA-256 of each installed file (sherpa-onnx `asr-models` release, checked 27 Nov 2026).
const SPEECH_SHA256: [(&str, &str); 4] = [
    ("encoder.int8.onnx", "1afbe69c1ffdabee94755f42e4daf1d93549131a3da11356bda84fcef0f2c479"),
    ("decoder.int8.onnx", "0222a86147299d4dee90edf95b6d13827edb42ad8b7c9cf0b2582f030937c0b5"),
    ("joiner.int8.onnx", "cbd02f3696e9944970111fb439d9c3fd365a80374565f13f2b9c7007d253fc98"),
    ("tokens.txt", "d58544679ea4bc6ac563d1f545eb7d474bd6cfa467f0a6e2c1dc1c7d37e3c35d"),
];
const VAD_SHA256: (&str, &str) = (VAD_FILE, "9e2449e1087496d8d4caba907f23e0bd3f78d91fa552479bb9c23ac09cbb1fd6");

fn sha256_hex(path: &Path) -> anyhow::Result<String> {
    use sha2::{Digest, Sha256};
    let mut f = std::fs::File::open(path)?;
    let mut h = Sha256::new();
    let mut buf = vec![0u8; 1 << 20];
    loop {
        let n = f.read(&mut buf)?;
        if n == 0 {
            break;
        }
        h.update(&buf[..n]);
    }
    Ok(h.finalize().iter().map(|b| format!("{b:02x}")).collect())
}

/// Checks the files in `dir`; deletes any that don't match so they are downloaded again.
fn verify_hashes(dir: &Path, expected: &[(&str, &str)]) -> anyhow::Result<()> {
    for (name, want) in expected {
        let p = dir.join(name);
        let got = sha256_hex(&p).with_context(|| format!("could not read {name}"))?;
        if got != *want {
            let _ = std::fs::remove_file(&p);
            bail!("{name} is damaged or not the expected file (checksum mismatch); please download again");
        }
    }
    Ok(())
}

/// Pure check used after a download finishes.
fn verify_size(actual: u64, expected: u64) -> anyhow::Result<()> {
    if actual != expected {
        bail!("the download is incomplete or damaged ({actual} bytes, expected {expected})");
    }
    Ok(())
}

/// Decides what to do with an existing partial file: Some(offset to resume from) or None to start over.
fn resume_offset(existing: u64, expected: u64) -> Option<u64> {
    (existing > 0 && existing <= expected).then_some(existing)
}

/// Downloads `url` to `part` (a `.part` file), resuming with Range when possible, retrying up to
/// 3 times, and verifying the exact size. Leaves the verified file at `part`. `progress(done, total)`
/// is throttled to about 4 calls per second (plus a final one).
async fn download_file(
    client: &reqwest::Client,
    url: &str,
    part: &Path,
    expected: u64,
    progress: &(dyn Fn(u64, u64) + Send + Sync),
) -> anyhow::Result<()> {
    let mut last_err = anyhow!("download failed");
    for attempt in 1..=MAX_ATTEMPTS {
        match try_download(client, url, part, expected, progress).await {
            Ok(()) => return Ok(()),
            Err(e) => {
                log::warn!("download attempt {attempt}/{MAX_ATTEMPTS} of {url} failed: {e:#}");
                last_err = e;
                if attempt < MAX_ATTEMPTS {
                    tokio::time::sleep(Duration::from_millis(1500 * attempt as u64)).await;
                }
            }
        }
    }
    Err(last_err.context(format!("gave up after {MAX_ATTEMPTS} attempts; check the internet connection")))
}

async fn try_download(
    client: &reqwest::Client,
    url: &str,
    part: &Path,
    expected: u64,
    progress: &(dyn Fn(u64, u64) + Send + Sync),
) -> anyhow::Result<()> {
    let existing = tokio::fs::metadata(part).await.map(|m| m.len()).unwrap_or(0);
    let mut offset = match resume_offset(existing, expected) {
        Some(o) => o,
        None => {
            let _ = tokio::fs::remove_file(part).await;
            0
        }
    };
    if offset == expected {
        return verify_size(offset, expected);
    }

    let mut req = client.get(url);
    if offset > 0 {
        req = req.header(reqwest::header::RANGE, format!("bytes={offset}-"));
    }
    let resp = req.send().await.context("could not reach the download server")?;
    let status = resp.status();
    let mut file = if offset > 0 && status == reqwest::StatusCode::PARTIAL_CONTENT {
        tokio::fs::OpenOptions::new().append(true).open(part).await?
    } else if status.is_success() {
        // Server ignored the Range header (or fresh start): begin again from zero.
        offset = 0;
        tokio::fs::File::create(part).await?
    } else {
        bail!("the download server answered with HTTP {status}");
    };

    let mut done = offset;
    let mut last_emit = Instant::now() - Duration::from_secs(1);
    let mut stream = resp.bytes_stream();
    while let Some(chunk) = stream.next().await {
        let chunk = chunk.context("the connection was interrupted")?;
        file.write_all(&chunk).await?;
        done += chunk.len() as u64;
        if last_emit.elapsed() >= Duration::from_millis(250) {
            progress(done.min(expected), expected);
            last_emit = Instant::now();
        }
    }
    file.flush().await?;
    drop(file);
    progress(done.min(expected), expected);
    if done != expected {
        // Keep the partial for resume only if it is a plain short read; otherwise start clean.
        if done > expected {
            let _ = tokio::fs::remove_file(part).await;
        }
        verify_size(done, expected)?;
    }
    let on_disk = tokio::fs::metadata(part).await?.len();
    verify_size(on_disk, expected)
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::io::{Read, Write};
    use std::net::TcpListener;
    use std::sync::Arc;
    use std::sync::atomic::{AtomicUsize, Ordering};

    fn touch(p: &Path, bytes: &[u8]) {
        std::fs::create_dir_all(p.parent().unwrap()).unwrap();
        std::fs::write(p, bytes).unwrap();
    }

    fn install_all(app: &Path) {
        let d = models_dir(app);
        for f in SPEECH_FILES {
            touch(&d.join(SPEECH_DIR).join(f), b"x");
        }
        touch(&d.join(VAD_FILE), b"x");
    }

    #[test]
    fn status_and_paths_empty_then_installed() {
        let tmp = tempfile::tempdir().unwrap();
        let s = status(tmp.path());
        assert!(!s.installed);
        assert_eq!(s.download_bytes, SPEECH_BYTES + VAD_BYTES);
        assert!(paths(tmp.path()).is_none());
        install_all(tmp.path());
        assert!(status(tmp.path()).installed);
        let p = paths(tmp.path()).unwrap();
        assert!(p.encoder.ends_with("parakeet-tdt-0.6b-v3-int8/encoder.int8.onnx") || p.encoder.ends_with("parakeet-tdt-0.6b-v3-int8\\encoder.int8.onnx"));
        assert!(p.vad.ends_with("silero_vad.onnx"));
    }

    #[test]
    fn empty_or_missing_file_means_not_installed() {
        let tmp = tempfile::tempdir().unwrap();
        install_all(tmp.path());
        let d = models_dir(tmp.path());
        touch(&d.join(SPEECH_DIR).join("joiner.int8.onnx"), b"");
        assert!(!status(tmp.path()).installed);
        assert!(paths(tmp.path()).is_none());
        touch(&d.join(SPEECH_DIR).join("joiner.int8.onnx"), b"x");
        std::fs::remove_file(d.join(VAD_FILE)).unwrap();
        assert!(paths(tmp.path()).is_none());
    }

    #[test]
    fn size_and_resume_logic() {
        assert!(verify_size(10, 10).is_ok());
        assert!(verify_size(9, 10).is_err());
        assert!(verify_size(11, 10).is_err());
        assert_eq!(resume_offset(0, 10), None);
        assert_eq!(resume_offset(5, 10), Some(5));
        assert_eq!(resume_offset(10, 10), Some(10));
        assert_eq!(resume_offset(11, 10), None);
    }

    fn make_archive(entries: &[(&str, &[u8])]) -> Vec<u8> {
        let enc = bzip2::write::BzEncoder::new(Vec::new(), bzip2::Compression::fast());
        let mut b = tar::Builder::new(enc);
        for (name, data) in entries {
            let mut h = tar::Header::new_gnu();
            h.set_size(data.len() as u64);
            h.set_mode(0o644);
            h.set_cksum();
            b.append_data(&mut h, name, *data).unwrap();
        }
        b.into_inner().unwrap().finish().unwrap()
    }

    #[test]
    fn extract_picks_four_files_and_skips_test_wavs() {
        let root = "sherpa-onnx-nemo-parakeet-tdt-0.6b-v3-int8";
        let names = [
            format!("{root}/encoder.int8.onnx"),
            format!("{root}/decoder.int8.onnx"),
            format!("{root}/joiner.int8.onnx"),
            format!("{root}/tokens.txt"),
            format!("{root}/test_wavs/tokens.txt"),
            format!("{root}/README.md"),
        ];
        let entries: Vec<(&str, &[u8])> = names.iter().map(|n| (n.as_str(), n.as_bytes())).collect();
        let data = make_archive(&entries);
        let out = tempfile::tempdir().unwrap();
        extract_needed(&data[..], out.path()).unwrap();
        let mut got: Vec<String> = std::fs::read_dir(out.path())
            .unwrap()
            .map(|e| e.unwrap().file_name().to_string_lossy().into_owned())
            .collect();
        got.sort();
        assert_eq!(got, ["decoder.int8.onnx", "encoder.int8.onnx", "joiner.int8.onnx", "tokens.txt"]);
        // the tokens.txt written is the real one, not the test_wavs decoy
        let t = std::fs::read_to_string(out.path().join("tokens.txt")).unwrap();
        assert_eq!(t, format!("{root}/tokens.txt"));
    }

    #[test]
    fn extract_fails_when_file_missing() {
        let data = make_archive(&[("r/encoder.int8.onnx", b"abc")]);
        let out = tempfile::tempdir().unwrap();
        assert!(extract_needed(&data[..], out.path()).is_err());
    }

    #[test]
    fn install_archive_moves_files_and_cleans_up() {
        let names = ["encoder.int8.onnx", "decoder.int8.onnx", "joiner.int8.onnx", "tokens.txt"];
        let entries: Vec<(String, &[u8])> = names.iter().map(|n| (format!("r/{n}"), &b"data"[..])).collect();
        let refs: Vec<(&str, &[u8])> = entries.iter().map(|(n, d)| (n.as_str(), *d)).collect();
        let data = make_archive(&refs);
        let tmp = tempfile::tempdir().unwrap();
        let dir = models_dir(tmp.path());
        std::fs::create_dir_all(&dir).unwrap();
        let archive = dir.join("a.tar.bz2.part");
        std::fs::write(&archive, data).unwrap();
        install_archive(&archive, &dir).unwrap();
        assert!(speech_installed(&dir));
        assert!(!dir.join(".extract-tmp").exists());
    }

    /// Minimal HTTP server: serves `body`; honours `Range: bytes=N-`. When `cut_first` is set the
    /// first non-range response is cut short to simulate a dropped connection.
    fn serve(body: Vec<u8>, honour_range: bool, cut_first: bool) -> (String, Arc<AtomicUsize>) {
        let listener = TcpListener::bind("127.0.0.1:0").unwrap();
        let url = format!("http://{}/f", listener.local_addr().unwrap());
        let hits = Arc::new(AtomicUsize::new(0));
        let h = hits.clone();
        std::thread::spawn(move || {
            for stream in listener.incoming() {
                let Ok(mut s) = stream else { break };
                let mut buf = [0u8; 4096];
                let n = s.read(&mut buf).unwrap_or(0);
                let req = String::from_utf8_lossy(&buf[..n]).to_string();
                let hit = h.fetch_add(1, Ordering::SeqCst);
                let start = req
                    .lines()
                    .find_map(|l| l.to_ascii_lowercase().strip_prefix("range: bytes=").map(|r| r.trim_end_matches('-').parse::<usize>().unwrap_or(0)))
                    .filter(|_| honour_range);
                let (status, slice, extra) = match start {
                    Some(o) => ("206 Partial Content", &body[o..], format!("Content-Range: bytes {o}-{}/{}\r\n", body.len() - 1, body.len())),
                    None => ("200 OK", &body[..], String::new()),
                };
                let head = format!("HTTP/1.1 {status}\r\nContent-Length: {}\r\n{extra}Connection: close\r\n\r\n", slice.len());
                let _ = s.write_all(head.as_bytes());
                if cut_first && hit == 0 {
                    let _ = s.write_all(&slice[..slice.len() / 2]);
                } else {
                    let _ = s.write_all(slice);
                }
                let _ = s.flush();
            }
        });
        (url, hits)
    }

    fn test_client() -> reqwest::Client {
        reqwest::Client::builder().no_proxy().build().unwrap()
    }

    #[tokio::test]
    async fn download_file_resumes_after_cut() {
        let body: Vec<u8> = (0..20_000u32).map(|i| (i % 251) as u8).collect();
        let (url, hits) = serve(body.clone(), true, true);
        let tmp = tempfile::tempdir().unwrap();
        let part = tmp.path().join("f.part");
        download_file(&test_client(), &url, &part, body.len() as u64, &|_, _| {}).await.unwrap();
        assert_eq!(std::fs::read(&part).unwrap(), body);
        assert!(hits.load(Ordering::SeqCst) >= 2);
    }

    #[tokio::test]
    async fn download_file_wrong_size_fails() {
        let body = vec![7u8; 1000];
        let (url, _) = serve(body, false, false);
        let tmp = tempfile::tempdir().unwrap();
        let part = tmp.path().join("f.part");
        let err = download_file(&test_client(), &url, &part, 999, &|_, _| {}).await;
        assert!(err.is_err());
    }

    #[tokio::test]
    async fn download_file_progress_reports_final() {
        let body = vec![1u8; 5000];
        let (url, _) = serve(body, false, false);
        let tmp = tempfile::tempdir().unwrap();
        let part = tmp.path().join("f.part");
        let last = std::sync::Mutex::new((0u64, 0u64));
        download_file(&test_client(), &url, &part, 5000, &|d, t| *last.lock().unwrap() = (d, t)).await.unwrap();
        assert_eq!(*last.lock().unwrap(), (5000, 5000));
    }
}
