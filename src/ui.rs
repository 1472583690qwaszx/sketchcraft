//! Top-level UI: menu bar, toolbar, brush palette, layer editor and status bar,
//! plus shared icon drawing helpers.

use crate::app::{hsv_to_rgb, rgb_to_hsv, DialogKind, SketchApp};
use crate::brush::{default_presets, preview_brush, BrushPreset};
use crate::doc::{BlendMode, Layer};
use crate::tools::Tool;
use eframe::egui::{self, Color32, Pos2, Rect, Sense, Stroke, StrokeKind, Ui, Vec2};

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
    let (rect, resp) = ui.allocate_exact_size(Vec2::splat(size), Sense::click());
    if ui.is_rect_visible(rect) {
        let painter = ui.painter().clone();
        let bg = if selected {
            Color32::from_rgb(0xCC, 0xE1, 0xF6)
        } else if resp.hovered() {
            Color32::from_rgb(0xE1, 0xE5, 0xEA)
        } else {
            Color32::TRANSPARENT
        };
        let cr = egui::CornerRadius::same(5);
        painter.rect_filled(rect, cr, bg);
        if selected {
            painter.rect_stroke(rect, cr, Stroke::new(1.0, ACCENT), StrokeKind::Inside);
        }
        let color = if selected { Color32::from_rgb(0x1F, 0x55, 0x8F) } else { Color32::from_rgb(0x3A, 0x3E, 0x44) };
        draw(&painter, rect.shrink(size * 0.2), color);
    }
    resp.on_hover_text(tooltip)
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
            ui.menu_button("File", |ui| {
                if ui.button("New            Ctrl+N").clicked() {
                    self.new_document(1280, 800);
                    ui.close();
                }
                if ui.button("Open Project…   Ctrl+O").clicked() {
                    self.dialog = Some(self.make_dialog_now(DialogKind::OpenProject));
                    ui.close();
                }
                if ui.button("Import Image…").clicked() {
                    self.dialog = Some(self.make_dialog_now(DialogKind::OpenImage));
                    ui.close();
                }
                if ui.button("Import Brush Pack (.skbrushes)…").clicked() {
                    self.dialog = Some(self.make_dialog_now(DialogKind::OpenBrushes));
                    ui.close();
                }
                let recent = self.recent_files.clone();
                ui.menu_button("Open Recent", |ui| {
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
                if ui.button("Save Project    Ctrl+S").clicked() {
                    if let Some(p) = self.doc.file.clone() {
                        self.save_project_path(ctx, &p);
                    } else {
                        self.dialog = Some(self.make_dialog_now(DialogKind::SaveProject));
                    }
                    ui.close();
                }
                if ui.button("Save Project As…").clicked() {
                    self.dialog = Some(self.make_dialog_now(DialogKind::SaveProject));
                    ui.close();
                }
                if ui.button("Export PNG…     Ctrl+Shift+S").clicked() {
                    self.dialog = Some(self.make_dialog_now(DialogKind::ExportPng));
                    ui.close();
                }
                if ui.button("Export TIFF…").clicked() {
                    self.dialog = Some(self.make_dialog_now(DialogKind::ExportTiff));
                    ui.close();
                }
                ui.separator();
                if ui.button("Quit").clicked() {
                    ctx.send_viewport_cmd(egui::ViewportCommand::Close);
                }
            });
            ui.menu_button("Edit", |ui| {
                let can_undo = self.history.can_undo();
                let can_redo = self.history.can_redo();
                if ui.add_enabled(can_undo, egui::Button::new("Undo            Ctrl+Z")).clicked() {
                    self.undo();
                    ui.close();
                }
                if ui.add_enabled(can_redo, egui::Button::new("Redo            Ctrl+Shift+Z")).clicked() {
                    self.redo();
                    ui.close();
                }
                ui.separator();
                if ui.button("Copy            Ctrl+C").clicked() {
                    self.copy_selection(ctx);
                    ui.close();
                }
                if ui.button("Cut             Ctrl+X").clicked() {
                    self.cut_selection(ctx);
                    ui.close();
                }
                if ui.add_enabled(self.clipboard.is_some(), egui::Button::new("Paste           Ctrl+V")).clicked() {
                    self.paste_clipboard(ctx);
                    ui.close();
                }
                ui.separator();
                let has_sel = self.selection.is_some();
                if ui.add_enabled(has_sel, egui::Button::new("Delete Selected        Del")).clicked() {
                    self.delete_selection(ctx);
                    ui.close();
                }
                if ui.add_enabled(has_sel, egui::Button::new("Fill Selection with Foreground")).clicked() {
                    self.fill_selection_with_fg(ctx);
                    ui.close();
                }
                if ui.button("Select All        Ctrl+A").clicked() {
                    self.select_all(ctx);
                    ui.close();
                }
                if ui.button("Invert Selection   Ctrl+Shift+I").clicked() {
                    self.invert_selection(ctx);
                    ui.close();
                }
                if ui.add_enabled(has_sel, egui::Button::new("Deselect        Ctrl+D")).clicked() {
                    self.selection = None;
                    ui.close();
                }
                ui.add_space(2.0);
                ui.label(egui::RichText::new("Shift-drag selection: add · Alt-drag: subtract").size(10.0).color(MUTED));
                ui.separator();
                if ui.button("Preferences…").clicked() {
                    self.show_prefs = true;
                    ui.close();
                }
            });
            ui.menu_button("Image", |ui| {
                if ui.add_enabled(self.selection.is_some(), egui::Button::new("Crop to Selection")).clicked() {
                    if let Some(s) = &self.selection {
                        let (x0, y0, x1, y1) = s.bounds;
                        self.crop_rect = Some((x0 as f32, y0 as f32, x1 as f32, y1 as f32));
                    }
                    self.apply_crop(ctx);
                    ui.close();
                }
                if ui.add_enabled(self.crop_rect.is_some(), egui::Button::new("Apply Crop        Enter")).clicked() {
                    self.apply_crop(ctx);
                    ui.close();
                }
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
                    let before = self.doc.clone();
                    if self.doc.merge_down() {
                        self.history.push_snapshot(before);
                        self.mark_full_dirty();
                        self.toast(ctx, "Merged down");
                    } else {
                        self.toast(ctx, "Nothing below to merge into");
                    }
                    ui.close();
                }
                ui.separator();
                if ui.button("Flip Horizontal").clicked() {
                    self.transform_selection(ctx, crate::app::TransformKind::FlipH);
                    ui.close();
                }
                if ui.button("Flip Vertical").clicked() {
                    self.transform_selection(ctx, crate::app::TransformKind::FlipV);
                    ui.close();
                }
                if ui.button("Rotate 90° Clockwise").clicked() {
                    self.transform_selection(ctx, crate::app::TransformKind::Rotate90Cw);
                    ui.close();
                }
                if ui.button("Rotate 90° Counter-clockwise").clicked() {
                    self.transform_selection(ctx, crate::app::TransformKind::Rotate90Ccw);
                    ui.close();
                }
                ui.label(egui::RichText::new("Transforms apply to the selection when one exists,\notherwise to the whole active layer.").size(10.0).color(MUTED));
                ui.separator();
                if ui.button("New Canvas 1280 × 800").clicked() {
                    self.new_document(1280, 800);
                    ui.close();
                }
            });
            ui.menu_button("View", |ui| {
                if ui.button("Fit to Window   Ctrl+0").clicked() {
                    let r = self.last_canvas;
                    self.fit_view(r);
                    ui.close();
                }
                if ui.button("Actual Size      Ctrl+1").clicked() {
                    self.zoom = 1.0;
                    ui.close();
                }
                if ui.button("Zoom In").clicked() {
                    self.zoom = (self.zoom * 1.25).clamp(0.05, 32.0);
                    ui.close();
                }
                if ui.button("Zoom Out").clicked() {
                    self.zoom = (self.zoom * 0.8).clamp(0.05, 32.0);
                    ui.close();
                }
                ui.separator();
                ui.checkbox(&mut self.sym, "Vertical Symmetry");
                ui.checkbox(&mut self.show_brush_cursor, "Show Brush Outline");
            });
            ui.menu_button("Window", |ui| {
                ui.checkbox(&mut self.show_toolbar, "Toolbar");
                ui.checkbox(&mut self.show_lagoon, "Lagoon");
                ui.checkbox(&mut self.show_color_puck, "Color Puck");
                ui.checkbox(&mut self.show_brush_puck, "Brush Puck");
                ui.checkbox(&mut self.show_brush_palette, "Brush Palette");
                ui.checkbox(&mut self.show_brush_library, "Brush Library");
                ui.checkbox(&mut self.show_layers, "Layer Editor");
                ui.checkbox(&mut self.show_color_editor, "Color Editor");
                ui.checkbox(&mut self.show_custom_colors, "Custom Colors");
                ui.checkbox(&mut self.show_prefs, "Preferences");
                ui.separator();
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
                    let r = self.last_canvas;
                    self.fit_view(r);
                    ui.close();
                }
            });
            ui.menu_button("Help", |ui| {
                if ui.button("Quick Guide").clicked() {
                    self.show_guide = true;
                    ui.close();
                }
                if ui.button("About Sketchcraft").clicked() {
                    self.show_about = true;
                    ui.close();
                }
            });
        });
    }

    // ---------------- toolbar ----------------

    pub fn ui_toolbar(&mut self, ui: &mut Ui, ctx: &egui::Context) {
        // Floating icon bar in the same order as the original toolbar.
        let icon_w = 31.0;
        let sep_w = 9.0;
        let bar_w = 20.0 * (icon_w + 2.0) + 6.0 * sep_w + 16.0;
        let avail = ui.available_width();
        let left = ((avail - bar_w) * 0.5).max(8.0);
        ui.horizontal(|ui| {
            ui.add_space(left);
            egui::Frame::new()
                .fill(Color32::from_rgb(0xF1, 0xF2, 0xF4))
                .corner_radius(5.0)
                .stroke(Stroke::new(1.0, Color32::from_rgb(0xC4, 0xC7, 0xCC)))
                .inner_margin(egui::Margin::symmetric(5, 3))
                .show(ui, |ui| {
                    ui.spacing_mut().item_spacing = Vec2::new(2.0, 2.0);
                    ui.horizontal(|ui| {
                        let sep = |ui: &mut Ui| {
                            ui.add_space(2.0);
                            let (r, _) = ui.allocate_exact_size(Vec2::new(1.0, 24.0), Sense::hover());
                            ui.painter().line_segment(
                                [Pos2::new(r.center().x, r.top() + 1.0), Pos2::new(r.center().x, r.bottom() - 1.0)],
                                Stroke::new(1.0, Color32::from_rgb(0xC9, 0xCC, 0xD1)),
                            );
                            ui.add_space(2.0);
                        };

                        let mut tool_btn = |ui: &mut Ui, app: &mut SketchApp, t: Tool| {
                            let selected = app.tool == t;
                            let resp = icon_button(ui, icon_w, selected, &format!("{} ({})", t.label(), t.shortcut()), |p, r, c| {
                                draw_tool_icon(p, r, t, c);
                            });
                            if resp.clicked() {
                                app.set_tool(t);
                            }
                        };

                        tool_btn(ui, self, Tool::Crop);
                        sep(ui);
                        tool_btn(ui, self, Tool::SelectRect);
                        tool_btn(ui, self, Tool::SelectEllipse);
                        tool_btn(ui, self, Tool::Lasso);
                        sep(ui);
                        tool_btn(ui, self, Tool::Move);
                        tool_btn(ui, self, Tool::MagicWand);
                        tool_btn(ui, self, Tool::Text);
                        sep(ui);
                        tool_btn(ui, self, Tool::Brush);
                        tool_btn(ui, self, Tool::Eraser);
                        tool_btn(ui, self, Tool::Bucket);
                        tool_btn(ui, self, Tool::Gradient);
                        tool_btn(ui, self, Tool::Pick);
                        sep(ui);
                        // Symmetry toggle
                        let sym = self.sym;
                        let resp = icon_button(ui, icon_w, sym, "Vertical Symmetry", |p, r, c| {
                            draw_symmetry_icon(p, r, c);
                        });
                        if resp.clicked() {
                            self.sym = !sym;
                        }
                        tool_btn(ui, self, Tool::Smudge);
                        sep(ui);
                        tool_btn(ui, self, Tool::Line);
                        tool_btn(ui, self, Tool::Rect);
                        tool_btn(ui, self, Tool::Ellipse);
                        sep(ui);
                        // Layers toggle
                        let show_layers = self.show_layers;
                        let resp = icon_button(ui, icon_w, show_layers, "Layer Editor", |p, r, c| {
                            draw_layers_icon(p, r, c);
                        });
                        if resp.clicked() {
                            self.show_layers = !show_layers;
                        }
                        // Color Editor toggle
                        let show_ce = self.show_color_editor;
                        let resp = icon_button(ui, icon_w, show_ce, "Color Editor", |p, r, c| {
                            draw_color_wheel_icon(p, r, c);
                        });
                        if resp.clicked() {
                            self.show_color_editor = !show_ce;
                        }
                        // Lagoon radial menu
                        let resp = icon_button(ui, icon_w, self.lagoon.is_some(), "Lagoon", |p, r, c| {
                            draw_lagoon_icon(p, r, c);
                        });
                        if resp.clicked() {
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
        let _ = ctx;
    }

    // ---------------- brush palette (left panel) ----------------

    pub fn ui_brush_palette(&mut self, ui: &mut Ui, ctx: &egui::Context) {
        self.ensure_previews(ctx);
        ui.set_width(82.0);
        ui.horizontal(|ui| {
            ui.add_space(1.0);
            ui.label(egui::RichText::new("BRUSHES").size(8.0).color(MUTED).strong());
            ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                if ui
                    .add(egui::Button::new(egui::RichText::new("⚙").size(12.0)).frame(false))
                    .on_hover_text("Open the Brush Library")
                    .clicked()
                {
                    self.show_brush_library = true;
                }
            });
        });
        ui.add_space(1.0);
        ui.separator();
        ui.add_space(1.0);
        egui::ScrollArea::vertical().id_salt("palette_scroll").max_height(430.0).show(ui, |ui| {
            egui::Grid::new("palette_grid").num_columns(2).spacing([2.0, 2.0]).show(ui, |ui| {
                for i in 0..self.presets.len() {
                    let selected = self.tool == Tool::Brush && self.brush_idx == i;
                    let (rect, resp) = ui.allocate_exact_size(Vec2::new(40.0, 36.0), Sense::click());
                    let painter = ui.painter().clone();
                    if selected {
                        painter.rect_filled(rect, 3, Color32::from_rgb(0xD8, 0xE7, 0xF6));
                        painter.rect_stroke(rect, 3, Stroke::new(1.2, ACCENT), StrokeKind::Inside);
                    } else if resp.hovered() {
                        painter.rect_filled(rect, 3, Color32::from_rgb(0xE7, 0xEA, 0xEE));
                    }
                    if let Some(tex) = self.preview_tex.get(&i) {
                        let img = egui::Image::new((tex.id(), Vec2::new(36.0, 26.0)));
                        img.paint_at(ui, Rect::from_center_size(rect.center(), Vec2::new(36.0, 26.0)));
                    }
                    if resp.on_hover_text(self.presets[i].name.clone()).clicked() {
                        self.brush_idx = i;
                        self.tool = Tool::Brush;
                        self.crop_rect = None;
                    }
                    if ((i + 1) % 2) == 0 {
                        ui.end_row();
                    }
                }
            });
        });
        ui.add_space(2.0);
        ui.separator();
        ui.horizontal(|ui| {
            let resp = ui
                .add(egui::Button::new(egui::RichText::new("⌄").size(13.0)).frame(false))
                .on_hover_text("More brushes — open the Brush Library");
            if resp.clicked() {
                self.show_brush_library = true;
            }
        });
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
        // action buttons
        ui.horizontal(|ui| {
            if ui.small_button("+").on_hover_text("Add layer").clicked() {
                let before = self.doc.clone();
                let a = self.doc.active + 1;
                let layer = Layer::new(&format!("Layer {}", self.doc.layers.len()), self.doc.width, self.doc.height);
                self.doc.insert_layer(a, layer);
                self.history.push_snapshot(before);
                self.mark_full_dirty();
            }
            if ui.small_button("❐").on_hover_text("Duplicate layer").clicked() {
                let before = self.doc.clone();
                let a = self.doc.active;
                if let Some(src) = self.doc.layers.get(a).cloned() {
                    let mut nl = src.clone();
                    nl.name = format!("{} copy", src.name);
                    self.doc.insert_layer(a + 1, nl);
                    self.history.push_snapshot(before);
                    self.mark_full_dirty();
                }
            }
            if ui.small_button("▲").on_hover_text("Move layer up").clicked() {
                let a = self.doc.active;
                if a + 1 < self.doc.layers.len() {
                    let before = self.doc.clone();
                    self.doc.layers.swap(a, a + 1);
                    self.doc.active = a + 1;
                    self.history.push_snapshot(before);
                    self.mark_full_dirty();
                }
            }
            if ui.small_button("▼").on_hover_text("Move layer down").clicked() {
                let a = self.doc.active;
                if a > 0 {
                    let before = self.doc.clone();
                    self.doc.layers.swap(a, a - 1);
                    self.doc.active = a - 1;
                    self.history.push_snapshot(before);
                    self.mark_full_dirty();
                }
            }
            if ui.small_button("⇩").on_hover_text("Merge down").clicked() {
                let before = self.doc.clone();
                if self.doc.merge_down() {
                    self.history.push_snapshot(before);
                    self.mark_full_dirty();
                    self.toast(ctx, "Merged down");
                }
            }
            if ui.small_button("✕").on_hover_text("Delete layer").clicked() {
                if self.doc.layers.len() > 1 {
                    let before = self.doc.clone();
                    let a = self.doc.active;
                    self.doc.layers.remove(a);
                    self.doc.active = a.saturating_sub(1).min(self.doc.layers.len() - 1);
                    self.history.push_snapshot(before);
                    self.mark_full_dirty();
                } else {
                    self.toast(ctx, "The last layer can't be deleted");
                }
            }
        });
        ui.add_space(4.0);

        // layer rows (top layer first)
        let mut select_to: Option<usize> = None;
        let mut toggle_vis: Option<usize> = None;
        let mut toggle_lock: Option<usize> = None;
        let count = self.doc.layers.len();
        egui::ScrollArea::vertical().max_height((ui.available_height() - 150.0).max(120.0)).show(ui, |ui| {
            for display_i in 0..count {
                let idx = count - 1 - display_i;
                let (name, visible, locked, opacity, blend, active) = {
                    let l = &self.doc.layers[idx];
                    (l.name.clone(), l.visible, l.locked, l.opacity, l.blend, self.doc.active == idx)
                };
                let thumb = self.layer_thumb(ctx, idx);
                let fill = if active { Color32::from_rgb(0xD8, 0xE8, 0xF8) } else { Color32::from_rgb(0xFF, 0xFF, 0xFF) };
                let frame = egui::Frame::new()
                    .fill(fill)
                    .corner_radius(5)
                    .inner_margin(egui::Margin::symmetric(5, 4))
                    .stroke(Stroke::new(1.0, if active { ACCENT } else { Color32::from_rgb(0xDF, 0xE2, 0xE6) }));
                frame.show(ui, |ui| {
                    ui.horizontal(|ui| {
                        let vis_lbl = if visible { "◉" } else { "○" };
                        if ui.add(egui::Button::new(egui::RichText::new(vis_lbl).size(13.0)).frame(false)).on_hover_text("Show / hide").clicked() {
                            toggle_vis = Some(idx);
                        }
                        let thumb_resp = if let Some(tex) = &thumb {
                            ui.add(egui::Image::new((tex.id(), Vec2::new(40.0, 30.0))).sense(Sense::click()))
                        } else {
                            ui.allocate_exact_size(Vec2::new(40.0, 30.0), Sense::click()).1
                        };
                        if thumb_resp.clicked() {
                            select_to = Some(idx);
                        }
                        ui.vertical(|ui| {
                            ui.set_width(ui.available_width() - 22.0);
                            let name_resp = ui.add(egui::Label::new(egui::RichText::new(&name).size(12.0).color(TEXT)).sense(Sense::click()));
                            if name_resp.clicked() {
                                select_to = Some(idx);
                            }
                            let sub = format!("{}% · {}", (opacity * 100.0).round() as i32, blend.label());
                            ui.label(egui::RichText::new(sub).size(9.5).color(MUTED));
                        });
                        let lock_lbl = if locked { "▣" } else { "▢" };
                        if ui.add(egui::Button::new(egui::RichText::new(lock_lbl).size(12.0)).frame(false)).on_hover_text("Lock / unlock").clicked() {
                            toggle_lock = Some(idx);
                        }
                    });
                });
                ui.add_space(3.0);
            }
        });
        if let Some(i) = select_to {
            self.doc.active = i;
        }
        if let Some(i) = toggle_vis {
            if let Some(l) = self.doc.layers.get_mut(i) {
                l.visible = !l.visible;
                self.doc.modified = true;
                self.mark_full_dirty();
            }
        }
        if let Some(i) = toggle_lock {
            if let Some(l) = self.doc.layers.get_mut(i) {
                l.locked = !l.locked;
                self.doc.modified = true;
            }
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
                if opacity_changed {
                    // opacity dragged: no undo entry, just changes the look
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
