// Mirror `.release.toml` into the GUI diagnostics/startup version so support
// output matches the C daemon. Fall back to the Cargo package version when the
// file is not present (for example a packaged source tree).

use std::fs;
use std::path::Path;

fn value<'a>(text: &'a str, key: &str) -> Option<&'a str> {
    text.lines().find_map(|line| {
        let (name, value) = line.trim().split_once('=')?;
        (name.trim() == key).then(|| value.trim().trim_matches(['"', '\'']))
    })
}

fn main() {
    println!("cargo:rerun-if-changed=../.release.toml");
    let manifest = std::env::var("CARGO_MANIFEST_DIR").unwrap_or_default();
    let release = Path::new(&manifest).join("../.release.toml");
    let fallback = std::env::var("CARGO_PKG_VERSION").unwrap_or_else(|_| "unknown".to_string());
    let version = fs::read_to_string(release)
        .ok()
        .map(|text| {
            let base = value(&text, "version").unwrap_or("0.1.0");
            let channel = value(&text, "channel").unwrap_or("rc");
            let rc = value(&text, "rc").unwrap_or("1");
            if channel == "rc" {
                format!("{base}~rc{rc}")
            } else {
                base.to_string()
            }
        })
        .unwrap_or(fallback);
    println!("cargo:rustc-env=CDM_VERSION={version}");
}
