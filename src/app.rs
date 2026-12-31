//! Application state, tool dispatch, input handling on the canvas, undo/redo wiring,
//! screenshot support (`--screenshot <file.png>`) and the frame loop.

use crate::brush::{default_presets, BrushParams, DabBlend, Stroke};
use crate::doc::{BlendMode, Document, Layer};
use crate::fonts;
use crate::history::History;
use crate::io;
use crate::store;
use crate::tools::{self, SelectOp, Selection, Tool};
use eframe::egui::{self, Color32, Pos2, Rect, Vec2};
use std::collections::HashMap;
use std::path::PathBuf;
use std::sync::atomic::{AtomicBool, Ordering};

static SHOT_DONE: AtomicBool = AtomicBool::new(false);

pub const WORKSPACE_BG: Color32 = Color32::from_rgb(0xF6, 0xF6, 0xF6);
pub const CHECKER_A: Color32 = Color32::from_rgb(255, 255, 255);
pub const CHECKER_B: Color32 = Color32::from_rgb(228, 230, 233);

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum DialogKind {
    OpenProject,
    OpenImage,
    SaveProject,
    ExportPng,
    ExportTiff,
    OpenBrushes,
}

/// In-place transforms available from the Image menu.
#[derive(Clone, Copy, PartialEq, Eq)]
pub enum TransformKind {
    FlipH,
    FlipV,
    Rotate90Cw,
    Rotate90Ccw,
}

pub struct DialogState {
    pub kind: DialogKind,
    pub dir: PathBuf,
    pub name: String,
    pub entries: Vec<(String, bool)>,
    pub error: String,
}

#[derive(Clone)]
pub struct TextDraft {
    pub x: f32,
    pub y: f32,
    pub text: String,
    pub size: f32,
    pub bold: bool,
}

#[derive(Clone)]
pub struct LagoonState {
    pub center: Pos2,
}

/// Active drag on the on-canvas Brush Puck (horizontal = size, vertical = opacity).
#[derive(Clone, Copy)]
pub struct PuckDrag {
    pub start: Pos2,
    pub base_size: f32,
    pub base_opacity: f32,
}

pub struct SketchApp {
    pub doc: Document,
    pub history: History,
    /// Composite of all layers (straight RGBA).
    pub cache: Vec<u8>,
    /// Composite matted over the transparency checkerboard, uploaded as a texture.
    pub display: Vec<u8>,
    pub tex: Option<egui::TextureHandle>,
    pub full_dirty: bool,
    pub dirty: Option<(usize, usize, usize, usize)>,

    pub tool: Tool,
    pub presets: Vec<crate::brush::BrushPreset>,
    pub brush_idx: usize,
    pub eraser_params: BrushParams,
    pub smudge_params: BrushParams,
    pub fg: [u8; 3],
    pub bg: [u8; 3],
    pub color_history: Vec<[u8; 3]>,
    pub palette: Vec<[u8; 3]>,
    pub sym: bool,
    pub tolerance: u32,
    pub panel_opacity: f32,

    pub zoom: f32,
    pub pan: Vec2,
    pub view_ready: bool,
    pub cursor_doc: Option<(f32, f32)>,
    pub cursor_screen: Option<Pos2>,
    pub last_canvas: Rect,

    pub stroke: Option<Stroke>,
    pub stroke_before: Option<Vec<u8>>,
    pub stroke_layer: usize,
    pub stroke_origin: (f32, f32),
    pub drag_start: Option<(f32, f32)>,
    pub drag_current: Option<(f32, f32)>,
    pub drag_tool: Option<Tool>,
    pub drag_before: Option<Vec<u8>>,
    pub lasso_pts: Vec<(f32, f32)>,
    pub selection: Option<Selection>,
    /// How the next selection drag combines with the existing one (Shift = add, Alt = subtract).
    pub sel_op: SelectOp,
    /// Smoothed brush cursor position for the stabilizer.
    pub stroke_smooth: Option<(f32, f32)>,
    pub crop_rect: Option<(f32, f32, f32, f32)>,
    pub panning: bool,
    pub space_down: bool,

    pub show_brush_library: bool,
    pub show_color_editor: bool,
    pub show_layers: bool,
    pub show_custom_colors: bool,
    pub show_prefs: bool,
    pub show_about: bool,
    pub show_guide: bool,
    pub show_toolbar: bool,
    pub show_lagoon: bool,
    pub show_color_puck: bool,
    pub show_brush_puck: bool,
    pub show_brush_palette: bool,
    pub puck_drag: Option<PuckDrag>,
    /// Dragging the hue ring around the Color Puck.
    pub hue_drag: bool,
    /// Internal clipboard (copy / cut / paste of selection pixels).
    pub clipboard: Option<crate::tools::Clip>,
    /// Screen rect of the floating brush palette (excluded from canvas input while drawn).
    pub palette_rect: Rect,
    /// Screen rect of the floating Layer Editor window.
    pub layers_rect: Rect,
    pub last_title: String,
    pub dialog: Option<DialogState>,
    pub lagoon: Option<LagoonState>,
    pub text_draft: Option<TextDraft>,
    pub status: String,
    pub status_time: f64,

    pub hue: f32,
    pub sat: f32,
    pub val: f32,
    pub lib_group: usize,
    pub preview_tex: HashMap<usize, egui::TextureHandle>,
    pub palette_tex: Option<egui::TextureHandle>,
    pub thumbs: HashMap<usize, (u64, egui::TextureHandle)>,
    pub show_brush_cursor: bool,
    pub autosave_enabled: bool,
    pub last_autosave: f64,
    /// Autosave snapshot found at startup, awaiting Restore/Discard.
    pub recover_prompt: Option<PathBuf>,
    pub recent_files: Vec<PathBuf>,

    pub screenshot_path: Option<PathBuf>,
    pub frame_count: u32,
    pub shot_requested: bool,
    pub exit_requested: bool,
}

impl SketchApp {
    pub fn new(cc: &eframe::CreationContext<'_>, screenshot: Option<PathBuf>) -> Self {
        let headless = screenshot.is_some();
        let mut app = Self {
            doc: Document::new("Untitled", 1280, 800),
            history: History::default(),
            cache: Vec::new(),
            display: Vec::new(),
            tex: None,
            full_dirty: true,
            dirty: None,
            tool: Tool::Brush,
            presets: default_presets(),
            brush_idx: 18, // Airbrush-ish default? index 15 = Soft Round; choose Soft Round
            eraser_params: default_presets()[30].params.clone(),
            smudge_params: default_presets()[33].params.clone(),
            fg: [30, 30, 34],
            bg: [255, 255, 255],
            color_history: Vec::new(),
            palette: vec![
                [28, 28, 30], [95, 95, 100], [160, 160, 166], [220, 220, 224], [255, 255, 255], [255, 214, 102],
                [250, 170, 60], [240, 110, 70], [225, 60, 75], [200, 50, 130], [160, 70, 200], [120, 90, 220],
                [70, 110, 220], [60, 160, 235], [70, 200, 220], [80, 215, 180], [90, 195, 110], [160, 210, 70],
                [228, 190, 140], [205, 150, 105], [170, 110, 80], [120, 80, 60], [90, 80, 70], [40, 40, 42],
            ],
            sym: false,
            tolerance: 28,
            panel_opacity: 0.9,
            zoom: 1.0,
            pan: Vec2::ZERO,
            view_ready: false,
            cursor_doc: None,
            cursor_screen: None,
            last_canvas: Rect::from_min_size(Pos2::ZERO, Vec2::new(1280.0, 800.0)),
            stroke: None,
            stroke_before: None,
            stroke_layer: 0,
            stroke_origin: (0.0, 0.0),
            drag_start: None,
            drag_current: None,
            drag_tool: None,
            drag_before: None,
            lasso_pts: Vec::new(),
            selection: None,
            sel_op: SelectOp::Replace,
            stroke_smooth: None,
            crop_rect: None,
            panning: false,
            space_down: false,
            show_brush_library: false,
            show_color_editor: false,
            show_layers: false,
            show_custom_colors: false,
            show_prefs: false,
            show_about: false,
            show_guide: false,
            show_toolbar: true,
            show_lagoon: true,
            show_color_puck: true,
            show_brush_puck: true,
            show_brush_palette: true,
            puck_drag: None,
            hue_drag: false,
            clipboard: None,
            palette_rect: Rect::NOTHING,
            layers_rect: Rect::NOTHING,
            last_title: String::new(),
            dialog: None,
            lagoon: None,
            text_draft: None,
            status: String::new(),
            status_time: 0.0,
            hue: 0.62,
            sat: 0.9,
            val: 0.12,
            lib_group: 3,
            preview_tex: HashMap::new(),
            palette_tex: None,
            thumbs: HashMap::new(),
            show_brush_cursor: true,
            autosave_enabled: true,
            last_autosave: 0.0,
            recover_prompt: None,
            recent_files: Vec::new(),
            screenshot_path: screenshot,
            frame_count: 0,
            shot_requested: false,
            exit_requested: false,
        };
        // Default brush: Soft Round (index 15)
        app.brush_idx = app.presets.iter().position(|p| p.name == "Soft Round").unwrap_or(15);
        app.set_fg(app.fg);
        app.resize_buffers();
        app.configure_style(&cc.egui_ctx);
        app.recent_files = store::load_recent();
        // Headless screenshot runs must stay deterministic: never offer recovery there.
        if !headless {
            app.recover_prompt = store::autosave_exists();
        }
        app
    }

    fn configure_style(&self, ctx: &egui::Context) {
        crate::fonts::install_ui_fonts(ctx);
        let mut visuals = egui::Visuals::light();
        visuals.panel_fill = Color32::from_rgb(0xF0, 0xF1, 0xF3);
        visuals.window_fill = Color32::from_rgb(0xFA, 0xFA, 0xFB);
        visuals.extreme_bg_color = Color32::WHITE;
        visuals.faint_bg_color = Color32::from_rgb(0xEE, 0xEF, 0xF2);
        visuals.selection.bg_fill = Color32::from_rgb(0x3F, 0x8F, 0xD8);
        visuals.widgets.hovered.bg_fill = Color32::from_rgb(0xE3, 0xEA, 0xF3);
        visuals.widgets.active.bg_fill = Color32::from_rgb(0xCF, 0xDF, 0xF0);
        visuals.window_stroke = egui::Stroke::new(1.0, Color32::from_rgb(0xC3, 0xC7, 0xCC));
        ctx.set_visuals(visuals);
        let mut style = (*ctx.style()).clone();
        style.spacing.item_spacing = Vec2::new(6.0, 5.0);
        style.spacing.button_padding = Vec2::new(7.0, 3.0);
        style.spacing.menu_margin = egui::Margin::same(6);
        ctx.set_style(style);
    }

    pub fn resize_buffers(&mut self) {
        let n = self.doc.pixel_len();
        self.cache = vec![0; n];
        self.display = vec![0; n];
        self.full_dirty = true;
        self.dirty = None;
        self.tex = None;
    }

    pub fn set_fg(&mut self, rgb: [u8; 3]) {
        self.fg = rgb;
        let (h, s, v) = rgb_to_hsv(rgb);
        if s > 0.01 {
            self.hue = h;
        }
        self.sat = s;
        self.val = v;
    }

    pub fn push_history_color(&mut self, rgb: [u8; 3]) {
        self.color_history.retain(|c| *c != rgb);
        self.color_history.insert(0, rgb);
        self.color_history.truncate(18);
    }

    pub fn toast(&mut self, ctx: &egui::Context, msg: impl Into<String>) {
        self.status = msg.into();
        self.status_time = ctx.input(|i| i.time) + 3.5;
    }

    pub fn mark_full_dirty(&mut self) {
        self.full_dirty = true;
        self.dirty = None;
    }

    pub fn mark_dirty(&mut self, b: (usize, usize, usize, usize)) {
        if self.full_dirty {
            return;
        }
        match self.dirty {
            None => self.dirty = Some(b),
            Some(o) => self.dirty = Some((o.0.min(b.0), o.1.min(b.1), o.2.max(b.2), o.3.max(b.3))),
        }
    }

    // ---------- active brush helpers ----------

    pub fn active_params(&self) -> BrushParams {
        let mut p = match self.tool {
            Tool::Eraser => self.eraser_params.clone(),
            Tool::Smudge => self.smudge_params.clone(),
            _ => self.presets.get(self.brush_idx).map(|b| b.params.clone()).unwrap_or_default(),
        };
        match self.tool {
            Tool::Eraser => p.blend = DabBlend::Erase,
            Tool::Smudge => {
                p.blend = DabBlend::Smudge;
                if p.smear <= 0.0 {
                    p.smear = 0.6;
                }
            }
            _ => {}
        }
        p
    }

    pub fn active_params_mut(&mut self) -> &mut BrushParams {
        match self.tool {
            Tool::Eraser => &mut self.eraser_params,
            Tool::Smudge => &mut self.smudge_params,
            _ => {
                if self.brush_idx >= self.presets.len() {
                    self.brush_idx = 0;
                }
                &mut self.presets[self.brush_idx].params
            }
        }
    }

    pub fn active_brush_name(&self) -> String {
        match self.tool {
            Tool::Eraser => "Eraser".to_string(),
            Tool::Smudge => "Smudge".to_string(),
            _ => self.presets.get(self.brush_idx).map(|b| b.name.clone()).unwrap_or_default(),
        }
    }

    // ---------- selection & doc operations ----------

    pub fn selection_mask(&self) -> Option<&[u8]> {
        self.selection.as_ref().map(|s| s.mask.as_slice())
    }

    pub fn clear_selection(&mut self) {
        self.selection = None;
        self.crop_rect = None;
    }

    pub fn apply_crop(&mut self, ctx: &egui::Context) {
        if let Some((ax, ay, bx, by)) = self.crop_rect {
            let x0 = ax.min(bx).floor().clamp(0.0, self.doc.width as f32) as usize;
            let y0 = ay.min(by).floor().clamp(0.0, self.doc.height as f32) as usize;
            let x1 = ax.max(bx).ceil().clamp(0.0, self.doc.width as f32) as usize;
            let y1 = ay.max(by).ceil().clamp(0.0, self.doc.height as f32) as usize;
            if x1 > x0 + 3 && y1 > y0 + 3 {
                let before = self.doc.clone();
                self.doc.crop(x0, y0, x1 - x0, y1 - y0);
                self.history.push_snapshot(before);
                self.selection = None;
                self.crop_rect = None;
                self.resize_buffers();
                self.view_ready = false;
                self.toast(ctx, format!("Cropped to {} × {}", self.doc.width, self.doc.height));
            }
        }
    }

    pub fn undo(&mut self) {
        if self.history.undo(&mut self.doc) {
            self.selection = self.selection.take().filter(|s| s.mask.len() == self.doc.width * self.doc.height);
            self.mark_full_dirty();
        }
    }

    pub fn redo(&mut self) {
        if self.history.redo(&mut self.doc) {
            self.selection = self.selection.take().filter(|s| s.mask.len() == self.doc.width * self.doc.height);
            self.mark_full_dirty();
        }
    }

    pub fn new_document(&mut self, w: usize, h: usize) {
        self.doc = Document::new("Untitled", w, h);
        self.history.clear();
        self.selection = None;
        self.crop_rect = None;
        self.stroke = None;
        self.stroke_smooth = None;
        self.last_autosave = 0.0;
        store::clear_autosave();
        self.resize_buffers();
        self.view_ready = false;
    }

    pub fn open_project_path(&mut self, ctx: &egui::Context, path: &std::path::Path) -> bool {
        match io::load_project(path) {
            Ok(doc) => {
                self.doc = doc;
                self.history.clear();
                self.selection = None;
                self.crop_rect = None;
                self.stroke = None;
                self.resize_buffers();
                self.view_ready = false;
                store::clear_autosave();
                self.last_autosave = 0.0;
                self.recent_files = store::add_recent(path);
                self.toast(ctx, format!("Opened {}", path.display()));
                true
            }
            Err(e) => {
                self.toast(ctx, e);
                false
            }
        }
    }

    pub fn save_project_path(&mut self, ctx: &egui::Context, path: &std::path::Path) -> bool {
        match io::save_project(&self.doc, path) {
            Ok(()) => {
                self.doc.file = Some(path.to_path_buf());
                self.doc.name = io::file_stem(path);
                self.doc.modified = false;
                store::clear_autosave();
                self.last_autosave = 0.0;
                self.recent_files = store::add_recent(path);
                self.toast(ctx, format!("Saved {}", path.display()));
                true
            }
            Err(e) => {
                self.toast(ctx, e);
                false
            }
        }
    }

    pub fn export_png_path(&mut self, ctx: &egui::Context, path: &std::path::Path) -> bool {
        match io::export_png(&self.doc, path) {
            Ok(()) => {
                self.toast(ctx, format!("Exported {}", path.display()));
                true
            }
            Err(e) => {
                self.toast(ctx, e);
                false
            }
        }
    }

    pub fn export_tiff_path(&mut self, ctx: &egui::Context, path: &std::path::Path) -> bool {
        match io::export_tiff(&self.doc, path) {
            Ok(()) => {
                self.toast(ctx, format!("Exported {}", path.display()));
                true
            }
            Err(e) => {
                self.toast(ctx, e);
                false
            }
        }
    }

    // ---------- clipboard & transforms ----------

    /// Copy the selection (or the whole active layer when nothing is selected) to the internal clipboard.
    pub fn copy_selection(&mut self, ctx: &egui::Context) {
        let w = self.doc.width;
        let h = self.doc.height;
        let a = self.doc.active;
        let bounds = self.selection.as_ref().map(|s| s.bounds).unwrap_or((0, 0, w, h));
        let mask = self.selection.as_ref().map(|s| s.mask.clone());
        let clip = tools::extract_clip(&self.doc.layers[a], w, h, bounds, mask.as_deref());
        let (cw, ch) = (clip.w, clip.h);
        self.clipboard = Some(clip);
        // Put a short marker into the system clipboard: egui only delivers Ctrl+V as a
        // Paste event when the system clipboard holds text, so this keeps the shortcut alive.
        ctx.copy_text(format!("sketchcraft-clip {cw}x{ch}"));
        self.toast(ctx, format!("Copied {cw} × {ch} px"));
    }

    /// Copy, then clear the selected pixels (or the whole active layer when nothing is selected).
    pub fn cut_selection(&mut self, ctx: &egui::Context) {
        self.copy_selection(ctx);
        self.delete_selection(ctx);
        let dims = self.clipboard.as_ref().map(|c| (c.w, c.h)).unwrap_or((0, 0));
        self.toast(ctx, format!("Cut {} × {} px", dims.0, dims.1));
    }

    /// Paste the clipboard into the active layer at its original position and select it.
    pub fn paste_clipboard(&mut self, ctx: &egui::Context) {
        let Some(clip) = self.clipboard.clone() else {
            self.toast(ctx, "Clipboard is empty");
            return;
        };
        let w = self.doc.width;
        let h = self.doc.height;
        let a = self.doc.active;
        let before = match self.begin_layer_edit() {
            Some(b) => b,
            None => return,
        };
        let (bbox, sel) = {
            let layer = &mut self.doc.layers[a];
            tools::paste_clip(layer, w, h, &clip, clip.ox, clip.oy)
        };
        self.history.record_layer_change(a, &before, &mut self.doc);
        if let Some(b) = bbox {
            self.mark_dirty((b.0.saturating_sub(1), b.1.saturating_sub(1), b.2 + 1, b.3 + 1));
        }
        self.selection = sel;
        if let Some(s) = &mut self.selection {
            s.label = "Pasted";
            self.tool = Tool::Move;
        }
        self.toast(ctx, format!("Pasted {} × {} px", clip.w, clip.h));
    }

    /// Flip or rotate the selected pixels (or the whole active layer) in place.
    pub fn transform_selection(&mut self, ctx: &egui::Context, kind: TransformKind) {
        let w = self.doc.width;
        let h = self.doc.height;
        let a = self.doc.active;
        let had_selection = self.selection.is_some();
        let bounds = self.selection.as_ref().map(|s| s.bounds).unwrap_or((0, 0, w, h));
        let mask = self.selection.as_ref().map(|s| s.mask.clone());
        let clip = tools::extract_clip(&self.doc.layers[a], w, h, bounds, mask.as_deref());
        if clip.w == 0 || clip.h == 0 {
            return;
        }
        let before = match self.begin_layer_edit() {
            Some(b) => b,
            None => return,
        };
        let (out, ox, oy) = match kind {
            TransformKind::FlipH => {
                let out = tools::flip_clip_h(&clip);
                (out, clip.ox, clip.oy)
            }
            TransformKind::FlipV => {
                let out = tools::flip_clip_v(&clip);
                (out, clip.ox, clip.oy)
            }
            TransformKind::Rotate90Cw | TransformKind::Rotate90Ccw => {
                let out = if matches!(kind, TransformKind::Rotate90Cw) {
                    tools::rotate_clip_cw(&clip)
                } else {
                    tools::rotate_clip_ccw(&clip)
                };
                // keep the centre of the piece where it was
                let cx = clip.ox as f32 + clip.w as f32 * 0.5;
                let cy = clip.oy as f32 + clip.h as f32 * 0.5;
                let ox = (cx - out.w as f32 * 0.5).round() as i64;
                let oy = (cy - out.h as f32 * 0.5).round() as i64;
                (out, ox, oy)
            }
        };
        let (cleared, pasted, sel) = {
            let layer = &mut self.doc.layers[a];
            let cleared = tools::clear_mask(layer, w, h, mask.as_deref());
            let (pasted, sel) = tools::paste_clip(layer, w, h, &out, ox, oy);
            (cleared, pasted, sel)
        };
        self.history.record_layer_change(a, &before, &mut self.doc);
        let all = match (cleared, pasted) {
            (Some(c), Some(p)) => Some((c.0.min(p.0), c.1.min(p.1), c.2.max(p.2), c.3.max(p.3))),
            (Some(c), None) => Some(c),
            (None, Some(p)) => Some(p),
            (None, None) => None,
        };
        if let Some(b) = all {
            self.mark_dirty((b.0.saturating_sub(1), b.1.saturating_sub(1), b.2 + 1, b.3 + 1));
        }
        self.selection = if had_selection { sel } else { None };
        let what = if had_selection { "selection" } else { "layer" };
        let label = match kind {
            TransformKind::FlipH => "Flipped horizontally",
            TransformKind::FlipV => "Flipped vertically",
            TransformKind::Rotate90Cw => "Rotated 90° clockwise",
            TransformKind::Rotate90Ccw => "Rotated 90° counter-clockwise",
        };
        self.toast(ctx, format!("{label} ({what})"));
    }

    // ---------- compositing / texture ----------

    pub fn sync_texture(&mut self, ctx: &egui::Context) {
        let w = self.doc.width;
        let h = self.doc.height;
        if self.cache.len() != w * h * 4 {
            self.resize_buffers();
        }
        let mut changed = false;
        if self.full_dirty {
            self.doc.composite_rect(0, 0, w, h, &mut self.cache);
            self.full_dirty = false;
            self.dirty = None;
            changed = true;
        } else if let Some((x0, y0, x1, y1)) = self.dirty.take() {
            let x1 = x1.min(w);
            let y1 = y1.min(h);
            self.doc.composite_rect(x0.min(w), y0.min(h), x1, y1, &mut self.cache);
            changed = true;
        }
        if changed {
            // Matte straight RGBA over the checkerboard into `display` (RGB in RGBA container).
            let dw = 8usize;
            for y in 0..h {
                for x in 0..w {
                    let i = (y * w + x) * 4;
                    let check = if ((x / dw) + (y / dw)) % 2 == 0 { CHECKER_A } else { CHECKER_B };
                    let a = self.cache[i + 3] as f32 / 255.0;
                    let r = self.cache[i] as f32 * a + check.r() as f32 * (1.0 - a);
                    let g = self.cache[i + 1] as f32 * a + check.g() as f32 * (1.0 - a);
                    let b = self.cache[i + 2] as f32 * a + check.b() as f32 * (1.0 - a);
                    self.display[i] = r as u8;
                    self.display[i + 1] = g as u8;
                    self.display[i + 2] = b as u8;
                    self.display[i + 3] = 255;
                }
            }
            match &mut self.tex {
                Some(t) if t.size() == [w, h] => {
                    let img = egui::ColorImage::from_rgba_unmultiplied([w, h], &self.display);
                    t.set(img, egui::TextureOptions::LINEAR);
                }
                _ => {
                    let img = egui::ColorImage::from_rgba_unmultiplied([w, h], &self.display);
                    self.tex = Some(ctx.load_texture("canvas", img, egui::TextureOptions::LINEAR));
                }
            }
        }
    }

    pub fn fit_view(&mut self, canvas: Rect) {
        let avail_w = (canvas.width() - 48.0).max(60.0);
        let avail_h = (canvas.height() - 48.0).max(60.0);
        let zx = avail_w / self.doc.width as f32;
        let zy = avail_h / self.doc.height as f32;
        self.zoom = zx.min(zy).clamp(0.05, 4.0);
        let sz = Vec2::new(self.doc.width as f32 * self.zoom, self.doc.height as f32 * self.zoom);
        self.pan = Vec2::new((canvas.width() - sz.x) * 0.5, (canvas.height() - sz.y) * 0.5).max(Vec2::new(20.0, 20.0));
        self.view_ready = true;
    }

    pub fn doc_to_screen(&self, canvas: Rect, x: f32, y: f32) -> Pos2 {
        canvas.min + self.pan + Vec2::new(x * self.zoom, y * self.zoom)
    }

    pub fn screen_to_doc(&self, canvas: Rect, p: Pos2) -> (f32, f32) {
        let v = p - canvas.min - self.pan;
        (v.x / self.zoom, v.y / self.zoom)
    }

    // ---------- frame input handling (canvas) ----------

    pub fn handle_canvas(&mut self, ctx: &egui::Context, canvas: Rect) {
        self.last_canvas = canvas;
        let brush_puck = crate::canvas_ui::brush_puck_pos(canvas);
        let color_puck = crate::canvas_ui::color_puck_pos(canvas);
        let lag_center = crate::canvas_ui::lagoon_arc_center(canvas);
        let lag_buttons = crate::canvas_ui::lagoon_arc_buttons(canvas);

        let (pointer, primary_down, primary_pressed, primary_released, secondary_pressed, middle_down, modifiers, scroll, delta, moves) = ctx.input(|i| {
            // Use every pointer-move event of this frame (not just the final cursor
            // position) so fast strokes keep a dense, smooth input trail.
            let mv: Vec<Pos2> = i
                .events
                .iter()
                .filter_map(|e| match e {
                    egui::Event::PointerMoved(p) => Some(*p),
                    _ => None,
                })
                .collect();
            (
                i.pointer.interact_pos(),
                i.pointer.primary_down(),
                i.pointer.primary_pressed(),
                i.pointer.primary_released(),
                i.pointer.secondary_pressed(),
                i.pointer.middle_down(),
                i.modifiers,
                i.smooth_scroll_delta,
                i.pointer.delta(),
                mv,
            )
        });
        let over_canvas = pointer.map_or(false, |p| canvas.contains(p));
        let over_overlay = pointer.map_or(false, |p| {
            (!self.palette_rect.is_negative() && self.palette_rect.expand(1.0).contains(p))
                || (self.show_layers && !self.layers_rect.is_negative() && self.layers_rect.expand(1.0).contains(p))
        });
        let want_ui = ctx.wants_pointer_input() || over_overlay;
        let shift = modifiers.shift;

        // Update hover coordinates
        if over_canvas && !want_ui {
            if let Some(p) = pointer {
                let d = self.screen_to_doc(canvas, p);
                self.cursor_doc = Some(d);
                self.cursor_screen = Some(p);
            }
        } else if self.stroke.is_none() && self.drag_tool.is_none() {
            self.cursor_doc = None;
            self.cursor_screen = None;
        }

        // Zoom with scroll over canvas
        if over_canvas && !want_ui && scroll.y.abs() > 0.01 {
            let p = pointer.unwrap();
            let before = self.screen_to_doc(canvas, p);
            let factor = (scroll.y * 0.0016).exp();
            self.zoom = (self.zoom * factor).clamp(0.05, 32.0);
            let after = self.screen_to_doc(canvas, p);
            self.pan.x += (after.0 - before.0) * self.zoom;
            self.pan.y += (after.1 - before.1) * self.zoom;
        }

        // Panning: middle button drag, or Space + primary drag
        let want_pan = middle_down || (self.space_down && primary_down);
        if want_pan && (over_canvas || self.panning) {
            self.panning = true;
            self.pan += delta;
        } else if !primary_down && !middle_down {
            self.panning = false;
        }
        if self.panning {
            return;
        }

        // Lagoon radial menu interaction
        if self.lagoon.is_some() {
            if primary_pressed {
                if let Some(p) = pointer {
                    if let Some(action) = self.lagoon_hit(p) {
                        self.lagoon = None;
                        self.run_lagoon_action(ctx, action);
                        return;
                    }
                }
                self.lagoon = None;
                return;
            }
            if secondary_pressed {
                self.lagoon = None;
                return;
            }
            return;
        }

        // Color Puck hue ring: dragging around the ring picks a hue
        if self.hue_drag {
            if primary_down {
                if let Some(p) = pointer {
                    let v = p - color_puck;
                    let h = ((v.y.atan2(v.x) / std::f32::consts::TAU) + 0.5).rem_euclid(1.0);
                    let (_, s, val) = crate::ui::hsv_of(self.fg);
                    let rgb = crate::ui::rgb_of(h, s.max(0.6), val.max(0.6));
                    self.set_fg(rgb);
                    self.status = format!("Hue {:.0}°  ·  {}", h * 360.0, crate::ui::hex(rgb));
                    self.status_time = f64::MAX;
                }
                return;
            }
            self.hue_drag = false;
            self.status_time = ctx.input(|i| i.time) + 0.9;
            return;
        }

        // Brush Puck drag: horizontal = size, vertical = opacity
        if self.puck_drag.is_some() {
            if primary_down {
                if let Some(p) = pointer {
                    let d = self.puck_drag.unwrap();
                    let dx = p.x - d.start.x;
                    let dy = p.y - d.start.y;
                    let size = (d.base_size * (dx * 0.012).exp()).clamp(1.0, 800.0);
                    let opacity = (d.base_opacity - dy * 0.004).clamp(0.01, 1.0);
                    let params = self.active_params_mut();
                    params.size = size;
                    params.opacity = opacity;
                    self.status = format!("{:.0} px  ·  {:.0}% opacity", params.size, params.opacity * 100.0);
                    self.status_time = f64::MAX;
                }
                return;
            }
            self.puck_drag = None;
            self.status_time = ctx.input(|i| i.time) + 0.9;
            return;
        }

        if !over_canvas && self.stroke.is_none() && self.drag_tool.is_none() {
            return;
        }

        // Open lagoon by right-click on the canvas
        if secondary_pressed && over_canvas && !want_ui {
            self.lagoon = Some(LagoonState { center: pointer.unwrap_or(lag_center) });
            return;
        }

        if primary_pressed && !want_ui && !over_overlay {
            if let Some(p) = pointer {
                // Lagoon arc (bottom-left): undo / redo / brush library / color editor / radial menu
                if self.show_lagoon {
                    for (i, (bp, _)) in lag_buttons.iter().enumerate() {
                        if p.distance(*bp) <= 21.0 {
                            match i {
                                0 => self.undo(),
                                1 => self.redo(),
                                2 => self.show_brush_library = true,
                                3 => self.show_color_editor = true,
                                _ => {
                                    let c = Pos2::new(canvas.left() + 250.0, (canvas.bottom() - 240.0).max(canvas.top() + 110.0));
                                    self.lagoon = Some(LagoonState { center: c });
                                }
                            }
                            return;
                        }
                    }
                    let v = p - lag_center;
                    let ang = v.y.atan2(v.x);
                    let dist = v.length();
                    if ang >= -std::f32::consts::FRAC_PI_2 - 0.08 && ang <= 0.08 && dist >= 118.0 && dist <= 202.0 {
                        let c = Pos2::new(canvas.left() + 250.0, (canvas.bottom() - 240.0).max(canvas.top() + 110.0));
                        self.lagoon = Some(LagoonState { center: c });
                        return;
                    }
                }
                // Brush Puck: press starts a size / opacity drag
                if self.show_brush_puck && p.distance(brush_puck) <= 43.0 {
                    let params = self.active_params();
                    self.puck_drag = Some(PuckDrag { start: p, base_size: params.size, base_opacity: params.opacity });
                    return;
                }
                // Color Puck: main disc opens the Color Editor, the small disc swaps fg / bg
                if self.show_color_puck {
                    let sec = Pos2::new(color_puck.x + 19.0, color_puck.y + 19.0);
                    if p.distance(sec) <= 13.0 {
                        let fg = self.fg;
                        let bg = self.bg;
                        self.bg = fg;
                        self.set_fg(bg);
                        self.toast(ctx, "Swapped foreground / background colours");
                        return;
                    }
                    let d = p.distance(color_puck);
                    if d >= 28.0 && d <= 41.0 {
                        let v = p - color_puck;
                        let h = ((v.y.atan2(v.x) / std::f32::consts::TAU) + 0.5).rem_euclid(1.0);
                        let (_, s, val) = crate::ui::hsv_of(self.fg);
                        let rgb = crate::ui::rgb_of(h, s.max(0.6), val.max(0.6));
                        self.set_fg(rgb);
                        self.hue_drag = true;
                        self.status = format!("Hue {:.0}°  ·  {}", h * 360.0, crate::ui::hex(rgb));
                        self.status_time = f64::MAX;
                        return;
                    }
                    if d < 28.0 {
                        self.show_color_editor = !self.show_color_editor;
                        return;
                    }
                }
            }
        }

        if want_ui && self.stroke.is_none() && self.drag_tool.is_none() {
            return;
        }

        let doc_pos = pointer.map(|p| self.screen_to_doc(canvas, p));

        if primary_pressed && !want_ui {
            if let Some((x, y)) = doc_pos {
                self.on_pointer_down(ctx, x, y, shift, modifiers.alt);
            }
        } else if primary_down {
            if self.stroke.is_some() || self.drag_tool.is_some() {
                if !moves.is_empty() {
                    for sp in &moves {
                        let (x, y) = self.screen_to_doc(canvas, *sp);
                        self.on_pointer_move(ctx, x, y, shift, modifiers.alt);
                    }
                } else if let Some((x, y)) = doc_pos {
                    self.on_pointer_move(ctx, x, y, shift, modifiers.alt);
                }
            }
        }
        if primary_released {
            if self.stroke.is_some() || self.drag_tool.is_some() {
                let end = doc_pos.unwrap_or((0.0, 0.0));
                self.on_pointer_up(ctx, end.0, end.1, modifiers.alt);
            }
        }
    }

    fn begin_layer_edit(&mut self) -> Option<Vec<u8>> {
        let a = self.doc.active;
        let layer = self.doc.layers.get(a)?;
        if layer.locked {
            self.toast_ctx("Layer is locked");
            return None;
        }
        Some(layer.px.clone())
    }

    fn toast_ctx(&mut self, msg: &str) {
        self.status = msg.to_string();
        // status_time is updated in ui via ctx; here just leave visible (ui sets 0 so it persists until next toast)
        self.status_time = f64::MAX;
    }

    fn on_pointer_down(&mut self, ctx: &egui::Context, x: f32, y: f32, shift: bool, alt: bool) {
        self.sel_op = if shift {
            SelectOp::Add
        } else if alt {
            SelectOp::Subtract
        } else {
            SelectOp::Replace
        };
        self.drag_start = Some((x, y));
        self.drag_current = Some((x, y));
        self.stroke_origin = (x, y);
        match self.tool {
            Tool::Brush | Tool::Eraser | Tool::Smudge => {
                let before = match self.begin_layer_edit() {
                    Some(b) => b,
                    None => return,
                };
                let params = self.active_params();
                let mut stroke = Stroke::new(&params, self.fg, params.opacity, (ctx.input(|i| i.time) * 1000.0) as u64 + 17, self.sym);
                if self.tool == Tool::Brush {
                    if let Some(st) = self.presets.get(self.brush_idx).and_then(|p| p.stamp.clone()) {
                        stroke.set_stamp(Some(st));
                    }
                }
                let a = self.doc.active;
                let w = self.doc.width;
                let h = self.doc.height;
                let mask_owned = self.selection.as_ref().map(|s| s.mask.clone());
                let ctxd = crate::brush::DabCtx { w, h, selection: mask_owned.as_deref(), symmetry: self.sym };
                let x = x.clamp(0.0, w as f32 - 0.001);
                let y = y.clamp(0.0, h as f32 - 0.001);
                self.stroke_smooth = Some((x, y));
                {
                    let layer = &mut self.doc.layers[a];
                    stroke.begin(layer, &ctxd, x, y);
                }
                if let Some(b) = stroke.bbox {
                    self.mark_dirty((b.0.saturating_sub(1), b.1.saturating_sub(1), b.2 + 1, b.3 + 1));
                }
                self.stroke = Some(stroke);
                self.stroke_before = Some(before);
                self.stroke_layer = a;
                self.drag_tool = None;
            }
            Tool::Pick => {
                let w = self.doc.width;
                let h = self.doc.height;
                let ix = x.floor() as i64;
                let iy = y.floor() as i64;
                if ix >= 0 && iy >= 0 && (ix as usize) < w && (iy as usize) < h {
                    let i = (iy as usize * w + ix as usize) * 4;
                    if i + 3 < self.cache.len() {
                        let c = [self.cache[i], self.cache[i + 1], self.cache[i + 2]];
                        self.set_fg(c);
                        self.push_history_color(c);
                        self.toast(ctx, format!("Picked #{:02X}{:02X}{:02X}", c[0], c[1], c[2]));
                    }
                }
            }
            Tool::Bucket => {
                let before = match self.begin_layer_edit() {
                    Some(b) => b,
                    None => return,
                };
                let a = self.doc.active;
                let w = self.doc.width;
                let h = self.doc.height;
                let ix = x.floor().clamp(0.0, (w - 1) as f32) as usize;
                let iy = y.floor().clamp(0.0, (h - 1) as f32) as usize;
                let color = [self.fg[0], self.fg[1], self.fg[2], 255];
                let tol = self.tolerance;
                let mask_owned = self.selection.as_ref().map(|s| s.mask.clone());
                let bbox = {
                    let layer = &mut self.doc.layers[a];
                    tools::flood_fill(layer, w, h, ix, iy, color, tol, mask_owned.as_deref())
                };
                self.history.record_layer_change(a, &before, &mut self.doc);
                if let Some(b) = bbox {
                    self.mark_dirty((b.0.saturating_sub(1), b.1.saturating_sub(1), b.2 + 1, b.3 + 1));
                }
                self.push_history_color(self.fg);
                self.drag_tool = None;
                let _ = ctx;
            }
            Tool::Gradient => {
                self.drag_tool = Some(Tool::Gradient);
                self.drag_before = self.begin_layer_edit();
                if self.drag_before.is_none() {
                    self.drag_tool = None;
                }
            }
            Tool::Line | Tool::Rect | Tool::Ellipse => {
                self.drag_tool = Some(self.tool);
                self.drag_before = self.begin_layer_edit();
                if self.drag_before.is_none() {
                    self.drag_tool = None;
                }
            }
            Tool::SelectRect | Tool::SelectEllipse | Tool::Crop => {
                self.drag_tool = Some(self.tool);
                self.lasso_pts.clear();
            }
            Tool::Lasso => {
                self.drag_tool = Some(Tool::Lasso);
                self.lasso_pts.clear();
                self.lasso_pts.push((x, y));
            }
            Tool::MagicWand => {
                let w = self.doc.width;
                let h = self.doc.height;
                let ix = x.floor().clamp(0.0, (w - 1) as f32) as usize;
                let iy = y.floor().clamp(0.0, (h - 1) as f32) as usize;
                let tol = self.tolerance;
                let src = self.cache.clone();
                let op = self.sel_op;
                let new = tools::magic_wand_mask(&src, w, h, ix, iy, tol, true);
                if op == SelectOp::Subtract && self.selection.is_none() {
                    self.toast(ctx, "Nothing to subtract from — make a selection first");
                } else {
                    self.selection = tools::combine_selection(self.selection.take(), new, op, w, h);
                    match (op, self.selection.is_some()) {
                        (SelectOp::Add, true) => self.toast(ctx, "Added to selection"),
                        (SelectOp::Subtract, true) => self.toast(ctx, "Subtracted from selection"),
                        (SelectOp::Subtract, false) => self.toast(ctx, "Selection cleared"),
                        (_, true) => self.toast(ctx, "Magic Wand selection — Ctrl+D to deselect"),
                        (_, false) => self.toast(ctx, "No matching area"),
                    }
                }
                self.drag_tool = None;
            }
            Tool::Move => {
                self.drag_tool = Some(Tool::Move);
                self.drag_before = self.begin_layer_edit();
                if self.drag_before.is_none() {
                    self.drag_tool = None;
                }
            }
            Tool::Text => {
                let size = self.active_params().size.max(16.0) * 3.0;
                self.text_draft = Some(TextDraft {
                    x,
                    y,
                    text: String::new(),
                    size: size.clamp(16.0, 240.0),
                    bold: false,
                });
                self.drag_tool = None;
            }
        }
    }

    fn on_pointer_move(&mut self, ctx: &egui::Context, x: f32, y: f32, shift: bool, alt: bool) {
        self.drag_current = Some((x, y));
        if self.stroke.is_some() {
            let w = self.doc.width;
            let h = self.doc.height;
            let mask_owned = self.selection.as_ref().map(|s| s.mask.clone());
            let ctxd = crate::brush::DabCtx { w, h, selection: mask_owned.as_deref(), symmetry: self.sym };
            let a = self.stroke_layer;
            let layer = &mut self.doc.layers[a];
            if shift {
                // Straight line from the stroke origin: restore the layer and redraw the segment.
                if let Some(before) = &self.stroke_before {
                    layer.px.copy_from_slice(before);
                }
                if let Some(s) = &mut self.stroke {
                    s.bbox = None;
                    s.begin(layer, &ctxd, self.stroke_origin.0, self.stroke_origin.1);
                    s.to(layer, &ctxd, x, y);
                    s.finish(layer, &ctxd);
                    if let Some(b) = s.bbox {
                        self.mark_dirty((b.0.saturating_sub(1), b.1.saturating_sub(1), b.2 + 1, b.3 + 1));
                    }
                }
            } else if let Some(s) = &mut self.stroke {
                let stab = s.params.stabilizer;
                let (tx, ty) = if stab > 0.01 {
                    // Exponential smoothing: heavier stabilizer = smoother, laggier line.
                    let k = (1.0 - stab * 0.92).clamp(0.03, 1.0);
                    let (ox, oy) = self.stroke_smooth.unwrap_or((x, y));
                    let nx = ox + (x - ox) * k;
                    let ny = oy + (y - oy) * k;
                    self.stroke_smooth = Some((nx, ny));
                    (nx, ny)
                } else {
                    (x, y)
                };
                s.to(layer, &ctxd, tx, ty);
                if let Some(b) = s.bbox {
                    self.mark_dirty((b.0.saturating_sub(1), b.1.saturating_sub(1), b.2 + 1, b.3 + 1));
                }
            }
        }
        if self.drag_tool == Some(Tool::Lasso) {
            if let Some(&(lx, ly)) = self.lasso_pts.last() {
                if (lx - x).powi(2) + (ly - y).powi(2) > 4.0 {
                    self.lasso_pts.push((x, y));
                }
            }
        }
        let _ = alt;
        let _ = ctx;
    }

    fn on_pointer_up(&mut self, ctx: &egui::Context, x: f32, y: f32, alt: bool) {
        self.drag_current = Some((x, y));
        if let Some(mut stroke) = self.stroke.take() {
            let a = self.stroke_layer;
            // Complete the pending curve half-segment at the release point; stabilized
            // strokes also catch up to the cursor before closing.
            if stroke.active && a < self.doc.layers.len() {
                let w = self.doc.width;
                let h = self.doc.height;
                let bbox = {
                    let mask_owned = self.selection.as_ref().map(|s| s.mask.clone());
                    let ctxd = crate::brush::DabCtx { w, h, selection: mask_owned.as_deref(), symmetry: self.sym };
                    let layer = &mut self.doc.layers[a];
                    if stroke.params.stabilizer > 0.01 {
                        stroke.to(layer, &ctxd, x, y);
                    }
                    stroke.finish(layer, &ctxd);
                    stroke.bbox
                };
                if let Some(b) = bbox {
                    self.mark_dirty((b.0.saturating_sub(1), b.1.saturating_sub(1), b.2 + 1, b.3 + 1));
                }
            }
            self.stroke_smooth = None;
            if let Some(before) = self.stroke_before.take() {
                self.history.record_layer_change(self.stroke_layer, &before, &mut self.doc);
                if let Some(b) = stroke.bbox {
                    self.mark_dirty((b.0.saturating_sub(1), b.1.saturating_sub(1), b.2 + 1, b.3 + 1));
                }
            }
            self.drag_tool = None;
            self.drag_start = None;
            return;
        }
        let Some(drag_tool) = self.drag_tool.take() else {
            self.drag_start = None;
            return;
        };
        let start = self.drag_start.unwrap_or((x, y));
        let w = self.doc.width;
        let h = self.doc.height;
        let a = self.doc.active;
        match drag_tool {
            Tool::Line | Tool::Rect | Tool::Ellipse => {
                let before = match self.drag_before.take() {
                    Some(b) => b,
                    None => {
                        self.drag_start = None;
                        return;
                    }
                };
                let thickness = self.active_params().size.max(1.0);
                let color = [self.fg[0], self.fg[1], self.fg[2], 255];
                let mask_owned = self.selection.as_ref().map(|s| s.mask.clone());
                let bbox = {
                    let layer = &mut self.doc.layers[a];
                    match drag_tool {
                        Tool::Line => tools::raster_line(layer, w, h, start.0, start.1, x, y, thickness, color, mask_owned.as_deref()),
                        Tool::Rect => tools::raster_rect(layer, w, h, start.0, start.1, x, y, thickness, color, mask_owned.as_deref()),
                        _ => tools::raster_ellipse(layer, w, h, start.0, start.1, x, y, thickness, color, mask_owned.as_deref()),
                    }
                };
                self.history.record_layer_change(a, &before, &mut self.doc);
                if let Some(b) = bbox {
                    self.mark_dirty((b.0.saturating_sub(1), b.1.saturating_sub(1), b.2 + 1, b.3 + 1));
                }
                self.push_history_color(self.fg);
            }
            Tool::Gradient => {
                let before = match self.drag_before.take() {
                    Some(b) => b,
                    None => {
                        self.drag_start = None;
                        return;
                    }
                };
                let ca = [self.fg[0], self.fg[1], self.fg[2], 255];
                let cb = if alt { [self.bg[0], self.bg[1], self.bg[2], 255] } else { [self.fg[0], self.fg[1], self.fg[2], 0] };
                let mask_owned = self.selection.as_ref().map(|s| s.mask.clone());
                let bbox = {
                    let layer = &mut self.doc.layers[a];
                    tools::apply_gradient(layer, w, h, start, (x, y), ca, cb, mask_owned.as_deref())
                };
                self.history.record_layer_change(a, &before, &mut self.doc);
                if let Some(b) = bbox {
                    self.mark_dirty((b.0.saturating_sub(1), b.1.saturating_sub(1), b.2 + 1, b.3 + 1));
                }
            }
            Tool::SelectRect | Tool::SelectEllipse | Tool::Lasso => {
                let new = match drag_tool {
                    Tool::SelectRect => tools::rect_selection(w, h, start.0, start.1, x, y),
                    Tool::SelectEllipse => tools::ellipse_selection(w, h, start.0, start.1, x, y),
                    _ => {
                        let sel = tools::polygon_selection(w, h, &self.lasso_pts);
                        self.lasso_pts.clear();
                        sel
                    }
                };
                let op = self.sel_op;
                if op == SelectOp::Subtract && self.selection.is_none() {
                    self.toast(ctx, "Nothing to subtract from — make a selection first");
                } else {
                    self.selection = tools::combine_selection(self.selection.take(), new, op, w, h);
                    match (op, self.selection.is_some()) {
                        (SelectOp::Replace, false) => self.toast(ctx, "Selection cleared"),
                        (SelectOp::Add, true) => self.toast(ctx, "Added to selection"),
                        (SelectOp::Subtract, true) => self.toast(ctx, "Subtracted from selection"),
                        (SelectOp::Subtract, false) => self.toast(ctx, "Selection cleared"),
                        _ => {}
                    }
                }
            }
            Tool::Crop => {
                let ax = start.0.min(x);
                let ay = start.1.min(y);
                let bx = start.0.max(x);
                let by = start.1.max(y);
                if bx - ax > 4.0 && by - ay > 4.0 {
                    self.crop_rect = Some((ax, ay, bx, by));
                    self.toast(ctx, "Crop area set — press Enter or the Crop button to apply");
                }
            }
            Tool::Move => {
                if let Some(before) = self.drag_before.take() {
                    let dx = (x - start.0).round() as i32;
                    let dy = (y - start.1).round() as i32;
                    if dx != 0 || dy != 0 {
                        let mask = self.selection_mask().map(|m| m.to_vec());
                        {
                            let layer = &mut self.doc.layers[a];
                            tools::move_layer_masked(layer, w, h, dx, dy, mask.as_deref());
                        }
                        if let Some(sel) = &mut self.selection {
                            tools::shift_mask(&mut sel.mask, w, h, dx, dy);
                            sel.recompute_bounds(w, h);
                        }
                        self.history.record_layer_change(a, &before, &mut self.doc);
                        self.mark_full_dirty();
                    }
                }
            }
            _ => {}
        }
        self.drag_start = None;
    }

    // ---------- lagoon actions ----------

    pub fn lagoon_items() -> [(&'static str, &'static str); 8] {
        [
            ("Undo", "↶"),
            ("Redo", "↷"),
            ("Brushes", "✎"),
            ("Colors", "◑"),
            ("Layers", "▤"),
            ("Fit", "⇱"),
            ("Save PNG", "⬇"),
            ("Prefs", "⚙"),
        ]
    }

    pub fn lagoon_hit(&self, p: Pos2) -> Option<usize> {
        let c = self.lagoon.as_ref()?.center;
        let d = p - c;
        let dist = d.length();
        if dist < 34.0 {
            return Some(8); // center = close
        }
        if dist > 150.0 {
            return None;
        }
        let ang = d.y.atan2(d.x);
        for i in 0..8 {
            let a = -std::f32::consts::FRAC_PI_2 + i as f32 * std::f32::consts::TAU / 8.0;
            let ip = c + Vec2::new(a.cos(), a.sin()) * 96.0;
            if p.distance(ip) < 30.0 {
                return Some(i);
            }
        }
        let _ = ang;
        None
    }

    fn run_lagoon_action(&mut self, _ctx: &egui::Context, action: usize) {
        match action {
            0 => self.undo(),
            1 => self.redo(),
            2 => self.show_brush_library = true,
            3 => self.show_color_editor = true,
            4 => self.show_layers = !self.show_layers,
            5 => {
                let r = self.last_canvas;
                self.fit_view(r);
            }
            6 => self.dialog = Some(self.make_dialog_now(DialogKind::ExportPng)),
            7 => self.show_prefs = true,
            _ => {}
        }
    }

    pub fn make_dialog_now(&self, kind: DialogKind) -> DialogState {
        let default_name = match kind {
            DialogKind::OpenProject => format!("{}.skcraft", self.doc.name),
            DialogKind::OpenImage => "image.png".to_string(),
            DialogKind::SaveProject => format!("{}.skcraft", self.doc.name),
            DialogKind::ExportPng => format!("{}.png", self.doc.name),
            DialogKind::ExportTiff => format!("{}.tiff", self.doc.name),
            DialogKind::OpenBrushes => "brushes.skbrushes".to_string(),
        };
        let dir = self
            .dialog
            .as_ref()
            .map(|d| d.dir.clone())
            .or_else(|| std::env::current_dir().ok())
            .unwrap_or_else(|| PathBuf::from("."));
        let mut st = DialogState { kind, dir, name: default_name, entries: Vec::new(), error: String::new() };
        st.refresh();
        st
    }

    fn handle_shortcuts(&mut self, ctx: &egui::Context) {
        if ctx.wants_keyboard_input() {
            return;
        }
        // egui turns Ctrl+C / Ctrl+X / Ctrl+V into dedicated clipboard events.
        let (ev_copy, ev_cut, ev_paste) = ctx.input(|i| {
            let (mut c, mut x, mut v) = (false, false, false);
            for e in &i.events {
                match e {
                    egui::Event::Copy => c = true,
                    egui::Event::Cut => x = true,
                    egui::Event::Paste(_) => v = true,
                    _ => {}
                }
            }
            (c, x, v)
        });
        if ev_copy {
            self.copy_selection(ctx);
        }
        if ev_cut {
            self.cut_selection(ctx);
        }
        if ev_paste {
            self.paste_clipboard(ctx);
        }
        let (ctrl, shift, keys) = ctx.input(|i| {
            (
                i.modifiers.ctrl || i.modifiers.command,
                i.modifiers.shift,
                i.keys_down.clone(),
            )
        });
        let _ = keys;
        if self.space_down != ctx.input(|i| i.key_down(egui::Key::Space)) {
            self.space_down = ctx.input(|i| i.key_down(egui::Key::Space));
        }
        if ctrl {
            if ctx.input(|i| i.key_pressed(egui::Key::Z)) {
                if shift {
                    self.redo();
                } else {
                    self.undo();
                }
            }
            if ctx.input(|i| i.key_pressed(egui::Key::Y)) {
                self.redo();
            }
            if ctx.input(|i| i.key_pressed(egui::Key::N)) {
                self.new_document(1280, 800);
            }
            if ctx.input(|i| i.key_pressed(egui::Key::O)) {
                self.dialog = Some(self.make_dialog_now(DialogKind::OpenProject));
            }
            if ctx.input(|i| i.key_pressed(egui::Key::S)) {
                if shift {
                    self.dialog = Some(self.make_dialog_now(DialogKind::ExportPng));
                } else if let Some(p) = self.doc.file.clone() {
                    self.save_project_path(ctx, &p);
                } else {
                    self.dialog = Some(self.make_dialog_now(DialogKind::SaveProject));
                }
            }
            if ctx.input(|i| i.key_pressed(egui::Key::E)) {
                self.dialog = Some(self.make_dialog_now(DialogKind::ExportPng));
            }
            if ctx.input(|i| i.key_pressed(egui::Key::D)) {
                self.selection = None;
            }
            if ctx.input(|i| i.key_pressed(egui::Key::A)) {
                self.select_all(ctx);
            }
            if shift && ctx.input(|i| i.key_pressed(egui::Key::I)) {
                self.invert_selection(ctx);
            }
            // Ctrl+C / Ctrl+X / Ctrl+V are delivered as egui clipboard events (handled above).
        } else {
            if ctx.input(|i| i.key_pressed(egui::Key::OpenBracket)) {
                let p = self.active_params_mut();
                p.size = (p.size * 0.9).clamp(1.0, 800.0);
            }
            if ctx.input(|i| i.key_pressed(egui::Key::CloseBracket)) {
                let p = self.active_params_mut();
                p.size = (p.size * 1.1).clamp(1.0, 800.0);
            }
            if ctx.input(|i| i.key_pressed(egui::Key::Escape)) {
                self.lagoon = None;
                self.crop_rect = None;
                self.text_draft = None;
            }
            if ctx.input(|i| i.key_pressed(egui::Key::Enter)) {
                if self.crop_rect.is_some() {
                    self.apply_crop(ctx);
                }
            }
            if ctx.input(|i| i.key_pressed(egui::Key::Delete)) || ctx.input(|i| i.key_pressed(egui::Key::Backspace)) {
                self.delete_selection(ctx);
            }
            // tool shortcuts
            let single = ctx.input(|i| {
                i.events.iter().any(|e| matches!(e, egui::Event::Key { pressed: true, .. }))
            });
            if single {
                for t in Tool::ALL {
                    let key = match t.shortcut().chars().next() {
                        Some(c) => match c {
                            'B' => egui::Key::B,
                            'E' => egui::Key::E,
                            'S' => egui::Key::S,
                            'I' => egui::Key::I,
                            'F' => egui::Key::F,
                            'G' => egui::Key::G,
                            'L' => egui::Key::L,
                            'R' => egui::Key::R,
                            'O' => egui::Key::O,
                            'M' => egui::Key::M,
                            'N' => egui::Key::N,
                            'Q' => egui::Key::Q,
                            'W' => egui::Key::W,
                            'V' => egui::Key::V,
                            'T' => egui::Key::T,
                            'C' => egui::Key::C,
                            _ => continue,
                        },
                        None => continue,
                    };
                    // skip C (crop) when Ctrl is held (already handled above)
                    if ctx.input(|i| i.key_pressed(key)) {
                        self.set_tool(t);
                        break;
                    }
                }
            }
            if ctx.input(|i| i.key_pressed(egui::Key::Num0)) {
                let r = self.last_canvas;
                self.fit_view(r);
            }
            if ctx.input(|i| i.key_pressed(egui::Key::Num1)) {
                self.zoom = 1.0;
            }
        }
    }

    pub fn set_tool(&mut self, t: Tool) {
        if self.tool != t {
            // restore nothing; just switch
        }
        self.tool = t;
        if t != Tool::Crop {
            // keep crop rect until applied/cancelled? cancelling on tool switch is friendly
            self.crop_rect = None;
        }
        self.drag_tool = None;
        self.stroke = None;
        self.stroke_before = None;
    }

    pub fn delete_selection(&mut self, ctx: &egui::Context) {
        let a = self.doc.active;
        let w = self.doc.width;
        let h = self.doc.height;
        let before = match self.begin_layer_edit() {
            Some(b) => b,
            None => return,
        };
        let mask = self.selection.as_ref().map(|s| s.mask.clone());
        let bbox = {
            let layer = &mut self.doc.layers[a];
            tools::clear_mask(layer, w, h, mask.as_deref())
        };
        self.history.record_layer_change(a, &before, &mut self.doc);
        if let Some(b) = bbox {
            self.mark_dirty((b.0.saturating_sub(1), b.1.saturating_sub(1), b.2 + 1, b.3 + 1));
        }
        let _ = ctx;
    }

    pub fn fill_selection_with_fg(&mut self, ctx: &egui::Context) {
        let a = self.doc.active;
        let w = self.doc.width;
        let h = self.doc.height;
        let before = match self.begin_layer_edit() {
            Some(b) => b,
            None => return,
        };
        let Some(mask) = self.selection.as_ref().map(|s| s.mask.clone()) else {
            self.toast(ctx, "No selection");
            return;
        };
        let color = [self.fg[0], self.fg[1], self.fg[2], 255];
        let bbox = {
            let layer = &mut self.doc.layers[a];
            tools::fill_selection(layer, w, h, &mask, color)
        };
        self.history.record_layer_change(a, &before, &mut self.doc);
        if let Some(b) = bbox {
            self.mark_dirty((b.0.saturating_sub(1), b.1.saturating_sub(1), b.2 + 1, b.3 + 1));
        }
    }

    pub fn select_all(&mut self, ctx: &egui::Context) {
        self.selection = Some(tools::Selection::select_all(self.doc.width, self.doc.height));
        self.toast(ctx, "Selected the whole canvas");
    }

    pub fn invert_selection(&mut self, ctx: &egui::Context) {
        let w = self.doc.width;
        let h = self.doc.height;
        if self.selection.is_none() {
            self.selection = Some(tools::Selection::select_all(w, h));
            self.toast(ctx, "No selection — selected the whole canvas");
            return;
        }
        let active = if let Some(sel) = &mut self.selection {
            sel.invert(w, h);
            sel.is_active()
        } else {
            false
        };
        if active {
            self.toast(ctx, "Selection inverted");
        } else {
            self.selection = None;
            self.toast(ctx, "Selection cleared");
        }
    }

    /// Import a `.skbrushes` pack: every brush is appended to the library in the "Imported" group.
    pub fn import_brushes_path(&mut self, ctx: &egui::Context, path: &std::path::Path) -> bool {
        match crate::skbrushes::import_file(path) {
            Ok(list) => {
                let mut added = 0usize;
                let mut stamped = 0usize;
                for b in list {
                    if self.presets.len() >= 256 {
                        break;
                    }
                    let base = b.name.clone();
                    let mut name = base.clone();
                    let mut k = 2;
                    while self.presets.iter().any(|p| p.name == name) {
                        name = format!("{} ({})", base, k);
                        k += 1;
                    }
                    if b.stamp.is_some() {
                        stamped += 1;
                    }
                    let mut preset = crate::brush::BrushPreset::new(&name, crate::brush::IMPORTED_GROUP, b.params);
                    preset.builtin = false;
                    preset.stamp = b.stamp;
                    self.presets.push(preset);
                    added += 1;
                }
                if let Some(gi) = crate::brush::preset_groups().iter().position(|g| *g == crate::brush::IMPORTED_GROUP) {
                    self.lib_group = gi;
                }
                let fname = path.file_name().map(|s| s.to_string_lossy().to_string()).unwrap_or_default();
                self.toast(ctx, format!("Imported {added} brushes ({stamped} stamped) from {fname}"));
                added > 0
            }
            Err(e) => {
                self.toast(ctx, format!("Brush import failed: {e}"));
                false
            }
        }
    }

    /// Open a file from the recent list (project, or image import for PNG/JPEG).
    pub fn open_recent_path(&mut self, ctx: &egui::Context, path: &std::path::Path) -> bool {
        if !path.exists() {
            self.recent_files = store::load_recent();
            self.toast(ctx, format!("File no longer exists: {}", path.display()));
            return false;
        }
        let ext = path.extension().map(|e| e.to_string_lossy().to_lowercase()).unwrap_or_default();
        if ext == "skcraft" {
            return self.open_project_path(ctx, path);
        }
        match io::import_image(path) {
            Ok(doc) => {
                self.doc = doc;
                self.history.clear();
                self.selection = None;
                self.crop_rect = None;
                self.resize_buffers();
                self.view_ready = false;
                self.recent_files = store::add_recent(path);
                self.toast(ctx, format!("Imported {}", path.display()));
                true
            }
            Err(e) => {
                self.toast(ctx, e);
                false
            }
        }
    }

    /// Restore the autosave snapshot found at startup.
    pub fn restore_autosave(&mut self, ctx: &egui::Context, path: &std::path::Path) {
        match io::load_project(path) {
            Ok(mut doc) => {
                doc.file = None;
                doc.modified = true;
                doc.name = "Recovered".to_string();
                self.doc = doc;
                self.history.clear();
                self.selection = None;
                self.crop_rect = None;
                self.stroke = None;
                self.resize_buffers();
                self.view_ready = false;
                self.recover_prompt = None;
                self.last_autosave = ctx.input(|i| i.time);
                self.toast(ctx, "Recovered unsaved work — save it to a project file");
            }
            Err(e) => {
                self.recover_prompt = None;
                store::clear_autosave();
                self.toast(ctx, format!("Could not recover autosave: {e}"));
            }
        }
    }

    /// Periodically write an autosave snapshot while the document has unsaved changes.
    fn tick_autosave(&mut self, ctx: &egui::Context) {
        if !self.autosave_enabled || self.screenshot_path.is_some() || self.recover_prompt.is_some() {
            return;
        }
        if !self.doc.modified {
            return;
        }
        let now = ctx.input(|i| i.time);
        if now - self.last_autosave < 15.0 {
            ctx.request_repaint_after(std::time::Duration::from_secs(3));
            return;
        }
        if let Some(path) = store::autosave_path() {
            if let Some(dir) = path.parent() {
                let _ = std::fs::create_dir_all(dir);
            }
            if io::save_project(&self.doc, &path).is_ok() {
                self.last_autosave = now;
                self.status = "Autosaved".to_string();
                self.status_time = now + 1.5;
            }
        }
        ctx.request_repaint_after(std::time::Duration::from_secs(5));
    }

    pub fn place_text(&mut self, ctx: &egui::Context, draft: &TextDraft) {
        let a = self.doc.active;
        let w = self.doc.width;
        let h = self.doc.height;
        let before = match self.begin_layer_edit() {
            Some(b) => b,
            None => return,
        };
        let color = [self.fg[0], self.fg[1], self.fg[2], 255];
        let mask = self.selection.as_ref().map(|s| s.mask.clone());
        let bbox = {
            let layer = &mut self.doc.layers[a];
            fonts::rasterize_text(layer, w, h, &draft.text, draft.x, draft.y, draft.size, color, draft.bold, mask.as_deref())
        };
        self.history.record_layer_change(a, &before, &mut self.doc);
        if let Some(b) = bbox {
            self.mark_dirty((b.0.saturating_sub(1), b.1.saturating_sub(1), b.2 + 1, b.3 + 1));
        }
        self.toast(ctx, "Text placed");
    }

    // ---------- screenshot ----------

    fn handle_screenshot(&mut self, ctx: &egui::Context) {
        let Some(path) = self.screenshot_path.clone() else { return };
        ctx.request_repaint();
        self.frame_count += 1;
        if !self.shot_requested && self.frame_count >= 120 {
            self.shot_requested = true;
            SHOT_DONE.store(false, Ordering::SeqCst);
            ctx.send_viewport_cmd(egui::ViewportCommand::Screenshot(egui::UserData::default()));
            self.shot_requested = true;
        }
        if self.shot_requested && !SHOT_DONE.load(Ordering::SeqCst) {
            let shot: Option<std::sync::Arc<egui::ColorImage>> = ctx.input(|i| {
                let mut found = None;
                for e in &i.events {
                    if let egui::Event::Screenshot { image, .. } = e {
                        found = Some(image.clone());
                    }
                }
                found
            });
            if let Some(img) = shot {
                let img: &egui::ColorImage = &img;
                let [w, h] = img.size;
                let mut rgb = Vec::with_capacity(w * h * 3);
                for c in &img.pixels {
                    let [r, g, b, _a] = c.to_srgba_unmultiplied();
                    rgb.extend_from_slice(&[r, g, b]);
                }
                if let Some(img) = image::RgbImage::from_raw(w as u32, h as u32, rgb) {
                    if let Some(parent) = path.parent() {
                        let _ = std::fs::create_dir_all(parent);
                    }
                    let _ = img.save(&path);
                }
                SHOT_DONE.store(true, Ordering::SeqCst);
            }
        }
        if self.shot_requested && (SHOT_DONE.load(Ordering::SeqCst) || self.frame_count > 400) {
            self.exit_requested = true;
            ctx.send_viewport_cmd(egui::ViewportCommand::Close);
        }
    }
}

impl eframe::App for SketchApp {
    fn update(&mut self, ctx: &egui::Context, _frame: &mut eframe::Frame) {
        self.sync_texture(ctx);
        self.handle_shortcuts(ctx);
        self.tick_autosave(ctx);

        // Window title mirrors the original: "Name - project @ zoom%"
        let title = format!("Sketchcraft - {} @ {:.1}%", self.doc.name, self.zoom * 100.0);
        if title != self.last_title {
            self.last_title = title.clone();
            ctx.send_viewport_cmd(egui::ViewportCommand::Title(title));
        }

        egui::TopBottomPanel::top("menubar")
            .frame(egui::Frame::NONE.fill(Color32::from_rgb(0xFA, 0xFA, 0xFB)).inner_margin(egui::Margin::symmetric(6, 1)))
            .show(ctx, |ui| self.ui_menubar(ui, ctx));

        if self.show_toolbar {
            egui::TopBottomPanel::top("toolbar")
                .frame(egui::Frame::NONE.fill(WORKSPACE_BG).inner_margin(egui::Margin::symmetric(0, 7)))
                .show(ctx, |ui| self.ui_toolbar(ui, ctx));
        }

        // Canvas fills the rest of the window; panels float above it like the original.
        egui::CentralPanel::default()
            .frame(egui::Frame::NONE.fill(WORKSPACE_BG))
            .show(ctx, |ui| {
                self.ui_canvas(ui, ctx);
            });

        self.ui_windows(ctx);

        // Keep the toast overlay fading out on time.
        if !self.status.is_empty() && self.status_time != f64::MAX {
            ctx.request_repaint_after(std::time::Duration::from_millis(200));
        }
        self.handle_screenshot(ctx);
    }
}

// ---------- colour space helpers ----------

pub fn rgb_to_hsv(rgb: [u8; 3]) -> (f32, f32, f32) {
    let r = rgb[0] as f32 / 255.0;
    let g = rgb[1] as f32 / 255.0;
    let b = rgb[2] as f32 / 255.0;
    let max = r.max(g).max(b);
    let min = r.min(g).min(b);
    let d = max - min;
    let h = if d <= 1e-6 {
        0.0
    } else if max == r {
        (((g - b) / d).rem_euclid(6.0)) / 6.0
    } else if max == g {
        ((b - r) / d + 2.0) / 6.0
    } else {
        ((r - g) / d + 4.0) / 6.0
    };
    let s = if max <= 1e-6 { 0.0 } else { d / max };
    (h.rem_euclid(1.0), s, max)
}

pub fn hsv_to_rgb(h: f32, s: f32, v: f32) -> [u8; 3] {
    let h = h.rem_euclid(1.0) * 6.0;
    let c = v * s;
    let x = c * (1.0 - ((h % 2.0) - 1.0).abs());
    let (r, g, b) = match h as i32 {
        0 => (c, x, 0.0),
        1 => (x, c, 0.0),
        2 => (0.0, c, x),
        3 => (0.0, x, c),
        4 => (x, 0.0, c),
        _ => (c, 0.0, x),
    };
    let m = v - c;
    [((r + m) * 255.0 + 0.5) as u8, ((g + m) * 255.0 + 0.5) as u8, ((b + m) * 255.0 + 0.5) as u8]
}

impl DialogState {
    pub fn refresh(&mut self) {
        self.entries.clear();
        if let Ok(rd) = std::fs::read_dir(&self.dir) {
            let mut dirs: Vec<(String, bool)> = Vec::new();
            for e in rd.flatten() {
                let name = e.file_name().to_string_lossy().to_string();
                if name.starts_with('.') {
                    continue;
                }
                let is_dir = e.file_type().map(|t| t.is_dir()).unwrap_or(false);
                dirs.push((name, is_dir));
            }
            dirs.sort_by(|a, b| b.1.cmp(&a.1).then(a.0.to_lowercase().cmp(&b.0.to_lowercase())));
            self.entries = dirs;
        }
        self.error.clear();
    }
}

// keep unused imports referenced
#[allow(dead_code)]
fn _unused(_: Layer, _: BlendMode) {}
