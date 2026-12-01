fn main() {
    // macOS: llama.cpp's Metal code uses Objective-C `@available` checks, which need
    // `__isPlatformVersionAtLeast` from clang's runtime library. Rust links with -nodefaultlibs,
    // so add that library explicitly (found via the Xcode toolchain on the build Mac).
    if std::env::var("CARGO_CFG_TARGET_OS").as_deref() == Ok("macos") {
        let dir = std::process::Command::new("xcrun")
            .args(["clang", "--print-runtime-dir"])
            .output()
            .ok()
            .filter(|o| o.status.success())
            .map(|o| String::from_utf8_lossy(&o.stdout).trim().to_string());
        match dir {
            Some(dir) if !dir.is_empty() => {
                println!("cargo:rustc-link-search=native={dir}");
                println!("cargo:rustc-link-lib=static=clang_rt.osx");
            }
            _ => println!("cargo:warning=could not find clang's runtime library; linking may fail"),
        }
    }
    tauri_build::build()
}
