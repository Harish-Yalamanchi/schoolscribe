//! "No analytics or telemetry" made checkable: this test fails if the source gains a network
//! address that isn't a model download (or the one fixed update address), if a crate other than
//! the two model downloaders (and the app itself, for the signed-update plugin only) pulls in an
//! HTTP client, or if the web view's CSP allows connecting anywhere but the app itself.
//! Run: `cargo test -p schoolscribe privacy`.

use std::path::{Path, PathBuf};

/// Every address SchoolScribe may contact. All are one-off model downloads started by the user.
const ALLOWED_URL_PREFIXES: &[&str] = &[
    "https://github.com/k2-fsa/sherpa-onnx/releases/download/",
    "https://github.com/Harish-Yalamanchi/CJC_Meeting/releases/download/",
    "http://{}/", // test-only local server in sa-stt's download tests
];

/// The automatic-update address: the one exact URL (not a prefix), allowed only in updater.rs
/// (its config test) and as the updater endpoint in tauri.conf.json.
const UPDATE_URL: &str = "https://github.com/Harish-Yalamanchi/schoolscribe/releases/latest/download/latest.json";

/// Crates allowed to depend on an HTTP client (they download models, nothing else).
const NETWORK_CRATES: &[&str] = &["sa-stt", "sa-summary"];
/// Single (crate, client) exceptions: the app may use Tauri's official updater plugin, nothing else.
const ALLOWED_CLIENT_DEPS: &[(&str, &str)] = &[("schoolscribe", "tauri-plugin-updater")];
const HTTP_CLIENTS: &[&str] = &["reqwest", "ureq", "hyper", "isahc", "surf", "attohttpc", "tauri-plugin-http", "tauri-plugin-updater"];

fn root() -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR")).to_path_buf()
}

fn files(dir: &Path, exts: &[&str], out: &mut Vec<PathBuf>) {
    let Ok(rd) = std::fs::read_dir(dir) else { return };
    for e in rd.flatten() {
        let p = e.path();
        if p.is_dir() {
            files(&p, exts, out);
        } else if p.extension().and_then(|x| x.to_str()).is_some_and(|x| exts.contains(&x)) {
            out.push(p);
        }
    }
}

fn urls(text: &str) -> Vec<String> {
    let mut out = Vec::new();
    for scheme in ["https://", "http://", "wss://", "ws://"] {
        let mut rest = text;
        while let Some(i) = rest.find(scheme) {
            let tail = &rest[i..];
            let end = tail.find(|c: char| c == '"' || c == '\'' || c == '`' || c == ')' || c.is_whitespace()).unwrap_or(tail.len());
            out.push(tail[..end].to_string());
            rest = &tail[scheme.len()..];
        }
    }
    out
}

#[test]
fn privacy_only_model_download_addresses_in_source() {
    let r = root();
    let mut list = Vec::new();
    files(&r.join("src"), &["rs"], &mut list);
    files(&r.join("crates"), &["rs"], &mut list);
    files(&r.join("../src"), &["ts", "tsx"], &mut list);
    assert!(list.len() > 20, "source files not found from {}", r.display());
    let mut bad = Vec::new();
    for f in &list {
        if f.ends_with("privacy_check.rs") {
            continue;
        }
        let text = std::fs::read_to_string(f).unwrap();
        for u in urls(&text) {
            if u == UPDATE_URL && f.ends_with("updater.rs") {
                continue;
            }
            if !ALLOWED_URL_PREFIXES.iter().any(|p| u.starts_with(p)) {
                bad.push(format!("{}: {u}", f.display()));
            }
        }
    }
    assert!(bad.is_empty(), "unexpected network addresses:\n{}", bad.join("\n"));
}

#[test]
fn privacy_only_model_downloaders_have_an_http_client() {
    let r = root();
    let mut manifests = vec![(String::from("schoolscribe"), r.join("Cargo.toml"))];
    for e in std::fs::read_dir(r.join("crates")).unwrap().flatten() {
        manifests.push((e.file_name().to_string_lossy().into_owned(), e.path().join("Cargo.toml")));
    }
    let pkg = std::fs::read_to_string(r.join("../package.json")).unwrap();
    for c in HTTP_CLIENTS {
        assert!(!pkg.contains(&format!("\"{c}")), "package.json must not use {c}");
    }
    for (name, path) in manifests {
        let text = std::fs::read_to_string(&path).unwrap();
        for c in HTTP_CLIENTS {
            let uses = text.lines().any(|l| l.trim_start().starts_with(&format!("{c} ")) || l.trim_start().starts_with(&format!("{c}=")));
            if uses {
                assert!(
                    NETWORK_CRATES.contains(&name.as_str()) || ALLOWED_CLIENT_DEPS.contains(&(name.as_str(), *c)),
                    "{name} must not depend on {c}"
                );
            }
        }
    }
}

/// Packages in Cargo.lock (direct or transitive) that depend on an HTTP client must be the model
/// downloaders or part of the HTTP stack itself.
#[test]
fn privacy_no_other_crate_pulls_in_an_http_client() {
    let lock = std::fs::read_to_string(root().join("Cargo.lock")).unwrap();
    const CLIENTS: &[&str] = &["reqwest", "ureq", "isahc", "curl", "attohttpc", "surf", "hyper"];
    const HTTP_STACK: &[&str] = &["reqwest", "hyper-util", "hyper-rustls", "hyper-tls", "hyper-timeout", "tower-http", "hyper"];
    // Checked exceptions (the lock file covers every platform and build scripts):
    // - tauri: reqwest only under cfg(android / iOS) for its mobile dev-server proxy, not on Windows/macOS;
    // - sherpa-onnx-sys: ureq is a [build-dependencies] entry (fetches prebuilt libs at compile time);
    // - tauri-plugin-updater: fetches only the fixed, signed-update address (see UPDATE_URL).
    const EXPLAINED: &[(&str, &str)] =
        &[("tauri", "reqwest"), ("sherpa-onnx-sys", "ureq"), ("tauri-plugin-updater", "reqwest")];
    let mut bad = Vec::new();
    for block in lock.split("[[package]]").skip(1) {
        let name = block.lines().find_map(|l| l.strip_prefix("name = \"")).map(|n| n.trim_end_matches('"')).unwrap_or("");
        let deps: Vec<&str> = block
            .split("dependencies = [")
            .nth(1)
            .map(|d| d.split(']').next().unwrap_or(""))
            .unwrap_or("")
            .lines()
            .filter_map(|l| l.trim().trim_matches(|c| c == '"' || c == ',').split(' ').next())
            .filter(|s| !s.is_empty())
            .collect();
        for c in CLIENTS {
            if deps.contains(c) && !NETWORK_CRATES.contains(&name) && !HTTP_STACK.contains(&name) && !EXPLAINED.contains(&(name, *c)) {
                bad.push(format!("{name} depends on {c}"));
            }
        }
    }
    assert!(bad.is_empty(), "unexpected HTTP client users:\n{}", bad.join("\n"));
    assert!(lock.contains("name = \"reqwest\""), "lock file parse sanity check");
}

/// No raw sockets outside the model downloader's test server.
#[test]
fn privacy_no_raw_sockets() {
    let r = root();
    let mut list = Vec::new();
    files(&r.join("src"), &["rs"], &mut list);
    files(&r.join("crates"), &["rs"], &mut list);
    for f in list {
        if f.ends_with("privacy_check.rs") || f.ends_with("models.rs") {
            continue;
        }
        let t = std::fs::read_to_string(&f).unwrap();
        for bad in ["TcpStream", "TcpListener", "UdpSocket", "std::net::"] {
            assert!(!t.contains(bad), "{} uses {bad}", f.display());
        }
    }
}

#[test]
fn privacy_webview_cannot_connect_out() {
    let conf = std::fs::read_to_string(root().join("tauri.conf.json")).unwrap();
    let v: serde_json::Value = serde_json::from_str(&conf).unwrap();
    let csp = v["app"]["security"]["csp"].as_str().expect("a CSP must be set");
    let connect = csp.split(';').map(str::trim).find(|d| d.starts_with("connect-src")).expect("connect-src must be set");
    assert_eq!(connect, "connect-src ipc: http://ipc.localhost", "the UI may only talk to the app itself");
    assert!(!csp.contains("unsafe-eval"));
    for d in ["form-action 'none'", "base-uri 'none'", "object-src 'none'", "frame-src 'none'"] {
        assert!(csp.contains(d), "CSP must contain {d}");
    }
}

/// The Tauri config may name only these addresses: its schema, the dev server, the IPC origin in
/// the CSP and the one update address, used only as the updater's sole endpoint.
#[test]
fn privacy_config_addresses_are_known() {
    const CONFIG_URLS: &[&str] = &["https://schema.tauri.app/config/2", "http://127.0.0.1:1420", "http://ipc.localhost", UPDATE_URL];
    for name in ["tauri.conf.json", "tauri.windows.conf.json", "tauri.macos.conf.json"] {
        let text = std::fs::read_to_string(root().join(name)).unwrap();
        for u in urls(&text) {
            let u = u.strip_suffix(';').unwrap_or(&u); // CSP directives end with ';'
            assert!(CONFIG_URLS.contains(&u), "{name}: unexpected address {u}");
            if u == UPDATE_URL {
                assert_eq!(name, "tauri.conf.json", "the update address belongs only in tauri.conf.json");
            }
        }
    }
    let v: serde_json::Value = serde_json::from_str(&std::fs::read_to_string(root().join("tauri.conf.json")).unwrap()).unwrap();
    assert_eq!(v["plugins"]["updater"]["endpoints"], serde_json::json!([UPDATE_URL]), "the updater may only fetch UPDATE_URL");
    assert_eq!(v["build"]["devUrl"], "http://127.0.0.1:1420");
}
