//! Floating windows: Brush Library, Color Editor, Custom Colors, Preferences, About, Quick Guide,
//! the file dialog and the Text tool dialog.

use crate::app::{hsv_to_rgb, rgb_to_hsv, DialogKind, GradientKind, SketchApp, TextDraft};
use crate::brush::BrushParams;
use crate::io;
use crate::tools::Tool;
use crate::ui::{hex, parse_hex, ACCENT, BORDER, MUTED, PANEL_LIGHT, TEXT};
use eframe::egui::{self, Align2, Color32, FontId, Pos2, Rect, Sense, Stroke, StrokeKind, Ui, Vec2};

fn swatch(ui: &mut Ui, rgb: [u8; 3], size: f32, selected: bool) -> egui::Response {
    let (rect, resp) = ui.allocate_exact_size(Vec2::splat(size), Sense::click());
    let p = ui.painter().clone();
    p.rect_filled(rect, 3, Color32::from_rgb(rgb[0], rgb[1], rgb[2]));
    p.rect_stroke(
        rect,
        3,
        Stroke::new(if selected { 2.0 } else { 1.0 }, if selected { ACCENT } else { BORDER }),
        StrokeKind::Inside,
    );
    resp.on_hover_text(hex(rgb))
}

fn section_title(ui: &mut Ui, title: &str, hint: &str) {
    ui.add_space(7.0);
    ui.horizontal(|ui| {
        let (r, _) = ui.allocate_exact_size(Vec2::new(3.0, 15.0), Sense::hover());
        ui.painter().rect_filled(r, 1.5, ACCENT);
        ui.label(egui::RichText::new(title).size(12.0).strong().color(TEXT));
        if !hint.is_empty() {
            ui.label(egui::RichText::new(hint).size(10.0).color(MUTED));
        }
    });
    ui.add_space(2.0);
}

#[allow(clippy::too_many_arguments)]
fn slider_row(
    ui: &mut Ui,
    label: &str,
    tip: &str,
    value: &mut f32,
    range: std::ops::RangeInclusive<f32>,
    log: bool,
    changed: &mut bool,
) {
    ui.label(egui::RichText::new(label).size(11.0).color(TEXT)).on_hover_text(tip);
    let mut slider = egui::Slider::new(value, range).show_value(true).clamp_to_range(true);
    if log {
        slider = slider.logarithmic(true);
    }
    if ui.add(slider).on_hover_text(tip).changed() {
        *changed = true;
    }
    ui.end_row();
}

/// CSP-style pressure curve editor: draws the pressure input → output curve and lets the user
/// drag vertically to change the response exponent (up = harder start, down = softer start).
fn pressure_curve_widget(ui: &mut egui::Ui, curve: &mut f32) -> bool {
    let (rect, resp) = ui.allocate_exact_size(Vec2::new(132.0, 64.0), egui::Sense::click_and_drag());
    let p = ui.painter().clone();
    p.rect_filled(rect, 4.0, Color32::WHITE);
    p.rect_stroke(rect, 4.0, Stroke::new(1.0, BORDER), StrokeKind::Inside);
    let inner = rect.shrink(6.0);
    // grid: 4x4
    for k in 1..4 {
        let t = k as f32 / 4.0;
        let x = inner.left() + inner.width() * t;
        let y = inner.top() + inner.height() * t;
        p.line_segment([Pos2::new(x, inner.top()), Pos2::new(x, inner.bottom())], Stroke::new(0.6, Color32::from_rgb(0xE3, 0xE6, 0xEA)));
        p.line_segment([Pos2::new(inner.left(), y), Pos2::new(inner.right(), y)], Stroke::new(0.6, Color32::from_rgb(0xE3, 0xE6, 0xEA)));
    }
    // diagonal reference (linear 1:1)
    p.line_segment([inner.left_bottom(), inner.right_top()], Stroke::new(0.8, Color32::from_rgb(0xC8, 0xCC, 0xD2)));
    // curve
    let pts: Vec<Pos2> = (0..=40)
        .map(|i| {
            let t = i as f32 / 40.0;
            let y = t.clamp(0.0, 1.0).powf(curve.clamp(0.25, 4.0));
            Pos2::new(inner.left() + inner.width() * t, inner.bottom() - inner.height() * y)
        })
        .collect();
    p.add(egui::Shape::line(pts, Stroke::new(1.8, Color32::from_rgb(0x2E, 0x7C, 0xD6))));
    let mut changed = false;
    if resp.clicked() || resp.dragged() {
        if let Some(pos) = resp.interact_pointer_pos() {
            let t = ((pos.y - inner.top()) / inner.height()).clamp(0.0, 1.0);
            let v = 4.0f32.powf(1.0 - 2.0 * t);
            let v = (v * 100.0).round() / 100.0;
            if (v - *curve).abs() > 0.005 {
                *curve = v;
                changed = true;
            }
        }
    }
    resp.on_hover_text("笔压曲线：横向 = 输入笔压（左轻右重），纵向 = 输出强度（下小上大）。上下拖动调整曲线弯曲程度。");
    changed
}


// ---------------- round-14: CSP 控制源 (影响源) ----------------

const SRC_GLYPHS: [&str; 4] = ["笔", "倾", "速", "随"];

/// Hover text listing the sources bound to `ch`.
fn dyn_tip(name: &str, ch: &crate::dynamics::DynChannel) -> String {
    use crate::dynamics::{SRC_HAS_MAX, SRC_NAMES};
    if !ch.any_on() {
        return format!("{name}：控制源未设置。点击打开 CSP 控制源设置（笔压 / 倾斜 / 速度 / 随机）");
    }
    let mut parts: Vec<String> = Vec::new();
    for s in 0..4 {
        if ch.on[s] {
            let mut t = format!("{}(最小{:.0}%", SRC_NAMES[s], ch.min[s] * 100.0);
            if SRC_HAS_MAX[s] {
                t.push_str(&format!(" 最大{:.0}%", ch.max[s] * 100.0));
            }
            t.push(')');
            parts.push(t);
        }
    }
    format!("{name} 控制源：{} —— 点击编辑曲线", parts.join(" · "))
}

/// CSP-style 控制源 button (a tiny response-curve glyph). Filled when any source is bound.
fn ctrl_button(ui: &mut Ui, mask: u8) -> egui::Response {
    let (rect, resp) = ui.allocate_exact_size(Vec2::new(26.0, 18.0), Sense::click());
    let p = ui.painter().clone();
    let active = mask != 0;
    let bg = if active {
        ACCENT
    } else if resp.hovered() {
        Color32::from_rgb(0xE6, 0xEB, 0xF3)
    } else {
        Color32::from_rgb(0xF3, 0xF5, 0xF8)
    };
    p.rect_filled(rect, 3.0, bg);
    p.rect_stroke(rect, 3.0, Stroke::new(1.0, if active { ACCENT } else { BORDER }), StrokeKind::Inside);
    let col = if active { Color32::WHITE } else { Color32::from_rgb(0x3C, 0x45, 0x50) };
    let r = rect.shrink2(Vec2::new(5.0, 4.5));
    let pts = vec![
        Pos2::new(r.left(), r.bottom() - r.height() * 0.10),
        Pos2::new(r.left() + r.width() * 0.30, r.bottom() - r.height() * 0.14),
        Pos2::new(r.left() + r.width() * 0.62, r.bottom() - r.height() * 0.52),
        Pos2::new(r.right(), r.top() + r.height() * 0.08),
    ];
    p.add(egui::Shape::line(pts, Stroke::new(1.4, col)));
    if active {
        p.circle_filled(Pos2::new(rect.right() - 3.5, rect.top() + 3.5), 1.8, Color32::WHITE);
    }
    resp
}

/// A parameter row with a 控制源 button next to the label. Returns true when the button was clicked.
#[allow(clippy::too_many_arguments)]
fn slider_row_ctrl(
    ui: &mut Ui,
    label: &str,
    tip: &str,
    value: &mut f32,
    range: std::ops::RangeInclusive<f32>,
    log: bool,
    changed: &mut bool,
    ch: &crate::dynamics::DynChannel,
    chan_name: &str,
) -> bool {
    let mut clicked = false;
    ui.horizontal(|ui| {
        ui.label(egui::RichText::new(label).size(11.0).color(TEXT)).on_hover_text(tip);
        if ctrl_button(ui, ch.mask()).on_hover_text(dyn_tip(chan_name, ch)).clicked() {
            clicked = true;
        }
    });
    let mut slider = egui::Slider::new(value, range).show_value(true).clamp_to_range(true);
    if log {
        slider = slider.logarithmic(true);
    }
    if ui.add(slider).on_hover_text(tip).changed() {
        *changed = true;
    }
    ui.end_row();
    clicked
}

/// A legacy slider row that is greyed out (with a hint) once a 控制源 channel takes it over.
#[allow(clippy::too_many_arguments)]
fn legacy_slider_row(
    ui: &mut Ui,
    label: &str,
    tip: &str,
    value: &mut f32,
    range: std::ops::RangeInclusive<f32>,
    log: bool,
    changed: &mut bool,
    locked: bool,
) {
    if locked {
        ui.label(egui::RichText::new(label).size(11.0).color(MUTED))
            .on_hover_text("该参数已由「控制源设置」接管：点击参数行的曲线按钮编辑，或在控制源设置里取消全部控制源后恢复此处。");
        ui.label(egui::RichText::new("已由控制源接管").size(10.0).color(MUTED));
        ui.end_row();
    } else {
        slider_row(ui, label, tip, value, range, log, changed);
    }
}

/// One CSP-style response graph (笔压 / 倾斜 / 速度) in the 控制源设置 dialog.
/// Click on empty space adds a point, dragging moves it, dragging it out of the graph deletes it
/// (endpoints stay pinned to x = 0 / 1). Disabled sources are drawn grey and cannot be edited.
fn dyn_curve_graph(
    ui: &mut Ui,
    src: usize,
    curve: &mut crate::dynamics::Curve,
    on: bool,
    drag: &mut Option<(usize, usize)>,
    size: Vec2,
) {
    use crate::dynamics::{MAX_POINTS, SRC_AXIS_LABELS};
    // Use click_and_drag so the graph area captures the pointer itself; otherwise the
    // surrounding window would treat a press-drag inside the graph as a window drag.
    let (rect, _resp) = ui.allocate_exact_size(size, if on { Sense::click_and_drag() } else { Sense::hover() });
    let p = ui.painter().clone();
    let plot = Rect::from_min_max(
        Pos2::new(rect.left() + 32.0, rect.top() + 6.0),
        Pos2::new(rect.right() - 4.0, rect.bottom() - 22.0),
    );
    p.rect_filled(plot, 3.0, if on { Color32::WHITE } else { Color32::from_rgb(0xF4, 0xF6, 0xF8) });
    p.rect_stroke(plot, 3.0, Stroke::new(1.0, BORDER), StrokeKind::Inside);
    // 4 × 4 grid
    for k in 1..4 {
        let t = k as f32 / 4.0;
        let gx = plot.left() + plot.width() * t;
        let gy = plot.top() + plot.height() * t;
        let gc = Color32::from_rgb(0xE8, 0xEB, 0xEF);
        p.line_segment([Pos2::new(gx, plot.top()), Pos2::new(gx, plot.bottom())], Stroke::new(0.6, gc));
        p.line_segment([Pos2::new(plot.left(), gy), Pos2::new(plot.right(), gy)], Stroke::new(0.6, gc));
    }
    // axis captions
    let small = FontId::proportional(8.5);
    p.text(Pos2::new(plot.left() - 4.0, plot.top()), Align2::RIGHT_TOP, "100%", small.clone(), MUTED);
    p.text(Pos2::new(plot.left() - 4.0, plot.center().y), Align2::RIGHT_CENTER, "输出", small.clone(), MUTED);
    p.text(Pos2::new(plot.left() - 4.0, plot.bottom()), Align2::RIGHT_BOTTOM, "0%", small.clone(), MUTED);
    let labels = SRC_AXIS_LABELS[src];
    p.text(Pos2::new(plot.left(), plot.bottom() + 3.0), Align2::LEFT_TOP, labels[0], small.clone(), MUTED);
    p.text(Pos2::new(plot.center().x, plot.bottom() + 3.0), Align2::CENTER_TOP, labels[1], small.clone(), MUTED);
    p.text(Pos2::new(plot.right(), plot.bottom() + 3.0), Align2::RIGHT_TOP, labels[2], small.clone(), MUTED);

    let to_screen = |x: f32, y: f32| {
        Pos2::new(
            plot.left() + plot.width() * x.clamp(0.0, 1.0),
            plot.bottom() - plot.height() * y.clamp(0.0, 1.0),
        )
    };
    let line_col = if on { Color32::from_rgb(0x2E, 0x7C, 0xD6) } else { Color32::from_rgb(0xB6, 0xBC, 0xC4) };
    let pts: Vec<Pos2> = (0..=48)
        .map(|i| {
            let t = i as f32 / 48.0;
            to_screen(t, curve.eval(t))
        })
        .collect();
    p.add(egui::Shape::line(pts, Stroke::new(if on { 2.0 } else { 1.3 }, line_col)));

    // ---- interaction: only for an enabled source ----
    if on {
        let pointer = ui.input(|i| i.pointer.interact_pos());
        let any_pressed = ui.input(|i| i.pointer.any_pressed());
        let primary_down = ui.input(|i| i.pointer.primary_down());
        if any_pressed && pointer.map_or(false, |pos| plot.expand(6.0).contains(pos)) {
            if let Some(pos) = pointer {
                // grab the nearest point (within 10 px), otherwise add a new one here
                let mut hit: Option<usize> = None;
                let mut best = 10.0f32;
                for i in 0..curve.len() {
                    if let Some(pt) = curve.point(i) {
                        let d = to_screen(pt.x, pt.y).distance(pos);
                        if d <= best {
                            best = d;
                            hit = Some(i);
                        }
                    }
                }
                let idx = match hit {
                    Some(i) => Some(i),
                    None => {
                        let x = ((pos.x - plot.left()) / plot.width()).clamp(0.0, 1.0);
                        let y = ((plot.bottom() - pos.y) / plot.height()).clamp(0.0, 1.0);
                        if curve.len() >= MAX_POINTS {
                            None
                        } else {
                            curve.add_point(x, y)
                        }
                    }
                };
                if let Some(i) = idx {
                    *drag = Some((src, i));
                }
            }
        }
        if let Some((ds, di)) = *drag {
            if ds == src {
                if primary_down {
                    if let Some(pos) = pointer {
                        if !rect.expand(16.0).contains(pos) {
                            // dragged outside the graph → delete the point (CSP behaviour)
                            if curve.remove_point(di) {
                                ui.ctx().request_repaint();
                            }
                            *drag = None;
                        } else {
                            let x = ((pos.x - plot.left()) / plot.width()).clamp(0.0, 1.0);
                            let y = ((plot.bottom() - pos.y) / plot.height()).clamp(0.0, 1.0);
                            curve.set_point(di, x, y);
                            ui.ctx().request_repaint();
                        }
                    }
                } else {
                    *drag = None;
                }
            }
        }
    } else if drag.map_or(false, |(ds, _)| ds == src) {
        *drag = None;
    }

    // control points on top
    let n = curve.len();
    for i in 0..n {
        if let Some(pt) = curve.point(i) {
            let sp = to_screen(pt.x, pt.y);
            let dragging = drag.map_or(false, |(ds, di)| ds == src && di == i);
            let r = if dragging { 4.5 } else { 3.5 };
            let boxr = Rect::from_center_size(sp, Vec2::splat(r * 2.0));
            p.rect_filled(boxr, 1.0, if dragging { line_col } else { Color32::WHITE });
            p.rect_stroke(boxr, 1.0, Stroke::new(1.2, line_col), StrokeKind::Inside);
        }
    }
}

impl SketchApp {
    pub fn ui_windows(&mut self, ctx: &egui::Context) {
        self.win_recover(ctx);
        self.win_brush_palette(ctx);
        self.win_layer_editor(ctx);
        self.win_brush_picker(ctx);
        self.win_brush_library(ctx);
        self.win_dyn_editor(ctx);
        self.win_gradient_editor(ctx);
        self.win_new_doc(ctx);
        self.win_color_editor(ctx);
        self.win_custom_colors(ctx);
        self.win_prefs(ctx);
        self.win_about(ctx);
        self.win_guide(ctx);
        self.win_dialog(ctx);
        self.win_text(ctx);
        self.win_rename(ctx);
        self.win_size_dialog(ctx);
        self.win_adjust_dialog(ctx);
        self.win_stylus(ctx);
    }

    // ---------------- Recover unsaved work ----------------

    fn win_recover(&mut self, ctx: &egui::Context) {
        let Some(path) = self.recover_prompt.clone() else { return };
        let mut restore = false;
        let mut discard = false;
        egui::Window::new("恢复未保存的作品")
            .anchor(Align2::CENTER_CENTER, [0.0, 0.0])
            .resizable(false)
            .collapsible(false)
            .title_bar(false)
            .show(ctx, |ui| {
                ui.set_width(380.0);
                ui.add_space(4.0);
                ui.label(egui::RichText::new("发现未保存的作品").size(16.0).strong().color(TEXT));
                ui.add_space(4.0);
                ui.label(
                    egui::RichText::new("Sketchcraft 上次关闭或崩溃前项目尚未保存。要恢复自动保存的画作吗？")
                        .size(12.0)
                        .color(TEXT),
                );
                ui.add_space(2.0);
                ui.label(egui::RichText::new(path.display().to_string()).size(10.0).color(MUTED));
                ui.add_space(8.0);
                ui.horizontal(|ui| {
                    if ui
                        .add(egui::Button::new(egui::RichText::new("恢复").color(Color32::WHITE)).fill(ACCENT))
                        .clicked()
                    {
                        restore = true;
                    }
                    if ui.button("丢弃").clicked() {
                        discard = true;
                    }
                });
            });
        if restore {
            self.restore_autosave(ctx, &path);
        } else if discard {
            crate::store::clear_autosave();
            self.recover_prompt = None;
            self.toast(ctx, "已丢弃自动保存");
        }
    }

    // ---------------- Floating Brush Palette (left) ----------------

    fn win_brush_palette(&mut self, ctx: &egui::Context) {
        if !self.show_brush_palette || self.ui_hidden {
            self.palette_rect = Rect::NOTHING;
            self.palette_grip = Rect::NOTHING;
            return;
        }
        // Default: docked flush against the left edge just under the floating toolbar.
        let dragging = self.update_ui_drag(ctx, crate::app::PanelKind::Palette);
        let default_pos = Pos2::new(0.0, self.last_canvas.top() + 136.0);
        let pos = self.palette_pos.unwrap_or(default_pos);
        if !dragging && !self.palette_grip.is_negative() {
            let start = ctx.input(|i| {
                if i.pointer.primary_pressed() {
                    i.pointer.interact_pos().filter(|p| self.palette_grip.contains(*p))
                } else {
                    None
                }
            });
            if let Some(p) = start {
                self.drag_ui = Some(crate::app::UiDrag {
                    panel: crate::app::PanelKind::Palette,
                    start_pointer: p,
                    start_pos: pos,
                });
            }
        }
        let resp = egui::Window::new("sc_brush_palette")
            .title_bar(false)
            .resizable(false)
            .movable(false)
            .collapsible(false)
            .current_pos(pos)
            .frame(
                egui::Frame::new()
                    .fill(Color32::from_rgb(0xF6, 0xF6, 0xF7))
                    .corner_radius(0)
                    .stroke(Stroke::new(1.0, Color32::from_rgb(0xC4, 0xC7, 0xCC)))
                    .inner_margin(egui::Margin::symmetric(4, 3)),
            )
            .show(ctx, |ui| self.ui_brush_palette(ui, ctx));
        if let Some(r) = resp {
            self.palette_rect = r.response.rect;
        } else {
            self.palette_rect = Rect::NOTHING;
        }
    }

    // ---------------- Floating Layer Editor (right) ----------------

    fn win_layer_editor(&mut self, ctx: &egui::Context) {
        if !self.show_layers {
            self.layers_rect = Rect::NOTHING;
            return;
        }
        // Custom header drag (primary button only) — the egui window itself is not movable or
        // resizable, so a right-button press/drag on a layer row can never drag the panel away.
        let _dragging = self.update_ui_drag(ctx, crate::app::PanelKind::Layers);
        let default = self.layer_editor_pos.unwrap_or_else(|| {
            let c = self.last_canvas;
            Pos2::new((c.right() - 262.0).max(c.left() + 8.0), c.top() + 124.0)
        });
        let pos = self.layer_editor_pos.unwrap_or(default);
        let resp = egui::Window::new("图层面板")
            .title_bar(false)
            .movable(false)
            .resizable(false)
            .collapsible(false)
            .current_pos(pos)
            .frame(
                egui::Frame::new()
                    .fill(Color32::from_rgb(0xF6, 0xF7, 0xF9))
                    .corner_radius(6)
                    .stroke(Stroke::new(1.0, Color32::from_rgb(0xC4, 0xC7, 0xCC)))
                    .inner_margin(egui::Margin::symmetric(6, 5)),
            )
            .show(ctx, |ui| {
                ui.set_width(246.0);
                self.ui_layers_panel(ui, ctx);
            });
        if let Some(r) = resp {
            let rect = r.response.rect;
            self.layers_rect = rect;
            if self.drag_ui.map_or(true, |d| d.panel != crate::app::PanelKind::Layers) {
                // keep the remembered position in sync when the panel is laid out for the first
                // time or after the window was resized
                if self.layer_editor_pos.map_or(true, |q| (q - rect.min).length() > 0.5) {
                    self.layer_editor_pos = Some(rect.min);
                    self.mark_settings_dirty();
                }
            }
        } else {
            self.layers_rect = Rect::NOTHING;
        }
    }

    // ---------------- Brush Library ----------------

    /// Select a brush preset and switch the tool to match its blend mode.
    pub fn pick_brush_preset(&mut self, i: usize) {
        if i >= self.presets.len() {
            return;
        }
        self.brush_idx = i;
        self.tool = match self.presets[i].params.blend {
            crate::brush::DabBlend::Erase => Tool::Eraser,
            crate::brush::DabBlend::Smudge => Tool::Smudge,
            // Blur / Sharpen brushes are applied with the Brush tool (the dab mode filters pixels).
            crate::brush::DabBlend::Paint | crate::brush::DabBlend::Blur | crate::brush::DabBlend::Sharpen => Tool::Brush,
        };
        self.crop_rect = None;
        let g = self.presets[i].group.clone();
        let groups = crate::brush::preset_groups_with(&self.presets);
        if let Some(gi) = groups.iter().position(|x| x == &g) {
            self.lib_group = gi;
        }
    }

    /// Compact picker opened by clicking the Brush Puck (简洁选择版界面).
    fn win_brush_picker(&mut self, ctx: &egui::Context) {
        if !self.show_brush_picker {
            return;
        }
        let mut open = true;
        let default = self.brush_library_pos.unwrap_or_else(|| {
            let c = self.last_canvas;
            Pos2::new((c.center().x - 225.0).max(c.left() + 30.0), c.top() + 70.0)
        });
        let mut open_editor = false;
        let mut open_library = false;
        let resp = egui::Window::new("画笔选择")
            .id(egui::Id::new("sc_brush_picker"))
            .open(&mut open)
            .collapsible(false)
            .resizable(false)
            .default_size([450.0, 380.0])
            .default_pos(default)
            .show(ctx, |ui| {
                ui.set_width(450.0);
                // Top row: left = 画笔调制 (detailed next-level window), right = 画笔库
                ui.horizontal(|ui| {
                    if ui
                        .add(egui::Button::new(egui::RichText::new("画笔调制 ▸").size(13.0).strong().color(TEXT)))
                        .on_hover_text("打开下一级的完整画笔属性：压力 / 动态 / 速度 / 混色 / 笔锋曲线")
                        .clicked()
                    {
                        open_editor = true;
                    }
                    ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                        if ui
                            .add(egui::Button::new(egui::RichText::new("▸ 画笔库").size(13.0).strong().color(TEXT)))
                            .on_hover_text("打开画笔库：按分组选择 / 新建 / 导入其他软件笔刷")
                            .clicked()
                        {
                            open_library = true;
                        }
                        ui.label(egui::RichText::new(format!("正在使用：{}", self.active_brush_name())).size(10.0).color(ACCENT));
                    });
                });
                ui.separator();
                let idx = self.brush_idx.min(self.presets.len().saturating_sub(1));
                // preview + preset combo
                ui.horizontal(|ui| {
                    let (pr, _) = ui.allocate_exact_size(Vec2::new(86.0, 54.0), Sense::click());
                    let p = ui.painter().clone();
                    p.rect_filled(pr, 4, Color32::WHITE);
                    if let Some(tex) = self.preview_tex.get(&idx) {
                        p.image(tex.id(), pr.shrink(2.0), Rect::from_min_max(Pos2::new(0.0, 0.0), Pos2::new(1.0, 1.0)), Color32::WHITE);
                    }
                    p.rect_stroke(pr, 4, Stroke::new(1.0, BORDER), StrokeKind::Inside);
                    ui.vertical(|ui| {
                        ui.label(egui::RichText::new(&self.presets[idx].name).size(17.0).strong().color(TEXT));
                        let mut picked: Option<usize> = None;
                        egui::ComboBox::from_id_salt("picker_brush_combo")
                            .width(180.0)
                            .selected_text(format!("{} · {}", self.presets[idx].group, self.presets[idx].name))
                            .show_ui(ui, |ui| {
                                let groups = crate::brush::preset_groups_with(&self.presets);
                                for gi in 0..groups.len() {
                                    let g = groups[gi].as_str();
                                    ui.label(egui::RichText::new(g).size(10.0).color(MUTED));
                                    for i in 0..self.presets.len() {
                                        if self.presets[i].group != g {
                                            continue;
                                        }
                                        if ui
                                            .selectable_label(self.brush_idx == i, format!("{}  {:.0} px", self.presets[i].name, self.presets[i].params.size))
                                            .clicked()
                                        {
                                            picked = Some(i);
                                        }
                                    }
                                    ui.separator();
                                }
                            });
                        if let Some(i) = picked {
                            self.pick_brush_preset(i);
                        }
                    });
                });
                ui.add_space(4.0);
                // Quick sliders
                let mut changed = false;
                let mut params = self.presets[idx].params.clone();
                egui::Grid::new("g_picker_quick").num_columns(2).spacing([12.0, 4.0]).show(ui, |ui| {
                    slider_row(ui, "大小", "笔尖直径（画笔圆盘左右拖动也可调）", &mut params.size, 1.0..=400.0, true, &mut changed);
                    slider_row(ui, "不透明度", "整笔的最大覆盖浓度", &mut params.opacity, 0.01..=1.0, false, &mut changed);
                    slider_row(ui, "流量", "每个笔尖落点的颜料量", &mut params.flow, 0.01..=1.0, false, &mut changed);
                    slider_row(ui, "混色", "与画布底色渗合", &mut params.mix, 0.0..=0.95, false, &mut changed);
                });
                if changed {
                    self.presets[idx].params = params.clamped();
                    self.refresh_preview(ctx, idx);
                }
                ui.separator();
                ui.label(egui::RichText::new("点按缩略图快速切换").size(9.5).color(MUTED));
                let mut picked: Option<usize> = None;
                egui::ScrollArea::horizontal()
                    .id_salt("picker_quick_strip")
                    .max_height(72.0)
                    .auto_shrink([false, false])
                    .show(ui, |ui| {
                        ui.horizontal(|ui| {
                            ui.spacing_mut().item_spacing = Vec2::new(4.0, 2.0);
                            for i in 0..self.presets.len() {
                                let active = self.brush_idx == i;
                                let (rect, r) = ui.allocate_exact_size(Vec2::new(58.0, 62.0), Sense::click());
                                let p = ui.painter().clone();
                                let bg = if active {
                                    Color32::from_rgb(0xD3, 0xE6, 0xF8)
                                } else if r.hovered() {
                                    Color32::from_rgb(0xEF, 0xF2, 0xF5)
                                } else {
                                    Color32::from_rgb(0xFA, 0xFA, 0xFB)
                                };
                                p.rect_filled(rect, 5, bg);
                                p.rect_stroke(rect, 5, Stroke::new(if active { 1.5 } else { 1.0 }, if active { ACCENT } else { BORDER }), StrokeKind::Inside);
                                let pr = Rect::from_min_size(rect.min + Vec2::new(6.0, 3.0), Vec2::new(46.0, 34.0));
                                p.rect_filled(pr, 3, Color32::WHITE);
                                if let Some(tex) = self.preview_tex.get(&i) {
                                    p.image(tex.id(), pr.shrink(1.0), Rect::from_min_max(Pos2::new(0.0, 0.0), Pos2::new(1.0, 1.0)), Color32::WHITE);
                                }
                                p.rect_stroke(pr, 3, Stroke::new(1.0, BORDER), StrokeKind::Inside);
                                let nm: String = if self.presets[i].name.chars().count() > 4 {
                                    format!("{}…", self.presets[i].name.chars().take(4).collect::<String>())
                                } else {
                                    self.presets[i].name.clone()
                                };
                                p.text(Pos2::new(rect.center().x, rect.bottom() - 10.0), Align2::CENTER_CENTER, nm, FontId::proportional(9.0), TEXT);
                                if r.on_hover_text(format!("{} · {:.0} px", self.presets[i].name, self.presets[i].params.size)).clicked() {
                                    picked = Some(i);
                                }
                            }
                        });
                    });
                if let Some(i) = picked {
                    self.pick_brush_preset(i);
                }
            });
        if let Some(r) = resp {
            let p = r.response.rect.min;
            if self.brush_library_pos.map_or(true, |q| (q - p).length() > 0.5) {
                self.brush_library_pos = Some(p);
                self.mark_settings_dirty();
            }
        }
        if open_editor || open_library {
            self.show_brush_library = true;
            self.show_brush_picker = false;
            self.brush_tab = if open_library { 1 } else { 0 };
            if self.brush_picker_visible_pos().is_none() {
                self.brush_library_force_pos = true;
            }
        }
        if !open {
            self.show_brush_picker = false;
        }
    }

    fn brush_picker_visible_pos(&self) -> Option<Pos2> {
        if self.show_brush_library {
            self.brush_library_pos
        } else {
            None
        }
    }

    /// Full brush window: top-left tab 画笔调制 (基本 / 高级, CSP-style modulation), top-right tab 画笔库.
    fn win_brush_library(&mut self, ctx: &egui::Context) {
        if !self.show_brush_library {
            return;
        }
        let mut open = true;
        let default = self.brush_library_pos.unwrap_or_else(|| {
            let c = self.last_canvas;
            Pos2::new((c.center().x - 400.0).max(c.left() + 30.0), c.top() + 60.0)
        });
        let mut win = egui::Window::new("画笔")
            .id(egui::Id::new("sc_brush_window"))
            .open(&mut open)
            .collapsible(false)
            .resizable(true);
        if self.brush_library_force_pos {
            win = win.current_pos(default);
            self.brush_library_force_pos = false;
        }
        let mut lib_action: Option<(usize, u8)> = None;
        let mut picked: Option<usize> = None;
        let resp = win
            .default_size([840.0, 660.0])
            .min_width(640.0)
            .min_height(480.0)
            .show(ctx, |ui| {
                ui.set_max_width(940.0);
                // ---- top bar: left 画笔调制 · right 画笔库 ----
                ui.horizontal(|ui| {
                    ui.selectable_value(&mut self.brush_tab, 0, egui::RichText::new("画笔调制").size(14.0).strong());
                    ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                        ui.selectable_value(&mut self.brush_tab, 1, egui::RichText::new("画笔库").size(14.0).strong());
                        ui.add_space(8.0);
                        if ui
                            .button(if self.brush_panel_mode == 0 { "简洁选择" } else { "点击圆盘打开：完整设置" })
                            .on_hover_text("切换点击 Brush Puck 时打开的界面：简洁选择 / 完整设置")
                            .clicked()
                        {
                            self.brush_panel_mode = 1 - self.brush_panel_mode.min(1);
                            self.mark_settings_dirty();
                        }
                    });
                });
                ui.separator();
                let idx = self.brush_idx.min(self.presets.len().saturating_sub(1));
                if self.brush_tab == 0 {
                    // ================= 画笔调制 =================
                    let name = self.presets[idx].name.clone();
                    let group_name = self.presets[idx].group.to_string();
                    ui.horizontal(|ui| {
                        let (pr, _) = ui.allocate_exact_size(Vec2::new(64.0, 46.0), Sense::hover());
                        let p = ui.painter().clone();
                        p.rect_filled(pr, 4, Color32::WHITE);
                        if let Some(tex) = self.preview_tex.get(&idx) {
                            p.image(tex.id(), pr.shrink(2.0), Rect::from_min_max(Pos2::new(0.0, 0.0), Pos2::new(1.0, 1.0)), Color32::WHITE);
                        }
                        p.rect_stroke(pr, 4, Stroke::new(1.0, BORDER), StrokeKind::Inside);
                        ui.vertical(|ui| {
                            ui.label(egui::RichText::new(&name).size(17.0).strong().color(TEXT));
                            egui::ComboBox::from_id_salt("mod_preset_combo")
                                .width(170.0)
                                .selected_text(format!("{} · {}", group_name, name))
                                .show_ui(ui, |ui| {
                                    let groups = crate::brush::preset_groups_with(&self.presets);
                                    for gi in 0..groups.len() {
                                        let g = groups[gi].as_str();
                                        ui.label(egui::RichText::new(g).size(10.0).color(MUTED));
                                        for i in 0..self.presets.len() {
                                            if self.presets[i].group == g
                                                && ui.selectable_label(self.brush_idx == i, &self.presets[i].name).clicked()
                                            {
                                                picked = Some(i);
                                            }
                                        }
                                        ui.separator();
                                    }
                                });
                        });
                        ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                            if ui.button("使用画笔").clicked() {
                                self.pick_brush_preset(idx);
                            }
                            if ui.button("恢复默认").clicked() {
                                let defaults = crate::brush::default_presets();
                                if let Some(d) = defaults.into_iter().find(|d| d.name == name) {
                                    self.presets[idx].params = d.params;
                                    self.refresh_preview(ctx, idx);
                                }
                            }
                        });
                    });
                    ui.add_space(2.0);
                    // 基本 / 高级 sub tabs
                    ui.horizontal(|ui| {
                        ui.selectable_value(&mut self.brush_adv, false, egui::RichText::new("基本").size(12.0));
                        ui.selectable_value(&mut self.brush_adv, true, egui::RichText::new("高级").size(12.0));
                    });
                    // live preview strip
                    let preview_w = ui.available_width().max(300.0);
                    let (rect, _) = ui.allocate_exact_size(Vec2::new(preview_w, 92.0), Sense::hover());
                    let p = ui.painter().clone();
                    p.rect_filled(rect, 5, Color32::WHITE);
                    if let Some(tex) = self.preview_tex.get(&idx) {
                        p.image(tex.id(), rect.shrink2(Vec2::new(10.0, 6.0)), Rect::from_min_max(Pos2::new(0.0, 0.0), Pos2::new(1.0, 1.0)), Color32::WHITE);
                    }
                    p.rect_stroke(rect, 5, Stroke::new(1.0, BORDER), StrokeKind::Inside);
                    ui.add_space(2.0);

                    let mut changed = false;
                    let mut open_dyn: Option<usize> = None;
                    let mut params = self.presets[idx].params.clone();
                    let global_smin = self.pressure_min_size;
                    let global_amin = self.pressure_min_opacity;
                    let light_frac = if params.pressure_size_min > 0.001 { params.pressure_size_min } else { global_smin };
                    let alpha_frac = if params.pressure_alpha_min > 0.001 { params.pressure_alpha_min } else { global_amin };
                    egui::ScrollArea::vertical()
                        .id_salt("brush_mod_scroll")
                        .max_height(380.0)
                        .auto_shrink([false, false])
                        .show(ui, |ui| {
                            if !self.brush_adv {
                                // ---- 基本：压力 / 笔触 / 笔锋 / 动态 ----
                                section_title(ui, "压力", "笔压 → 大小 / 不透明度（轻压 = 最轻触时的值）");
                                egui::Grid::new("g_press").num_columns(2).spacing([14.0, 4.0]).show(ui, |ui| {
                                    if slider_row_ctrl(ui, "大小（重压）", "重压时的笔尖直径（像素）", &mut params.size, 1.0..=400.0, true, &mut changed, &params.dyns.size, "笔刷尺寸") {
                                        open_dyn = Some(crate::dynamics::CH_SIZE);
                                    }
                                    if params.dyns.size.any_on() {
                                        ui.label(egui::RichText::new("大小（轻压）").size(11.0).color(MUTED)).on_hover_text("已由「笔刷尺寸」控制源设置接管");
                                        ui.label(egui::RichText::new("由控制源设置接管").size(10.0).color(MUTED));
                                        ui.end_row();
                                    } else {
                                        let mut light_px = (params.size * light_frac).max(0.1);
                                        ui.label(egui::RichText::new("大小（轻压）").size(11.0).color(TEXT)).on_hover_text("轻压时的笔尖直径；拖动会改变此画笔的压感范围");
                                        let r = ui.add(egui::Slider::new(&mut light_px, 0.1..=params.size.max(0.2)).show_value(true).clamp_to_range(true)).on_hover_text("轻压时的笔尖直径（像素）");
                                        if r.changed() {
                                            params.pressure_size_min = (light_px / params.size.max(0.1)).clamp(0.02, 1.0);
                                            changed = true;
                                        }
                                        ui.end_row();
                                    }
                                    if slider_row_ctrl(ui, "不透明度（重压）", "重压时的最大覆盖浓度", &mut params.opacity, 0.01..=1.0, false, &mut changed, &params.dyns.opacity, "不透明度") {
                                        open_dyn = Some(crate::dynamics::CH_OPACITY);
                                    }
                                    if params.dyns.opacity.any_on() {
                                        ui.label(egui::RichText::new("不透明度（轻压）").size(11.0).color(MUTED)).on_hover_text("已由「不透明度」控制源设置接管");
                                        ui.label(egui::RichText::new("由控制源设置接管").size(10.0).color(MUTED));
                                        ui.end_row();
                                    } else {
                                        let mut light_a = (params.opacity * alpha_frac).clamp(0.01, 1.0);
                                        ui.label(egui::RichText::new("不透明度（轻压）").size(11.0).color(TEXT)).on_hover_text("轻压时的覆盖浓度");
                                        let r = ui.add(egui::Slider::new(&mut light_a, 0.01..=1.0).show_value(true).clamp_to_range(true)).on_hover_text("轻压时的不透明度");
                                        if r.changed() {
                                            params.pressure_alpha_min = (light_a / params.opacity.max(0.01)).clamp(0.02, 1.0);
                                            changed = true;
                                        }
                                        ui.end_row();
                                    }
                                });
                                ui.horizontal(|ui| {
                                    if ui.checkbox(&mut params.screen_size, "以画面尺寸指定").on_hover_text("CSP：尺寸随画布缩放变化，在屏幕上看起来始终一样粗").changed() {
                                        changed = true;
                                    }
                                    if ui.checkbox(&mut params.min_one_px, "最低 1 像素").on_hover_text("CSP：笔压很轻时也至少保留 1 像素，防止线条断开").changed() {
                                        changed = true;
                                    }
                                });
                                section_title(ui, "笔触", "间距 · 流量 · 软硬 · 混色");
                                egui::Grid::new("g_stroke").num_columns(2).spacing([14.0, 4.0]).show(ui, |ui| {
                                    slider_row(ui, "间距", "落点间距占笔尖直径的比例（越小越连续）", &mut params.spacing, 0.02..=2.0, true, &mut changed);
                                    if slider_row_ctrl(ui, "笔刷浓度", "CSP 笔刷浓度：每个笔尖落点的颜料量（原「流量」），低浓度可叠涂", &mut params.flow, 0.01..=1.0, false, &mut changed, &params.dyns.density, "笔刷浓度") {
                                        open_dyn = Some(crate::dynamics::CH_DENSITY);
                                    }
                                    slider_row(ui, "硬度", "笔尖边缘羽化（1 = 实边）", &mut params.hardness, 0.0..=1.0, false, &mut changed);
                                    slider_row(ui, "消除锯齿", "CSP 消除锯齿：固定像素宽度的边缘羽化，与笔刷大小无关", &mut params.antialias, 0.0..=1.0, false, &mut changed);
                                    if slider_row_ctrl(ui, "混色（颜料量）", "CSP 混色 / 颜料量：与画布底色的 RGB 混合比例", &mut params.mix, 0.0..=0.95, false, &mut changed, &params.dyns.mix, "混色") {
                                        open_dyn = Some(crate::dynamics::CH_MIX);
                                    }
                                    slider_row(ui, "颜料浓度", "CSP 颜料浓度：在空白处保持半透明、在已有颜色上正常覆盖", &mut params.mix_density, 0.0..=1.0, false, &mut changed);
                                    if params.blend == crate::brush::DabBlend::Smudge {
                                        slider_row(ui, "涂抹强度", "拖动颜料的力度", &mut params.smear, 0.05..=1.0, false, &mut changed);
                                    }
                                    if matches!(params.blend, crate::brush::DabBlend::Blur | crate::brush::DabBlend::Sharpen) {
                                        slider_row(ui, "滤镜强度", "模糊 / 锐化笔刷的作用强度", &mut params.filter_strength, 0.2..=4.0, false, &mut changed);
                                    }
                                });
                                ui.horizontal(|ui| {
                                    ui.label(egui::RichText::new("笔尖形状").size(11.0).color(TEXT)).on_hover_text("CSP 笔刷前端形状");
                                    let prev = params.tip_shape;
                                    egui::ComboBox::from_id_salt("brush_tip_shape")
                                        .selected_text(match params.tip_shape {
                                            1 => "方形",
                                            2 => "毛刷（粗糙边缘）",
                                            3 => "喷枪（柔边）",
                                            _ => "圆形",
                                        })
                                        .show_ui(ui, |ui| {
                                            ui.selectable_value(&mut params.tip_shape, 0, "圆形");
                                            ui.selectable_value(&mut params.tip_shape, 1, "方形");
                                            ui.selectable_value(&mut params.tip_shape, 2, "毛刷（粗糙边缘）");
                                            ui.selectable_value(&mut params.tip_shape, 3, "喷枪（柔边）");
                                        });
                                    if prev != params.tip_shape {
                                        changed = true;
                                    }
                                });
                                section_title(ui, "笔锋与形状", "起笔收尖 · 收笔收尖 · 扁平笔尖");
                                egui::Grid::new("g_taper").num_columns(2).spacing([14.0, 4.0]).show(ui, |ui| {
                                    slider_row(ui, "起笔收尖", "落笔时由细到粗的过渡长度", &mut params.taper_in, 0.0..=1.0, false, &mut changed);
                                    slider_row(ui, "收笔收尖", "松笔前沿真实路径平滑收细成尖", &mut params.taper_out, 0.0..=1.0, false, &mut changed);
                                    slider_row(ui, "圆度", "1 = 圆形笔尖，越小越扁（马克笔 / 书法笔）", &mut params.roundness, 0.08..=1.0, false, &mut changed);
                                    if slider_row_ctrl(ui, "角度（°）", "扁平笔尖的倾斜角（-180° ~ 180°）", &mut params.angle, -180.0..=180.0, false, &mut changed, &params.dyns.angle, "笔尖角度") {
                                        open_dyn = Some(crate::dynamics::CH_ANGLE);
                                    }
                                    slider_row(ui, "角度跟随", "笔尖方向跟随笔画方向旋转（书法 / 排线）", &mut params.angle_follow, 0.0..=1.0, false, &mut changed);
                                    ui.horizontal(|ui| {
                                        ui.label(egui::RichText::new("旋转动态").size(10.0).color(MUTED));
                                        let cur = match params.rotation_motion {
                                            1 => "随笔画方向",
                                            2 => "随笔杆倾斜",
                                            _ => "固定角度",
                                        };
                                        egui::ComboBox::from_id_salt("g_rot_motion")
                                            .width(104.0)
                                            .selected_text(cur)
                                            .show_ui(ui, |ui| {
                                                if ui.selectable_value(&mut params.rotation_motion, 0, "固定角度").changed() {
                                                    changed = true;
                                                }
                                                if ui.selectable_value(&mut params.rotation_motion, 1, "随笔画方向").changed() {
                                                    changed = true;
                                                }
                                                if ui.selectable_value(&mut params.rotation_motion, 2, "随笔杆倾斜").changed() {
                                                    changed = true;
                                                }
                                            });
                                    });
                                    slider_row(ui, "倾斜灵敏度", "旋转动态为「随笔杆倾斜」时笔尖偏转的跟随强度（Sketchbook tiltFactor）", &mut params.tilt_factor, 0.25..=4.0, false, &mut changed);
                                });
                                section_title(ui, "动态", "随机变化，避免机械感");
                                egui::Grid::new("g_dyn2").num_columns(2).spacing([14.0, 4.0]).show(ui, |ui| {
                                    slider_row(ui, "尺寸抖动", "每个落点随机缩小", &mut params.size_jitter, 0.0..=1.0, false, &mut changed);
                                    slider_row(ui, "流量抖动", "每个落点的颜料量随机变化", &mut params.flow_jitter, 0.0..=1.0, false, &mut changed);
                                    slider_row(ui, "角度抖动", "扁平笔尖随机旋转", &mut params.angle_jitter, 0.0..=1.0, false, &mut changed);
                                    if slider_row_ctrl(ui, "散布", "落点偏离笔路径的距离（喷雾 / 点绘）", &mut params.scatter, 0.0..=1.0, false, &mut changed, &params.dyns.scatter, "散布") {
                                        open_dyn = Some(crate::dynamics::CH_SCATTER);
                                    }
                                });
                            } else {
                                // ---- 高级：压感强度 / 速度 / 颗粒 / 颜色 / 收尖曲线 / 稳定器 ----
                                let lock_size = params.dyns.size.any_on();
                                let lock_opacity = params.dyns.opacity.any_on();
                                let lock_pressure = lock_size || lock_opacity;
                                section_title(ui, "笔压与曲线", "CSP 笔压曲线：横向 = 输入笔压，纵向 = 输出强度");
                                if lock_pressure {
                                    ui.label(
                                        egui::RichText::new("笔压响应已由「控制源设置」接管 —— 点击基本页「大小（重压）/ 不透明度（重压）」右侧的曲线按钮，可编辑多点笔压曲线与最小值。")
                                            .size(10.0)
                                            .color(MUTED),
                                    );
                                } else {
                                    ui.horizontal(|ui| {
                                        if pressure_curve_widget(ui, &mut params.pressure_curve) {
                                            changed = true;
                                        }
                                        ui.vertical(|ui| {
                                            ui.label(egui::RichText::new(format!("笔压曲线指数 {:.2}", params.pressure_curve)).size(11.0).color(TEXT));
                                            ui.label(egui::RichText::new("1.00 = 线性\n< 1 起笔更软（轻压即显）\n> 1 起笔更硬（需重压）").size(9.5).color(MUTED));
                                            if ui.small_button("重置曲线").clicked() {
                                                params.pressure_curve = 1.0;
                                                changed = true;
                                            }
                                        });
                                    });
                                }
                                egui::Grid::new("g_adv_press").num_columns(2).spacing([14.0, 4.0]).show(ui, |ui| {
                                    legacy_slider_row(ui, "压力 → 大小", "笔压对直径的影响强度", &mut params.pressure_size, 0.0..=1.0, false, &mut changed, lock_size);
                                    legacy_slider_row(ui, "压力 → 不透明度", "笔压对浓度的影响强度", &mut params.pressure_opacity, 0.0..=1.0, false, &mut changed, lock_opacity);
                                    legacy_slider_row(ui, "压力大小下限", "此画笔轻压时的最小直径比例（0 = 跟随首选项）", &mut params.pressure_size_min, 0.0..=1.0, false, &mut changed, lock_size);
                                    legacy_slider_row(ui, "压力浓度下限", "此画笔轻压时的最小不透明度比例（0 = 跟随首选项）", &mut params.pressure_alpha_min, 0.0..=1.0, false, &mut changed, lock_opacity);
                                });
                                section_title(ui, "速度动态", "CSP 风格速度调制：快速运笔时收细 / 变淡");
                                egui::Grid::new("g_speed").num_columns(2).spacing([14.0, 4.0]).show(ui, |ui| {
                                    legacy_slider_row(ui, "速度 → 大小", "越快越细（最多 60%）", &mut params.speed_size, 0.0..=1.0, false, &mut changed, lock_size);
                                    legacy_slider_row(ui, "速度 → 不透明度", "越快越淡（最多 70%）", &mut params.speed_opacity, 0.0..=1.0, false, &mut changed, lock_opacity);
                                    slider_row(ui, "速度补偿", "CSP 速度值的环境补偿：缩放速度输入（<1 更易达到高速，>1 需更快运笔才判定为高速）", &mut params.speed_scale, 0.25..=4.0, false, &mut changed);
                                    slider_row(ui, "笔迹平滑", "稳定器：手抖修正，越大滞后越明显", &mut params.stabilizer, 0.0..=0.95, false, &mut changed);
                                });
                                if ui
                                    .checkbox(&mut params.density_by_spacing, "依间距调整笔刷浓度")
                                    .on_hover_text("CSP：落点重叠时不会超出设定的笔刷浓度（关闭时越密越浓）")
                                    .changed()
                                {
                                    changed = true;
                                }
                                section_title(ui, "笔画与散布", "CSP 连续喷绘 · 散布方向");
                                ui.horizontal(|ui| {
                                    if ui
                                        .checkbox(&mut params.continuous, "连续喷绘")
                                        .on_hover_text("CSP：按住笔尖停在原处时持续落点（喷枪式叠加）")
                                        .changed()
                                    {
                                        changed = true;
                                    }
                                    ui.label(egui::RichText::new("散布方向").size(11.0).color(TEXT)).on_hover_text("CSP 散布效果：粒子散开的方向");
                                    let prev = params.scatter_dir;
                                    egui::ComboBox::from_id_salt("scatter_dir")
                                        .selected_text(match params.scatter_dir {
                                            1 => "水平",
                                            2 => "垂直",
                                            3 => "沿笔画方向",
                                            _ => "随机（圆形）",
                                        })
                                        .show_ui(ui, |ui| {
                                            ui.selectable_value(&mut params.scatter_dir, 0, "随机（圆形）");
                                            ui.selectable_value(&mut params.scatter_dir, 1, "水平");
                                            ui.selectable_value(&mut params.scatter_dir, 2, "垂直");
                                            ui.selectable_value(&mut params.scatter_dir, 3, "沿笔画方向");
                                        });
                                    if prev != params.scatter_dir {
                                        changed = true;
                                    }
                                });
                                section_title(ui, "笔尖质感", "颗粒 · 笔锋曲线");
                                ui.horizontal(|ui| {
                                    ui.label(egui::RichText::new("笔锋曲线").size(11.0).color(TEXT)).on_hover_text("起笔/收笔收尖的过渡形状");
                                    let prev = params.taper_shape;
                                    egui::ComboBox::from_id_salt("taper_shape")
                                        .selected_text(match params.taper_shape {
                                            1 => "线性",
                                            2 => "慢入（二次）",
                                            _ => "平滑（S 曲线）",
                                        })
                                        .show_ui(ui, |ui| {
                                            ui.selectable_value(&mut params.taper_shape, 0, "平滑（S 曲线）");
                                            ui.selectable_value(&mut params.taper_shape, 1, "线性");
                                            ui.selectable_value(&mut params.taper_shape, 2, "慢入（二次）");
                                        });
                                    if prev != params.taper_shape {
                                        changed = true;
                                    }
                                });
                                egui::Grid::new("g_tex").num_columns(2).spacing([14.0, 4.0]).show(ui, |ui| {
                                    slider_row(ui, "颗粒", "模拟纸张纹理的颗粒强度", &mut params.grain, 0.0..=1.0, false, &mut changed);
                                    slider_row(ui, "颗粒缩放", "颗粒纹理的粗细（越大越粗）", &mut params.grain_scale, 0.4..=8.0, false, &mut changed);
                                });
                                section_title(ui, "颜色与混合", "CSP 风格颜色延伸 + 笔刷混合模式");
                                egui::Grid::new("g_color").num_columns(2).spacing([14.0, 4.0]).show(ui, |ui| {
                                    slider_row(ui, "颜色延伸", "笔锋逐渐吸取画布底色（湿边混色）", &mut params.color_stretch, 0.0..=1.0, false, &mut changed);
                                    slider_row(ui, "混色", "与下方颜色的混合比例", &mut params.mix, 0.0..=0.95, false, &mut changed);
                                });
                                ui.horizontal(|ui| {
                                    ui.label(egui::RichText::new("混合模式").size(11.0).color(TEXT));
                                    let prev = params.blend_mode;
                                    egui::ComboBox::from_id_salt("brush_blend_mode")
                                        .selected_text(match params.blend_mode {
                                            1 => "正片叠底",
                                            2 => "滤色",
                                            3 => "叠加",
                                            4 => "加算（线性减淡）",
                                            _ => "正常",
                                        })
                                        .show_ui(ui, |ui| {
                                            ui.selectable_value(&mut params.blend_mode, 0, "正常");
                                            ui.selectable_value(&mut params.blend_mode, 1, "正片叠底");
                                            ui.selectable_value(&mut params.blend_mode, 2, "滤色");
                                            ui.selectable_value(&mut params.blend_mode, 3, "叠加");
                                            ui.selectable_value(&mut params.blend_mode, 4, "加算（线性减淡）");
                                        });
                                    if prev != params.blend_mode {
                                        changed = true;
                                    }
                                    ui.label(egui::RichText::new("落点会与该处已有颜色按此模式合成").size(9.5).color(MUTED));
                                });
                                section_title(ui, "颜色变化", "CSP 颜色变化：每个落点随机改变色相 / 饱和度 / 亮度");
                                egui::Grid::new("g_color_jit").num_columns(2).spacing([14.0, 4.0]).show(ui, |ui| {
                                    slider_row(ui, "色相变化", "色相随机偏移（绕色环），适合彩色铅笔 / 水彩颗粒", &mut params.hue_jitter, 0.0..=1.0, false, &mut changed);
                                    slider_row(ui, "饱和度变化", "饱和度随机增减", &mut params.sat_jitter, 0.0..=1.0, false, &mut changed);
                                    slider_row(ui, "亮度变化", "亮度随机增减", &mut params.bright_jitter, 0.0..=1.0, false, &mut changed);
                                });
                                section_title(ui, "水彩边界", "CSP 水彩边界：沿笔画边缘形成更明显的深色边界");
                                egui::Grid::new("g_wcedge").num_columns(2).spacing([14.0, 4.0]).show(ui, |ui| {
                                    slider_row(ui, "水彩边界强度", "0 = 关闭；越大边缘越深、越明显", &mut params.watercolor_edge, 0.0..=1.0, false, &mut changed);
                                });
                            }
                            ui.add_space(4.0);
                            ui.label(
                                egui::RichText::new("提示：压感总开关在「首选项 > 数位板与压感」；此处「压力」组可为每个画笔单独设定轻压/重压。")
                                    .size(9.5)
                                    .color(MUTED),
                            );
                        });
                    if changed {
                        self.presets[idx].params = params.clamped();
                        self.refresh_preview(ctx, idx);
                    }
                    if let Some(ch) = open_dyn {
                        if changed {
                            self.presets[idx].params = params.clamped();
                        }
                        self.open_dyn_editor(ch);
                    }
                } else {
                    // ================= 画笔库 =================
                    let mut quick_pick: Option<usize> = None;
                    let groups = crate::brush::preset_groups_with(&self.presets);
                    let group = groups[self.lib_group.min(groups.len() - 1)].clone();
                    // header: preview + name + actions
                    ui.horizontal(|ui| {
                        let (pr, _) = ui.allocate_exact_size(Vec2::new(96.0, 62.0), Sense::hover());
                        let p = ui.painter().clone();
                        p.rect_filled(pr, 4, Color32::WHITE);
                        if let Some(tex) = self.preview_tex.get(&idx) {
                            p.image(tex.id(), pr.shrink(2.0), Rect::from_min_max(Pos2::new(0.0, 0.0), Pos2::new(1.0, 1.0)), Color32::WHITE);
                        }
                        p.rect_stroke(pr, 4, Stroke::new(1.0, BORDER), StrokeKind::Inside);
                        ui.vertical(|ui| {
                            ui.label(egui::RichText::new(&self.presets[idx].name).size(16.0).strong().color(TEXT));
                            ui.label(egui::RichText::new(format!("{} · {:.0} px", self.presets[idx].group, self.presets[idx].params.size)).size(10.5).color(MUTED));
                        });
                        ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                            if ui
                                .button("导入笔刷…")
                                .on_hover_text("导入其他软件笔刷：PS .abr · CSP .sut · Sketchbook .skbrushes · GIMP .gbr · SAI2 笔尖 .bmp/.png")
                                .clicked()
                            {
                                self.dialog = Some(self.make_dialog_now(DialogKind::OpenBrushes));
                            }
                            if ui.button("＋ 新建画笔").on_hover_text("复制当前画笔并加入「导入」分组").clicked() {
                                self.create_new_brush(ctx);
                            }
                        });
                    });
                    ui.add_space(3.0);
                    ui.horizontal(|ui| {
                        for (gi, g) in groups.iter().enumerate() {
                            if ui.selectable_label(self.lib_group == gi, g.as_str()).clicked() {
                                self.lib_group = gi;
                            }
                        }
                        ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                            ui.label(egui::RichText::new(format!("{} 个预设", self.presets.len())).size(9.5).color(MUTED));
                        });
                    });
                    ui.separator();
                    egui::ScrollArea::vertical()
                        .id_salt("brush_lib_grid")
                        .max_height(400.0)
                        .auto_shrink([false, false])
                        .show(ui, |ui| {
                            ui.label(egui::RichText::new(format!("{} · {} 个预设（单击选用，右键更多操作）", group, self.presets.iter().filter(|p| p.group == group).count())).size(10.5).color(MUTED));
                            ui.add_space(2.0);
                            ui.horizontal_wrapped(|ui| {
                                ui.spacing_mut().item_spacing = Vec2::new(8.0, 8.0);
                                for i in 0..self.presets.len() {
                                    if self.presets[i].group != group {
                                        continue;
                                    }
                                    let selected = self.brush_idx == i;
                                    let (rect, resp) = ui.allocate_exact_size(Vec2::new(76.0, 88.0), Sense::click());
                                    let p = ui.painter().clone();
                                    let bg = if selected {
                                        Color32::from_rgb(0xD3, 0xE6, 0xF8)
                                    } else if resp.hovered() {
                                        Color32::from_rgb(0xEF, 0xF2, 0xF5)
                                    } else {
                                        Color32::from_rgb(0xFA, 0xFA, 0xFB)
                                    };
                                    p.rect_filled(rect, 5, bg);
                                    p.rect_stroke(rect, 5, Stroke::new(if selected { 1.6 } else { 1.0 }, if selected { ACCENT } else { BORDER }), StrokeKind::Inside);
                                    let pr = Rect::from_min_size(rect.min + Vec2::new(6.0, 6.0), Vec2::new(64.0, 52.0));
                                    p.rect_filled(pr, 3, Color32::WHITE);
                                    if let Some(tex) = self.preview_tex.get(&i) {
                                        p.image(tex.id(), pr.shrink(1.0), Rect::from_min_max(Pos2::new(0.0, 0.0), Pos2::new(1.0, 1.0)), Color32::WHITE);
                                    }
                                    p.rect_stroke(pr, 3, Stroke::new(1.0, BORDER), StrokeKind::Inside);
                                    let nm: String = if self.presets[i].name.chars().count() > 5 {
                                        format!("{}…", self.presets[i].name.chars().take(5).collect::<String>())
                                    } else {
                                        self.presets[i].name.clone()
                                    };
                                    p.text(Pos2::new(rect.center().x, rect.bottom() - 12.0), Align2::CENTER_CENTER, nm, FontId::proportional(9.5), TEXT);
                                    let resp = resp.on_hover_text(format!("{} · {:.0} px", self.presets[i].name, self.presets[i].params.size));
                                    if resp.clicked() {
                                        quick_pick = Some(i);
                                    }
                                    resp.context_menu(|ui| {
                                        ui.label(egui::RichText::new(&self.presets[i].name).size(11.0).strong().color(TEXT));
                                        ui.separator();
                                        if ui.button("选择画笔").clicked() {
                                            lib_action = Some((i, 0));
                                            ui.close();
                                        }
                                        if ui.button("编辑属性（调制）").clicked() {
                                            lib_action = Some((i, 1));
                                            ui.close();
                                        }
                                        ui.separator();
                                        if ui.button("创建副本").clicked() {
                                            lib_action = Some((i, 2));
                                            ui.close();
                                        }
                                        if ui.button("重命名…").clicked() {
                                            lib_action = Some((i, 3));
                                            ui.close();
                                        }
                                        if ui.add_enabled(self.presets.len() > 1, egui::Button::new("删除")).clicked() {
                                            lib_action = Some((i, 4));
                                            ui.close();
                                        }
                                        ui.separator();
                                        if ui.add_enabled(self.presets[i].builtin, egui::Button::new("恢复默认")).clicked() {
                                            lib_action = Some((i, 5));
                                            ui.close();
                                        }
                                    });
                                }
                            });
                        });
                    if let Some(i) = quick_pick {
                        self.pick_brush_preset(i);
                    }
                }
            });
        if let Some(i) = picked {
            self.pick_brush_preset(i);
        }
        if let Some((i, k)) = lib_action {
            self.apply_brush_palette_action(ctx, i, k);
            if k == 1 {
                self.brush_tab = 0;
            }
        }
        if let Some(r) = resp {
            let p = r.response.rect.min;
            if self.brush_library_pos.map_or(true, |q| (q - p).length() > 0.5) {
                self.brush_library_pos = Some(p);
                self.mark_settings_dirty();
            }
        }
        if !open {
            self.show_brush_library = false;
        }
    }

    // ---------------- Gradient editor (multi-stop custom colours) ----------------

    fn win_gradient_editor(&mut self, ctx: &egui::Context) {
        if !self.show_gradient_editor {
            return;
        }
        let mut open = true;
        let mut changed = false;
        let mut preset_pick: Option<String> = None;
        let mut add_stop = false;
        let mut want_axis = false;
        let default = self.gradient_editor_pos.unwrap_or_else(|| {
            let c = self.last_canvas;
            Pos2::new((c.right() - 360.0).max(c.left() + 40.0), c.top() + 70.0)
        });
        let mut win = egui::Window::new("渐变设置").open(&mut open).collapsible(false).resizable(false);
        if self.gradient_editor_pos.is_none() {
            win = win.current_pos(default);
        }
        let resp = win.default_size([350.0, 430.0]).show(ctx, |ui| {
            ui.set_width(350.0);
            // type toggle
            ui.horizontal(|ui| {
                ui.label(egui::RichText::new("类型").size(11.0).color(TEXT));
                let prev = self.gradient_kind;
                ui.selectable_value(&mut self.gradient_kind, GradientKind::Linear, "线性");
                ui.selectable_value(&mut self.gradient_kind, GradientKind::Radial, "径向");
                if prev != self.gradient_kind {
                    changed = true;
                }
                ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                    if ui.button("关闭").clicked() {
                        self.show_gradient_editor = false;
                    }
                });
            });
            if self.gradient.is_none() {
                ui.label(egui::RichText::new("还没有渐变轴：在画布上用渐变工具拖动，或点下方按钮创建默认轴。").size(10.0).color(MUTED));
                if ui.button("在画布上创建默认渐变轴").clicked() {
                    want_axis = true;
                }
                ui.separator();
            }
            // presets
            ui.label(egui::RichText::new("预设（点击套用多色标，可继续修改）").size(10.5).color(MUTED));
            ui.horizontal_wrapped(|ui| {
                for (name, _) in crate::app::gradient_presets() {
                    let on = self.gradient_preset == name;
                    if ui.selectable_label(on, name).clicked() {
                        preset_pick = Some(name.to_string());
                    }
                }
            });
            ui.separator();
            // gradient preview strip
            ui.label(egui::RichText::new("过渡预览（各色标位置 / 颜色在下表编辑）").size(10.5).color(MUTED));
            let stops_norm = crate::tools::normalize_stops(&self.gradient_stops);
            let (rect, _) = ui.allocate_exact_size(Vec2::new(ui.available_width().max(280.0), 30.0), Sense::hover());
            let p = ui.painter().clone();
            p.rect_filled(rect, 3, Color32::WHITE);
            let n = 64usize;
            for i in 0..n {
                let t = i as f32 / (n - 1) as f32;
                let c = crate::tools::sample_stops(&stops_norm, t);
                let x0 = rect.left() + rect.width() * i as f32 / n as f32;
                let x1 = rect.left() + rect.width() * (i + 1) as f32 / n as f32 + 0.5;
                // composite over a checker-ish light grey so alpha shows
                let bg = if (i / 4) % 2 == 0 { Color32::from_gray(245) } else { Color32::from_gray(225) };
                p.rect_filled(Rect::from_min_max(Pos2::new(x0, rect.top()), Pos2::new(x1, rect.bottom())), 0.0, bg);
                let a = c[3] as f32 / 255.0;
                let col = Color32::from_rgba_unmultiplied(c[0], c[1], c[2], c[3]);
                let _ = a;
                p.rect_filled(Rect::from_min_max(Pos2::new(x0, rect.top()), Pos2::new(x1, rect.bottom())), 0.0, col);
            }
            p.rect_stroke(rect, 3, Stroke::new(1.0, BORDER), StrokeKind::Inside);
            ui.add_space(6.0);
            ui.horizontal(|ui| {
                ui.label(egui::RichText::new("色标（位置 0%–100%，颜色用色块编辑）").size(10.5).color(MUTED));
                ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                    if ui.button("＋ 添加色标").on_hover_text("在最新选中的色标与下一个色标中间插入（位置取中值，颜色插值）").clicked() {
                        add_stop = true;
                    }
                });
            });
            let mut stops = self.gradient_stops.clone();
            let mut new_sel: Option<usize> = None;
            let mut remove_idx: Option<usize> = None;
            let stop_count = stops.len();
            let sel_now = self.gradient.as_ref().and_then(|g| g.selected);
            egui::ScrollArea::vertical().id_salt("grad_stops_scroll").max_height(180.0).auto_shrink([false, true]).show(ui, |ui| {
                for i in 0..stop_count {
                    let selected = sel_now == Some(i);
                    ui.horizontal(|ui| {
                        if ui.selectable_label(selected, format!("{i}")).on_hover_text("选中此色标（画布上显示删除按钮）").clicked() {
                            new_sel = Some(i);
                        }
                        let mut col = Color32::from_rgba_unmultiplied(stops[i].color[0], stops[i].color[1], stops[i].color[2], stops[i].color[3]);
                        if ui.color_edit_button_srgba(&mut col).on_hover_text("编辑此色标的颜色 / 透明度").changed() {
                            let a = col.to_array();
                            stops[i].color = [a[0], a[1], a[2], a[3]];
                            changed = true;
                        }
                        let mut pct = stops[i].pos * 100.0;
                        if ui
                            .add(egui::Slider::new(&mut pct, 0.0..=100.0).suffix("%").show_value(true).clamp_to_range(true))
                            .on_hover_text("色标在渐变轴上的位置")
                            .changed()
                        {
                            stops[i].pos = (pct / 100.0).clamp(0.0, 1.0);
                            changed = true;
                        }
                        if ui
                            .add_enabled(stop_count > 2, egui::Button::new("✕"))
                            .on_hover_text("删除该色标（至少保留两个）")
                            .clicked()
                        {
                            remove_idx = Some(i);
                        }
                    });
                }
            });
            if let Some(i) = remove_idx {
                if stops.len() > 2 && i < stops.len() {
                    stops.remove(i);
                    changed = true;
                    new_sel = None;
                }
            }
            if add_stop {
                let sel = self.gradient.as_ref().and_then(|g| g.selected);
                let pos = match sel {
                    Some(i) if i + 1 < stops.len() => ((stops[i].pos + stops[i + 1].pos) * 0.5).clamp(0.01, 0.99),
                    _ => 0.5,
                };
                let c = crate::tools::sample_stops(&crate::tools::normalize_stops(&stops), pos);
                stops.push(crate::tools::GradientStop::new(pos, c));
                new_sel = Some(stops.len() - 1);
                changed = true;
            }
            if changed {
                self.gradient_stops = stops;
                if let Some(i) = new_sel {
                    if let Some(g) = self.gradient.as_mut() {
                        g.selected = Some(i);
                    }
                }
                self.gradient_preset = if preset_pick.is_none() { "自定义".to_string() } else { self.gradient_preset.clone() };
            }
            ui.add_space(4.0);
            ui.label(
                egui::RichText::new("画布操作：拖动轴线端点改方向/范围；拖色标改过渡位置；点轴线中部添加色标；把色标拖离轴线删除。")
                    .size(9.5)
                    .color(MUTED),
            );
            if let Some(g) = &self.gradient {
                ui.label(
                    egui::RichText::new(format!(
                        "渐变轴：({:.0}, {:.0}) → ({:.0}, {:.0})   ·   画布 {}×{} @ {} DPI",
                        g.start.0, g.start.1, g.end.0, g.end.1, self.doc.width, self.doc.height, self.doc.dpi
                    ))
                    .size(9.5)
                    .color(MUTED),
                );
            }
        });
        if let Some(r) = resp {
            let p = r.response.rect.min;
            if self.gradient_editor_pos.map_or(true, |q| (q - p).length() > 0.5) {
                self.gradient_editor_pos = Some(p);
            }
        }
        if want_axis {
            self.ensure_gradient_session(ctx);
            self.apply_gradient_session(ctx, true);
            self.toast(ctx, "已创建渐变轴 — 可拖动端点或在「渐变设置」里改色标");
        }
        if let Some(name) = preset_pick {
            self.set_gradient_preset(ctx, &name);
        } else if changed {
            self.gradient_marked_dirty(ctx);
        }
        if !open {
            self.show_gradient_editor = false;
        }
    }

    // ---------------- New document (custom size / unit / resolution) ----------------

    fn win_new_doc(&mut self, ctx: &egui::Context) {
        if self.new_doc.is_none() {
            return;
        }
        let mut open = true;
        let mut create = false;
        let mut cancel = false;
        egui::Window::new("新建文档")
            .open(&mut open)
            .collapsible(false)
            .resizable(false)
            .anchor(Align2::CENTER_CENTER, [0.0, 0.0])
            .show(ctx, |ui| {
                ui.set_width(360.0);
                let Some(d) = self.new_doc.as_mut() else { return };
                ui.label(egui::RichText::new("画布大小与分辨率").size(13.0).strong().color(TEXT));
                ui.add_space(2.0);
                ui.horizontal(|ui| {
                    ui.label("预设");
                    for (label, w, h) in [("1280×800", 1280, 800), ("1920×1080", 1920, 1080), ("2000×2000", 2000, 2000), ("A4 300DPI", 2480, 3508)] {
                        if ui.small_button(label).clicked() {
                            let dpi = d.dpi_value();
                            d.unit = 0;
                            d.w = w.to_string();
                            d.h = h.to_string();
                            let _ = (dpi, label);
                        }
                    }
                });
                ui.add_space(4.0);
                let units = ["像素", "厘米", "毫米", "英寸"];
                egui::Grid::new("g_newdoc").num_columns(2).spacing([12.0, 6.0]).show(ui, |ui| {
                    ui.label("宽度");
                    ui.add(egui::TextEdit::singleline(&mut d.w).desired_width(110.0));
                    ui.end_row();
                    ui.label("高度");
                    ui.add(egui::TextEdit::singleline(&mut d.h).desired_width(110.0));
                    ui.end_row();
                    ui.label("单位");
                    let mut unit = d.unit as usize;
                    egui::ComboBox::from_id_salt("newdoc_unit")
                        .selected_text(units[unit.min(3)])
                        .show_ui(ui, |ui| {
                            for (i, u) in units.iter().enumerate() {
                                if ui.selectable_value(&mut unit, i, *u).clicked() {
                                    d.switch_unit(i as u8);
                                }
                            }
                        });
                    ui.end_row();
                    ui.label("分辨率（DPI）");
                    ui.horizontal(|ui| {
                        ui.add(egui::TextEdit::singleline(&mut d.dpi).desired_width(70.0));
                        ui.label("DPI");
                        for v in ["72", "150", "300", "600"] {
                            if ui.small_button(v).clicked() {
                                d.dpi = v.to_string();
                            }
                        }
                    });
                    ui.end_row();
                });
                ui.add_space(4.0);
                ui.checkbox(&mut d.transparent, "透明背景（不填充白色底纸）");
                ui.add_space(4.0);
                match d.pixel_size() {
                    Some((pw, ph)) => {
                        ui.label(egui::RichText::new(format!("实际画布：{} × {} 像素 · {} DPI", pw, ph, d.dpi_value().round() as u32)).size(11.0).color(ACCENT));
                    }
                    None => {
                        ui.label(egui::RichText::new("请输入有效的宽度和高度").size(11.0).color(Color32::from_rgb(200, 60, 60)));
                    }
                }
                ui.add_space(6.0);
                ui.horizontal(|ui| {
                    if ui.add_enabled(d.pixel_size().is_some(), egui::Button::new(egui::RichText::new("创建").color(Color32::WHITE)).fill(ACCENT)).clicked() {
                        create = true;
                    }
                    if ui.button("取消").clicked() {
                        cancel = true;
                    }
                    ui.label(egui::RichText::new("当前文档已保存/撤销记录会保留在历史中，新建后清空").size(9.0).color(MUTED));
                });
            });
        if create {
            self.create_document_from_dialog(ctx);
            return;
        }
        if !open || cancel {
            self.new_doc = None;
        }
    }

    // ---------------- Color Editor ----------------

    fn win_color_editor(&mut self, ctx: &egui::Context) {
        let mut open = self.show_color_editor;
        let default = self.color_editor_pos.unwrap_or_else(|| {
            let c = self.last_canvas;
            Pos2::new((c.right() - 316.0).max(c.left() + 8.0), c.top() + 62.0)
        });
        let mut win = egui::Window::new("颜色编辑器").open(&mut open);
        if self.color_editor_force_pos {
            win = win.current_pos(default);
            self.color_editor_force_pos = false;
        }
        let ce_resp = win
            .default_size([300.0, 600.0])
            .resizable(true)
            .show(ctx, |ui| {
            // --- Hue ring + inner SV triangle (色环拾色器) ---
            let size = 236.0f32;
            let (rect, resp) = ui.allocate_exact_size(Vec2::new(size, size), Sense::click_and_drag());
            let center = rect.center();
            let r_out = size * 0.5 - 1.0;
            let r_in = r_out - 26.0;
            let tri_r = r_in - 8.0;
            let painter = ui.painter().clone();
            painter.circle_filled(center, r_out, Color32::from_rgb(0xF0, 0xF2, 0xF5));
            // hue ring: smooth per-vertex hue interpolation around the annulus
            let segs = 72usize;
            let mut ring = egui::Mesh::default();
            for i in 0..segs {
                let t0 = i as f32 / segs as f32;
                let t1 = (i + 1) as f32 / segs as f32;
                let a0 = -std::f32::consts::FRAC_PI_2 + std::f32::consts::TAU * t0;
                let a1 = -std::f32::consts::FRAC_PI_2 + std::f32::consts::TAU * t1;
                let c0 = hsv_to_rgb(t0, 1.0, 1.0);
                let c1 = hsv_to_rgb(t1, 1.0, 1.0);
                let base = ring.vertices.len() as u32;
                let p00 = center + Vec2::new(a0.cos(), a0.sin()) * r_in;
                let p01 = center + Vec2::new(a0.cos(), a0.sin()) * r_out;
                let p10 = center + Vec2::new(a1.cos(), a1.sin()) * r_in;
                let p11 = center + Vec2::new(a1.cos(), a1.sin()) * r_out;
                ring.vertices.push(egui::epaint::Vertex { pos: p00, uv: egui::epaint::WHITE_UV, color: Color32::from_rgb(c0[0], c0[1], c0[2]) });
                ring.vertices.push(egui::epaint::Vertex { pos: p01, uv: egui::epaint::WHITE_UV, color: Color32::from_rgb(c0[0], c0[1], c0[2]) });
                ring.vertices.push(egui::epaint::Vertex { pos: p11, uv: egui::epaint::WHITE_UV, color: Color32::from_rgb(c1[0], c1[1], c1[2]) });
                ring.vertices.push(egui::epaint::Vertex { pos: p10, uv: egui::epaint::WHITE_UV, color: Color32::from_rgb(c1[0], c1[1], c1[2]) });
                ring.indices.extend_from_slice(&[base, base + 1, base + 2, base, base + 2, base + 3]);
            }
            painter.add(egui::Shape::mesh(ring));
            painter.circle_filled(center, r_in, Color32::from_rgb(0xF7, 0xF8, 0xFA));
            painter.circle_stroke(center, r_out, Stroke::new(1.0, BORDER));
            painter.circle_stroke(center, r_in, Stroke::new(1.0, BORDER));
            // inner saturation/value triangle: top vertex = pure hue, right = white, left = black
            let v_hue = center + Vec2::new(0.0, -tri_r);
            let v_white = center + Vec2::new(0.866_025_4 * tri_r, 0.5 * tri_r);
            let v_black = center + Vec2::new(-0.866_025_4 * tri_r, 0.5 * tri_r);
            let pure = hsv_to_rgb(self.hue, 1.0, 1.0);
            let mut tri = egui::Mesh::default();
            tri.colored_vertex(v_hue, Color32::from_rgb(pure[0], pure[1], pure[2]));
            tri.colored_vertex(v_white, Color32::WHITE);
            tri.colored_vertex(v_black, Color32::BLACK);
            tri.add_triangle(0, 1, 2);
            painter.add(egui::Shape::mesh(tri));
            let edge_stroke = Stroke::new(1.0, Color32::from_rgb(0x9A, 0xA0, 0xA8));
            painter.line_segment([v_hue, v_white], edge_stroke);
            painter.line_segment([v_white, v_black], edge_stroke);
            painter.line_segment([v_black, v_hue], edge_stroke);
            if resp.clicked() || resp.dragged() {
                if let Some(pos) = resp.interact_pointer_pos() {
                    let v = pos - center;
                    let dist = v.length();
                    if dist >= r_in - 1.0 && dist <= r_out + 2.0 {
                        // hue ring
                        let mut h = ((v.y.atan2(v.x) + std::f32::consts::FRAC_PI_2)
                            .rem_euclid(std::f32::consts::TAU))
                            / std::f32::consts::TAU;
                        if h >= 1.0 {
                            h = 0.0;
                        }
                        self.hue = h;
                        self.sat = self.sat.max(0.02);
                        self.val = self.val.max(0.02);
                        let rgb = hsv_to_rgb(self.hue, self.sat, self.val);
                        self.fg = rgb;
                        self.color_history.retain(|c| *c != rgb);
                        self.color_history.insert(0, rgb);
                        self.color_history.truncate(24);
                    } else if dist < r_in - 1.0 {
                        // barycentric coordinates in the SV triangle (u = white, v = black)
                        let e0 = v_white - v_hue;
                        let e1 = v_black - v_hue;
                        let d = pos - v_hue;
                        let den = e0.x * e1.y - e1.x * e0.y;
                        if den.abs() > 1e-6 {
                            let w_white = (d.x * e1.y - e1.x * d.y) / den;
                            let w_black = (e0.x * d.y - d.x * e0.y) / den;
                            let w_hue = 1.0 - w_white - w_black;
                            let (wh, ww, wb) = (w_hue.max(0.0), w_white.max(0.0), w_black.max(0.0));
                            let sum = wh + ww + wb;
                            if sum > 1e-4 {
                                let (wh, ww, wb) = (wh / sum, ww / sum, wb / sum);
                                let val = (wh + ww).clamp(0.0, 1.0);
                                self.val = val;
                                self.sat = if wh + ww > 1e-4 { (wh / (wh + ww)).clamp(0.0, 1.0) } else { 0.0 };
                                let rgb = hsv_to_rgb(self.hue, self.sat, self.val);
                                self.fg = rgb;
                                self.color_history.retain(|c| *c != rgb);
                                self.color_history.insert(0, rgb);
                                self.color_history.truncate(24);
                                let _ = wb;
                            }
                        }
                    }
                }
            }
            // hue marker on the ring
            {
                let a = -std::f32::consts::FRAC_PI_2 + std::f32::consts::TAU * self.hue;
                let hp = center + Vec2::new(a.cos(), a.sin()) * ((r_in + r_out) * 0.5);
                let hp_rgb = hsv_to_rgb(self.hue, 1.0, 1.0);
                painter.circle_filled(hp, 6.0, Color32::from_rgb(hp_rgb[0], hp_rgb[1], hp_rgb[2]));
                painter.circle_stroke(hp, 6.0, Stroke::new(1.6, Color32::WHITE));
                painter.circle_stroke(hp, 6.9, Stroke::new(1.0, Color32::from_rgb(0x44, 0x4A, 0x52)));
            }
            // SV marker inside the triangle
            {
                let w_hue = self.sat * self.val;
                let w_white = self.val * (1.0 - self.sat);
                let w_black = 1.0 - self.val;
                let mp = center + (v_hue - center) * w_hue + (v_white - center) * w_white + (v_black - center) * w_black;
                painter.circle_stroke(mp, 6.0, Stroke::new(1.6, Color32::WHITE));
                painter.circle_stroke(mp, 7.2, Stroke::new(1.0, Color32::BLACK));
            }
            ui.add_space(2.0);
            ui.label(
                egui::RichText::new("外环选色相 · 内三角选饱和度与明度")
                    .size(10.0)
                    .color(MUTED),
            );

            // --- current colour bar + hex ---
            ui.add_space(8.0);
            ui.horizontal(|ui| {
                let (crect, _) = ui.allocate_exact_size(Vec2::new(64.0, 30.0), Sense::hover());
                ui.painter().rect_filled(crect, 4, Color32::from_rgb(self.fg[0], self.fg[1], self.fg[2]));
                ui.painter().rect_stroke(crect, 4, Stroke::new(1.0, BORDER), StrokeKind::Inside);
                let mut h = hex(self.fg);
                let resp = ui.add(egui::TextEdit::singleline(&mut h).desired_width(82.0).font(egui::TextStyle::Monospace));
                if resp.changed() {
                    if let Some(rgb) = parse_hex(&h) {
                        self.set_fg(rgb);
                    }
                }
                ui.label(egui::RichText::new("HEX").size(10.0).color(MUTED));
            });

            // --- RGB sliders ---
            let mut rgb = self.fg;
            let mut rgb_changed = false;
            egui::Grid::new("rgb_grid").num_columns(2).spacing([8.0, 4.0]).show(ui, |ui| {
                for (label, c) in [("R", 0usize), ("G", 1usize), ("B", 2usize)] {
                    ui.label(label);
                    let mut v = rgb[c] as f32;
                    if ui.add(egui::Slider::new(&mut v, 0.0..=255.0).show_value(true)).changed() {
                        rgb[c] = v.round().clamp(0.0, 255.0) as u8;
                        rgb_changed = true;
                    }
                    ui.end_row();
                }
            });
            if rgb_changed {
                self.set_fg(rgb);
            }

            // --- harmonies ---
            ui.add_space(6.0);
            ui.label(egui::RichText::new("配色方案").size(11.0).color(MUTED).strong());
            let h = self.hue;
            let s = self.sat.max(0.25);
            let v = self.val.max(0.35);
            let row_defs: Vec<(&str, Vec<[u8; 3]>)> = vec![
                ("互补色", vec![hsv_to_rgb(h, s, v), hsv_to_rgb(h + 0.5, s, v)]),
                ("类似色", vec![hsv_to_rgb(h - 0.083, s, v), hsv_to_rgb(h, s, v), hsv_to_rgb(h + 0.083, s, v)]),
                ("三色组", vec![hsv_to_rgb(h, s, v), hsv_to_rgb(h + 1.0 / 3.0, s, v), hsv_to_rgb(h + 2.0 / 3.0, s, v)]),
                ("分裂互补", vec![hsv_to_rgb(h, s, v), hsv_to_rgb(h + 0.42, s, v), hsv_to_rgb(h + 0.58, s, v)]),
                ("四色组", vec![hsv_to_rgb(h, s, v), hsv_to_rgb(h + 0.25, s, v), hsv_to_rgb(h + 0.5, s, v), hsv_to_rgb(h + 0.75, s, v)]),
                ("灰度", vec![hsv_to_rgb(h, 0.0, 0.95), hsv_to_rgb(h, 0.0, 0.7), hsv_to_rgb(h, 0.0, 0.45), hsv_to_rgb(h, 0.0, 0.2)]),
            ];
            let mut clicked_rgb: Option<[u8; 3]> = None;
            for (label, colors) in &row_defs {
                ui.horizontal(|ui| {
                    ui.label(egui::RichText::new(*label).size(10.5).color(MUTED));
                    ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                        for c in colors.iter().rev() {
                            if swatch(ui, *c, 18.0, *c == self.fg).clicked() {
                                clicked_rgb = Some(*c);
                            }
                        }
                    });
                });
            }
            if let Some(c) = clicked_rgb {
                self.set_fg(c);
            }

            // --- palette ---
            ui.add_space(6.0);
            ui.horizontal(|ui| {
                ui.label(egui::RichText::new("调色板").size(11.0).color(MUTED).strong());
                if ui.small_button("+ 添加当前颜色").clicked() {
                    if !self.palette.contains(&self.fg) {
                        self.palette.push(self.fg);
                    }
                }
                if ui.small_button("自定义颜色…").clicked() {
                    self.show_custom_colors = true;
                }
            });
            ui.horizontal_wrapped(|ui| {
                for i in 0..self.palette.len() {
                    let c = self.palette[i];
                    if swatch(ui, c, 20.0, c == self.fg).clicked() {
                        self.set_fg(c);
                    }
                }
            });

            // --- history ---
            if !self.color_history.is_empty() {
                ui.add_space(4.0);
                ui.label(egui::RichText::new("最近使用").size(11.0).color(MUTED).strong());
                ui.horizontal_wrapped(|ui| {
                    for i in 0..self.color_history.len().min(18) {
                        let c = self.color_history[i];
                        if swatch(ui, c, 18.0, false).clicked() {
                            self.set_fg(c);
                        }
                    }
                });
            }
            ui.add_space(6.0);
            ui.horizontal(|ui| {
                if ui.button("将背景色设为当前色").clicked() {
                    self.bg = self.fg;
                }
                if ui.button("交换前景/背景色").clicked() {
                    let f = self.fg;
                    let b = self.bg;
                    self.fg = b;
                    self.bg = f;
                    let (hh, ss, vv) = rgb_to_hsv(self.fg);
                    if ss > 0.01 {
                        self.hue = hh;
                    }
                    self.sat = ss;
                    self.val = vv;
                }
            });
        });
        if let Some(r) = ce_resp {
            let p = r.response.rect.min;
            if self.color_editor_pos.map_or(true, |q| (q - p).length() > 0.5) {
                self.color_editor_pos = Some(p);
                self.mark_settings_dirty();
            }
        }
        if !open {
            self.show_color_editor = false;
        }
    }

    // ---------------- Custom Colors ----------------

    fn win_custom_colors(&mut self, ctx: &egui::Context) {
        let mut open = self.show_custom_colors;
        let default = self.custom_colors_pos.unwrap_or_else(|| {
            let c = self.last_canvas;
            Pos2::new((c.right() - 292.0).max(c.left() + 8.0), (c.bottom() - 290.0).max(c.top() + 8.0))
        });
        let mut win = egui::Window::new("自定义颜色").open(&mut open);
        if self.custom_colors_force_pos {
            win = win.current_pos(default);
            self.custom_colors_force_pos = false;
        }
        let cc_resp = win
            .default_size([280.0, 260.0])
            .resizable(false)
            .show(ctx, |ui| {
            ui.label(egui::RichText::new("点击色块即可使用该颜色，右键可移除。").size(11.0).color(MUTED));
            ui.add_space(4.0);
            let mut remove: Option<usize> = None;
            let mut pick: Option<[u8; 3]> = None;
            ui.horizontal_wrapped(|ui| {
                for i in 0..self.palette.len() {
                    let c = self.palette[i];
                    let resp = swatch(ui, c, 24.0, c == self.fg);
                    if resp.clicked() {
                        pick = Some(c);
                    }
                    if resp.secondary_clicked() {
                        remove = Some(i);
                    }
                }
            });
            if let Some(i) = remove {
                if self.palette.len() > 1 {
                    self.palette.remove(i);
                }
            }
            if let Some(c) = pick {
                self.set_fg(c);
                self.push_history_color(c);
            }
            ui.add_space(6.0);
            ui.horizontal(|ui| {
                if ui.button("+ 添加当前颜色").clicked() {
                    if !self.palette.contains(&self.fg) {
                        self.palette.push(self.fg);
                    }
                }
                if ui.button("恢复默认颜色").clicked() {
                    self.palette = vec![
                        [28, 28, 30], [95, 95, 100], [160, 160, 166], [220, 220, 224], [255, 255, 255], [255, 214, 102],
                        [250, 170, 60], [240, 110, 70], [225, 60, 75], [200, 50, 130], [160, 70, 200], [120, 90, 220],
                        [70, 110, 220], [60, 160, 235], [70, 200, 220], [80, 215, 180], [90, 195, 110], [160, 210, 70],
                        [228, 190, 140], [205, 150, 105], [170, 110, 80], [120, 80, 60], [90, 80, 70], [40, 40, 42],
                    ];
                }
            });
        });
        if let Some(r) = cc_resp {
            let p = r.response.rect.min;
            if self.custom_colors_pos.map_or(true, |q| (q - p).length() > 0.5) {
                self.custom_colors_pos = Some(p);
                self.mark_settings_dirty();
            }
        }
        if !open {
            self.show_custom_colors = false;
        }
    }

    // ---------------- Preferences ----------------

    fn win_prefs(&mut self, ctx: &egui::Context) {
        let mut open = self.show_prefs;
        if open && self.ring_edit.is_none() {
            self.ring_slots = crate::ring::normalize_ring_slots(std::mem::take(&mut self.ring_slots));
            self.ring_edit = Some(self.ring_slots.clone());
        }
        egui::Window::new("首选项").open(&mut open).default_size([460.0, 640.0]).resizable(false).show(ctx, |ui| {
            // Tabs like the original: 常规 / 环形菜单 (the ring menu wheel is fully customisable).
            ui.horizontal(|ui| {
                ui.selectable_value(&mut self.prefs_tab, 0, egui::RichText::new("常规").size(13.0).strong());
                ui.selectable_value(&mut self.prefs_tab, 1, egui::RichText::new("环形菜单").size(13.0).strong());
            });
            ui.separator();
            egui::ScrollArea::vertical().max_height(560.0).auto_shrink([false, false]).show(ui, |ui| {
            if self.prefs_tab == 0 {
            ui.label(egui::RichText::new("工具").size(12.0).strong().color(TEXT));
            ui.add_space(2.0);
            ui.horizontal(|ui| {
                ui.label("油漆桶 / 魔棒容差");
                ui.add(egui::Slider::new(&mut self.tolerance, 0..=255));
            });
            ui.checkbox(&mut self.show_brush_cursor, "显示画笔轮廓");
            ui.horizontal(|ui| {
                ui.label("画笔轮廓");
                let prev = self.outline_mode;
                egui::ComboBox::from_id_salt("outline_mode")
                    .selected_text(match self.outline_mode {
                        0 => "自动（绘画时隐藏）",
                        1 => "始终",
                        _ => "关闭",
                    })
                    .show_ui(ui, |ui| {
                        ui.selectable_value(&mut self.outline_mode, 0, "自动（绘画时隐藏）");
                        ui.selectable_value(&mut self.outline_mode, 1, "始终");
                        ui.selectable_value(&mut self.outline_mode, 2, "关闭");
                    });
                if prev != self.outline_mode {
                    self.show_brush_cursor = self.outline_mode != 2;
                    self.mark_settings_dirty();
                }
            });
            if ui.checkbox(&mut self.brush_crosshair, "画笔十字准星").changed() {
                self.mark_settings_dirty();
            }
            if ui.checkbox(&mut self.brush_stamp, "画笔笔尖预览（在光标处显示笔尖）").changed() {
                self.mark_settings_dirty();
            }
            ui.checkbox(&mut (self.sym_mode == 1), "垂直对称 (Y)");
            if ui.checkbox(&mut (self.sym_mode == 2), "水平对称 (X)").clicked() {
                self.toggle_sym(2);
            }
            ui.checkbox(&mut self.autosave_enabled, "有未保存修改时每 15 秒自动保存");
            if let Some(p) = crate::store::autosave_path() {
                ui.label(egui::RichText::new(format!("自动保存：{}", p.display())).size(10.0).color(MUTED));
            }
            ui.separator();
            ui.label(egui::RichText::new("画布").size(12.0).strong().color(TEXT));
            ui.add_space(2.0);
            ui.horizontal(|ui| {
                if ui.button("新建 1280 × 800").clicked() {
                    self.new_document(1280, 800);
                }
                if ui.button("新建 1600 × 1000").clicked() {
                    self.new_document(1600, 1000);
                }
                if ui.button("新建 800 × 800").clicked() {
                    self.new_document(800, 800);
                }
            });
            ui.separator();
            ui.label(egui::RichText::new("数位板与压感").size(12.0).strong().color(TEXT));
            ui.add_space(2.0);
            let mut pchanged = false;
            pchanged |= ui.checkbox(&mut self.pressure_enabled, "启用压感").changed();
            ui.add_enabled_ui(self.pressure_enabled, |ui| {
                pchanged |= ui.checkbox(&mut self.pressure_size, "压感控制画笔大小").changed();
                ui.horizontal(|ui| {
                    ui.label("最轻触时的最小大小");
                    pchanged |= ui.add(egui::Slider::new(&mut self.pressure_min_size, 0.05..=1.0).show_value(false)).changed();
                    ui.label(format!("{:.0}%", self.pressure_min_size * 100.0));
                });
                pchanged |= ui.checkbox(&mut self.pressure_opacity, "压感控制不透明度 / 流量").changed();
                ui.horizontal(|ui| {
                    ui.label("最轻触时的最小不透明度");
                    pchanged |= ui.add(egui::Slider::new(&mut self.pressure_min_opacity, 0.05..=1.0).show_value(false)).changed();
                    ui.label(format!("{:.0}%", self.pressure_min_opacity * 100.0));
                });
            });
            let status = match self.pen_pressure {
                Some(p) => format!("笔压：实时（{:.0}%）", p * 100.0),
                None if crate::tablet::device_seen() => "笔压：已检测到数位笔（移动笔可更新）。".to_string(),
                None => "笔压：尚未检测到数位笔（鼠标 = 100%）。".to_string(),
            };
            ui.label(egui::RichText::new(status).size(10.5).color(if self.pen_active() { ACCENT } else { MUTED }));
            ui.label(
                egui::RichText::new("Windows：支持报告 Windows Ink 压力的数位笔（大多数 Wacom / Huion / XP-Pen / Surface 笔）。\nLinux：自动从数位板的 evdev 设备读取 ABS_PRESSURE。")
                    .size(9.5)
                    .color(MUTED),
            );
            let tilt_status = match crate::tablet::device_tilt() {
                Some((tx, ty)) => format!("倾斜：实时（X {:.0}°，Y {:.0}°）", tx, ty),
                None => "倾斜：未检测到倾斜数据（鼠标 / 无倾斜笔 = 垂直）。".to_string(),
            };
            ui.label(egui::RichText::new(tilt_status).size(10.5).color(if crate::tablet::tilt_seen() { ACCENT } else { MUTED }));
            ui.label(
                egui::RichText::new("倾斜（CSP 控制源「倾斜」）：Linux 读取 evdev 的 ABS_TILT_X / ABS_TILT_Y；Windows 读取 WM_POINTER 的 tiltX / tiltY（度）。")
                    .size(9.5)
                    .color(MUTED),
            );
            ui.horizontal(|ui| {
                ui.label("测试压力（鼠标绘制，0 表示关闭）");
                pchanged |= ui.add(egui::Slider::new(&mut self.sim_pressure, 0.0..=1.0)).changed();
                ui.label(if self.sim_pressure > 0.001 { format!("{:.0}%", self.sim_pressure * 100.0) } else { "关闭".into() });
            });
            ui.horizontal(|ui| {
                ui.label("测试倾斜（垂直度，0 表示关闭）");
                pchanged |= ui.add(egui::Slider::new(&mut self.sim_tilt, 0.0..=1.0)).changed();
                ui.label(if self.sim_tilt > 0.001 { format!("{:.0}% 垂直", self.sim_tilt * 100.0) } else { "关闭".into() });
            });
            if pchanged {
                self.mark_settings_dirty();
            }
            ui.separator();
            ui.label(egui::RichText::new("画笔面板").size(12.0).strong().color(TEXT));
            ui.add_space(2.0);
            ui.horizontal(|ui| {
                ui.label("点击画笔圆盘（Brush Puck）打开");
                let prev = self.brush_panel_mode;
                egui::ComboBox::from_id_salt("brush_panel_mode")
                    .selected_text(match self.brush_panel_mode {
                        0 => "简洁选择（推荐）",
                        _ => "完整设置",
                    })
                    .show_ui(ui, |ui| {
                        ui.selectable_value(&mut self.brush_panel_mode, 0, "简洁选择（推荐）");
                        ui.selectable_value(&mut self.brush_panel_mode, 1, "完整设置");
                    });
                if prev != self.brush_panel_mode {
                    self.mark_settings_dirty();
                }
            });
            ui.label(
                egui::RichText::new("简洁选择窗顶部左侧「画笔调制 ▸」进入压力/动态/混合等完整属性，右侧「▸ 画笔库」进入预设库。")
                    .size(9.5)
                    .color(MUTED),
            );
            ui.separator();
            ui.label(egui::RichText::new("触控笔（数位板 / 手写笔）").size(12.0).strong().color(TEXT));
            ui.add_space(2.0);
            let mut pen_changed = false;
            ui.horizontal(|ui| {
                ui.label("笔侧键 1（BTN_STYLUS / 笔杆上方键）");
                egui::ComboBox::from_id_salt("pen_side1")
                    .selected_text(match self.pen_side1 {
                        1 => "临时橡皮擦",
                        2 => "忽略",
                        _ => "右键（打开 Puck 环 / 图层轮盘 / 菜单）",
                    })
                    .show_ui(ui, |ui| {
                        for (v, t) in [(0u8, "右键（打开 Puck 环 / 图层轮盘 / 菜单）"), (1, "临时橡皮擦"), (2, "忽略")] {
                            pen_changed |= ui.selectable_value(&mut self.pen_side1, v, t).changed();
                        }
                    });
            });
            ui.horizontal(|ui| {
                ui.label("笔侧键 2（BTN_STYLUS2 / 笔杆下方键）");
                egui::ComboBox::from_id_salt("pen_side2")
                    .selected_text(match self.pen_side2 {
                        0 => "右键（打开 Puck 环 / 图层轮盘 / 菜单）",
                        2 => "忽略",
                        _ => "临时橡皮擦",
                    })
                    .show_ui(ui, |ui| {
                        for (v, t) in [(0u8, "右键（打开 Puck 环 / 图层轮盘 / 菜单）"), (1, "临时橡皮擦"), (2, "忽略")] {
                            pen_changed |= ui.selectable_value(&mut self.pen_side2, v, t).changed();
                        }
                    });
            });
            pen_changed |= ui.checkbox(&mut self.pen_eraser_auto, "笔尾橡皮擦（BTN_TOOL_RUBBER / 触控板橡皮擦按键）自动切换橡皮擦工具，离开后恢复原工具").changed();
            pen_changed |= ui.checkbox(&mut self.long_press_menu, "长按 0.5 秒 = 右键（在画笔/颜色圆盘与图层行上长按打开轮盘，无需侧键）").changed();
            let (s1, s2) = crate::tablet::side_buttons_down();
            ui.label(
                egui::RichText::new(format!(
                    "触控笔状态：{} · 侧键1 {} · 侧键2 {} · 橡皮擦 {}",
                    if crate::tablet::device_seen() { "已检测到笔压" } else { "未检测到笔压（鼠标模式）" },
                    if s1 { "按下" } else { "松开" },
                    if s2 { "按下" } else { "松开" },
                    if self.pen_eraser_active { "激活" } else { "未激活" }
                ))
                .size(9.5)
                .color(MUTED),
            );
            ui.label(
                egui::RichText::new("Windows：通过 WM_POINTER 的 penFlags 读取笔杆键（BARREL）与笔尾橡皮（INVERTED/ERASER）。\nLinux：从 evdev 数位板读取 BTN_STYLUS / BTN_STYLUS2 / BTN_TOOL_RUBBER。\n支持在圆盘上单击右键（不用长按）打开展开环；触控笔侧键也可触发同样的右键。")
                    .size(9.5)
                    .color(MUTED),
            );
            if pen_changed {
                crate::tablet::configure(self.pen_side1, self.pen_side2, self.pen_eraser_auto);
                self.mark_settings_dirty();
            }
            ui.separator();
            ui.label(egui::RichText::new("触控与手势").size(12.0).strong().color(TEXT));
            ui.add_space(2.0);
            let mut tchanged = false;
            tchanged |= ui.checkbox(&mut self.touch_gestures, "启用触控手势（双指平移 / 缩放 / 旋转，三指快捷操作）").changed();
            tchanged |= ui.checkbox(&mut self.pen_mode, "笔模式 — 忽略单指绘画（手指只用于平移 / 缩放）").changed();
            if tchanged {
                self.mark_settings_dirty();
            }
            ui.label(
                egui::RichText::new("双指：拖动 = 平移 · 捏合 = 缩放 · 旋转 = 画布旋转 · 双击 = 适合窗口\n三指：轻点 = 撤销 · 双击 = 全屏 · 左右滑 = 撤销/重做 · 上滑 = 颜色编辑器 · 下滑 = 画笔库\n单指：在画布上绘画（开启“笔模式”后单指不再绘画）")
                    .size(10.0)
                    .color(MUTED),
            );
            ui.separator();
            ui.label(egui::RichText::new("操作说明").size(12.0).strong().color(TEXT));
            ui.label(egui::RichText::new("空格 + 拖动 / 中键拖动：平移  ·  滚轮：缩放  ·  [ ]：画笔大小  ·  Tab：显示/隐藏面板  ·  T：显示/隐藏界面
Shift + 拖动：画直线  ·  在画布上点右键：Lagoon 环形菜单  ·  右键按住圆盘：展开圆盘环
长按 Lagoon 图标或图层行：标记菜单  ·  R：标尺参考线  ·  E：椭圆参考线  ·  X / Y：对称
9 / 0：画布左旋 / 右旋  ·  Ctrl+0：适合窗口  ·  Ctrl+Alt+0：实际大小  ·  Ctrl+Alt+J：全屏
Ctrl+Z / Ctrl+Y：撤销 / 重做  ·  Ctrl+A 全选  ·  Ctrl+Shift+I 反选  ·  Ctrl+D 取消选择  ·  C：裁剪
Ctrl+S 保存  ·  Ctrl+Shift+S 导出 PNG  ·  Ctrl+, 首选项  ·  Enter 应用裁剪  ·  Esc 取消
拖动 ⋮⋮ 握柄 / Lagoon 空心区域可调整组件布局  ·  右键图层和画笔可打开菜单").size(10.0).color(MUTED));
            } else {
                self.ui_prefs_ring_tab(ui);
            }
            });
        });
        if !open {
            self.show_prefs = false;
            self.ring_edit = None;
        }
    }

    /// 首选项 ▸ 环形菜单: 8-slot layout selector, icon palette and command list.
    fn ui_prefs_ring_tab(&mut self, ui: &mut egui::Ui) {
        self.ring_slots = crate::ring::normalize_ring_slots(std::mem::take(&mut self.ring_slots));
        if ui.input(|i| i.key_pressed(egui::Key::Escape)) {
            self.show_prefs = false;
            self.ring_edit = None;
            return;
        }
        // `ring_sel` lives in ring_edit's companion: reuse the first element of the pair list.
        // (selected slot index stored in `prefs_ring_sel` below.)
        let mut sel = self.prefs_ring_sel.min(7);
        ui.label(
            egui::RichText::new("环形菜单（Puck 展开环）：在画布上右键 / 长按画笔圆盘、颜色圆盘或 Lagoon 菜单图标，或按触控笔侧键时弹出。点击下方 8 个位置之一选中，再从「图标」与「命令列表」中为它指定外观与功能。")
                .size(10.0)
                .color(MUTED),
        );
        ui.add_space(4.0);
        ui.horizontal(|ui| {
            // ---------- left: 8-position layout selector ----------
            ui.vertical(|ui| {
                ui.label(egui::RichText::new("选择菜单位置：").size(12.0).strong().color(TEXT));
                let (rect, resp) = ui.allocate_exact_size(Vec2::new(232.0, 232.0), egui::Sense::click());
                let c = rect.center();
                let p = ui.painter().clone();
                p.circle_stroke(c, 86.0, Stroke::new(1.0, Color32::from_rgb(0xC8, 0xCC, 0xD2)));
                p.circle_filled(c, 16.0, Color32::from_rgb(0xE9, 0xEB, 0xEE));
                p.circle_stroke(c, 16.0, Stroke::new(1.0, Color32::from_rgb(0xB8, 0xBC, 0xC2)));
                p.text(c, Align2::CENTER_CENTER, "Puck", FontId::proportional(9.0), MUTED);
                let mut boxes: Vec<(usize, Rect)> = Vec::new();
                for i in 0..8 {
                    let a = i as f32 * std::f32::consts::FRAC_PI_4;
                    let pos = c + Vec2::new(a.cos(), a.sin()) * 86.0;
                    let r = Rect::from_center_size(pos, Vec2::splat(42.0));
                    boxes.push((i, r));
                }
                if resp.clicked() {
                    if let Some(pos) = resp.interact_pointer_pos() {
                        for (i, r) in &boxes {
                            if r.contains(pos) {
                                sel = *i;
                            }
                        }
                    }
                }
                for (i, r) in &boxes {
                    let selected = *i == sel;
                    let hot = resp.hover_pos().map_or(false, |h| r.contains(h));
                    let fill = if selected {
                        Color32::from_rgb(0x3F, 0x8F, 0xD8)
                    } else if hot {
                        Color32::from_rgb(0xE6, 0xEE, 0xF7)
                    } else {
                        Color32::from_rgb(0xF6, 0xF7, 0xF9)
                    };
                    p.rect_filled(r.translate(Vec2::new(0.0, 2.0)), 6.0, Color32::from_black_alpha(30));
                    p.rect_filled(*r, 6.0, fill);
                    p.rect_stroke(
                        *r,
                        6.0,
                        Stroke::new(if selected { 2.0 } else { 1.2 }, if selected { Color32::from_rgb(0x1E, 0x5E, 0x9B) } else { Color32::from_rgb(0xA8, 0xAC, 0xB3) }),
                        StrokeKind::Inside,
                    );
                    let slot = &self.ring_slots[*i];
                    let glyph = crate::ring::slot_glyph(slot);
                    let ink = if selected { Color32::WHITE } else { Color32::from_rgb(0x2F, 0x33, 0x3A) };
                    let fs = if glyph.chars().count() > 2 { 11.0 } else { 17.0 };
                    p.text(r.center(), Align2::CENTER_CENTER, glyph, FontId::proportional(fs), ink);
                    p.text(
                        r.right_top() + Vec2::new(-4.0, 2.0),
                        Align2::RIGHT_TOP,
                        format!("{}", i + 1),
                        FontId::proportional(8.0),
                        ink.gamma_multiply(0.75),
                    );
                }
            });
            ui.add_space(10.0);
            // ---------- right: icon palette + selected slot info ----------
            ui.vertical(|ui| {
                let slot = self.ring_slots[sel].clone();
                ui.label(egui::RichText::new(format!("位置 {}：{}", sel + 1, crate::ring::slot_short(&slot))).size(12.0).strong().color(TEXT));
                ui.horizontal(|ui| {
                    if ui.button("清除此位置").clicked() {
                        self.ring_slots[sel] = crate::ring::RingSlot::default();
                        self.mark_settings_dirty();
                    }
                    if ui.button("执行测试").on_hover_text("立即运行这个位置绑定的命令").clicked() {
                        let cmd = self.ring_slots[sel].cmd.clone();
                        self.run_ring_cmd(ui.ctx(), &cmd);
                    }
                });
                ui.add_space(4.0);
                ui.label(egui::RichText::new("图标").size(12.0).strong().color(TEXT));
                egui::ScrollArea::vertical()
                    .id_salt("ring_icons_scroll")
                    .max_height(110.0)
                    .auto_shrink([false, false])
                    .show(ui, |ui| {
                        ui.horizontal_wrapped(|ui| {
                            for ic in crate::ring::RING_ICONS {
                                let selected = self.ring_slots[sel].icon == ic.id;
                                let btn = egui::Button::new(
                                    egui::RichText::new(ic.glyph).size(16.0).color(if selected { Color32::WHITE } else { TEXT }),
                                )
                                .fill(if selected { Color32::from_rgb(0x3F, 0x8F, 0xD8) } else { Color32::from_rgb(0xF2, 0xF3, 0xF5) })
                                .min_size(Vec2::new(28.0, 26.0));
                                if ui.add(btn).on_hover_text(ic.name).clicked() {
                                    self.ring_slots[sel].icon = ic.id.to_string();
                                    self.mark_settings_dirty();
                                }
                            }
                        });
                    });
            });
        });
        ui.add_space(4.0);
        ui.label(egui::RichText::new("命令列表（点击绑定到选中的位置）").size(12.0).strong().color(TEXT));
        egui::ScrollArea::vertical()
            .id_salt("ring_cmds_scroll")
            .max_height(190.0)
            .auto_shrink([false, false])
            .show(ui, |ui| {
                for g in crate::ring::RING_GROUPS {
                    ui.label(egui::RichText::new(format!("▾ {g}")).size(10.5).color(MUTED));
                    for c in crate::ring::RING_CMDS.iter().filter(|c| c.group == *g) {
                        let selected = self.ring_slots[sel].cmd == c.id;
                        let text = if c.key.is_empty() { c.label.to_string() } else { format!("{}    {}", c.label, c.key) };
                        if ui.selectable_label(selected, egui::RichText::new(text).size(11.5)).clicked() {
                            let cur_icon = self.ring_slots[sel].icon.clone();
                            let prev_default = crate::ring::cmd_def(&self.ring_slots[sel].cmd).map(|p| p.icon).unwrap_or("none");
                            self.ring_slots[sel].cmd = c.id.to_string();
                            // A freshly bound command adopts its own icon unless the user has
                            // already picked a distinct custom icon for this slot.
                            if cur_icon == "none" || cur_icon.is_empty() || cur_icon == prev_default {
                                self.ring_slots[sel].icon = c.icon.to_string();
                            }
                            self.mark_settings_dirty();
                        }
                    }
                }
            });
        ui.separator();
        ui.horizontal(|ui| {
            if ui.button("重置").on_hover_text("恢复出厂环形菜单布局").clicked() {
                self.ring_slots = crate::ring::default_ring_slots();
                self.mark_settings_dirty();
            }
            ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                if ui.button("确定").clicked() {
                    self.ring_slots = crate::ring::normalize_ring_slots(std::mem::take(&mut self.ring_slots));
                    self.ring_edit = None;
                    self.show_prefs = false;
                    self.mark_settings_dirty();
                }
                if ui.button("取消").clicked() {
                    if let Some(prev) = self.ring_edit.take() {
                        self.ring_slots = prev;
                    }
                    self.show_prefs = false;
                }
            });
        });
        self.prefs_ring_sel = sel;
    }

    // ---------------- Image Size / Canvas Size dialog ----------------

    fn win_size_dialog(&mut self, ctx: &egui::Context) {
        let Some(d) = self.size_dialog.as_ref() else { return };
        if ctx.input(|i| i.key_pressed(egui::Key::Escape)) {
            self.size_dialog = None;
            return;
        }
        let canvas_mode = d.canvas;
        let (mut w, mut h) = (d.w.clone(), d.h.clone());
        let mut dpi_txt = d.dpi.clone();
        let mut open = true;
        let mut apply = false;
        let mut cancel = false;
        let title = if canvas_mode { "画布大小" } else { "图像大小" };
        egui::Window::new(title)
            .open(&mut open)
            .collapsible(false)
            .resizable(false)
            .anchor(Align2::CENTER_CENTER, [0.0, 0.0])
            .show(ctx, |ui| {
                ui.set_width(290.0);
                ui.label(
                    egui::RichText::new(if canvas_mode {
                        "输入新的画布尺寸（像素）。作品内容保持居中，新增区域为透明。"
                    } else {
                        "输入新的图像尺寸（像素）。所有图层都将重新采样。"
                    })
                    .size(11.0)
                    .color(TEXT),
                );
                ui.add_space(4.0);
                ui.horizontal(|ui| {
                    ui.label("宽度");
                    ui.add(egui::TextEdit::singleline(&mut w).desired_width(62.0));
                    ui.label("高度");
                    ui.add(egui::TextEdit::singleline(&mut h).desired_width(62.0));
                    ui.label(egui::RichText::new("像素").size(10.0).color(MUTED));
                });
                ui.horizontal(|ui| {
                    if ui.button(format!("当前 {} × {}", self.doc.width, self.doc.height)).clicked() {
                        w = self.doc.width.to_string();
                        h = self.doc.height.to_string();
                    }
                    if ui.button("减半").clicked() {
                        w = (self.doc.width / 2).max(1).to_string();
                        h = (self.doc.height / 2).max(1).to_string();
                    }
                    if ui.button("加倍").clicked() {
                        w = (self.doc.width * 2).min(8192).to_string();
                        h = (self.doc.height * 2).min(8192).to_string();
                    }
                });
                ui.horizontal(|ui| {
                    ui.label("分辨率");
                    ui.add(egui::TextEdit::singleline(&mut dpi_txt).desired_width(52.0));
                    ui.label(egui::RichText::new("DPI").size(10.0).color(MUTED));
                    for v in ["72", "150", "300", "600"] {
                        if ui.small_button(v).clicked() {
                            dpi_txt = v.to_string();
                        }
                    }
                });
                ui.add_space(6.0);
                ui.horizontal(|ui| {
                    if ui
                        .add(egui::Button::new(egui::RichText::new("应用").color(Color32::WHITE)).fill(ACCENT))
                        .clicked()
                    {
                        apply = true;
                    }
                    if ui.button("取消").clicked() {
                        cancel = true;
                    }
                });
            });
        let parsed = (w.trim().parse::<usize>().ok(), h.trim().parse::<usize>().ok());
        let new_dpi = dpi_txt.trim().parse::<u32>().ok().filter(|v| *v >= 1 && *v <= 2400);
        if apply {
            if let (Some(nw), Some(nh)) = parsed {
                if canvas_mode {
                    self.apply_canvas_size(ctx, nw, nh);
                } else {
                    self.apply_image_size(ctx, nw, nh);
                }
                if let Some(dv) = new_dpi {
                    if dv != self.doc.dpi {
                        self.doc.dpi = dv;
                        self.doc.modified = true;
                        self.toast(ctx, format!("文档分辨率已设为 {} DPI（{} × {}）", dv, self.doc.width, self.doc.height));
                    }
                }
                self.size_dialog = None;
                return;
            }
            self.toast(ctx, "宽度和高度必须是整数");
            if let Some(d) = self.size_dialog.as_mut() {
                d.w = w;
                d.h = h;
                d.dpi = dpi_txt;
            }
            return;
        }
        if cancel || !open {
            self.size_dialog = None;
        } else if let Some(d) = self.size_dialog.as_mut() {
            d.w = w;
            d.h = h;
            d.dpi = dpi_txt;
        }
    }

    // ---------------- Adjust dialog (Brightness/Contrast, Hue/Saturation, Color Balance, …) ----------------

    fn win_adjust_dialog(&mut self, ctx: &egui::Context) {
        let Some(d) = self.adjust_dialog.as_ref() else { return };
        if ctx.input(|i| i.key_pressed(egui::Key::Escape)) {
            self.adjust_dialog = None;
            return;
        }
        let kind = d.kind;
        let (mut a, mut b, mut c) = (d.a, d.b, d.c);
        let mut open = true;
        let mut apply = false;
        let mut cancel = false;
        let title = match kind {
            0 => "亮度 / 对比度",
            1 => "色相 / 饱和度",
            2 => "色彩平衡",
            3 => "灰度",
            _ => "反相",
        };
        egui::Window::new(title)
            .open(&mut open)
            .collapsible(false)
            .resizable(false)
            .anchor(Align2::CENTER_CENTER, [0.0, 0.0])
            .show(ctx, |ui| {
                ui.set_width(310.0);
                let scope = if self.selection.is_some() { "当前选区" } else { "当前图层" };
                ui.label(egui::RichText::new(format!("已应用于{scope}。")).size(10.5).color(MUTED));
                ui.add_space(4.0);
                match kind {
                    0 => {
                        ui.add(egui::Slider::new(&mut a, -100.0..=100.0).text("亮度"));
                        ui.add(egui::Slider::new(&mut b, -100.0..=100.0).text("对比度"));
                    }
                    1 => {
                        ui.add(egui::Slider::new(&mut a, -180.0..=180.0).text("色相偏移（°）"));
                        ui.add(egui::Slider::new(&mut b, -100.0..=100.0).text("饱和度"));
                    }
                    2 => {
                        ui.add(egui::Slider::new(&mut a, -100.0..=100.0).text("青色 ↔ 红色"));
                        ui.add(egui::Slider::new(&mut b, -100.0..=100.0).text("品红 ↔ 绿色"));
                        ui.add(egui::Slider::new(&mut c, -100.0..=100.0).text("黄色 ↔ 蓝色"));
                    }
                    3 => {
                        ui.label(egui::RichText::new("按感知亮度权重将颜色转换为灰度。").size(11.0).color(TEXT));
                    }
                    _ => {
                        ui.label(egui::RichText::new("反转所有颜色通道（保留透明度）。").size(11.0).color(TEXT));
                    }
                }
                ui.add_space(6.0);
                ui.horizontal(|ui| {
                    if ui
                        .add(egui::Button::new(egui::RichText::new("应用").color(Color32::WHITE)).fill(ACCENT))
                        .clicked()
                    {
                        apply = true;
                    }
                    if ui.button("取消").clicked() {
                        cancel = true;
                    }
                });
            });
        if !open && !apply {
            cancel = true;
        }
        if apply {
            self.apply_adjust(ctx, kind, a, b, c);
            self.adjust_dialog = None;
        } else if cancel {
            self.adjust_dialog = None;
        } else if let Some(d) = self.adjust_dialog.as_mut() {
            d.a = a;
            d.b = b;
            d.c = c;
        }
    }

    // ---------------- Stylus Responsiveness ----------------

    // ---------------- round-14: CSP 控制源设置 dialog ----------------

    fn win_dyn_editor(&mut self, ctx: &egui::Context) {
        let Some(mut ed) = self.dyn_edit.clone() else { return };
        use crate::dynamics::{CH_COUNT, CH_DESC, CH_NAMES, Curve, DynChannel, SRC_COUNT, SRC_HAS_MAX, SRC_MAX_LIMIT, SRC_NAMES};
        if ed.preset >= self.presets.len() {
            self.dyn_edit = None;
            return;
        }
        let brush_name = self.presets[ed.preset].name.clone();
        let chan = ed.chan.min(CH_COUNT - 1);
        let mut open = true;
        let mut apply = false;
        let mut cancel = false;
        let title = format!("{} 控制源设置", CH_NAMES[chan]);
        egui::Window::new(title)
            .id(egui::Id::new("sc_dyn_editor"))
            .open(&mut open)
            .collapsible(false)
            .resizable(false)
            // Fixed (non-movable): adding / dragging curve points must never drag the dialog.
            .movable(false)
            .default_width(744.0)
            .show(ctx, |ui| {
                ui.set_width(744.0);
                ui.horizontal(|ui| {
                    ui.label(egui::RichText::new(format!("控制 {} 的输入", CH_NAMES[chan])).size(12.5).strong().color(TEXT));
                    ui.label(egui::RichText::new(format!("· {}", brush_name)).size(10.0).color(MUTED));
                });
                ui.label(egui::RichText::new(CH_DESC[chan]).size(10.0).color(MUTED));
                ui.add_space(6.0);

                let drag = &mut ed.drag;
                let ch: &mut DynChannel = ed.all.channel_mut(chan);

                // ---- input rows: checkbox · name · 最小值 · 最大值 ----
                egui::Grid::new("dyn_src_grid").num_columns(4).spacing([12.0, 6.0]).show(ui, |ui| {
                    for s in 0..SRC_COUNT {
                        let mut on = ch.on[s];
                        if ui.checkbox(&mut on, "").on_hover_text("启用此控制源").changed() {
                            ch.on[s] = on;
                        }
                        ui.label(
                            egui::RichText::new(format!("{}  {}", SRC_GLYPHS[s], SRC_NAMES[s]))
                                .size(11.5)
                                .color(if ch.on[s] { TEXT } else { MUTED }),
                        );
                        ui.horizontal(|ui| {
                            ui.label(egui::RichText::new("最小值").size(10.0).color(if ch.on[s] { TEXT } else { MUTED }));
                            ui.add_enabled(
                                ch.on[s],
                                egui::Slider::new(&mut ch.min[s], 0.0..=1.0)
                                    .show_value(true)
                                    .clamp_to_range(true)
                                    .custom_formatter(|v, _| format!("{:.0}%", v * 100.0)),
                            )
                            .on_hover_text("输入最小时输出的百分比（CSP：笔刷尺寸 100、最小值 50 → 无笔压时尺寸 50）");
                        });
                        if SRC_HAS_MAX[s] {
                            ui.horizontal(|ui| {
                                ui.label(egui::RichText::new("最大值").size(10.0).color(if ch.on[s] { TEXT } else { MUTED }));
                                ui.add_enabled(
                                    ch.on[s],
                                    egui::Slider::new(&mut ch.max[s], 0.0..=SRC_MAX_LIMIT[s])
                                        .show_value(true)
                                        .clamp_to_range(true)
                                        .custom_formatter(|v, _| format!("{:.0}%", v * 100.0)),
                                )
                                .on_hover_text("输入最大时输出的百分比；倾斜 / 速度可超过 100%（CSP 中倾斜最大可让笔刷尺寸大于设定值）");
                            });
                        } else {
                            ui.label(egui::RichText::new("").size(10.0));
                        }
                        ui.end_row();
                    }
                });
                ui.add_space(4.0);
                ui.label(
                    egui::RichText::new("多个控制源同时勾选时，各源按乘积叠加。随机源在每个落点取新的随机值。")
                        .size(9.5)
                        .color(MUTED),
                );
                ui.add_space(6.0);
                ui.separator();

                // ---- the three response graphs ----
                ui.horizontal(|ui| {
                    for s in 0..3 {
                        ui.vertical(|ui| {
                            ui.label(
                                egui::RichText::new(format!("{}设置", SRC_NAMES[s]))
                                    .size(11.5)
                                    .strong()
                                    .color(if ch.on[s] { TEXT } else { MUTED }),
                            );
                            dyn_curve_graph(ui, s, &mut ch.curve[s], ch.on[s], drag, Vec2::new(230.0, 196.0));
                            ui.horizontal(|ui| {
                                if ui
                                    .add_enabled(ch.on[s], egui::Button::new(egui::RichText::new("还原直线").size(10.0)))
                                    .on_hover_text("将此曲线恢复为 (0%,0%) → (100%,100%) 的直线")
                                    .clicked()
                                {
                                    ch.curve[s] = Curve::linear();
                                }
                                if s == crate::dynamics::SRC_SPEED {
                                    if ui
                                        .add_enabled(ch.on[s], egui::Button::new(egui::RichText::new("左上→右下").size(10.0)))
                                        .on_hover_text("常用速度曲线：静止 100% → 高速 0%（越快越细 / 越淡）")
                                        .clicked()
                                    {
                                        ch.curve[s] = Curve::line(1.0, 0.0);
                                        if ch.min[s] < 0.05 {
                                            ch.min[s] = 0.35;
                                        }
                                    }
                                }
                                if s == crate::dynamics::SRC_TILT {
                                    if ui
                                        .add_enabled(ch.on[s], egui::Button::new(egui::RichText::new("水平→粗").size(10.0)))
                                        .on_hover_text("常用倾斜设置：水平 200% → 垂直 100%（笔越平越粗）；同时把最小/最大值设为 100% / 200%")
                                        .clicked()
                                    {
                                        ch.curve[s] = Curve::line(1.0, 0.0);
                                        ch.min[s] = 1.0;
                                        ch.max[s] = 2.0;
                                    }
                                }
                            });
                        });
                    }
                });
                ui.label(
                    egui::RichText::new("图表：点击空白添加控制点（最多 16 个）· 拖动移动 · 拖出图表外删除；端点固定在 0% / 100%。未勾选的输入为灰色，无法编辑。")
                        .size(9.5)
                        .color(MUTED),
                );
                ui.separator();
                ui.horizontal(|ui| {
                    if ui
                        .add(egui::Button::new(egui::RichText::new("确定").color(Color32::WHITE)).fill(ACCENT))
                        .clicked()
                    {
                        apply = true;
                    }
                    if ui.button("取消").clicked() {
                        cancel = true;
                    }
                    if ui
                        .button("全部还原为初始值")
                        .on_hover_text("清除此参数的所有控制源，恢复为无绑定（笔刷回到手动设置）")
                        .clicked()
                    {
                        *ch = DynChannel::default();
                        *drag = None;
                    }
                    ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                        ui.label(egui::RichText::new("CSP「影响源 / 动态设置」").size(9.5).color(MUTED));
                    });
                });
            });
        if apply {
            self.dyn_edit = Some(ed);
            self.apply_dyn_editor(ctx);
        } else if cancel || !open {
            self.dyn_edit = None;
            self.toast(ctx, "已取消控制源设置");
        } else {
            self.dyn_edit = Some(ed);
        }
    }

    fn win_stylus(&mut self, ctx: &egui::Context) {
        if !self.show_stylus {
            return;
        }
        let mut open = self.show_stylus;
        egui::Window::new("压感响应")
            .open(&mut open)
            .collapsible(false)
            .resizable(false)
            .default_size([320.0, 200.0])
            .show(ctx, |ui| {
                ui.set_width(310.0);
                let mut changed = false;
                changed |= ui.checkbox(&mut self.pressure_enabled, "启用压感").changed();
                ui.add_enabled_ui(self.pressure_enabled, |ui| {
                    changed |= ui.checkbox(&mut self.pressure_size, "压感控制大小").changed();
                    ui.horizontal(|ui| {
                        ui.label("最小大小");
                        changed |= ui.add(egui::Slider::new(&mut self.pressure_min_size, 0.05..=1.0)).changed();
                    });
                    changed |= ui.checkbox(&mut self.pressure_opacity, "压感控制不透明度").changed();
                    ui.horizontal(|ui| {
                        ui.label("最小不透明度");
                        changed |= ui.add(egui::Slider::new(&mut self.pressure_min_opacity, 0.05..=1.0)).changed();
                    });
                });
                ui.separator();
                ui.label(
                    egui::RichText::new("降低最小值可让数位笔对轻触更敏感；提高则线条更扎实、更稳定。可在首选项中用滑块测试。")
                        .size(10.0)
                        .color(MUTED),
                );
                if changed {
                    self.mark_settings_dirty();
                }
            });
        self.show_stylus = open;
    }

    // ---------------- About ----------------

    // ---------------- Rename dialog (layers / brushes) ----------------

    fn win_rename(&mut self, ctx: &egui::Context) {
        let Some(mut dlg) = self.rename_dialog.take() else { return };
        let mut done = false;
        let mut commit = false;
        egui::Window::new("重命名")
            .collapsible(false)
            .resizable(false)
            .anchor(Align2::CENTER_CENTER, [0.0, 0.0])
            .show(ctx, |ui| {
                ui.set_width(260.0);
                let what = match dlg.kind {
                    crate::app::RenameKind::Layer(_) => "图层名称",
                    crate::app::RenameKind::Brush(_) => "画笔预设名称",
                };
                ui.label(egui::RichText::new(what).size(11.0).color(MUTED));
                let resp = ui.add(egui::TextEdit::singleline(&mut dlg.text).desired_width(240.0));
                resp.request_focus();
                if dlg.select_all {
                    let len = dlg.text.chars().count();
                    if let Some(mut state) = egui::TextEdit::load_state(ui.ctx(), resp.id) {
                        state.cursor.set_char_range(Some(egui::text::CCursorRange::two(
                            egui::text::CCursor::new(0),
                            egui::text::CCursor::new(len),
                        )));
                        state.store(ui.ctx(), resp.id);
                    }
                    dlg.select_all = false;
                }
                if ui.input(|i| i.key_pressed(egui::Key::Enter)) {
                    commit = true;
                }
                if ui.input(|i| i.key_pressed(egui::Key::Escape)) {
                    done = true;
                }
                ui.add_space(4.0);
                ui.horizontal(|ui| {
                    if ui.add(egui::Button::new(egui::RichText::new("重命名").color(Color32::WHITE)).fill(ACCENT)).clicked() {
                        commit = true;
                    }
                    if ui.button("取消").clicked() {
                        done = true;
                    }
                });
            });
        if commit && !dlg.text.trim().is_empty() {
            self.commit_rename(dlg.kind, dlg.text.clone());
            done = true;
        }
        if !done {
            self.rename_dialog = Some(dlg);
        }
    }

    fn win_about(&mut self, ctx: &egui::Context) {
        let mut open = self.show_about;
        egui::Window::new("关于 Sketchcraft").open(&mut open).resizable(false).collapsible(false).show(ctx, |ui| {
            ui.vertical_centered(|ui| {
                ui.add_space(6.0);
                ui.label(egui::RichText::new("Sketchcraft").size(30.0).strong().color(Color32::from_rgb(0x22, 0x2A, 0x33)));
                ui.label(egui::RichText::new("版本 0.1.0 · 纯 Rust + egui").size(12.0).color(MUTED));
                ui.add_space(8.0);
                ui.label(
                    egui::RichText::new("一款独立实现的桌面绘画应用：印章式笔刷引擎、图层与混合模式、选区、形状、渐变、色彩工具及 Lagoon 环形菜单 —— 全部从头编写。")
                        .size(12.0)
                        .color(TEXT),
                );
                ui.add_space(6.0);
                ui.label(egui::RichText::new("与 Sketchbook, Inc. 或 Autodesk 无关联、未获其认可，亦非衍生作品；未使用原软件的任何代码、资源、图标或商标。").size(10.5).color(MUTED));
                ui.add_space(8.0);
                ui.label(egui::RichText::new("构建所用技术：eframe/egui · image · fontdue · serde · DejaVu Sans（Bitstream Vera 许可）· Droid Sans Fallback（Apache 2.0 许可）").size(10.5).color(MUTED));
                ui.add_space(6.0);
                if ui.button("关闭").clicked() {
                    self.show_about = false;
                }
            });
        });
        if !open {
            self.show_about = false;
        }
    }

    // ---------------- Quick Guide ----------------

    fn win_guide(&mut self, ctx: &egui::Context) {
        let mut open = self.show_guide;
        egui::Window::new("快速指南").open(&mut open).default_size([420.0, 420.0]).resizable(true).show(ctx, |ui| {
            let text = [
                ("绘画", "从左侧画笔面板或画笔库中选择画笔，在画布上拖动即可绘画。按住 Shift 拖动可画直线；[ 和 ] 调整画笔大小。"),
                ("图层", "右侧图层面板按“上层在前”列出图层。可以新建、复制、调整顺序、向下合并或删除；可为每个图层设置混合模式与不透明度，并切换可见性与锁定。"),
                ("选区", "矩形选框、椭圆选框、套索或魔棒可建立选区。按住 Shift 拖动（或点击魔棒）为加选，按住 Alt 为减选。绘画和填充只作用于选区内。Ctrl+A 全选，Ctrl+Shift+I 反选，Del 清除选区内的像素，“编辑 > 用前景色填充选区”以前景色填充，Ctrl+D 取消选择。"),
                ("形状与渐变", "直线、矩形和椭圆会以前景色拖出轮廓；渐变从前景色拖向透明（按住 Alt 则从前景色渐变到背景色）。"),
                ("颜色", "点击圆形颜色圆盘（左上角）或工具栏中的色块可打开颜色编辑器：HSV 色板、色相条、RGB/HEX、配色方案、调色板与最近使用的颜色。"),
                ("Lagoon 菜单", "点击左下角的深色圆盘或右键点击画布，可打开环形 Lagoon 菜单：撤销、重做、画笔、颜色、图层、适合窗口、保存 PNG 与首选项。"),
                ("文件", "“文件 > 保存”会把所有图层写入 .skcraft 项目文件；导出 PNG 会将图像拼合输出；导入图像会把图片作为新文档打开。"),
                ("视图", "滚动滚轮以光标为中心缩放；空格 + 拖动或中键拖动平移。Ctrl+0 适合窗口，Ctrl+Alt+0 为实际大小（100%），9 / 0 使视图左旋 / 右旋。"),
                ("展开式圆盘环", "右键按住圆盘（或长按 Lagoon 菜单图标）可打开 8 格环形面板：标尺、椭圆、图层、X / Y 对称、实际大小、缩放/旋转/移动画布、适合窗口。拖到某一格松开即可执行。"),
                ("标记菜单", "长按任意 Lagoon 图标可打开对应的环形标记菜单（适合窗口 / 旋转 / 全屏、画笔、颜色、工具、图层）。长按图层面板中的图层行可打开图层菜单。"),
                ("导航圆盘", "按住空格（或在圆盘环中选择“缩放 / 旋转 / 移动画布”）可显示导航圆盘：拖动蓝色中心缩放，拖动外环平移，拖动底部旋钮旋转；点击 × 可关闭固定显示的导航圆盘。"),
                ("参考线与对称", "R 切换直尺参考线，E 切换椭圆参考线 —— 拖动参考线上的手柄调整位置，手绘笔触会吸附到参考线边缘。X 上下镜像，Y 左右镜像；“图像 > 对称”还提供径向对称（四向）。"),
                ("触控手势", "双指：拖动 = 平移，捏合 = 缩放，旋转 = 旋转画布，双击 = 适合窗口。三指：轻点 = 撤销，双击 = 全屏，左右滑 = 撤销 / 重做，上滑 = 颜色编辑器，下滑 = 画笔库。单指可绘画（在“首选项 > 触控与手势”中开启笔模式后禁用单指绘画）。"),
            ];
            for (title, body) in text {
                ui.label(egui::RichText::new(title).size(13.0).strong().color(TEXT));
                ui.label(egui::RichText::new(body).size(11.5).color(MUTED));
                ui.add_space(6.0);
            }
        });
        if !open {
            self.show_guide = false;
        }
    }

    // ---------------- File dialog ----------------

    fn win_dialog(&mut self, ctx: &egui::Context) {
        if self.dialog.is_none() {
            return;
        }
        let kind = self.dialog.as_ref().unwrap().kind;
        let title = match kind {
            DialogKind::OpenProject => "打开项目 (.skcraft)",
            DialogKind::OpenImage => "导入图像（PNG / JPEG / TIFF）",
            DialogKind::SaveProject => "项目另存为 (.skcraft)",
            DialogKind::ExportPng => "导出 PNG",
            DialogKind::ExportTiff => "导出 TIFF",
            DialogKind::OpenBrushes => "导入画笔（.abr / .sut / .skbrushes / .gbr / 笔尖 .bmp .png）",
        };
        let mut open = true;
        let mut cancel = false;
        let mut confirm = false;
        let mut entered_dir: Option<String> = None;
        let mut picked_file: Option<String> = None;
        egui::Window::new(title)
            .open(&mut open)
            .default_size([520.0, 420.0])
            .resizable(true)
            .collapsible(false)
            .show(ctx, |ui| {
                let dlg = self.dialog.as_mut().unwrap();
                ui.horizontal(|ui| {
                    ui.label(egui::RichText::new("文件夹：").size(11.0).color(MUTED));
                    ui.label(egui::RichText::new(dlg.dir.display().to_string()).size(11.0).monospace());
                    if dlg.dir.parent().is_some() && ui.small_button("⬆ 上级目录").clicked() {
                        if let Some(p) = dlg.dir.parent() {
                            dlg.dir = p.to_path_buf();
                            dlg.refresh();
                        }
                    }
                });
                ui.separator();
                egui::ScrollArea::vertical().max_height(250.0).show(ui, |ui| {
                    for (name, is_dir) in &dlg.entries {
                        let label = if *is_dir { format!("📁 {name}") } else { format!("   {name}") };
                        if ui.selectable_label(false, label).clicked() {
                            if *is_dir {
                                entered_dir = Some(name.clone());
                            } else {
                                picked_file = Some(name.clone());
                            }
                        }
                    }
                });
                ui.separator();
                ui.horizontal(|ui| {
                    ui.label("名称：");
                    ui.add(egui::TextEdit::singleline(&mut dlg.name).desired_width(360.0));
                });
                if !dlg.error.is_empty() {
                    ui.label(egui::RichText::new(&dlg.error).size(11.0).color(Color32::from_rgb(200, 60, 50)));
                }
                ui.horizontal(|ui| {
                    let ok_label = match kind {
                        DialogKind::OpenProject | DialogKind::OpenImage => "打开",
                        DialogKind::OpenBrushes => "导入",
                        DialogKind::SaveProject | DialogKind::ExportPng | DialogKind::ExportTiff => "保存",
                    };
                    if ui.button(ok_label).clicked() {
                        confirm = true;
                    }
                    if ui.button("取消").clicked() {
                        cancel = true;
                    }
                });
            });
        if let Some(name) = entered_dir {
            if let Some(dlg) = self.dialog.as_mut() {
                dlg.dir = dlg.dir.join(name);
                dlg.refresh();
            }
        }
        if let Some(name) = picked_file {
            if let Some(dlg) = self.dialog.as_mut() {
                dlg.name = name;
            }
        }
        if cancel || !open {
            self.dialog = None;
            return;
        }
        if confirm {
            let (dir, name, kind) = {
                let dlg = self.dialog.as_ref().unwrap();
                (dlg.dir.clone(), dlg.name.trim().to_string(), dlg.kind)
            };
            if name.is_empty() {
                if let Some(d) = self.dialog.as_mut() {
                    d.error = "请输入文件名".to_string();
                }
                return;
            }
            let mut path = dir.join(&name);
            match kind {
                DialogKind::ExportPng => {
                    if path.extension().is_none() {
                        path.set_extension("png");
                    }
                    if self.export_png_path(ctx, &path) {
                        self.dialog = None;
                    }
                }
                DialogKind::ExportTiff => {
                    if path.extension().is_none() {
                        path.set_extension("tiff");
                    }
                    if self.export_tiff_path(ctx, &path) {
                        self.dialog = None;
                    }
                }
                DialogKind::SaveProject => {
                    if path.extension().map(|e| e != "skcraft").unwrap_or(true) {
                        path.set_extension("skcraft");
                    }
                    if self.save_project_path(ctx, &path) {
                        self.dialog = None;
                    }
                }
                DialogKind::OpenProject => {
                    if self.open_project_path(ctx, &path) {
                        self.dialog = None;
                    } else if let Some(d) = self.dialog.as_mut() {
                        d.error = "无法打开该项目文件".to_string();
                    }
                }
                DialogKind::OpenBrushes => {
                    if self.import_brushes_path(ctx, &path) {
                        self.dialog = None;
                    } else if let Some(d) = self.dialog.as_mut() {
                        d.error = "无法导入该画笔包".to_string();
                    }
                }
                DialogKind::OpenImage => match io::import_image(&path) {
                    Ok(doc) => {
                        self.doc = doc;
                        self.history.clear();
                        self.selection = None;
                        self.crop_rect = None;
                        self.resize_buffers();
                        self.view_ready = false;
                        self.toast(ctx, format!("已导入 {}", path.display()));
                        self.dialog = None;
                    }
                    Err(e) => {
                        if let Some(d) = self.dialog.as_mut() {
                            d.error = e;
                        }
                    }
                },
            }
        }
    }

    // ---------------- Text tool dialog ----------------

    fn win_text(&mut self, ctx: &egui::Context) {
        if self.text_draft.is_none() {
            return;
        }
        let mut place = false;
        let mut cancel = false;
        let mut focused = false;
        egui::Window::new("添加文字")
            .resizable(false)
            .collapsible(false)
            .default_pos([320.0, 200.0])
            .show(ctx, |ui| {
                let draft: &mut TextDraft = self.text_draft.as_mut().unwrap();
                ui.label("文本");
                let resp = ui.add(egui::TextEdit::singleline(&mut draft.text).desired_width(280.0).hint_text("在此输入…"));
                if !focused {
                    resp.request_focus();
                    focused = true;
                }
                ui.horizontal(|ui| {
                    ui.label("大小");
                    ui.add(egui::Slider::new(&mut draft.size, 8.0..=240.0).logarithmic(true));
                    ui.checkbox(&mut draft.bold, "粗体");
                });
                ui.horizontal(|ui| {
                    if ui.button("放置").clicked() {
                        place = true;
                    }
                    if ui.button("取消").clicked() {
                        cancel = true;
                    }
                });
            });
        if place {
            if let Some(d) = self.text_draft.take() {
                if !d.text.trim().is_empty() {
                    self.place_text(ctx, &d);
                } else {
                    self.text_draft = None;
                }
            }
        } else if cancel {
            self.text_draft = None;
        }
    }
}

// Keep these imports referenced for clarity in this module.
#[allow(dead_code)]
fn _unused_ui(_: fn(&mut Ui)) {
    let _ = PANEL_LIGHT;
}
