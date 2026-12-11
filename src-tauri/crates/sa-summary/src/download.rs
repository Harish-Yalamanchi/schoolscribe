//! Downloads the summary models.
//!
//! - Gemma 4 E4B (the writing model) comes from SchoolScribe's own GitHub release `models-v2`, in three
//!   parts appended in order (GitHub release assets are limited to 2 GiB). They are unsloth's GGUF, unchanged
//!   (unsloth/gemma-4-E4B-it-GGUF at revision bfc15c38), so schools only need to reach GitHub.
//!
//! Everything goes into `<file>.installing`; only after the total size and the SHA-256 match is it
//! renamed to the real name, so a half-finished file never looks installed. A dropped connection
//! resumes with an HTTP Range request.

use std::io::Read;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, Ordering};
use std::time::{Duration, Instant};

use anyhow::{Context, bail};
use futures_util::StreamExt;
use serde::Serialize;
use tokio::io::AsyncWriteExt;

use crate::{MODEL_FILE, OLD_E2B_FILE};

pub const BASE_URL: &str = "https://github.com/Harish-Yalamanchi/CJC_Meeting/releases/download/models-v1";
const ATTEMPTS: u32 = 4;

/// One downloadable model: where its parts live and what the finished file must be.
pub struct ModelSpec {
    pub file: &'static str,
    pub base_url: &'static str,
    /// (suffix appended to `file` in the URL, size in bytes), appended in this order.
    pub parts: &'static [(&'static str, u64)],
    pub total: u64,
    pub sha256: &'static str,
    /// For messages: "summary model", "minutes model".
    pub label: &'static str,
}

/// Gemma 4 E4B (Apache 2.0) with its licence and a notice, never changed once published.
const GEMMA_URL: &str = "https://github.com/Harish-Yalamanchi/CJC_Meeting/releases/download/models-v2";

pub const GEMMA: ModelSpec = ModelSpec {
    file: MODEL_FILE,
    base_url: GEMMA_URL,
    parts: &[(".part1", 1_700_000_000), (".part2", 1_700_000_000), (".part3", 1_577_171_584)],
    total: 4_977_171_584,
    sha256: "85a896a047553e842f25297ee5b031d64ff30147d9c4af17b1e4b394cd1fab87",
    label: "summary model",
};

/// Size of the Gemma download (kept for the UI).
pub const TOTAL_BYTES: u64 = GEMMA.total;

#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct DownloadProgress {
    /// "downloading" | "checking"
    pub stage: String,
    pub downloaded: u64,
    pub total: u64,
}

fn target_path(app_data: &Path, spec: &ModelSpec) -> PathBuf {
    app_data.join("models").join("summary").join(spec.file)
}

fn installing_path(app_data: &Path, spec: &ModelSpec) -> PathBuf {
    target_path(app_data, spec).with_file_name(format!("{}.installing", spec.file))
}

/// Bytes of `spec` already downloaded into its `.installing` file (0 if none; capped at the total).
/// Lets first-start setup show how much is still to download when it resumes.
pub fn partial_bytes(app_data: &Path, spec: &ModelSpec) -> u64 {
    std::fs::metadata(installing_path(app_data, spec)).map(|m| m.len().min(spec.total)).unwrap_or(0)
}

/// Which part, and how far into it, a partial file of `len` bytes has reached.
fn resume_point(parts: &[(&str, u64)], len: u64) -> Option<(usize, u64)> {
    let mut start = 0;
    for (i, (_, size)) in parts.iter().enumerate() {
        if len < start + size {
            return Some((i, len - start));
        }
        start += size;
    }
    None // all parts complete
}

/// Downloads Gemma 4 E4B, then deletes the older E2B model if it is there.
pub async fn download_model(
    app_data: &Path,
    cancel: &AtomicBool,
    on_progress: impl Fn(DownloadProgress) + Send + Sync,
) -> anyhow::Result<()> {
    download(app_data, &GEMMA, cancel, on_progress).await?;
    remove_old_model(app_data);
    Ok(())
}

/// Frees the space of the 3.1 GB model earlier versions used, once the new one is installed.
pub fn remove_old_model(app_data: &Path) {
    let old = app_data.join("models").join("summary").join(OLD_E2B_FILE);
    if crate::model_path(app_data).is_file() && old.is_file() {
        match std::fs::remove_file(&old) {
            Ok(()) => log::info!("removed the old summary model {OLD_E2B_FILE}"),
            Err(e) => log::warn!("could not remove the old summary model: {e}"),
        }
    }
}

/// Downloads one model described by `spec` (no-op if it is already installed).
pub async fn download(
    app_data: &Path,
    spec: &ModelSpec,
    cancel: &AtomicBool,
    on_progress: impl Fn(DownloadProgress) + Send + Sync,
) -> anyhow::Result<()> {
    let target = target_path(app_data, spec);
    if target.is_file() {
        return Ok(());
    }
    let dir = target.parent().expect("model path has a folder").to_path_buf();
    tokio::fs::create_dir_all(&dir).await.context("Could not create the models folder")?;
    let tmp = installing_path(app_data, spec);
    let client = reqwest::Client::builder()
        .user_agent("SchoolScribe/0.6")
        .connect_timeout(Duration::from_secs(30))
        .read_timeout(Duration::from_secs(60))
        .build()?;

    let mut attempt = 0;
    loop {
        let have = tokio::fs::metadata(&tmp).await.map(|m| m.len()).unwrap_or(0);
        let Some((part, offset)) = resume_point(spec.parts, have) else { break };
        match fetch_part(&client, spec, &tmp, part, offset, have, cancel, &on_progress).await {
            Ok(()) => attempt = 0,
            Err(e) if cancel.load(Ordering::Relaxed) => return Err(e),
            Err(e) => {
                attempt += 1;
                log::warn!("{} download attempt {attempt} failed: {e:#}", spec.label);
                if attempt >= ATTEMPTS {
                    return Err(e.context(format!(
                        "The {} download kept failing. Check the internet connection and try again; it will continue where it stopped",
                        spec.label
                    )));
                }
                tokio::time::sleep(Duration::from_secs(3 * attempt as u64)).await;
            }
        }
    }

    on_progress(DownloadProgress { stage: "checking".into(), downloaded: spec.total, total: spec.total });
    let check = tmp.clone();
    let hash = tokio::task::spawn_blocking(move || sha256_hex(&check)).await??;
    if hash != spec.sha256 {
        let _ = tokio::fs::remove_file(&tmp).await;
        bail!("The downloaded {} is damaged (checksum mismatch). Please try again.", spec.label);
    }
    tokio::fs::rename(&tmp, &target).await.with_context(|| format!("Could not move the {} into place", spec.label))?;
    Ok(())
}

#[allow(clippy::too_many_arguments)]
async fn fetch_part(
    client: &reqwest::Client,
    spec: &ModelSpec,
    tmp: &Path,
    part: usize,
    offset: u64,
    before: u64,
    cancel: &AtomicBool,
    on_progress: &(impl Fn(DownloadProgress) + Send + Sync),
) -> anyhow::Result<()> {
    let (suffix, size) = spec.parts[part];
    let url = format!("{}/{}{suffix}", spec.base_url, spec.file);
    let mut req = client.get(&url);
    if offset > 0 {
        req = req.header(reqwest::header::RANGE, format!("bytes={offset}-"));
    }
    let resp = req.send().await.with_context(|| format!("Could not reach {url}"))?;
    let status = resp.status();
    if offset > 0 && status != reqwest::StatusCode::PARTIAL_CONTENT {
        // The server ignored the range: drop what we had of this part and start it again.
        truncate(tmp, before - offset).await?;
        bail!("the server did not resume the download (HTTP {status}); restarting this part");
    }
    if !status.is_success() {
        bail!("the download server answered HTTP {status}");
    }
    let mut file = tokio::fs::OpenOptions::new().create(true).append(true).open(tmp).await?;
    let mut done = before;
    let mut got = offset;
    let mut last = Instant::now();
    let mut stream = resp.bytes_stream();
    while let Some(chunk) = stream.next().await {
        if cancel.load(Ordering::Relaxed) {
            file.flush().await?;
            bail!("Download cancelled. It will continue from here next time.");
        }
        let chunk = chunk.context("the connection dropped")?;
        if got + chunk.len() as u64 > size {
            bail!("the server sent more data than expected for {}{suffix}", spec.file);
        }
        file.write_all(&chunk).await?;
        got += chunk.len() as u64;
        done += chunk.len() as u64;
        if last.elapsed() >= Duration::from_millis(250) {
            last = Instant::now();
            on_progress(DownloadProgress { stage: "downloading".into(), downloaded: done, total: spec.total });
        }
    }
    file.flush().await?;
    if got != size {
        bail!("{}{suffix} ended early ({got} of {size} bytes)", spec.file);
    }
    Ok(())
}

async fn truncate(path: &Path, len: u64) -> anyhow::Result<()> {
    let f = tokio::fs::OpenOptions::new().write(true).open(path).await?;
    f.set_len(len).await?;
    Ok(())
}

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

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn resume_points() {
        let parts: &[(&str, u64)] = &[(".part1", 1_600_000_000), (".part2", 1_506_738_272)];
        assert_eq!(resume_point(parts, 0), Some((0, 0)));
        assert_eq!(resume_point(parts, 1_599_999_999), Some((0, 1_599_999_999)));
        assert_eq!(resume_point(parts, 1_600_000_000), Some((1, 0)));
        assert_eq!(resume_point(parts, 1_600_000_010), Some((1, 10)));
        assert_eq!(resume_point(parts, 3_106_738_272), None);
        assert_eq!(resume_point(GEMMA.parts, GEMMA.total - 1), Some((2, 1_577_171_583)));
        assert!(GEMMA.parts.iter().all(|p| p.1 < 2 << 30), "GitHub limits release files to 2 GiB");
        assert_eq!(GEMMA.parts.iter().map(|p| p.1).sum::<u64>(), GEMMA.total);
        // Single-file model.
        let single: &[(&str, u64)] = &[("", 100)];
        assert_eq!(resume_point(single, 5), Some((0, 5)));
        assert_eq!(resume_point(single, 100), None);
    }

    #[test]
    fn partial_bytes_reads_installing_file() {
        let dir = std::env::temp_dir().join(format!("sa-summary-partial-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        assert_eq!(partial_bytes(&dir, &GEMMA), 0);
        let p = installing_path(&dir, &GEMMA);
        std::fs::create_dir_all(p.parent().unwrap()).unwrap();
        std::fs::write(&p, vec![0u8; 1234]).unwrap();
        assert_eq!(partial_bytes(&dir, &GEMMA), 1234);
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn specs_add_up() {
        assert_eq!(GEMMA.parts.iter().map(|p| p.1).sum::<u64>(), GEMMA.total);
        assert_eq!(GEMMA.sha256.len(), 64);
    }
}
