//! Downloads the models into <app_data>/models using the same code the app uses.
//! Usage: cargo run -p sa-stt --example download -- <app_data_dir>

fn main() -> anyhow::Result<()> {
    let dir = std::env::args().nth(1).expect("pass the app data dir");
    let dir = std::path::PathBuf::from(dir);
    let rt = tokio::runtime::Builder::new_current_thread().enable_all().build()?;
    let last = std::sync::Mutex::new(String::new());
    rt.block_on(sa_stt::models::download(&dir, |p| {
        let line = format!("{} {} MB / {} MB", p.stage, p.downloaded / 1_000_000, p.total / 1_000_000);
        let mut l = last.lock().unwrap();
        if *l != line {
            println!("{line}");
            *l = line;
        }
    }))?;
    let s = sa_stt::models::status(&dir);
    println!("installed: {} in {}", s.installed, s.models_dir);
    Ok(())
}
