//! Canvas view: image painting, selection/shape/crop previews, brush cursor, Lagoon puck and menu,
//! and the floating colour puck.

use crate::app::{hsv_to_rgb, SketchApp, WORKSPACE_BG};
use crate::tools::Tool;
use eframe::egui::{self, Align2, Color32, FontId, Pos2, Rect, Stroke, StrokeKind, Ui, Vec2};

impl SketchApp {
    pub fn ui_canvas(&mut self, ui: &mut Ui, ctx: &egui::Context) {
        let canvas = ui.available_rect_before_wrap();
        if !self.view_ready {
            let r = canvas;
            self.fit_view(r);
        }
        self.handle_canvas(ctx, canvas);

        let painter = ui.painter_at(canvas);
        painter.rect_filled(canvas, 0, WORKSPACE_BG);

        // document rect on screen
        let origin = canvas.min + self.pan;
        let doc_size = Vec2::new(self.doc.width as f32 * self.zoom, self.doc.height as f32 * self.zoom);
        let doc_rect = Rect::from_min_size(origin, doc_size);

        // shadow + border + image
        painter.rect_filled(
            Rect::from_min_size(origin + Vec2::new(3.0, 4.0), doc_size),
            2,
            Color32::from_black_alpha(36),
        );
        if let Some(tex) = &self.tex {
            painter.image(
                tex.id(),
                doc_rect,
                Rect::from_min_max(Pos2::new(0.0, 0.0), Pos2::new(1.0, 1.0)),
                Color32::WHITE,
            );
        }
        painter.rect_stroke(doc_rect, 0, Stroke::new(1.0, Color32::from_rgb(0xA9, 0xAC, 0xB2)), StrokeKind::Outside);

        let to_screen = |x: f32, y: f32| -> Pos2 { canvas.min + self.pan + Vec2::new(x * self.zoom, y * self.zoom) };

        // ---- selection outline: true mask contour so add/subtract, lasso and wand shapes show correctly ----
        if let Some(sel) = &self.selection {
            let w = self.doc.width;
            let h = self.doc.height;
            if sel.mask.len() == w * h {
                let get = |x: i64, y: i64| -> bool {
                    if x < 0 || y < 0 || x >= w as i64 || y >= h as i64 {
                        false
                    } else {
                        sel.mask[y as usize * w + x as usize] > 127
                    }
                };
                let mut runs: Vec<(Pos2, Pos2)> = Vec::new();
                // horizontal boundary edges, merged into runs along x
                for y in 0..=h {
                    let mut run_start: Option<usize> = None;
                    for x in 0..=w {
                        let edge = x < w && (get(x as i64, y as i64 - 1) != get(x as i64, y as i64));
                        match (edge, run_start) {
                            (true, None) => run_start = Some(x),
                            (false, Some(sx)) => {
                                runs.push((to_screen(sx as f32, y as f32), to_screen(x as f32, y as f32)));
                                run_start = None;
                            }
                            _ => {}
                        }
                    }
                }
                // vertical boundary edges, merged into runs along y
                for x in 0..=w {
                    let mut run_start: Option<usize> = None;
                    for y in 0..=h {
                        let edge = y < h && (get(x as i64 - 1, y as i64) != get(x as i64, y as i64));
                        match (edge, run_start) {
                            (true, None) => run_start = Some(y),
                            (false, Some(sy)) => {
                                runs.push((to_screen(x as f32, sy as f32), to_screen(x as f32, y as f32)));
                                run_start = None;
                            }
                            _ => {}
                        }
                    }
                }
                let clip = canvas.expand(2.0);
                let dark = Stroke::new(1.6, Color32::from_rgba_unmultiplied(25, 25, 25, 200));
                let light = Stroke::new(1.0, Color32::from_rgba_unmultiplied(255, 255, 255, 235));
                for (a, b) in &runs {
                    if clip.intersects(Rect::from_two_pos(*a, *b).expand(1.5)) {
                        painter.line_segment([*a, *b], dark);
                        painter.line_segment([*a + Vec2::new(0.5, 0.5), *b + Vec2::new(0.5, 0.5)], light);
                    }
                }
            }
        }

        // ---- crop area ----
        if let Some((ax, ay, bx, by)) = self.crop_rect {
            let r = Rect::from_min_max(to_screen(ax.min(bx), ay.min(by)), to_screen(ax.max(bx), ay.max(by))).intersect(canvas);
            let dim = Color32::from_black_alpha(110);
            painter.rect_filled(Rect::from_min_max(canvas.min, Pos2::new(canvas.right(), r.top())), 0, dim);
            painter.rect_filled(Rect::from_min_max(Pos2::new(canvas.left(), r.bottom()), canvas.max), 0, dim);
            painter.rect_filled(Rect::from_min_max(Pos2::new(canvas.left(), r.top()), Pos2::new(r.left(), r.bottom())), 0, dim);
            painter.rect_filled(Rect::from_min_max(Pos2::new(r.right(), r.top()), Pos2::new(canvas.right(), r.bottom())), 0, dim);
            painter.rect_stroke(r, 0, Stroke::new(1.0, Color32::WHITE), StrokeKind::Inside);
            painter.rect_stroke(r.expand(1.0), 0, Stroke::new(1.0, Color32::from_gray(30)), StrokeKind::Outside);
            let label = format!("{:.0} × {:.0}", (ax.max(bx) - ax.min(bx)).abs(), (ay.max(by) - ay.min(by)).abs());
            let tp = Pos2::new(r.left() + 4.0, (r.top() - 18.0).max(canvas.top() + 4.0));
            painter.rect_filled(Rect::from_min_size(tp, Vec2::new(72.0, 17.0)), 3, Color32::from_black_alpha(170));
            painter.text(tp + Vec2::new(5.0, 2.5), Align2::LEFT_TOP, label, FontId::proportional(11.0), Color32::WHITE);
        }

        // ---- in-progress drag previews ----
        if let (Some(tool), Some((sx, sy)), Some((cx, cy))) = (self.drag_tool, self.drag_start, self.drag_current) {
            let a = to_screen(sx, sy);
            let b = to_screen(cx, cy);
            match tool {
                Tool::SelectRect | Tool::Crop => {
                    let r = Rect::from_two_pos(a, b);
                    painter.add(egui::Shape::dashed_line(
                        &[r.left_top(), r.right_top(), r.right_bottom(), r.left_bottom(), r.left_top()],
                        Stroke::new(1.0, Color32::from_rgb(30, 30, 30)),
                        5.0,
                        3.0,
                    ));
                    painter.add(egui::Shape::dashed_line(
                        &[
                            r.left_top() + Vec2::new(0.8, 0.8),
                            r.right_top() + Vec2::new(0.8, 0.8),
                            r.right_bottom() + Vec2::new(0.8, 0.8),
                            r.left_bottom() + Vec2::new(0.8, 0.8),
                            r.left_top() + Vec2::new(0.8, 0.8),
                        ],
                        Stroke::new(1.0, Color32::WHITE),
                        5.0,
                        3.0,
                    ));
                }
                Tool::SelectEllipse => {
                    let r = Rect::from_two_pos(a, b);
                    painter.add(egui::Shape::ellipse_stroke(r.center(), r.size() * 0.5, Stroke::new(1.0, Color32::from_rgb(30, 30, 30))));
                }
                Tool::Lasso => {
                    if self.lasso_pts.len() > 1 {
                        let pts: Vec<Pos2> = self.lasso_pts.iter().map(|&(x, y)| to_screen(x, y)).collect();
                        painter.line(pts, Stroke::new(1.2, Color32::from_rgb(30, 30, 30)));
                    }
                }
                Tool::Line | Tool::Rect | Tool::Ellipse => {
                    let fg = Color32::from_rgba_unmultiplied(self.fg[0], self.fg[1], self.fg[2], 220);
                    let w = (self.active_params().size * self.zoom).max(1.0);
                    match tool {
                        Tool::Line => {
                            painter.line_segment([a, b], Stroke::new(w, fg));
                        }
                        Tool::Rect => {
                            painter.rect_stroke(Rect::from_two_pos(a, b), 0, Stroke::new(w, fg), StrokeKind::Middle);
                        }
                        _ => {
                            let r = Rect::from_two_pos(a, b);
                            painter.add(egui::Shape::ellipse_stroke(r.center(), r.size() * 0.5, Stroke::new(w, fg)));
                        }
                    }
                }
                Tool::Gradient => {
                    let fg = Color32::from_rgb(self.fg[0], self.fg[1], self.fg[2]);
                    painter.line_segment([a, b], Stroke::new(1.5, Color32::from_rgb(40, 40, 40)));
                    painter.circle_filled(a, 4.0, fg);
                    painter.circle_stroke(a, 4.0, Stroke::new(1.0, Color32::WHITE));
                    painter.circle_filled(b, 4.0, Color32::WHITE);
                    painter.circle_stroke(b, 4.0, Stroke::new(1.0, Color32::from_rgb(40, 40, 40)));
                }
                Tool::Move => {
                    let dx = cx - sx;
                    let dy = cy - sy;
                    let label = format!("dx {:+.0}  dy {:+.0}", dx, dy);
                    let tp = Pos2::new(b.x + 14.0, b.y - 10.0);
                    painter.rect_filled(Rect::from_min_size(tp, Vec2::new(86.0, 18.0)), 3, Color32::from_black_alpha(170));
                    painter.text(tp + Vec2::new(6.0, 3.0), Align2::LEFT_TOP, label, FontId::proportional(11.0), Color32::WHITE);
                    painter.line_segment([a, b], Stroke::new(1.0, Color32::from_black_alpha(120)));
                }
                _ => {}
            }
        }

        // ---- brush cursor ----
        if self.show_brush_cursor
            && self.stroke.is_none()
            && self.drag_tool.is_none()
            && self.lagoon.is_none()
        {
            if let (Some(p), Some((dx, dy))) = (self.cursor_screen, self.cursor_doc) {
                if canvas.contains(p) && matches!(self.tool, Tool::Brush | Tool::Eraser | Tool::Smudge) {
                    let params = self.active_params();
                    let r = (params.size * 0.5 * self.zoom).clamp(1.5, 600.0);
                    let c = to_screen(dx.round(), dy.round());
                    painter.circle_stroke(c, r, Stroke::new(1.3, Color32::from_rgba_unmultiplied(20, 20, 20, 210)));
                    painter.circle_stroke(c, r + 1.0, Stroke::new(1.0, Color32::from_rgba_unmultiplied(255, 255, 255, 190)));
                    if r < 3.0 {
                        painter.circle_filled(c, 1.3, Color32::from_rgb(20, 20, 20));
                    }
                }
            }
        }

        // ---- Lagoon puck (bottom-left) and colour puck (top-right) ----
        let lagoon_puck = Pos2::new(canvas.left() + 48.0, canvas.bottom() - 48.0);
        let color_puck = Pos2::new(canvas.right() - 58.0, canvas.top() + 52.0);
        let hover_pos = ctx.input(|i| i.pointer.hover_pos());

        // lagoon puck: dark disc with a coloured brush dot and a white arc
        painter.circle_filled(lagoon_puck + Vec2::new(0.0, 2.0), 29.0, Color32::from_black_alpha(45));
        painter.circle_filled(lagoon_puck, 28.0, Color32::from_rgb(0x3A, 0x3E, 0x45));
        painter.circle_stroke(lagoon_puck, 28.0, Stroke::new(1.0, Color32::from_rgb(0xA8, 0xAD, 0xB5)));
        painter.circle_filled(lagoon_puck, 12.0, Color32::from_rgb(self.fg[0], self.fg[1], self.fg[2]));
        painter.circle_stroke(lagoon_puck, 12.0, Stroke::new(1.6, Color32::WHITE));
        painter.text(lagoon_puck + Vec2::new(0.0, -3.0), Align2::CENTER_CENTER, "◉", FontId::proportional(1.0), Color32::TRANSPARENT);
        if hover_pos.map_or(false, |p| p.distance(lagoon_puck) < 34.0) {
            painter.circle_stroke(lagoon_puck, 31.0, Stroke::new(1.5, Color32::from_rgba_unmultiplied(255, 255, 255, 180)));
        }

        // colour puck: current colour disc with a small white secondary disc
        painter.circle_filled(color_puck + Vec2::new(0.0, 2.0), 31.0, Color32::from_black_alpha(40));
        painter.circle_filled(color_puck, 30.0, Color32::from_rgb(0xF5, 0xF6, 0xF8));
        painter.circle_filled(color_puck, 26.0, Color32::from_rgb(self.fg[0], self.fg[1], self.fg[2]));
        painter.circle_stroke(color_puck, 26.0, Stroke::new(1.0, Color32::from_rgb(0x8A, 0x8F, 0x96)));
        painter.circle_stroke(color_puck, 30.0, Stroke::new(1.0, Color32::from_rgb(0xC5, 0xC8, 0xCD)));
        let sec = Pos2::new(color_puck.x + 17.0, color_puck.y + 17.0);
        painter.circle_filled(sec, 10.0, Color32::from_rgb(self.bg[0], self.bg[1], self.bg[2]));
        painter.circle_stroke(sec, 10.0, Stroke::new(1.0, Color32::from_rgb(0x6C, 0x71, 0x78)));
        if hover_pos.map_or(false, |p| p.distance(color_puck) < 38.0) {
            painter.circle_stroke(color_puck, 33.0, Stroke::new(1.5, ACCENT_LIGHT));
        }

        // ---- Lagoon radial menu ----
        if let Some(lag) = self.lagoon.clone() {
            let c = lag.center;
            painter.rect_filled(canvas, 0, Color32::from_black_alpha(28));
            let hovered_item = hover_pos.and_then(|p| self.lagoon_hit(p));
            let ring_r = 96.0;
            painter.circle_stroke(c, ring_r, Stroke::new(1.0, Color32::from_rgba_unmultiplied(60, 64, 70, 120)));
            // centre disc
            painter.circle_filled(c + Vec2::new(0.0, 3.0), 36.0, Color32::from_black_alpha(70));
            painter.circle_filled(c, 34.0, Color32::from_rgb(0x3A, 0x3E, 0x45));
            painter.circle_stroke(c, 34.0, Stroke::new(1.5, Color32::WHITE));
            painter.circle_filled(c, 16.0, Color32::from_rgb(self.fg[0], self.fg[1], self.fg[2]));
            painter.circle_stroke(c, 16.0, Stroke::new(2.0, Color32::WHITE));
            let items = Self::lagoon_items();
            for i in 0..8 {
                let a = -std::f32::consts::FRAC_PI_2 + i as f32 * std::f32::consts::TAU / 8.0;
                let ip = c + Vec2::new(a.cos(), a.sin()) * ring_r;
                let hot = hovered_item == Some(i);
                painter.circle_filled(ip + Vec2::new(0.0, 2.0), 26.0, Color32::from_black_alpha(55));
                painter.circle_filled(
                    ip,
                    25.0,
                    if hot { Color32::from_rgb(0x3F, 0x8F, 0xD8) } else { Color32::from_rgb(0xF6, 0xF7, 0xF9) },
                );
                painter.circle_stroke(ip, 25.0, Stroke::new(1.2, if hot { ACCENT_LIGHT } else { Color32::from_rgb(0xB9, 0xBD, 0xC3) }));
                // short symbol + small caption
                let (label, sym) = items[i];
                painter.text(
                    ip + Vec2::new(0.0, -5.0),
                    Align2::CENTER_CENTER,
                    sym,
                    FontId::proportional(15.0),
                    if hot { Color32::WHITE } else { Color32::from_rgb(0x2F, 0x33, 0x3A) },
                );
                painter.text(
                    ip + Vec2::new(0.0, 10.0),
                    Align2::CENTER_CENTER,
                    label,
                    FontId::proportional(8.5),
                    if hot { Color32::WHITE } else { Color32::from_rgb(0x4C, 0x51, 0x58) },
                );
            }
            painter.text(
                c + Vec2::new(0.0, -(ring_r + 34.0)),
                Align2::CENTER_CENTER,
                format!("{}  ·  {:.0} px  ·  {:.0}%", self.active_brush_name(), self.active_params().size, self.active_params().opacity * 100.0),
                FontId::proportional(11.5),
                Color32::from_rgb(0x2C, 0x30, 0x36),
            );
        }

        // Let egui know the pointer state for the canvas area (also marks usage for cursor)
        let _ = ui.allocate_rect(canvas, egui::Sense::hover());
    }

    /// Draw a small preview dot colour (used for quick reference).
    #[allow(dead_code)]
    pub fn preview_color(&self, h: f32, s: f32, v: f32) -> Color32 {
        let rgb = hsv_to_rgb(h, s, v);
        Color32::from_rgb(rgb[0], rgb[1], rgb[2])
    }
}

pub const ACCENT_LIGHT: Color32 = Color32::from_rgb(0x8C, 0xBF, 0xF0);
