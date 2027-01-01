//! Makes a fresh clone buildable without committing binary font files:
//! the UI fonts are copied from the system when present, otherwise downloaded
//! from their upstream open-source repositories into `assets/`.
//!
//! * `DejaVuSans*.ttf` — DejaVu Fonts License (Bitstream Vera derivative)
//! * `DroidSansFallbackFull.ttf` — Apache License 2.0 (AOSP)

use std::path::{Path, PathBuf};
use std::process::Command;

fn ensure_font(name: &str, candidates: &[&str], url: &str) {
    let dest = PathBuf::from("assets").join(name);
    println!("cargo:rerun-if-changed={}", dest.display());
    if dest.exists() {
        return;
    }
    if let Some(dir) = dest.parent() {
        let _ = std::fs::create_dir_all(dir);
    }
    for c in candidates {
        let src = Path::new(c);
        if src.exists() {
            if std::fs::copy(src, &dest).is_ok() {
                return;
            }
        }
    }
    let status = Command::new("curl")
        .args(["-L", "--fail", "--silent", "--show-error", "-o"])
        .arg(dest.as_os_str())
        .arg(url)
        .status();
    match status {
        Ok(s) if s.success() => {}
        _ => panic!(
            "Missing font asset {}.\n\
             Install DejaVu Sans / Droid Sans Fallback, or download it manually:\n  \
             curl -L --fail -o {} {}",
            dest.display(),
            dest.display(),
            url
        ),
    }
}

fn main() {
    ensure_font(
        "DejaVuSans.ttf",
        &[
            "/usr/share/fonts/truetype/dejavu/DejaVuSans.ttf",
            "/usr/share/fonts/dejavu-sans-fonts/DejaVuSans.ttf",
            "/Library/Fonts/DejaVuSans.ttf",
            "/System/Library/Fonts/DejaVuSans.ttf",
            "C:\\Windows\\Fonts\\DejaVuSans.ttf",
        ],
        "https://raw.githubusercontent.com/matplotlib/matplotlib/main/lib/matplotlib/mpl-data/fonts/ttf/DejaVuSans.ttf",
    );
    ensure_font(
        "DejaVuSans-Bold.ttf",
        &[
            "/usr/share/fonts/truetype/dejavu/DejaVuSans-Bold.ttf",
            "/usr/share/fonts/dejavu-sans-fonts/DejaVuSans-Bold.ttf",
            "/Library/Fonts/DejaVuSans-Bold.ttf",
            "/System/Library/Fonts/DejaVuSans-Bold.ttf",
            "C:\\Windows\\Fonts\\DejaVuSans-Bold.ttf",
        ],
        "https://raw.githubusercontent.com/matplotlib/matplotlib/main/lib/matplotlib/mpl-data/fonts/ttf/DejaVuSans-Bold.ttf",
    );
    ensure_font(
        "DroidSansFallbackFull.ttf",
        &[
            "/usr/share/fonts/truetype/droid/DroidSansFallbackFull.ttf",
            "/usr/share/fonts/DroidSansFallbackFull.ttf",
            "C:\\Windows\\Fonts\\DroidSansFallbackFull.ttf",
        ],
        "https://raw.githubusercontent.com/aosp-mirror/platform_frameworks_base/android-13.0.0_r1/data/fonts/DroidSansFallbackFull.ttf",
    );
}
