//! Top-level UI: menu bar, toolbar, brush palette, layer editor and status bar,
//! plus shared icon drawing helpers.

use crate::app::{hsv_to_rgb, rgb_to_hsv, DialogKind, SketchApp};
use crate::brush::{default_presets, preview_brush, BrushPreset};
use crate::doc::BlendMode;
use crate::tools::Tool;
use eframe::egui::{self, Align2, Color32, FontId, Pos2, Rect, Sense, Stroke, StrokeKind, Ui, Vec2};

pub const TEXT: Color32 = Color32::from_rgb(0x2B, 0x2D, 0x30);
pub const MUTED: Color32 = Color32::from_rgb(0x6F, 0x74, 0x7A);
pub const ACCENT: Color32 = Color32::from_rgb(0x3F, 0x8F, 0xD8);
pub const BORDER: Color32 = Color32::from_rgb(0xC9, 0xCC, 0xD1);
pub const PANEL_LIGHT: Color32 = Color32::from_rgb(0xFA, 0xFA, 0xFB);

pub fn hex(rgb: [u8; 3]) -> String {
    format!("#{:02X}{:02X}{:02X}", rgb[0], rgb[1], rgb[2])
}

pub fn parse_hex(s: &str) -> Option<[u8; 3]> {
    let s = s.trim().trim_start_matches('#');
    if s.len() != 6 {
        return None;
    }
    let r = u8::from_str_radix(&s[0..2], 16).ok()?;
    let g = u8::from_str_radix(&s[2..4], 16).ok()?;
    let b = u8::from_str_radix(&s[4..6], 16).ok()?;
    Some([r, g, b])
}

/// A square icon button drawn by a closure.
pub fn icon_button(
    ui: &mut Ui,
    size: f32,
    selected: bool,
    tooltip: &str,
    draw: impl FnOnce(&egui::Painter, Rect, Color32),
) -> egui::Response {
    icon_button_enabled(ui, size, selected, true, tooltip, draw)
}

/// Same as `icon_button` but supports a disabled (greyed-out) state.
pub fn icon_button_enabled(
    ui: &mut Ui,
    size: f32,
    selected: bool,
    enabled: bool,
    tooltip: &str,
    draw: impl FnOnce(&egui::Painter, Rect, Color32),
) -> egui::Response {
    let (rect, resp) = ui.allocate_exact_size(Vec2::splat(size), Sense::click());
    if ui.is_rect_visible(rect) {
        let painter = ui.painter().clone();
        let bg = if selected {
            Color32::from_rgb(0xCC, 0xE1, 0xF6)
        } else if resp.hovered() && enabled {
            Color32::from_rgb(0xE1, 0xE5, 0xEA)
        } else {
            Color32::TRANSPARENT
        };
        let cr = egui::CornerRadius::same(5);
        painter.rect_filled(rect, cr, bg);
        if selected {
            painter.rect_stroke(rect, cr, Stroke::new(1.0, ACCENT), StrokeKind::Inside);
        }
        let color = if !enabled {
            Color32::from_rgb(0xB8, 0xBC, 0xC1)
        } else if selected {
            Color32::from_rgb(0x1F, 0x55, 0x8F)
        } else {
            Color32::from_rgb(0x3A, 0x3E, 0x44)
        };
        draw(&painter, rect.shrink(size * 0.2), color);
    }
    if enabled {
        resp.on_hover_text(tooltip)
    } else {
        resp.on_hover_text(format!("{} (unavailable)", tooltip))
    }
}

fn draw_history_icon(p: &egui::Painter, rect: Rect, redo: bool, color: Color32) {
    let pnt = |x: f32, y: f32| Pos2::new(rect.left() + x * rect.width(), rect.top() + y * rect.height());
    let s = (rect.width() * 0.12).max(1.7);
    let cx = 0.5;
    let cy = 0.62;
    let r = 0.36;
    // arc over the top from the arrow side to the tail side
    let (a0, a1) = if redo { (std::f32::consts::PI, std::f32::consts::TAU + 0.45) } else { (std::f32::consts::PI - 0.45, std::f32::consts::TAU) };
    let steps = 16;
    let pts: Vec<Pos2> = (0..=steps)
        .map(|i| {
            let a = a0 + (a1 - a0) * (i as f32 / steps as f32);
            pnt(cx - a.cos() * r, cy + a.sin() * r)
        })
        .collect();
    p.add(egui::Shape::line(pts.clone(), Stroke::new(s, color)));
    let head = *pts.last().unwrap();
    let prev = pts[pts.len() - 3];
    let dir = (head - prev).normalized();
    let n = Vec2::new(-dir.y, dir.x);
    let h = rect.width() * 0.25;
    p.add(egui::Shape::convex_polygon(
        vec![head + dir * h * 0.95, head + n * h * 0.78 - dir * h * 0.15, head - n * h * 0.78 - dir * h * 0.15],
        color,
        Stroke::NONE,
    ));
}

fn draw_zoom_icon(p: &egui::Painter, rect: Rect, color: Color32) {
    let pnt = |x: f32, y: f32| Pos2::new(rect.left() + x * rect.width(), rect.top() + y * rect.height());
    let s = (rect.width() * 0.085).max(1.4);
    let c = pnt(0.44, 0.44);
    p.circle_stroke(c, rect.width() * 0.27, Stroke::new(s, color));
    p.line_segment([pnt(0.64, 0.64), pnt(0.88, 0.88)], Stroke::new(s * 1.15, color));
}

fn draw_deselect_icon(p: &egui::Painter, rect: Rect, color: Color32) {
    let pnt = |x: f32, y: f32| Pos2::new(rect.left() + x * rect.width(), rect.top() + y * rect.height());
    let s = (rect.width() * 0.075).max(1.3);
    let r = Rect::from_min_max(pnt(0.12, 0.12), pnt(0.72, 0.72));
    p.add(egui::Shape::dashed_line(
        &[r.left_top(), r.right_top(), r.right_bottom(), r.left_bottom(), r.left_top()],
        Stroke::new(s, color),
        3.0,
        2.5,
    ));
    let c = pnt(0.74, 0.74);
    let rr = rect.width() * 0.17;
    p.circle_stroke(c, rr, Stroke::new(s, color));
    p.line_segment([c + Vec2::new(-rr * 0.55, -rr * 0.55), c + Vec2::new(rr * 0.55, rr * 0.55)], Stroke::new(s, color));
    p.line_segment([c + Vec2::new(rr * 0.55, -rr * 0.55), c + Vec2::new(-rr * 0.55, rr * 0.55)], Stroke::new(s, color));
}

fn draw_sliders_icon(p: &egui::Painter, rect: Rect, color: Color32) {
    let pnt = |x: f32, y: f32| Pos2::new(rect.left() + x * rect.width(), rect.top() + y * rect.height());
    let s = (rect.width() * 0.075).max(1.3);
    for (y, kx) in [(0.28f32, 0.36f32), (0.5, 0.64), (0.72, 0.42)] {
        p.line_segment([pnt(0.12, y), pnt(0.88, y)], Stroke::new(s, color));
        p.circle_filled(pnt(kx, y), rect.width() * 0.085, color);
    }
}

fn draw_grid_icon(p: &egui::Painter, rect: Rect, color: Color32) {
    let pnt = |x: f32, y: f32| Pos2::new(rect.left() + x * rect.width(), rect.top() + y * rect.height());
    let s = (rect.width() * 0.07).max(1.2);
    for row in 0..2 {
        for col in 0..2 {
            let x0 = 0.16 + col as f32 * 0.38;
            let y0 = 0.16 + row as f32 * 0.38;
            let cell = Rect::from_min_max(pnt(x0, y0), pnt(x0 + 0.28, y0 + 0.28));
            if row == 0 && col == 0 {
                p.rect_filled(cell, 1, color);
            } else {
                p.rect_stroke(cell, 1, Stroke::new(s, color), StrokeKind::Inside);
            }
        }
    }
}

/// Vector icon for each tool.
pub fn draw_tool_icon(painter: &egui::Painter, rect: Rect, tool: Tool, color: Color32) {
    let p = |x: f32, y: f32| -> Pos2 { Pos2::new(rect.left() + x * rect.width(), rect.top() + y * rect.height()) };
    let s = (rect.width() * 0.075).max(1.3);
    let st = Stroke::new(s, color);
    let line = |a: Pos2, b: Pos2| {
        painter.line_segment([a, b], st);
    };
    match tool {
        Tool::Crop => {
            painter.line_segment([p(0.12, 0.30), p(0.12, 0.12)], st);
            painter.line_segment([p(0.12, 0.12), p(0.30, 0.12)], st);
            painter.line_segment([p(0.70, 0.88), p(0.88, 0.88)], st);
            painter.line_segment([p(0.88, 0.88), p(0.88, 0.70)], st);
            painter.line_segment([p(0.30, 0.12), p(0.30, 0.70)], st);
            painter.line_segment([p(0.30, 0.70), p(0.88, 0.70)], st);
            painter.line_segment([p(0.12, 0.30), p(0.70, 0.30)], st);
            painter.line_segment([p(0.70, 0.30), p(0.70, 0.88)], st);
        }
        Tool::SelectRect => {
            let r = Rect::from_min_max(p(0.14, 0.18), p(0.86, 0.82));
            painter.add(egui::Shape::dashed_line(
                &[r.left_top(), r.right_top(), r.right_bottom(), r.left_bottom(), r.left_top()],
                st,
                3.0,
                2.5,
            ));
        }
        Tool::SelectEllipse => {
            painter.add(egui::Shape::ellipse_stroke(p(0.5, 0.5), Vec2::new(rect.width() * 0.36, rect.height() * 0.32), st));
        }
        Tool::Lasso => {
            let pts: Vec<Pos2> = (0..14)
                .map(|i| {
                    let t = i as f32 / 13.0;
                    let a = t * std::f32::consts::TAU * 0.92;
                    let rr = 0.30 + 0.06 * (a * 2.0).sin();
                    p(0.5 + a.cos() * rr, 0.52 + a.sin() * rr * 0.86)
                })
                .collect();
            for w in pts.windows(2) {
                painter.line_segment([w[0], w[1]], st);
            }
            line(p(0.58, 0.80), p(0.66, 0.94));
        }
        Tool::MagicWand => {
            line(p(0.20, 0.82), p(0.68, 0.34));
            let c = p(0.74, 0.26);
            painter.circle_stroke(c, rect.width() * 0.10, st);
            line(p(0.82, 0.10), p(0.82, 0.22));
            line(p(0.90, 0.38), p(0.96, 0.38));
            line(p(0.60, 0.10), p(0.64, 0.18));
        }
        Tool::Move => {
            line(p(0.5, 0.14), p(0.5, 0.86));
            line(p(0.14, 0.5), p(0.86, 0.5));
            line(p(0.5, 0.14), p(0.40, 0.24));
            line(p(0.5, 0.14), p(0.60, 0.24));
            line(p(0.5, 0.86), p(0.40, 0.76));
            line(p(0.5, 0.86), p(0.60, 0.76));
            line(p(0.14, 0.5), p(0.24, 0.40));
            line(p(0.14, 0.5), p(0.24, 0.60));
            line(p(0.86, 0.5), p(0.76, 0.40));
            line(p(0.86, 0.5), p(0.76, 0.60));
        }
        Tool::Text => {
            let font = egui::FontId::proportional(rect.height() * 1.25);
            painter.text(p(0.5, 0.48), egui::Align2::CENTER_CENTER, "T", font, color);
        }
        Tool::Brush => {
            line(p(0.24, 0.80), p(0.74, 0.30));
            line(p(0.32, 0.86), p(0.78, 0.38));
            painter.circle_filled(p(0.20, 0.84), rect.width() * 0.09, color);
            line(p(0.74, 0.30), p(0.86, 0.18));
            line(p(0.78, 0.38), p(0.86, 0.18));
        }
        Tool::Eraser => {
            let pts = vec![p(0.18, 0.62), p(0.50, 0.22), p(0.84, 0.50), p(0.52, 0.86)];
            for w in pts.windows(2) {
                painter.line_segment([w[0], w[1]], st);
            }
            painter.line_segment([pts[3], pts[0]], st);
            line(p(0.34, 0.42), p(0.66, 0.72));
        }
        Tool::Smudge => {
            for (y, off) in [(0.36, 0.0), (0.52, 0.10), (0.68, 0.0)] {
                let pts: Vec<Pos2> = (0..9)
                    .map(|i| {
                        let t = i as f32 / 8.0;
                        p(0.14 + t * 0.72, y + (t * std::f32::consts::TAU).sin() * 0.07 + off * 0.2)
                    })
                    .collect();
                painter.line(pts, st);
            }
        }
        Tool::Bucket => {
            let pts = vec![p(0.30, 0.34), p(0.70, 0.34), p(0.62, 0.80), p(0.38, 0.80)];
            for w in pts.windows(2) {
                painter.line_segment([w[0], w[1]], st);
            }
            painter.line_segment([pts[3], pts[0]], st);
            painter.add(egui::Shape::ellipse_stroke(p(0.50, 0.34), Vec2::new(rect.width() * 0.20, rect.width() * 0.07), st));
            line(p(0.84, 0.52), p(0.80, 0.62));
            painter.circle_filled(p(0.84, 0.66), rect.width() * 0.07, color);
        }
        Tool::Gradient => {
            let r = Rect::from_min_max(p(0.18, 0.22), p(0.82, 0.78));
            let steps = 8;
            for i in 0..steps {
                let t = i as f32 / (steps - 1) as f32;
                let g = (t * 255.0) as u8;
                let col = Color32::from_gray(g);
                let x0 = r.left() + r.width() * i as f32 / steps as f32;
                let x1 = r.left() + r.width() * (i + 1) as f32 / steps as f32;
                painter.rect_filled(Rect::from_min_max(Pos2::new(x0, r.top()), Pos2::new(x1, r.bottom())), 0, col);
            }
            painter.rect_stroke(r, 0, st, StrokeKind::Inside);
        }
        Tool::Line => {
            line(p(0.18, 0.82), p(0.82, 0.18));
            painter.circle_filled(p(0.18, 0.82), rect.width() * 0.08, color);
            painter.circle_filled(p(0.82, 0.18), rect.width() * 0.08, color);
        }
        Tool::Rect => {
            painter.rect_stroke(Rect::from_min_max(p(0.16, 0.22), p(0.84, 0.78)), 2, st, StrokeKind::Middle);
        }
        Tool::Ellipse => {
            painter.add(egui::Shape::ellipse_stroke(p(0.5, 0.5), Vec2::new(rect.width() * 0.36, rect.height() * 0.30), st));
            painter.circle_filled(p(0.5, 0.5), rect.width() * 0.05, color);
        }
        Tool::Pick => {
            line(p(0.24, 0.80), p(0.66, 0.38));
            let c = p(0.74, 0.26);
            painter.circle_stroke(c, rect.width() * 0.14, st);
            line(p(0.60, 0.30), p(0.56, 0.24));
        }
    }
}

fn draw_symmetry_icon(p: &egui::Painter, rect: Rect, color: Color32) {
    let pnt = |x: f32, y: f32| Pos2::new(rect.left() + x * rect.width(), rect.top() + y * rect.height());
    let s = (rect.width() * 0.075).max(1.3);
    let st = Stroke::new(s, color);
    p.line_segment([pnt(0.5, 0.06), pnt(0.5, 0.94)], Stroke::new(s * 0.75, color));
    let left = vec![pnt(0.42, 0.20), pnt(0.30, 0.42), pnt(0.40, 0.58), pnt(0.26, 0.84)];
    let right: Vec<Pos2> = left.iter().map(|q| Pos2::new(rect.right() - (q.x - rect.left()), q.y)).collect();
    p.add(egui::Shape::line(left, st));
    p.add(egui::Shape::line(right, st));
}

fn draw_layers_icon(p: &egui::Painter, rect: Rect, color: Color32) {
    let pnt = |x: f32, y: f32| Pos2::new(rect.left() + x * rect.width(), rect.top() + y * rect.height());
    let s = (rect.width() * 0.075).max(1.3);
    let st = Stroke::new(s, color);
    let diamond = |cy: f32| vec![pnt(0.5, cy - 0.17), pnt(0.86, cy), pnt(0.5, cy + 0.17), pnt(0.14, cy), pnt(0.5, cy - 0.17)];
    p.line(diamond(0.32), st);
    p.line(vec![pnt(0.14, 0.56), pnt(0.5, 0.73), pnt(0.86, 0.56)], st);
    p.line(vec![pnt(0.14, 0.74), pnt(0.5, 0.91), pnt(0.86, 0.74)], st);
}

fn draw_color_wheel_icon(p: &egui::Painter, rect: Rect, color: Color32) {
    let pnt = |x: f32, y: f32| Pos2::new(rect.left() + x * rect.width(), rect.top() + y * rect.height());
    let s = (rect.width() * 0.075).max(1.3);
    p.circle_stroke(pnt(0.5, 0.5), rect.width() * 0.36, Stroke::new(s, color));
    let r = rect.width() * 0.11;
    p.circle_filled(pnt(0.5, 0.50), r, Color32::from_rgb(0xE0, 0x4A, 0x4A));
    p.circle_filled(pnt(0.38, 0.40), r, Color32::from_rgb(0xF0, 0xC0, 0x30));
    p.circle_filled(pnt(0.62, 0.40), r, Color32::from_rgb(0x4C, 0xB8, 0x5A));
    p.circle_filled(pnt(0.38, 0.62), r, Color32::from_rgb(0x3F, 0x8F, 0xD8));
    p.circle_filled(pnt(0.62, 0.62), r, Color32::from_rgb(0x9A, 0x5C, 0xD0));
}

fn draw_lagoon_icon(p: &egui::Painter, rect: Rect, color: Color32) {
    let pnt = |x: f32, y: f32| Pos2::new(rect.left() + x * rect.width(), rect.top() + y * rect.height());
    let s = (rect.width() * 0.075).max(1.3);
    p.circle_stroke(pnt(0.5, 0.5), rect.width() * 0.15, Stroke::new(s, color));
    for i in 0..6 {
        let a = -std::f32::consts::FRAC_PI_2 + i as f32 * std::f32::consts::TAU / 6.0;
        let c = pnt(0.5 + a.cos() * 0.33, 0.5 + a.sin() * 0.33);
        p.circle_filled(c, rect.width() * 0.055, color);
    }
}

impl SketchApp {
    // ---------------- menu bar ----------------

    pub fn ui_menubar(&mut self, ui: &mut Ui, ctx: &egui::Context) {
        egui::MenuBar::new().ui(ui, |ui| {
            // ================= File =================
            ui.menu_button("File", |ui| {
                ui.menu_button("New ▸", |ui| {
                    if ui.button("New Empty Flipbook…").clicked() {
                        self.new_document(1280, 800);
                        ui.close();
                    }
                    if ui.button("New Flipbook from Image Sequence…").clicked() {
                        self.dialog = Some(self.make_dialog_now(DialogKind::OpenImage));
                        ui.close();
                    }
                    ui.separator();
                    if ui.button("New Canvas 1280 × 800").clicked() {
                        self.new_document(1280, 800);
                        ui.close();
                    }
                    if ui.button("New Canvas 1600 × 1000").clicked() {
                        self.new_document(1600, 1000);
                        ui.close();
                    }
                    if ui.button("New Canvas 800 × 800").clicked() {
                        self.new_document(800, 800);
                        ui.close();
                    }
                });
                if ui.button("Open…            Ctrl+O").clicked() {
                    self.dialog = Some(self.make_dialog_now(DialogKind::OpenProject));
                    ui.close();
                }
                let recent = self.recent_files.clone();
                ui.menu_button("Open Recent ▸", |ui| {
                    if recent.is_empty() {
                        ui.label(egui::RichText::new("No recent files").size(11.0).color(MUTED));
                    } else {
                        let mut picked: Option<std::path::PathBuf> = None;
                        for p in &recent {
                            let label = p.file_name().map(|n| n.to_string_lossy().to_string()).unwrap_or_default();
                            let full = p.display().to_string();
                            if ui.button(label).on_hover_text(full).clicked() {
                                picked = Some(p.clone());
                                ui.close();
                            }
                        }
                        if let Some(p) = picked {
                            self.open_recent_path(ctx, &p);
                        }
                    }
                });
                ui.separator();
                if ui.button("Save             Ctrl+S").clicked() {
                    if let Some(p) = self.doc.file.clone() {
                        self.save_project_path(ctx, &p);
                    } else {
                        self.dialog = Some(self.make_dialog_now(DialogKind::SaveProject));
                    }
                    ui.close();
                }
                if ui.button("Save As…         Ctrl+Shift+S").clicked() {
                    self.dialog = Some(self.make_dialog_now(DialogKind::SaveProject));
                    ui.close();
                }
                if ui.button("Send a Copy As…").clicked() {
                    self.toast(ctx, "Send a Copy: choose a folder and name in the Save dialog, then share the file");
                    self.dialog = Some(self.make_dialog_now(DialogKind::SaveProject));
                    ui.close();
                }
                ui.separator();
                if ui.button("Add Image…").clicked() {
                    self.dialog = Some(self.make_dialog_now(DialogKind::OpenImage));
                    ui.close();
                }
                if ui.button("Add Images as Frames").clicked() {
                    self.dialog = Some(self.make_dialog_now(DialogKind::OpenImage));
                    ui.close();
                }
                if ui.button("Import Brush Pack (.skbrushes)…").clicked() {
                    self.dialog = Some(self.make_dialog_now(DialogKind::OpenBrushes));
                    ui.close();
                }
                ui.separator();
                ui.menu_button("Export ▸", |ui| {
                    if ui.button("PNG Image…").clicked() {
                        self.dialog = Some(self.make_dialog_now(DialogKind::ExportPng));
                        ui.close();
                    }
                    if ui.button("TIFF Image…").clicked() {
                        self.dialog = Some(self.make_dialog_now(DialogKind::ExportTiff));
                        ui.close();
                    }
                });
                ui.separator();
                if ui.button("Page Setup…      Ctrl+Shift+P").clicked() {
                    self.toast(ctx, format!("Page setup: canvas {} × {} px is used as the page size", self.doc.width, self.doc.height));
                    ui.close();
                }
                if ui.button("Print…           Ctrl+P").clicked() {
                    self.toast(ctx, "Printing is not built in — export PNG/TIFF and print from your image viewer");
                    ui.close();
                }
                if ui.button("Send Mail…").clicked() {
                    self.toast(ctx, "Mail export is not built in — use Export ▸ PNG Image… instead");
                    ui.close();
                }
                ui.separator();
                if ui.button("Exit             Ctrl+Q").clicked() {
                    ctx.send_viewport_cmd(egui::ViewportCommand::Close);
                }
            });

            // ================= Edit =================
            ui.menu_button("Edit", |ui| {
                let can_undo = self.history.can_undo();
                let can_redo = self.history.can_redo();
                if ui.add_enabled(can_undo, egui::Button::new("Undo             Ctrl+Z")).clicked() {
                    self.undo();
                    ui.close();
                }
                if ui.add_enabled(can_redo, egui::Button::new("Redo             Ctrl+Y")).clicked() {
                    self.redo();
                    ui.close();
                }
                ui.separator();
                if ui.button("Cut              Ctrl+X").clicked() {
                    self.cut_selection(ctx);
                    ui.close();
                }
                if ui.button("Copy             Ctrl+C").clicked() {
                    self.copy_selection(ctx);
                    ui.close();
                }
                if ui.button("Copy Merged      Ctrl+Shift+C").clicked() {
                    self.copy_merged(ctx);
                    ui.close();
                }
                if ui.add_enabled(self.clipboard.is_some(), egui::Button::new("Paste            Ctrl+V")).clicked() {
                    self.paste_clipboard(ctx);
                    ui.close();
                }
                if ui.button("Clear            Del").clicked() {
                    self.delete_selection(ctx);
                    ui.close();
                }
                ui.separator();
                if ui.button("Select All       Ctrl+A").clicked() {
                    self.select_all(ctx);
                    ui.close();
                }
                if ui.add_enabled(self.selection.is_some(), egui::Button::new("Deselect         Ctrl+D")).clicked() {
                    self.selection = None;
                    ui.close();
                }
                if ui.add_enabled(self.selection.is_some(), egui::Button::new("Invert Selection Ctrl+Shift+I")).clicked() {
                    self.invert_selection(ctx);
                    ui.close();
                }
                ui.separator();
                if ui.button("Fill Selection with Foreground").clicked() {
                    self.fill_selection_with_fg(ctx);
                    ui.close();
                }
                ui.menu_button("Transform Selection ▸", |ui| {
                    if ui.button("Flip Horizontal").clicked() {
                        self.transform_selection(ctx, crate::app::TransformKind::FlipH);
                        ui.close();
                    }
                    if ui.button("Flip Vertical").clicked() {
                        self.transform_selection(ctx, crate::app::TransformKind::FlipV);
                        ui.close();
                    }
                    ui.separator();
                    if ui.button("Rotate 90° Clockwise").clicked() {
                        self.transform_selection(ctx, crate::app::TransformKind::Rotate90Cw);
                        ui.close();
                    }
                    if ui.button("Rotate 90° Counter-clockwise").clicked() {
                        self.transform_selection(ctx, crate::app::TransformKind::Rotate90Ccw);
                        ui.close();
                    }
                });
                ui.separator();
                if ui.button("Stylus Responsiveness…").clicked() {
                    self.show_stylus = true;
                    ui.close();
                }
                if ui.button("Preferences…     Ctrl+,").clicked() {
                    self.show_prefs = true;
                    ui.close();
                }
            });

            // ================= Image =================
            ui.menu_button("Image", |ui| {
                if ui.button("Image Size…").clicked() {
                    self.size_dialog = Some(crate::app::SizeDialog {
                        canvas: false,
                        w: self.doc.width.to_string(),
                        h: self.doc.height.to_string(),
                    });
                    ui.close();
                }
                if ui.button("Canvas Size…").clicked() {
                    self.size_dialog = Some(crate::app::SizeDialog {
                        canvas: true,
                        w: self.doc.width.to_string(),
                        h: self.doc.height.to_string(),
                    });
                    ui.close();
                }
                ui.separator();
                if ui.button("Crop             C").clicked() {
                    self.set_tool(Tool::Crop);
                    ui.close();
                }
                if ui.add_enabled(self.selection.is_some(), egui::Button::new("Crop to Selection")).clicked() {
                    if let Some(s) = &self.selection {
                        let (x0, y0, x1, y1) = s.bounds;
                        self.crop_rect = Some((x0 as f32, y0 as f32, x1 as f32, y1 as f32));
                    }
                    self.apply_crop(ctx);
                    ui.close();
                }
                if ui.add_enabled(self.crop_rect.is_some(), egui::Button::new("Apply Crop       Enter")).clicked() {
                    self.apply_crop(ctx);
                    ui.close();
                }
                ui.separator();
                ui.menu_button("Adjust ▸", |ui| {
                    if ui.button("Brightness / Contrast…").clicked() {
                        self.adjust_dialog = Some(crate::app::AdjustDialog { kind: 0, a: 0.0, b: 0.0, c: 0.0 });
                        ui.close();
                    }
                    if ui.button("Hue / Saturation…").clicked() {
                        self.adjust_dialog = Some(crate::app::AdjustDialog { kind: 1, a: 0.0, b: 0.0, c: 0.0 });
                        ui.close();
                    }
                    if ui.button("Color Balance…").clicked() {
                        self.adjust_dialog = Some(crate::app::AdjustDialog { kind: 2, a: 0.0, b: 0.0, c: 0.0 });
                        ui.close();
                    }
                    ui.separator();
                    if ui.button("Grayscale").clicked() {
                        self.apply_adjust(ctx, 3, 0.0, 0.0, 0.0);
                        ui.close();
                    }
                    if ui.button("Invert").clicked() {
                        self.apply_adjust(ctx, 4, 0.0, 0.0, 0.0);
                        ui.close();
                    }
                });
                ui.separator();
                if ui.button("Rotate Image 90° CCW").clicked() {
                    self.rotate_image(ctx, false);
                    ui.close();
                }
                if ui.button("Rotate Image 90° CW").clicked() {
                    self.rotate_image(ctx, true);
                    ui.close();
                }
                if ui.button("Mirror Canvas").clicked() {
                    self.flip_image(ctx, true, true);
                    ui.close();
                }
                if ui.button("Flip Canvas Vertically").clicked() {
                    self.flip_image(ctx, false, true);
                    ui.close();
                }
                if ui.button("Mirror Layer").clicked() {
                    self.flip_image(ctx, true, false);
                    ui.close();
                }
                if ui.button("Flip Layer Vertically").clicked() {
                    self.flip_image(ctx, false, false);
                    ui.close();
                }
                ui.separator();
                ui.menu_button("Symmetry ▸", |ui| {
                    if ui.add(egui::Button::new("Symmetry X (top / bottom)   X").selected(self.sym_mode == 2)).clicked() {
                        self.toggle_sym(2);
                        ui.close();
                    }
                    if ui.add(egui::Button::new("Symmetry Y (left / right)   Y").selected(self.sym_mode == 1)).clicked() {
                        self.toggle_sym(1);
                        ui.close();
                    }
                    if ui.add(egui::Button::new("Radial Symmetry (4-way)").selected(self.sym_mode == 3)).clicked() {
                        self.toggle_sym(3);
                        ui.close();
                    }
                    if ui.add(egui::Button::new("Free Symmetry (Ruler / Ellipse guides)").selected(false)).clicked() {
                        self.toggle_ruler(ctx);
                        ui.close();
                    }
                    ui.separator();
                    if ui.add(egui::Button::new("Off").selected(self.sym_mode == 0)).clicked() {
                        self.sym_mode = 0;
                        ui.close();
                    }
                });
                ui.separator();
                if ui.button("Flatten Image").clicked() {
                    let before = self.doc.clone();
                    self.doc.flatten();
                    self.history.push_snapshot(before);
                    self.selection = None;
                    self.mark_full_dirty();
                    self.toast(ctx, "Image flattened");
                    ui.close();
                }
                if ui.button("Merge Down").clicked() {
                    let a = self.doc.active;
                    self.apply_layer_action(ctx, a, crate::app::LayerAction::MergeDown);
                    ui.close();
                }
            });

            // ================= View =================
            ui.menu_button("View", |ui| {
                if ui.button("Zoom In          Ctrl++").clicked() {
                    let r = self.last_canvas;
                    self.zoom_at(r, self.view_center_screen(r), 1.25);
                    ui.close();
                }
                if ui.button("Zoom Out         Ctrl+-").clicked() {
                    let r = self.last_canvas;
                    self.zoom_at(r, self.view_center_screen(r), 0.8);
                    ui.close();
                }
                if ui.button("100%             Ctrl+0").clicked() {
                    self.actual_size();
                    ui.close();
                }
                if ui.button("Fit to View").clicked() {
                    let r = self.last_canvas;
                    self.fit_view(r);
                    ui.close();
                }
                if ui.button("Actual Size      Ctrl+Alt+0").clicked() {
                    self.actual_size();
                    ui.close();
                }
                ui.separator();
                if ui.button("Rotate Canvas Left   9").clicked() {
                    self.rotate_view_left(ctx);
                    ui.close();
                }
                if ui.button("Rotate Canvas Right  0").clicked() {
                    self.rotate_view_right(ctx);
                    ui.close();
                }
                if ui.button("Reset Rotation").clicked() {
                    self.view_rot = 0.0;
                    let r = self.last_canvas;
                    self.fit_view(r);
                    ui.close();
                }
                ui.separator();
                if ui.button(if self.is_fullscreen { "Toggle Fullscreen Ctrl+Alt+J  ✓" } else { "Toggle Fullscreen Ctrl+Alt+J" }).clicked() {
                    self.toggle_fullscreen(ctx);
                    ui.close();
                }
                if ui.button("Toggle UI        T").clicked() {
                    self.ui_hidden = !self.ui_hidden;
                    self.flyout = None;
                    ui.close();
                }
                ui.separator();
                if ui.checkbox(&mut (self.sym_mode == 1), "Symmetry Y (left / right)").clicked() {
                    self.toggle_sym(1);
                    ui.close();
                }
                if ui.checkbox(&mut (self.sym_mode == 2), "Symmetry X (top / bottom)").clicked() {
                    self.toggle_sym(2);
                    ui.close();
                }
                ui.separator();
                let cross = self.brush_crosshair;
                if ui.checkbox(&mut self.brush_crosshair, "Brush Crosshair").changed() && cross != self.brush_crosshair {
                    self.mark_settings_dirty();
                }
                let stamp = self.brush_stamp;
                if ui.checkbox(&mut self.brush_stamp, "Brush Stamp").changed() && stamp != self.brush_stamp {
                    self.mark_settings_dirty();
                }
                ui.menu_button("Brush Outline ▸", |ui| {
                    let cur = self.outline_mode;
                    if ui.add(egui::Button::new("Auto").selected(cur == 0)).clicked() {
                        self.outline_mode = 0;
                        self.show_brush_cursor = true;
                        self.mark_settings_dirty();
                        ui.close();
                    }
                    if ui.add(egui::Button::new("Always").selected(cur == 1)).clicked() {
                        self.outline_mode = 1;
                        self.show_brush_cursor = true;
                        self.mark_settings_dirty();
                        ui.close();
                    }
                    if ui.add(egui::Button::new("Off").selected(cur == 2)).clicked() {
                        self.outline_mode = 2;
                        self.show_brush_cursor = false;
                        self.mark_settings_dirty();
                        ui.close();
                    }
                });
                ui.menu_button("Guides ▸", |ui| {
                    if ui.add(egui::Button::new("Ruler Guide          R").selected(self.ruler.is_some())).clicked() {
                        self.toggle_ruler(ctx);
                        ui.close();
                    }
                    if ui.add(egui::Button::new("Ellipse Guide        E").selected(self.ellipse_guide.is_some())).clicked() {
                        self.toggle_ellipse_guide(ctx);
                        ui.close();
                    }
                    ui.separator();
                    ui.label(egui::RichText::new("Drag the centre dot to move a guide;\ndrag its end / axis handles to resize and rotate.\nFreehand strokes snap to the guide edge.").size(10.0).color(MUTED));
                });
            });

            // ================= Window =================
            ui.menu_button("Window", |ui| {
                ui.checkbox(&mut self.show_toolbar, "Toolbar");
                ui.checkbox(&mut self.show_lagoon, "Lagoon");
                ui.checkbox(&mut self.show_color_puck, "Color Puck");
                ui.checkbox(&mut self.show_brush_puck, "Brush Puck");
                ui.separator();
                ui.checkbox(&mut self.show_brush_palette, "Brush Palette");
                ui.checkbox(&mut self.show_brush_library, "Brush Library");
                ui.checkbox(&mut self.show_layers, "Layer Editor");
                ui.checkbox(&mut self.show_color_editor, "Color Editor");
                ui.checkbox(&mut self.show_custom_colors, "Custom Colors");
                ui.separator();
                if ui.button("Collect Windows").clicked() {
                    self.reset_layout_positions();
                    self.toast(ctx, "Windows collected to their default positions");
                    ui.close();
                }
                if ui.button("Default Layout").clicked() {
                    self.show_toolbar = true;
                    self.show_lagoon = true;
                    self.show_color_puck = true;
                    self.show_brush_puck = true;
                    self.show_brush_palette = true;
                    self.show_layers = false;
                    self.show_brush_library = false;
                    self.show_color_editor = false;
                    self.show_custom_colors = false;
                    self.show_prefs = false;
                    self.lagoon = None;
                    self.puck_ring = None;
                    self.marking = None;
                    self.nav_puck = None;
                    self.sym_mode = 0;
                    self.ruler = None;
                    self.ellipse_guide = None;
                    self.reset_layout_positions();
                    let r = self.last_canvas;
                    self.fit_view(r);
                    self.toast(ctx, "Default layout restored");
                    ui.close();
                }
                ui.add_space(2.0);
                ui.label(egui::RichText::new("Drag the ⋮⋮ grips to move the toolbar, palette and pucks;\ndrag the Lagoon hollow to dock it in another corner;\ndrag window title bars to move panels.").size(10.0).color(MUTED));
            });

            // ================= Help =================
            ui.menu_button("Help", |ui| {
                if ui.button("Sketchcraft Help         F1").clicked() {
                    self.show_guide = true;
                    ui.close();
                }
                if ui.button("What's New").clicked() {
                    self.show_guide = true;
                    self.toast(ctx, "Round 8: expanded Puck rings, marking menus, touch gestures, guides & new adjustments");
                    ui.close();
                }
                ui.separator();
                if ui.button("Sketchbook Blog").clicked() {
                    self.toast(ctx, "https://help.sketchbook.com");
                    ui.close();
                }
                if ui.button("Download Free Extras").clicked() {
                    self.toast(ctx, "Import brush packs with File ▸ Import Brush Pack (.skbrushes)…");
                    ui.close();
                }
                ui.separator();
                if ui.button("About Sketchcraft").clicked() {
                    self.show_about = true;
                    ui.close();
                }
            });
        });
    }

    // ---------------- toolbar ----------------

    /// Floating toolbar drawn as a free-floating bar above the canvas. Drag its left grip (⋮⋮)
    /// to place it anywhere; its position is remembered in `settings.json`.
    pub fn ui_toolbar_floating(&mut self, ctx: &egui::Context) {
        if !self.show_toolbar || self.ui_hidden {
            self.toolbar_rect = Rect::NOTHING;
            self.toolbar_grip_rect = Rect::NOTHING;
            return;
        }
        let dragging = self.update_ui_drag(ctx, crate::app::PanelKind::Toolbar);
        let canvas = self.last_canvas;
        let default_pos = Pos2::new((canvas.center().x - 438.0).max(canvas.left() + 8.0), canvas.top() + 6.0);
        let pos = self.toolbar_pos.unwrap_or(default_pos);
        if !dragging {
            let start = ctx.input(|i| {
                if i.pointer.primary_pressed() {
                    i.pointer.interact_pos().filter(|p| self.toolbar_grip_rect.contains(*p))
                } else {
                    None
                }
            });
            if let Some(p) = start {
                if !self.toolbar_grip_rect.is_negative() {
                    self.drag_ui = Some(crate::app::UiDrag {
                        panel: crate::app::PanelKind::Toolbar,
                        start_pointer: p,
                        start_pos: pos,
                    });
                }
            }
        }
        let icon_w = 31.0;
        let mut grip_rect = Rect::NOTHING;
        let area = egui::Area::new(egui::Id::new("sc_toolbar"))
            .order(egui::Order::Middle)
            .fixed_pos(pos)
            .constrain(true)
            .show(ctx, |ui| {
                egui::Frame::new()
                    .fill(Color32::from_rgb(0xF1, 0xF2, 0xF4))
                    .corner_radius(5.0)
                    .stroke(Stroke::new(1.0, Color32::from_rgb(0xC4, 0xC7, 0xCC)))
                    .inner_margin(egui::Margin::symmetric(4, 3))
                    .show(ui, |ui| {
                        ui.spacing_mut().item_spacing = Vec2::new(2.0, 2.0);
                        ui.horizontal(|ui| {
                            // drag grip (⋮⋮)
                            let (gr, gresp) = ui.allocate_exact_size(Vec2::new(12.0, 26.0), Sense::drag());
                            grip_rect = gr;
                            let gp = ui.painter();
                            let ghover = gresp.hovered() || dragging;
                            let gcol = if ghover { ACCENT } else { Color32::from_rgb(0x8A, 0x8F, 0x96) };
                            for row in 0..3 {
                                for col in 0..2 {
                                    gp.circle_filled(
                                        Pos2::new(gr.center().x + (col as f32 - 0.5) * 4.2, gr.center().y + (row as f32 - 1.0) * 5.2),
                                        1.2,
                                        gcol,
                                    );
                                }
                            }
                            let _ = gresp.on_hover_text("Drag to move the toolbar");
                            ui.add_space(1.0);
                            let sep = |ui: &mut Ui| {
                            ui.add_space(2.0);
                            let (r, _) = ui.allocate_exact_size(Vec2::new(1.0, 24.0), Sense::hover());
                            ui.painter().line_segment(
                                [Pos2::new(r.center().x, r.top() + 1.0), Pos2::new(r.center().x, r.bottom() - 1.0)],
                                Stroke::new(1.0, Color32::from_rgb(0xC9, 0xCC, 0xD1)),
                            );
                            ui.add_space(2.0);
                        };

                        let mut tool_btn = |ui: &mut Ui, app: &mut SketchApp, t: Tool, fly: Option<crate::app::FlyoutKind>| {
                            let selected = app.tool == t;
                            let tip = match fly {
                                Some(_) => format!("{} ({}) · hold or right-click for more", t.label(), t.shortcut()),
                                None => format!("{} ({})", t.label(), t.shortcut()),
                            };
                            let resp = icon_button(ui, icon_w, selected, &tip, |p, r, c| {
                                draw_tool_icon(p, r, t, c);
                            });
                            if let Some(kind) = fly {
                                // tiny corner triangle marks a flyout group
                                let tri = vec![
                                    resp.rect.right_bottom() + Vec2::new(-3.0, -6.0),
                                    resp.rect.right_bottom() + Vec2::new(-3.0, -1.5),
                                    resp.rect.right_bottom() + Vec2::new(-7.5, -1.5),
                                ];
                                ui.painter().add(egui::Shape::convex_polygon(tri, Color32::from_rgb(0x8A, 0x8F, 0x96), Stroke::NONE));
                                if resp.secondary_clicked() {
                                    let now = ui.input(|i| i.time);
                                    app.flyout = Some(crate::app::FlyoutState {
                                        pos: resp.rect.left_bottom() + Vec2::new(0.0, 4.0),
                                        kind,
                                        opened_at: now,
                                    });
                                }
                                if resp.is_pointer_button_down_on() {
                                    let now = ui.input(|i| i.time);
                                    match app.tool_press {
                                        Some((t0, k)) if k == kind && now - t0 >= 0.40 && app.flyout.is_none() => {
                                            app.flyout = Some(crate::app::FlyoutState {
                                                pos: resp.rect.left_bottom() + Vec2::new(0.0, 4.0),
                                                kind,
                                                opened_at: now,
                                            });
                                            app.tool_press = None;
                                        }
                                        Some(_) => {}
                                        None => app.tool_press = Some((now, kind)),
                                    }
                                    if app.flyout.is_none() {
                                        // make sure frames keep coming while the button is held (long-press timer)
                                        ui.ctx().request_repaint_after(std::time::Duration::from_millis(40));
                                    }
                                } else if matches!(app.tool_press, Some((_, k)) if k == kind) {
                                    app.tool_press = None;
                                }
                            }
                            if resp.clicked() && app.flyout.is_none() {
                                app.set_tool(t);
                            }
                        };

                        // --- history, zoom ---
                        let can_undo = self.history.can_undo();
                        let can_redo = self.history.can_redo();
                        if icon_button_enabled(ui, icon_w, false, can_undo, "Undo (Ctrl+Z)", |p, r, c| draw_history_icon(p, r, false, c)).clicked() {
                            self.undo();
                        }
                        if icon_button_enabled(ui, icon_w, false, can_redo, "Redo (Ctrl+Shift+Z)", |p, r, c| draw_history_icon(p, r, true, c)).clicked() {
                            self.redo();
                        }
                        let zoom_resp = icon_button(ui, icon_w, false, "Fit to Window (Ctrl+0) · hold or right-click for zoom options", |p, r, c| {
                            draw_zoom_icon(p, r, c);
                        });
                        {
                            let tri = vec![
                                zoom_resp.rect.right_bottom() + Vec2::new(-3.0, -6.0),
                                zoom_resp.rect.right_bottom() + Vec2::new(-3.0, -1.5),
                                zoom_resp.rect.right_bottom() + Vec2::new(-7.5, -1.5),
                            ];
                            ui.painter().add(egui::Shape::convex_polygon(tri, Color32::from_rgb(0x8A, 0x8F, 0x96), Stroke::NONE));
                            if zoom_resp.secondary_clicked() {
                                let now = ui.input(|i| i.time);
                                self.flyout = Some(crate::app::FlyoutState {
                                    pos: zoom_resp.rect.left_bottom() + Vec2::new(0.0, 4.0),
                                    kind: crate::app::FlyoutKind::Zoom,
                                    opened_at: now,
                                });
                            }
                            if zoom_resp.is_pointer_button_down_on() {
                                let now = ui.input(|i| i.time);
                                match self.tool_press {
                                    Some((t0, k)) if k == crate::app::FlyoutKind::Zoom && now - t0 >= 0.40 && self.flyout.is_none() => {
                                        self.flyout = Some(crate::app::FlyoutState {
                                            pos: zoom_resp.rect.left_bottom() + Vec2::new(0.0, 4.0),
                                            kind: crate::app::FlyoutKind::Zoom,
                                            opened_at: now,
                                        });
                                        self.tool_press = None;
                                    }
                                    Some(_) => {}
                                    None => self.tool_press = Some((now, crate::app::FlyoutKind::Zoom)),
                                }
                                if self.flyout.is_none() {
                                    ctx.request_repaint_after(std::time::Duration::from_millis(40));
                                }
                            } else if matches!(self.tool_press, Some((_, crate::app::FlyoutKind::Zoom))) {
                                self.tool_press = None;
                            }
                            if zoom_resp.clicked() && self.flyout.is_none() {
                                self.apply_zoom_action(0);
                            }
                        }
                        sep(ui);
                        // --- selection tools ---
                        tool_btn(ui, self, Tool::SelectRect, Some(crate::app::FlyoutKind::Select));
                        tool_btn(ui, self, Tool::Lasso, None);
                        tool_btn(ui, self, Tool::SelectEllipse, None);
                        let has_sel = self.selection.is_some();
                        if icon_button_enabled(ui, icon_w, false, has_sel, "Deselect (Ctrl+D)", |p, r, c| draw_deselect_icon(p, r, c)).clicked() {
                            self.selection = None;
                            self.toast(ctx, "Deselected");
                        }
                        sep(ui);
                        tool_btn(ui, self, Tool::Crop, None);
                        sep(ui);
                        tool_btn(ui, self, Tool::Move, None);
                        tool_btn(ui, self, Tool::MagicWand, None);
                        tool_btn(ui, self, Tool::Text, None);
                        sep(ui);
                        tool_btn(ui, self, Tool::Brush, None);
                        tool_btn(ui, self, Tool::Eraser, None);
                        tool_btn(ui, self, Tool::Smudge, None);
                        tool_btn(ui, self, Tool::Bucket, None);
                        tool_btn(ui, self, Tool::Gradient, None);
                        tool_btn(ui, self, Tool::Pick, None);
                        sep(ui);
                        tool_btn(ui, self, Tool::Line, Some(crate::app::FlyoutKind::Shapes));
                        tool_btn(ui, self, Tool::Rect, None);
                        tool_btn(ui, self, Tool::Ellipse, None);
                        // Symmetry toggle
                        let sym = self.sym_mode == 1;
                        if icon_button(ui, icon_w, sym, "Vertical Symmetry (Y) · mirrors left / right", |p, r, c| {
                            draw_symmetry_icon(p, r, c);
                        })
                        .clicked()
                        {
                            self.toggle_sym(1);
                            let on = self.sym_mode != 0;
                            self.toast(ctx, if on { "Symmetry on" } else { "Symmetry off" });
                        }
                        sep(ui);
                        // Panels
                        let show_layers = self.show_layers;
                        if icon_button(ui, icon_w, show_layers, "Layer Editor", |p, r, c| draw_layers_icon(p, r, c)).clicked() {
                            self.show_layers = !show_layers;
                        }
                        let show_ce = self.show_color_editor;
                        if icon_button(ui, icon_w, show_ce, "Color Editor", |p, r, c| draw_color_wheel_icon(p, r, c)).clicked() {
                            self.show_color_editor = !show_ce;
                        }
                        if icon_button(ui, icon_w, self.lagoon.is_some(), "Lagoon radial menu (also right-click on the canvas)", |p, r, c| {
                            draw_lagoon_icon(p, r, c);
                        })
                        .clicked()
                        {
                            if self.lagoon.is_some() {
                                self.lagoon = None;
                            } else {
                                let r = self.last_canvas;
                                let c = Pos2::new((r.left() + 250.0).min(r.right() - 150.0), (r.bottom() - 250.0).max(r.top() + 150.0));
                                self.lagoon = Some(crate::app::LagoonState { center: c });
                            }
                        }
                        });
                    });
            });
        self.toolbar_rect = area.response.rect;
        self.toolbar_grip_rect = grip_rect;
        self.ui_toolbar_flyout(ctx);
    }

    fn ui_toolbar_flyout(&mut self, ctx: &egui::Context) {
        let Some(fl) = self.flyout else { return };
        let mut picked_tool: Option<Tool> = None;
        let mut picked_zoom: Option<u8> = None;
        let current_tool = self.tool;
        let area = egui::Area::new(egui::Id::new("toolbar_flyout"))
            .order(egui::Order::Foreground)
            .fixed_pos(fl.pos)
            .show(ctx, |ui| {
                egui::Frame::new()
                    .fill(Color32::from_rgb(0xF7, 0xF8, 0xFA))
                    .stroke(Stroke::new(1.0, BORDER))
                    .corner_radius(4.0)
                    .inner_margin(egui::Margin::same(4))
                    .show(ui, |ui| {
                        ui.set_min_width(168.0);
                        ui.spacing_mut().item_spacing = Vec2::new(4.0, 2.0);
                        match fl.kind {
                            crate::app::FlyoutKind::Zoom => {
                                for (id, label) in [
                                    (0u8, "Fit to Window        Ctrl+0"),
                                    (1, "Actual Size             Ctrl+1"),
                                    (2, "Zoom In"),
                                    (3, "Zoom Out"),
                                ] {
                                    if ui.add(egui::Button::new(label).frame(false)).clicked() {
                                        picked_zoom = Some(id);
                                    }
                                }
                            }
                            kind => {
                                ui.label(egui::RichText::new(kind.label()).size(9.5).color(MUTED));
                                for t in kind.tools() {
                                    let sel = current_tool == *t;
                                    let text = format!("{} {}", if sel { "✓" } else { " " }, t.label());
                                    let rich = if sel { egui::RichText::new(text).color(ACCENT).strong() } else { egui::RichText::new(text).color(TEXT) };
                                    if ui.add(egui::Button::new(rich).frame(false)).clicked() {
                                        picked_tool = Some(*t);
                                    }
                                    ui.label(egui::RichText::new(format!("     {}", t.shortcut())).size(8.5).color(MUTED));
                                }
                            }
                        }
                    });
            });
        self.flyout_rect = area.response.rect;
        if let Some(t) = picked_tool {
            self.set_tool(t);
            self.flyout = None;
        }
        if let Some(z) = picked_zoom {
            self.apply_zoom_action(z);
            self.flyout = None;
        }
        if self.flyout.is_some() {
            let now = ctx.input(|i| i.time);
            let pressed = ctx.input(|i| i.pointer.primary_pressed() || i.pointer.secondary_pressed());
            let pos = ctx.input(|i| i.pointer.interact_pos());
            if pressed && now - fl.opened_at > 0.25 && pos.map_or(true, |p| !self.flyout_rect.expand(5.0).contains(p)) {
                self.flyout = None;
            }
        }
    }

    // ---------------- brush palette (left panel) ----------------

    pub fn ui_brush_palette(&mut self, ui: &mut Ui, ctx: &egui::Context) {
        self.ensure_previews(ctx);
        ui.set_width(74.0);
        ui.spacing_mut().item_spacing = Vec2::new(2.0, 2.0);

        // ---- drag grip: drag this dotted strip to move the palette anywhere ----
        {
            let (grip, gresp) = ui.allocate_exact_size(Vec2::new(74.0, 10.0), Sense::drag());
            self.palette_grip = grip;
            let is_drag = matches!(self.drag_ui, Some(d) if d.panel == crate::app::PanelKind::Palette);
            let gcol = if gresp.hovered() || is_drag { ACCENT } else { Color32::from_rgb(0x9A, 0x9F, 0xA7) };
            let p = ui.painter();
            for row in 0..2 {
                for col in 0..3 {
                    p.circle_filled(
                        Pos2::new(grip.center().x + (col as f32 - 1.0) * 4.6, grip.center().y + (row as f32 - 0.5) * 4.2),
                        1.15,
                        gcol,
                    );
                }
            }
            let _ = gresp.on_hover_text("Drag to move the Brush Palette");
        }
        ui.add_space(1.0);

        // ---- tab strip: Brush Properties (sliders) | Brush Presets (grid) ----
        ui.horizontal(|ui| {
            ui.add_space(2.0);
            let tab_props = self.palette_tab == 1;
            let tab_grid = self.palette_tab == 0;
            if icon_button(ui, 33.0, tab_props, "Brush Properties (sliders)", |p, r, c| draw_sliders_icon(p, r, c)).clicked() {
                self.palette_tab = 1;
                self.palette_collapsed = false;
            }
            if icon_button(ui, 33.0, tab_grid, "Brush Presets", |p, r, c| draw_grid_icon(p, r, c)).clicked() {
                self.palette_tab = 0;
                self.palette_collapsed = false;
            }
        });
        ui.separator();

        if !self.palette_collapsed {
            match self.palette_tab {
                1 => self.ui_brush_properties(ui),
                _ => self.ui_brush_presets_grid(ui, ctx),
            }
            ui.add_space(2.0);
            ui.separator();
        }
        // ---- bottom bar: minimize / restore (the small dash of the original palette) ----
        let resp = ui
            .add_sized(
                [70.0, 16.0],
                egui::Button::new(egui::RichText::new(if self.palette_collapsed { "▾" } else { "—" }).size(12.0).color(MUTED)).frame(false),
            )
            .on_hover_text(if self.palette_collapsed { "Expand the Brush Palette" } else { "Minimize the Brush Palette" });
        if resp.clicked() {
            self.palette_collapsed = !self.palette_collapsed;
        }
    }

    fn ui_brush_presets_grid(&mut self, ui: &mut Ui, ctx: &egui::Context) {
        #[derive(Clone, Copy)]
        enum Act {
            Select,
            Properties,
            Duplicate,
            Rename,
            Delete,
            Reset,
            Library,
        }
        let mut action: Option<(usize, Act)> = None;
        egui::ScrollArea::vertical().id_salt("palette_scroll").max_height(410.0).show(ui, |ui| {
            egui::Grid::new("palette_grid").num_columns(2).spacing([2.0, 2.0]).show(ui, |ui| {
                for i in 0..self.presets.len() {
                    let selected = self.tool == Tool::Brush && self.brush_idx == i;
                    let (rect, resp) = ui.allocate_exact_size(Vec2::new(34.0, 36.0), Sense::click());
                    let painter = ui.painter().clone();
                    if selected {
                        painter.rect_filled(rect, 3, Color32::from_rgb(0xD8, 0xE7, 0xF6));
                        painter.rect_stroke(rect, 3, Stroke::new(1.2, ACCENT), StrokeKind::Inside);
                    } else if resp.hovered() {
                        painter.rect_filled(rect, 3, Color32::from_rgb(0xE7, 0xEA, 0xEE));
                    }
                    if let Some(tex) = self.preview_tex.get(&i) {
                        let img = egui::Image::new((tex.id(), Vec2::new(32.0, 26.0)));
                        img.paint_at(ui, Rect::from_center_size(rect.center(), Vec2::new(32.0, 26.0)));
                    }
                    let resp = resp.on_hover_text(format!("{}  (click to select · right-click for more)", self.presets[i].name));
                    if resp.clicked() {
                        action = Some((i, Act::Select));
                    }
                    resp.context_menu(|ui| {
                        ui.label(egui::RichText::new(&self.presets[i].name).size(11.0).strong().color(TEXT));
                        ui.separator();
                        if ui.button("Select Brush").clicked() {
                            action = Some((i, Act::Select));
                            ui.close();
                        }
                        if ui.button("Edit Properties (sliders)").clicked() {
                            action = Some((i, Act::Properties));
                            ui.close();
                        }
                        if ui.button("Open in Brush Library").clicked() {
                            action = Some((i, Act::Library));
                            ui.close();
                        }
                        ui.separator();
                        if ui.button("Duplicate").clicked() {
                            action = Some((i, Act::Duplicate));
                            ui.close();
                        }
                        if ui.button("Rename…").clicked() {
                            action = Some((i, Act::Rename));
                            ui.close();
                        }
                        if ui.add_enabled(self.presets.len() > 1, egui::Button::new("Delete")).clicked() {
                            action = Some((i, Act::Delete));
                            ui.close();
                        }
                        ui.separator();
                        if ui.add_enabled(self.presets[i].builtin, egui::Button::new("Reset to Default")).clicked() {
                            action = Some((i, Act::Reset));
                            ui.close();
                        }
                    });
                    if ((i + 1) % 2) == 0 {
                        ui.end_row();
                    }
                }
            });
        });
        if let Some((i, act)) = action {
            self.apply_brush_palette_action(ctx, i, act as u8);
        }
    }

    /// Shared implementation for the brush context menus (`kind`: 0 Select, 1 Properties,
    /// 2 Duplicate, 3 Rename, 4 Delete, 5 Reset, 6 Library).
    pub fn apply_brush_palette_action(&mut self, ctx: &egui::Context, i: usize, kind: u8) {
        if i >= self.presets.len() {
            return;
        }
        match kind {
            0 | 1 => {
                self.brush_idx = i;
                self.tool = Tool::Brush;
                self.crop_rect = None;
                if kind == 1 {
                    self.palette_tab = 1;
                    self.palette_collapsed = false;
                }
            }
            2 => {
                let mut copy = self.presets[i].clone();
                copy.name = format!("{} copy", copy.name);
                copy.builtin = false;
                self.presets.push(copy);
                self.ensure_previews(ctx);
            }
            3 => {
                self.rename_dialog = Some(crate::app::RenameDialog {
                    kind: crate::app::RenameKind::Brush(i),
                    text: self.presets[i].name.clone(),
                    select_all: true,
                });
            }
            4 => {
                if self.presets.len() > 1 {
                    self.presets.remove(i);
                    if self.brush_idx >= self.presets.len() {
                        self.brush_idx = self.presets.len() - 1;
                    } else if self.brush_idx > i {
                        self.brush_idx -= 1;
                    }
                    self.preview_tex.clear();
                    self.ensure_previews(ctx);
                }
            }
            5 => {
                let name = self.presets[i].name.clone();
                if let Some(d) = crate::brush::default_presets().into_iter().find(|d| d.name == name) {
                    self.presets[i].params = d.params;
                    self.refresh_preview(ctx, i);
                }
            }
            _ => {
                self.brush_idx = i;
                self.tool = Tool::Brush;
                self.show_brush_library = true;
                let group = self.presets[i].group;
                if let Some(gi) = crate::brush::preset_groups().iter().position(|g| *g == group) {
                    self.lib_group = gi;
                }
            }
        }
    }

    fn ui_brush_properties(&mut self, ui: &mut Ui) {
        let mut p = self.active_params();
        let mut changed = false;
        ui.spacing_mut().slider_width = 64.0;
        ui.spacing_mut().item_spacing = Vec2::new(2.0, 1.0);
        egui::ScrollArea::vertical().id_salt("props_scroll").max_height(410.0).show(ui, |ui| {
            let mut row = |ui: &mut Ui, label: &str, val: &mut f32, min: f32, max: f32, log: bool, scale: f32, suffix: &str, digits: u8| -> bool {
                ui.add_space(2.0);
                ui.label(egui::RichText::new(format!("{}  {:.*}{}", label, digits as usize, *val * scale, suffix)).size(8.5).color(MUTED));
                let mut s = egui::Slider::new(val, min..=max).show_value(false);
                if log {
                    s = s.logarithmic(true);
                }
                ui.add(s).changed()
            };
            changed |= row(ui, "Size", &mut p.size, 1.0, 400.0, true, 1.0, " px", 0);
            changed |= row(ui, "Opacity", &mut p.opacity, 0.01, 1.0, false, 100.0, "%", 0);
            changed |= row(ui, "Flow", &mut p.flow, 0.01, 1.0, false, 100.0, "%", 0);
            changed |= row(ui, "Hardness", &mut p.hardness, 0.0, 1.0, false, 100.0, "%", 0);
            changed |= row(ui, "Spacing", &mut p.spacing, 0.02, 1.0, false, 1.0, "×", 2);
            changed |= row(ui, "Roundness", &mut p.roundness, 0.05, 1.0, false, 100.0, "%", 0);
            changed |= row(ui, "Angle", &mut p.angle, 0.0, 180.0, false, 1.0, "°", 0);
            changed |= row(ui, "Smear", &mut p.smear, 0.0, 1.0, false, 100.0, "%", 0);
            changed |= row(ui, "Size Jitter", &mut p.size_jitter, 0.0, 1.0, false, 100.0, "%", 0);
            changed |= row(ui, "Flow Jitter", &mut p.flow_jitter, 0.0, 1.0, false, 100.0, "%", 0);
            changed |= row(ui, "Scatter", &mut p.scatter, 0.0, 1.0, false, 100.0, "%", 0);
            changed |= row(ui, "Stabilizer", &mut p.stabilizer, 0.0, 1.0, false, 100.0, "%", 0);
            ui.add_space(4.0);
            ui.label(egui::RichText::new(format!("Editing: {}", self.active_brush_name())).size(8.5).color(MUTED));
        });
        if changed {
            *self.active_params_mut() = p;
        }
    }

    pub fn ensure_previews(&mut self, ctx: &egui::Context) {
        for i in 0..self.presets.len() {
            if !self.preview_tex.contains_key(&i) {
                self.refresh_preview(ctx, i);
            }
        }
    }

    pub fn refresh_preview(&mut self, ctx: &egui::Context, idx: usize) {
        if idx >= self.presets.len() {
            return;
        }
        let params = &self.presets[idx].params;
        let stamp = self.presets[idx].stamp.as_deref();
        let w = 72;
        let h = 58;
        let px = preview_brush(w, h, params, [45, 49, 58], stamp);
        let img = egui::ColorImage::from_rgba_unmultiplied([w, h], &px);
        let tex = ctx.load_texture(format!("preview_{idx}_{}", ctx.input(|i| i.time)), img, egui::TextureOptions::LINEAR);
        self.preview_tex.insert(idx, tex);
    }

    // ---------------- layer editor (right panel) ----------------

    fn layer_thumb(&mut self, ctx: &egui::Context, idx: usize) -> Option<egui::TextureHandle> {
        let layer = self.doc.layers.get(idx)?;
        let w = self.doc.width;
        let h = self.doc.height;
        // cheap sample hash of the layer to know when the thumbnail is stale
        let n = layer.px.len();
        if n == 0 {
            return None;
        }
        let step = (n / 4096).max(4);
        let mut hash: u64 = 1469598103934665603;
        let mut i = 0;
        while i < n {
            hash ^= layer.px[i] as u64;
            hash = hash.wrapping_mul(1099511628211);
            i += step;
        }
        if let Some((old_hash, tex)) = self.thumbs.get(&idx) {
            if *old_hash == hash {
                return Some(tex.clone());
            }
        }
        let tw = 40usize;
        let th = 30usize;
        let mut px = vec![0u8; tw * th * 4];
        for ty in 0..th {
            for tx in 0..tw {
                let sx = (tx * w / tw).min(w - 1);
                let sy = (ty * h / th).min(h - 1);
                let si = (sy * w + sx) * 4;
                let di = (ty * tw + tx) * 4;
                let a = layer.px[si + 3] as f32 / 255.0;
                let check = if ((tx / 5) + (ty / 5)) % 2 == 0 { 235u8 } else { 210u8 };
                for c in 0..3 {
                    px[di + c] = (layer.px[si + c] as f32 * a + check as f32 * (1.0 - a)) as u8;
                }
                px[di + 3] = 255;
            }
        }
        let img = egui::ColorImage::from_rgba_unmultiplied([tw, th], &px);
        let tex = ctx.load_texture(format!("thumb_{idx}"), img, egui::TextureOptions::LINEAR);
        self.thumbs.insert(idx, (hash, tex.clone()));
        Some(tex)
    }

    pub fn ui_layers_panel(&mut self, ui: &mut Ui, ctx: &egui::Context) {
        // action buttons (same actions as the right-click context menu)
        let active = self.doc.active;
        ui.horizontal(|ui| {
            let buttons: [(&str, &str, crate::app::LayerAction); 6] = [
                ("+", "Add layer", crate::app::LayerAction::Add),
                ("❐", "Duplicate layer", crate::app::LayerAction::Duplicate),
                ("▲", "Move layer up", crate::app::LayerAction::MoveUp),
                ("▼", "Move layer down", crate::app::LayerAction::MoveDown),
                ("⇩", "Merge down", crate::app::LayerAction::MergeDown),
                ("✕", "Delete layer", crate::app::LayerAction::Delete),
            ];
            let mut clicked: Option<crate::app::LayerAction> = None;
            for (label, tip, act) in buttons {
                if ui.small_button(label).on_hover_text(tip).clicked() {
                    clicked = Some(act);
                }
            }
            if let Some(act) = clicked {
                self.apply_layer_action(ctx, active, act);
            }
        });
        ui.add_space(4.0);

        // layer rows (top layer first) — whole row is one clickable target with a context menu
        let mut row_action: Option<(usize, crate::app::LayerAction)> = None;
        let mut select_to: Option<usize> = None;
        let count = self.doc.layers.len();
        let row_w = ui.available_width().max(180.0);
        egui::ScrollArea::vertical().max_height((ui.available_height() - 150.0).max(120.0)).show(ui, |ui| {
            for display_i in 0..count {
                let idx = count - 1 - display_i;
                let (name, visible, locked, opacity, blend, is_active, builtin_locked) = {
                    let l = &self.doc.layers[idx];
                    (l.name.clone(), l.visible, l.locked, l.opacity, l.blend, self.doc.active == idx, l.locked)
                };
                let thumb = self.layer_thumb(ctx, idx);
                let (rect, resp) = ui.allocate_exact_size(Vec2::new(row_w, 46.0), Sense::click());
                // Tap-hold on a layer row opens its radial marking menu (original behaviour).
                let now_t = ctx.input(|i| i.time);
                if resp.is_pointer_button_down_on()
                    && ctx.input(|i| i.pointer.primary_pressed())
                    && self.press_hold.is_none()
                    && self.marking.is_none()
                    && self.puck_ring.is_none()
                {
                    if let Some(q) = resp.interact_pointer_pos() {
                        if q.x >= rect.left() + 24.0 && q.x <= rect.right() - 24.0 {
                            self.press_hold = Some(crate::app::PressHold {
                                kind: crate::app::HoldKind::LayerRow(idx),
                                start: q,
                                t0: now_t,
                                opened: false,
                            });
                        }
                    }
                }
                let p = ui.painter().clone();
                let bg = if is_active {
                    Color32::from_rgb(0xD8, 0xE8, 0xF8)
                } else if resp.hovered() {
                    Color32::from_rgb(0xF1, 0xF4, 0xF8)
                } else {
                    Color32::from_rgb(0xFF, 0xFF, 0xFF)
                };
                p.rect_filled(rect, 5, bg);
                p.rect_stroke(rect, 5, Stroke::new(if is_active { 1.4 } else { 1.0 }, if is_active { ACCENT } else { Color32::from_rgb(0xDF, 0xE2, 0xE6) }), StrokeKind::Inside);
                // visibility toggle on the left
                let eye_c = Pos2::new(rect.left() + 14.0, rect.center().y);
                let eye_hot = resp.hover_pos().map_or(false, |q| (q.x - rect.left()).abs() < 24.0);
                p.text(
                    eye_c,
                    Align2::CENTER_CENTER,
                    if visible { "◉" } else { "○" },
                    FontId::proportional(14.0),
                    if eye_hot { ACCENT } else if visible { TEXT } else { MUTED },
                );
                // thumbnail
                let tr = Rect::from_center_size(Pos2::new(rect.left() + 46.0, rect.center().y), Vec2::new(40.0, 30.0));
                p.rect_filled(tr, 2, Color32::from_rgb(0xEC, 0xEE, 0xF1));
                if let Some(tex) = &thumb {
                    p.image(tex.id(), tr, Rect::from_min_max(Pos2::new(0.0, 0.0), Pos2::new(1.0, 1.0)), Color32::WHITE);
                }
                p.rect_stroke(tr, 2, Stroke::new(1.0, Color32::from_rgb(0xC9, 0xCD, 0xD3)), StrokeKind::Inside);
                // name and subtitle
                p.text(
                    Pos2::new(rect.left() + 74.0, rect.center().y - 8.0),
                    Align2::LEFT_CENTER,
                    &name,
                    FontId::proportional(12.0),
                    TEXT,
                );
                p.text(
                    Pos2::new(rect.left() + 74.0, rect.center().y + 9.0),
                    Align2::LEFT_CENTER,
                    format!("{}% · {}{}", (opacity * 100.0).round() as i32, blend.label(), if builtin_locked { " · locked" } else { "" }),
                    FontId::proportional(9.5),
                    MUTED,
                );
                // lock toggle on the right
                let lock_c = Pos2::new(rect.right() - 14.0, rect.center().y);
                let lock_hot = resp.hover_pos().map_or(false, |q| (q.x - rect.right()).abs() < 24.0);
                p.text(
                    lock_c,
                    Align2::CENTER_CENTER,
                    if locked { "▣" } else { "▢" },
                    FontId::proportional(12.5),
                    if lock_hot { ACCENT } else if locked { TEXT } else { MUTED },
                );
                if self.layer_click_suppress && !self.marking.as_ref().map_or(false, |m| m.swallow_row) {
                    self.layer_click_suppress = false;
                }
                if resp.clicked() && !self.layer_click_suppress && self.marking.as_ref().map_or(true, |m| !m.swallow_row) {
                    if let Some(q) = resp.interact_pointer_pos() {
                        if q.x < rect.left() + 24.0 {
                            row_action = Some((idx, crate::app::LayerAction::ToggleVisible));
                        } else if q.x > rect.right() - 24.0 {
                            row_action = Some((idx, crate::app::LayerAction::ToggleLock));
                        } else {
                            select_to = Some(idx);
                        }
                    } else {
                        select_to = Some(idx);
                    }
                }
                if resp.double_clicked() {
                    select_to = Some(idx);
                    row_action = Some((idx, crate::app::LayerAction::Rename));
                }
                resp.context_menu(|ui| {
                    ui.label(egui::RichText::new(&name).size(11.0).strong().color(TEXT));
                    ui.separator();
                    if ui.button("New Layer").clicked() {
                        row_action = Some((idx, crate::app::LayerAction::Add));
                        ui.close();
                    }
                    if ui.button("Duplicate Layer").clicked() {
                        row_action = Some((idx, crate::app::LayerAction::Duplicate));
                        ui.close();
                    }
                    if ui.button("Rename Layer…").clicked() {
                        row_action = Some((idx, crate::app::LayerAction::Rename));
                        ui.close();
                    }
                    ui.separator();
                    if ui.add_enabled(idx + 1 < count, egui::Button::new("Move Layer Up")).clicked() {
                        row_action = Some((idx, crate::app::LayerAction::MoveUp));
                        ui.close();
                    }
                    if ui.add_enabled(idx > 0, egui::Button::new("Move Layer Down")).clicked() {
                        row_action = Some((idx, crate::app::LayerAction::MoveDown));
                        ui.close();
                    }
                    if ui.add_enabled(idx > 0, egui::Button::new("Merge Down")).clicked() {
                        row_action = Some((idx, crate::app::LayerAction::MergeDown));
                        ui.close();
                    }
                    ui.separator();
                    if ui.button(if visible { "Hide Layer" } else { "Show Layer" }).clicked() {
                        row_action = Some((idx, crate::app::LayerAction::ToggleVisible));
                        ui.close();
                    }
                    if ui.button(if locked { "Unlock Layer" } else { "Lock Layer" }).clicked() {
                        row_action = Some((idx, crate::app::LayerAction::ToggleLock));
                        ui.close();
                    }
                    if ui.button("Clear Layer").clicked() {
                        row_action = Some((idx, crate::app::LayerAction::Clear));
                        ui.close();
                    }
                    ui.separator();
                    if ui.add_enabled(count > 1, egui::Button::new("Delete Layer")).clicked() {
                        row_action = Some((idx, crate::app::LayerAction::Delete));
                        ui.close();
                    }
                    ui.add_space(2.0);
                    ui.label(egui::RichText::new("Click eye / lock on the row to toggle").size(9.5).color(MUTED));
                });
                ui.add_space(3.0);
            }
        });
        if let Some(i) = select_to {
            self.doc.active = i;
        }
        if let Some((i, act)) = row_action {
            self.apply_layer_action(ctx, i, act);
        }

        // active layer properties
        ui.separator();
        if let Some(layer) = self.doc.layers.get(self.doc.active) {
            let mut opacity = layer.opacity;
            let mut blend = layer.blend;
            let mut name = layer.name.clone();
            let mut opacity_changed = false;
            ui.horizontal(|ui| {
                ui.label(egui::RichText::new("Blend").size(11.0).color(MUTED));
                egui::ComboBox::from_id_salt("blend_combo")
                    .width(128.0)
                    .selected_text(blend.label())
                    .show_ui(ui, |ui| {
                        for m in BlendMode::ALL {
                            ui.selectable_value(&mut blend, m, m.label());
                        }
                    });
            });
            ui.horizontal(|ui| {
                ui.label(egui::RichText::new("Opacity").size(11.0).color(MUTED));
                let resp = ui.add(egui::Slider::new(&mut opacity, 0.0..=1.0).show_value(true));
                opacity_changed = resp.changed();
            });
            ui.horizontal(|ui| {
                ui.label(egui::RichText::new("Name").size(11.0).color(MUTED));
                ui.add(egui::TextEdit::singleline(&mut name).desired_width(120.0));
            });
            let a = self.doc.active;
            if let Some(l) = self.doc.layers.get_mut(a) {
                let blend_changed = l.blend != blend;
                l.blend = blend;
                l.opacity = opacity;
                if !name.trim().is_empty() && l.name != name {
                    l.name = name;
                }
                if blend_changed || opacity_changed {
                    self.mark_full_dirty();
                }
            }
        }
    }

}

/// Convert a current foreground colour to HSV and back (used when editing palette entries).
pub fn hsv_of(rgb: [u8; 3]) -> (f32, f32, f32) {
    rgb_to_hsv(rgb)
}
pub fn rgb_of(h: f32, s: f32, v: f32) -> [u8; 3] {
    hsv_to_rgb(h, s, v)
}

#[allow(dead_code)]
fn _keep(_: BrushPreset, _: fn() -> Vec<BrushPreset>) {
    let _ = default_presets();
}
