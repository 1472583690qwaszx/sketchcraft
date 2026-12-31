//! Canvas view: document image, selection / shape / crop previews, brush outline,
//! the on-canvas Brush Puck and Color Puck, the bottom-left Lagoon arc and radial menu,
//! plus the transient toast pill and view hint.

use crate::app::{hsv_to_rgb, SketchApp, WORKSPACE_BG};
use crate::tools::Tool;
use crate::ui::ACCENT;
use eframe::egui::{self, Align2, Color32, FontId, Pos2, Rect, Stroke, StrokeKind, Ui, Vec2};

/// Centre of the floating Brush Puck (top-left of the canvas).
pub fn brush_puck_pos(canvas: Rect) -> Pos2 {
    Pos2::new(canvas.left() + 150.0, canvas.top() + 54.0)
}

/// Centre of the floating Color Puck, right next to the Brush Puck.
pub fn color_puck_pos(canvas: Rect) -> Pos2 {
    Pos2::new(canvas.left() + 250.0, canvas.top() + 57.0)
}

/// Geometry centre of the bottom-left Lagoon arc (slightly outside the canvas corner).
pub fn lagoon_arc_center(canvas: Rect) -> Pos2 {
    Pos2::new(canvas.left() + 14.0, canvas.bottom() + 40.0)
}

/// Five quick-action buttons sitting on the Lagoon arc.
pub fn lagoon_arc_buttons(canvas: Rect) -> [(Pos2, &'static str); 5] {
    let lc = lagoon_arc_center(canvas);
    let radius = 162.0f32;
    let angles = [-84.0f32, -68.0, -52.0, -36.0, -20.0];
    let labels = ["Undo", "Redo", "Brush Library", "Color Editor", "Lagoon"];
    [
        (arc_point(lc, radius, angles[0]), labels[0]),
        (arc_point(lc, radius, angles[1]), labels[1]),
        (arc_point(lc, radius, angles[2]), labels[2]),
        (arc_point(lc, radius, angles[3]), labels[3]),
        (arc_point(lc, radius, angles[4]), labels[4]),
    ]
}

fn arc_point(center: Pos2, radius: f32, deg: f32) -> Pos2 {
    let a = deg.to_radians();
    center + Vec2::new(a.cos() * radius, a.sin() * radius)
}

fn hover_pos(ctx: &egui::Context) -> Option<Pos2> {
    ctx.input(|i| i.pointer.hover_pos())
}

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

        // soft shadow + border + image
        painter.rect_filled(
            Rect::from_min_size(origin + Vec2::new(2.0, 3.0), doc_size),
            1,
            Color32::from_black_alpha(26),
        );
        painter.rect_filled(
            Rect::from_min_size(origin + Vec2::new(0.0, 1.5), doc_size),
            1,
            Color32::from_black_alpha(14),
        );
        if let Some(tex) = &self.tex {
            painter.image(
                tex.id(),
                doc_rect,
                Rect::from_min_max(Pos2::new(0.0, 0.0), Pos2::new(1.0, 1.0)),
                Color32::WHITE,
            );
        }
        painter.rect_stroke(doc_rect, 0, Stroke::new(1.0, Color32::from_rgb(0xC3, 0xC6, 0xCA)), StrokeKind::Outside);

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

        // ---- geometry for floating widgets ----
        let brush_puck = brush_puck_pos(canvas);
        let color_puck = color_puck_pos(canvas);
        let lag_center = lagoon_arc_center(canvas);
        let lag_buttons = lagoon_arc_buttons(canvas);
        let hover = hover_pos(ctx);

        // ---- brush outline cursor ----
        if self.show_brush_cursor
            && self.stroke.is_none()
            && self.drag_tool.is_none()
            && self.lagoon.is_none()
        {
            if let (Some(p), Some((dx, dy))) = (self.cursor_screen, self.cursor_doc) {
                let over_puck = (self.show_brush_puck && p.distance(brush_puck) < 46.0)
                    || (self.show_color_puck && p.distance(color_puck) < 44.0);
                let over_arc = if self.show_lagoon {
                    let v = p - lag_center;
                    let ang = v.y.atan2(v.x);
                    let d = v.length();
                    ang >= -std::f32::consts::FRAC_PI_2 - 0.12 && ang <= 0.12 && d >= 112.0 && d <= 206.0
                } else {
                    false
                };
                if canvas.contains(p) && !over_puck && !over_arc && matches!(self.tool, Tool::Brush | Tool::Eraser | Tool::Smudge) {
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

        // ---- bottom-left Lagoon arc (quick actions + handle to open the radial menu) ----
        if self.show_lagoon {
            let r_in = 128.0f32;
            let r_out = 194.0f32;
            let seg = 36usize;
            let fill = Color32::from_rgb(0xF4, 0xF5, 0xF6);
            let edge = Color32::from_rgb(0xC5, 0xC8, 0xCD);
            let mut outer_pts: Vec<Pos2> = Vec::with_capacity(seg + 1);
            let mut inner_pts: Vec<Pos2> = Vec::with_capacity(seg + 1);
            for i in 0..=seg {
                let a = -std::f32::consts::FRAC_PI_2 + std::f32::consts::FRAC_PI_2 * (i as f32 / seg as f32);
                let dir = Vec2::new(a.cos(), a.sin());
                outer_pts.push(lag_center + dir * r_out);
                inner_pts.push(lag_center + dir * r_in);
            }
            let mut mesh = egui::Mesh::default();
            for i in 0..seg {
                let base = mesh.vertices.len() as u32;
                for pt in [outer_pts[i], outer_pts[i + 1], inner_pts[i + 1], inner_pts[i]] {
                    mesh.vertices.push(egui::epaint::Vertex {
                        pos: pt,
                        uv: egui::epaint::WHITE_UV,
                        color: fill,
                    });
                }
                mesh.indices.extend_from_slice(&[base, base + 1, base + 2, base, base + 2, base + 3]);
            }
            painter.add(mesh);
            painter.line(outer_pts.clone(), Stroke::new(1.0, edge));
            painter.line(inner_pts.clone(), Stroke::new(1.0, edge));
            painter.line_segment([outer_pts[0], inner_pts[0]], Stroke::new(1.0, edge));
            painter.line_segment([*outer_pts.last().unwrap(), *inner_pts.last().unwrap()], Stroke::new(1.0, edge));

            let symbols = ["↶", "↷", "✎", "◑", "◉"];
            for (i, (bp, _)) in lag_buttons.iter().enumerate() {
                let hot = hover.map_or(false, |p| p.distance(*bp) <= 23.0);
                painter.circle_filled(*bp + Vec2::new(0.0, 1.5), 18.5, Color32::from_black_alpha(24));
                painter.circle_filled(*bp, 18.0, if hot { ACCENT_LIGHT } else { Color32::WHITE });
                painter.circle_stroke(*bp, 18.0, Stroke::new(1.0, if hot { ACCENT } else { Color32::from_rgb(0xB4, 0xB8, 0xBE) }));
                painter.text(
                    *bp + Vec2::new(0.0, 0.5),
                    Align2::CENTER_CENTER,
                    symbols[i],
                    FontId::proportional(17.0),
                    if hot { Color32::WHITE } else { Color32::from_rgb(0x3B, 0x3F, 0x45) },
                );
            }
            // corner handle: opens the radial Lagoon menu
            let handle = Pos2::new(canvas.left() + 20.0, canvas.bottom() - 20.0);
            let hot = hover.map_or(false, |p| p.distance(handle) <= 16.0);
            painter.circle_filled(handle + Vec2::new(0.0, 1.5), 12.0, Color32::from_black_alpha(40));
            painter.circle_filled(handle, 11.0, if hot { Color32::from_rgb(0x4A, 0x4F, 0x57) } else { Color32::from_rgb(0x3A, 0x3E, 0x45) });
            painter.circle_stroke(handle, 11.0, Stroke::new(1.2, Color32::WHITE));
            painter.circle_filled(handle, 3.5, Color32::from_rgb(self.fg[0], self.fg[1], self.fg[2]));
        }

        // ---- Brush Puck: live preview of the active brush tip + size / opacity rings ----
        if self.show_brush_puck {
            let bp = brush_puck;
            let params = self.active_params();
            let dragging = self.puck_drag.is_some();
            let hot = dragging || hover.map_or(false, |p| p.distance(bp) <= 43.0);
            painter.circle_filled(bp + Vec2::new(0.0, 3.0), 40.0, Color32::from_black_alpha(38));
            painter.circle_filled(bp, 39.0, Color32::from_rgb(0xE9, 0xEB, 0xEE));
            painter.circle_filled(bp, 36.5, Color32::from_rgb(0xFA, 0xFB, 0xFC));
            // ring track for opacity
            painter.circle_stroke(bp, 34.0, Stroke::new(3.0, Color32::from_rgb(0xDD, 0xE0, 0xE4)));
            // brush dab preview (concentric falloff approximates hardness)
            let col = match self.tool {
                Tool::Eraser => Color32::from_rgb(0x7C, 0x83, 0x8C),
                Tool::Smudge => Color32::from_rgb(0x6E, 0x8A, 0xA8),
                _ => Color32::from_rgb(self.fg[0], self.fg[1], self.fg[2]),
            };
            let n = 12;
            for i in (1..=n).rev() {
                let frac = i as f32 / n as f32;
                let camt = if params.hardness >= 0.98 {
                    1.0
                } else {
                    let t = ((1.0 - frac) / (1.0 - params.hardness)).clamp(0.0, 1.0);
                    t * t * (3.0 - 2.0 * t)
                };
                let a = (camt * 0.9).clamp(0.0, 1.0);
                if a > 0.004 {
                    painter.circle_filled(bp, 25.0 * frac, Color32::from_rgba_unmultiplied(col.r(), col.g(), col.b(), (a * 255.0) as u8));
                }
            }
            painter.circle_stroke(bp, 25.5, Stroke::new(1.0, Color32::from_rgb(0xB0, 0xB4, 0xBA)));
            // opacity arc (0..1 -> 0..360°)
            let op = params.opacity.clamp(0.0, 1.0);
            if op > 0.004 {
                let steps = ((op * 48.0).ceil() as usize).max(2);
                let pts: Vec<Pos2> = (0..=steps)
                    .map(|i| {
                        let a = -std::f32::consts::FRAC_PI_2 + std::f32::consts::TAU * op * (i as f32 / steps as f32);
                        bp + Vec2::new(a.cos(), a.sin()) * 34.0
                    })
                    .collect();
                if pts.len() > 1 {
                    painter.line(pts, Stroke::new(3.0, ACCENT));
                }
            }
            painter.circle_stroke(bp, 38.5, Stroke::new(1.2, Color32::from_rgb(0xA9, 0xAD, 0xB4)));
            if hot {
                painter.circle_stroke(bp, 42.0, Stroke::new(1.4, ACCENT_LIGHT));
            }
            // scale tick marks: bottom = current size, right = opacity? (subtle reference ticks)
            painter.circle_filled(bp + Vec2::new(0.0, 34.0), 1.8, Color32::from_rgb(0x86, 0x8B, 0x92));

            if hot {
                let label = format!(
                    "{}  ·  {:.0} px  ·  {:.0}%    drag ↔ size   ↕ opacity",
                    self.active_brush_name(),
                    params.size,
                    params.opacity * 100.0
                );
                draw_pill(&painter, bp + Vec2::new(0.0, 52.0), &label, Align2::CENTER_TOP, 10.5);
            }
        }

        // ---- Color Puck: hue ring, foreground disc, secondary (background) disc ----
        if self.show_color_puck {
            let cp = color_puck;
            let hot = hover.map_or(false, |p| p.distance(cp) <= 41.0);
            painter.circle_filled(cp + Vec2::new(0.0, 3.0), 39.0, Color32::from_black_alpha(38));
            painter.circle_filled(cp, 38.0, Color32::from_rgb(0xE9, 0xEB, 0xEE));
            // hue ring (drag around it to change hue)
            let segs = 48usize;
            let r_out = 36.5f32;
            let r_in = 28.5f32;
            for i in 0..segs {
                let a0 = std::f32::consts::TAU * (i as f32 / segs as f32) - std::f32::consts::FRAC_PI_2;
                let a1 = std::f32::consts::TAU * ((i as f32 + 1.05) / segs as f32) - std::f32::consts::FRAC_PI_2;
                let h = (i as f32 / segs as f32 + 0.5).rem_euclid(1.0);
                let rgb = crate::ui::rgb_of(h, 0.72, 0.95);
                let col = Color32::from_rgb(rgb[0], rgb[1], rgb[2]);
                let dir0 = Vec2::new(a0.cos(), a0.sin());
                let dir1 = Vec2::new(a1.cos(), a1.sin());
                let quad = vec![cp + dir0 * r_in, cp + dir0 * r_out, cp + dir1 * r_out, cp + dir1 * r_in];
                let mut mesh = egui::Mesh::default();
                let base = mesh.vertices.len() as u32;
                for pt in quad {
                    mesh.vertices.push(egui::epaint::Vertex { pos: pt, uv: egui::epaint::WHITE_UV, color: col });
                }
                mesh.indices.extend_from_slice(&[base, base + 1, base + 2, base, base + 2, base + 3]);
                painter.add(mesh);
            }
            painter.circle_filled(cp, 27.5, Color32::WHITE);
            painter.circle_filled(cp, 25.0, Color32::from_rgb(self.fg[0], self.fg[1], self.fg[2]));
            painter.circle_stroke(cp, 25.0, Stroke::new(1.0, Color32::from_rgb(0x74, 0x79, 0x80)));
            painter.circle_stroke(cp, 38.0, Stroke::new(1.2, Color32::from_rgb(0xA9, 0xAD, 0xB4)));
            if hot {
                painter.circle_stroke(cp, 41.0, Stroke::new(1.4, ACCENT_LIGHT));
            }
            let sec = Pos2::new(cp.x + 19.0, cp.y + 19.0);
            painter.circle_filled(sec + Vec2::new(0.0, 1.0), 11.5, Color32::from_black_alpha(50));
            painter.circle_filled(sec, 11.0, Color32::from_rgb(self.bg[0], self.bg[1], self.bg[2]));
            painter.circle_stroke(sec, 11.0, Stroke::new(1.2, Color32::from_rgb(0x6C, 0x71, 0x78)));
            if hot {
                draw_pill(&painter, cp + Vec2::new(0.0, 52.0), "Color Puck  ·  disc: Color Editor   ring: hue   small disc: swap colors", Align2::CENTER_TOP, 10.5);
            }
        }

        // ---- Lagoon radial menu ----
        if let Some(lag) = self.lagoon.clone() {
            let c = lag.center;
            painter.rect_filled(canvas, 0, Color32::from_black_alpha(28));
            let hovered_item = hover.and_then(|p| self.lagoon_hit(p));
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

        // ---- toast pill (replaces the old status bar) ----
        let now = ctx.input(|i| i.time);
        if !self.status.is_empty() && (self.status_time == f64::MAX || now < self.status_time) {
            draw_pill(&painter, Pos2::new(canvas.center().x, canvas.bottom() - 62.0), &self.status, Align2::CENTER_CENTER, 12.0);
        }

        // ---- tiny zoom / document hint in the bottom-right corner ----
        painter.text(
            Pos2::new(canvas.right() - 10.0, canvas.bottom() - 8.0),
            Align2::RIGHT_BOTTOM,
            format!("{:.0}%  ·  {} × {}", self.zoom * 100.0, self.doc.width, self.doc.height),
            FontId::proportional(10.0),
            Color32::from_rgb(0x8B, 0x8F, 0x95),
        );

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

fn draw_pill(painter: &egui::Painter, anchor: Pos2, text: &str, align: Align2, size: f32) {
    let galley = painter.layout_no_wrap(text.to_string(), FontId::proportional(size), Color32::WHITE);
    let pad = Vec2::new(11.0, 5.0);
    let sz = galley.size() + pad * 2.0;
    let rect = align.anchor_size(anchor, sz);
    painter.rect_filled(rect, sz.y * 0.5, Color32::from_rgba_unmultiplied(40, 43, 48, 228));
    painter.galley(rect.min + pad, galley, Color32::WHITE);
}

pub const ACCENT_LIGHT: Color32 = Color32::from_rgb(0x8C, 0xBF, 0xF0);
