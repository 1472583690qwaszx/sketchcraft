#![cfg_attr(not(debug_assertions), windows_subsystem = "windows")]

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

fn main() -> eframe::Result {
    let screenshot = parse_args();
    let shot = screenshot.is_some();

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

    let options = eframe::NativeOptions {
        viewport,
        ..Default::default()
    };

    eframe::run_native(
        "Sketchcraft",
        options,
        Box::new(move |cc| Ok(Box::new(SketchApp::new(cc, screenshot.clone())))),
    )
}
