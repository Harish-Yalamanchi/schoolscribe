//! Live check: prints what the detector sees every second, for N seconds (default 20).
//! `cargo run -p sa-detect --example scan -- 20`
fn main() {
    let secs: u64 = std::env::args().nth(1).and_then(|s| s.parse().ok()).unwrap_or(20);
    let mut src = sa_detect::platform_source();
    let mut tracker = sa_detect::Tracker::default();
    for i in 0..secs {
        let t = std::time::Instant::now();
        let scan = src.scan();
        let took = t.elapsed();
        println!("[{i:>3}s] {:?} ({:.1} ms)", scan, took.as_secs_f64() * 1000.0);
        for h in tracker.update(scan, false) {
            println!("       hint: {h:?}");
        }
        std::thread::sleep(std::time::Duration::from_secs(1));
    }
    println!("status: {:?}", tracker.status());
}
