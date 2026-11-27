//! Downloads the summary model with the app's own code.
//! Usage: cargo run -p sa-summary --example download -- <app_data_dir>

fn main() -> anyhow::Result<()> {
    let dir = std::path::PathBuf::from(std::env::args().nth(1).expect("pass the app data dir"));
    let rt = tokio::runtime::Builder::new_current_thread().enable_all().build()?;
    let cancel = std::sync::atomic::AtomicBool::new(false);
    let t = std::time::Instant::now();
    rt.block_on(sa_summary::download::download_model(&dir, &cancel, |p| {
        println!("{} {} / {} MB", p.stage, p.downloaded / 1_000_000, p.total / 1_000_000)
    }))?;
    println!("installed {} in {:.1}s", sa_summary::model_path(&dir).display(), t.elapsed().as_secs_f32());
    Ok(())
}
