//! Sketchcraft — library crate holding the whole application.
//!
//! * Desktop (`[[bin]]`, `src/main.rs`) calls [`run_desktop`].
//! * Android builds this crate as a `cdylib`; `native-activity` launches the app
//!   through the `android_main` entry point below.

mod app;
mod brush;
mod brushstore;
mod canvas_ui;
mod doc;
mod dynamics;
mod fonts;
mod gesture;
mod guide;
mod history;
mod io;
mod brushimport;
mod pen_win;
mod ring;
mod skbrushes;
mod store;
mod settings;
mod tablet;
mod tools;
mod ui;
mod windows;
#[cfg(test)]
mod tests;

use app::SketchApp;
use eframe::egui;
use std::path::PathBuf;

/// Parse `--screenshot <path>` (also accepts `--screenshot=<path>`).
fn parse_args() -> Option<PathBuf> {
    let args: Vec<String> = std::env::args().skip(1).collect();
    let mut i = 0;
    while i < args.len() {
        let a = &args[i];
        if a == "--screenshot" {
            if let Some(next) = args.get(i + 1) {
                return Some(PathBuf::from(next));
            }
            return None;
        }
        if let Some(rest) = a.strip_prefix("--screenshot=") {
            if !rest.is_empty() {
                return Some(PathBuf::from(rest));
            }
        }
        i += 1;
    }
    None
}

#[cfg(not(target_os = "android"))]
fn desktop_viewport() -> egui::ViewportBuilder {
    let shot = parse_args().is_some();
    let mut viewport = egui::ViewportBuilder::default()
        .with_inner_size([1280.0, 860.0])
        .with_min_inner_size([960.0, 620.0])
        .with_title("Sketchcraft");

    if shot {
        // Contract: do not steal focus while capturing.
        viewport = viewport.with_active(false);
        #[cfg(target_os = "windows")]
        {
            viewport = viewport.with_window_level(egui::WindowLevel::AlwaysOnBottom);
        }
    }
    viewport
}

/// Desktop entry point (Linux / Windows / macOS): native window with the usual
/// 1280×860 viewport and optional `--screenshot <path>` capture mode.
pub fn run_desktop() -> eframe::Result {
    #[cfg(not(target_os = "android"))]
    {
        let screenshot = parse_args();
        let options = eframe::NativeOptions {
            viewport: desktop_viewport(),
            ..Default::default()
        };
        eframe::run_native(
            "Sketchcraft",
            options,
            Box::new(move |cc| Ok(Box::new(SketchApp::new(cc, screenshot.clone())))),
        )
    }
    #[cfg(target_os = "android")]
    {
        // The Android APK is launched through `android_main`; a standalone
        // `main` binary built for Android is not meant to be run.
        Ok(())
    }
}

/// Android entry point (`android-native-activity` / `android.app.NativeActivity`).
///
/// Stores app data (`brushes.json`, `settings.json`, autosave) under the app's
/// private files directory, which is writable without any runtime permission.
#[cfg(target_os = "android")]
#[no_mangle]
pub fn android_main(app: winit::platform::android::activity::AndroidApp) {
    if std::env::var_os("SKETCHCRAFT_DATA_DIR").is_none() {
        if let Some(dir) = app.internal_data_path() {
            let data = dir.join("data");
            let _ = std::fs::create_dir_all(&data);
            std::env::set_var("SKETCHCRAFT_DATA_DIR", &data);
        }
    }
    let options = eframe::NativeOptions {
        android_app: Some(app),
        ..Default::default()
    };
    if let Err(e) = eframe::run_native(
        "Sketchcraft",
        options,
        Box::new(|cc| Ok(Box::new(SketchApp::new(cc, None)))),
    ) {
        eprintln!("sketchcraft: android entry failed: {e}");
    }
}
