//! Canvas view: document image, selection / shape / crop previews, brush outline,
//! the on-canvas Brush Puck and Color Puck, the bottom-left Lagoon arc and radial menu,
//! plus the transient toast pill and view hint.

use crate::app::{hsv_to_rgb, DragAxis, LayoutTarget, SketchApp, WORKSPACE_BG};
use crate::tools::Tool;
use crate::ui::ACCENT;
use eframe::egui::{self, Align2, Color32, FontId, Pos2, Rect, Stroke, StrokeKind, Ui, Vec2};

/// Default offsets of the floating pucks from the canvas top-left corner.
pub const DEFAULT_BRUSH_PUCK_OFF: Vec2 = Vec2::new(150.0, 98.0);
pub const DEFAULT_COLOR_PUCK_OFF: Vec2 = Vec2::new(250.0, 101.0);
/// Offset of the little move handle from a puck's centre (upper right on the rim).
pub const PUCK_GRIP_OFF: Vec2 = Vec2::new(28.0, -28.0);
pub const PUCK_GRIP_RADIUS: f32 = 11.0;

/// Centre of the floating Brush Puck (canvas-relative offset).
pub fn brush_puck_pos(canvas: Rect, off: Vec2) -> Pos2 {
    canvas.min + off
}

/// Centre of the floating Color Puck.
pub fn color_puck_pos(canvas: Rect, off: Vec2) -> Pos2 {
    canvas.min + off
}

/// Move grip of a puck: drag it to reposition the puck anywhere on the canvas.
pub fn brush_puck_grip(bp: Pos2) -> Pos2 {
    bp + PUCK_GRIP_OFF
}

pub fn color_puck_grip(cp: Pos2) -> Pos2 {
    cp + PUCK_GRIP_OFF
}

// ---------------- Lagoon geometry (quarter-annulus docked in any canvas corner) ----------------

/// The Lagoon is a quarter annulus whose centre sits just outside the chosen canvas corner,
/// exactly like the curved tray of the original application.
pub const LAGOON_R_IN: f32 = 174.0;
pub const LAGOON_R_OUT: f32 = 222.0;
pub const LAGOON_R_MID: f32 = (LAGOON_R_IN + LAGOON_R_OUT) * 0.5;
/// Distance of the arc centre beyond the docked canvas edge.
pub const LAGOON_DROP: f32 = 58.0;

/// Corner point + inward sign pair `(sx, sy)` for a corner id:
/// 0 = bottom-left, 1 = bottom-right, 2 = top-left, 3 = top-right.
pub fn lagoon_corner_base(canvas: Rect, corner: u8) -> (Pos2, f32, f32) {
    match corner & 3 {
        1 => (Pos2::new(canvas.right(), canvas.bottom()), -1.0, -1.0),
        2 => (Pos2::new(canvas.left(), canvas.top()), 1.0, 1.0),
        3 => (Pos2::new(canvas.right(), canvas.top()), -1.0, 1.0),
        _ => (Pos2::new(canvas.left(), canvas.bottom()), 1.0, -1.0),
    }
}

/// Convert Lagoon-local coordinates `(u inward horizontal, v inward vertical)` to screen space.
pub fn lagoon_screen(canvas: Rect, corner: u8, u: f32, v: f32) -> Pos2 {
    let (b, sx, sy) = lagoon_corner_base(canvas, corner);
    Pos2::new(b.x + sx * u, b.y + sy * v)
}

/// Convert a screen point to Lagoon-local coordinates.
pub fn lagoon_local(p: Pos2, canvas: Rect, corner: u8) -> (f32, f32) {
    let (b, sx, sy) = lagoon_corner_base(canvas, corner);
    ((p.x - b.x) * sx, (p.y - b.y) * sy)
}

/// Point on the Lagoon arc in local coordinates (angle measured like the original bottom-left dock).
fn local_arc(radius: f32, deg: f32) -> (f32, f32) {
    let a = deg.to_radians();
    (a.cos() * radius, -a.sin() * radius - LAGOON_DROP)
}

/// Screen-space centre of the Lagoon's arc (outside the docked corner).
pub fn lagoon_center(canvas: Rect, corner: u8) -> Pos2 {
    lagoon_screen(canvas, corner, 0.0, -LAGOON_DROP)
}

/// Six mode buttons sitting on the Lagoon band, from one edge down to the corner.
pub fn lagoon_band_items(canvas: Rect, corner: u8) -> [(Pos2, &'static str); 6] {
    let angles = [-86.0f32, -73.5, -61.0, -48.5, -36.0, -24.0];
    let labels = ["Reset View", "Vertical Symmetry", "Brush Library", "Color Editor", "Pointer Tool", "Layer Editor"];
    let mut out = [Pos2::ZERO, Pos2::ZERO, Pos2::ZERO, Pos2::ZERO, Pos2::ZERO, Pos2::ZERO];
    for i in 0..6 {
        let (u, v) = local_arc(LAGOON_R_MID, angles[i]);
        let _ = labels[i];
        out[i] = lagoon_screen(canvas, corner, u, v);
    }
    [
        (out[0], labels[0]),
        (out[1], labels[1]),
        (out[2], labels[2]),
        (out[3], labels[3]),
        (out[4], labels[4]),
        (out[5], labels[5]),
    ]
}

/// Small pucks and undo / redo arrows nested in the hollow of the Lagoon.
pub struct LagoonInner {
    pub brush: Pos2,
    pub color: Pos2,
    pub undo: Pos2,
    pub redo: Pos2,
}

pub fn lagoon_inner(canvas: Rect, corner: u8) -> LagoonInner {
    let at = |r: f32, deg: f32| {
        let (u, v) = local_arc(r, deg);
        lagoon_screen(canvas, corner, u, v)
    };
    LagoonInner { brush: at(133.0, -84.0), color: at(103.0, -84.0), undo: at(118.0, -40.5), redo: at(143.0, -32.0) }
}

/// Point inside the hollow tray (not on the band) in local coordinates.
fn hollow_local(canvas: Rect, corner: u8, p: Pos2) -> bool {
    let (u, v) = lagoon_local(p, canvas, corner);
    let du = u;
    let dv = v + LAGOON_DROP;
    let r = du.hypot(dv);
    if r > LAGOON_R_IN - 8.0 {
        return false;
    }
    let ang = dv.atan2(du);
    ang >= -0.02 && ang <= std::f32::consts::FRAC_PI_2 + 0.02
}

/// True when `p` is over the Lagoon band or its inner buttons (used to hide the brush outline).
pub fn over_lagoon(canvas: Rect, corner: u8, p: Pos2) -> bool {
    let (u, v) = lagoon_local(p, canvas, corner);
    let dv = v + LAGOON_DROP;
    let r = u.hypot(dv);
    let ang = dv.atan2(u);
    if ang >= -0.05 && ang <= std::f32::consts::FRAC_PI_2 + 0.05 && r >= LAGOON_R_IN - 4.0 && r <= LAGOON_R_OUT + 4.0 {
        return true;
    }
    if hollow_local(canvas, corner, p) {
        return true;
    }
    let inner = lagoon_inner(canvas, corner);
    [inner.brush, inner.color, inner.undo, inner.redo].iter().any(|q| p.distance(*q) <= 22.0)
}

/// True when `p` is inside the hollow tray (the drag handle for re-docking the Lagoon).
pub fn over_lagoon_hollow(canvas: Rect, corner: u8, p: Pos2) -> bool {
    hollow_local(canvas, corner, p)
}

/// Canvas corner nearest to `p` (0 BL, 1 BR, 2 TL, 3 TR).
pub fn nearest_lagoon_corner(canvas: Rect, p: Pos2) -> u8 {
    let left = p.x < canvas.center().x;
    let top = p.y < canvas.center().y;
    match (left, top) {
        (true, false) => 0,
        (false, false) => 1,
        (true, true) => 2,
        (false, true) => 3,
    }
}

fn hover_pos(ctx: &egui::Context) -> Option<Pos2> {
    ctx.input(|i| i.pointer.hover_pos())
}

impl SketchApp {
    pub fn brush_puck_offset(&self) -> Vec2 {
        self.brush_puck_off.unwrap_or(DEFAULT_BRUSH_PUCK_OFF)
    }

    pub fn color_puck_offset(&self) -> Vec2 {
        self.color_puck_off.unwrap_or(DEFAULT_COLOR_PUCK_OFF)
    }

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
        let brush_puck = brush_puck_pos(canvas, self.brush_puck_offset());
        let color_puck = color_puck_pos(canvas, self.color_puck_offset());
        let lag_corner = self.lagoon_corner;
        let lag_center = lagoon_center(canvas, lag_corner);
        let lag_buttons = lagoon_band_items(canvas, lag_corner);
        let lag_inner = lagoon_inner(canvas, lag_corner);
        let hover = hover_pos(ctx);

        // ---- brush outline cursor ----
        if self.show_brush_cursor
            && self.stroke.is_none()
            && self.drag_tool.is_none()
            && self.lagoon.is_none()
            && !self.ui_hidden
        {
            if let (Some(p), Some((dx, dy))) = (self.cursor_screen, self.cursor_doc) {
                let over_puck = (self.show_brush_puck
                    && (p.distance(brush_puck) < 46.0 || p.distance(brush_puck_grip(brush_puck)) < PUCK_GRIP_RADIUS + 3.0))
                    || (self.show_color_puck
                        && (p.distance(color_puck) < 44.0 || p.distance(color_puck_grip(color_puck)) < PUCK_GRIP_RADIUS + 3.0));
                let over_arc = self.show_lagoon && over_lagoon(canvas, lag_corner, p);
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

        // ---- docked Lagoon: quarter-annulus tray in the selected canvas corner ----
        if self.show_lagoon && !self.ui_hidden {
            let corner = lag_corner;
            let map = |u: f32, v: f32| -> Pos2 { lagoon_screen(canvas, corner, u, v) };
            let r_in = LAGOON_R_IN;
            let r_out = LAGOON_R_OUT;
            let a_start = -std::f32::consts::FRAC_PI_2;
            let a_end = -(LAGOON_DROP / r_out).asin(); // outer arc meets the docked edge of the canvas
            let seg = 40usize;
            let fill = Color32::from_rgb(0xF5, 0xF5, 0xF6);
            let edge = Color32::from_rgb(0xD6, 0xD7, 0xD9);
            let arc_pt = |radius: f32, a: f32| -> Pos2 { map(a.cos() * radius, -a.sin() * radius - LAGOON_DROP) };
            let mut outer_pts: Vec<Pos2> = Vec::with_capacity(seg + 1);
            let mut inner_pts: Vec<Pos2> = Vec::with_capacity(seg + 1);
            for i in 0..=seg {
                let a = a_start + (a_end - a_start) * (i as f32 / seg as f32);
                outer_pts.push(arc_pt(r_out, a));
                inner_pts.push(arc_pt(r_in, a));
            }
            // opaque hollow: keeps the tray clean above the page border / artwork underneath
            {
                let mut fan = egui::Mesh::default();
                let steps = 24usize;
                let center = map(0.0, -LAGOON_DROP);
                let mut prev = arc_pt(r_in, a_start);
                for i in 1..=steps {
                    let a = a_start + (0.0 - a_start) * (i as f32 / steps as f32);
                    let cur = arc_pt(r_in, a);
                    let base = fan.vertices.len() as u32;
                    for pt in [center, prev, cur] {
                        fan.vertices.push(egui::epaint::Vertex { pos: pt, uv: egui::epaint::WHITE_UV, color: WORKSPACE_BG });
                    }
                    fan.indices.extend_from_slice(&[base, base + 1, base + 2]);
                    prev = cur;
                }
                painter.add(fan);
            }
            let mut mesh = egui::Mesh::default();
            for i in 0..seg {
                let base = mesh.vertices.len() as u32;
                for pt in [outer_pts[i], outer_pts[i + 1], inner_pts[i + 1], inner_pts[i]] {
                    mesh.vertices.push(egui::epaint::Vertex { pos: pt, uv: egui::epaint::WHITE_UV, color: fill });
                }
                mesh.indices.extend_from_slice(&[base, base + 1, base + 2, base, base + 2, base + 3]);
            }
            painter.add(mesh);
            painter.line(outer_pts.clone(), Stroke::new(1.0, edge));
            painter.line(inner_pts.clone(), Stroke::new(1.0, edge));
            painter.line_segment([outer_pts[0], inner_pts[0]], Stroke::new(1.0, edge));

            let ink = Color32::from_rgb(0x36, 0x3A, 0x40);
            // six band buttons
            let mut hover_label: Option<(&'static str, Pos2)> = None;
            for (i, (bp, label)) in lag_buttons.iter().enumerate() {
                let hot = hover.map_or(false, |p| p.distance(*bp) <= 19.0);
                if hot {
                    painter.circle_filled(*bp, 18.0, Color32::from_rgba_unmultiplied(0xFF, 0xFF, 0xFF, 200));
                    painter.circle_stroke(*bp, 18.0, Stroke::new(1.0, Color32::from_rgba_unmultiplied(0x3F, 0x8F, 0xD8, 150)));
                    hover_label = Some((label, *bp));
                }
                draw_lagoon_glyph(&painter, *bp, i, if hot { Color32::from_rgb(0x1F, 0x55, 0x8F) } else { ink }, 11.0);
            }

            // mini Brush Puck in the hollow of the arc (drag = size / opacity, click = Brush Library)
            {
                let bp = lag_inner.brush;
                let hot = self.puck_drag.is_some() || hover.map_or(false, |p| p.distance(bp) <= 20.0);
                painter.circle_filled(bp + Vec2::new(0.2, 1.5), 18.2, Color32::from_black_alpha(34));
                painter.circle_filled(bp, 17.6, Color32::from_rgb(0xE9, 0xEB, 0xEE));
                painter.circle_filled(bp, 15.6, Color32::from_rgb(0xFA, 0xFB, 0xFC));
                painter.circle_stroke(bp, 17.4, Stroke::new(1.0, if hot { ACCENT_LIGHT } else { Color32::from_rgb(0xB0, 0xB4, 0xBA) }));
                draw_lagoon_glyph(&painter, bp, 2, ink, 8.5);
                if hot && self.puck_drag.is_none() {
                    hover_label = Some(("Brush: drag ↔ size · ↕ opacity · click: library", bp));
                }
            }
            // mini colour puck
            {
                let cp = lag_inner.color;
                let hot = hover.map_or(false, |p| p.distance(cp) <= 14.0);
                painter.circle_filled(cp + Vec2::new(0.2, 1.2), 13.6, Color32::from_black_alpha(34));
                painter.circle_filled(cp, 13.0, Color32::from_rgb(self.fg[0], self.fg[1], self.fg[2]));
                painter.circle_stroke(cp, 13.0, Stroke::new(1.4, if hot { ACCENT_LIGHT } else { Color32::from_rgb(0xB4, 0xB8, 0xBE) }));
                if hot {
                    hover_label = Some(("Color Editor", cp));
                }
            }
            // undo / redo outline arrows
            let can_undo = self.history.can_undo();
            let can_redo = self.history.can_redo();
            for (c, left, enabled, label) in [
                (lag_inner.undo, true, can_undo, "Undo"),
                (lag_inner.redo, false, can_redo, "Redo"),
            ] {
                let hot = hover.map_or(false, |p| p.distance(c) <= 16.0) && enabled;
                let col = if !enabled {
                    Color32::from_rgb(0xBF, 0xC2, 0xC7)
                } else if hot {
                    Color32::from_rgb(0x1F, 0x55, 0x8F)
                } else {
                    Color32::from_rgb(0x4A, 0x4E, 0x55)
                };
                draw_lagoon_arrow(&painter, c, left, col);
                if hot {
                    hover_label = Some((label, c));
                }
            }
            // hollow drag handle: drag the tray into another corner
            if self.lagoon_dragging {
                let anchor = hover.unwrap_or(Pos2::new(canvas.center().x, canvas.center().y));
                draw_pill(&painter, Pos2::new(anchor.x.max(canvas.left() + 150.0).min(canvas.right() - 150.0), anchor.y - 28.0), "Release to dock the Lagoon in this corner", Align2::CENTER_BOTTOM, 10.5);
            } else if hover_label.is_none() && self.puck_drag.is_none() && self.sv_drag.is_none() {
                if let Some(hp) = hover {
                    if over_lagoon_hollow(canvas, corner, hp) {
                        let anchor = map(58.0, 58.0);
                        let ax = anchor.x.max(canvas.left() + 165.0).min(canvas.right() - 165.0);
                        let ay = anchor.y.clamp(canvas.top() + 70.0, canvas.bottom() - 30.0);
                        draw_pill(&painter, Pos2::new(ax, ay), "Drag the hollow to move the Lagoon to another corner", Align2::CENTER_CENTER, 10.5);
                    }
                }
            }
            if let Some((label, at)) = hover_label {
                let ax = at.x.max(canvas.left() + 175.0).min(canvas.right() - 175.0);
                let ay = at.y.clamp(canvas.top() + 66.0, canvas.bottom() - 20.0);
                draw_pill(&painter, Pos2::new(ax, ay - 26.0), label, Align2::CENTER_BOTTOM, 10.5);
            }
        }

        // ---- Brush Puck: live preview of the active brush tip + size / opacity rings + move grip ----
        if self.show_brush_puck && !self.ui_hidden {
            let bp = brush_puck;
            let grip = brush_puck_grip(bp);
            let params = self.active_params();
            let dragging = self.puck_drag.is_some();
            let moving = matches!(self.layout_drag, Some(d) if d.target == LayoutTarget::BrushPuck);
            let hot = dragging || moving || hover.map_or(false, |p| p.distance(bp) <= 43.0);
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
            // axis indicator while dragging: highlight the locked direction marker
            if let Some(d) = self.puck_drag {
                if d.moved {
                    match d.axis {
                        Some(DragAxis::Horizontal) => {
                            painter.circle_filled(bp + Vec2::new(34.0, 0.0), 2.6, ACCENT);
                        }
                        Some(DragAxis::Vertical) => {
                            painter.circle_filled(bp + Vec2::new(0.0, -34.0), 2.6, ACCENT);
                        }
                        None => {}
                    }
                }
            }
            // move grip (4-dot badge on the upper-right rim)
            let grip_hot = moving || hover.map_or(false, |p| p.distance(grip) <= PUCK_GRIP_RADIUS);
            painter.circle_filled(grip + Vec2::new(0.0, 1.4), PUCK_GRIP_RADIUS, Color32::from_black_alpha(36));
            painter.circle_filled(grip, PUCK_GRIP_RADIUS - 0.5, if grip_hot { Color32::from_rgb(0x3F, 0x8F, 0xD8) } else { Color32::WHITE });
            painter.circle_stroke(grip, PUCK_GRIP_RADIUS - 0.5, Stroke::new(1.0, if grip_hot { ACCENT } else { Color32::from_rgb(0x9A, 0xA0, 0xA8) }));
            let dot = if grip_hot { Color32::WHITE } else { Color32::from_rgb(0x55, 0x5B, 0x63) };
            for (ox, oy) in [(-2.6f32, -2.6f32), (2.6, -2.6), (-2.6, 2.6), (2.6, 2.6)] {
                painter.circle_filled(grip + Vec2::new(ox, oy), 1.25, dot);
            }

            if hot {
                let label = if let Some(d) = self.puck_drag {
                    if d.moved {
                        match d.axis {
                            Some(DragAxis::Horizontal) => format!("{}  ·  Size {:.0} px  (↔ locked)", self.active_brush_name(), params.size),
                            Some(DragAxis::Vertical) => format!("{}  ·  Opacity {:.0}%  (↕ locked)", self.active_brush_name(), params.opacity * 100.0),
                            None => format!("{}  ·  drag ↔ size or ↕ opacity", self.active_brush_name()),
                        }
                    } else {
                        format!("{}  ·  {:.0} px  ·  {:.0}%", self.active_brush_name(), params.size, params.opacity * 100.0)
                    }
                } else if moving {
                    "Moving Brush Puck — release to place".to_string()
                } else if hover.map_or(false, |p| p.distance(grip) <= PUCK_GRIP_RADIUS) {
                    format!("Drag to move Brush Puck  ·  {:.0} px  ·  {:.0}%", params.size, params.opacity * 100.0)
                } else {
                    format!(
                        "{}  ·  {:.0} px  ·  {:.0}%    drag ↔ size / ↕ opacity · grip moves · click: library",
                        self.active_brush_name(),
                        params.size,
                        params.opacity * 100.0
                    )
                };
                let pill_x = bp.x.max(canvas.left() + 190.0).min(canvas.right() - 190.0);
                draw_pill(&painter, Pos2::new(pill_x, bp.y + 52.0), &label, Align2::CENTER_TOP, 10.5);
            }
        }

        // ---- Color Puck: hue ring, foreground disc, secondary (background) disc + move grip ----
        if self.show_color_puck && !self.ui_hidden {
            let cp = color_puck;
            let grip = color_puck_grip(cp);
            let moving = matches!(self.layout_drag, Some(d) if d.target == LayoutTarget::ColorPuck);
            let hot = moving || hover.map_or(false, |p| p.distance(cp) <= 41.0);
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
            // hue marker dot on the ring
            if !self.hue_drag {
                let a = self.hue * std::f32::consts::TAU - std::f32::consts::FRAC_PI_2;
                let hp = cp + Vec2::new(a.cos(), a.sin()) * 32.5;
                painter.circle_filled(hp, 2.4, Color32::WHITE);
                painter.circle_stroke(hp, 2.4, Stroke::new(1.0, Color32::from_rgb(0x44, 0x4A, 0x52)));
            }
            let sec = Pos2::new(cp.x + 19.0, cp.y + 19.0);
            painter.circle_filled(sec + Vec2::new(0.0, 1.0), 11.5, Color32::from_black_alpha(50));
            painter.circle_filled(sec, 11.0, Color32::from_rgb(self.bg[0], self.bg[1], self.bg[2]));
            painter.circle_stroke(sec, 11.0, Stroke::new(1.2, Color32::from_rgb(0x6C, 0x71, 0x78)));
            // move grip
            let grip_hot = moving || hover.map_or(false, |p| p.distance(grip) <= PUCK_GRIP_RADIUS);
            painter.circle_filled(grip + Vec2::new(0.0, 1.4), PUCK_GRIP_RADIUS, Color32::from_black_alpha(36));
            painter.circle_filled(grip, PUCK_GRIP_RADIUS - 0.5, if grip_hot { Color32::from_rgb(0x3F, 0x8F, 0xD8) } else { Color32::WHITE });
            painter.circle_stroke(grip, PUCK_GRIP_RADIUS - 0.5, Stroke::new(1.0, if grip_hot { ACCENT } else { Color32::from_rgb(0x9A, 0xA0, 0xA8) }));
            let dot = if grip_hot { Color32::WHITE } else { Color32::from_rgb(0x55, 0x5B, 0x63) };
            for (ox, oy) in [(-2.6f32, -2.6f32), (2.6, -2.6), (-2.6, 2.6), (2.6, 2.6)] {
                painter.circle_filled(grip + Vec2::new(ox, oy), 1.25, dot);
            }
            if hot {
                let label: String = if let Some(sv) = self.sv_drag {
                    if sv.moved {
                        match sv.axis {
                            Some(DragAxis::Horizontal) => format!("Saturation {:.0}%  (↔ locked)", self.sat * 100.0),
                            Some(DragAxis::Vertical) => format!("Value {:.0}%  (↕ locked)", self.val * 100.0),
                            None => "drag ↔ saturation or ↕ value".to_string(),
                        }
                    } else {
                        format!("{}  ·  {:.0}% sat  ·  {:.0}% value", crate::ui::hex(self.fg), self.sat * 100.0, self.val * 100.0)
                    }
                } else if self.hue_drag {
                    format!("Hue {:.0}°  ·  {}", self.hue * 360.0, crate::ui::hex(self.fg))
                } else if moving {
                    "Moving Color Puck — release to place".to_string()
                } else if hover.map_or(false, |p| p.distance(grip) <= PUCK_GRIP_RADIUS) {
                    format!("Drag to move Color Puck  ·  {}", crate::ui::hex(self.fg))
                } else {
                    "ring: hue · disc: drag ↔ sat / ↕ value, click: Color Editor · small disc: swap".to_string()
                };
                let px = cp.x.max(canvas.left() + 190.0).min(canvas.right() - 190.0);
                draw_pill(&painter, Pos2::new(px, cp.y + 52.0), &label, Align2::CENTER_TOP, 10.5);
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

/// Vector glyph for the six Lagoon band buttons (kind 0..5, see `lagoon_band_items`).
fn draw_lagoon_glyph(p: &egui::Painter, c: Pos2, kind: usize, color: Color32, half: f32) {
    let pt = |x: f32, y: f32| -> Pos2 { Pos2::new(c.x + x * half, c.y + y * half) };
    let st = Stroke::new((half * 0.155).max(1.2), color);
    match kind {
        0 => {
            // two circular arrows
            for k in 0..2 {
                let a0 = if k == 0 { -0.75 } else { std::f32::consts::PI - 0.75 };
                let pts: Vec<Pos2> = (0..=12)
                    .map(|j| {
                        let a = a0 + 2.05 * (j as f32 / 12.0);
                        pt(a.cos() * 0.82, a.sin() * 0.82)
                    })
                    .collect();
                p.add(egui::Shape::line(pts.clone(), st));
                let end = *pts.last().unwrap();
                let prev = pts[pts.len() - 3];
                let dir = (end - prev).normalized();
                let n = Vec2::new(-dir.y, dir.x);
                let h = half * 0.40;
                p.add(egui::Shape::convex_polygon(
                    vec![end + dir * h * 1.05, end + n * h * 0.72, end - n * h * 0.72],
                    color,
                    Stroke::NONE,
                ));
            }
        }
        1 => {
            // circle with two horizontal bars (symmetry)
            p.circle_stroke(c, half * 0.9, st);
            p.line_segment([pt(-0.5, -0.2), pt(0.5, -0.2)], st);
            p.line_segment([pt(-0.34, 0.2), pt(0.34, 0.2)], st);
        }
        2 => {
            // brush nib
            let outline = vec![
                pt(0.0, -1.05),
                pt(-0.42, 0.18),
                pt(-0.5, 0.58),
                pt(-0.28, 0.84),
                pt(0.28, 0.84),
                pt(0.5, 0.58),
                pt(0.42, 0.18),
                pt(0.0, -1.05),
            ];
            p.add(egui::Shape::line(outline, st));
            p.line_segment([pt(-0.46, 0.52), pt(0.46, 0.52)], Stroke::new(st.width * 0.85, color));
            p.line_segment([pt(-0.15, 0.52), pt(-0.15, 0.84)], Stroke::new(st.width * 0.8, color));
            p.line_segment([pt(0.15, 0.52), pt(0.15, 0.84)], Stroke::new(st.width * 0.8, color));
        }
        3 => {
            // rainbow hue ring
            let segs = 28usize;
            let r_in = half * 0.48;
            let r_out = half * 0.96;
            for i in 0..segs {
                let a0 = std::f32::consts::TAU * (i as f32 / segs as f32) - std::f32::consts::FRAC_PI_2;
                let a1 = std::f32::consts::TAU * ((i as f32 + 1.08) / segs as f32) - std::f32::consts::FRAC_PI_2;
                let h = (i as f32 + 0.5) / segs as f32;
                let rgb = crate::ui::rgb_of(h, 0.85, 0.93);
                let col = Color32::from_rgb(rgb[0], rgb[1], rgb[2]);
                let d0 = Vec2::new(a0.cos(), a0.sin());
                let d1 = Vec2::new(a1.cos(), a1.sin());
                let mut mesh = egui::Mesh::default();
                for q in [c + d0 * r_in, c + d0 * r_out, c + d1 * r_out, c + d1 * r_in] {
                    mesh.vertices.push(egui::epaint::Vertex { pos: q, uv: egui::epaint::WHITE_UV, color: col });
                }
                mesh.indices.extend_from_slice(&[0, 1, 2, 0, 2, 3]);
                p.add(mesh);
            }
        }
        4 => {
            // pointer arrow (head + tail as two convex shapes)
            p.add(egui::Shape::convex_polygon(vec![pt(0.0, -1.05), pt(-0.80, 0.56), pt(0.10, 0.30)], color, Stroke::NONE));
            p.add(egui::Shape::convex_polygon(
                vec![pt(-0.02, 0.14), pt(0.38, 0.14), pt(0.46, 1.0), pt(0.06, 1.0)],
                color,
                Stroke::NONE,
            ));
        }
        _ => {
            // layer tray: rounded rectangle with a small dot
            let rect = Rect::from_min_max(pt(-0.95, -0.42), pt(0.95, 0.42));
            p.rect_stroke(rect, 1.5, st, StrokeKind::Inside);
            p.circle_filled(pt(0.40, 0.0), half * 0.17, color);
        }
    }
}

/// Outline block arrow used by the Lagoon undo / redo buttons.
fn draw_lagoon_arrow(p: &egui::Painter, c: Pos2, left: bool, color: Color32) {
    let s = 12.5f32;
    let sx = if left { 1.0 } else { -1.0 };
    let pt = |x: f32, y: f32| -> Pos2 { Pos2::new(c.x + x * s * sx, c.y + y * s) };
    let pts = vec![
        pt(-1.0, 0.0),
        pt(-0.32, -0.62),
        pt(-0.32, -0.27),
        pt(0.72, -0.27),
        pt(0.96, 0.0),
        pt(0.72, 0.27),
        pt(-0.32, 0.27),
        pt(-0.32, 0.62),
        pt(-1.0, 0.0),
    ];
    p.add(egui::Shape::line(pts, Stroke::new(1.5, color)));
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
