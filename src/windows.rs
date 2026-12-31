//! Floating windows: Brush Library, Color Editor, Custom Colors, Preferences, About, Quick Guide,
//! the file dialog and the Text tool dialog.

use crate::app::{hsv_to_rgb, rgb_to_hsv, DialogKind, SketchApp, TextDraft};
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

impl SketchApp {
    pub fn ui_windows(&mut self, ctx: &egui::Context) {
        self.win_recover(ctx);
        self.win_brush_palette(ctx);
        self.win_layer_editor(ctx);
        self.win_brush_library(ctx);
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
        egui::Window::new("Recover Unsaved Work")
            .anchor(Align2::CENTER_CENTER, [0.0, 0.0])
            .resizable(false)
            .collapsible(false)
            .title_bar(false)
            .show(ctx, |ui| {
                ui.set_width(380.0);
                ui.add_space(4.0);
                ui.label(egui::RichText::new("Unsaved work found").size(16.0).strong().color(TEXT));
                ui.add_space(4.0);
                ui.label(
                    egui::RichText::new("Sketchcraft closed or crashed before the last project was saved. Restore the autosaved painting?")
                        .size(12.0)
                        .color(TEXT),
                );
                ui.add_space(2.0);
                ui.label(egui::RichText::new(path.display().to_string()).size(10.0).color(MUTED));
                ui.add_space(8.0);
                ui.horizontal(|ui| {
                    if ui
                        .add(egui::Button::new(egui::RichText::new("Restore").color(Color32::WHITE)).fill(ACCENT))
                        .clicked()
                    {
                        restore = true;
                    }
                    if ui.button("Discard").clicked() {
                        discard = true;
                    }
                });
            });
        if restore {
            self.restore_autosave(ctx, &path);
        } else if discard {
            crate::store::clear_autosave();
            self.recover_prompt = None;
            self.toast(ctx, "Autosave discarded");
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
        let mut open = true;
        let default = self.layer_editor_pos.unwrap_or_else(|| {
            let c = self.last_canvas;
            Pos2::new((c.right() - 252.0).max(c.left() + 8.0), c.top() + 124.0)
        });
        let mut win = egui::Window::new("Layer Editor").open(&mut open);
        if self.layer_editor_force_pos {
            win = win.current_pos(default);
            self.layer_editor_force_pos = false;
        }
        let resp = win
            .default_size([238.0, 430.0])
            .min_width(220.0)
            .resizable(true)
            .collapsible(false)
            .show(ctx, |ui| self.ui_layers_panel(ui, ctx));
        if let Some(r) = resp {
            let rect = r.response.rect;
            self.layers_rect = rect;
            if self.layer_editor_pos.map_or(true, |q| (q - rect.min).length() > 0.5) {
                self.layer_editor_pos = Some(rect.min);
                self.mark_settings_dirty();
            }
        } else {
            self.layers_rect = Rect::NOTHING;
        }
        if !open {
            self.show_layers = false;
            self.layers_rect = Rect::NOTHING;
        }
    }

    // ---------------- Brush Library ----------------

    fn win_brush_library(&mut self, ctx: &egui::Context) {
        let mut open = self.show_brush_library;
        let default = self.brush_library_pos.unwrap_or_else(|| {
            let c = self.last_canvas;
            Pos2::new((c.center().x - 380.0).max(c.left() + 30.0), c.top() + 70.0)
        });
        let mut win = egui::Window::new("Brush Library").open(&mut open);
        if self.brush_library_force_pos {
            win = win.current_pos(default);
            self.brush_library_force_pos = false;
        }
        let resp = win
            .default_size([760.0, 600.0])
            .min_width(560.0)
            .resizable(true)
            .show(ctx, |ui| {
                ui.horizontal(|ui| {
                    for (gi, g) in crate::brush::preset_groups().iter().enumerate() {
                        if ui.selectable_label(self.lib_group == gi, *g).clicked() {
                            self.lib_group = gi;
                        }
                    }
                    ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                        if ui.button("Import .skbrushes…").on_hover_text("Load a brush pack archive").clicked() {
                            self.dialog = Some(self.make_dialog_now(DialogKind::OpenBrushes));
                        }
                    });
                });
                ui.separator();
                let group = crate::brush::preset_groups()[self.lib_group.min(crate::brush::preset_groups().len() - 1)];
                let mut lib_action: Option<(usize, u8)> = None;
                ui.horizontal_top(|ui| {
                    // left: preset list in this group
                    ui.vertical(|ui| {
                        ui.set_width(250.0);
                        egui::ScrollArea::vertical().max_height(370.0).show(ui, |ui| {
                            for i in 0..self.presets.len() {
                                if self.presets[i].group != group {
                                    continue;
                                }
                                let selected = self.brush_idx == i && self.tool == Tool::Brush;
                                let (rect, resp) = ui.allocate_exact_size(Vec2::new(240.0, 44.0), Sense::click());
                                let p = ui.painter().clone();
                                let bg = if selected {
                                    Color32::from_rgb(0xD3, 0xE6, 0xF8)
                                } else if resp.hovered() {
                                    Color32::from_rgb(0xEF, 0xF2, 0xF5)
                                } else {
                                    Color32::from_rgb(0xFA, 0xFA, 0xFB)
                                };
                                p.rect_filled(rect, 4, bg);
                                p.rect_stroke(rect, 4, Stroke::new(if selected { 1.6 } else { 1.0 }, if selected { ACCENT } else { BORDER }), StrokeKind::Inside);
                                if let Some(tex) = self.preview_tex.get(&i) {
                                    let tr = Rect::from_min_size(rect.min + Vec2::new(6.0, 5.0), Vec2::new(56.0, 34.0));
                                    p.image(tex.id(), tr, Rect::from_min_max(Pos2::new(0.0, 0.0), Pos2::new(1.0, 1.0)), Color32::WHITE);
                                }
                                p.text(
                                    rect.min + Vec2::new(70.0, 14.0),
                                    Align2::LEFT_CENTER,
                                    &self.presets[i].name,
                                    FontId::proportional(13.0),
                                    TEXT,
                                );
                                if resp.clicked() {
                                    self.brush_idx = i;
                                    self.tool = Tool::Brush;
                                    self.crop_rect = None;
                                }
                                resp.context_menu(|ui| {
                                    ui.label(egui::RichText::new(&self.presets[i].name).size(11.0).strong().color(TEXT));
                                    ui.separator();
                                    if ui.button("Select Brush").clicked() {
                                        lib_action = Some((i, 0));
                                        ui.close();
                                    }
                                    if ui.button("Edit Properties (sliders)").clicked() {
                                        lib_action = Some((i, 1));
                                        ui.close();
                                    }
                                    ui.separator();
                                    if ui.button("Duplicate").clicked() {
                                        lib_action = Some((i, 2));
                                        ui.close();
                                    }
                                    if ui.button("Rename…").clicked() {
                                        lib_action = Some((i, 3));
                                        ui.close();
                                    }
                                    if ui.add_enabled(self.presets.len() > 1, egui::Button::new("Delete")).clicked() {
                                        lib_action = Some((i, 4));
                                        ui.close();
                                    }
                                    ui.separator();
                                    if ui.add_enabled(self.presets[i].builtin, egui::Button::new("Reset to Default")).clicked() {
                                        lib_action = Some((i, 5));
                                        ui.close();
                                    }
                                });
                            }
                        });
                    });
                    ui.separator();
                    // right: parameters of the current preset
                    ui.vertical(|ui| {
                        ui.set_min_width(360.0);
                        let idx = self.brush_idx.min(self.presets.len() - 1);
                        let name = self.presets[idx].name.clone();
                        ui.horizontal(|ui| {
                            ui.label(egui::RichText::new(&name).size(15.0).strong().color(TEXT));
                            ui.label(egui::RichText::new(format!("· {}", self.presets[idx].group)).size(11.0).color(MUTED));
                        });
                        let mut big_preview = None;
                        if let Some(tex) = self.preview_tex.get(&idx) {
                            big_preview = Some(tex.id());
                        }
                        if let Some(id) = big_preview {
                            let (rect, _) = ui.allocate_exact_size(Vec2::new(340.0, 74.0), Sense::hover());
                            let p = ui.painter().clone();
                            p.rect_filled(rect, 4, Color32::WHITE);
                            p.image(id, rect.shrink(4.0), Rect::from_min_max(Pos2::new(0.0, 0.0), Pos2::new(1.0, 1.0)), Color32::WHITE);
                            p.rect_stroke(rect, 4, Stroke::new(1.0, BORDER), StrokeKind::Inside);
                        }
                        ui.add_space(4.0);
                        let mut changed = false;
                        let params: &mut BrushParams = &mut self.presets[idx].params;
                        egui::ScrollArea::vertical().id_salt("brush_params_scroll").max_height(330.0).show(ui, |ui| {
                            egui::Grid::new("brush_params").num_columns(2).spacing([12.0, 6.0]).show(ui, |ui| {
                                let mut sz = params.size;
                                ui.label("Size (px)");
                                if ui.add(egui::Slider::new(&mut sz, 1.0..=300.0).logarithmic(true)).changed() {
                                    params.size = sz;
                                    changed = true;
                                }
                                ui.end_row();
                                let mut v = params.opacity;
                                ui.label("Opacity");
                                if ui.add(egui::Slider::new(&mut v, 0.01..=1.0)).changed() {
                                    params.opacity = v;
                                    changed = true;
                                }
                                ui.end_row();
                                let mut v = params.flow;
                                ui.label("Flow");
                                if ui.add(egui::Slider::new(&mut v, 0.01..=1.0)).changed() {
                                    params.flow = v;
                                    changed = true;
                                }
                                ui.end_row();
                                let mut v = params.hardness;
                                ui.label("Hardness");
                                if ui.add(egui::Slider::new(&mut v, 0.0..=1.0)).changed() {
                                    params.hardness = v;
                                    changed = true;
                                }
                                ui.end_row();
                                let mut v = params.spacing;
                                ui.label("Spacing");
                                if ui.add(egui::Slider::new(&mut v, 0.02..=0.8).logarithmic(true)).changed() {
                                    params.spacing = v;
                                    changed = true;
                                }
                                ui.end_row();
                                let mut v = params.roundness;
                                ui.label("Roundness");
                                if ui.add(egui::Slider::new(&mut v, 0.08..=1.0)).changed() {
                                    params.roundness = v;
                                    changed = true;
                                }
                                ui.end_row();
                                let mut v = params.angle;
                                ui.label("Angle (°)");
                                if ui.add(egui::Slider::new(&mut v, -90.0..=90.0)).changed() {
                                    params.angle = v;
                                    changed = true;
                                }
                                ui.end_row();
                                let mut v = params.size_jitter;
                                ui.label("Size jitter");
                                if ui.add(egui::Slider::new(&mut v, 0.0..=1.0)).changed() {
                                    params.size_jitter = v;
                                    changed = true;
                                }
                                ui.end_row();
                                let mut v = params.flow_jitter;
                                ui.label("Flow jitter");
                                if ui.add(egui::Slider::new(&mut v, 0.0..=1.0)).changed() {
                                    params.flow_jitter = v;
                                    changed = true;
                                }
                                ui.end_row();
                                let mut v = params.angle_jitter;
                                ui.label("Angle jitter");
                                if ui.add(egui::Slider::new(&mut v, 0.0..=1.0)).changed() {
                                    params.angle_jitter = v;
                                    changed = true;
                                }
                                ui.end_row();
                                let mut v = params.grain;
                                ui.label("Grain");
                                if ui.add(egui::Slider::new(&mut v, 0.0..=1.0)).changed() {
                                    params.grain = v;
                                    changed = true;
                                }
                                ui.end_row();
                                let mut v = params.grain_scale;
                                ui.label("Grain scale");
                                if ui.add(egui::Slider::new(&mut v, 0.4..=8.0)).changed() {
                                    params.grain_scale = v;
                                    changed = true;
                                }
                                ui.end_row();
                                let mut v = params.scatter;
                                ui.label("Scatter");
                                if ui.add(egui::Slider::new(&mut v, 0.0..=1.0)).changed() {
                                    params.scatter = v;
                                    changed = true;
                                }
                                ui.end_row();
                                let mut v = params.stabilizer;
                                ui.label("Stabilizer");
                                if ui.add(egui::Slider::new(&mut v, 0.0..=0.95)).changed() {
                                    params.stabilizer = v;
                                    changed = true;
                                }
                                ui.end_row();
                                if params.blend == crate::brush::DabBlend::Smudge {
                                    let mut v = params.smear;
                                    ui.label("Smudge strength");
                                    if ui.add(egui::Slider::new(&mut v, 0.05..=1.0)).changed() {
                                        params.smear = v;
                                        changed = true;
                                    }
                                    ui.end_row();
                                }
                            });
                        });
                        if changed {
                            self.presets[idx].params = self.presets[idx].params.clone().clamped();
                            self.refresh_preview(ctx, idx);
                        }
                        ui.add_space(4.0);
                        ui.horizontal(|ui| {
                            if ui.button("Reset to Defaults").clicked() {
                                let defaults = crate::brush::default_presets();
                                if let Some(d) = defaults.into_iter().find(|d| d.name == name) {
                                    self.presets[idx].params = d.params;
                                    self.refresh_preview(ctx, idx);
                                }
                            }
                            if ui.button("Use Brush").clicked() {
                                self.tool = Tool::Brush;
                            }
                            if ui.button("Close").clicked() {
                                self.show_brush_library = false;
                            }
                        });
                    });
                });
                if let Some((i, k)) = lib_action {
                    self.apply_brush_palette_action(ctx, i, k);
                }
            });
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

    // ---------------- Color Editor ----------------

    fn win_color_editor(&mut self, ctx: &egui::Context) {
        let mut open = self.show_color_editor;
        let default = self.color_editor_pos.unwrap_or_else(|| {
            let c = self.last_canvas;
            Pos2::new((c.right() - 316.0).max(c.left() + 8.0), c.top() + 62.0)
        });
        let mut win = egui::Window::new("Color Editor").open(&mut open);
        if self.color_editor_force_pos {
            win = win.current_pos(default);
            self.color_editor_force_pos = false;
        }
        let ce_resp = win
            .default_size([300.0, 520.0])
            .resizable(true)
            .show(ctx, |ui| {
            // --- SV square ---
            let size = 220.0f32;
            let (rect, resp) = ui.allocate_exact_size(Vec2::new(size, size), Sense::click_and_drag());
            let pure: [u8; 3] = hsv_to_rgb(self.hue, 1.0, 1.0);
            let mut mesh = egui::Mesh::default();
            mesh.colored_vertex(rect.left_top(), Color32::WHITE);
            mesh.colored_vertex(rect.right_top(), Color32::from_rgb(pure[0], pure[1], pure[2]));
            mesh.colored_vertex(rect.left_bottom(), Color32::BLACK);
            mesh.colored_vertex(rect.right_bottom(), Color32::BLACK);
            mesh.add_triangle(0, 1, 2);
            mesh.add_triangle(2, 1, 3);
            ui.painter().add(egui::Shape::mesh(mesh));
            ui.painter().rect_stroke(rect, 0, Stroke::new(1.0, BORDER), StrokeKind::Inside);
            if resp.clicked() || resp.dragged() {
                if let Some(pos) = resp.interact_pointer_pos() {
                    self.sat = ((pos.x - rect.left()) / rect.width()).clamp(0.0, 1.0);
                    self.val = 1.0 - ((pos.y - rect.top()) / rect.height()).clamp(0.0, 1.0);
                    let rgb = hsv_to_rgb(self.hue, self.sat, self.val);
                    self.fg = rgb;
                    self.color_history.retain(|c| *c != rgb);
                    if self.color_history.len() >= 1 {
                        self.color_history[0] = rgb;
                    } else {
                        self.color_history = vec![rgb];
                    }
                }
            }
            // marker
            let mx = rect.left() + self.sat * rect.width();
            let my = rect.top() + (1.0 - self.val) * rect.height();
            ui.painter().circle_stroke(Pos2::new(mx, my), 6.0, Stroke::new(1.6, Color32::WHITE));
            ui.painter().circle_stroke(Pos2::new(mx, my), 7.2, Stroke::new(1.0, Color32::BLACK));

            // --- Hue bar ---
            ui.add_space(6.0);
            let (hrect, hresp) = ui.allocate_exact_size(Vec2::new(size, 18.0), Sense::click_and_drag());
            let mut hmesh = egui::Mesh::default();
            let segs = 24;
            for i in 0..segs {
                let t0 = i as f32 / segs as f32;
                let t1 = (i + 1) as f32 / segs as f32;
                let c0 = hsv_to_rgb(t0, 1.0, 1.0);
                let c1 = hsv_to_rgb(t1, 1.0, 1.0);
                let x0 = hrect.left() + t0 * hrect.width();
                let x1 = hrect.left() + t1 * hrect.width();
                hmesh.colored_vertex(Pos2::new(x0, hrect.top()), Color32::from_rgb(c0[0], c0[1], c0[2]));
                hmesh.colored_vertex(Pos2::new(x1, hrect.top()), Color32::from_rgb(c1[0], c1[1], c1[2]));
                hmesh.colored_vertex(Pos2::new(x0, hrect.bottom()), Color32::from_rgb(c0[0], c0[1], c0[2]));
                hmesh.colored_vertex(Pos2::new(x1, hrect.bottom()), Color32::from_rgb(c1[0], c1[1], c1[2]));
                let b = i as u32 * 4;
                hmesh.add_triangle(b, b + 1, b + 2);
                hmesh.add_triangle(b + 2, b + 1, b + 3);
            }
            ui.painter().add(egui::Shape::mesh(hmesh));
            ui.painter().rect_stroke(hrect, 2, Stroke::new(1.0, BORDER), StrokeKind::Inside);
            if hresp.clicked() || hresp.dragged() {
                if let Some(pos) = hresp.interact_pointer_pos() {
                    self.hue = ((pos.x - hrect.left()) / hrect.width()).clamp(0.0, 1.0);
                    let rgb = hsv_to_rgb(self.hue, self.sat.max(0.05), self.val.max(0.05));
                    self.sat = self.sat.max(0.05);
                    self.val = self.val.max(0.05);
                    self.fg = rgb;
                }
            }
            let hx = hrect.left() + self.hue * hrect.width();
            ui.painter().rect_stroke(
                Rect::from_center_size(Pos2::new(hx, hrect.center().y), Vec2::new(5.0, hrect.height() + 4.0)),
                2,
                Stroke::new(1.6, Color32::WHITE),
                StrokeKind::Middle,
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
            ui.label(egui::RichText::new("Color harmonies").size(11.0).color(MUTED).strong());
            let h = self.hue;
            let s = self.sat.max(0.25);
            let v = self.val.max(0.35);
            let row_defs: Vec<(&str, Vec<[u8; 3]>)> = vec![
                ("Complementary", vec![hsv_to_rgb(h, s, v), hsv_to_rgb(h + 0.5, s, v)]),
                ("Analogous", vec![hsv_to_rgb(h - 0.083, s, v), hsv_to_rgb(h, s, v), hsv_to_rgb(h + 0.083, s, v)]),
                ("Triadic", vec![hsv_to_rgb(h, s, v), hsv_to_rgb(h + 1.0 / 3.0, s, v), hsv_to_rgb(h + 2.0 / 3.0, s, v)]),
                ("Split Comp.", vec![hsv_to_rgb(h, s, v), hsv_to_rgb(h + 0.42, s, v), hsv_to_rgb(h + 0.58, s, v)]),
                ("Tetradic", vec![hsv_to_rgb(h, s, v), hsv_to_rgb(h + 0.25, s, v), hsv_to_rgb(h + 0.5, s, v), hsv_to_rgb(h + 0.75, s, v)]),
                ("Grayscale", vec![hsv_to_rgb(h, 0.0, 0.95), hsv_to_rgb(h, 0.0, 0.7), hsv_to_rgb(h, 0.0, 0.45), hsv_to_rgb(h, 0.0, 0.2)]),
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
                ui.label(egui::RichText::new("Palette").size(11.0).color(MUTED).strong());
                if ui.small_button("+ Add current").clicked() {
                    if !self.palette.contains(&self.fg) {
                        self.palette.push(self.fg);
                    }
                }
                if ui.small_button("Custom Colors…").clicked() {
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
                ui.label(egui::RichText::new("Recent").size(11.0).color(MUTED).strong());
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
                if ui.button("Set Background = Current").clicked() {
                    self.bg = self.fg;
                }
                if ui.button("Swap FG / BG").clicked() {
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
        let mut win = egui::Window::new("Custom Colors").open(&mut open);
        if self.custom_colors_force_pos {
            win = win.current_pos(default);
            self.custom_colors_force_pos = false;
        }
        let cc_resp = win
            .default_size([280.0, 260.0])
            .resizable(false)
            .show(ctx, |ui| {
            ui.label(egui::RichText::new("Click a swatch to paint with it. Right-click removes it.").size(11.0).color(MUTED));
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
                if ui.button("+ Add Current Colour").clicked() {
                    if !self.palette.contains(&self.fg) {
                        self.palette.push(self.fg);
                    }
                }
                if ui.button("Clear to Defaults").clicked() {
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
        egui::Window::new("Preferences").open(&mut open).default_size([430.0, 620.0]).resizable(false).show(ctx, |ui| {
            egui::ScrollArea::vertical().max_height(560.0).auto_shrink([false, false]).show(ui, |ui| {
            ui.label(egui::RichText::new("Tools").size(12.0).strong().color(TEXT));
            ui.add_space(2.0);
            ui.horizontal(|ui| {
                ui.label("Flood fill / Magic Wand tolerance");
                ui.add(egui::Slider::new(&mut self.tolerance, 0..=255));
            });
            ui.checkbox(&mut self.show_brush_cursor, "Show brush outline");
            ui.horizontal(|ui| {
                ui.label("Brush outline");
                let prev = self.outline_mode;
                egui::ComboBox::from_id_salt("outline_mode")
                    .selected_text(match self.outline_mode {
                        0 => "Auto (hide while painting)",
                        1 => "Always",
                        _ => "Off",
                    })
                    .show_ui(ui, |ui| {
                        ui.selectable_value(&mut self.outline_mode, 0, "Auto (hide while painting)");
                        ui.selectable_value(&mut self.outline_mode, 1, "Always");
                        ui.selectable_value(&mut self.outline_mode, 2, "Off");
                    });
                if prev != self.outline_mode {
                    self.show_brush_cursor = self.outline_mode != 2;
                    self.mark_settings_dirty();
                }
            });
            if ui.checkbox(&mut self.brush_crosshair, "Brush crosshair").changed() {
                self.mark_settings_dirty();
            }
            if ui.checkbox(&mut self.brush_stamp, "Brush stamp (show tip preview at cursor)").changed() {
                self.mark_settings_dirty();
            }
            ui.checkbox(&mut (self.sym_mode == 1), "Vertical symmetry (Y)");
            if ui.checkbox(&mut (self.sym_mode == 2), "Horizontal symmetry (X)").clicked() {
                self.toggle_sym(2);
            }
            ui.checkbox(&mut self.autosave_enabled, "Autosave every 15 s while there are unsaved changes");
            if let Some(p) = crate::store::autosave_path() {
                ui.label(egui::RichText::new(format!("Autosave: {}", p.display())).size(10.0).color(MUTED));
            }
            ui.separator();
            ui.label(egui::RichText::new("Canvas").size(12.0).strong().color(TEXT));
            ui.add_space(2.0);
            ui.horizontal(|ui| {
                if ui.button("New 1280 × 800").clicked() {
                    self.new_document(1280, 800);
                }
                if ui.button("New 1600 × 1000").clicked() {
                    self.new_document(1600, 1000);
                }
                if ui.button("New 800 × 800").clicked() {
                    self.new_document(800, 800);
                }
            });
            ui.separator();
            ui.label(egui::RichText::new("Tablet & Pressure").size(12.0).strong().color(TEXT));
            ui.add_space(2.0);
            let mut pchanged = false;
            pchanged |= ui.checkbox(&mut self.pressure_enabled, "Enable pen pressure sensitivity").changed();
            ui.add_enabled_ui(self.pressure_enabled, |ui| {
                pchanged |= ui.checkbox(&mut self.pressure_size, "Pressure controls brush size").changed();
                ui.horizontal(|ui| {
                    ui.label("Min size at lightest touch");
                    pchanged |= ui.add(egui::Slider::new(&mut self.pressure_min_size, 0.05..=1.0).show_value(false)).changed();
                    ui.label(format!("{:.0}%", self.pressure_min_size * 100.0));
                });
                pchanged |= ui.checkbox(&mut self.pressure_opacity, "Pressure controls opacity / flow").changed();
                ui.horizontal(|ui| {
                    ui.label("Min opacity at lightest touch");
                    pchanged |= ui.add(egui::Slider::new(&mut self.pressure_min_opacity, 0.05..=1.0).show_value(false)).changed();
                    ui.label(format!("{:.0}%", self.pressure_min_opacity * 100.0));
                });
            });
            let status = match self.pen_pressure {
                Some(p) => format!("Pen pressure: live ({:.0}%)", p * 100.0),
                None if crate::tablet::device_seen() => "Pen pressure: pen detected (move the pen to update).".to_string(),
                None => "Pen pressure: no pen input yet (mouse = 100%).".to_string(),
            };
            ui.label(egui::RichText::new(status).size(10.5).color(if self.pen_active() { ACCENT } else { MUTED }));
            ui.label(
                egui::RichText::new("Windows: works with pens that report Windows Ink pressure (most Wacom/Huion/XP-Pen/Surface pens).\nLinux: reads ABS_PRESSURE from the tablet's evdev node automatically.")
                    .size(9.5)
                    .color(MUTED),
            );
            ui.horizontal(|ui| {
                ui.label("Test pressure (mouse, 0 = off)");
                pchanged |= ui.add(egui::Slider::new(&mut self.sim_pressure, 0.0..=1.0)).changed();
                ui.label(if self.sim_pressure > 0.001 { format!("{:.0}%", self.sim_pressure * 100.0) } else { "off".into() });
            });
            if pchanged {
                self.mark_settings_dirty();
            }
            ui.separator();
            ui.label(egui::RichText::new("Touch & Gestures").size(12.0).strong().color(TEXT));
            ui.add_space(2.0);
            let mut tchanged = false;
            tchanged |= ui.checkbox(&mut self.touch_gestures, "Enable touch gestures (2-finger pan / pinch / rotate, 3-finger shortcuts)").changed();
            tchanged |= ui.checkbox(&mut self.pen_mode, "Pen Mode — ignore single-finger drawing (fingers only pan / zoom)").changed();
            if tchanged {
                self.mark_settings_dirty();
            }
            ui.label(
                egui::RichText::new("2 fingers: drag = pan · pinch = zoom · twist = rotate · double-tap = Fit to View\n3 fingers: tap = Undo · double-tap = Fullscreen · swipe left/right = Undo/Redo · swipe up = Color Editor · swipe down = Brush Library\n1 finger draws on the canvas unless Pen Mode is on.")
                    .size(10.0)
                    .color(MUTED),
            );
            ui.separator();
            ui.label(egui::RichText::new("Controls").size(12.0).strong().color(TEXT));
            ui.label(egui::RichText::new("Space + drag / middle-drag: pan  ·  Scroll: zoom  ·  [ ]: brush size  ·  Tab: toggle UI  ·  T: toggle panels\nShift + drag: straight line  ·  Right-click canvas: Lagoon menu  ·  Right-click hold a Puck: expanded Puck ring\nTap-hold a Lagoon icon or layer row: marking menu  ·  R: Ruler guide  ·  E: Ellipse guide  ·  X / Y: symmetry\n9 / 0: rotate view left / right  ·  Ctrl+0: Fit to View  ·  Ctrl+Alt+0: Actual Size  ·  Ctrl+Alt+J: Fullscreen\nCtrl+Z / Ctrl+Y: undo / redo  ·  Ctrl+A select all  ·  Ctrl+Shift+I invert  ·  Ctrl+D deselect  ·  C: Crop\nCtrl+S save  ·  Ctrl+Shift+S export PNG  ·  Ctrl+, Preferences  ·  Enter apply crop  ·  Esc cancel\nDrag ⋮⋮ grips / hollow Lagoon to rearrange components  ·  Right-click layers & brushes for menus").size(10.0).color(MUTED));
            });
        });
        if !open {
            self.show_prefs = false;
        }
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
        let mut open = true;
        let mut apply = false;
        let mut cancel = false;
        let title = if canvas_mode { "Canvas Size" } else { "Image Size" };
        egui::Window::new(title)
            .open(&mut open)
            .collapsible(false)
            .resizable(false)
            .anchor(Align2::CENTER_CENTER, [0.0, 0.0])
            .show(ctx, |ui| {
                ui.set_width(290.0);
                ui.label(
                    egui::RichText::new(if canvas_mode {
                        "New canvas size in pixels. Artwork stays centred; extra area is transparent."
                    } else {
                        "New image size in pixels. Every layer is resampled."
                    })
                    .size(11.0)
                    .color(TEXT),
                );
                ui.add_space(4.0);
                ui.horizontal(|ui| {
                    ui.label("Width");
                    ui.add(egui::TextEdit::singleline(&mut w).desired_width(62.0));
                    ui.label("Height");
                    ui.add(egui::TextEdit::singleline(&mut h).desired_width(62.0));
                    ui.label(egui::RichText::new("px").size(10.0).color(MUTED));
                });
                ui.horizontal(|ui| {
                    if ui.button(format!("Current {} × {}", self.doc.width, self.doc.height)).clicked() {
                        w = self.doc.width.to_string();
                        h = self.doc.height.to_string();
                    }
                    if ui.button("Half").clicked() {
                        w = (self.doc.width / 2).max(1).to_string();
                        h = (self.doc.height / 2).max(1).to_string();
                    }
                    if ui.button("Double").clicked() {
                        w = (self.doc.width * 2).min(8192).to_string();
                        h = (self.doc.height * 2).min(8192).to_string();
                    }
                });
                ui.add_space(6.0);
                ui.horizontal(|ui| {
                    if ui
                        .add(egui::Button::new(egui::RichText::new("Apply").color(Color32::WHITE)).fill(ACCENT))
                        .clicked()
                    {
                        apply = true;
                    }
                    if ui.button("Cancel").clicked() {
                        cancel = true;
                    }
                });
            });
        let parsed = (w.trim().parse::<usize>().ok(), h.trim().parse::<usize>().ok());
        if apply {
            if let (Some(nw), Some(nh)) = parsed {
                if canvas_mode {
                    self.apply_canvas_size(ctx, nw, nh);
                } else {
                    self.apply_image_size(ctx, nw, nh);
                }
                self.size_dialog = None;
                return;
            }
            self.toast(ctx, "Width and height must be whole numbers");
            if let Some(d) = self.size_dialog.as_mut() {
                d.w = w;
                d.h = h;
            }
            return;
        }
        if cancel || !open {
            self.size_dialog = None;
        } else if let Some(d) = self.size_dialog.as_mut() {
            d.w = w;
            d.h = h;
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
            0 => "Brightness / Contrast",
            1 => "Hue / Saturation",
            2 => "Color Balance",
            3 => "Grayscale",
            _ => "Invert",
        };
        egui::Window::new(title)
            .open(&mut open)
            .collapsible(false)
            .resizable(false)
            .anchor(Align2::CENTER_CENTER, [0.0, 0.0])
            .show(ctx, |ui| {
                ui.set_width(310.0);
                let scope = if self.selection.is_some() { "the current selection" } else { "the active layer" };
                ui.label(egui::RichText::new(format!("Applied to {scope}.")).size(10.5).color(MUTED));
                ui.add_space(4.0);
                match kind {
                    0 => {
                        ui.add(egui::Slider::new(&mut a, -100.0..=100.0).text("Brightness"));
                        ui.add(egui::Slider::new(&mut b, -100.0..=100.0).text("Contrast"));
                    }
                    1 => {
                        ui.add(egui::Slider::new(&mut a, -180.0..=180.0).text("Hue shift (°)"));
                        ui.add(egui::Slider::new(&mut b, -100.0..=100.0).text("Saturation"));
                    }
                    2 => {
                        ui.add(egui::Slider::new(&mut a, -100.0..=100.0).text("Cyan ↔ Red"));
                        ui.add(egui::Slider::new(&mut b, -100.0..=100.0).text("Magenta ↔ Green"));
                        ui.add(egui::Slider::new(&mut c, -100.0..=100.0).text("Yellow ↔ Blue"));
                    }
                    3 => {
                        ui.label(egui::RichText::new("Converts colours to grayscale with perceptual luma weights.").size(11.0).color(TEXT));
                    }
                    _ => {
                        ui.label(egui::RichText::new("Inverts every colour channel (alpha is preserved).").size(11.0).color(TEXT));
                    }
                }
                ui.add_space(6.0);
                ui.horizontal(|ui| {
                    if ui
                        .add(egui::Button::new(egui::RichText::new("Apply").color(Color32::WHITE)).fill(ACCENT))
                        .clicked()
                    {
                        apply = true;
                    }
                    if ui.button("Cancel").clicked() {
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

    fn win_stylus(&mut self, ctx: &egui::Context) {
        if !self.show_stylus {
            return;
        }
        let mut open = self.show_stylus;
        egui::Window::new("Stylus Responsiveness")
            .open(&mut open)
            .collapsible(false)
            .resizable(false)
            .default_size([320.0, 200.0])
            .show(ctx, |ui| {
                ui.set_width(310.0);
                let mut changed = false;
                changed |= ui.checkbox(&mut self.pressure_enabled, "Enable pen pressure").changed();
                ui.add_enabled_ui(self.pressure_enabled, |ui| {
                    changed |= ui.checkbox(&mut self.pressure_size, "Pressure controls size").changed();
                    ui.horizontal(|ui| {
                        ui.label("Min size");
                        changed |= ui.add(egui::Slider::new(&mut self.pressure_min_size, 0.05..=1.0)).changed();
                    });
                    changed |= ui.checkbox(&mut self.pressure_opacity, "Pressure controls opacity").changed();
                    ui.horizontal(|ui| {
                        ui.label("Min opacity");
                        changed |= ui.add(egui::Slider::new(&mut self.pressure_min_opacity, 0.05..=1.0)).changed();
                    });
                });
                ui.separator();
                ui.label(
                    egui::RichText::new("Lower minimums make the pen more responsive to light strokes; raise them for firmer, more consistent lines. Test with the slider in Preferences.")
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
        egui::Window::new("Rename")
            .collapsible(false)
            .resizable(false)
            .anchor(Align2::CENTER_CENTER, [0.0, 0.0])
            .show(ctx, |ui| {
                ui.set_width(260.0);
                let what = match dlg.kind {
                    crate::app::RenameKind::Layer(_) => "Layer name",
                    crate::app::RenameKind::Brush(_) => "Brush preset name",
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
                    if ui.add(egui::Button::new(egui::RichText::new("Rename").color(Color32::WHITE)).fill(ACCENT)).clicked() {
                        commit = true;
                    }
                    if ui.button("Cancel").clicked() {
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
        egui::Window::new("About Sketchcraft").open(&mut open).resizable(false).collapsible(false).show(ctx, |ui| {
            ui.vertical_centered(|ui| {
                ui.add_space(6.0);
                ui.label(egui::RichText::new("Sketchcraft").size(30.0).strong().color(Color32::from_rgb(0x22, 0x2A, 0x33)));
                ui.label(egui::RichText::new("Version 0.1.0 · pure Rust + egui").size(12.0).color(MUTED));
                ui.add_space(8.0);
                ui.label(
                    egui::RichText::new("A clean-room desktop painting application: stamp brush engine, layers and blend modes, selections, shapes, gradients, colour tools and the Lagoon radial menu — rebuilt from scratch as an original work.")
                        .size(12.0)
                        .color(TEXT),
                );
                ui.add_space(6.0);
                ui.label(egui::RichText::new("Not affiliated with, endorsed by or derived from Sketchbook, Inc. or Autodesk. No code, assets, icons or trademarks of the original are used.").size(10.5).color(MUTED));
                ui.add_space(8.0);
                ui.label(egui::RichText::new("Built with: eframe/egui · image · fontdue · serde · DejaVu Sans (Bitstream Vera licence)").size(10.5).color(MUTED));
                ui.add_space(6.0);
                if ui.button("Close").clicked() {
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
        egui::Window::new("Quick Guide").open(&mut open).default_size([420.0, 420.0]).resizable(true).show(ctx, |ui| {
            let text = [
                ("Painting", "Choose a brush from the left palette or the Brush Library. Drag on the canvas to paint. Hold Shift while dragging for a straight line. [ and ] change the brush size."),
                ("Layers", "The right panel lists layers (top first). Add, duplicate, reorder, merge down or delete; set blend mode and opacity per layer, toggle visibility and lock."),
                ("Selections", "Marquee, Ellipse, Lasso or Magic Wand make a selection. Hold Shift while dragging (or clicking with the wand) to add to the selection, Alt to subtract. Painting and fills are limited to it. Ctrl+A selects everything, Ctrl+Shift+I inverts, Del clears the selection's pixels, Edit > Fill Selection fills with the foreground colour and Ctrl+D deselects."),
                ("Shapes & Gradient", "Line, Rectangle and Ellipse drag out outlines in the foreground colour; Gradient drags foreground to transparent (hold Alt for foreground to background)."),
                ("Colours", "Click the round colour puck (top right) or the swatches in the toolbar to open the Color Editor: HSV square, hue bar, RGB/HEX, harmonies, palette and recent colours."),
                ("Lagoon menu", "Click the dark puck at the bottom-left or right-click the canvas to open the radial Lagoon menu: Undo, Redo, Brushes, Colors, Layers, Fit, Save PNG and Preferences."),
                ("Files", "File > Save Project writes a .skcraft file with all layers; Export PNG flattens to an image. Import Image opens a picture as a new document."),
                ("View", "Scroll to zoom around the cursor; Space+drag or middle-drag to pan. Ctrl+0 fits the canvas, Ctrl+Alt+0 is Actual Size (100%), 9 / 0 rotate the view left / right."),
                ("Expanded Puck ring", "Right-click and hold a Puck (or tap-hold the Lagoon Menu icon) to open its 8-slot ring: Ruler, Ellipse, Layers, Symmetry X / Y, Actual Size, Zoom/Rotate/Move Canvas and Fit to View. Drag to a slot and release to run it."),
                ("Marking menus", "Tap-hold any Lagoon icon to open its radial marking menu (Fit / Rotate / Fullscreen, brushes, colours, tools, layers). Tap-hold a layer row in the Layer Editor for the layer menu."),
                ("Navigation puck", "Hold Space (or pick Zoom / Rotate / Move Canvas from the ring) to show the navigation puck: drag the blue centre to zoom, the ring to pan, the bottom knob to rotate, and click × to dismiss a pinned puck."),
                ("Guides & symmetry", "R toggles the straight-edge Ruler guide, E the Ellipse guide — drag the handles to position them and freehand strokes snap to the guide outline. X mirrors top / bottom, Y mirrors left / right; Image > Symmetry also offers Radial (4-way)."),
                ("Touch gestures", "Two fingers: drag = pan, pinch = zoom, twist = rotate, double-tap = Fit to View. Three fingers: tap = Undo, double-tap = Fullscreen, swipe left / right = Undo / Redo, up = Color Editor, down = Brush Library. One finger paints unless Pen Mode is on (Preferences > Touch & Gestures)."),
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
            DialogKind::OpenProject => "Open Project (.skcraft)",
            DialogKind::OpenImage => "Import Image (PNG / JPEG / TIFF)",
            DialogKind::SaveProject => "Save Project As (.skcraft)",
            DialogKind::ExportPng => "Export PNG",
            DialogKind::ExportTiff => "Export TIFF",
            DialogKind::OpenBrushes => "Import Brush Pack (.skbrushes)",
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
                    ui.label(egui::RichText::new("Folder:").size(11.0).color(MUTED));
                    ui.label(egui::RichText::new(dlg.dir.display().to_string()).size(11.0).monospace());
                    if dlg.dir.parent().is_some() && ui.small_button("⬆ Up").clicked() {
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
                    ui.label("Name:");
                    ui.add(egui::TextEdit::singleline(&mut dlg.name).desired_width(360.0));
                });
                if !dlg.error.is_empty() {
                    ui.label(egui::RichText::new(&dlg.error).size(11.0).color(Color32::from_rgb(200, 60, 50)));
                }
                ui.horizontal(|ui| {
                    let ok_label = match kind {
                        DialogKind::OpenProject | DialogKind::OpenImage => "Open",
                        DialogKind::OpenBrushes => "Import",
                        DialogKind::SaveProject | DialogKind::ExportPng | DialogKind::ExportTiff => "Save",
                    };
                    if ui.button(ok_label).clicked() {
                        confirm = true;
                    }
                    if ui.button("Cancel").clicked() {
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
                    d.error = "Enter a file name".to_string();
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
                        d.error = "Could not open the project file".to_string();
                    }
                }
                DialogKind::OpenBrushes => {
                    if self.import_brushes_path(ctx, &path) {
                        self.dialog = None;
                    } else if let Some(d) = self.dialog.as_mut() {
                        d.error = "Could not import this brush pack".to_string();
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
                        self.toast(ctx, format!("Imported {}", path.display()));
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
        egui::Window::new("Add Text")
            .resizable(false)
            .collapsible(false)
            .default_pos([320.0, 200.0])
            .show(ctx, |ui| {
                let draft: &mut TextDraft = self.text_draft.as_mut().unwrap();
                ui.label("Text");
                let resp = ui.add(egui::TextEdit::singleline(&mut draft.text).desired_width(280.0).hint_text("Type here…"));
                if !focused {
                    resp.request_focus();
                    focused = true;
                }
                ui.horizontal(|ui| {
                    ui.label("Size");
                    ui.add(egui::Slider::new(&mut draft.size, 8.0..=240.0).logarithmic(true));
                    ui.checkbox(&mut draft.bold, "Bold");
                });
                ui.horizontal(|ui| {
                    if ui.button("Place").clicked() {
                        place = true;
                    }
                    if ui.button("Cancel").clicked() {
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
