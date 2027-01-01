#![cfg_attr(not(debug_assertions), windows_subsystem = "windows")]
//! Desktop launcher. The application itself lives in the library crate
//! (`src/lib.rs`), which is also built as an Android `cdylib`.

fn main() -> eframe::Result<()> {
    sketchcraft::run_desktop()
}
