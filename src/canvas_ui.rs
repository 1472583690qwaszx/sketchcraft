//! Canvas view: document image, selection / shape / crop previews, brush outline,
//! the on-canvas Brush Puck and Color Puck, the bottom-left Lagoon arc and radial menu,
//! plus the transient toast pill and view hint.

use crate::app::{
    hsv_to_rgb, mark_slot_pos, ring_slot_pos, DragAxis, GuidePart, LayoutTarget, MarkIcon, MarkingKind, NavMode, SketchApp,
    MARK_BUTTON, MARK_RADIUS, NAV_RADIUS, RING_BUTTON, RING_RADIUS, WORKSPACE_BG,
};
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
    let labels = ["适合窗口", "Lagoon 菜单", "画笔库", "颜色编辑器", "指针工具", "图层面板"];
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

        // document quad on screen (rotated by view_rot around the view centre)
        let wf = self.doc.width as f32;
        let hf = self.doc.height as f32;
        let c00 = self.doc_to_screen(canvas, 0.0, 0.0);
        let c10 = self.doc_to_screen(canvas, wf, 0.0);
        let c11 = self.doc_to_screen(canvas, wf, hf);
        let c01 = self.doc_to_screen(canvas, 0.0, hf);

        // soft shadow (two offset quads) + image + border
        for (off, alpha) in [(Vec2::new(2.0, 3.0), 26u8), (Vec2::new(0.0, 1.5), 14u8)] {
            let mut m = egui::Mesh::default();
            let col = Color32::from_black_alpha(alpha);
            for pt in [c00 + off, c10 + off, c11 + off, c01 + off] {
                m.vertices.push(egui::epaint::Vertex { pos: pt, uv: egui::epaint::WHITE_UV, color: col });
            }
            m.indices.extend_from_slice(&[0, 1, 2, 0, 2, 3]);
            painter.add(m);
        }
        if let Some(tex) = &self.tex {
            let mut m = egui::Mesh::default();
            let uvs = [Pos2::new(0.0, 0.0), Pos2::new(1.0, 0.0), Pos2::new(1.0, 1.0), Pos2::new(0.0, 1.0)];
            for (pt, uv) in [c00, c10, c11, c01].iter().zip(uvs.iter()) {
                m.vertices.push(egui::epaint::Vertex { pos: *pt, uv: *uv, color: Color32::WHITE });
            }
            m.indices.extend_from_slice(&[0, 1, 2, 0, 2, 3]);
            m.texture_id = tex.id();
            painter.add(m);
        }
        let border = Stroke::new(1.0, Color32::from_rgb(0xC3, 0xC6, 0xCA));
        painter.line_segment([c00, c10], border);
        painter.line_segment([c10, c11], border);
        painter.line_segment([c11, c01], border);
        painter.line_segment([c01, c00], border);

        let to_screen = |x: f32, y: f32| -> Pos2 { self.doc_to_screen(canvas, x, y) };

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
                Tool::LassoFill => {
                    // 柳叶笔: live outline + translucent fill preview of the loop being drawn, so
                    // the shape being enclosed is visible in real time (it is filled on release).
                    if self.lasso_pts.len() > 1 {
                        let pts: Vec<Pos2> = self.lasso_pts.iter().map(|&(x, y)| to_screen(x, y)).collect();
                        if pts.len() >= 3 {
                            let fill = Color32::from_rgba_unmultiplied(self.fg[0], self.fg[1], self.fg[2], 88);
                            for tri in crate::tools::triangulate_polygon(&self.lasso_pts) {
                                painter.add(egui::Shape::convex_polygon(
                                    vec![pts[tri[0]], pts[tri[1]], pts[tri[2]]],
                                    fill,
                                    Stroke::NONE,
                                ));
                            }
                        }
                        let mut closed = pts.clone();
                        // rubber-band back to the starting point so the closing edge is visible too
                        if let Some(first) = pts.first() {
                            closed.push(*first);
                        }
                        painter.add(egui::Shape::line(
                            closed.clone(),
                            Stroke::new(3.0, Color32::from_rgba_unmultiplied(255, 255, 255, 190)),
                        ));
                        painter.add(egui::Shape::line(closed, Stroke::new(1.5, Color32::from_rgb(30, 30, 30))));
                        // highlight the start point + rubber-band cursor
                        if let Some(first) = pts.first() {
                            painter.circle_filled(*first, 4.0, Color32::WHITE);
                            painter.circle_stroke(*first, 4.0, Stroke::new(1.4, Color32::from_rgb(30, 30, 30)));
                        }
                        let tip = format!("柳叶笔 · {} 个点 · 松开填充", self.lasso_pts.len());
                        let tp = Pos2::new((b.x + 14.0).min(canvas.right() - 150.0), b.y - 10.0);
                        draw_pill(&painter, tp, &tip, Align2::LEFT_BOTTOM, 11.0);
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
                    let label = format!("Δx {:+.0}    Δy {:+.0}", dx, dy);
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

        // ---- guide overlays (Ruler / Ellipse snap guides) ----
        self.draw_guides(&painter, canvas);
        // ---- gradient axis / colour stops (round-12) ----
        self.draw_gradient_overlay(&painter, canvas);
        // ---- Move tool transform box (round-12) ----
        self.draw_transform_box(&painter, canvas);

        // ---- symmetry axes (dashed guide lines, follow canvas rotation) ----
        self.draw_symmetry_axes(&painter, canvas);

        // ---- brush outline cursor ----
        let outline_ok = self.outline_mode != 2
            && (self.outline_mode == 1 || (self.stroke.is_none() && self.drag_tool.is_none()));
        if outline_ok
            && self.show_brush_cursor
            && self.lagoon.is_none()
            && self.puck_ring.is_none()
            && self.marking.is_none()
            && self.nav_drag.is_none()
            && !self.ui_hidden
        {
            if let (Some(p), Some((dx, dy))) = (self.cursor_screen, self.cursor_doc) {
                let over_puck = (self.show_brush_puck
                    && (p.distance(brush_puck) < 46.0 || p.distance(brush_puck_grip(brush_puck)) < PUCK_GRIP_RADIUS + 3.0))
                    || (self.show_color_puck
                        && (p.distance(color_puck) < 44.0 || p.distance(color_puck_grip(color_puck)) < PUCK_GRIP_RADIUS + 3.0));
                let over_arc = self.show_lagoon && over_lagoon(canvas, lag_corner, p);
                let over_nav = self.nav_puck.map_or(false, |np| p.distance(np.pos) <= 92.0);
                let over_ring = self.puck_ring.as_ref().map_or(false, |r| p.distance(r.center) <= 96.0);
                if self.brush_crosshair && canvas.contains(p) && !over_puck && !over_arc && !over_nav && !over_ring {
                    let ch = Color32::from_rgb(20, 20, 20);
                    let arm = 7.0;
                    painter.line_segment([p + Vec2::new(-arm, 0.0), p + Vec2::new(arm, 0.0)], Stroke::new(1.2, ch));
                    painter.line_segment([p + Vec2::new(0.0, -arm), p + Vec2::new(0.0, arm)], Stroke::new(1.2, ch));
                    painter.circle_stroke(p, 1.6, Stroke::new(1.0, Color32::WHITE));
                }
                if canvas.contains(p) && !over_puck && !over_arc && !over_nav && !over_ring && matches!(self.tool, Tool::Brush | Tool::Eraser | Tool::Smudge) {
                    let params = self.active_params();
                    let r = (params.size * 0.5 * self.zoom).clamp(1.5, 600.0);
                    let c = to_screen(dx.round(), dy.round());
                    if self.brush_stamp {
                        // Brush Stamp: show the active tip colour / opacity inside the outline
                        let col = match self.tool {
                            Tool::Eraser => Color32::from_rgb(0x7C, 0x83, 0x8C),
                            Tool::Smudge => Color32::from_rgb(0x6E, 0x8A, 0xA8),
                            _ => Color32::from_rgb(self.fg[0], self.fg[1], self.fg[2]),
                        };
                        let a = (params.opacity * 0.55 * 255.0).clamp(0.0, 255.0) as u8;
                        painter.circle_filled(c, r, Color32::from_rgba_unmultiplied(col.r(), col.g(), col.b(), a));
                    }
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
                    hover_label = Some(("画笔：左右拖动调大小 · 上下拖动调不透明度 · 点击打开画笔库", bp));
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
                    hover_label = Some(("颜色编辑器", cp));
                }
            }
            // undo / redo outline arrows
            let can_undo = self.history.can_undo();
            let can_redo = self.history.can_redo();
            for (c, left, enabled, label) in [
                (lag_inner.undo, true, can_undo, "撤销"),
                (lag_inner.redo, false, can_redo, "重做"),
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
                draw_pill(&painter, Pos2::new(anchor.x.max(canvas.left() + 150.0).min(canvas.right() - 150.0), anchor.y - 28.0), "松开即可把 Lagoon 停靠到该角落", Align2::CENTER_BOTTOM, 10.5);
            } else if hover_label.is_none() && self.puck_drag.is_none() && self.sv_drag.is_none() {
                if let Some(hp) = hover {
                    if over_lagoon_hollow(canvas, corner, hp) {
                        let anchor = map(58.0, 58.0);
                        let ax = anchor.x.max(canvas.left() + 165.0).min(canvas.right() - 165.0);
                        let ay = anchor.y.clamp(canvas.top() + 70.0, canvas.bottom() - 30.0);
                        draw_pill(&painter, Pos2::new(ax, ay), "拖动空心区域可将 Lagoon 移到其他角落", Align2::CENTER_CENTER, 10.5);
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
            let hot = (dragging || moving || hover.map_or(false, |p| p.distance(bp) <= 43.0))
                && self.puck_ring.is_none()
                && self.marking.is_none()
                && self.lagoon.is_none();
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
                            Some(DragAxis::Horizontal) => format!("{}    ·    大小 {:.0} px    （已锁定 ↔）", self.active_brush_name(), params.size),
                            Some(DragAxis::Vertical) => format!("{}    ·    不透明度 {:.0}%    （已锁定 ↕）", self.active_brush_name(), params.opacity * 100.0),
                            None => format!("{}    ·    左右拖动调大小，上下拖动调不透明度", self.active_brush_name()),
                        }
                    } else {
                        format!("{}      ·      {:.0} px      ·      {:.0}%", self.active_brush_name(), params.size, params.opacity * 100.0)
                    }
                } else if moving {
                    "正在移动画笔圆盘 — 松开以放置".to_string()
                } else if hover.map_or(false, |p| p.distance(grip) <= PUCK_GRIP_RADIUS) {
                    format!("拖动以移动画笔圆盘    ·    {:.0} px    ·    {:.0}%", params.size, params.opacity * 100.0)
                } else {
                    format!(
                        "{}    ·    {:.0} px    ·    {:.0}%      左右拖动调大小 / 上下拖动调不透明度 · 拖动握柄移动 · 点击打开画笔库",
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
            let hot = (moving || hover.map_or(false, |p| p.distance(cp) <= 41.0))
                && self.puck_ring.is_none()
                && self.marking.is_none()
                && self.lagoon.is_none();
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
                            Some(DragAxis::Horizontal) => format!("饱和度 {:.0}%    （已锁定 ↔）", self.sat * 100.0),
                            Some(DragAxis::Vertical) => format!("明度 {:.0}%    （已锁定 ↕）", self.val * 100.0),
                            None => "左右拖动调饱和度，上下拖动调明度".to_string(),
                        }
                    } else {
                        format!("{}    ·    饱和度 {:.0}%    ·    明度 {:.0}%", crate::ui::hex(self.fg), self.sat * 100.0, self.val * 100.0)
                    }
                } else if self.hue_drag {
                    format!("色相 {:.0}°    ·    {}", self.hue * 360.0, crate::ui::hex(self.fg))
                } else if moving {
                    "正在移动颜色圆盘 — 松开以放置".to_string()
                } else if hover.map_or(false, |p| p.distance(grip) <= PUCK_GRIP_RADIUS) {
                    format!("拖动以移动颜色圆盘    ·    {}", crate::ui::hex(self.fg))
                } else {
                    "色环：色相 · 圆盘：左右拖动调饱和度 / 上下拖动调明度，点击打开颜色编辑器 · 小圆点：交换前景/背景色".to_string()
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
                format!("{}      ·      {:.0} px      ·      {:.0}%", self.active_brush_name(), self.active_params().size, self.active_params().opacity * 100.0),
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


    /// Overlays that must sit above floating windows (expanded Puck ring, marking menus, nav puck).
    pub fn ui_overlays_foreground(&mut self, ctx: &egui::Context) {
        if self.puck_ring.is_none() && self.marking.is_none() && self.nav_puck.is_none() && self.transform.is_none() {
            return;
        }
        let canvas = self.last_canvas;
        if !canvas.is_positive() || self.ui_hidden {
            return;
        }
        let hover = ctx.input(|i| i.pointer.hover_pos());
        let painter = ctx.layer_painter(egui::LayerId::new(egui::Order::Foreground, egui::Id::new("sc_overlays")));
        self.draw_nav_puck(&painter, canvas, hover);
        self.draw_puck_ring(&painter, canvas);
        self.draw_marking(&painter, canvas);
        // ---- transform box actions (✓ apply / ✕ cancel / flip) ----
        if self.transform.is_some() {
            let mut commit = false;
            let mut cancel = false;
            let mut flip_h = false;
            let mut flip_v = false;
            let mut set_mode: Option<u8> = None;
            let cur_mode = self.transform.as_ref().map(|t| t.mode).unwrap_or(0);
            let anchor = self
                .transform_handle_points(canvas)
                .into_iter()
                .find(|(id, _)| *id == 4)
                .map(|(_, p)| Pos2::new((p.x + 16.0).clamp(canvas.left() + 4.0, canvas.right() - 190.0), (p.y + 14.0).clamp(canvas.top() + 4.0, canvas.bottom() - 40.0)))
                .unwrap_or_else(|| canvas.center());
            egui::Area::new(egui::Id::new("transform_actions"))
                .order(egui::Order::Foreground)
                .fixed_pos(anchor)
                .show(ctx, |ui| {
                    egui::Frame::popup(ui.style()).fill(Color32::from_rgb(0xFA, 0xFA, 0xFB)).show(ui, |ui| {
                        ui.horizontal(|ui| {
                            if ui.add(egui::Button::new(egui::RichText::new("✓ 应用").color(Color32::WHITE)).fill(Color32::from_rgb(0x2E, 0x7C, 0xD6))).on_hover_text("应用变换（Enter）").clicked() {
                                commit = true;
                            }
                            if ui.button("✕ 取消").on_hover_text("取消变换并还原图层（Esc）").clicked() {
                                cancel = true;
                            }
                            if ui.button("⇋").on_hover_text("水平翻转").clicked() {
                                flip_h = true;
                            }
                            if ui.button("⇵").on_hover_text("垂直翻转").clicked() {
                                flip_v = true;
                            }
                            ui.separator();
                            ui.label(egui::RichText::new("变形模式").size(10.5).color(Color32::from_gray(90)));
                            for (m, name, tip) in [
                                (0u8, "自由", "自由变换：移动 / 缩放 / 旋转 / 翻转（仿射）"),
                                (1u8, "透视", "透视变形：拖动四个角，近大远小（投影单应）"),
                                (2u8, "自定义", "自定义变形：四个角独立任意扭曲（双线性四角）"),
                            ] {
                                let on = cur_mode == m;
                                let b = egui::Button::new(
                                    egui::RichText::new(name).size(11.0).color(if on { Color32::WHITE } else { Color32::from_gray(40) }),
                                )
                                .fill(if on { Color32::from_rgb(0x3F, 0x8F, 0xD8) } else { Color32::from_rgb(0xE8, 0xEA, 0xEE) });
                                if ui.add(b).on_hover_text(tip).clicked() && !on {
                                    set_mode = Some(m);
                                }
                            }
                        });
                    });
                });
            if let Some(m) = set_mode {
                self.set_transform_mode(m);
            }
            if flip_h {
                self.flip_transform(true);
            }
            if flip_v {
                self.flip_transform(false);
            }
            if commit {
                self.commit_transform(ctx);
            } else if cancel {
                self.cancel_transform(ctx);
            }
        }
    }

    /// On-canvas gradient axis, colour stop handles, delete chip and drag hint.
    fn draw_gradient_overlay(&self, painter: &egui::Painter, canvas: Rect) {
        if self.tool != Tool::Gradient {
            return;
        }
        let Some(g) = &self.gradient else { return };
        // Live preview while dragging the axis / a stop (the layer itself is written on release).
        if self.gradient_dragging() {
            if let Some(tex) = &self.gradient_preview_tex {
                let a = self.doc_to_screen(canvas, 0.0, 0.0);
                let b = self.doc_to_screen(canvas, self.doc.width as f32, self.doc.height as f32);
                let r = Rect::from_two_pos(a, b).intersect(canvas);
                painter.image(tex.id(), r, Rect::from_min_max(Pos2::ZERO, Pos2::new(1.0, 1.0)), Color32::from_rgba_unmultiplied(255, 255, 255, 200));
            }
        }
        let a = self.doc_to_screen(canvas, g.start.0, g.start.1);
        let b = self.doc_to_screen(canvas, g.end.0, g.end.1);
        let dark = Color32::from_rgb(40, 40, 46);
        let accent = Color32::from_rgb(0x2E, 0x7C, 0xD6);
        painter.line_segment([a, b], Stroke::new(5.0, Color32::from_rgba_unmultiplied(255, 255, 255, 190)));
        painter.line_segment([a, b], Stroke::new(1.6, dark));
        // endpoint handles
        for (pt, label) in [(a, "起"), (b, "止")] {
            painter.circle_filled(pt + Vec2::new(0.0, 1.0), 8.5, Color32::from_black_alpha(50));
            painter.circle_filled(pt, 7.0, Color32::WHITE);
            painter.circle_stroke(pt, 7.0, Stroke::new(2.0, accent));
            painter.text(pt + Vec2::new(0.0, -16.0), Align2::CENTER_CENTER, label, FontId::proportional(10.0), accent);
        }
        let sel = g.selected;
        for (i, st) in self.gradient_stops.iter().enumerate() {
            let p = a + (b - a) * st.pos;
            let col = Color32::from_rgba_unmultiplied(st.color[0], st.color[1], st.color[2], st.color[3]);
            painter.circle_filled(p + Vec2::new(0.0, 1.0), 9.5, Color32::from_black_alpha(50));
            painter.circle_filled(p, 8.0, Color32::WHITE);
            painter.circle_filled(p, 5.8, col);
            let interior = st.pos > 0.002 && st.pos < 0.998;
            painter.circle_stroke(p, 8.0, Stroke::new(1.6, if interior { dark } else { accent }));
            if sel == Some(i) && interior {
                painter.circle_stroke(p, 11.5, Stroke::new(2.0, accent));
                // delete chip (top-right)
                let del = p + Vec2::new(13.0, -13.0);
                painter.circle_filled(del, 8.5, Color32::WHITE);
                painter.circle_stroke(del, 8.5, Stroke::new(1.4, Color32::from_rgb(200, 60, 60)));
                painter.line_segment([del + Vec2::new(-3.4, -3.4), del + Vec2::new(3.4, 3.4)], Stroke::new(1.5, Color32::from_rgb(200, 60, 60)));
                painter.line_segment([del + Vec2::new(3.4, -3.4), del + Vec2::new(-3.4, 3.4)], Stroke::new(1.5, Color32::from_rgb(200, 60, 60)));
            }
        }
        let mid = a + (b - a) * 0.5 + Vec2::new(0.0, 46.0);
        let lx = mid.x.clamp(canvas.left() + 210.0, canvas.right() - 210.0);
        let ly = mid.y.clamp(canvas.top() + 30.0, canvas.bottom() - 26.0);
        let mode = match self.gradient_kind {
            crate::app::GradientKind::Linear => "线性",
            crate::app::GradientKind::Radial => "径向",
        };
        draw_pill(
            painter,
            Pos2::new(lx, ly),
            &format!("{}渐变 · 拖动轴线端点改方向/范围 · 点轴线加色标 · 拖出色标删除 · 右侧「渐变设置」改颜色", mode),
            Align2::CENTER_TOP,
            10.0,
        );
    }

    /// Move tool transform box: outline, 8 scale handles and the rotation handle.
    fn draw_transform_box(&self, painter: &egui::Painter, canvas: Rect) {
        let Some(t) = &self.transform else { return };
        let accent = Color32::from_rgb(0x2E, 0x7C, 0xD6);
        let q = if t.mode != 0 {
            t.quad
        } else {
            let c0x = (t.bounds.0 + t.bounds.2) * 0.5 + t.tx;
            let c0y = (t.bounds.1 + t.bounds.3) * 0.5 + t.ty;
            let hw = (t.bounds.2 - t.bounds.0) * 0.5 * t.sx.abs();
            let hh = (t.bounds.3 - t.bounds.1) * 0.5 * t.sy.abs();
            let (sn, cs) = t.angle.sin_cos();
            let pt = |lx: f32, ly: f32| -> (f32, f32) {
                (c0x + lx * cs - ly * sn, c0y + lx * sn + ly * cs)
            };
            [pt(-hw, -hh), pt(hw, -hh), pt(hw, hh), pt(-hw, hh)]
        };
        let corners: Vec<Pos2> = q.iter().map(|&(x, y)| self.doc_to_screen(canvas, x, y)).collect();
        let mut poly: Vec<Pos2> = corners.clone();
        poly.push(corners[0]);
        painter.add(egui::Shape::line(poly.clone(), Stroke::new(3.0, Color32::from_rgba_unmultiplied(255, 255, 255, 200))));
        painter.add(egui::Shape::dashed_line(&poly, Stroke::new(1.4, accent), 6.0, 4.0));
        // mode badge at the top-left corner
        if t.mode != 0 {
            let badge = if t.mode == 1 { "透视变形" } else { "自定义变形" };
            draw_pill(painter, Pos2::new(corners[0].x, corners[0].y - 10.0), badge, Align2::CENTER_BOTTOM, 10.0);
        }
        // rotate handle stem
        let rot_pt = self.transform_handle_points(canvas).into_iter().find(|(id, _)| *id == 10).map(|(_, p)| p);
        if let Some(rp) = rot_pt {
            let top = if t.mode != 0 {
                Pos2::new((corners[0].x + corners[1].x) * 0.5, (corners[0].y + corners[1].y) * 0.5)
            } else {
                Pos2::new((corners[0].x + corners[1].x) * 0.5, (corners[0].y + corners[1].y) * 0.5)
            };
            painter.line_segment([top, rp], Stroke::new(1.4, accent));
            painter.circle_filled(rp, 8.0, Color32::WHITE);
            painter.circle_stroke(rp, 8.0, Stroke::new(2.0, accent));
            painter.circle_filled(rp, 3.0, accent);
        }
        // 8 handles: corners bigger squares, edges small squares
        for (id, hp) in self.transform_handle_points(canvas) {
            if id == 10 {
                continue;
            }
            let r = if id <= 5 { 7.0 } else { 5.5 };
            painter.rect_filled(Rect::from_center_size(hp + Vec2::new(0.0, 1.0), Vec2::splat(r * 2.0 + 2.0)), 3.0, Color32::from_black_alpha(40));
            painter.rect_filled(Rect::from_center_size(hp, Vec2::splat(r * 2.0)), 3.0, Color32::WHITE);
            painter.rect_stroke(Rect::from_center_size(hp, Vec2::splat(r * 2.0)), 3.0, Stroke::new(1.8, accent), StrokeKind::Inside);
        }
        // pill hint below the box
        let anchor = corners.iter().fold(corners[0], |acc, p| Pos2::new(acc.x.min(p.x), acc.y.max(p.y)));
        let lx = (anchor.x + 150.0).clamp(canvas.left() + 220.0, canvas.right() - 220.0);
        let ly = (anchor.y + 22.0).clamp(canvas.top() + 30.0, canvas.bottom() - 26.0);
        let hint = if t.mode == 0 {
            "移动工具（自由变换）：拖动框内移动 · 拖角/边缩放 · 拖顶部圆点旋转 · Enter / ✓ 应用 · Esc / ✕ 取消"
        } else {
            "透视 / 自定义变形：拖动四个角独立变形 · 拖框内整体移动 · 拖顶部圆点旋转 · Enter / ✓ 应用 · Esc / ✕ 取消"
        };
        draw_pill(painter, Pos2::new(lx, ly), hint, Align2::CENTER_TOP, 10.0);
    }

    /// Guide overlays: Ruler (straight edge) and Ellipse snap guides with drag handles.
    /// Dashed symmetry axis lines shown while a symmetry mode is active:
    /// vertical axis for left/right mirroring (Y), horizontal axis for top/bottom (X), both for 4-way.
    fn draw_symmetry_axes(&self, painter: &egui::Painter, canvas: Rect) {
        if self.sym_mode == 0 {
            return;
        }
        let w = self.doc.width as f32;
        let h = self.doc.height as f32;
        let mut segs: Vec<(Pos2, Pos2)> = Vec::new();
        if self.sym_mode == 1 || self.sym_mode == 3 {
            segs.push((self.doc_to_screen(canvas, w * 0.5, 0.0), self.doc_to_screen(canvas, w * 0.5, h)));
        }
        if self.sym_mode == 2 || self.sym_mode == 3 {
            segs.push((self.doc_to_screen(canvas, 0.0, h * 0.5), self.doc_to_screen(canvas, w, h * 0.5)));
        }
        for (a, b) in segs {
            // white halo under a blue dashed line so the axis reads on any artwork
            painter.add(egui::Shape::dashed_line(
                &[a, b],
                Stroke::new(2.4, Color32::from_rgba_unmultiplied(255, 255, 255, 200)),
                9.0,
                6.0,
            ));
            painter.add(egui::Shape::dashed_line(
                &[a + Vec2::new(0.6, 0.6), b + Vec2::new(0.6, 0.6)],
                Stroke::new(1.5, Color32::from_rgb(0x1E, 0x70, 0xDA)),
                9.0,
                6.0,
            ));
            // small perpendicular ticks at both ends
            let dir = (b - a).normalized();
            let n = Vec2::new(-dir.y, dir.x);
            for p in [a, b] {
                painter.line_segment([p - n * 5.0, p + n * 5.0], Stroke::new(1.5, Color32::from_rgb(0x1E, 0x70, 0xDA)));
            }
        }
    }

    fn draw_guides(&self, painter: &egui::Painter, canvas: Rect) {
        let accent = Color32::from_rgb(0x2E, 0x7C, 0xD6);
        if let Some(r) = self.ruler {
            let ((ax, ay), (bx, by)) = r.endpoints();
            let a = self.doc_to_screen(canvas, ax, ay);
            let b = self.doc_to_screen(canvas, bx, by);
            painter.line_segment([a, b], Stroke::new(5.0, Color32::from_rgba_unmultiplied(255, 255, 255, 160)));
            painter.line_segment([a, b], Stroke::new(1.6, accent));
            let seg = b - a;
            let total = seg.length();
            if total > 1.0 {
                let dir = seg / total;
                let nrm = Vec2::new(-dir.y, dir.x);
                let ticks = (total / 18.0).floor().max(1.0) as usize;
                for i in 0..=ticks {
                    let t = i as f32 / ticks as f32;
                    let p = a + seg * t;
                    let h = if i % 5 == 0 { 7.0 } else { 3.5 };
                    painter.line_segment([p - nrm * h, p + nrm * h], Stroke::new(1.0, Color32::from_rgba_unmultiplied(46, 124, 214, 210)));
                }
            }
            for pt in [a, b] {
                let hot = self.guide_drag.is_some() && (self.guide_drag.map_or(false, |d| !d.ellipse));
                let _ = hot;
                painter.circle_filled(pt + Vec2::new(0.0, 1.0), 7.5, Color32::from_black_alpha(50));
                painter.circle_filled(pt, 7.0, Color32::WHITE);
                painter.circle_stroke(pt, 7.0, Stroke::new(1.6, accent));
                painter.circle_filled(pt, 2.4, accent);
            }
            let c = self.doc_to_screen(canvas, r.cx, r.cy);
            painter.circle_filled(c, 4.5, accent);
            painter.circle_stroke(c, 4.5, Stroke::new(1.2, Color32::WHITE));
            // close chip above the ruler centre: click to turn the ruler off
            let chip = c + Vec2::new(0.0, -22.0);
            painter.circle_filled(chip + Vec2::new(0.0, 1.0), 11.0, Color32::from_black_alpha(45));
            painter.circle_filled(chip, 10.5, Color32::WHITE);
            painter.circle_stroke(chip, 10.5, Stroke::new(1.4, accent));
            painter.line_segment([chip + Vec2::new(-3.8, -3.8), chip + Vec2::new(3.8, 3.8)], Stroke::new(1.6, Color32::from_rgb(70, 70, 78)));
            painter.line_segment([chip + Vec2::new(3.8, -3.8), chip + Vec2::new(-3.8, 3.8)], Stroke::new(1.6, Color32::from_rgb(70, 70, 78)));
            let dragging = self.guide_drag.map_or(false, |d| !d.ellipse);
            if dragging || self.guide_hover_hint(canvas, c) {
                let lx = c.x.clamp(canvas.left() + 170.0, canvas.right() - 170.0);
                let ly = (c.y + 16.0).clamp(canvas.top() + 20.0, canvas.bottom() - 24.0);
                draw_pill(painter, Pos2::new(lx, ly), "标尺参考线 — 拖动本体移动，拖动端点旋转/缩放（按 R 隐藏）", Align2::CENTER_TOP, 10.0);
            }
        }
        if let Some(e) = self.ellipse_guide {
            let steps = 84usize;
            let pts: Vec<Pos2> = (0..=steps)
                .map(|i| {
                    let t = std::f32::consts::TAU * (i as f32 / steps as f32);
                    let (x, y) = e.point_at(t);
                    self.doc_to_screen(canvas, x, y)
                })
                .collect();
            painter.add(egui::Shape::line(pts.clone(), Stroke::new(4.0, Color32::from_rgba_unmultiplied(255, 255, 255, 160))));
            painter.add(egui::Shape::line(pts, Stroke::new(1.5, accent)));
            let (x0, y0) = e.point_at(0.0);
            let (x1, y1) = e.point_at(-std::f32::consts::FRAC_PI_2);
            let hx = self.doc_to_screen(canvas, x0, y0);
            let hy = self.doc_to_screen(canvas, x1, y1);
            let c = self.doc_to_screen(canvas, e.cx, e.cy);
            // dashed major axes
            painter.add(egui::Shape::dashed_line(&[c - (hx - c), hx], Stroke::new(1.0, Color32::from_rgba_unmultiplied(46, 124, 214, 140)), 5.0, 4.0));
            painter.add(egui::Shape::dashed_line(&[c - (hy - c), hy], Stroke::new(1.0, Color32::from_rgba_unmultiplied(46, 124, 214, 140)), 5.0, 4.0));
            for pt in [hx, hy] {
                painter.circle_filled(pt + Vec2::new(0.0, 1.0), 7.5, Color32::from_black_alpha(50));
                painter.circle_filled(pt, 7.0, Color32::WHITE);
                painter.circle_stroke(pt, 7.0, Stroke::new(1.6, accent));
                painter.circle_filled(pt, 2.4, accent);
            }
            painter.circle_filled(c + Vec2::new(0.0, 1.0), 5.5, Color32::from_black_alpha(50));
            painter.circle_filled(c, 5.0, Color32::WHITE);
            painter.circle_stroke(c, 5.0, Stroke::new(1.4, accent));
            let dragging = self.guide_drag.map_or(false, |d| d.ellipse);
            if dragging || self.guide_hover_hint(canvas, c) {
                let lx = c.x.clamp(canvas.left() + 170.0, canvas.right() - 170.0);
                let ly = (c.y + 16.0).clamp(canvas.top() + 20.0, canvas.bottom() - 24.0);
                draw_pill(painter, Pos2::new(lx, ly), "椭圆参考线 — 拖动中心移动，拖动手柄设置宽/高（按 E 隐藏）", Align2::CENTER_TOP, 10.0);
            }
        }
    }

    fn guide_hover_hint(&self, canvas: Rect, _c: Pos2) -> bool {
        let _ = canvas;
        false
    }

    /// Spacebar / ring navigation puck: blue zoom centre, pan ring, rotate knob, close badge.
    fn draw_nav_puck(&self, painter: &egui::Painter, canvas: Rect, hover: Option<Pos2>) {
        let Some(np) = self.nav_puck else { return };
        let c = np.pos;
        let mode = self.nav_drag.map(|d| d.mode);
        let hot = |p: Pos2, rad: f32| hover.map_or(false, |h| h.distance(p) <= rad);
        // outer plate
        painter.circle_filled(c + Vec2::new(0.0, 4.0), NAV_RADIUS + 3.0, Color32::from_black_alpha(40));
        painter.circle_filled(c, NAV_RADIUS, Color32::from_rgba_unmultiplied(0xF7, 0xF8, 0xFA, 240));
        painter.circle_stroke(c, NAV_RADIUS, Stroke::new(1.4, Color32::from_rgba_unmultiplied(0xA9, 0xAD, 0xB4, 220)));
        // four pan triangles (ring area)
        let pan_hot = mode == Some(NavMode::Pan) || hot([c + Vec2::new(NAV_RADIUS - 8.0, 0.0), c - Vec2::new(NAV_RADIUS - 8.0, 0.0)][0], 9999.0) && false;
        let _ = pan_hot;
        for k in 0..4 {
            let a = k as f32 * std::f32::consts::FRAC_PI_2;
            let dir = Vec2::new(a.cos(), a.sin());
            let tip = c + dir * (NAV_RADIUS - 7.0);
            let base = c + dir * (NAV_RADIUS - 17.0);
            let nrm = Vec2::new(-dir.y, dir.x) * 4.5;
            let col = if mode == Some(NavMode::Pan) {
                Color32::from_rgb(0x3F, 0x8F, 0xD8)
            } else {
                Color32::from_rgb(0x7A, 0x80, 0x88)
            };
            painter.add(egui::Shape::convex_polygon(vec![tip, base + nrm, base - nrm], col, Stroke::NONE));
        }
        // pan hover ring
        if mode == Some(NavMode::Pan) || (mode.is_none() && hover.map_or(false, |h| {
            let r = h.distance(c);
            r > 32.0 && r <= NAV_RADIUS && (h - c).x.abs() > 0.0 || (h - c).y.abs() > 0.0
        })) {
        }
        // centre zoom disc
        let centre_hot = mode == Some(NavMode::Zoom) || hot(c, 31.0);
        painter.circle_filled(c + Vec2::new(0.0, 1.5), 29.0, Color32::from_black_alpha(45));
        painter.circle_filled(
            c,
            28.0,
            if centre_hot { Color32::from_rgb(0x5A, 0xA3, 0xE4) } else { Color32::from_rgb(0x3F, 0x8F, 0xD8) },
        );
        painter.circle_stroke(c, 28.0, Stroke::new(1.4, if centre_hot { Color32::WHITE } else { Color32::from_rgba_unmultiplied(255, 255, 255, 180) }));
        // magnifier glyph
        let mag = Color32::WHITE;
        painter.circle_stroke(c + Vec2::new(-2.0, -2.0), 8.5, Stroke::new(2.2, mag));
        painter.line_segment([c + Vec2::new(4.2, 4.2), c + Vec2::new(10.0, 10.0)], Stroke::new(2.6, mag));
        // rotate knob at the bottom of the ring
        let knob = c + Vec2::new(0.0, NAV_RADIUS - 11.0);
        let knob_hot = mode == Some(NavMode::Rotate) || hot(knob, 16.0);
        painter.circle_filled(knob + Vec2::new(0.0, 1.4), 15.0, Color32::from_black_alpha(42));
        painter.circle_filled(knob, 14.0, if knob_hot { Color32::from_rgb(0x3F, 0x8F, 0xD8) } else { Color32::WHITE });
        painter.circle_stroke(knob, 14.0, Stroke::new(1.3, if knob_hot { ACCENT_LIGHT } else { Color32::from_rgb(0xA9, 0xAD, 0xB4) }));
        let kink = if knob_hot { Color32::WHITE } else { Color32::from_rgb(0x3A, 0x3E, 0x45) };
        // curved arrow
        let arc: Vec<Pos2> = (0..=12)
            .map(|i| {
                let a = -2.2 + 3.9 * (i as f32 / 12.0);
                knob + Vec2::new(a.cos(), a.sin()) * 6.5
            })
            .collect();
        painter.add(egui::Shape::line(arc.clone(), Stroke::new(1.8, kink)));
        if let (Some(end), Some(prev)) = (arc.last(), arc.get(arc.len() - 3)) {
            let d = (*end - *prev).normalized();
            let n = Vec2::new(-d.y, d.x);
            painter.add(egui::Shape::convex_polygon(
                vec![*end + d * 4.5, *end + n * 3.0, *end - n * 3.0],
                kink,
                Stroke::NONE,
            ));
        }
        // persistent close badge
        if np.persistent {
            let cb = c + Vec2::new(56.0, -56.0);
            let cb_hot = hot(cb, 13.0);
            painter.circle_filled(cb + Vec2::new(0.0, 1.2), 12.0, Color32::from_black_alpha(40));
            painter.circle_filled(cb, 11.5, if cb_hot { Color32::from_rgb(0xE0, 0x55, 0x50) } else { Color32::WHITE });
            painter.circle_stroke(cb, 11.5, Stroke::new(1.2, if cb_hot { ACCENT_LIGHT } else { Color32::from_rgb(0xA9, 0xAD, 0xB4) }));
            let xc = if cb_hot { Color32::WHITE } else { Color32::from_rgb(0x3A, 0x3E, 0x45) };
            for (a, b) in [((-3.5, -3.5), (3.5, 3.5)), ((-3.5, 3.5), (3.5, -3.5))] {
                painter.line_segment([cb + Vec2::new(a.0, a.1), cb + Vec2::new(b.0, b.1)], Stroke::new(1.8, xc));
            }
        }
        // status pill while dragging (or hover hint)
        let label = match mode {
            Some(NavMode::Zoom) => format!("缩放 {:.0}%", self.zoom * 100.0),
            Some(NavMode::Pan) => "移动画布".to_string(),
            Some(NavMode::Rotate) => format!("旋转 {:.0}°", self.view_rot.to_degrees()),
            None => String::new(),
        };
        if !label.is_empty() {
            let ly = (c.y + NAV_RADIUS + 10.0).clamp(canvas.top() + 10.0, canvas.bottom() - 30.0);
            draw_pill(painter, Pos2::new(c.x, ly), &label, Align2::CENTER_TOP, 11.0);
        }
    }

    /// Expanded 8-slot ring around a Puck or Lagoon Menu icon (right-click hold / tap-hold).
    fn draw_puck_ring(&self, painter: &egui::Painter, canvas: Rect) {
        let Some(ring) = &self.puck_ring else { return };
        let c = ring.center;
        painter.circle_stroke(c, RING_RADIUS, Stroke::new(1.0, Color32::from_rgba_unmultiplied(90, 95, 102, 110)));
        // centre hub
        painter.circle_filled(c + Vec2::new(0.0, 2.0), 18.0, Color32::from_black_alpha(45));
        painter.circle_filled(c, 17.0, Color32::from_rgb(0xF6, 0xF7, 0xF9));
        painter.circle_stroke(c, 17.0, Stroke::new(1.3, Color32::from_rgb(0xB0, 0xB4, 0xBA)));
        painter.circle_filled(c, 5.0, Color32::from_rgb(0x36, 0x3A, 0x40));
        for i in 0..8 {
            let sp = ring_slot_pos(c, i);
            let hot = ring.hover == Some(i);
            let r = Rect::from_center_size(sp, Vec2::splat(RING_BUTTON));
            painter.rect_filled(r.translate(Vec2::new(0.0, 2.0)), 6.0, Color32::from_black_alpha(45));
            painter.rect_filled(r, 6.0, if hot { Color32::from_rgb(0x3F, 0x8F, 0xD8) } else { Color32::from_rgb(0xF6, 0xF7, 0xF9) });
            painter.rect_stroke(
                r,
                6.0,
                Stroke::new(1.3, if hot { ACCENT_LIGHT } else { Color32::from_rgb(0xB0, 0xB4, 0xBA) }),
                StrokeKind::Inside,
            );
            let slot = self.ring_slots.get(i).cloned().unwrap_or_default();
            let glyph = crate::ring::slot_glyph(&slot);
            let ink = if hot { Color32::WHITE } else { Color32::from_rgb(0x2F, 0x33, 0x3A) };
            let fs = if glyph.chars().count() > 2 { 10.5 } else { 15.0 };
            painter.text(sp, Align2::CENTER_CENTER, glyph, FontId::proportional(fs), ink);
            // tiny slot index so an unbound ("·") slot is still identifiable
            painter.text(
                sp + Vec2::new(RING_BUTTON * 0.5 - 6.0, RING_BUTTON * 0.5 - 6.0),
                Align2::CENTER_CENTER,
                format!("{}", i + 1),
                FontId::proportional(7.5),
                ink.gamma_multiply(0.7),
            );
        }
        if let Some(i) = ring.hover {
            let slot = self.ring_slots.get(i).cloned().unwrap_or_default();
            {
                let label = crate::ring::slot_label(&slot);
                let sp = ring_slot_pos(c, i);
                let (anchor, align) = if sp.y >= c.y {
                    (Pos2::new(sp.x, sp.y + RING_BUTTON * 0.5 + 8.0), Align2::CENTER_TOP)
                } else {
                    (Pos2::new(sp.x, sp.y - RING_BUTTON * 0.5 - 8.0), Align2::CENTER_BOTTOM)
                };
                let ax = anchor.x.clamp(canvas.left() + 150.0, canvas.right() - 150.0);
                let ay = anchor.y.clamp(canvas.top() + 26.0, canvas.bottom() - 26.0);
                draw_pill(painter, Pos2::new(ax, ay), &label, align, 11.0);
            }
        }
    }

    /// Tap-hold marking menu around the pressed Lagoon icon or layer row.
    fn draw_marking(&self, painter: &egui::Painter, canvas: Rect) {
        let Some(mm) = &self.marking else { return };
        let c = mm.center;
        let n = mm.items.len().max(1);
        painter.circle_stroke(c, MARK_RADIUS, Stroke::new(1.0, Color32::from_rgba_unmultiplied(90, 95, 102, 90)));
        // centre glyph of the pressed target
        painter.circle_filled(c + Vec2::new(0.0, 2.5), 25.0, Color32::from_black_alpha(45));
        painter.circle_filled(c, 24.0, Color32::from_rgb(0x3A, 0x3E, 0x45));
        painter.circle_stroke(c, 24.0, Stroke::new(1.6, Color32::WHITE));
        let glyph = match mm.kind {
            MarkingKind::LagoonView => 0,
            MarkingKind::LagoonBrush => 2,
            MarkingKind::LagoonColor => 3,
            MarkingKind::LagoonPointer => 4,
            MarkingKind::LagoonLayer | MarkingKind::LayerRow(_) => 5,
        };
        draw_lagoon_glyph(painter, c, glyph, Color32::WHITE, 11.5);
        for (i, item) in mm.items.iter().enumerate() {
            let sp = mark_slot_pos(c, i, n);
            let hot = mm.hover == Some(i);
            let r = MARK_BUTTON * 0.5;
            painter.circle_filled(sp + Vec2::new(0.0, 2.0), r, Color32::from_black_alpha(45));
            painter.circle_filled(sp, r, if hot { Color32::from_rgb(0x3F, 0x8F, 0xD8) } else { Color32::from_rgb(0xF6, 0xF7, 0xF9) });
            painter.circle_stroke(
                sp,
                r,
                Stroke::new(1.3, if hot { ACCENT_LIGHT } else { Color32::from_rgb(0xB0, 0xB4, 0xBA) }),
            );
            let ink = if hot { Color32::WHITE } else { Color32::from_rgb(0x2F, 0x33, 0x3A) };
            match item.icon {
                MarkIcon::Text(t) => {
                    painter.text(sp, Align2::CENTER_CENTER, t, FontId::proportional(11.5), ink);
                }
                MarkIcon::Swatch(rgb) => {
                    let rr = Rect::from_center_size(sp, Vec2::splat(19.0));
                    painter.rect_filled(rr, 3.0, Color32::from_rgb(rgb[0], rgb[1], rgb[2]));
                    painter.rect_stroke(
                        rr,
                        3.0,
                        Stroke::new(1.2, if hot { Color32::WHITE } else { Color32::from_rgb(0x6C, 0x71, 0x78) }),
                        StrokeKind::Inside,
                    );
                }
                MarkIcon::BrushDab => {
                    let base = if hot { Color32::WHITE } else { Color32::from_rgb(self.fg[0], self.fg[1], self.fg[2]) };
                    for k in (1..=4).rev() {
                        let f = k as f32 / 4.0;
                        painter.circle_filled(sp, 11.0 * f, Color32::from_rgba_unmultiplied(base.r(), base.g(), base.b(), (f * 0.85 * 255.0) as u8));
                    }
                }
                MarkIcon::ToolGlyph(t) => {
                    let ch = match t {
                        Tool::Move => "M",
                        Tool::SelectRect => "▭",
                        Tool::SelectEllipse => "◯",
                        Tool::Lasso => "∿",
                        Tool::MagicWand => "✦",
                        Tool::Crop => "⧉",
                        Tool::Text => "T",
                        _ => "·",
                    };
                    painter.text(sp, Align2::CENTER_CENTER, ch, FontId::proportional(13.5), ink);
                }
            }
            // small text label on the outer side of the button (above top slots, below bottom slots),
            // kept inside the canvas so long labels never overlap the hub or each other
            let galley = painter.layout_no_wrap(item.label.clone(), FontId::proportional(8.5), Color32::from_rgb(0x2C, 0x30, 0x36));
            let gsz = galley.size();
            let above = sp.y < c.y - 1.0;
            let mut gr = if above {
                Rect::from_min_size(Pos2::new(sp.x - gsz.x * 0.5, sp.y - r - 2.0 - gsz.y), gsz)
            } else {
                Rect::from_min_size(Pos2::new(sp.x - gsz.x * 0.5, sp.y + r + 2.0), gsz)
            };
            if gr.left() < canvas.left() + 2.0 {
                gr = gr.translate(Vec2::new(canvas.left() + 2.0 - gr.left(), 0.0));
            }
            if gr.right() > canvas.right() - 2.0 {
                gr = gr.translate(Vec2::new(canvas.right() - 2.0 - gr.right(), 0.0));
            }
            if gr.top() < canvas.top() + 2.0 {
                gr = gr.translate(Vec2::new(0.0, canvas.top() + 2.0 - gr.top()));
            }
            if gr.bottom() > canvas.bottom() - 2.0 {
                gr = gr.translate(Vec2::new(0.0, canvas.bottom() - 2.0 - gr.bottom()));
            }
            painter.rect_filled(gr.expand2(Vec2::new(3.0, 1.0)), 3.0, Color32::from_rgba_unmultiplied(255, 255, 255, 205));
            painter.galley(gr.min, galley, Color32::from_rgb(0x2C, 0x30, 0x36));
        }
        if let Some(i) = mm.hover {
            if let Some(item) = mm.items.get(i) {
                let ly = (c.y + MARK_RADIUS + 14.0).clamp(canvas.top() + 20.0, canvas.bottom() - 30.0);
                draw_pill(painter, Pos2::new(c.x, ly), &item.label, Align2::CENTER_TOP, 11.0);
            }
        }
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

/// Vector glyphs for the 8 slots of the expanded Puck ring (`RING_SLOTS` order).
fn draw_ring_glyph(p: &egui::Painter, c: Pos2, i: usize, color: Color32) {
    let half = 11.0f32;
    let pt = |x: f32, y: f32| -> Pos2 { Pos2::new(c.x + x * half, c.y + y * half) };
    let st = Stroke::new(1.5, color);
    match i {
        0 => {
            // ruler: diagonal bar with ticks
            p.line_segment([pt(-0.85, 0.85), pt(0.85, -0.85)], Stroke::new(2.2, color));
            for k in 0..4 {
                let t = -0.5 + k as f32 * 0.34;
                let x = t;
                let y = -t;
                p.line_segment([pt(x, y), pt(x - 0.30, y - 0.30)], st);
            }
        }
        1 => {
            // ellipse
            p.add(egui::Shape::ellipse_stroke(c, Vec2::new(half * 0.95, half * 0.66), st));
        }
        2 => {
            // layers: stacked sheets
            for k in 0..2 {
                let oy = -0.28 + k as f32 * 0.52;
                let r = Rect::from_min_max(pt(-0.85, oy - 0.22), pt(0.85, oy + 0.22));
                p.rect_stroke(r, 1.0, st, StrokeKind::Inside);
            }
        }
        3 => {
            // symmetry X (mirror across horizontal axis)
            p.line_segment([pt(-0.9, 0.0), pt(0.9, 0.0)], st);
            p.line_segment([pt(-0.45, -0.75), pt(0.45, -0.75)], Stroke::new(2.0, color));
            p.line_segment([pt(-0.45, 0.75), pt(0.45, 0.75)], Stroke::new(2.0, color));
        }
        4 => {
            // symmetry Y (mirror across vertical axis)
            p.line_segment([pt(0.0, -0.9), pt(0.0, 0.9)], st);
            p.line_segment([pt(-0.75, -0.45), pt(-0.75, 0.45)], Stroke::new(2.0, color));
            p.line_segment([pt(0.75, -0.45), pt(0.75, 0.45)], Stroke::new(2.0, color));
        }
        5 => {
            // 1:1 actual size
            p.text(c, Align2::CENTER_CENTER, "1:1", FontId::proportional(11.0), color);
        }
        6 => {
            // magnifier (Zoom / Rotate / Move Canvas)
            p.circle_stroke(pt(-0.15, -0.15), half * 0.52, Stroke::new(1.8, color));
            p.line_segment([pt(0.25, 0.25), pt(0.78, 0.78)], Stroke::new(2.3, color));
        }
        _ => {
            // fit to view: four corner brackets
            for sx in [-1.0f32, 1.0] {
                for sy in [-1.0f32, 1.0] {
                    let cx = sx * 0.82;
                    let cy = sy * 0.82;
                    p.line_segment([pt(cx, cy), pt(cx - sx * 0.42, cy)], st);
                    p.line_segment([pt(cx, cy), pt(cx, cy - sy * 0.42)], st);
                }
            }
        }
    }
}

pub const ACCENT_LIGHT: Color32 = Color32::from_rgb(0x8C, 0xBF, 0xF0);
