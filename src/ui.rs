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
        resp.on_hover_text(format!("{}（不可用）", tooltip))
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
        Tool::LassoFill => {
            // 柳叶笔: a filled leaf-like closed loop
            let pts: Vec<Pos2> = (0..16)
                .map(|i| {
                    let t = i as f32 / 16.0 * std::f32::consts::TAU;
                    p(0.52 + 0.34 * t.cos(), 0.50 + 0.22 * (t * 2.0).sin() * 0.5 + 0.16 * t.sin())
                })
                .collect();
            painter.add(egui::Shape::convex_polygon(pts.clone(), Color32::from_rgba_unmultiplied(color.r(), color.g(), color.b(), 90), Stroke::NONE));
            for w in pts.windows(2) {
                painter.line_segment([w[0], w[1]], st);
            }
            painter.line_segment([pts[15], pts[0]], st);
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

/// Small corner triangle marking a toolbar button that opens a secondary menu.
fn draw_flyout_triangle(ui: &mut Ui, resp: &egui::Response) {
    let tri = vec![
        resp.rect.right_bottom() + Vec2::new(-3.0, -6.0),
        resp.rect.right_bottom() + Vec2::new(-3.0, -1.5),
        resp.rect.right_bottom() + Vec2::new(-7.5, -1.5),
    ];
    ui.painter().add(egui::Shape::convex_polygon(tri, Color32::from_rgb(0x8A, 0x8F, 0x96), Stroke::NONE));
}

/// Guides icon: a slanted ruler with tick marks.
fn draw_guides_icon(p: &egui::Painter, rect: Rect, color: Color32) {
    let pnt = |x: f32, y: f32| Pos2::new(rect.left() + x * rect.width(), rect.top() + y * rect.height());
    let s = (rect.width() * 0.075).max(1.3);
    let st = Stroke::new(s, color);
    let a = pnt(0.14, 0.82);
    let b = pnt(0.86, 0.18);
    p.line_segment([a, b], st);
    let dir = (b - a).normalized();
    let n = Vec2::new(-dir.y, dir.x);
    for i in 1..=5 {
        let t = i as f32 / 6.0;
        let q = a + (b - a) * t;
        let l = if i % 2 == 0 { 0.22 } else { 0.14 };
        p.line_segment([q, q + n * rect.width() * l], Stroke::new(s * 0.8, color));
    }
}

/// Steady-stroke (stabilizer) icon: a smooth sine wave with a steady hand.
fn draw_steady_icon(p: &egui::Painter, rect: Rect, color: Color32) {
    let pnt = |x: f32, y: f32| Pos2::new(rect.left() + x * rect.width(), rect.top() + y * rect.height());
    let s = (rect.width() * 0.075).max(1.3);
    let pts: Vec<Pos2> = (0..=14)
        .map(|i| {
            let t = i as f32 / 14.0;
            let y = 0.5 + 0.22 * (t * std::f32::consts::TAU).sin() * (0.35 + 0.65 * t);
            pnt(0.12 + 0.76 * t, y)
        })
        .collect();
    p.add(egui::Shape::line(pts, Stroke::new(s, color)));
    // small damping dot at the end of the wave
    p.circle_filled(pnt(0.86, 0.5), s * 1.5, color);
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
            ui.menu_button("文件", |ui| {
                ui.menu_button("新建 ▸", |ui| {
                    if ui.button("新建空白翻页本…").clicked() {
                        self.new_document(1280, 800);
                        ui.close();
                    }
                    if ui.button("从图像序列新建翻页本…").clicked() {
                        self.dialog = Some(self.make_dialog_now(DialogKind::OpenImage));
                        ui.close();
                    }
                    ui.separator();
                    if ui.button("自定义画布大小与分辨率…   Ctrl+N").clicked() {
                        self.open_new_doc_dialog();
                        ui.close();
                    }
                    if ui.button("新建画布 1280 × 800").clicked() {
                        self.new_document(1280, 800);
                        ui.close();
                    }
                    if ui.button("新建画布 1600 × 1000").clicked() {
                        self.new_document(1600, 1000);
                        ui.close();
                    }
                    if ui.button("新建画布 800 × 800").clicked() {
                        self.new_document(800, 800);
                        ui.close();
                    }
                });
                if ui.button("打开…            Ctrl+O").clicked() {
                    self.dialog = Some(self.make_dialog_now(DialogKind::OpenProject));
                    ui.close();
                }
                let recent = self.recent_files.clone();
                ui.menu_button("最近打开 ▸", |ui| {
                    if recent.is_empty() {
                        ui.label(egui::RichText::new("没有最近打开的文件").size(11.0).color(MUTED));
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
                if ui.button("保存             Ctrl+S").clicked() {
                    if let Some(p) = self.doc.file.clone() {
                        self.save_project_path(ctx, &p);
                    } else {
                        self.dialog = Some(self.make_dialog_now(DialogKind::SaveProject));
                    }
                    ui.close();
                }
                if ui.button("另存为…         Ctrl+Shift+S").clicked() {
                    self.dialog = Some(self.make_dialog_now(DialogKind::SaveProject));
                    ui.close();
                }
                if ui.button("发送副本另存为…").clicked() {
                    self.toast(ctx, "发送副本：在保存对话框中选择文件夹和文件名，然后分享该文件");
                    self.dialog = Some(self.make_dialog_now(DialogKind::SaveProject));
                    ui.close();
                }
                ui.separator();
                if ui.button("添加图像…").clicked() {
                    self.dialog = Some(self.make_dialog_now(DialogKind::OpenImage));
                    ui.close();
                }
                if ui.button("添加图像作为帧").clicked() {
                    self.dialog = Some(self.make_dialog_now(DialogKind::OpenImage));
                    ui.close();
                }
                if ui.button("导入画笔…（PS .abr / CSP .sut / Sketchbook .skbrushes / 笔尖）").clicked() {
                    self.dialog = Some(self.make_dialog_now(DialogKind::OpenBrushes));
                    ui.close();
                }
                ui.separator();
                ui.menu_button("导出 ▸", |ui| {
                    if ui.button("PNG 图像…").clicked() {
                        self.dialog = Some(self.make_dialog_now(DialogKind::ExportPng));
                        ui.close();
                    }
                    if ui.button("TIFF 图像…").clicked() {
                        self.dialog = Some(self.make_dialog_now(DialogKind::ExportTiff));
                        ui.close();
                    }
                });
                ui.separator();
                if ui.button("页面设置…      Ctrl+Shift+P").clicked() {
                    self.toast(ctx, format!("页面设置：画布 {} × {} 像素作为页面尺寸", self.doc.width, self.doc.height));
                    ui.close();
                }
                if ui.button("打印…           Ctrl+P").clicked() {
                    self.toast(ctx, "未内置打印功能 — 请导出 PNG/TIFF 后使用图像查看器打印");
                    ui.close();
                }
                if ui.button("发送邮件…").clicked() {
                    self.toast(ctx, "未内置邮件发送功能 — 请改用“导出 ▸ PNG 图像…”");
                    ui.close();
                }
                ui.separator();
                if ui.button("退出             Ctrl+Q").clicked() {
                    ctx.send_viewport_cmd(egui::ViewportCommand::Close);
                }
            });

            // ================= Edit =================
            ui.menu_button("编辑", |ui| {
                let can_undo = self.history.can_undo();
                let can_redo = self.history.can_redo();
                if ui.add_enabled(can_undo, egui::Button::new("撤销             Ctrl+Z")).clicked() {
                    self.undo();
                    ui.close();
                }
                if ui.add_enabled(can_redo, egui::Button::new("重做             Ctrl+Y")).clicked() {
                    self.redo();
                    ui.close();
                }
                ui.separator();
                if ui.button("剪切              Ctrl+X").clicked() {
                    self.cut_selection(ctx);
                    ui.close();
                }
                if ui.button("复制             Ctrl+C").clicked() {
                    self.copy_selection(ctx);
                    ui.close();
                }
                if ui.button("复制合并      Ctrl+Shift+C").clicked() {
                    self.copy_merged(ctx);
                    ui.close();
                }
                if ui.add_enabled(self.clipboard.is_some(), egui::Button::new("粘贴            Ctrl+V")).clicked() {
                    self.paste_clipboard(ctx);
                    ui.close();
                }
                if ui.button("清除            Del").clicked() {
                    self.delete_selection(ctx);
                    ui.close();
                }
                ui.separator();
                if ui.button("全选       Ctrl+A").clicked() {
                    self.select_all(ctx);
                    ui.close();
                }
                if ui.add_enabled(self.selection.is_some(), egui::Button::new("取消选择         Ctrl+D")).clicked() {
                    self.selection = None;
                    ui.close();
                }
                if ui.add_enabled(self.selection.is_some(), egui::Button::new("反选选区 Ctrl+Shift+I")).clicked() {
                    self.invert_selection(ctx);
                    ui.close();
                }
                ui.separator();
                if ui.button("用前景色填充选区").clicked() {
                    self.fill_selection_with_fg(ctx);
                    ui.close();
                }
                ui.menu_button("选区变换 ▸", |ui| {
                    if ui.button("水平翻转").clicked() {
                        self.transform_selection(ctx, crate::app::TransformKind::FlipH);
                        ui.close();
                    }
                    if ui.button("垂直翻转").clicked() {
                        self.transform_selection(ctx, crate::app::TransformKind::FlipV);
                        ui.close();
                    }
                    ui.separator();
                    if ui.button("顺时针旋转 90°").clicked() {
                        self.transform_selection(ctx, crate::app::TransformKind::Rotate90Cw);
                        ui.close();
                    }
                    if ui.button("逆时针旋转 90°").clicked() {
                        self.transform_selection(ctx, crate::app::TransformKind::Rotate90Ccw);
                        ui.close();
                    }
                });
                ui.separator();
                if ui.button("压感响应…").clicked() {
                    self.show_stylus = true;
                    ui.close();
                }
                if ui.button("首选项…     Ctrl+,").clicked() {
                    self.show_prefs = true;
                    ui.close();
                }
            });

            // ================= Image =================
            ui.menu_button("图像", |ui| {
                if ui.button("图像大小…").clicked() {
                    self.size_dialog = Some(crate::app::SizeDialog {
                        canvas: false,
                        w: self.doc.width.to_string(),
                        h: self.doc.height.to_string(),
                        dpi: self.doc.dpi.to_string(),
                    });
                    ui.close();
                }
                if ui.button("画布大小…").clicked() {
                    self.size_dialog = Some(crate::app::SizeDialog {
                        canvas: true,
                        w: self.doc.width.to_string(),
                        h: self.doc.height.to_string(),
                        dpi: self.doc.dpi.to_string(),
                    });
                    ui.close();
                }
                ui.separator();
                if ui.button("裁剪             C").clicked() {
                    self.set_tool(Tool::Crop);
                    ui.close();
                }
                if ui.add_enabled(self.selection.is_some(), egui::Button::new("裁剪到选区")).clicked() {
                    if let Some(s) = &self.selection {
                        let (x0, y0, x1, y1) = s.bounds;
                        self.crop_rect = Some((x0 as f32, y0 as f32, x1 as f32, y1 as f32));
                    }
                    self.apply_crop(ctx);
                    ui.close();
                }
                if ui.add_enabled(self.crop_rect.is_some(), egui::Button::new("应用裁剪       Enter")).clicked() {
                    self.apply_crop(ctx);
                    ui.close();
                }
                ui.separator();
                ui.menu_button("调整 ▸", |ui| {
                    if ui.button("亮度 / 对比度…").clicked() {
                        self.adjust_dialog = Some(crate::app::AdjustDialog { kind: 0, a: 0.0, b: 0.0, c: 0.0 });
                        ui.close();
                    }
                    if ui.button("色相 / 饱和度…").clicked() {
                        self.adjust_dialog = Some(crate::app::AdjustDialog { kind: 1, a: 0.0, b: 0.0, c: 0.0 });
                        ui.close();
                    }
                    if ui.button("色彩平衡…").clicked() {
                        self.adjust_dialog = Some(crate::app::AdjustDialog { kind: 2, a: 0.0, b: 0.0, c: 0.0 });
                        ui.close();
                    }
                    ui.separator();
                    if ui.button("灰度").clicked() {
                        self.apply_adjust(ctx, 3, 0.0, 0.0, 0.0);
                        ui.close();
                    }
                    if ui.button("反相").clicked() {
                        self.apply_adjust(ctx, 4, 0.0, 0.0, 0.0);
                        ui.close();
                    }
                });
                ui.separator();
                if ui.button("图像逆时针旋转 90°").clicked() {
                    self.rotate_image(ctx, false);
                    ui.close();
                }
                if ui.button("图像顺时针旋转 90°").clicked() {
                    self.rotate_image(ctx, true);
                    ui.close();
                }
                if ui.button("水平镜像画布").clicked() {
                    self.flip_image(ctx, true, true);
                    ui.close();
                }
                if ui.button("垂直翻转画布").clicked() {
                    self.flip_image(ctx, false, true);
                    ui.close();
                }
                if ui.button("水平镜像图层").clicked() {
                    self.flip_image(ctx, true, false);
                    ui.close();
                }
                if ui.button("垂直翻转图层").clicked() {
                    self.flip_image(ctx, false, false);
                    ui.close();
                }
                ui.separator();
                ui.menu_button("对称 ▸", |ui| {
                    if ui.add(egui::Button::new("X 对称（上下）   X").selected(self.sym_mode == 2)).clicked() {
                        self.toggle_sym(2);
                        ui.close();
                    }
                    if ui.add(egui::Button::new("Y 对称（左右）   Y").selected(self.sym_mode == 1)).clicked() {
                        self.toggle_sym(1);
                        ui.close();
                    }
                    if ui.add(egui::Button::new("径向对称（四向）").selected(self.sym_mode == 3)).clicked() {
                        self.toggle_sym(3);
                        ui.close();
                    }
                    if ui.add(egui::Button::new("自由对称（标尺 / 椭圆参考线）").selected(false)).clicked() {
                        self.toggle_ruler(ctx);
                        ui.close();
                    }
                    ui.separator();
                    if ui.add(egui::Button::new("关闭").selected(self.sym_mode == 0)).clicked() {
                        self.sym_mode = 0;
                        ui.close();
                    }
                });
                ui.separator();
                if ui.button("拼合图像").clicked() {
                    let before = self.doc.clone();
                    self.doc.flatten();
                    self.history.push_snapshot(before);
                    self.selection = None;
                    self.mark_full_dirty();
                    self.toast(ctx, "图像已拼合");
                    ui.close();
                }
                if ui.button("向下合并").clicked() {
                    let a = self.doc.active;
                    self.apply_layer_action(ctx, a, crate::app::LayerAction::MergeDown);
                    ui.close();
                }
            });

            // ================= View =================
            ui.menu_button("视图", |ui| {
                if ui.button("放大          Ctrl++").clicked() {
                    let r = self.last_canvas;
                    self.zoom_at(r, self.view_center_screen(r), 1.25);
                    ui.close();
                }
                if ui.button("缩小         Ctrl+-").clicked() {
                    let r = self.last_canvas;
                    self.zoom_at(r, self.view_center_screen(r), 0.8);
                    ui.close();
                }
                if ui.button("100%             Ctrl+0").clicked() {
                    self.actual_size();
                    ui.close();
                }
                if ui.button("适合窗口").clicked() {
                    let r = self.last_canvas;
                    self.fit_view(r);
                    ui.close();
                }
                if ui.button("实际大小      Ctrl+Alt+0").clicked() {
                    self.actual_size();
                    ui.close();
                }
                ui.separator();
                if ui.button("画布左旋   9").clicked() {
                    self.rotate_view_left(ctx);
                    ui.close();
                }
                if ui.button("画布右旋  0").clicked() {
                    self.rotate_view_right(ctx);
                    ui.close();
                }
                if ui.button("重置旋转").clicked() {
                    self.view_rot = 0.0;
                    let r = self.last_canvas;
                    self.fit_view(r);
                    ui.close();
                }
                ui.separator();
                if ui.button(if self.is_fullscreen { "切换全屏 Ctrl+Alt+J  ✓" } else { "切换全屏 Ctrl+Alt+J" }).clicked() {
                    self.toggle_fullscreen(ctx);
                    ui.close();
                }
                if ui.button("显示/隐藏界面        T").clicked() {
                    self.ui_hidden = !self.ui_hidden;
                    self.flyout = None;
                    ui.close();
                }
                ui.separator();
                if ui.checkbox(&mut (self.sym_mode == 1), "Y 对称（左右）").clicked() {
                    self.toggle_sym(1);
                    ui.close();
                }
                if ui.checkbox(&mut (self.sym_mode == 2), "X 对称（上下）").clicked() {
                    self.toggle_sym(2);
                    ui.close();
                }
                ui.separator();
                let cross = self.brush_crosshair;
                if ui.checkbox(&mut self.brush_crosshair, "画笔十字准星").changed() && cross != self.brush_crosshair {
                    self.mark_settings_dirty();
                }
                let stamp = self.brush_stamp;
                if ui.checkbox(&mut self.brush_stamp, "画笔笔尖预览").changed() && stamp != self.brush_stamp {
                    self.mark_settings_dirty();
                }
                ui.menu_button("画笔轮廓 ▸", |ui| {
                    let cur = self.outline_mode;
                    if ui.add(egui::Button::new("自动").selected(cur == 0)).clicked() {
                        self.outline_mode = 0;
                        self.show_brush_cursor = true;
                        self.mark_settings_dirty();
                        ui.close();
                    }
                    if ui.add(egui::Button::new("始终").selected(cur == 1)).clicked() {
                        self.outline_mode = 1;
                        self.show_brush_cursor = true;
                        self.mark_settings_dirty();
                        ui.close();
                    }
                    if ui.add(egui::Button::new("关闭").selected(cur == 2)).clicked() {
                        self.outline_mode = 2;
                        self.show_brush_cursor = false;
                        self.mark_settings_dirty();
                        ui.close();
                    }
                });
                ui.menu_button("参考线 ▸", |ui| {
                    if ui.add(egui::Button::new("标尺参考线          R").selected(self.ruler.is_some())).clicked() {
                        self.toggle_ruler(ctx);
                        ui.close();
                    }
                    if ui.add(egui::Button::new("椭圆参考线        E").selected(self.ellipse_guide.is_some())).clicked() {
                        self.toggle_ellipse_guide(ctx);
                        ui.close();
                    }
                    ui.separator();
                    ui.label(egui::RichText::new("拖动中心圆点移动参考线；\n拖动端点 / 轴手柄可缩放和旋转。\n手绘笔触会吸附到参考线边缘。").size(10.0).color(MUTED));
                });
            });

            // ================= Window =================
            ui.menu_button("窗口", |ui| {
                ui.checkbox(&mut self.show_toolbar, "工具栏");
                ui.checkbox(&mut self.show_lagoon, "Lagoon 环形栏");
                ui.checkbox(&mut self.show_color_puck, "颜色圆盘");
                ui.checkbox(&mut self.show_brush_puck, "画笔圆盘");
                ui.separator();
                ui.checkbox(&mut self.show_brush_palette, "画笔面板");
                ui.checkbox(&mut self.show_brush_library, "画笔库");
                ui.checkbox(&mut self.show_layers, "图层面板");
                ui.checkbox(&mut self.show_color_editor, "颜色编辑器");
                ui.checkbox(&mut self.show_custom_colors, "自定义颜色");
                ui.separator();
                if ui.button("整理窗口").clicked() {
                    self.reset_layout_positions();
                    self.toast(ctx, "窗口已整理到默认位置");
                    ui.close();
                }
                if ui.button("默认布局").clicked() {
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
                    self.toast(ctx, "已恢复默认布局");
                    ui.close();
                }
                ui.add_space(2.0);
                ui.label(egui::RichText::new("拖动 ⋮⋮ 握柄可移动工具栏、画笔面板和圆盘；\n拖动 Lagoon 空心区域可停靠到其他角落；\n拖动窗口标题栏可移动面板。").size(10.0).color(MUTED));
            });

            // ================= Help =================
            ui.menu_button("帮助", |ui| {
                if ui.button("Sketchcraft 帮助         F1").clicked() {
                    self.show_guide = true;
                    ui.close();
                }
                if ui.button("更新内容").clicked() {
                    self.show_guide = true;
                    self.toast(ctx, "第 8 轮更新：展开式圆盘环、标记菜单、触控手势、参考线与新的调整功能");
                    ui.close();
                }
                ui.separator();
                if ui.button("Sketchbook 博客").clicked() {
                    self.toast(ctx, "https://help.sketchbook.com");
                    ui.close();
                }
                if ui.button("下载免费素材").clicked() {
                    self.toast(ctx, "通过“文件 ▸ 导入画笔包 (.skbrushes)…”导入画笔");
                    ui.close();
                }
                ui.separator();
                if ui.button("关于 Sketchcraft").clicked() {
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
        // Pressing on the toolbar (or Esc) dismisses the currently open flyout *before* the
        // buttons are evaluated, so clicking another group button opens its own menu on the
        // very first click instead of merely closing the previous one.
        if self.flyout.is_some() {
            let esc = ctx.input(|i| i.key_pressed(egui::Key::Escape));
            let hit_bar = ctx.input(|i| {
                (i.pointer.primary_pressed() || i.pointer.secondary_pressed())
                    && i.pointer.interact_pos().is_some_and(|p| self.toolbar_rect.expand(3.0).contains(p))
            });
            if esc || hit_bar {
                self.flyout = None;
            }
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
                            let _ = gresp.on_hover_text("拖动以移动工具栏");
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
                            let selected = app.tool == t
                                || match fly {
                                    Some(crate::app::FlyoutKind::Select) => {
                                        matches!(app.tool, Tool::SelectRect | Tool::SelectEllipse | Tool::Lasso | Tool::MagicWand)
                                    }
                                    Some(crate::app::FlyoutKind::Shapes) => matches!(app.tool, Tool::Line | Tool::Rect | Tool::Ellipse),
                                    Some(crate::app::FlyoutKind::Bucket) => matches!(app.tool, Tool::Bucket | Tool::LassoFill),
                                    _ => false,
                                };
                            let tip = match fly {
                                Some(_) => format!("{}（{}）· 长按或右键查看更多", t.label(), t.shortcut()),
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
                                match fly {
                                    Some(kind) => {
                                        // Group buttons open their secondary menu on click;
                                        // the tool itself is chosen from that menu (also marked ✓).
                                        let now = ui.input(|i| i.time);
                                        app.flyout = Some(crate::app::FlyoutState {
                                            pos: resp.rect.left_bottom() + Vec2::new(0.0, 4.0),
                                            kind,
                                            opened_at: now,
                                        });
                                    }
                                    None => app.set_tool(t),
                                }
                            }
                        };

                        // --- history, zoom ---
                        let can_undo = self.history.can_undo();
                        let can_redo = self.history.can_redo();
                        if icon_button_enabled(ui, icon_w, false, can_undo, "撤销 (Ctrl+Z)", |p, r, c| draw_history_icon(p, r, false, c)).clicked() {
                            self.undo();
                        }
                        if icon_button_enabled(ui, icon_w, false, can_redo, "重做 (Ctrl+Shift+Z)", |p, r, c| draw_history_icon(p, r, true, c)).clicked() {
                            self.redo();
                        }
                        let zoom_resp = icon_button(ui, icon_w, false, "适合窗口 (Ctrl+0) · 长按或右键查看更多缩放选项", |p, r, c| {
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
                                let now = ui.input(|i| i.time);
                                self.flyout = Some(crate::app::FlyoutState {
                                    pos: zoom_resp.rect.left_bottom() + Vec2::new(0.0, 4.0),
                                    kind: crate::app::FlyoutKind::Zoom,
                                    opened_at: now,
                                });
                            }
                        }
                        sep(ui);
                        // --- selection tools ---
                        tool_btn(ui, self, Tool::SelectRect, Some(crate::app::FlyoutKind::Select));
                        let has_sel = self.selection.is_some();
                        if icon_button_enabled(ui, icon_w, false, has_sel, "取消选择 (Ctrl+D)", |p, r, c| draw_deselect_icon(p, r, c)).clicked() {
                            self.selection = None;
                            self.toast(ctx, "已取消选择");
                        }
                        sep(ui);
                        tool_btn(ui, self, Tool::Crop, None);
                        sep(ui);
                        tool_btn(ui, self, Tool::Move, None);
                        tool_btn(ui, self, Tool::Text, None);
                        sep(ui);
                        tool_btn(ui, self, Tool::Brush, None);
                        tool_btn(ui, self, Tool::Eraser, None);
                        tool_btn(ui, self, Tool::Smudge, None);
                        tool_btn(ui, self, Tool::Bucket, Some(crate::app::FlyoutKind::Bucket));
                        tool_btn(ui, self, Tool::Gradient, Some(crate::app::FlyoutKind::Gradient));
                        tool_btn(ui, self, Tool::Pick, None);
                        sep(ui);
                        tool_btn(ui, self, Tool::Line, Some(crate::app::FlyoutKind::Shapes));
                        tool_btn(ui, self, Tool::Rect, None);
                        tool_btn(ui, self, Tool::Ellipse, None);
                        // Guides group button (ruler / ellipse guide), like Sketchbook's guide flyout.
                        let guide_on = self.ruler.is_some() || self.ellipse_guide.is_some();
                        let guide_resp = icon_button(ui, icon_w, guide_on, "辅助线 · 点击选择（标尺 / 椭圆参考线）", |p, r, c| {
                            draw_guides_icon(p, r, c);
                        });
                        draw_flyout_triangle(ui, &guide_resp);
                        if (guide_resp.clicked() || guide_resp.secondary_clicked()) && self.flyout.is_none() {
                            let now = ui.input(|i| i.time);
                            self.flyout = Some(crate::app::FlyoutState {
                                pos: guide_resp.rect.left_bottom() + Vec2::new(0.0, 4.0),
                                kind: crate::app::FlyoutKind::Guides,
                                opened_at: now,
                            });
                        }
                        // Symmetry group button: click / right-click opens the flyout, and the
                        // active mode shows a dashed axis on the canvas.
                        let sym = self.sym_mode != 0;
                        let sym_resp = icon_button(ui, icon_w, sym, "对称 · 点击选择（关闭 / 左右 / 上下 / 四向）", |p, r, c| {
                            draw_symmetry_icon(p, r, c);
                        });
                        draw_flyout_triangle(ui, &sym_resp);
                        if (sym_resp.clicked() || sym_resp.secondary_clicked()) && self.flyout.is_none() {
                            let now = ui.input(|i| i.time);
                            self.flyout = Some(crate::app::FlyoutState {
                                pos: sym_resp.rect.left_bottom() + Vec2::new(0.0, 4.0),
                                kind: crate::app::FlyoutKind::Symmetry,
                                opened_at: now,
                            });
                        }
                        // Brush stabilizer (steady stroke) group button
                        let steady_on = self.active_params().stabilizer > 0.01;
                        let steady_resp = icon_button(ui, icon_w, steady_on, "稳定器 · 点击选择强度（关闭 / 轻微 / 标准 / 强 / 极强）", |p, r, c| {
                            draw_steady_icon(p, r, c);
                        });
                        draw_flyout_triangle(ui, &steady_resp);
                        if (steady_resp.clicked() || steady_resp.secondary_clicked()) && self.flyout.is_none() {
                            let now = ui.input(|i| i.time);
                            self.flyout = Some(crate::app::FlyoutState {
                                pos: steady_resp.rect.left_bottom() + Vec2::new(0.0, 4.0),
                                kind: crate::app::FlyoutKind::Steady,
                                opened_at: now,
                            });
                        }
                        sep(ui);
                        // Panels
                        let show_layers = self.show_layers;
                        if icon_button(ui, icon_w, show_layers, "图层面板", |p, r, c| draw_layers_icon(p, r, c)).clicked() {
                            self.show_layers = !show_layers;
                        }
                        let show_ce = self.show_color_editor;
                        if icon_button(ui, icon_w, show_ce, "颜色编辑器", |p, r, c| draw_color_wheel_icon(p, r, c)).clicked() {
                            self.show_color_editor = !show_ce;
                        }
                        if icon_button(ui, icon_w, self.lagoon.is_some(), "Lagoon 环形菜单（也可在画布上点右键打开）", |p, r, c| {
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
        let mut picked_sym: Option<u8> = None;
        let mut picked_steady: Option<f32> = None;
        let mut picked_grad: Option<crate::app::GradientKind> = None;
        let mut picked_guide: Option<u8> = None;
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
                                    (0u8, "适合窗口        Ctrl+0"),
                                    (1, "实际大小             Ctrl+1"),
                                    (2, "放大"),
                                    (3, "缩小"),
                                ] {
                                    if ui.add(egui::Button::new(label).frame(false)).clicked() {
                                        picked_zoom = Some(id);
                                    }
                                }
                            }
                            crate::app::FlyoutKind::Symmetry => {
                                ui.label(egui::RichText::new("对称模式").size(9.5).color(MUTED));
                                for (code, label) in [(0u8, "关闭"), (1, "左右对称（Y）"), (2, "上下对称（X）"), (3, "四向对称")] {
                                    let sel = self.sym_mode == code;
                                    let text = format!("{} {}", if sel { "✓" } else { " " }, label);
                                    let rich = if sel { egui::RichText::new(text).color(ACCENT).strong() } else { egui::RichText::new(text).color(TEXT) };
                                    if ui.add(egui::Button::new(rich).frame(false)).clicked() {
                                        picked_sym = Some(code);
                                    }
                                }
                            }
                            crate::app::FlyoutKind::Steady => {
                                ui.label(egui::RichText::new("稳定器强度（手抖修正）").size(9.5).color(MUTED));
                                let cur = self.active_params().stabilizer;
                                for (label, v) in crate::app::STEADY_LEVELS {
                                    let sel = (cur - v).abs() < 0.03;
                                    let text = format!("{} {}", if sel { "✓" } else { " " }, label);
                                    let rich = if sel { egui::RichText::new(text).color(ACCENT).strong() } else { egui::RichText::new(text).color(TEXT) };
                                    if ui.add(egui::Button::new(rich).frame(false)).clicked() {
                                        picked_steady = Some(v);
                                    }
                                }
                            }
                            crate::app::FlyoutKind::Gradient => {
                                ui.label(egui::RichText::new("渐变类型").size(9.5).color(MUTED));
                                for (kind, label) in [(crate::app::GradientKind::Linear, "线性渐变"), (crate::app::GradientKind::Radial, "径向渐变")] {
                                    let sel = self.gradient_kind == kind && current_tool == Tool::Gradient;
                                    let text = format!("{} {}", if sel { "✓" } else { " " }, label);
                                    let rich = if sel { egui::RichText::new(text).color(ACCENT).strong() } else { egui::RichText::new(text).color(TEXT) };
                                    if ui.add(egui::Button::new(rich).frame(false)).clicked() {
                                        picked_grad = Some(kind);
                                    }
                                }
                                ui.label(egui::RichText::new("多色标渐变：在画布上拖动轴 / 色标，点轴线添加色标").size(8.5).color(MUTED));
                                if ui.add(egui::Button::new(egui::RichText::new("渐变设置…（颜色 / 过渡 / 预设）").color(ACCENT)).frame(false)).clicked() {
                                    self.show_gradient_editor = true;
                                    self.flyout = None;
                                }
                            }
                            crate::app::FlyoutKind::Bucket => {
                                ui.label(egui::RichText::new("填充 / 选区填充").size(9.5).color(MUTED));
                                for t in [Tool::Bucket, Tool::LassoFill] {
                                    let sel = current_tool == t;
                                    let text = format!("{} {}", if sel { "✓" } else { " " }, t.label());
                                    let rich = if sel { egui::RichText::new(text).color(ACCENT).strong() } else { egui::RichText::new(text).color(TEXT) };
                                    if ui.add(egui::Button::new(rich).frame(false)).clicked() {
                                        picked_tool = Some(t);
                                    }
                                    ui.label(egui::RichText::new(format!("     {}   {}", t.shortcut(), t.hint())).size(8.0).color(MUTED));
                                }
                                ui.add_space(2.0);
                                ui.label(egui::RichText::new("填充容差").size(9.5).color(MUTED));
                                ui.add(egui::Slider::new(&mut self.tolerance, 0..=255).show_value(true));
                                ui.label(egui::RichText::new("有选区时：在选区内点油漆桶 = 填充整个选区（选区填充）").size(8.5).color(MUTED));
                            }
                            crate::app::FlyoutKind::Guides => {
                                ui.label(egui::RichText::new("辅助线（画笔自动吸附）").size(9.5).color(MUTED));
                                for (code, label, key, on) in [
                                    (0u8, "标尺（直线）", "R", self.ruler.is_some()),
                                    (1, "椭圆参考线", "E", self.ellipse_guide.is_some()),
                                ] {
                                    let text = format!("{} {}     {}", if on { "✓" } else { " " }, label, key);
                                    let rich = if on { egui::RichText::new(text).color(ACCENT).strong() } else { egui::RichText::new(text).color(TEXT) };
                                    if ui.add(egui::Button::new(rich).frame(false)).clicked() {
                                        picked_guide = Some(code);
                                    }
                                }
                                ui.separator();
                                let any_guide = self.ruler.is_some() || self.ellipse_guide.is_some();
                                if ui
                                    .add_enabled(
                                        any_guide,
                                        egui::Button::new(egui::RichText::new("✕ 关闭辅助线（标尺 + 椭圆）").color(if any_guide { TEXT } else { MUTED })).frame(false),
                                    )
                                    .clicked()
                                {
                                    picked_guide = Some(2);
                                }
                                ui.label(egui::RichText::new("开启后笔触沿标尺 / 椭圆轮廓绘制；也可点击标尺上的 ✕ 关闭").size(8.5).color(MUTED));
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
                                match kind {
                                    crate::app::FlyoutKind::Select => {
                                        ui.add_space(2.0);
                                        ui.label(egui::RichText::new("魔棒容差").size(9.5).color(MUTED));
                                        ui.add(egui::Slider::new(&mut self.tolerance, 0..=255).show_value(true));
                                        ui.label(egui::RichText::new("Shift = 加选 · Alt = 减选 · 魔棒点选相近颜色区域").size(8.5).color(MUTED));
                                    }
                                    crate::app::FlyoutKind::Shapes => {
                                        ui.label(egui::RichText::new("拖动即绘制 · 按住 Shift 画直线").size(8.5).color(MUTED));
                                    }
                                    _ => {}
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
        if let Some(code) = picked_sym {
            self.sym_mode = code;
            let msg = match code {
                0 => "对称已关闭",
                1 => "左右对称已开启 — 画布中央显示虚线对称轴",
                2 => "上下对称已开启 — 画布中央显示虚线对称轴",
                _ => "四向对称已开启 — 显示两条虚线对称轴",
            };
            self.toast(ctx, msg);
            self.flyout = None;
        }
        if let Some(v) = picked_steady {
            self.active_params_mut().stabilizer = v;
            let name = crate::app::STEADY_LEVELS.iter().find(|(_, sv)| (*sv - v).abs() < 1e-3).map(|(n, _)| *n).unwrap_or("");
            self.toast(ctx, format!("稳定器：{name}"));
            self.flyout = None;
        }
        if let Some(g) = picked_guide {
            match g {
                0 => self.toggle_ruler(ctx),
                1 => self.toggle_ellipse_guide(ctx),
                _ => {
                    let had = self.ruler.is_some() || self.ellipse_guide.is_some();
                    self.ruler = None;
                    self.ellipse_guide = None;
                    self.guide_drag = None;
                    if had {
                        self.toast(ctx, "已关闭全部辅助线（标尺 / 椭圆参考线）");
                    }
                }
            }
        }
        if let Some(kind) = picked_grad {
            self.gradient_kind = kind;
            self.tool = Tool::Gradient;
            self.toast(
                ctx,
                match kind {
                    crate::app::GradientKind::Linear => "线性渐变 — 拖拽定义方向与长度（Alt：渐变到透明）",
                    crate::app::GradientKind::Radial => "径向渐变 — 从圆心拖出半径（Alt：渐变到透明）",
                },
            );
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
            let _ = gresp.on_hover_text("拖动以移动画笔面板");
        }
        ui.add_space(1.0);

        // ---- tab strip: Brush Properties (sliders) | Brush Presets (grid) ----
        ui.horizontal(|ui| {
            ui.add_space(2.0);
            let tab_props = self.palette_tab == 1;
            let tab_grid = self.palette_tab == 0;
            if icon_button(ui, 33.0, tab_props, "画笔属性（滑块）", |p, r, c| draw_sliders_icon(p, r, c)).clicked() {
                self.palette_tab = 1;
                self.palette_collapsed = false;
            }
            if icon_button(ui, 33.0, tab_grid, "画笔预设", |p, r, c| draw_grid_icon(p, r, c)).clicked() {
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
            .on_hover_text(if self.palette_collapsed { "展开画笔面板" } else { "收起画笔面板" });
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
                    let resp = resp.on_hover_text(format!("{}    （点击选择 · 右键查看更多）", self.presets[i].name));
                    if resp.clicked() {
                        action = Some((i, Act::Select));
                    }
                    resp.context_menu(|ui| {
                        ui.label(egui::RichText::new(&self.presets[i].name).size(11.0).strong().color(TEXT));
                        ui.separator();
                        if ui.button("选择画笔").clicked() {
                            action = Some((i, Act::Select));
                            ui.close();
                        }
                        if ui.button("编辑属性（滑块）").clicked() {
                            action = Some((i, Act::Properties));
                            ui.close();
                        }
                        if ui.button("在画笔库中打开").clicked() {
                            action = Some((i, Act::Library));
                            ui.close();
                        }
                        ui.separator();
                        if ui.button("创建副本").clicked() {
                            action = Some((i, Act::Duplicate));
                            ui.close();
                        }
                        if ui.button("重命名…").clicked() {
                            action = Some((i, Act::Rename));
                            ui.close();
                        }
                        if ui.add_enabled(self.presets.len() > 1, egui::Button::new("删除")).clicked() {
                            action = Some((i, Act::Delete));
                            ui.close();
                        }
                        ui.separator();
                        if ui.add_enabled(self.presets[i].builtin, egui::Button::new("恢复默认")).clicked() {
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
                copy.name = format!("{} 副本", copy.name);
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
                self.brush_tab = 0;
                self.show_brush_library = true;
                let group = self.presets[i].group.clone();
                let groups = crate::brush::preset_groups_with(&self.presets);
                if let Some(gi) = groups.iter().position(|g| g == &group) {
                    self.lib_group = gi;
                }
            }
        }
    }

    /// Create a new editable brush preset (copies the current brush, placed in the "导入" group).
    pub fn create_new_brush(&mut self, ctx: &egui::Context) {
        if self.presets.len() >= 250 {
            self.toast(ctx, "画笔数量已达上限（250）");
            return;
        }
        let mut preset = self
            .presets
            .get(self.brush_idx)
            .cloned()
            .unwrap_or_else(|| crate::brush::default_presets()[0].clone());
        let mut n = self.presets.iter().filter(|p| p.name.starts_with("新建画笔")).count() + 1;
        let mut name = format!("新建画笔 {n}");
        while self.presets.iter().any(|p| p.name == name) {
            n += 1;
            name = format!("新建画笔 {n}");
        }
        preset.name = name;
        preset.group = crate::brush::IMPORTED_GROUP.to_string();
        preset.builtin = false;
        let idx = self.presets.len();
        self.presets.push(preset);
        self.brush_idx = idx;
        self.tool = Tool::Brush;
        self.lib_group = crate::brush::preset_groups_with(&self.presets)
            .iter()
            .position(|g| g.as_str() == crate::brush::IMPORTED_GROUP)
            .unwrap_or(self.lib_group);
        self.refresh_preview(ctx, idx);
        self.toast(ctx, format!("已新建画笔「{}」— 可在右侧修改参数并重命名", self.presets[idx].name));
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
            changed |= row(ui, "大小", &mut p.size, 1.0, 400.0, true, 1.0, " 像素", 0);
            changed |= row(ui, "不透明度", &mut p.opacity, 0.01, 1.0, false, 100.0, "%", 0);
            changed |= row(ui, "流量", &mut p.flow, 0.01, 1.0, false, 100.0, "%", 0);
            changed |= row(ui, "硬度", &mut p.hardness, 0.0, 1.0, false, 100.0, "%", 0);
            changed |= row(ui, "间距", &mut p.spacing, 0.02, 2.0, false, 1.0, "×", 2);
            changed |= row(ui, "圆度", &mut p.roundness, 0.05, 1.0, false, 100.0, "%", 0);
            changed |= row(ui, "角度", &mut p.angle, -180.0, 180.0, false, 1.0, "°", 0);
            changed |= row(ui, "涂抹强度", &mut p.smear, 0.0, 1.0, false, 100.0, "%", 0);
            changed |= row(ui, "大小抖动", &mut p.size_jitter, 0.0, 1.0, false, 100.0, "%", 0);
            changed |= row(ui, "流量抖动", &mut p.flow_jitter, 0.0, 1.0, false, 100.0, "%", 0);
            changed |= row(ui, "散布", &mut p.scatter, 0.0, 1.0, false, 100.0, "%", 0);
            changed |= row(ui, "稳定器", &mut p.stabilizer, 0.0, 1.0, false, 100.0, "%", 0);
            ui.add_space(4.0);
            ui.label(egui::RichText::new(format!("正在编辑：{}", self.active_brush_name())).size(8.5).color(MUTED));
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
        // custom title bar: drag with the left button only, close with ✕
        let mut close = false;
        let mut hdr_rect = Rect::NOTHING;
        {
            let hresp = ui.horizontal(|ui| {
                ui.spacing_mut().item_spacing = Vec2::new(4.0, 2.0);
                let (gr, _) = ui.allocate_exact_size(Vec2::new(13.0, 16.0), Sense::hover());
                let gp = ui.painter();
                for row in 0..3 {
                    for col in 0..2 {
                        gp.circle_filled(
                            Pos2::new(gr.center().x + (col as f32 - 0.5) * 4.0, gr.center().y + (row as f32 - 1.0) * 5.0),
                            1.1,
                            Color32::from_rgb(0x8A, 0x8F, 0x96),
                        );
                    }
                }
                ui.label(egui::RichText::new("图层面板").size(12.5).strong().color(TEXT));
                ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                    if ui
                        .add(egui::Button::new(egui::RichText::new("✕").size(11.0).color(MUTED)).frame(false))
                        .on_hover_text("关闭图层面板")
                        .clicked()
                    {
                        close = true;
                    }
                });
            });
            hdr_rect = hresp.response.rect;
        }
        if close {
            self.show_layers = false;
            self.layers_rect = Rect::NOTHING;
            return;
        }
        if self.drag_ui.is_none() && ctx.input(|i| i.pointer.primary_pressed()) {
            if let Some(p) = ctx.input(|i| i.pointer.interact_pos()) {
                // left-drag the header (never the close button) to move the panel
                if hdr_rect.contains(p) && p.x < hdr_rect.right() - 26.0 {
                    let start_pos = self.layer_editor_pos.unwrap_or(hdr_rect.min);
                    self.drag_ui = Some(crate::app::UiDrag {
                        panel: crate::app::PanelKind::Layers,
                        start_pointer: p,
                        start_pos,
                    });
                }
            }
        }
        ui.separator();
        // action buttons (same actions as the right-click context menu)
        let active = self.doc.active;
        ui.horizontal(|ui| {
            let buttons: [(&str, &str, crate::app::LayerAction); 7] = [
                ("+", "添加图层", crate::app::LayerAction::Add),
                ("❐", "复制图层", crate::app::LayerAction::Duplicate),
                ("▲", "图层上移", crate::app::LayerAction::MoveUp),
                ("▼", "图层下移", crate::app::LayerAction::MoveDown),
                ("⇩", "向下合并", crate::app::LayerAction::MergeDown),
                ("⤵", "剪贴蒙版（只显示在下方图层范围内）", crate::app::LayerAction::ToggleClip),
                ("✕", "删除图层", crate::app::LayerAction::Delete),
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
        egui::ScrollArea::vertical().max_height(280.0).show(ui, |ui| {
            for display_i in 0..count {
                let idx = count - 1 - display_i;
                let (name, visible, locked, opacity, blend, is_active, builtin_locked, clipped) = {
                    let l = &self.doc.layers[idx];
                    (l.name.clone(), l.visible, l.locked, l.opacity, l.blend, self.doc.active == idx, l.locked, l.clip)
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
                // clipped layers are indented slightly and flagged with a ⤵ badge
                let name_x = if clipped { 86.0 } else { 74.0 };
                if clipped {
                    p.text(
                        Pos2::new(rect.left() + 73.0, rect.center().y),
                        Align2::LEFT_CENTER,
                        "⤵",
                        FontId::proportional(12.5),
                        ACCENT,
                    );
                }
                p.text(
                    Pos2::new(rect.left() + name_x, rect.center().y - 8.0),
                    Align2::LEFT_CENTER,
                    &name,
                    FontId::proportional(12.0),
                    TEXT,
                );
                p.text(
                    Pos2::new(rect.left() + name_x, rect.center().y + 9.0),
                    Align2::LEFT_CENTER,
                    format!(
                        "{}% · {}{}{}",
                        (opacity * 100.0).round() as i32,
                        blend.label(),
                        if clipped { " · 剪贴" } else { "" },
                        if builtin_locked { " · 已锁定" } else { "" }
                    ),
                    FontId::proportional(9.5),
                    if clipped { ACCENT } else { MUTED },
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
                // Right press (not click-on-release) opens the layer radial wheel immediately so the
                // user can also hold the button and drag towards a slot, like the canvas pucks.
                if self.marking.is_none() && self.puck_ring.is_none() && ctx.input(|i| i.pointer.secondary_pressed()) {
                    if let Some(q) = ctx.input(|i| i.pointer.interact_pos()) {
                        if rect.contains(q) {
                            let now = ctx.input(|i| i.time);
                            self.open_marking_secondary(crate::app::MarkingKind::LayerRow(idx), q, now, idx);
                        }
                    }
                }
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
                ui.label(egui::RichText::new("混合模式").size(11.0).color(MUTED));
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
                ui.label(egui::RichText::new("不透明度").size(11.0).color(MUTED));
                let resp = ui.add(egui::Slider::new(&mut opacity, 0.0..=1.0).show_value(true));
                opacity_changed = resp.changed();
            });
            ui.horizontal(|ui| {
                ui.label(egui::RichText::new("名称").size(11.0).color(MUTED));
                ui.add(egui::TextEdit::singleline(&mut name).desired_width(120.0));
            });
            let mut want_clip = false;
            if let Some(layer) = self.doc.layers.get(self.doc.active) {
                let mut clip = layer.clip;
                ui.horizontal(|ui| {
                    if ui.checkbox(&mut clip, "剪贴蒙版").on_hover_text("开启后只显示在下方图层的范围内").changed() {
                        want_clip = true;
                    }
                    ui.label(egui::RichText::new("⤵ 右键图层行可打开轮盘").size(9.5).color(MUTED));
                });
            }
            if want_clip {
                self.apply_layer_action(ctx, self.doc.active, crate::app::LayerAction::ToggleClip);
            }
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
