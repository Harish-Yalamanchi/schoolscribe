//! Downloads the summary model from the owner's GitHub release.
//!
//! GitHub release assets are limited to 2 GiB, so the 3.1 GB GGUF is stored as two parts that are
//! appended in order. Everything goes into `<file>.installing`; only after the total size and the
//! SHA-256 match is it renamed to the real name, so a half-finished file never looks installed.
//! A dropped connection resumes with an HTTP Range request.

use std::io::Read;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, Ordering};
use std::time::{Duration, Instant};

use anyhow::{Context, bail};
use futures_util::StreamExt;
use serde::Serialize;
use tokio::io::AsyncWriteExt;

use crate::{MODEL_FILE, model_path};

pub const BASE_URL: &str = "https://github.com/Harish-Yalamanchi/CJC_Meeting/releases/download/models-v1";
/// (asset suffix, size in bytes), appended in this order.
const PARTS: [(&str, u64); 2] = [(".part1", 1_600_000_000), (".part2", 1_506_738_272)];
pub const TOTAL_BYTES: u64 = 3_106_738_272;
const SHA256: &str = "740185b21d22ceb83a11c3aa62ad5842ef32c70f6096d756bbee85a1e4ec34b8";
const ATTEMPTS: u32 = 4;

#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct DownloadProgress {
    /// "downloading" | "checking"
    pub stage: String,
    pub downloaded: u64,
    pub total: u64,
}

fn installing_path(app_data: &Path) -> PathBuf {
    model_path(app_data).with_file_name(format!("{MODEL_FILE}.installing"))
}

/// Which part, and how far into it, a partial file of `len` bytes has reached.
fn resume_point(len: u64) -> Option<(usize, u64)> {
    let mut start = 0;
    for (i, (_, size)) in PARTS.iter().enumerate() {
        if len < start + size {
            return Some((i, len - start));
        }
        start += size;
    }
    None // all parts complete
}

pub async fn download_model(
    app_data: &Path,
    cancel: &AtomicBool,
    on_progress: impl Fn(DownloadProgress) + Send + Sync,
) -> anyhow::Result<()> {
    let target = model_path(app_data);
    if target.is_file() {
        return Ok(());
    }
    let dir = target.parent().expect("model path has a folder").to_path_buf();
    tokio::fs::create_dir_all(&dir).await.context("Could not create the models folder")?;
    let tmp = installing_path(app_data);
    let client = reqwest::Client::builder()
        .user_agent("SchoolScribe/0.5")
        .connect_timeout(Duration::from_secs(30))
        .read_timeout(Duration::from_secs(60))
        .build()?;

    let mut attempt = 0;
    loop {
        let have = tokio::fs::metadata(&tmp).await.map(|m| m.len()).unwrap_or(0);
        let Some((part, offset)) = resume_point(have) else { break };
        match fetch_part(&client, &tmp, part, offset, have, cancel, &on_progress).await {
            Ok(()) => attempt = 0,
            Err(e) if cancel.load(Ordering::Relaxed) => return Err(e),
            Err(e) => {
                attempt += 1;
                log::warn!("summary model download attempt {attempt} failed: {e:#}");
                if attempt >= ATTEMPTS {
                    return Err(e.context("The summary model download kept failing. Check the internet connection and try again; it will continue where it stopped"));
                }
                tokio::time::sleep(Duration::from_secs(3 * attempt as u64)).await;
            }
        }
    }

    on_progress(DownloadProgress { stage: "checking".into(), downloaded: TOTAL_BYTES, total: TOTAL_BYTES });
    let check = tmp.clone();
    let hash = tokio::task::spawn_blocking(move || sha256_hex(&check)).await??;
    if hash != SHA256 {
        let _ = tokio::fs::remove_file(&tmp).await;
        bail!("The downloaded summary model is damaged (checksum mismatch). Please download it again.");
    }
    tokio::fs::rename(&tmp, &target).await.context("Could not move the summary model into place")?;
    Ok(())
}

async fn fetch_part(
    client: &reqwest::Client,
    tmp: &Path,
    part: usize,
    offset: u64,
    before: u64,
    cancel: &AtomicBool,
    on_progress: &(impl Fn(DownloadProgress) + Send + Sync),
) -> anyhow::Result<()> {
    let (suffix, size) = PARTS[part];
    let url = format!("{BASE_URL}/{MODEL_FILE}{suffix}");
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
            bail!("the server sent more data than expected for {suffix}");
        }
        file.write_all(&chunk).await?;
        got += chunk.len() as u64;
        done += chunk.len() as u64;
        if last.elapsed() >= Duration::from_millis(250) {
            last = Instant::now();
            on_progress(DownloadProgress { stage: "downloading".into(), downloaded: done, total: TOTAL_BYTES });
        }
    }
    file.flush().await?;
    if got != size {
        bail!("{suffix} ended early ({got} of {size} bytes)");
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
        assert_eq!(resume_point(0), Some((0, 0)));
        assert_eq!(resume_point(1_599_999_999), Some((0, 1_599_999_999)));
        assert_eq!(resume_point(1_600_000_000), Some((1, 0)));
        assert_eq!(resume_point(1_600_000_010), Some((1, 10)));
        assert_eq!(resume_point(TOTAL_BYTES), None);
        assert_eq!(PARTS.iter().map(|p| p.1).sum::<u64>(), TOTAL_BYTES);
    }
}
