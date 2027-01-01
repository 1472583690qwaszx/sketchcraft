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
    /// True once the pointer moved enough to count as a drag (a click opens the Brush Library).
    pub moved: bool,
    /// Locked axis (set once the drag direction is clear).
    pub axis: Option<DragAxis>,
}

/// Active drag inside the Color Puck disc (horizontal = saturation, vertical = value).
#[derive(Clone, Copy)]
pub struct SvDrag {
    pub start: Pos2,
    pub base_sat: f32,
    pub base_val: f32,
    /// False = still a click, so releasing opens the Color Editor.
    pub moved: bool,
    /// Locked axis: horizontal = saturation only, vertical = value only.
    pub axis: Option<DragAxis>,
}

/// A drag on a puck locks to the single axis the user started moving along, so a slightly
/// tilted gesture never changes both parameters at once.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum DragAxis {
    Horizontal,
    Vertical,
}

/// Decide which single axis a puck drag locks to. Returns `None` while the direction is still
/// ambiguous (tiny movement, or a nearly 45° diagonal before the drag is long enough).
pub fn lock_drag_axis(dx: f32, dy: f32) -> Option<DragAxis> {
    let ax = dx.abs();
    let ay = dy.abs();
    let m = ax.max(ay);
    if m < 3.5 {
        return None;
    }
    if ax >= ay * 1.25 {
        return Some(DragAxis::Horizontal);
    }
    if ay >= ax * 1.25 {
        return Some(DragAxis::Vertical);
    }
    if m >= 10.0 {
        return Some(if ax >= ay { DragAxis::Horizontal } else { DragAxis::Vertical });
    }
    None
}

/// Brush Puck values after a drag locked to `axis`:
/// horizontal = diameter (exponential), vertical = opacity. The other parameter stays untouched.
pub fn puck_values_after_drag(
    base_size: f32,
    base_opacity: f32,
    dx: f32,
    dy: f32,
    axis: Option<DragAxis>,
) -> (f32, f32) {
    match axis {
        Some(DragAxis::Horizontal) => ((base_size * (dx * 0.012).exp()).clamp(1.0, 800.0), base_opacity),
        Some(DragAxis::Vertical) => (base_size, (base_opacity - dy * 0.004).clamp(0.01, 1.0)),
        None => (base_size, base_opacity),
    }
}

/// Colour Puck disc values after a drag locked to `axis`: horizontal = saturation, vertical = value.
pub fn sv_values_after_drag(
    hue: f32,
    base_sat: f32,
    base_val: f32,
    dx: f32,
    dy: f32,
    axis: Option<DragAxis>,
) -> ([u8; 3], f32, f32) {
    let (s, v) = match axis {
        Some(DragAxis::Horizontal) => ((base_sat + dx * 0.006).clamp(0.0, 1.0), base_val),
        Some(DragAxis::Vertical) => (base_sat, (base_val - dy * 0.006).clamp(0.0, 1.0)),
        None => (base_sat, base_val),
    };
    (crate::ui::rgb_of(hue, s, v), s, v)
}

/// Target of a component-position drag handled on the canvas.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum LayoutTarget {
    BrushPuck,
    ColorPuck,
}

#[derive(Clone, Copy)]
pub struct LayoutDrag {
    pub target: LayoutTarget,
    pub start_pointer: Pos2,
    pub start_off: Vec2,
}

/// Floating bar / panel dragged by its grip handle.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum PanelKind {
    Toolbar,
    Palette,
    Layers,
}

#[derive(Clone, Copy)]
pub struct UiDrag {
    pub panel: PanelKind,
    pub start_pointer: Pos2,
    pub start_pos: Pos2,
}

/// Inline rename dialog (layers and brush presets).
#[derive(Clone, Copy, PartialEq, Eq)]
pub enum RenameKind {
    Layer(usize),
    Brush(usize),
}

pub struct RenameDialog {
    pub kind: RenameKind,
    pub text: String,
    pub select_all: bool,
}

/// Actions available from the Layer Editor buttons and its right-click context menu.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum LayerAction {
    Add,
    Duplicate,
    Delete,
    MergeDown,
    MoveUp,
    MoveDown,
    ToggleVisible,
    ToggleLock,
    ToggleClip,
    Clear,
    Rename,
}

/// Groups of toolbar tools that share one slot and open a flyout on long-press / right-click.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum FlyoutKind {
    Select,
    Shapes,
    Zoom,
    Symmetry,
    Steady,
    Gradient,
    Bucket,
    Guides,
}

impl FlyoutKind {
    pub fn tools(self) -> &'static [Tool] {
        match self {
            // Like the original Sketchbook selection flyout: rectangle / ellipse / lasso / magic wand.
            FlyoutKind::Select => &[Tool::SelectRect, Tool::SelectEllipse, Tool::Lasso, Tool::MagicWand],
            FlyoutKind::Shapes => &[Tool::Line, Tool::Rect, Tool::Ellipse],
            _ => &[],
        }
    }
    pub fn label(self) -> &'static str {
        match self {
            FlyoutKind::Select => "选区工具",
            FlyoutKind::Shapes => "形状工具",
            FlyoutKind::Zoom => "缩放",
            FlyoutKind::Symmetry => "对称",
            FlyoutKind::Steady => "稳定器",
            FlyoutKind::Gradient => "渐变类型",
            FlyoutKind::Bucket => "油漆桶",
            FlyoutKind::Guides => "辅助线",
        }
    }
}

/// Gradient fill style for the Gradient tool.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum GradientKind {
    Linear,
    Radial,
}

/// Preset levels offered by the toolbar "稳定器" flyout (matches the brush stabilizer param 0..1).
pub const STEADY_LEVELS: [(&str, f32); 5] =
    [("关闭", 0.0), ("轻微", 0.25), ("标准", 0.5), ("强", 0.75), ("极强", 0.92)];

#[derive(Clone, Copy)]
pub struct FlyoutState {
    pub pos: Pos2,
    pub kind: FlyoutKind,
    pub opened_at: f64,
}


// ---------------- round-8 interaction state ----------------

/// The expanded Puck ring ("Lagoon 菜单"): 8 quick slots around a puck (or Lagoon icon).
///
/// Slot order clockwise in screen space, starting at 3 o'clock (`index * 45°`):
/// 0 Ruler, 1 Ellipse, 2 Layers, 3 Symmetry X, 4 Symmetry Y, 5 Actual Size,
/// 6 Zoom / Rotate / Move Canvas, 7 Fit to View.
#[derive(Clone, Debug)]
pub struct PuckRing {
    pub center: Pos2,
    pub hover: Option<usize>,
    /// Persistent rings stay open until an item / outside is clicked (opened from the Lagoon icon).
    pub sticky: bool,
    /// Opened by holding the left button (Lagoon icon) vs holding the right button (Puck).
    pub via_primary: bool,
    pub opened: f64,
    /// Pointer position when the ring opened.
    pub anchor: Pos2,
    /// Right-click opened the ring: while the right button stays down, dragging to a slot and
    /// releasing runs it; releasing without choosing leaves the wheel open (sticky).
    pub sec_armed: bool,
}

pub const RING_RADIUS: f32 = 86.0;
pub const RING_BUTTON: f32 = 34.0;

pub fn ring_slot_pos(center: Pos2, i: usize) -> Pos2 {
    let a = i as f32 * std::f32::consts::FRAC_PI_4;
    center + Vec2::new(a.cos(), a.sin()) * RING_RADIUS
}

/// Slot under `p`, if any.
pub fn ring_hit(center: Pos2, p: Pos2) -> Option<usize> {
    let r = (p - center).length();
    if r < RING_RADIUS - 28.0 || r > RING_RADIUS + 28.0 {
        return None;
    }
    (0..8).find(|&i| p.distance(ring_slot_pos(center, i)) <= 22.0)
}

/// Slot labels (name, shortcut) matching the original "Lagoon 菜单".
pub const RING_SLOTS: [(&str, &str); 8] = [
    ("标尺", "R"),
    ("椭圆", "E"),
    ("图层", ""),
    ("X 对称", "X"),
    ("Y 对称", "Y"),
    ("实际大小", "Ctrl+Alt+0"),
    ("缩放 / 旋转 / 移动画布", "空格键"),
    ("适合窗口", "Ctrl+0"),
];

/// Pending press-and-hold candidate on a marking-menu-capable target.
#[derive(Clone, Copy, Debug)]
pub enum HoldKind {
    Lagoon(usize),
    LayerRow(usize),
}

#[derive(Clone, Copy, Debug)]
pub struct PressHold {
    pub kind: HoldKind,
    pub start: Pos2,
    pub t0: f64,
    pub opened: bool,
}

/// Marking-menu kinds (the radial sub-menus that open on tap-hold / long-press).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum MarkingKind {
    LagoonView,
    LagoonBrush,
    LagoonColor,
    LagoonPointer,
    LagoonLayer,
    LayerRow(usize),
}

/// What an item of a marking menu does when executed.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum MarkAct {
    FitView,
    ActualSize,
    RotateLeft,
    RotateRight,
    ToggleUi,
    ToggleFullscreen,
    OpenRingAtLagoon(usize),
    SelectBrush(usize),
    SetColor([u8; 3]),
    SetTool(Tool),
    Deselect,
    LayerAction(LayerAction),
    OpenColorEditor,
    OpenBrushLibrary,
}

/// Visual of one marking-menu button.
#[derive(Clone, Copy, Debug)]
pub enum MarkIcon {
    Text(&'static str),
    Swatch([u8; 3]),
    BrushDab,
    ToolGlyph(Tool),
}

#[derive(Clone, Debug)]
pub struct MarkItem {
    pub icon: MarkIcon,
    pub label: String,
    pub act: MarkAct,
}

#[derive(Clone, Debug)]
pub struct MarkingMenu {
    pub kind: MarkingKind,
    pub center: Pos2,
    pub items: Vec<MarkItem>,
    pub hover: Option<usize>,
    pub opened_at: f64,
    /// Row index the Layer actions apply to (active layer for Lagoon menus).
    pub layer_idx: usize,
    /// If the menu belongs to the Layer Editor row, clicks on that row are swallowed while open.
    pub swallow_row: bool,
    /// Opened by right-click: stays open (sticky) until a slot is clicked, right-clicked again or Esc.
    pub via_secondary: bool,
    /// Right press opened the wheel: while the button stays down, dragging to a slot and releasing
    /// runs it; releasing without choosing leaves the wheel open (click-menu behaviour).
    pub sec_armed: bool,
}

pub const MARK_RADIUS: f32 = 74.0;
pub const MARK_BUTTON: f32 = 38.0;

pub fn mark_slot_pos(center: Pos2, i: usize, n: usize) -> Pos2 {
    let a = -std::f32::consts::FRAC_PI_2 + i as f32 * std::f32::consts::TAU / n.max(1) as f32;
    center + Vec2::new(a.cos(), a.sin()) * MARK_RADIUS
}

pub fn mark_hit(center: Pos2, n: usize, p: Pos2) -> Option<usize> {
    (0..n).find(|&i| p.distance(mark_slot_pos(center, i, n)) <= MARK_BUTTON * 0.62)
}

/// Spacebar / ring "缩放 · 旋转 · 移动" navigation puck.
#[derive(Clone, Copy, Debug)]
pub struct NavPuck {
    pub pos: Pos2,
    pub persistent: bool,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum NavMode {
    Zoom,
    Pan,
    Rotate,
}

#[derive(Clone, Copy, Debug)]
pub struct NavDrag {
    pub mode: NavMode,
    pub last: Pos2,
    pub start_angle: f32,
    pub start_rot: f32,
}

pub const NAV_RADIUS: f32 = 72.0;

/// Dragging a Ruler or Ellipse guide handle.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum GuidePart {
    Move,
    EndpointA,
    EndpointB,
    AxisX,
    AxisY,
}

#[derive(Clone, Copy, Debug)]
pub struct GuideDrag {
    pub ellipse: bool,
    pub part: GuidePart,
    pub start_pointer: Pos2,
    pub start_cx: f32,
    pub start_cy: f32,
    pub start_angle: f32,
    pub start_rx: f32,
    pub start_ry: f32,
    pub start_len: f32,
}

/// Image / Canvas size dialog state.
pub struct SizeDialog {
    pub canvas: bool,
    pub w: String,
    pub h: String,
}

/// Colour adjustment dialog state (kinds see `tools::apply_adjust`).
pub struct AdjustDialog {
    pub kind: u8,
    pub a: f32,
    pub b: f32,
    pub c: f32,
}

/// Touch input runtime state (active touches + gesture bookkeeping).
///
/// Single-finger contacts are drawn through the synthetic mouse pointer that `egui-winit`
/// derives from the first touch, so the canvas path, the pucks, the menus and every egui
/// widget work the same for finger and mouse. This state only tracks contacts so that
/// multi-finger gestures can intercept them.
pub struct TouchState {
    pub touches: Vec<(u64, Pos2, Option<f32>)>,
    pub prev_pair: Option<(Pos2, Pos2)>,
    pub tracker: crate::gesture::TapTracker,
    /// After a multi-finger gesture, ignore the remaining finger until every finger lifts.
    pub suppress: bool,
    /// Time of the last raw touch event (used to recover from lost End events).
    pub last_event: f64,
}

impl Default for TouchState {
    fn default() -> Self {
        Self {
            touches: Vec::new(),
            prev_pair: None,
            tracker: crate::gesture::TapTracker::default(),
            suppress: false,
            last_event: 0.0,
        }
    }
}

impl TouchState {
    /// True while any contact, gesture or synthetic hold is still active.
    pub fn has_contacts(&self) -> bool {
        !self.touches.is_empty() || self.suppress || self.prev_pair.is_some() || self.tracker.is_active()
    }

    /// Drop every contact and reset tap/gesture bookkeeping.
    pub fn clear_all(&mut self) {
        self.touches.clear();
        self.prev_pair = None;
        self.tracker = crate::gesture::TapTracker::default();
        self.suppress = false;
        self.last_event = 0.0;
    }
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
    /// Symmetry mode: 0 off, 1 Y (vertical axis, left/right mirror), 2 X (horizontal axis,
    /// top/bottom mirror), 3 Radial (4-way mirror).
    pub sym_mode: u8,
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
    /// Weighted-window stabilizer state for the stroke in progress.
    pub stroke_stab: Option<crate::gesture::Stabilizer>,
    /// Gradient tool style (linear / radial).
    pub gradient_kind: GradientKind,
    /// Set when a menu/overlay was opened outside the input path (e.g. marking menu after a
    /// long-press timer) so the next `update` schedules a repaint right away.
    pub force_repaint: bool,
    /// Selection snapshot taken when a Move drag starts, so every drag frame can be previewed
    /// from the same starting point instead of accumulating rounding errors.
    pub move_sel_before: Option<crate::tools::Selection>,
    pub crop_rect: Option<(f32, f32, f32, f32)>,
    pub panning: bool,
    pub space_down: bool,
    /// Focus state of the previous frame (for one-shot release of held input on focus loss).
    pub was_focused: bool,

    pub show_brush_library: bool,
    pub show_color_editor: bool,
    pub show_layers: bool,
    pub show_custom_colors: bool,
    pub show_prefs: bool,
    pub show_about: bool,
    pub show_guide: bool,
    pub show_stylus: bool,
    pub show_toolbar: bool,
    pub show_lagoon: bool,
    pub show_color_puck: bool,
    pub show_brush_puck: bool,
    pub show_brush_palette: bool,
    pub puck_drag: Option<PuckDrag>,
    /// Dragging the hue ring around the Color Puck.
    pub hue_drag: bool,
    /// Dragging inside the Color Puck's colour disc (saturation / value).
    pub sv_drag: Option<SvDrag>,
    /// Brush Palette: 0 = preset grid, 1 = brush properties sliders; collapsed to the tab bar.
    pub palette_tab: u8,
    pub palette_collapsed: bool,
    /// Tab key hides every floating panel for a clean canvas.
    pub ui_hidden: bool,
    /// Toolbar long-press flyout (selection / shapes / zoom groups).
    pub flyout: Option<FlyoutState>,
    /// (time, kind) of the toolbar button currently held down, for long-press detection.
    pub tool_press: Option<(f64, FlyoutKind)>,
    pub flyout_rect: Rect,
    /// Internal clipboard (copy / cut / paste of selection pixels).
    pub clipboard: Option<crate::tools::Clip>,
    /// Screen rect of the floating brush palette (excluded from canvas input while drawn).
    pub palette_rect: Rect,
    /// Screen rect of the floating toolbar bar.
    pub toolbar_rect: Rect,
    /// Screen rect of the grip strip that drags the Brush Palette.
    pub palette_grip: Rect,
    /// Screen rect of the left-hand grip that drags the floating toolbar.
    pub toolbar_grip_rect: Rect,
    /// Screen rect of the floating Layer Editor window.
    pub layers_rect: Rect,

    // ---- persisted layout (None = built-in default position) ----
    pub palette_pos: Option<Pos2>,
    pub toolbar_pos: Option<Pos2>,
    /// Brush / Color Puck offsets from the canvas top-left corner.
    pub brush_puck_off: Option<Vec2>,
    pub color_puck_off: Option<Vec2>,
    /// 0 = bottom-left, 1 = bottom-right, 2 = top-left, 3 = top-right.
    pub lagoon_corner: u8,
    pub layer_editor_pos: Option<Pos2>,
    pub color_editor_pos: Option<Pos2>,
    pub brush_library_pos: Option<Pos2>,
    pub custom_colors_pos: Option<Pos2>,
    /// Apply the saved position once on first show; afterwards egui keeps the dragged position.
    pub layer_editor_force_pos: bool,
    pub color_editor_force_pos: bool,
    pub brush_library_force_pos: bool,
    pub custom_colors_force_pos: bool,
    pub drag_ui: Option<UiDrag>,
    pub layout_drag: Option<LayoutDrag>,
    /// Dragging the hollow of the Lagoon to re-dock it in another corner.
    pub lagoon_dragging: bool,
    pub rename_dialog: Option<RenameDialog>,

    // ---- tablet / pressure ----
    pub pressure_enabled: bool,
    pub pressure_size: bool,
    pub pressure_opacity: bool,
    pub pressure_min_size: f32,
    pub pressure_min_opacity: f32,
    /// Simulated pressure for testing without a tablet (0 = off).
    pub sim_pressure: f32,
    /// Pressure captured from the last pen/touch event of this frame.
    pub pen_pressure: Option<f32>,

    pub settings_dirty: bool,
    pub last_settings_save: f64,
    pub last_title: String,
    pub dialog: Option<DialogState>,
    pub lagoon: Option<LagoonState>,
    // ---- round-8 interaction state ----
    /// Canvas view rotation in radians (clockwise positive, screen space).
    pub view_rot: f32,
    /// 0 auto, 1 always, 2 off.
    pub outline_mode: u8,
    pub brush_crosshair: bool,
    pub brush_stamp: bool,
    pub is_fullscreen: bool,
    pub ruler: Option<crate::guide::RulerGuide>,
    pub ellipse_guide: Option<crate::guide::EllipseGuide>,
    pub guide_drag: Option<GuideDrag>,
    pub nav_puck: Option<NavPuck>,
    pub nav_drag: Option<NavDrag>,
    pub puck_ring: Option<PuckRing>,
    pub press_hold: Option<PressHold>,
    pub marking: Option<MarkingMenu>,
    pub size_dialog: Option<SizeDialog>,
    pub adjust_dialog: Option<AdjustDialog>,
    pub touch_state: TouchState,
    pub touch_gestures: bool,
    pub pen_mode: bool,
    /// Set for one frame after a layer-row marking menu fires, so the row's own click is ignored.
    pub layer_click_suppress: bool,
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
        let settings = if headless { crate::settings::Settings::default() } else { crate::settings::Settings::load() };
        let mut app = Self {
            doc: Document::new("未命名", 1280, 800),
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
            sym_mode: 0,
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
            stroke_stab: None,
            gradient_kind: GradientKind::Linear,
            force_repaint: false,
            move_sel_before: None,
            crop_rect: None,
            panning: false,
            space_down: false,
            was_focused: true,
            show_brush_library: false,
            show_color_editor: false,
            show_layers: false,
            show_custom_colors: false,
            show_prefs: false,
            show_about: false,
            show_guide: false,
            show_stylus: false,
            show_toolbar: true,
            show_lagoon: true,
            show_color_puck: true,
            show_brush_puck: true,
            show_brush_palette: true,
            puck_drag: None,
            hue_drag: false,
            sv_drag: None,
            palette_tab: 0,
            palette_collapsed: false,
            ui_hidden: false,
            flyout: None,
            tool_press: None,
            flyout_rect: Rect::NOTHING,
            clipboard: None,
            palette_rect: Rect::NOTHING,
            toolbar_rect: Rect::NOTHING,
            palette_grip: Rect::NOTHING,
            toolbar_grip_rect: Rect::NOTHING,
            layers_rect: Rect::NOTHING,
            palette_pos: settings.palette_pos.map(|v| Pos2::new(v[0], v[1])),
            toolbar_pos: settings.toolbar_pos.map(|v| Pos2::new(v[0], v[1])),
            brush_puck_off: settings.brush_puck.map(|v| Vec2::new(v[0], v[1])),
            color_puck_off: settings.color_puck.map(|v| Vec2::new(v[0], v[1])),
            lagoon_corner: settings.lagoon_corner,
            layer_editor_pos: settings.layer_editor_pos.map(|v| Pos2::new(v[0], v[1])),
            color_editor_pos: settings.color_editor_pos.map(|v| Pos2::new(v[0], v[1])),
            brush_library_pos: settings.brush_library_pos.map(|v| Pos2::new(v[0], v[1])),
            custom_colors_pos: settings.custom_colors_pos.map(|v| Pos2::new(v[0], v[1])),
            layer_editor_force_pos: true,
            color_editor_force_pos: true,
            brush_library_force_pos: true,
            custom_colors_force_pos: true,
            drag_ui: None,
            layout_drag: None,
            lagoon_dragging: false,
            rename_dialog: None,
            pressure_enabled: settings.pressure_enabled,
            pressure_size: settings.pressure_size,
            pressure_opacity: settings.pressure_opacity,
            pressure_min_size: settings.pressure_min_size,
            pressure_min_opacity: settings.pressure_min_opacity,
            sim_pressure: 0.0,
            pen_pressure: None,
            settings_dirty: false,
            last_settings_save: 0.0,
            last_title: String::new(),
            dialog: None,
            lagoon: None,
            view_rot: 0.0,
            outline_mode: settings.brush_outline_mode,
            brush_crosshair: settings.brush_crosshair,
            brush_stamp: settings.brush_stamp,
            is_fullscreen: false,
            ruler: None,
            ellipse_guide: None,
            guide_drag: None,
            nav_puck: None,
            nav_drag: None,
            puck_ring: None,
            press_hold: None,
            marking: None,
            size_dialog: None,
            adjust_dialog: None,
            touch_state: TouchState::default(),
            touch_gestures: settings.touch_gestures,
            pen_mode: settings.pen_mode,
            layer_click_suppress: false,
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
            show_brush_cursor: settings.brush_outline_mode != 2,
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
        app.brush_idx = app.presets.iter().position(|p| p.name == "柔边圆").unwrap_or(15);
        app.set_fg(app.fg);
        app.resize_buffers();
        app.configure_style(&cc.egui_ctx);
        app.recent_files = store::load_recent();
        // Headless screenshot runs must stay deterministic: never offer recovery there.
        if !headless {
            app.recover_prompt = store::autosave_exists();
            crate::tablet::start_backend();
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

    pub fn capture_settings(&self) -> crate::settings::Settings {
        crate::settings::Settings {
            palette_pos: self.palette_pos.map(|p| [p.x, p.y]),
            toolbar_pos: self.toolbar_pos.map(|p| [p.x, p.y]),
            brush_puck: self.brush_puck_off.map(|v| [v.x, v.y]),
            color_puck: self.color_puck_off.map(|v| [v.x, v.y]),
            lagoon_corner: self.lagoon_corner,
            layer_editor_pos: self.layer_editor_pos.map(|p| [p.x, p.y]),
            color_editor_pos: self.color_editor_pos.map(|p| [p.x, p.y]),
            brush_library_pos: self.brush_library_pos.map(|p| [p.x, p.y]),
            custom_colors_pos: self.custom_colors_pos.map(|p| [p.x, p.y]),
            pressure_enabled: self.pressure_enabled,
            pressure_size: self.pressure_size,
            pressure_opacity: self.pressure_opacity,
            pressure_min_size: self.pressure_min_size,
            pressure_min_opacity: self.pressure_min_opacity,
            touch_gestures: self.touch_gestures,
            pen_mode: self.pen_mode,
            brush_outline_mode: self.outline_mode,
            brush_crosshair: self.brush_crosshair,
            brush_stamp: self.brush_stamp,
        }
    }

    pub fn mark_settings_dirty(&mut self) {
        self.settings_dirty = true;
    }

    /// Persist settings at most five times per second.
    pub fn flush_settings(&mut self, ctx: &egui::Context) {
        if !self.settings_dirty {
            return;
        }
        let now = ctx.input(|i| i.time);
        if now - self.last_settings_save < 0.4 && self.last_settings_save != 0.0 {
            ctx.request_repaint_after(std::time::Duration::from_millis(200));
            return;
        }
        self.last_settings_save = now;
        self.settings_dirty = false;
        if self.screenshot_path.is_none() {
            self.capture_settings().clamped().save();
        }
    }

    /// Put every floating component back at its built-in position.
    pub fn reset_layout_positions(&mut self) {
        self.palette_pos = None;
        self.toolbar_pos = None;
        self.brush_puck_off = None;
        self.color_puck_off = None;
        self.lagoon_corner = crate::settings::CORNER_BOTTOM_LEFT;
        self.layer_editor_pos = None;
        self.color_editor_pos = None;
        self.brush_library_pos = None;
        self.custom_colors_pos = None;
        self.layer_editor_force_pos = true;
        self.color_editor_force_pos = true;
        self.brush_library_force_pos = true;
        self.custom_colors_force_pos = true;
        self.mark_settings_dirty();
    }

    /// Effective pen pressure for the current stroke: simulated value, live pen value, or 1.0 (mouse).
    pub fn effective_pressure(&self) -> f32 {
        if self.sim_pressure > 0.001 {
            return self.sim_pressure.clamp(0.0, 1.0);
        }
        if !self.pressure_enabled {
            return 1.0;
        }
        if let Some(p) = self.pen_pressure {
            return p.clamp(0.0, 1.0);
        }
        // Linux: pressure arrives from the evdev reader thread (X11/winit carries no force).
        #[cfg(target_os = "linux")]
        if let Some(p) = crate::tablet::device_pressure() {
            return p.clamp(0.0, 1.0);
        }
        1.0
    }

    /// True when a real pen pressure source is currently reporting.
    pub fn pen_active(&self) -> bool {
        self.pen_pressure.is_some() || crate::tablet::device_seen()
    }

    /// Pressure response configured for a new stroke (size / opacity minimums; 1.0 = off).
    fn stroke_pressure_minimums(&self) -> (f32, f32) {
        if !self.pressure_enabled {
            return (1.0, 1.0);
        }
        let smin = if self.pressure_size { self.pressure_min_size } else { 1.0 };
        let amin = if self.pressure_opacity { self.pressure_min_opacity } else { 1.0 };
        (smin, amin)
    }

    /// Handle a drag of the floating toolbar / brush palette grip.
    /// Returns true when `panel` is currently being dragged (the caller should skip other input).
    pub fn update_ui_drag(&mut self, ctx: &egui::Context, panel: PanelKind) -> bool {
        let Some(d) = self.drag_ui else { return false };
        if d.panel != panel {
            return false;
        }
        let (down, pos) = ctx.input(|i| (i.pointer.primary_down(), i.pointer.interact_pos()));
        if down {
            if let Some(p) = pos {
                let np = d.start_pos + (p - d.start_pointer);
                let scr = ctx.screen_rect();
                let np = Pos2::new(
                    np.x.clamp(scr.left() - 10.0, (scr.right() - 70.0).max(scr.left())),
                    np.y.clamp(scr.top(), (scr.bottom() - 30.0).max(scr.top())),
                );
                match panel {
                    PanelKind::Toolbar => self.toolbar_pos = Some(np),
                    PanelKind::Palette => self.palette_pos = Some(np),
                    PanelKind::Layers => self.layer_editor_pos = Some(np),
                }
            }
            true
        } else {
            self.drag_ui = None;
            self.mark_settings_dirty();
            false
        }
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
            Tool::Eraser => "橡皮擦".to_string(),
            Tool::Smudge => "涂抹".to_string(),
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
                self.toast(ctx, format!("已裁剪为 {} × {}", self.doc.width, self.doc.height));
            }
        }
    }

    // ---------- round-8: Image menu operations (size / rotate / mirror / adjust) ----------

    /// Resample every layer to a new pixel size (premultiplied bilinear) for Image ▸ Image Size.
    pub fn apply_image_size(&mut self, ctx: &egui::Context, new_w: usize, new_h: usize) {
        let new_w = new_w.clamp(1, 8192);
        let new_h = new_h.clamp(1, 8192);
        if new_w == self.doc.width && new_h == self.doc.height {
            return;
        }
        let before = self.doc.clone();
        let ow = self.doc.width;
        let oh = self.doc.height;
        for l in &mut self.doc.layers {
            let mut px = vec![0u8; new_w * new_h * 4];
            for y in 0..new_h {
                let sy = ((y as f32 + 0.5) * oh as f32 / new_h as f32 - 0.5).clamp(0.0, oh as f32 - 1.0);
                let y0 = sy.floor() as usize;
                let y1 = (y0 + 1).min(oh - 1);
                let fy = sy - y0 as f32;
                for x in 0..new_w {
                    let sx = ((x as f32 + 0.5) * ow as f32 / new_w as f32 - 0.5).clamp(0.0, ow as f32 - 1.0);
                    let x0 = sx.floor() as usize;
                    let x1 = (x0 + 1).min(ow - 1);
                    let fx = sx - x0 as f32;
                    let mut acc = [0f32; 4];
                    for (cx, cy, wgt) in [
                        (x0, y0, (1.0 - fx) * (1.0 - fy)),
                        (x1, y0, fx * (1.0 - fy)),
                        (x0, y1, (1.0 - fx) * fy),
                        (x1, y1, fx * fy),
                    ] {
                        let s = (cy * ow + cx) * 4;
                        let a = l.px[s + 3] as f32;
                        acc[0] += l.px[s] as f32 * a * wgt;
                        acc[1] += l.px[s + 1] as f32 * a * wgt;
                        acc[2] += l.px[s + 2] as f32 * a * wgt;
                        acc[3] += a * wgt;
                    }
                    let d = (y * new_w + x) * 4;
                    if acc[3] > 0.5 {
                        px[d] = (acc[0] / acc[3] + 0.5).clamp(0.0, 255.0) as u8;
                        px[d + 1] = (acc[1] / acc[3] + 0.5).clamp(0.0, 255.0) as u8;
                        px[d + 2] = (acc[2] / acc[3] + 0.5).clamp(0.0, 255.0) as u8;
                        px[d + 3] = (acc[3] + 0.5).clamp(0.0, 255.0) as u8;
                    }
                }
            }
            l.px = px;
        }
        self.doc.width = new_w;
        self.doc.height = new_h;
        self.doc.modified = true;
        self.history.push_snapshot(before);
        self.selection = None;
        self.crop_rect = None;
        self.resize_buffers();
        self.view_ready = false;
        self.toast(ctx, format!("图像已缩放到 {} × {}", new_w, new_h));
    }

    /// Change the canvas size keeping the artwork centred (Image ▸ Canvas Size).
    pub fn apply_canvas_size(&mut self, ctx: &egui::Context, new_w: usize, new_h: usize) {
        let new_w = new_w.clamp(1, 8192);
        let new_h = new_h.clamp(1, 8192);
        if new_w == self.doc.width && new_h == self.doc.height {
            return;
        }
        let before = self.doc.clone();
        let ox = (new_w as i64 - self.doc.width as i64) / 2;
        let oy = (new_h as i64 - self.doc.height as i64) / 2;
        self.doc.resize_canvas(new_w, new_h, ox, oy);
        self.history.push_snapshot(before);
        self.selection = None;
        self.crop_rect = None;
        self.resize_buffers();
        self.view_ready = false;
        self.toast(ctx, format!("画布已调整为 {} × {}", new_w, new_h));
    }

    /// Rotate every layer 90° clockwise or counter-clockwise (Image ▸ Rotate Image).
    pub fn rotate_image(&mut self, ctx: &egui::Context, cw: bool) {
        let before = self.doc.clone();
        let w = self.doc.width;
        let h = self.doc.height;
        for l in &mut self.doc.layers {
            let mut px = vec![0u8; w * h * 4];
            for y in 0..h {
                for x in 0..w {
                    let s = (y * w + x) * 4;
                    let (nx, ny) = if cw { (h - 1 - y, x) } else { (y, w - 1 - x) };
                    let d = (ny * h + nx) * 4;
                    px[d..d + 4].copy_from_slice(&l.px[s..s + 4]);
                }
            }
            l.px = px;
        }
        self.doc.width = h;
        self.doc.height = w;
        self.doc.modified = true;
        self.history.push_snapshot(before);
        self.selection = None;
        self.crop_rect = None;
        self.resize_buffers();
        self.view_ready = false;
        self.toast(ctx, if cw { "图像顺时针旋转 90°" } else { "图像逆时针旋转 90°" });
    }

    /// Mirror (horizontal flip) or flip vertically, either the whole canvas (all layers) or the active layer.
    pub fn flip_image(&mut self, ctx: &egui::Context, horizontal: bool, all_layers: bool) {
        if self.doc.layers.is_empty() {
            return;
        }
        let before = self.doc.clone();
        let w = self.doc.width;
        let h = self.doc.height;
        let idxs: Vec<usize> = if all_layers {
            (0..self.doc.layers.len()).collect()
        } else {
            vec![self.doc.active.min(self.doc.layers.len() - 1)]
        };
        for li in idxs {
            let l = &mut self.doc.layers[li];
            let src = l.px.clone();
            for y in 0..h {
                for x in 0..w {
                    let (nx, ny) = if horizontal { (w - 1 - x, y) } else { (x, h - 1 - y) };
                    let s = (y * w + x) * 4;
                    let d = (ny * w + nx) * 4;
                    l.px[d..d + 4].copy_from_slice(&src[s..s + 4]);
                }
            }
        }
        self.doc.modified = true;
        self.history.push_snapshot(before);
        self.mark_full_dirty();
        let msg = match (all_layers, horizontal) {
            (true, true) => "画布已水平镜像",
            (true, false) => "画布已垂直翻转",
            (false, true) => "图层已水平镜像",
            (false, false) => "图层已垂直翻转",
        };
        self.toast(ctx, msg);
    }

    /// Colour adjustments (Image ▸ Adjust ▸ …). `kind`: 0 Brightness/Contrast, 1 Hue/Saturation,
    /// 2 Color Balance, 3 Grayscale, 4 Invert. Applied to the active layer through the selection mask.
    pub fn apply_adjust(&mut self, ctx: &egui::Context, kind: u8, a: f32, b: f32, c: f32) {
        if self.doc.layers.is_empty() {
            return;
        }
        let w = self.doc.width;
        let h = self.doc.height;
        let mask = self.selection_mask().map(|m| m.to_vec());
        let before = self.doc.clone();
        let ai = self.doc.active.min(self.doc.layers.len() - 1);
        let layer = &mut self.doc.layers[ai];
        for y in 0..h {
            for x in 0..w {
                if let Some(m) = &mask {
                    if m[y * w + x] <= 127 {
                        continue;
                    }
                }
                let i = (y * w + x) * 4;
                let px = [layer.px[i], layer.px[i + 1], layer.px[i + 2], layer.px[i + 3]];
                let out = tools::adjust_pixel(kind, px, a, b, c);
                layer.px[i] = out[0];
                layer.px[i + 1] = out[1];
                layer.px[i + 2] = out[2];
                layer.px[i + 3] = out[3];
            }
        }
        self.doc.modified = true;
        self.history.push_snapshot(before);
        self.mark_full_dirty();
        let name = match kind {
            0 => "亮度 / 对比度",
            1 => "色相 / 饱和度",
            2 => "色彩平衡",
            3 => "灰度",
            _ => "反相",
        };
        self.toast(ctx, format!("已应用{name}"));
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
        self.doc = Document::new("未命名", w, h);
        self.history.clear();
        self.selection = None;
        self.crop_rect = None;
        self.stroke = None;
        self.stroke_smooth = None;
        self.stroke_stab = None;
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
                self.toast(ctx, format!("已打开 {}", path.display()));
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
                self.toast(ctx, format!("已保存 {}", path.display()));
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
                self.toast(ctx, format!("已导出 {}", path.display()));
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
                self.toast(ctx, format!("已导出 {}", path.display()));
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
        self.toast(ctx, format!("已复制 {cw} × {ch} 像素"));
    }

    /// Edit ▸ Copy Merged: copy the flattened composite (through the selection) to the clipboard.
    pub fn copy_merged(&mut self, ctx: &egui::Context) {
        let w = self.doc.width;
        let h = self.doc.height;
        let bounds = self.selection.as_ref().map(|s| s.bounds).unwrap_or((0, 0, w, h));
        let mask = self.selection.as_ref().map(|s| s.mask.clone());
        let mut d = self.doc.clone();
        d.flatten();
        let clip = tools::extract_clip(&d.layers[0], w, h, bounds, mask.as_deref());
        let (cw, ch) = (clip.w, clip.h);
        self.clipboard = Some(clip);
        ctx.copy_text(format!("sketchcraft-clip {cw}x{ch}"));
        self.toast(ctx, format!("已复制合并结果 {cw} × {ch} 像素"));
    }

    /// Copy, then clear the selected pixels (or the whole active layer when nothing is selected).
    pub fn cut_selection(&mut self, ctx: &egui::Context) {
        self.copy_selection(ctx);
        self.delete_selection(ctx);
        let dims = self.clipboard.as_ref().map(|c| (c.w, c.h)).unwrap_or((0, 0));
        self.toast(ctx, format!("已剪切 {} × {} 像素", dims.0, dims.1));
    }

    /// Paste the clipboard into the active layer at its original position and select it.
    pub fn paste_clipboard(&mut self, ctx: &egui::Context) {
        let Some(clip) = self.clipboard.clone() else {
            self.toast(ctx, "剪贴板为空");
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
            s.label = "已粘贴";
            self.tool = Tool::Move;
        }
        self.toast(ctx, format!("已粘贴 {} × {} 像素", clip.w, clip.h));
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
            TransformKind::FlipH => "已水平翻转",
            TransformKind::FlipV => "已垂直翻转",
            TransformKind::Rotate90Cw => "已顺时针旋转 90°",
            TransformKind::Rotate90Ccw => "已逆时针旋转 90°",
        };
        self.toast(ctx, format!("{label}（{what}）"));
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
        let (s, c) = self.view_rot.sin_cos();
        let bw = c.abs() * self.doc.width as f32 + s.abs() * self.doc.height as f32;
        let bh = s.abs() * self.doc.width as f32 + c.abs() * self.doc.height as f32;
        let zx = avail_w / bw.max(1.0);
        let zy = avail_h / bh.max(1.0);
        self.zoom = zx.min(zy).clamp(0.05, 4.0);
        let sz = Vec2::new(bw * self.zoom, bh * self.zoom);
        self.pan = Vec2::new((canvas.width() - sz.x) * 0.5, (canvas.height() - sz.y) * 0.5).max(Vec2::new(20.0, 20.0));
        self.view_ready = true;
    }

    /// Screen position of the document centre (rotation pivot).
    pub fn view_center_screen(&self, canvas: Rect) -> Pos2 {
        canvas.min
            + self.pan
            + Vec2::new(
                self.doc.width as f32 * self.zoom * 0.5,
                self.doc.height as f32 * self.zoom * 0.5,
            )
    }

    /// Map a document pixel position to screen space, honouring pan / zoom / canvas rotation.
    pub fn doc_to_screen(&self, canvas: Rect, x: f32, y: f32) -> Pos2 {
        let w = self.doc.width as f32;
        let h = self.doc.height as f32;
        let c = self.view_center_screen(canvas);
        let v = Vec2::new((x - w * 0.5) * self.zoom, (y - h * 0.5) * self.zoom);
        let (s, co) = self.view_rot.sin_cos();
        c + Vec2::new(v.x * co - v.y * s, v.x * s + v.y * co)
    }

    /// Inverse of [`Self::doc_to_screen`].
    pub fn screen_to_doc(&self, canvas: Rect, p: Pos2) -> (f32, f32) {
        let w = self.doc.width as f32;
        let h = self.doc.height as f32;
        let c = self.view_center_screen(canvas);
        let v = p - c;
        let (s, co) = self.view_rot.sin_cos();
        let ux = v.x * co + v.y * s;
        let uy = -v.x * s + v.y * co;
        (ux / self.zoom + w * 0.5, uy / self.zoom + h * 0.5)
    }

    /// Zoom by `factor`, keeping the document point under `screen_p` fixed on screen.
    pub fn zoom_at(&mut self, canvas: Rect, screen_p: Pos2, factor: f32) {
        let before = self.screen_to_doc(canvas, screen_p);
        self.zoom = (self.zoom * factor).clamp(0.05, 32.0);
        let q = self.doc_to_screen(canvas, before.0, before.1);
        self.pan += screen_p - q;
    }

    /// Rotate the view by `delta` radians, keeping the document point under `pivot` fixed.
    pub fn rotate_about(&mut self, canvas: Rect, pivot: Pos2, delta: f32) {
        if delta.abs() < 1e-6 {
            return;
        }
        let before = self.screen_to_doc(canvas, pivot);
        self.view_rot = crate::gesture::normalize_angle(self.view_rot + delta);
        let q = self.doc_to_screen(canvas, before.0, before.1);
        self.pan += pivot - q;
    }

    /// Rotate Canvas Left (`9`): quarter turn counter-clockwise around the view centre.
    pub fn rotate_view_left(&mut self, ctx: &egui::Context) {
        self.rotate_about(self.last_canvas, self.view_center_screen(self.last_canvas), -std::f32::consts::FRAC_PI_2);
        self.toast(ctx, "画布已向左旋转");
    }

    /// Rotate Canvas Right (`0`): quarter turn clockwise around the view centre.
    pub fn rotate_view_right(&mut self, ctx: &egui::Context) {
        self.rotate_about(self.last_canvas, self.view_center_screen(self.last_canvas), std::f32::consts::FRAC_PI_2);
        self.toast(ctx, "画布已向右旋转");
    }

    /// Zoom to 100 %, keeping the view centre fixed.
    pub fn actual_size(&mut self) {
        let c = self.last_canvas;
        let center = c.center();
        let before = self.screen_to_doc(c, center);
        self.zoom = 1.0;
        let q = self.doc_to_screen(c, before.0, before.1);
        self.pan += center - q;
    }

    pub fn sym_mode_brush(&self) -> crate::brush::SymMode {
        crate::brush::SymMode::from_code(self.sym_mode)
    }

    /// Toggle a symmetry mode (1 = Y vertical axis, 2 = X horizontal axis, 3 = Radial 4-way).
    pub fn toggle_sym(&mut self, mode: u8) {
        self.sym_mode = if self.sym_mode == mode { 0 } else { mode };
    }

    /// Toggle the straight-edge Ruler guide (R). Exclusive with the Ellipse guide.
    pub fn toggle_ruler(&mut self, ctx: &egui::Context) {
        if self.ruler.is_some() {
            self.ruler = None;
            self.guide_drag = None;
            self.toast(ctx, "标尺已关闭");
        } else {
            let w = self.doc.width as f32;
            let h = self.doc.height as f32;
            self.ruler = Some(crate::guide::RulerGuide {
                cx: w * 0.5,
                cy: h * 0.5,
                angle: 0.0,
                len: w.min(h) * 0.72,
            });
            self.ellipse_guide = None;
            self.guide_drag = None;
            self.toast(ctx, "标尺已开启 — 把它拖到画布上，笔触会吸附到尺边（按 R 隐藏）");
        }
    }

    /// Toggle the Ellipse guide (E). Exclusive with the Ruler guide.
    pub fn toggle_ellipse_guide(&mut self, ctx: &egui::Context) {
        if self.ellipse_guide.is_some() {
            self.ellipse_guide = None;
            self.guide_drag = None;
            self.toast(ctx, "椭圆参考线已关闭");
        } else {
            let w = self.doc.width as f32;
            let h = self.doc.height as f32;
            self.ellipse_guide = Some(crate::guide::EllipseGuide {
                cx: w * 0.5,
                cy: h * 0.5,
                rx: w * 0.30,
                ry: h * 0.22,
                angle: 0.0,
            });
            self.ruler = None;
            self.guide_drag = None;
            self.toast(ctx, "椭圆参考线已开启 — 笔触会沿椭圆绘制（按 E 隐藏）");
        }
    }

    /// Snap a freehand stroke point to the active guide (Ruler or Ellipse), if any.
    pub fn constrain_point(&self, x: f32, y: f32) -> (f32, f32) {
        let w = self.doc.width;
        let h = self.doc.height;
        if let Some(g) = &self.ruler {
            return g.constrain(x, y, w, h);
        }
        if let Some(g) = &self.ellipse_guide {
            return g.constrain(x, y, w, h);
        }
        (x, y)
    }



    // ---------- round-8: expanded puck ring, marking menus, guides ----------

    /// Open a marking menu (radial sub-menu) around a press point.
    pub fn open_marking(&mut self, kind: MarkingKind, center: Pos2, now: f64, layer_idx: usize) {
        let center = Self::clamp_mark_center(self.last_canvas, center);
        let items = self.marking_items(kind);
        let swallow_row = matches!(kind, MarkingKind::LayerRow(_));
        self.marking = Some(MarkingMenu {
            kind,
            center,
            items,
            hover: None,
            opened_at: now,
            layer_idx,
            swallow_row,
            via_secondary: false,
            sec_armed: false,
        });
        self.force_repaint = true;
    }

    /// Open a sticky marking wheel from a right press (stays open until a slot is chosen).
    pub fn open_marking_secondary(&mut self, kind: MarkingKind, center: Pos2, now: f64, layer_idx: usize) {
        self.open_marking(kind, center, now, layer_idx);
        if let Some(m) = self.marking.as_mut() {
            m.via_secondary = true;
            m.sec_armed = true;
        }
    }

    fn marking_items(&self, kind: MarkingKind) -> Vec<MarkItem> {
        let mk = |ic: MarkIcon, label: &str, act: MarkAct| MarkItem { icon: ic, label: label.to_string(), act };
        match kind {
            MarkingKind::LagoonView => vec![
                mk(MarkIcon::Text("1:1"), "实际大小", MarkAct::ActualSize),
                mk(MarkIcon::Text("⊡"), "适合窗口", MarkAct::FitView),
                mk(MarkIcon::Text("↺"), "画布左旋", MarkAct::RotateLeft),
                mk(MarkIcon::Text("↻"), "画布右旋", MarkAct::RotateRight),
                mk(MarkIcon::Text("◐"), "隐藏界面", MarkAct::ToggleUi),
                mk(MarkIcon::Text("▣"), "全屏", MarkAct::ToggleFullscreen),
            ],
            MarkingKind::LagoonBrush => {
                let n = self.presets.len();
                let mut out = Vec::new();
                if n > 0 {
                    let count = 8usize.min(n);
                    for k in 0..count {
                        let idx = if count == 1 { 0 } else { k * (n - 1) / (count - 1) };
                        out.push(mk(MarkIcon::BrushDab, &self.presets[idx].name.clone(), MarkAct::SelectBrush(idx)));
                    }
                }
                out
            }
            MarkingKind::LagoonColor => {
                let sw: [([u8; 3], &str); 8] = [
                    ([20, 20, 22], "黑色"),
                    ([78, 80, 86], "深灰"),
                    ([140, 142, 148], "灰色"),
                    ([205, 207, 212], "浅灰"),
                    ([255, 255, 255], "白色"),
                    ([222, 52, 58], "红色"),
                    ([52, 176, 88], "绿色"),
                    ([46, 112, 226], "蓝色"),
                ];
                sw.iter().map(|(c, name)| mk(MarkIcon::Swatch(*c), name, MarkAct::SetColor(*c))).collect()
            }
            MarkingKind::LagoonPointer => vec![
                mk(MarkIcon::Text("V"), "移动 V", MarkAct::SetTool(Tool::Move)),
                mk(MarkIcon::Text("M"), "矩形 M", MarkAct::SetTool(Tool::SelectRect)),
                mk(MarkIcon::Text("N"), "椭圆 N", MarkAct::SetTool(Tool::SelectEllipse)),
                mk(MarkIcon::Text("Q"), "套索 Q", MarkAct::SetTool(Tool::Lasso)),
                mk(MarkIcon::Text("W"), "魔棒 W", MarkAct::SetTool(Tool::MagicWand)),
                mk(MarkIcon::Text("C"), "裁剪 C", MarkAct::SetTool(Tool::Crop)),
                mk(MarkIcon::Text("T"), "文本 T", MarkAct::SetTool(Tool::Text)),
                mk(MarkIcon::Text("✕"), "取消选择", MarkAct::Deselect),
            ],
            MarkingKind::LagoonLayer | MarkingKind::LayerRow(_) => vec![
                mk(MarkIcon::Text("+"), "新建", MarkAct::LayerAction(LayerAction::Add)),
                mk(MarkIcon::Text("D"), "副本", MarkAct::LayerAction(LayerAction::Duplicate)),
                mk(MarkIcon::Text("×"), "删除", MarkAct::LayerAction(LayerAction::Delete)),
                mk(MarkIcon::Text("R"), "重命名", MarkAct::LayerAction(LayerAction::Rename)),
                mk(MarkIcon::Text("↑"), "上移", MarkAct::LayerAction(LayerAction::MoveUp)),
                mk(MarkIcon::Text("↓"), "下移", MarkAct::LayerAction(LayerAction::MoveDown)),
                mk(MarkIcon::Text("M"), "合并", MarkAct::LayerAction(LayerAction::MergeDown)),
                mk(MarkIcon::Text("▣"), "锁定", MarkAct::LayerAction(LayerAction::ToggleLock)),
                mk(MarkIcon::Text("⤵"), "剪贴", MarkAct::LayerAction(LayerAction::ToggleClip)),
            ],
        }
    }

    pub fn run_marking_action(&mut self, ctx: &egui::Context, act: MarkAct) {
        match act {
            MarkAct::FitView => {
                let c = self.last_canvas;
                self.fit_view(c);
                self.toast(ctx, "适合窗口");
            }
            MarkAct::ActualSize => {
                self.actual_size();
                self.toast(ctx, "实际大小（100%）");
            }
            MarkAct::RotateLeft => self.rotate_view_left(ctx),
            MarkAct::RotateRight => self.rotate_view_right(ctx),
            MarkAct::ToggleUi => {
                self.ui_hidden = !self.ui_hidden;
                let msg = if self.ui_hidden { "面板已隐藏 — 按 T 恢复" } else { "面板已恢复" };
                self.toast(ctx, msg);
            }
            MarkAct::ToggleFullscreen => self.toggle_fullscreen(ctx),
            MarkAct::OpenRingAtLagoon(i) => self.open_lagoon_ring(i),
            MarkAct::SelectBrush(i) => {
                if let Some(p) = self.presets.get(i) {
                    let name = p.name.clone();
                    let blend = p.params.blend;
                    self.brush_idx = i;
                    self.tool = if blend == DabBlend::Erase { Tool::Eraser } else { Tool::Brush };
                    self.toast(ctx, format!("画笔：{name}"));
                }
            }
            MarkAct::SetColor(rgb) => {
                self.set_fg(rgb);
                self.push_history_color(rgb);
                self.toast(ctx, format!("{}  ·  {}", crate::ui::hex(rgb), self.color_name_hint(rgb)));
            }
            MarkAct::SetTool(t) => {
                self.set_tool(t);
                self.toast(ctx, t.label());
            }
            MarkAct::Deselect => {
                self.selection = None;
                self.toast(ctx, "已取消选择");
            }
            MarkAct::LayerAction(a) => {
                let idx = self.marking.as_ref().map(|m| m.layer_idx).unwrap_or(self.doc.active);
                self.apply_layer_action(ctx, idx, a);
            }
            MarkAct::OpenColorEditor => {
                self.show_color_editor = true;
            }
            MarkAct::OpenBrushLibrary => {
                self.show_brush_library = true;
            }
        }
    }

    fn color_name_hint(&self, rgb: [u8; 3]) -> &'static str {
        match rgb {
            [20, 20, 22] => "黑色",
            [78, 80, 86] => "深灰",
            [140, 142, 148] => "灰色",
            [205, 207, 212] => "浅灰",
            [255, 255, 255] => "白色",
            [222, 52, 58] => "红色",
            [52, 176, 88] => "绿色",
            [46, 112, 226] => "蓝色",
            _ => "颜色",
        }
    }

    /// Clamp an expanded-ring centre so all 8 slots stay inside the canvas.
    fn clamp_ring_center(canvas: Rect, c: Pos2) -> Pos2 {
        let pad = RING_RADIUS + RING_BUTTON * 0.5 + 6.0;
        let x0 = canvas.left() + pad;
        let x1 = (canvas.right() - pad).max(x0);
        let y0 = canvas.top() + pad;
        let y1 = (canvas.bottom() - pad).max(y0);
        Pos2::new(c.x.clamp(x0, x1), c.y.clamp(y0, y1))
    }

    /// Clamp a marking-menu centre so every slot and label stays inside the canvas.
    fn clamp_mark_center(canvas: Rect, c: Pos2) -> Pos2 {
        let pad = MARK_RADIUS + MARK_BUTTON * 0.5 + 30.0;
        let x0 = canvas.left() + pad;
        let x1 = (canvas.right() - pad).max(x0);
        let y0 = canvas.top() + pad;
        let y1 = (canvas.bottom() - pad).max(y0);
        Pos2::new(c.x.clamp(x0, x1), c.y.clamp(y0, y1))
    }

    /// Open the expanded Puck ring (Lagoon menu) anchored at Lagoon icon `i` (persistent).
    pub fn open_lagoon_ring(&mut self, i: usize) {
        let c = crate::canvas_ui::lagoon_band_items(self.last_canvas, self.lagoon_corner)[i.min(5)].0;
        let c = Self::clamp_ring_center(self.last_canvas, c);
        self.puck_ring = Some(PuckRing {
            center: c,
            hover: None,
            sticky: true,
            via_primary: false,
            opened: 0.0,
            anchor: c,
            sec_armed: false,
        });
    }

    fn toggle_nav_puck(&mut self, ctx: &egui::Context) {
        if self.nav_puck.is_some() {
            self.nav_puck = None;
            self.nav_drag = None;
        } else {
            let c = self.last_canvas;
            self.nav_puck = Some(NavPuck { pos: c.center(), persistent: true });
            self.toast(ctx, "缩放 / 旋转 / 移动画布 — 拖动中心：缩放 · 拖动外环：平移 · 底部旋钮：旋转");
        }
    }

    /// Execute one of the 8 expanded Puck ring slots.
    pub fn run_ring_action(&mut self, ctx: &egui::Context, i: usize) {
        match i {
            0 => self.toggle_ruler(ctx),
            1 => self.toggle_ellipse_guide(ctx),
            2 => {
                self.show_layers = !self.show_layers;
                let msg = if self.show_layers { "图层面板" } else { "图层面板已关闭" };
                self.toast(ctx, msg);
            }
            3 => {
                self.toggle_sym(2);
                let on = self.sym_mode == 2;
                self.toast(ctx, if on { "X 对称已开启（上下镜像）" } else { "对称已关闭" });
            }
            4 => {
                self.toggle_sym(1);
                let on = self.sym_mode == 1;
                self.toast(ctx, if on { "Y 对称已开启（左右镜像）" } else { "对称已关闭" });
            }
            5 => {
                self.actual_size();
                self.toast(ctx, "实际大小（100%）");
            }
            6 => self.toggle_nav_puck(ctx),
            _ => {
                let c = self.last_canvas;
                self.fit_view(c);
                self.toast(ctx, "适合窗口");
            }
        }
    }

    /// Tap (short press) on a Lagoon band icon — original semantics.
    fn run_lagoon_tap(&mut self, ctx: &egui::Context, i: usize) {
        match i {
            0 => {
                let c = self.last_canvas;
                self.fit_view(c);
                self.toast(ctx, "适合窗口");
            }
            1 => self.open_lagoon_ring(1),
            2 => {
                self.show_brush_library = !self.show_brush_library;
                let msg = if self.show_brush_library { "画笔库" } else { "画笔库已关闭" };
                self.toast(ctx, msg);
            }
            3 => {
                self.show_color_editor = !self.show_color_editor;
                let msg = if self.show_color_editor { "颜色编辑器" } else { "颜色编辑器已关闭" };
                self.toast(ctx, msg);
            }
            4 => {
                self.set_tool(Tool::Move);
                self.toast(ctx, "指针工具（移动图层）");
            }
            _ => {
                self.show_layers = !self.show_layers;
                let msg = if self.show_layers { "图层面板" } else { "图层面板已关闭" };
                self.toast(ctx, msg);
            }
        }
    }

    // ---------- round-8: touch input, fullscreen, tap actions ----------

    pub fn toggle_fullscreen(&mut self, ctx: &egui::Context) {
        self.is_fullscreen = !self.is_fullscreen;
        ctx.send_viewport_cmd(egui::ViewportCommand::Fullscreen(self.is_fullscreen));
    }

    /// True when a screen point lies over the menu bar or a floating panel/window.
    fn over_floating_ui(&self, p: Pos2) -> bool {
        if p.y < 28.0 {
            return true;
        }
        if !self.ui_hidden {
            if !self.palette_rect.is_negative() && self.palette_rect.expand(1.0).contains(p) {
                return true;
            }
            if !self.toolbar_rect.is_negative() && self.toolbar_rect.expand(1.0).contains(p) {
                return true;
            }
        }
        if self.show_layers && !self.layers_rect.is_negative() && self.layers_rect.expand(1.0).contains(p) {
            return true;
        }
        false
    }

    fn run_tap_action(&mut self, ctx: &egui::Context, a: crate::gesture::TapAction) {
        use crate::gesture::TapAction::*;
        match a {
            FitView => {
                let c = self.last_canvas;
                self.fit_view(c);
                self.toast(ctx, "适合窗口");
            }
            Undo => self.undo(),
            Redo => self.redo(),
            ToggleFullscreen => self.toggle_fullscreen(ctx),
            OpenColorEditor => {
                self.show_color_editor = !self.show_color_editor;
                self.toast(ctx, if self.show_color_editor { "颜色编辑器" } else { "颜色编辑器已关闭" });
            }
            OpenBrushLibrary => {
                self.show_brush_library = !self.show_brush_library;
                self.toast(ctx, if self.show_brush_library { "画笔库" } else { "画笔库已关闭" });
            }
        }
    }

    /// Abort an in-flight stroke/tool-drag without leaving marks (when a second finger lands
    /// or the contacts are lost).
    fn cancel_touch_stroke(&mut self, ctx: &egui::Context) {
        self.move_sel_before = None;
        if self.stroke.take().is_some() {
            if let Some(before) = self.stroke_before.take() {
                let a = self.stroke_layer;
                if let Some(layer) = self.doc.layers.get_mut(a) {
                    if layer.px.len() == before.len() {
                        layer.px.copy_from_slice(&before);
                    }
                }
                self.mark_full_dirty();
            }
        }
        if self.drag_tool.is_some() {
            if let Some(before) = self.drag_before.take() {
                let a = self.doc.active;
                if let Some(layer) = self.doc.layers.get_mut(a) {
                    if layer.px.len() == before.len() {
                        layer.px.copy_from_slice(&before);
                    }
                }
                self.mark_full_dirty();
            }
            self.drag_tool = None;
            self.drag_start = None;
            self.drag_current = None;
            self.lasso_pts.clear();
        }
        self.stroke_smooth = None;
        self.stroke_stab = None;
        self.pen_pressure = None;
        let _ = ctx;
    }

    /// True when a modal dialog / text draft owns the canvas: pointer and touch must not draw.
    fn modal_open(&self) -> bool {
        self.dialog.is_some()
            || self.recover_prompt.is_some()
            || self.size_dialog.is_some()
            || self.adjust_dialog.is_some()
            || self.rename_dialog.is_some()
            || self.text_draft.is_some()
    }

    /// Process raw touch events.
    ///
    /// * Single finger → handled by the synthetic mouse pointer from `egui-winit` (returns false),
    ///   so drawing, pucks, menus and egui widgets behave exactly as with a mouse.
    /// * Two fingers → pan / pinch / rotate (returns true, suppresses the synthetic pointer).
    /// * Three fingers → tap = undo, double-tap = fullscreen, swipes = undo / redo / colour / brushes.
    /// * Contacts are only created by `Start` events: pen hover and stray `Move` packets never
    ///   create a phantom finger, and contacts whose `End` was lost are recovered instead of
    ///   freezing the canvas.
    fn handle_touch(&mut self, ctx: &egui::Context, canvas: Rect) -> bool {
        let (events, now, any_pointer_down) = ctx.input(|i| {
            let mut ev = Vec::new();
            for e in &i.events {
                if let egui::Event::Touch { id, phase, pos, force, .. } = e {
                    ev.push((id.0, *phase, *pos, *force));
                }
            }
            (ev, i.time, i.pointer.any_down())
        });

        let had_events = !events.is_empty();
        {
            let ts = &mut self.touch_state;
            for (id, phase, pos, force) in events {
                // Only a Start creates a contact: pen hover / stray Move packets are ignored.
                crate::gesture::apply_contact(&mut ts.touches, id, phase, pos, force);
            }
            if had_events {
                ts.last_event = now;
            }
            ts.touches.sort_by_key(|t| t.0);
        }

        // Recovery: contacts remain but the pointer is up and nothing has arrived for a while
        // (lost End event, system gesture takeover, …). Never let that hold the canvas hostage.
        if crate::gesture::contacts_stale(self.touch_state.touches.len(), any_pointer_down, now, self.touch_state.last_event, 1.0) {
            self.cancel_touch_stroke(ctx);
            self.touch_state.clear_all();
            return false;
        }

        let positions: Vec<Pos2> = self.touch_state.touches.iter().map(|t| t.1).collect();
        let actions = self.touch_state.tracker.set_touches(&positions, now);
        for a in actions {
            self.run_tap_action(ctx, a);
        }
        let n = positions.len();
        if n == 0 {
            self.touch_state.prev_pair = None;
            self.touch_state.suppress = false;
            return false;
        }
        if n >= 2 {
            // Multi-finger gesture takes over: abort a stroke the first finger may have begun.
            if self.stroke.is_some() || self.drag_tool.is_some() {
                self.cancel_touch_stroke(ctx);
            }
            self.touch_state.suppress = true;
            if !self.touch_gestures {
                self.touch_state.prev_pair = Some((positions[0], positions[1]));
                return true;
            }
            if n == 2 {
                let a = positions[0];
                let b = positions[1];
                if let Some(prev) = self.touch_state.prev_pair {
                    let d = crate::gesture::two_finger_delta(prev, (a, b));
                    let centroid = Pos2::new((a.x + b.x) * 0.5, (a.y + b.y) * 0.5);
                    if d.pan.length_sq() > 0.0001 {
                        self.pan += d.pan;
                        ctx.request_repaint();
                    }
                    if (d.zoom - 1.0).abs() > 1e-4 {
                        self.zoom_at(canvas, centroid, d.zoom);
                        ctx.request_repaint();
                    }
                    if d.rot.abs() > 1e-5 {
                        self.rotate_about(canvas, centroid, d.rot);
                        ctx.request_repaint();
                    }
                    if (d.zoom - 1.0).abs() > 1e-4 || d.rot.abs() > 1e-5 {
                        self.status = format!("{:.0}%  ·  {:.0}°", self.zoom * 100.0, self.view_rot.to_degrees());
                        self.status_time = f64::MAX;
                    }
                }
                self.touch_state.prev_pair = Some((a, b));
            } else {
                self.touch_state.prev_pair = None;
            }
            return true;
        }
        // Single remaining contact.
        self.touch_state.prev_pair = None;
        if self.touch_state.suppress {
            // Leftover finger after a gesture: wait for every finger to lift.
            return true;
        }
        // Pen Mode: fingers never draw (only a pen, which reports pressure, or the mouse).
        let (_, pos, force) = self.touch_state.touches[0];
        if self.pen_mode {
            if force.is_none() {
                return true;
            }
            let _ = pos;
        }
        // Otherwise hand the contact to the synthetic pointer path.
        false
    }

    // ---------- frame input handling (canvas) ----------

    pub fn handle_canvas(&mut self, ctx: &egui::Context, canvas: Rect) {
        self.last_canvas = canvas;
        if self.press_hold.is_some() {
        }
        if self.handle_touch(ctx, canvas) {
            return;
        }
        // Dialogs / text drafts own the canvas: no drawing, puck dragging or menus behind them.
        if self.modal_open() {
            return;
        }
        let brush_puck = crate::canvas_ui::brush_puck_pos(canvas, self.brush_puck_offset());
        let color_puck = crate::canvas_ui::color_puck_pos(canvas, self.color_puck_offset());
        let lag_corner = self.lagoon_corner;
        let lag_center = crate::canvas_ui::lagoon_center(canvas, lag_corner);
        let lag_buttons = crate::canvas_ui::lagoon_band_items(canvas, lag_corner);
        let lag_inner = crate::canvas_ui::lagoon_inner(canvas, lag_corner);

        let (pointer, primary_down, primary_pressed, primary_released, secondary_pressed, secondary_down, secondary_released, middle_down, modifiers, scroll, delta, moves, touch_force, touch_ended) = ctx.input(|i| {
            // Use every pointer-move event of this frame (not just the final cursor
            // position) so fast strokes keep a dense, smooth input trail.
            let mut mv: Vec<Pos2> = Vec::new();
            let mut force: Option<f32> = None;
            let mut ended = false;
            for e in &i.events {
                match e {
                    egui::Event::PointerMoved(p) => mv.push(*p),
                    egui::Event::Touch { phase, force: f, .. } => match phase {
                        egui::TouchPhase::Start | egui::TouchPhase::Move => {
                            if let Some(v) = f {
                                force = Some(*v);
                            }
                        }
                        egui::TouchPhase::End | egui::TouchPhase::Cancel => ended = true,
                        _ => {}
                    },
                    _ => {}
                }
            }
            (
                i.pointer.interact_pos(),
                i.pointer.primary_down(),
                i.pointer.primary_pressed(),
                i.pointer.primary_released(),
                i.pointer.secondary_pressed(),
                i.pointer.secondary_down(),
                i.pointer.secondary_released(),
                i.pointer.middle_down(),
                i.modifiers,
                i.smooth_scroll_delta,
                i.pointer.delta(),
                mv,
                force,
                ended,
            )
        });
        // Pen pressure (Windows WM_POINTER pen arrives as Touch with a normalised force)
        if let Some(f) = touch_force {
            self.pen_pressure = Some(f);
            crate::tablet::note_seen();
        } else if primary_pressed {
            // A fresh press without pen force is a mouse press: pressure returns to 100%.
            self.pen_pressure = None;
        }
        let over_canvas = pointer.map_or(false, |p| canvas.contains(p));
        let over_overlay = pointer.map_or(false, |p| {
            (!self.ui_hidden
                && ((!self.palette_rect.is_negative() && self.palette_rect.expand(1.0).contains(p))
                    || (!self.toolbar_rect.is_negative() && self.toolbar_rect.expand(1.0).contains(p))))
                || (self.show_layers && !self.layers_rect.is_negative() && self.layers_rect.expand(1.0).contains(p))
        });
        let want_ui = ctx.wants_pointer_input() || over_overlay;
        let shift = modifiers.shift;
        let now = ctx.input(|i| i.time);

        // ---- expanded Puck ring (Lagoon Menu) ----
        if self.puck_ring.is_some() {
            let mut ring = self.puck_ring.take().unwrap();
            let mouse = pointer.unwrap_or(ring.center);
            let held = if ring.via_primary { primary_down } else { secondary_down };
            ring.hover = ring_hit(ring.center, mouse);
            if ring.sec_armed {
                // Opened by a right-press on a Puck. While the right button is still down we keep
                // tracking the pointer: releasing over a slot runs it (press-drag-release), but
                // releasing in the middle does NOT close the wheel — it stays open like a click
                // menu so a plain right-click works too.
                if secondary_released || !secondary_down {
                    ring.sec_armed = false;
                    if let Some(i) = ring.hover {
                        self.run_ring_action(ctx, i);
                    } else {
                        self.puck_ring = Some(ring);
                        ctx.request_repaint();
                    }
                } else {
                    self.puck_ring = Some(ring);
                    ctx.request_repaint();
                }
                return;
            }
            if ring.sticky {
                let esc = ctx.input(|i| i.key_pressed(egui::Key::Escape));
                if primary_pressed {
                    if let Some(i) = ring.hover {
                        self.run_ring_action(ctx, i);
                    }
                    // Clicking anywhere else closes the ring — never leave it stuck open.
                } else if secondary_pressed || esc {
                    // right click / Esc dismisses
                } else {
                    self.puck_ring = Some(ring);
                    ctx.request_repaint();
                }
                return;
            }
            if held {
                self.puck_ring = Some(ring);
                // Keep frames coming while the ring is held so hover feedback stays live even
                // when the pointer does not move (otherwise the ring can look stuck/unresponsive).
                ctx.request_repaint();
            } else if let Some(i) = ring.hover {
                self.run_ring_action(ctx, i);
            }
            let _ = secondary_released;
            return;
        }

        // ---- marking menu currently open (tap-hold on a Lagoon icon or layer row) ----
        if self.marking.is_some() {
            let mut mm = self.marking.take().unwrap();
            let mouse = pointer.unwrap_or(mm.center);
            let n = mm.items.len();
            mm.hover = mark_hit(mm.center, n, mouse);
            if mm.via_secondary {
                if mm.sec_armed {
                    // Opened by a right press: hold + drag to a slot and release runs it; a plain
                    // right-click (release in the middle) keeps the wheel open as a sticky menu.
                    if secondary_released || !secondary_down {
                        mm.sec_armed = false;
                        if let Some(i) = mm.hover {
                            let act = mm.items[i].act;
                            self.marking = Some(mm);
                            self.run_marking_action(ctx, act);
                            self.marking = None;
                            self.layer_click_suppress = true;
                            self.force_repaint = true;
                        } else {
                            self.marking = Some(mm);
                            ctx.request_repaint();
                        }
                    } else {
                        self.marking = Some(mm);
                        ctx.request_repaint();
                    }
                    return;
                }
                // Right-click wheel: sticky. Left-click a slot to run it, click outside / right-click again / Esc to close.
                let esc = ctx.input(|i| i.key_pressed(egui::Key::Escape));
                if primary_pressed {
                    if let Some(i) = mm.hover {
                        let act = mm.items[i].act;
                        self.marking = Some(mm);
                        self.run_marking_action(ctx, act);
                    }
                    self.marking = None;
                    self.layer_click_suppress = true;
                    self.force_repaint = true;
                } else if (secondary_pressed && now - mm.opened_at > 0.15) || esc {
                    self.marking = None;
                    self.force_repaint = true;
                } else {
                    self.marking = Some(mm);
                    ctx.request_repaint();
                }
                return;
            }
            if !primary_down {
                if let Some(i) = mm.hover {
                    let act = mm.items[i].act;
                    let suppress = mm.swallow_row;
                    // put back so layer actions can read `layer_idx`
                    self.marking = Some(mm);
                    self.run_marking_action(ctx, act);
                    self.marking = None;
                    if suppress {
                        self.layer_click_suppress = true;
                    }
                } else if mm.swallow_row {
                    self.layer_click_suppress = true;
                }
                self.press_hold = None;
            } else {
                self.marking = Some(mm);
                ctx.request_repaint();
            }
            return;
        }

        // ---- pending press-and-hold (Lagoon band icons / Layer Editor rows) ----
        if let Some(mut ph) = self.press_hold {
            // Keep frames coming while a button is held so the 0.35 s hold timer actually fires
            // without needing mouse movement.
            ctx.request_repaint_after(std::time::Duration::from_millis(30));
            match ph.kind {
                HoldKind::Lagoon(i) => {
                    if primary_down {
                        let mouse = pointer.unwrap_or(ph.start);
                        if !ph.opened && (mouse - ph.start).length() > 18.0 {
                            self.press_hold = None;
                            return;
                        }
                        if !ph.opened && now - ph.t0 >= 0.35 {
                            ph.opened = true;
                            if i == 1 {
                                // Lagoon Menu icon: open the expanded ring anchored on the icon
                                let c = Self::clamp_ring_center(canvas, lag_buttons[1].0);
                                self.puck_ring = Some(PuckRing {
                                    center: c,
                                    hover: None,
                                    sticky: false,
                                    via_primary: true,
                                    opened: now,
                                    anchor: ph.start,
                                    sec_armed: false,
                                });
                                self.press_hold = None;
                            } else {
                                let kind = match i {
                                    0 => MarkingKind::LagoonView,
                                    2 => MarkingKind::LagoonBrush,
                                    3 => MarkingKind::LagoonColor,
                                    4 => MarkingKind::LagoonPointer,
                                    _ => MarkingKind::LagoonLayer,
                                };
                                self.press_hold = None;
                                self.open_marking(kind, ph.start, now, self.doc.active);
                            }
                            return;
                        }
                        self.press_hold = Some(ph);
                        return;
                    }
                    // released before the hold threshold → tap action if still over the icon
                    let mouse = pointer.unwrap_or(ph.start);
                    self.press_hold = None;
                    if !ph.opened && (mouse - lag_buttons[i].0).length() <= 24.0 {
                        self.run_lagoon_tap(ctx, i);
                    }
                    return;
                }
                HoldKind::LayerRow(idx) => {
                    if primary_down {
                        if !ph.opened && now - ph.t0 >= 0.35 {
                            ph.opened = true;
                            self.press_hold = None;
                            self.open_marking(MarkingKind::LayerRow(idx), ph.start, now, idx);
                            return;
                        }
                        self.press_hold = Some(ph);
                        return;
                    }
                    self.press_hold = None;
                    return;
                }
            }
        }
        self.layer_click_suppress = false;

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
            let factor = (scroll.y * 0.0016).exp();
            self.zoom_at(canvas, p, factor);
        }

        // Panning: middle button drag, or Space + primary drag (not when grabbing the nav puck)
        let on_nav_puck = self
            .nav_puck
            .map_or(false, |np| pointer.map_or(false, |p| p.distance(np.pos) <= NAV_RADIUS + 8.0));
        let want_pan = middle_down || (self.space_down && primary_down && !on_nav_puck);
        if want_pan && (over_canvas || self.panning) {
            self.panning = true;
            self.pan += delta;
        } else if !primary_down && !middle_down {
            self.panning = false;
        }
        if self.panning {
            ctx.set_cursor_icon(egui::CursorIcon::Grabbing);
            return;
        }
        if self.space_down {
            ctx.set_cursor_icon(egui::CursorIcon::Grab);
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
            ctx.request_repaint();
            return;
        }

        // Moving a floating puck by its grip handle
        if self.layout_drag.is_some() {
            if primary_down {
                if let Some(p) = pointer {
                    let d = self.layout_drag.unwrap();
                    let off = d.start_off + (p - d.start_pointer);
                    let off = Vec2::new(
                        off.x.clamp(26.0, (canvas.width() - 26.0).max(26.0)),
                        off.y.clamp(26.0, (canvas.height() - 26.0).max(26.0)),
                    );
                    match d.target {
                        LayoutTarget::BrushPuck => self.brush_puck_off = Some(off),
                        LayoutTarget::ColorPuck => self.color_puck_off = Some(off),
                    }
                }
                return;
            }
            self.layout_drag = None;
            self.mark_settings_dirty();
            return;
        }

        // Re-docking the Lagoon: live-snap to the nearest canvas corner while dragging the hollow
        if self.lagoon_dragging {
            if primary_down {
                if let Some(p) = pointer {
                    let c = crate::canvas_ui::nearest_lagoon_corner(canvas, p);
                    if c != self.lagoon_corner {
                        self.lagoon_corner = c;
                    }
                }
                return;
            }
            self.lagoon_dragging = false;
            self.mark_settings_dirty();
            return;
        }

        // Navigation puck (spacebar / expanded ring "Zoom · Rotate · Move Canvas")
        if self.nav_puck.is_some() {
            let np = self.nav_puck.unwrap();
            if self.nav_drag.is_some() {
                if primary_down {
                    if let Some(p) = pointer {
                        let mut d = self.nav_drag.unwrap();
                        match d.mode {
                            NavMode::Zoom => {
                                let dx = p.x - d.last.x;
                                if dx.abs() > 0.01 {
                                    self.zoom_at(canvas, np.pos, (dx * 0.01).exp());
                                    d.last = p;
                                    self.status = format!("缩放 {:.0}%", self.zoom * 100.0);
                                    self.status_time = f64::MAX;
                                }
                            }
                            NavMode::Pan => {
                                self.pan += p - d.last;
                                d.last = p;
                            }
                            NavMode::Rotate => {
                                let ang = (p.y - np.pos.y).atan2(p.x - np.pos.x);
                                let delta = crate::gesture::normalize_angle(ang - d.start_angle);
                                self.view_rot = crate::gesture::normalize_angle(d.start_rot + delta);
                                self.status = format!("旋转 {:.0}°", self.view_rot.to_degrees());
                                self.status_time = f64::MAX;
                            }
                        }
                        self.nav_drag = Some(d);
                    }
                    return;
                }
                self.nav_drag = None;
                self.status_time = now + 0.9;
                return;
            }
            if primary_pressed {
                if let Some(p) = pointer {
                    if np.persistent && p.distance(np.pos + Vec2::new(56.0, -56.0)) <= 13.0 {
                        self.nav_puck = None;
                        self.nav_drag = None;
                        return;
                    }
                    let v = p - np.pos;
                    let r = v.length();
                    if r <= 30.0 {
                        self.nav_drag = Some(NavDrag { mode: NavMode::Zoom, last: p, start_angle: 0.0, start_rot: self.view_rot });
                        return;
                    }
                    let knob = np.pos + Vec2::new(0.0, 61.0);
                    if p.distance(knob) <= 15.0 {
                        self.nav_drag = Some(NavDrag { mode: NavMode::Rotate, last: p, start_angle: v.y.atan2(v.x), start_rot: self.view_rot });
                        return;
                    }
                    if r <= NAV_RADIUS + 4.0 {
                        self.nav_drag = Some(NavDrag { mode: NavMode::Pan, last: p, start_angle: 0.0, start_rot: self.view_rot });
                        return;
                    }
                }
            }
        }

        // Dragging a Ruler / Ellipse guide (move or handle resize / rotate)
        if self.guide_drag.is_some() {
            if primary_down {
                if let Some(p) = pointer {
                    let gd = self.guide_drag.unwrap();
                    let (x, y) = self.screen_to_doc(canvas, p);
                    let (sx, sy) = self.screen_to_doc(canvas, gd.start_pointer);
                    let ddx = (x - sx) as f32;
                    let ddy = (y - sy) as f32;
                    if gd.ellipse {
                        if let Some(mut g) = self.ellipse_guide {
                            let (s, c) = gd.start_angle.sin_cos();
                            let lx = ddx * c + ddy * s;
                            let ly = -ddx * s + ddy * c;
                            match gd.part {
                                GuidePart::Move => {
                                    g.cx = gd.start_cx + ddx;
                                    g.cy = gd.start_cy + ddy;
                                }
                                GuidePart::AxisX => g.rx = (gd.start_rx + lx).clamp(12.0, 8000.0),
                                _ => g.ry = (gd.start_ry + ly).clamp(12.0, 8000.0),
                            }
                            self.ellipse_guide = Some(g);
                        }
                    } else if let Some(mut r) = self.ruler {
                        match gd.part {
                            GuidePart::Move => {
                                r.cx = gd.start_cx + ddx;
                                r.cy = gd.start_cy + ddy;
                            }
                            _ => {
                                let vx = x as f32 - gd.start_cx;
                                let vy = y as f32 - gd.start_cy;
                                let mut ang = vy.atan2(vx);
                                if gd.part == GuidePart::EndpointA {
                                    ang += std::f32::consts::PI;
                                }
                                r.cx = gd.start_cx;
                                r.cy = gd.start_cy;
                                r.angle = crate::gesture::normalize_angle(ang);
                                r.len = (2.0 * vx.hypot(vy)).clamp(40.0, 8000.0);
                            }
                        }
                        self.ruler = Some(r);
                    }
                    self.status = if gd.ellipse { "拖动椭圆参考线 · 手柄调整大小 · 中心可移动".to_string() } else { "拖动标尺 · 端点手柄旋转并缩放".to_string() };
                    self.status_time = f64::MAX;
                }
                return;
            }
            self.guide_drag = None;
            self.status_time = now + 0.9;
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
                    self.status = format!("色相 {:.0}°    ·    {}", h * 360.0, crate::ui::hex(rgb));
                    self.status_time = f64::MAX;
                }
                return;
            }
            self.hue_drag = false;
            self.status_time = ctx.input(|i| i.time) + 0.9;
            return;
        }

        // Brush Puck drag: locked to one axis (↔ size or ↕ opacity); a click opens the Brush Library
        if self.puck_drag.is_some() {
            if primary_down {
                if let Some(p) = pointer {
                    let mut d = self.puck_drag.unwrap();
                    let dx = p.x - d.start.x;
                    let dy = p.y - d.start.y;
                    if !d.moved && dx.hypot(dy) > 3.5 {
                        d.moved = true;
                        d.axis = lock_drag_axis(dx, dy);
                    }
                    if d.moved {
                        if d.axis.is_none() {
                            d.axis = lock_drag_axis(dx, dy);
                        }
                        let (size, opacity) = puck_values_after_drag(d.base_size, d.base_opacity, dx, dy, d.axis);
                        let params = self.active_params_mut();
                        params.size = size;
                        params.opacity = opacity;
                        self.status = match d.axis {
                            Some(DragAxis::Horizontal) => format!("大小 {:.0} px    ·    已锁定 ↔", params.size),
                            Some(DragAxis::Vertical) => format!("不透明度 {:.0}%    ·    已锁定 ↕", params.opacity * 100.0),
                            None => "左右拖动调大小，上下拖动调不透明度".to_string(),
                        };
                        self.status_time = f64::MAX;
                    }
                    self.puck_drag = Some(d);
                }
                return;
            }
            if let Some(d) = self.puck_drag.take() {
                if !d.moved {
                    // Clicking the Brush Puck always opens the Brush panel (complete settings +
                    // compact chooser); it auto-hides like the Color Editor when the canvas is touched.
                    self.show_brush_library = true;
                }
            }
            self.status_time = ctx.input(|i| i.time) + 0.9;
            return;
        }

        // Color Puck disc: locked to one axis (↔ saturation or ↕ value); a click opens the Color Editor
        if self.sv_drag.is_some() {
            if primary_down {
                if let Some(p) = pointer {
                    let mut sv = self.sv_drag.unwrap();
                    let dx = p.x - sv.start.x;
                    let dy = p.y - sv.start.y;
                    if !sv.moved && dx.hypot(dy) > 3.5 {
                        sv.moved = true;
                        sv.axis = lock_drag_axis(dx, dy);
                    }
                    if sv.moved {
                        if sv.axis.is_none() {
                            sv.axis = lock_drag_axis(dx, dy);
                        }
                        let (rgb, s, v) = sv_values_after_drag(self.hue, sv.base_sat, sv.base_val, dx, dy, sv.axis);
                        self.set_fg(rgb);
                        self.status = match sv.axis {
                            Some(DragAxis::Horizontal) => format!("饱和度 {:.0}%    ·    已锁定 ↔    ·    {}", s * 100.0, crate::ui::hex(rgb)),
                            Some(DragAxis::Vertical) => format!("明度 {:.0}%    ·    已锁定 ↕    ·    {}", v * 100.0, crate::ui::hex(rgb)),
                            None => "左右拖动调饱和度，上下拖动调明度".to_string(),
                        };
                        self.status_time = f64::MAX;
                    }
                    self.sv_drag = Some(sv);
                }
                return;
            }
            if let Some(sv) = self.sv_drag.take() {
                if !sv.moved {
                    // A tap always opens the Colour Editor; closing is done with its × / Esc so a
                    // stray second tap can never make the picker vanish while painting.
                    self.show_color_editor = true;
                }
            }
            self.status_time = ctx.input(|i| i.time) + 0.9;
            return;
        }

        if !over_canvas && self.stroke.is_none() && self.drag_tool.is_none() {
            return;
        }

        // Right-press on a Puck opens the expanded Puck ring (Lagoon Menu) instead of the canvas radial
        if secondary_pressed && over_canvas && !want_ui && !self.ui_hidden {
            if let Some(p) = pointer {
                let on_brush = self.show_brush_puck && p.distance(brush_puck) <= 46.0;
                let on_color = self.show_color_puck && p.distance(color_puck) <= 44.0;
                if on_brush || on_color {
                    let c = if on_brush { brush_puck } else { color_puck };
                    let c = Self::clamp_ring_center(canvas, c);
                    // Right-clicking a Puck opens the ring as a sticky wheel (a plain right-click
                    // leaves it open; holding the button and dragging to a slot still works).
                    self.puck_ring = Some(PuckRing {
                        center: c,
                        hover: None,
                        sticky: true,
                        via_primary: false,
                        opened: now,
                        anchor: p,
                        sec_armed: true,
                    });
                    ctx.request_repaint();
                    return;
                }
            }
        }

        // Open lagoon by right-click on the canvas
        if secondary_pressed && over_canvas && !want_ui {
            self.lagoon = Some(LagoonState { center: pointer.unwrap_or(lag_center) });
            ctx.request_repaint();
            return;
        }

        if primary_pressed && !want_ui && !over_overlay && !self.ui_hidden {
            if let Some(p) = pointer {
                // Lagoon band buttons (docked quarter-annulus tray)
                if self.show_lagoon {
                    for (i, (bp, _)) in lag_buttons.iter().enumerate() {
                        if p.distance(*bp) <= 21.0 {
                            self.press_hold = Some(PressHold { kind: HoldKind::Lagoon(i), start: p, t0: now, opened: false });
                            return;
                        }
                    }
                    // Ruler / Ellipse guide handles sit above the canvas but below the pucks
                    if self.start_guide_drag(canvas, p) {
                        return;
                    }
                    // mini Brush Puck: drag adjusts size / opacity, a click opens the Brush Library
                    if p.distance(lag_inner.brush) <= 20.0 {
                        let params = self.active_params();
                        self.puck_drag = Some(PuckDrag { start: p, base_size: params.size, base_opacity: params.opacity, moved: false, axis: None });
                        return;
                    }
                    if p.distance(lag_inner.color) <= 14.0 {
                        self.show_color_editor = true;
                        return;
                    }
                    if p.distance(lag_inner.undo) <= 16.0 {
                        self.undo();
                        return;
                    }
                    if p.distance(lag_inner.redo) <= 16.0 {
                        self.redo();
                        return;
                    }
                    // hollow tray: drag to re-dock the Lagoon in another corner
                    if crate::canvas_ui::over_lagoon_hollow(canvas, lag_corner, p) {
                        self.lagoon_dragging = true;
                        return;
                    }
                }
                if !self.show_lagoon && self.start_guide_drag(canvas, p) {
                    return;
                }
                // Brush Puck move grip (checked before the puck body)
                if self.show_brush_puck && p.distance(crate::canvas_ui::brush_puck_grip(brush_puck)) <= crate::canvas_ui::PUCK_GRIP_RADIUS + 2.0 {
                    self.layout_drag = Some(LayoutDrag { target: LayoutTarget::BrushPuck, start_pointer: p, start_off: self.brush_puck_offset() });
                    return;
                }
                // Brush Puck: press starts a size / opacity drag; a click opens the Brush Library
                if self.show_brush_puck && p.distance(brush_puck) <= 43.0 {
                    let params = self.active_params();
                    self.puck_drag = Some(PuckDrag { start: p, base_size: params.size, base_opacity: params.opacity, moved: false, axis: None });
                    return;
                }
                // Color Puck: ring drags hue, disc drags saturation / value, click disc opens the Color Editor,
                // small disc swaps foreground / background, grip moves the puck
                if self.show_color_puck {
                    if p.distance(crate::canvas_ui::color_puck_grip(color_puck)) <= crate::canvas_ui::PUCK_GRIP_RADIUS + 2.0 {
                        self.layout_drag = Some(LayoutDrag { target: LayoutTarget::ColorPuck, start_pointer: p, start_off: self.color_puck_offset() });
                        return;
                    }
                    let sec = Pos2::new(color_puck.x + 19.0, color_puck.y + 19.0);
                    if p.distance(sec) <= 13.0 {
                        let fg = self.fg;
                        let bg = self.bg;
                        self.bg = fg;
                        self.set_fg(bg);
                        self.toast(ctx, "已交换前景色与背景色");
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
                        self.status = format!("色相 {:.0}°    ·    {}", h * 360.0, crate::ui::hex(rgb));
                        self.status_time = f64::MAX;
                        return;
                    }
                    if d < 28.0 {
                        self.sv_drag = Some(SvDrag { start: p, base_sat: self.sat, base_val: self.val, moved: false, axis: None });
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
                // Touching the canvas with the brush / any tool dismisses the floating Color Editor
                // and the Brush panel, so the artwork is never left half-covered while painting.
                if self.show_color_editor {
                    self.show_color_editor = false;
                }
                if self.show_brush_library {
                    self.show_brush_library = false;
                }
                // Hold Alt with a painting tool to sample a colour (like the original's temporary eyedropper)
                if modifiers.alt && matches!(self.tool, Tool::Brush | Tool::Eraser | Tool::Smudge) {
                    self.pick_color_at(ctx, x, y);
                } else {
                    self.on_pointer_down(ctx, x, y, shift, modifiers.alt);
                }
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
                // Pen/touch release can drop the pointer from `interact_pos()` in the same frame;
                // fall back to the last known document position instead of jumping to (0, 0).
                let end = doc_pos
                    .or(self.drag_current)
                    .or(self.cursor_doc)
                    .unwrap_or((0.0, 0.0));
                self.on_pointer_up(ctx, end.0, end.1, modifiers.alt);
            }
        }
        if touch_ended && self.stroke.is_none() {
            self.pen_pressure = None;
        }
    }


    /// Hit-test Ruler / Ellipse guide handles; starts a guide drag when one is grabbed.
    fn start_guide_drag(&mut self, canvas: Rect, p: Pos2) -> bool {
        if let Some(g) = self.ellipse_guide {
            let c = self.doc_to_screen(canvas, g.cx, g.cy);
            let (s, co) = g.angle.sin_cos();
            let hx = self.doc_to_screen(canvas, g.cx + g.rx * co, g.cy + g.rx * s);
            let hy = self.doc_to_screen(canvas, g.cx - g.ry * s, g.cy + g.ry * co);
            let mk = |part| GuideDrag {
                ellipse: true,
                part,
                start_pointer: p,
                start_cx: g.cx,
                start_cy: g.cy,
                start_angle: g.angle,
                start_rx: g.rx,
                start_ry: g.ry,
                start_len: 0.0,
            };
            if p.distance(hx) <= 14.0 {
                self.guide_drag = Some(mk(GuidePart::AxisX));
                return true;
            }
            if p.distance(hy) <= 14.0 {
                self.guide_drag = Some(mk(GuidePart::AxisY));
                return true;
            }
            if p.distance(c) <= 20.0 {
                self.guide_drag = Some(mk(GuidePart::Move));
                return true;
            }
        }
        if let Some(r) = self.ruler {
            let (a, b) = r.endpoints();
            let sa = self.doc_to_screen(canvas, a.0, a.1);
            let sb = self.doc_to_screen(canvas, b.0, b.1);
            let sc = self.doc_to_screen(canvas, r.cx, r.cy);
            let mk = |part| GuideDrag {
                ellipse: false,
                part,
                start_pointer: p,
                start_cx: r.cx,
                start_cy: r.cy,
                start_angle: r.angle,
                start_rx: 0.0,
                start_ry: 0.0,
                start_len: r.len,
            };
            if p.distance(sb) <= 14.0 {
                self.guide_drag = Some(mk(GuidePart::EndpointB));
                return true;
            }
            if p.distance(sa) <= 14.0 {
                self.guide_drag = Some(mk(GuidePart::EndpointA));
                return true;
            }
            if p.distance(sc) <= 18.0 {
                self.guide_drag = Some(mk(GuidePart::Move));
                return true;
            }
        }
        false
    }

    /// Apply a layer action to layer `idx` (making it active first).
    pub fn apply_layer_action(&mut self, ctx: &egui::Context, idx: usize, action: LayerAction) {
        let n = self.doc.layers.len();
        if n == 0 {
            return;
        }
        let idx = idx.min(n - 1);
        match action {
            LayerAction::Add => {
                let before = self.doc.clone();
                let layer = Layer::new(&format!("图层 {}", n + 1), self.doc.width, self.doc.height);
                self.doc.insert_layer(idx + 1, layer);
                self.doc.active = (idx + 1).min(self.doc.layers.len() - 1);
                self.history.push_snapshot(before);
                self.mark_full_dirty();
            }
            LayerAction::Duplicate => {
                let before = self.doc.clone();
                if let Some(src) = self.doc.layers.get(idx).cloned() {
                    let mut nl = src.clone();
                    nl.name = format!("{} 副本", src.name);
                    self.doc.insert_layer(idx + 1, nl);
                    self.doc.active = (idx + 1).min(self.doc.layers.len() - 1);
                    self.history.push_snapshot(before);
                    self.mark_full_dirty();
                }
            }
            LayerAction::Delete => {
                if self.doc.layers.len() > 1 {
                    let before = self.doc.clone();
                    self.doc.layers.remove(idx);
                    self.doc.active = idx.saturating_sub(1).min(self.doc.layers.len() - 1);
                    self.history.push_snapshot(before);
                    self.mark_full_dirty();
                } else {
                    self.toast(ctx, "最后一个图层不能删除");
                }
            }
            LayerAction::MergeDown => {
                self.doc.active = idx;
                let before = self.doc.clone();
                if self.doc.merge_down() {
                    self.history.push_snapshot(before);
                    self.mark_full_dirty();
                    self.toast(ctx, "已向下合并");
                } else {
                    self.toast(ctx, "下方没有可合并的图层");
                }
            }
            LayerAction::MoveUp => {
                if idx + 1 < self.doc.layers.len() {
                    let before = self.doc.clone();
                    self.doc.layers.swap(idx, idx + 1);
                    self.doc.active = idx + 1;
                    self.history.push_snapshot(before);
                    self.mark_full_dirty();
                }
            }
            LayerAction::MoveDown => {
                if idx > 0 {
                    let before = self.doc.clone();
                    self.doc.layers.swap(idx, idx - 1);
                    self.doc.active = idx - 1;
                    self.history.push_snapshot(before);
                    self.mark_full_dirty();
                }
            }
            LayerAction::ToggleVisible => {
                if let Some(l) = self.doc.layers.get_mut(idx) {
                    l.visible = !l.visible;
                    self.doc.modified = true;
                    self.mark_full_dirty();
                }
            }
            LayerAction::ToggleLock => {
                if let Some(l) = self.doc.layers.get_mut(idx) {
                    l.locked = !l.locked;
                    self.doc.modified = true;
                }
            }
            LayerAction::ToggleClip => {
                if self.doc.layers.get(idx).map_or(false, |l| l.locked) {
                    self.toast(ctx, "图层已锁定");
                    return;
                }
                let before = self.doc.clone();
                if let Some(l) = self.doc.layers.get_mut(idx) {
                    l.clip = !l.clip;
                    let on = l.clip;
                    self.doc.modified = true;
                    self.history.push_snapshot(before);
                    self.mark_full_dirty();
                    self.toast(ctx, if on { "剪贴蒙版已开启 — 只显示在下方图层范围内" } else { "剪贴蒙版已关闭" });
                }
            }
            LayerAction::Clear => {
                if self.doc.layers.get(idx).map_or(false, |l| l.locked) {
                    self.toast(ctx, "图层已锁定");
                    return;
                }
                let before = self.doc.clone();
                if let Some(l) = self.doc.layers.get_mut(idx) {
                    l.px.fill(0);
                }
                self.doc.modified = true;
                self.history.push_snapshot(before);
                self.mark_full_dirty();
                self.toast(ctx, "图层已清空");
            }
            LayerAction::Rename => {
                if let Some(l) = self.doc.layers.get(idx) {
                    self.rename_dialog = Some(RenameDialog { kind: RenameKind::Layer(idx), text: l.name.clone(), select_all: true });
                }
            }
        }
    }

    /// Commit the rename dialog (Enter / OK).
    pub fn commit_rename(&mut self, kind: RenameKind, text: String) {
        let name = text.trim().to_string();
        if name.is_empty() {
            return;
        }
        match kind {
            RenameKind::Layer(idx) => {
                if idx < self.doc.layers.len() && self.doc.layers[idx].name != name {
                    let before = self.doc.clone();
                    self.doc.layers[idx].name = name;
                    self.doc.modified = true;
                    self.history.push_snapshot(before);
                }
            }
            RenameKind::Brush(idx) => {
                if let Some(p) = self.presets.get_mut(idx) {
                    p.name = name;
                }
            }
        }
    }

    fn begin_layer_edit(&mut self) -> Option<Vec<u8>> {
        let a = self.doc.active;
        let layer = self.doc.layers.get(a)?;
        if layer.locked {
            self.toast_ctx("图层已锁定");
            return None;
        }
        Some(layer.px.clone())
    }

    /// Sample the composited colour under a document-space point and make it the foreground colour.
    pub fn pick_color_at(&mut self, ctx: &egui::Context, x: f32, y: f32) {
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
                self.toast(ctx, format!("已取色 #{:02X}{:02X}{:02X}", c[0], c[1], c[2]));
            }
        }
    }

    fn toast_ctx(&mut self, msg: &str) {
        self.status = msg.to_string();
        // status_time is updated in ui via ctx; here just leave visible (ui sets 0 so it persists until next toast)
        self.status_time = f64::MAX;
    }

    /// Colours used by the Gradient tool: foreground → background (Alt: foreground → transparent).
    fn gradient_colors(&self, alt: bool) -> ([u8; 4], [u8; 4]) {
        let ca = [self.fg[0], self.fg[1], self.fg[2], 255];
        let cb = if alt {
            [self.fg[0], self.fg[1], self.fg[2], 0]
        } else {
            [self.bg[0], self.bg[1], self.bg[2], 255]
        };
        (ca, cb)
    }

    /// Recompute the Move / Gradient drag from the snapshot taken at press, so every frame
    /// shows a live preview of what will be committed on release.
    fn preview_drag_tool(&mut self, x: f32, y: f32, alt: bool) {
        let Some(start) = self.drag_start else { return };
        let Some(before) = self.drag_before.clone() else { return };
        let a = self.doc.active;
        if a >= self.doc.layers.len() {
            return;
        }
        let w = self.doc.width;
        let h = self.doc.height;
        match self.drag_tool {
            Some(Tool::Move) => {
                let dx = (x - start.0).round() as i32;
                let dy = (y - start.1).round() as i32;
                let mask = self.move_sel_before.as_ref().map(|s| s.mask.clone());
                {
                    let layer = &mut self.doc.layers[a];
                    layer.px.copy_from_slice(&before);
                    if dx != 0 || dy != 0 {
                        crate::tools::move_layer_masked(layer, w, h, dx, dy, mask.as_deref());
                    }
                }
                if let Some(orig) = self.move_sel_before.clone() {
                    let mut sel = orig;
                    if dx != 0 || dy != 0 {
                        crate::tools::shift_mask(&mut sel.mask, w, h, dx, dy);
                        sel.recompute_bounds(w, h);
                    }
                    self.selection = if sel.is_active() { Some(sel) } else { None };
                }
                self.mark_full_dirty();
            }
            Some(Tool::Gradient) => {
                let (ca, cb) = self.gradient_colors(alt);
                let mask = self.selection.as_ref().map(|s| s.mask.clone());
                let layer = &mut self.doc.layers[a];
                layer.px.copy_from_slice(&before);
                crate::tools::gradient_fill(layer, w, h, start, (x, y), self.gradient_kind, ca, cb, mask.as_deref());
                self.mark_full_dirty();
            }
            _ => {}
        }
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
                let mut stroke = Stroke::new(&params, self.fg, params.opacity, (ctx.input(|i| i.time) * 1000.0) as u64 + 17, false);
                let (smin, amin) = self.stroke_pressure_minimums();
                stroke.set_pressure_response(smin, amin);
                stroke.set_sym_mode(self.sym_mode_brush());
                stroke.set_pressure(self.effective_pressure());
                if self.tool == Tool::Brush {
                    if let Some(st) = self.presets.get(self.brush_idx).and_then(|p| p.stamp.clone()) {
                        stroke.set_stamp(Some(st));
                    }
                }
                let a = self.doc.active;
                let w = self.doc.width;
                let h = self.doc.height;
                let mask_owned = self.selection.as_ref().map(|s| s.mask.clone());
                let ctxd = crate::brush::DabCtx { w, h, selection: mask_owned.as_deref(), symmetry: self.sym_mode != 0 };
                let x = x.clamp(0.0, w as f32 - 0.001);
                let y = y.clamp(0.0, h as f32 - 0.001);
                self.stroke_smooth = Some((x, y));
                self.stroke_stab = if stroke.params.stabilizer > 0.01 {
                    Some(crate::gesture::Stabilizer::new(stroke.params.stabilizer))
                } else {
                    None
                };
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
                self.pick_color_at(ctx, x, y);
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
                    self.toast(ctx, "没有可减选的选区 — 请先建立选区");
                } else {
                    self.selection = tools::combine_selection(self.selection.take(), new, op, w, h);
                    match (op, self.selection.is_some()) {
                        (SelectOp::Add, true) => self.toast(ctx, "已加入选区"),
                        (SelectOp::Subtract, true) => self.toast(ctx, "已从选区减去"),
                        (SelectOp::Subtract, false) => self.toast(ctx, "已取消选择"),
                        (_, true) => self.toast(ctx, "魔棒已建立选区 — 按 Ctrl+D 取消选择"),
                        (_, false) => self.toast(ctx, "没有匹配的区域"),
                    }
                }
                self.drag_tool = None;
            }
            Tool::Move => {
                self.drag_tool = Some(Tool::Move);
                self.drag_before = self.begin_layer_edit();
                self.move_sel_before = self.selection.clone();
                if self.drag_before.is_none() {
                    self.drag_tool = None;
                    self.move_sel_before = None;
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
        let press = self.effective_pressure();
        if self.stroke.is_some() {
            let w = self.doc.width;
            let h = self.doc.height;
            let mask_owned = self.selection.as_ref().map(|s| s.mask.clone());
            let ctxd = crate::brush::DabCtx { w, h, selection: mask_owned.as_deref(), symmetry: self.sym_mode != 0 };
            let a = self.stroke_layer;
            let layer = &mut self.doc.layers[a];
            if shift {
                // Straight line from the stroke origin: restore the layer and redraw the segment.
                if let Some(before) = &self.stroke_before {
                    layer.px.copy_from_slice(before);
                }
                if let Some(s) = &mut self.stroke {
                    s.bbox = None;
                    s.set_pressure(press);
                    s.begin(layer, &ctxd, self.stroke_origin.0, self.stroke_origin.1);
                    s.to(layer, &ctxd, x, y);
                    s.finish(layer, &ctxd);
                    if let Some(b) = s.bbox {
                        self.mark_dirty((b.0.saturating_sub(1), b.1.saturating_sub(1), b.2 + 1, b.3 + 1));
                    }
                }
            } else if let Some(s) = &mut self.stroke {
                s.set_pressure(press);
                // Weighted-window stabilizer (SAI2/CSP style): the pen follows a weighted average
                // of the last N raw samples; the tail is caught up smoothly at release.
                let (tx, ty) = match self.stroke_stab.as_mut() {
                    Some(stab) => {
                        let p = stab.push(x, y);
                        self.stroke_smooth = Some(p);
                        p
                    }
                    None => (x, y),
                };
                s.to(layer, &ctxd, tx, ty);
                if let Some(b) = s.bbox {
                    self.mark_dirty((b.0.saturating_sub(1), b.1.saturating_sub(1), b.2 + 1, b.3 + 1));
                }
            }
        }
        // Live preview while dragging with Move or Gradient (recomputed from the drag snapshot).
        if matches!(self.drag_tool, Some(Tool::Move) | Some(Tool::Gradient)) {
            self.preview_drag_tool(x, y, alt);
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
                    let ctxd = crate::brush::DabCtx { w, h, selection: mask_owned.as_deref(), symmetry: self.sym_mode != 0 };
                    let layer = &mut self.doc.layers[a];
                    if let Some(mut stab) = self.stroke_stab.take() {
                        // Slide the stabilizer window to the release point along the stored tail so
                        // the line ends in a smooth hook instead of a straight snap to the cursor.
                        let pts = stab.catch_up(x, y);
                        for (px, py) in pts {
                            stroke.to(layer, &ctxd, px, py);
                        }
                    }
                    stroke.finish(layer, &ctxd);
                    stroke.bbox
                };
                if let Some(b) = bbox {
                    self.mark_dirty((b.0.saturating_sub(1), b.1.saturating_sub(1), b.2 + 1, b.3 + 1));
                }
            }
            self.stroke_smooth = None;
        self.stroke_stab = None;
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
                // Gradient: foreground → background (hold Alt: foreground → transparent).
                let (ca, cb) = self.gradient_colors(alt);
                let mask_owned = self.selection.as_ref().map(|s| s.mask.clone());
                let bbox = {
                    let layer = &mut self.doc.layers[a];
                    layer.px.copy_from_slice(&before);
                    tools::gradient_fill(layer, w, h, start, (x, y), self.gradient_kind, ca, cb, mask_owned.as_deref())
                };
                self.history.record_layer_change(a, &before, &mut self.doc);
                self.push_history_color(self.fg);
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
                    self.toast(ctx, "没有可减选的选区 — 请先建立选区");
                } else {
                    self.selection = tools::combine_selection(self.selection.take(), new, op, w, h);
                    match (op, self.selection.is_some()) {
                        (SelectOp::Replace, false) => self.toast(ctx, "已取消选择"),
                        (SelectOp::Add, true) => self.toast(ctx, "已加入选区"),
                        (SelectOp::Subtract, true) => self.toast(ctx, "已从选区减去"),
                        (SelectOp::Subtract, false) => self.toast(ctx, "已取消选择"),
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
                    self.toast(ctx, "已设置裁剪区域 — 按 Enter 或点击“裁剪”按钮应用");
                }
            }
            Tool::Move => {
                if let Some(before) = self.drag_before.take() {
                    let dx = (x - start.0).round() as i32;
                    let dy = (y - start.1).round() as i32;
                    if dx != 0 || dy != 0 {
                        let mask = self.move_sel_before.as_ref().map(|s| s.mask.clone());
                        {
                            let layer = &mut self.doc.layers[a];
                            layer.px.copy_from_slice(&before);
                            tools::move_layer_masked(layer, w, h, dx, dy, mask.as_deref());
                        }
                        if let Some(mut sel) = self.move_sel_before.take() {
                            tools::shift_mask(&mut sel.mask, w, h, dx, dy);
                            sel.recompute_bounds(w, h);
                            self.selection = if sel.is_active() { Some(sel) } else { None };
                        }
                        self.history.record_layer_change(a, &before, &mut self.doc);
                        self.mark_full_dirty();
                    } else {
                        // net movement zero → layer is already restored by the live preview
                        self.move_sel_before = None;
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
            ("撤销", "↶"),
            ("重做", "↷"),
            ("画笔", "✎"),
            ("颜色", "◑"),
            ("图层", "▤"),
            ("适合窗口", "⇱"),
            ("保存 PNG", "⬇"),
            ("首选项", "⚙"),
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
            DialogKind::OpenBrushes => "brush.abr".to_string(),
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

    /// Reset every transient pointer / keyboard hold. Called when the window loses focus so a
    /// missed button-up or key-up can never leave the canvas ("stuck") unresponsive.
    fn reset_transient_input(&mut self, ctx: &egui::Context) {
        self.touch_state.clear_all();
        self.space_down = false;
        self.panning = false;
        self.nav_drag = None;
        if let Some(np) = self.nav_puck {
            if !np.persistent {
                self.nav_puck = None;
            }
        }
        self.layout_drag = None;
        self.lagoon_dragging = false;
        self.puck_drag = None;
        self.sv_drag = None;
        self.hue_drag = false;
        self.guide_drag = None;
        self.press_hold = None;
        self.marking = None;
        self.puck_ring = None;
        self.lagoon = None;
        self.flyout = None;
        self.tool_press = None;
        self.layer_click_suppress = false;
        self.drag_ui = None;
        // Finish any in-flight stroke / drag where it stands instead of leaving it dangling.
        if self.stroke.is_some() || self.drag_tool.is_some() {
            let (x, y) = self.drag_current.or(self.cursor_doc).unwrap_or((0.0, 0.0));
            let x = x.clamp(0.0, (self.doc.width as f32 - 0.001).max(0.0));
            let y = y.clamp(0.0, (self.doc.height as f32 - 0.001).max(0.0));
            self.on_pointer_up(ctx, x, y, false);
        }
        self.stroke_smooth = None;
        self.stroke_stab = None;
        self.pen_pressure = None;
    }

    fn handle_shortcuts(&mut self, ctx: &egui::Context) {
        // Window lost focus (Alt-Tab, system dialog, lock screen…): release every held state
        // once on the focus-loss edge (not every frame — some embedders/window managers never
        // report focus, and a per-frame reset would drop legitimate holds).
        let focused_now = ctx.input(|i| i.focused);
        if self.was_focused && !focused_now {
            self.reset_transient_input(ctx);
        }
        self.was_focused = focused_now;

        // Tab toggles the floating panels even when a menu button currently holds keyboard focus
        // (egui otherwise swallows the second Tab for focus traversal).
        if !self.shot_mode_keyboard_blocked() && ctx.input(|i| i.key_pressed(egui::Key::Tab)) {
            self.ui_hidden = !self.ui_hidden;
            self.flyout = None;
            let hidden = self.ui_hidden;
            self.toast(ctx, if hidden { "面板已隐藏 — 按 Tab 恢复" } else { "面板已恢复" });
            if let Some(id) = ctx.memory(|m| m.focused()) {
                ctx.memory_mut(|m| m.surrender_focus(id));
            }
            return;
        }
        // Space held shows the Zoom / Rotate / Move Canvas navigation puck. Keep the state
        // synchronised before the keyboard-focus early return, otherwise a space tap inside a
        // text field could leave `space_down` stuck on and turn every drag into a canvas pan.
        let space_now = !ctx.wants_keyboard_input() && ctx.input(|i| i.key_down(egui::Key::Space));
        if self.space_down != space_now {
            self.space_down = space_now;
            if space_now {
                if self.nav_puck.is_none() && !self.modal_open() && !self.show_prefs && !self.show_guide && !self.show_about && !self.show_stylus {
                    let c = self.last_canvas;
                    let p = self.cursor_screen.filter(|p| c.contains(*p)).unwrap_or_else(|| c.center());
                    self.nav_puck = Some(crate::app::NavPuck { pos: p, persistent: false });
                }
            } else if let Some(np) = self.nav_puck {
                if !np.persistent {
                    self.nav_puck = None;
                    self.nav_drag = None;
                }
            }
        }
        // Escape always closes the topmost transient panel / dialog, even while a text field
        // holds keyboard focus (egui may keep the focus after Ctrl+, or inside renaming).
        if ctx.input(|i| i.key_pressed(egui::Key::Escape)) {
            self.lagoon = None;
            self.puck_ring = None;
            self.marking = None;
            self.press_hold = None;
            self.nav_puck = self.nav_puck.filter(|n| n.persistent);
            self.nav_drag = None;
            self.guide_drag = None;
            self.crop_rect = None;
            self.text_draft = None;
            self.flyout = None;
            self.size_dialog = None;
            self.adjust_dialog = None;
            self.rename_dialog = None;
            self.dialog = None;
            self.show_prefs = false;
            self.show_guide = false;
            self.show_stylus = false;
            self.show_about = false;
            self.show_color_editor = false;
            self.show_brush_library = false;
            self.show_custom_colors = false;
            if let Some(id) = ctx.memory(|m| m.focused()) {
                ctx.memory_mut(|m| m.surrender_focus(id));
            }
            // Esc during an in-flight drag aborts it cleanly.
            if self.stroke.is_some() || self.drag_tool.is_some() {
                self.cancel_touch_stroke(ctx);
            }
        }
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
        if ctrl {
            let alt = ctx.input(|i| i.modifiers.alt);
            if alt && ctx.input(|i| i.key_pressed(egui::Key::Num0)) {
                self.actual_size();
            }
            if alt && ctx.input(|i| i.key_pressed(egui::Key::J)) {
                self.toggle_fullscreen(ctx);
            }
            if ctx.input(|i| i.key_pressed(egui::Key::Comma)) {
                self.show_prefs = true;
            }
            if shift && ctx.input(|i| i.key_pressed(egui::Key::C)) {
                self.copy_merged(ctx);
            }
            if ctx.input(|i| i.key_pressed(egui::Key::Num0)) {
                let r = self.last_canvas;
                self.fit_view(r);
            }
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
            // ---- original single-key shortcuts: guides, symmetry, rotate view, toggle UI ----
            if ctx.input(|i| i.key_pressed(egui::Key::R)) {
                self.toggle_ruler(ctx);
            }
            if ctx.input(|i| i.key_pressed(egui::Key::E)) {
                self.toggle_ellipse_guide(ctx);
            }
            if ctx.input(|i| i.key_pressed(egui::Key::X)) {
                self.toggle_sym(2);
                let on = self.sym_mode == 2;
                self.toast(ctx, if on { "X 对称已开启（上下镜像）" } else { "X 对称已关闭" });
            }
            if ctx.input(|i| i.key_pressed(egui::Key::Y)) {
                self.toggle_sym(1);
                let on = self.sym_mode == 1;
                self.toast(ctx, if on { "Y 对称已开启（左右镜像）" } else { "Y 对称已关闭" });
            }
            if ctx.input(|i| i.key_pressed(egui::Key::T)) {
                self.ui_hidden = !self.ui_hidden;
                self.flyout = None;
                let hidden = self.ui_hidden;
                self.toast(ctx, if hidden { "界面已隐藏 — 按 T 或 Tab 恢复" } else { "界面已恢复" });
            }
            if ctx.input(|i| i.key_pressed(egui::Key::Num9)) {
                self.rotate_view_left(ctx);
            }
            if ctx.input(|i| i.key_pressed(egui::Key::Num0)) {
                self.rotate_view_right(ctx);
            }
            if ctx.input(|i| i.key_pressed(egui::Key::F1)) {
                self.show_guide = true;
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
                            'E' => continue,
                            'S' => egui::Key::S,
                            'I' => egui::Key::I,
                            'F' => egui::Key::F,
                            'G' => egui::Key::G,
                            'L' => egui::Key::L,
                            'R' => continue,
                            'O' => egui::Key::O,
                            'M' => egui::Key::M,
                            'N' => egui::Key::N,
                            'Q' => egui::Key::Q,
                            'W' => egui::Key::W,
                            'V' => egui::Key::V,
                            'T' => continue,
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
        }
    }

    /// Tab panel toggling must not steal focus from open text entry (text tool, dialogs).
    fn shot_mode_keyboard_blocked(&self) -> bool {
        self.text_draft.is_some() || self.dialog.is_some() || self.rename_dialog.is_some()
    }

    /// Zoom actions from the toolbar magnifier flyout: 0 fit, 1 100%, 2 in, 3 out.
    pub fn apply_zoom_action(&mut self, action: u8) {
        match action {
            0 => {
                let r = self.last_canvas;
                self.fit_view(r);
            }
            1 => self.zoom = 1.0,
            2 => self.zoom = (self.zoom * 1.25).clamp(0.05, 32.0),
            _ => self.zoom = (self.zoom * 0.8).clamp(0.05, 32.0),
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
            self.toast(ctx, "没有选区");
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
        self.toast(ctx, "已选择整个画布");
    }

    pub fn invert_selection(&mut self, ctx: &egui::Context) {
        let w = self.doc.width;
        let h = self.doc.height;
        if self.selection.is_none() {
            self.selection = Some(tools::Selection::select_all(w, h));
            self.toast(ctx, "没有选区 — 已选择整个画布");
            return;
        }
        let active = if let Some(sel) = &mut self.selection {
            sel.invert(w, h);
            sel.is_active()
        } else {
            false
        };
        if active {
            self.toast(ctx, "选区已反选");
        } else {
            self.selection = None;
            self.toast(ctx, "已取消选择");
        }
    }

    /// Import a `.skbrushes` pack: every brush is appended to the library in the "导入" group.
    pub fn import_brushes_path(&mut self, ctx: &egui::Context, path: &std::path::Path) -> bool {
        match crate::brushimport::import_file(path) {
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
                self.toast(ctx, format!("已从 {fname} 导入 {added} 支画笔（其中 {stamped} 支带笔尖图案）"));
                added > 0
            }
            Err(e) => {
                self.toast(ctx, format!("画笔导入失败：{e}"));
                false
            }
        }
    }

    /// Open a file from the recent list (project, or image import for PNG/JPEG).
    pub fn open_recent_path(&mut self, ctx: &egui::Context, path: &std::path::Path) -> bool {
        if !path.exists() {
            self.recent_files = store::load_recent();
            self.toast(ctx, format!("文件已不存在：{}", path.display()));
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
                self.toast(ctx, format!("已导入 {}", path.display()));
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
                doc.name = "已恢复".to_string();
                self.doc = doc;
                self.history.clear();
                self.selection = None;
                self.crop_rect = None;
                self.stroke = None;
                self.resize_buffers();
                self.view_ready = false;
                self.recover_prompt = None;
                self.last_autosave = ctx.input(|i| i.time);
                self.toast(ctx, "已恢复未保存的作品 — 请将其保存为项目文件");
            }
            Err(e) => {
                self.recover_prompt = None;
                store::clear_autosave();
                self.toast(ctx, format!("无法恢复自动保存：{e}"));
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
                self.status = "已自动保存".to_string();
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
        self.toast(ctx, "文字已放置");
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

        // Canvas fills the rest of the window; every panel floats above it like the original.
        egui::CentralPanel::default()
            .frame(egui::Frame::NONE.fill(WORKSPACE_BG))
            .show(ctx, |ui| {
                self.ui_canvas(ui, ctx);
            });

        self.ui_windows(ctx);
        self.ui_overlays_foreground(ctx);
        self.ui_toolbar_floating(ctx);
        self.flush_settings(ctx);

        if self.force_repaint {
            self.force_repaint = false;
            ctx.request_repaint();
        }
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

/// Distance from point `p` to the screen-space segment `a`–`b`.
fn seg_point_dist(p: Pos2, a: Pos2, b: Pos2) -> f32 {
    let ab = b - a;
    let l2 = ab.length_sq();
    if l2 < 1e-4 {
        return p.distance(a);
    }
    let t = ((p - a).dot(ab) / l2).clamp(0.0, 1.0);
    p.distance(a + ab * t)
}

// keep unused imports referenced
#[allow(dead_code)]
fn _unused(_: Layer, _: BlendMode) {}
