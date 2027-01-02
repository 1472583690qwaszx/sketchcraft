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

/// Built-in gradient presets (multi-stop, like the colour bars offered by the original app).
/// Each entry is (name, stops as (position, [r, g, b, a])).
pub fn gradient_presets() -> Vec<(&'static str, Vec<crate::tools::GradientStop>)> {
    use crate::tools::GradientStop as S;
    vec![
        ("前景 → 背景", vec![]),
        ("前景 → 透明", vec![]),
        ("前景 → 白色", vec![S::new(1.0, [255, 255, 255, 255])]),
        ("前景 → 黑色", vec![S::new(1.0, [0, 0, 0, 255])]),
        (
            "青 → 洋红",
            vec![S::new(0.0, [0, 200, 200, 255]), S::new(1.0, [220, 40, 180, 255])],
        ),
        (
            "彩虹",
            vec![
                S::new(0.0, [255, 60, 60, 255]),
                S::new(0.25, [255, 200, 60, 255]),
                S::new(0.5, [80, 210, 90, 255]),
                S::new(0.75, [60, 160, 255, 255]),
                S::new(1.0, [170, 80, 230, 255]),
            ],
        ),
        (
            "日落",
            vec![
                S::new(0.0, [255, 170, 60, 255]),
                S::new(0.45, [240, 80, 90, 255]),
                S::new(1.0, [70, 30, 120, 255]),
            ],
        ),
        (
            "金属光泽",
            vec![
                S::new(0.0, [60, 60, 66, 255]),
                S::new(0.35, [220, 222, 230, 255]),
                S::new(0.55, [130, 132, 140, 255]),
                S::new(0.8, [245, 246, 250, 255]),
                S::new(1.0, [70, 70, 78, 255]),
            ],
        ),
    ]
}

/// Gradient stops for the named preset; `fg` / `bg` fill in the foreground/background entries.
pub fn preset_stops(name: &str, fg: [u8; 3], bg: [u8; 3]) -> Vec<crate::tools::GradientStop> {
    use crate::tools::GradientStop as S;
    let presets = gradient_presets();
    let entry = presets.iter().find(|(n, _)| *n == name);
    match entry {
        Some((n, st)) if st.is_empty() => match *n {
            "前景 → 透明" => vec![S::new(0.0, [fg[0], fg[1], fg[2], 255]), S::new(1.0, [fg[0], fg[1], fg[2], 0])],
            _ => vec![S::new(0.0, [fg[0], fg[1], fg[2], 255]), S::new(1.0, [bg[0], bg[1], bg[2], 255])],
        },
        Some((_, st)) => st.clone(),
        None => vec![S::new(0.0, [fg[0], fg[1], fg[2], 255]), S::new(1.0, [bg[0], bg[1], bg[2], 255])],
    }
}

/// Which gradient axis handle is being dragged.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum GradientHandle {
    AxisStart,
    AxisEnd,
    Stop(usize),
}

/// Live gradient session: the on-canvas axis + base snapshot so every edit re-applies cleanly.
#[derive(Clone, Debug)]
pub struct GradientSession {
    pub layer: usize,
    /// Layer pixels before the gradient was first applied (restored before each re-apply).
    pub base: Vec<u8>,
    /// Axis start / end in document coordinates (t = 0 at `start`, t = 1 at `end`).
    pub start: (f32, f32),
    pub end: (f32, f32),
    pub drag: Option<GradientHandle>,
    /// Axis before a "new axis" drag started (restored when the drag turns out to be a click).
    pub prev_axis: Option<((f32, f32), (f32, f32))>,
    /// Pending "add a colour stop on release" position along the axis.
    pub drag_add: Option<f32>,
    /// The current drag creates a brand-new axis.
    pub drag_new: bool,
    /// The dragged stop is far from the axis (will be deleted on release).
    pub drag_delete: bool,
    /// The pointer has moved since the press.
    pub drag_moved: bool,
    /// Whether the gradient is currently baked into the layer.
    pub applied: bool,
    /// Selected colour stop (index into `gradient_stops`).
    pub selected: Option<usize>,
}

/// The Move tool's transform box (Sketchbook-style: move / scale / rotate, apply or cancel).
#[derive(Clone, Debug)]
pub struct TransformState {
    pub layer: usize,
    /// Layer pixels before any transform (restored on cancel; base for every preview frame).
    pub before: Vec<u8>,
    /// Source pixels + optional selection mask captured when the box was created.
    pub src: Vec<u8>,
    pub src_mask: Option<Vec<u8>>,
    /// Source rectangle (x0, y0, x1, y1) in document space — the pixels being transformed.
    pub bounds: (f32, f32, f32, f32),
    pub src_cx: f32,
    pub src_cy: f32,
    pub tx: f32,
    pub ty: f32,
    pub sx: f32,
    pub sy: f32,
    pub angle: f32,
    /// Active drag: 0 none, 1 move, 2..=5 corners (TL, TR, BR, BL), 6..=9 edges (T, R, B, L), 10 rotate.
    pub drag: u8,
    pub drag_start: (f32, f32),
    pub base_tx: f32,
    pub base_ty: f32,
    pub base_sx: f32,
    pub base_sy: f32,
    pub base_angle: f32,
    pub dirty: bool,
    // ---- round-13: perspective / custom quad warp modes ----
    /// 0 = 自由变换 (move / scale / rotate / flip), 1 = 透视 (projective), 2 = 自定义变形 (4 corners).
    pub mode: u8,
    /// Destination corners (TL, TR, BR, BL) in document space used by modes 1 / 2.
    pub quad: [(f32, f32); 4],
    /// Quad when the current drag started.
    pub base_quad: [(f32, f32); 4],
    /// Region written by the previous preview frame (restored before the next one).
    pub last_bbox: Option<(usize, usize, usize, usize)>,
}

/// Long-press detection (press-and-hold 0.5 s acts as a right click when no pen button exists).
#[derive(Clone, Copy, Debug)]
pub enum LongPressKind {
    BrushPuck,
    ColorPuck,
    LayerRow(usize),
}

#[derive(Clone, Copy, Debug)]
pub struct LongPress {
    pub kind: LongPressKind,
    pub start: Pos2,
    pub t0: f64,
    pub fired: bool,
}

/// "New document" dialog state (custom width/height/unit/resolution/background).
#[derive(Clone, Debug)]
pub struct NewDocState {
    pub w: String,
    pub h: String,
    pub dpi: String,
    /// 0 = 像素, 1 = 厘米, 2 = 毫米, 3 = 英寸
    pub unit: u8,
    pub transparent: bool,
}

impl NewDocState {
    pub fn default_state() -> Self {
        Self { w: "1280".into(), h: "800".into(), dpi: "300".into(), unit: 0, transparent: false }
    }
    pub fn dpi_value(&self) -> f32 {
        self.dpi.trim().parse::<f32>().ok().filter(|d| *d >= 1.0 && *d <= 2400.0).unwrap_or(300.0)
    }
    /// Pixel size derived from the current fields, unit and DPI.
    pub fn pixel_size(&self) -> Option<(usize, usize)> {
        let dpi = self.dpi_value();
        let wv = self.w.trim().parse::<f32>().ok()?;
        let hv = self.h.trim().parse::<f32>().ok()?;
        let f = match self.unit {
            1 => dpi / 2.54,
            2 => dpi / 25.4,
            3 => dpi,
            _ => 1.0,
        };
        let pw = (wv * f).round().clamp(1.0, 8192.0) as usize;
        let ph = (hv * f).round().clamp(1.0, 8192.0) as usize;
        Some((pw, ph))
    }
    /// Convert the current width/height fields when the unit changes (keeps the physical size).
    pub fn switch_unit(&mut self, new_unit: u8) {
        if new_unit == self.unit {
            return;
        }
        let dpi = self.dpi_value();
        let from = match self.unit {
            1 => dpi / 2.54,
            2 => dpi / 25.4,
            3 => dpi,
            _ => 1.0,
        };
        let to = match new_unit {
            1 => dpi / 2.54,
            2 => dpi / 25.4,
            3 => dpi,
            _ => 1.0,
        };
        let conv = |t: &str| -> String {
            match (t.trim().parse::<f32>(), new_unit) {
                (Ok(v), 0) => format!("{}", (v * from / to).round().max(1.0) as i64),
                (Ok(v), _) => format!("{:.2}", v * from / to),
                _ => t.to_string(),
            }
        };
        self.w = conv(&self.w);
        self.h = conv(&self.h);
        self.unit = new_unit;
    }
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
/// Working state of the 控制源设置 dialog for one brush parameter.
#[derive(Clone)]
pub struct DynEdit {
    /// Index of the brush preset being edited.
    pub preset: usize,
    /// Channel index (see `crate::dynamics::CH_*`).
    pub chan: usize,
    /// Working copy of all channels; written back to the brush on 确定.
    pub all: crate::dynamics::BrushDynamics,
    /// Point being dragged: `(source, point index)`.
    pub drag: Option<(usize, usize)>,
    /// Dynamics before the dialog opened (restored on 取消 / 全部还原为初始值 help).
    pub orig: crate::dynamics::BrushDynamics,
}

pub struct SizeDialog {
    pub canvas: bool,
    pub w: String,
    pub h: String,
    /// Print resolution in DPI (editable in the canvas size dialog).
    pub dpi: String,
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
    // ---- round-12 ----
    /// Custom gradient stops (position + RGBA) used by the Gradient tool.
    pub gradient_stops: Vec<crate::tools::GradientStop>,
    /// Live on-canvas gradient axis / session (None = no axis yet).
    pub gradient: Option<GradientSession>,
    /// Gradient editor window visibility.
    pub show_gradient_editor: bool,
    pub gradient_editor_pos: Option<Pos2>,
    /// Low-res overlay preview texture for the gradient while dragging / editing.
    pub gradient_preview_tex: Option<egui::TextureHandle>,
    pub gradient_preview_sig: u64,
    /// Name of the last applied gradient preset (shown in the editor).
    pub gradient_preset: String,
    /// Active transform box for the Move tool.
    pub transform: Option<TransformState>,
    /// Pending operations for the transform box (set by UI buttons during the frame).
    pub transform_apply: bool,
    pub transform_cancel: bool,
    /// 简洁画笔选择窗（点 Brush Puck 打开；完整调制在下一级窗口）。
    pub show_brush_picker: bool,
    pub brush_picker_pos: Option<Pos2>,
    pub brush_picker_force_pos: bool,
    /// 点击画笔 Puck 时打开：0 = 简洁选择，1 = 完整调制（可在首选项设置）。
    pub brush_panel_mode: u8,
    /// 新建文档对话框（自定义尺寸 / 单位 / 分辨率）。
    pub new_doc: Option<NewDocState>,
    /// 笔侧键 1 / 2 功能：0 右键，1 橡皮擦，2 忽略。
    pub pen_side1: u8,
    pub pen_side2: u8,
    /// 笔尾 / 触控板橡皮擦自动切换橡皮擦工具。
    pub pen_eraser_auto: bool,
    /// 长按 0.5 秒作为右键（无笔侧键时打开 Puck 环 / 图层轮盘）。
    pub long_press_menu: bool,
    // ---- round-13: customisable ring menu + preferences tabs ----
    /// 8-slot binding of the expanded Puck ring (首选项 ▸ 环形菜单).
    pub ring_slots: Vec<crate::ring::RingSlot>,
    /// Snapshot taken when the 环形菜单 preference tab starts editing (for 取消).
    pub ring_edit: Option<Vec<crate::ring::RingSlot>>,
    /// Preferences tab: 0 = 常规, 1 = 环形菜单.
    pub prefs_tab: u8,
    /// Selected slot (0..8) in the 环形菜单 preference tab.
    pub prefs_ring_sel: usize,
    /// 本帧由触控笔侧键合成的右键按下。
    pub pen_right_latch: bool,
    /// 设备当前报告橡皮擦模式。
    pub pen_eraser_active: bool,
    /// 橡皮擦模式前使用的工具（离开橡皮擦模式后恢复）。
    pub eraser_restore_tool: Option<Tool>,
    /// 长按检测状态。
    pub long_press: Option<LongPress>,
    /// 触控笔速度（px/ms 归一化后的滑动平均）与上次移动采样。
    pub pointer_speed: f32,
    pub last_move_t: f64,
    pub last_move_x: f32,
    pub last_move_y: f32,
    /// 画笔窗口：0 = 画笔调制，1 = 画笔库；调制内 0 = 基本，1 = 高级。
    pub brush_tab: u8,
    pub brush_adv: bool,
    /// 渐变控件的延迟自动应用（拖动滑块/改色后 0.3 秒不变化才真正写入图层）。
    pub gradient_pending_apply: bool,
    pub gradient_pending_since: f64,
    /// Windows 笔 hook 是否已尝试安装。
    pub pen_hook_tried: bool,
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
    /// Simulated pen tilt for testing: 0 = off, else verticality 0..1 (1 = upright pen).
    pub sim_tilt: f32,
    /// Pressure captured from the last pen/touch event of this frame.
    pub pen_pressure: Option<f32>,
    /// Open 控制源设置 dialog (CSP 影响源): which brush / channel and the working copy.
    pub dyn_edit: Option<DynEdit>,

    pub settings_dirty: bool,
    pub last_settings_save: f64,
    /// Throttled auto-save of the brush library (`brushes.json`): last check time / last JSON.
    pub last_brush_check: f64,
    pub last_brush_json: String,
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
            gradient_stops: crate::app::preset_stops("前景 → 背景", [30, 30, 34], [255, 255, 255]),
            gradient: None,
            show_gradient_editor: false,
            gradient_editor_pos: None,
            gradient_preview_tex: None,
            gradient_preview_sig: 0,
            gradient_preset: "前景 → 背景".to_string(),
            transform: None,
            transform_apply: false,
            transform_cancel: false,
            show_brush_picker: false,
            brush_picker_pos: None,
            brush_picker_force_pos: true,
            brush_panel_mode: settings.brush_panel_mode,
            new_doc: None,
            pen_side1: settings.pen_side1,
            pen_side2: settings.pen_side2,
            pen_eraser_auto: settings.pen_eraser_auto,
            long_press_menu: settings.long_press_menu,
            ring_slots: crate::ring::normalize_ring_slots(settings.ring_slots.clone()),
            ring_edit: None,
            prefs_tab: 0,
            prefs_ring_sel: 0,
            pen_right_latch: false,
            pen_eraser_active: false,
            eraser_restore_tool: None,
            long_press: None,
            pointer_speed: 0.0,
            last_move_t: 0.0,
            last_move_x: 0.0,
            last_move_y: 0.0,
            brush_tab: 0,
            brush_adv: false,
            gradient_pending_apply: false,
            gradient_pending_since: 0.0,
            pen_hook_tried: false,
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
            sim_tilt: 0.0,
            pen_pressure: None,
            dyn_edit: None,
            settings_dirty: false,
            last_settings_save: 0.0,
            last_brush_check: 0.0,
            last_brush_json: String::new(),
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
        // Restore the user's saved brush library (imported / created presets, built-in tweaks,
        // deleted built-ins) before previews and the default selection are computed.
        let restored = crate::brushstore::apply(&crate::brushstore::load(), &mut app.presets);
        app.last_brush_json = crate::brushstore::snapshot_json(&app.presets);
        if restored > 0 && !headless {
            app.toast(&cc.egui_ctx, format!("已恢复 {} 支自定义 / 导入画笔", restored));
        }
        // Default brush: Soft Round (index 15)
        app.brush_idx = app.presets.iter().position(|p| p.name == "柔边圆").unwrap_or(15);
        app.set_fg(app.fg);
        app.resize_buffers();
        app.configure_style(&cc.egui_ctx);
        app.recent_files = store::load_recent();
        // Headless screenshot runs must stay deterministic: never offer recovery there.
        crate::tablet::configure(app.pen_side1, app.pen_side2, app.pen_eraser_auto);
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
            brush_panel_mode: self.brush_panel_mode,
            pen_side1: self.pen_side1,
            pen_side2: self.pen_side2,
            pen_eraser_auto: self.pen_eraser_auto,
            long_press_menu: self.long_press_menu,
            ring_slots: self.ring_slots.clone(),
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

    /// Persist the brush library (`brushes.json`) whenever its snapshot changes, at most once
    /// every 0.8 s. Covers imported / new presets, renamed or deleted ones and tweaked built-in
    /// parameters (stored as overrides), so nothing is lost when the app is closed.
    pub fn autosave_brushes(&mut self, ctx: &egui::Context) {
        if self.screenshot_path.is_some() {
            return;
        }
        let now = ctx.input(|i| i.time);
        if now - self.last_brush_check < 0.8 && self.last_brush_check != 0.0 {
            ctx.request_repaint_after(std::time::Duration::from_millis(500));
            return;
        }
        self.last_brush_check = now;
        let json = crate::brushstore::snapshot_json(&self.presets);
        if json != self.last_brush_json && crate::brushstore::save_json(&json) {
            self.last_brush_json = json;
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

    /// Effective pen tilt for the current stroke: `(verticality, azimuth)`, where verticality is
    /// CSP's 倾斜 axis (0 = 水平 .. 1 = 垂直) and azimuth is the tilt direction in radians.
    pub fn effective_tilt(&self) -> (f32, f32) {
        if self.sim_tilt > 0.001 {
            return (self.sim_tilt.clamp(0.0, 1.0), 0.0);
        }
        if !self.pressure_enabled {
            return (1.0, 0.0);
        }
        // Linux evdev ABS_TILT_X/Y + Windows WM_POINTER pen tilt (degrees, -90..90).
        if let Some((tx, ty)) = crate::tablet::device_tilt() {
            let ang = (tx * tx + ty * ty).sqrt().min(89.0) / 90.0;
            return (1.0 - ang, ty.atan2(tx));
        }
        (1.0, 0.0)
    }

    /// Open the 控制源设置 dialog for channel `ch` of the current brush. The dialog starts from
    /// the brush's stored dynamics, or — when none were set yet — from the equivalent of the
    /// legacy 笔压 / 速度 fields so the current behaviour is what the user sees and edits.
    pub fn open_dyn_editor(&mut self, ch: usize) {
        if self.presets.is_empty() {
            return;
        }
        let idx = self.brush_idx.min(self.presets.len() - 1);
        let p = &self.presets[idx].params;
        let mut all = if p.dyns.any_active() {
            p.dyns
        } else {
            crate::dynamics::BrushDynamics::from_legacy(
                p.effective_pressure_size_min(self.pressure_min_size),
                p.effective_pressure_alpha_min(self.pressure_min_opacity),
                p.pressure_curve,
                p.speed_size,
                p.speed_opacity,
            )
        };
        all.normalize();
        self.dyn_edit = Some(DynEdit { preset: idx, chan: ch.min(crate::dynamics::CH_COUNT - 1), all, drag: None, orig: self.presets[idx].params.dyns });
    }

    /// Write the 控制源设置 dialog's working copy back to its brush (确定).
    pub fn apply_dyn_editor(&mut self, ctx: &egui::Context) {
        let Some(ed) = self.dyn_edit.take() else { return };
        if ed.preset >= self.presets.len() {
            return;
        }
        let mut all = ed.all;
        all.normalize();
        self.presets[ed.preset].params.dyns = all;
        self.presets[ed.preset].params = self.presets[ed.preset].params.clamped();
        self.refresh_preview(ctx, ed.preset);
        self.toast(ctx, "已应用控制源设置");
    }

    /// CSP 连续喷绘: while the pointer rests on the canvas during a stroke of a brush with
    /// `continuous` on, keep depositing dabs at the current position.
    fn tick_continuous_stroke(&mut self, ctx: &egui::Context) {
        let Some(s) = &self.stroke else { return };
        if !s.params.continuous || s.blend == DabBlend::Smudge {
            return;
        }
        let (down, now) = ctx.input(|i| (i.pointer.primary_down(), i.time));
        if !down {
            return;
        }
        if now - self.last_move_t < 0.05 {
            // still moving: the normal move handler emits dabs; check again shortly.
            ctx.request_repaint_after(std::time::Duration::from_millis(16));
            return;
        }
        let a = self.stroke_layer;
        let w = self.doc.width;
        let h = self.doc.height;
        let mask_owned = self.selection.as_ref().map(|s| s.mask.clone());
        let ctxd = crate::brush::DabCtx { w, h, selection: mask_owned.as_deref(), symmetry: self.sym_mode != 0 };
        let bbox = {
            let Some(s) = self.stroke.as_mut() else { return };
            let layer = &mut self.doc.layers[a];
            s.tick(layer, &ctxd)
        };
        if let Some(b) = bbox {
            self.mark_dirty((b.0.saturating_sub(1), b.1.saturating_sub(1), b.2 + 1, b.3 + 1));
        }
        ctx.request_repaint_after(std::time::Duration::from_millis(16));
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


    /// Open the brush panel chosen in preferences: 0 = compact picker, 1 = full 画笔调制 / 画笔库.
    pub fn open_brush_panel(&mut self) {
        if self.brush_panel_mode == 0 {
            self.show_brush_picker = true;
        } else {
            self.brush_tab = 0;
            self.show_brush_library = true;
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
        // An open transform box / gradient axis belongs to the current layer state; drop them
        // before the document history rewinds underneath.
        if self.transform.is_some() {
            self.transform = None;
            self.mark_full_dirty();
            return;
        }
        self.end_gradient_session();
        if self.history.undo(&mut self.doc) {
            self.selection = self.selection.take().filter(|s| s.mask.len() == self.doc.width * self.doc.height);
            self.mark_full_dirty();
        }
    }

    pub fn redo(&mut self) {
        self.end_gradient_session();
        if self.history.redo(&mut self.doc) {
            self.selection = self.selection.take().filter(|s| s.mask.len() == self.doc.width * self.doc.height);
            self.mark_full_dirty();
        }
    }

    pub fn new_document(&mut self, w: usize, h: usize) {
        self.new_document_with(w, h, crate::doc::DEFAULT_DPI, false);
    }

    /// New document with explicit resolution and background (round-12 custom canvas dialog).
    pub fn new_document_with(&mut self, w: usize, h: usize, dpi: u32, transparent: bool) {
        self.doc = Document::new_with("未命名", w.clamp(1, 8192), h.clamp(1, 8192), dpi, transparent);
        self.history.clear();
        self.selection = None;
        self.crop_rect = None;
        self.stroke = None;
        self.stroke_smooth = None;
        self.stroke_stab = None;
        self.transform = None;
        self.end_gradient_session();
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
        let mut full = false;
        let mut rect: Option<(usize, usize, usize, usize)> = None;
        if self.full_dirty {
            self.doc.composite_rect(0, 0, w, h, &mut self.cache);
            self.full_dirty = false;
            self.dirty = None;
            full = true;
            rect = Some((0, 0, w, h));
        } else if let Some((x0, y0, x1, y1)) = self.dirty.take() {
            let x1 = x1.min(w);
            let y1 = y1.min(h);
            let x0 = x0.min(w);
            let y0 = y0.min(h);
            if x1 > x0 && y1 > y0 {
                self.doc.composite_rect(x0, y0, x1, y1, &mut self.cache);
                rect = Some((x0, y0, x1, y1));
            }
        }
        let Some((x0, y0, x1, y1)) = rect else { return };
        // Matte straight RGBA over the checkerboard into `display` — only inside the dirty rect.
        let dw = 8usize;
        for y in y0..y1 {
            for x in x0..x1 {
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
        let have_same = matches!(&self.tex, Some(t) if t.size() == [w, h]);
        if have_same && !full {
            // Partial upload: only the changed rectangle is copied to the GPU texture. This keeps
            // strokes / transform-box drags smooth on large canvases (no full-frame re-upload).
            let rw = x1 - x0;
            let rh = y1 - y0;
            let mut buf = Vec::with_capacity(rw * rh * 4);
            for y in y0..y1 {
                let s = (y * w + x0) * 4;
                buf.extend_from_slice(&self.display[s..s + rw * 4]);
            }
            let img = egui::ColorImage::from_rgba_unmultiplied([rw, rh], &buf);
            if let Some(t) = self.tex.as_mut() {
                t.set_partial([x0, y0], img, egui::TextureOptions::LINEAR);
            }
        } else {
            let img = egui::ColorImage::from_rgba_unmultiplied([w, h], &self.display);
            match &mut self.tex {
                Some(t) if t.size() == [w, h] && full => {
                    t.set(img, egui::TextureOptions::LINEAR);
                }
                _ => {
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

    // ================= round-12: pen buttons / eraser / long press =================

    /// Consume platform pen events once per frame: synthetic right-clicks, eraser mode and the
    /// press-and-hold detector (a pen-less alternative to right-click on pucks / layer rows).
    pub fn begin_frame_tablet(&mut self, ctx: &egui::Context) {
        if crate::tablet::take_pen_right_press() {
            self.pen_right_latch = true;
        }
        let eraser = crate::tablet::pen_eraser_active();
        if eraser != self.pen_eraser_active {
            self.pen_eraser_active = eraser;
            if eraser {
                if self.tool != Tool::Eraser {
                    self.eraser_restore_tool = Some(self.tool);
                    self.set_tool(Tool::Eraser);
                }
                self.pen_pressure = None;
                self.toast_ctx("橡皮擦模式 — 笔尾 / 橡皮擦按键已触发（离开后恢复原工具）");
            } else if let Some(t) = self.eraser_restore_tool.take() {
                if self.tool == Tool::Eraser {
                    self.set_tool(t);
                }
                self.toast_ctx("已退出橡皮擦模式");
            }
        }
        if let Some(lp) = self.long_press {
            let (down, pos, now) = ctx.input(|i| (i.pointer.primary_down(), i.pointer.interact_pos(), i.time));
            if !down {
                self.long_press = None;
            } else if let Some(p) = pos {
                if p.distance(lp.start) > 8.0 {
                    self.long_press = None;
                } else if !lp.fired {
                    if self.long_press_menu && now - lp.t0 >= 0.5 {
                        self.fire_long_press(ctx, lp);
                    } else {
                        ctx.request_repaint_after(std::time::Duration::from_millis(50));
                    }
                }
            }
        }
    }

    /// Long press fired on a Puck / layer row: open the same wheel as a right-click.
    fn fire_long_press(&mut self, ctx: &egui::Context, lp: LongPress) {
        let now = ctx.input(|i| i.time);
        let canvas = self.last_canvas;
        match lp.kind {
            LongPressKind::BrushPuck | LongPressKind::ColorPuck => {
                // Only when the press is still a "puck press" (not already dragging size/opacity).
                if self.puck_drag.as_ref().map_or(true, |d| d.moved) {
                    self.long_press = None;
                    return;
                }
                let is_brush = matches!(lp.kind, LongPressKind::BrushPuck);
                let c = if is_brush {
                    crate::canvas_ui::brush_puck_pos(canvas, self.brush_puck_offset())
                } else {
                    crate::canvas_ui::color_puck_pos(canvas, self.color_puck_offset())
                };
                let c = Self::clamp_ring_center(canvas, c);
                self.puck_drag = None;
                self.puck_ring = Some(PuckRing {
                    center: c,
                    hover: None,
                    sticky: true,
                    via_primary: false,
                    opened: now,
                    anchor: lp.start,
                    sec_armed: true,
                });
                self.long_press = Some(LongPress { fired: true, ..lp });
                self.layer_click_suppress = true;
                self.status = "长按已打开展开环 — 拖到槽位松开或点击槽位执行".to_string();
                self.status_time = now + 1.2;
                ctx.request_repaint();
            }
            LongPressKind::LayerRow(idx) => {
                self.long_press = Some(LongPress { fired: true, ..lp });
                let p = ctx.input(|i| i.pointer.interact_pos()).unwrap_or(lp.start);
                self.open_marking_secondary(crate::app::MarkingKind::LayerRow(idx), p, now, idx);
                self.layer_click_suppress = true;
                self.force_repaint = true;
            }
        }
    }

    /// Smoothed pointer speed (0 slow .. 1 fast) used by the speed → size brush modulation.
    fn sample_pointer_speed(&mut self, ctx: &egui::Context, x: f32, y: f32) -> f32 {
        let now = ctx.input(|i| i.time);
        let dt = (now - self.last_move_t).clamp(0.004, 0.2);
        let dist = ((x - self.last_move_x) as f64).hypot((y - self.last_move_y) as f64) * self.zoom.max(0.05) as f64;
        let v = (dist / (dt * 1000.0)) as f32; // screen px per ms
        self.last_move_t = now;
        self.last_move_x = x;
        self.last_move_y = y;
        self.pointer_speed = (self.pointer_speed * 0.6 + v.min(8.0) * 0.4).clamp(0.0, 8.0);
        (self.pointer_speed / 2.6).clamp(0.0, 1.0)
    }

    // ================= round-12: multi-colour gradient =================

    /// Apply the current gradient session (restoring the pre-gradient snapshot first) to its
    /// layer. With `record`, one undo step is added (before = pre-gradient pixels).
    pub fn apply_gradient_session(&mut self, ctx: &egui::Context, record: bool) {
        let Some(g) = self.gradient.clone() else { return };
        let a = g.layer;
        let w = self.doc.width;
        let h = self.doc.height;
        if a >= self.doc.layers.len() || self.doc.layers[a].px.len() != g.base.len() {
            self.gradient = None;
            return;
        }
        let mask = self.selection.as_ref().map(|s| s.mask.clone());
        let stops = crate::tools::normalize_stops(&self.gradient_stops);
        let kind = self.gradient_kind;
        let bbox = {
            let layer = &mut self.doc.layers[a];
            layer.px.copy_from_slice(&g.base);
            crate::tools::gradient_fill_stops(layer, w, h, g.start, g.end, kind, &stops, mask.as_deref())
        };
        if record {
            self.history.record_layer_change(a, &g.base, &mut self.doc);
        }
        if let Some(gm) = self.gradient.as_mut() {
            gm.applied = true;
        }
        if let Some(b) = bbox {
            self.mark_dirty((b.0.saturating_sub(1), b.1.saturating_sub(1), b.2 + 1, b.3 + 1));
        } else {
            self.mark_full_dirty();
        }
        self.push_history_color(self.fg);
        let _ = ctx;
    }

    /// End the gradient axis/session (the applied pixels stay on the layer).
    pub fn end_gradient_session(&mut self) {
        self.gradient = None;
        self.gradient_preview_tex = None;
        self.gradient_preview_sig = 0;
        self.gradient_pending_apply = false;
    }

    /// Rebuild the low-res overlay preview texture from the current axis + stops.
    pub fn refresh_gradient_preview(&mut self, ctx: &egui::Context) {
        let Some(g) = self.gradient.as_ref() else {
            self.gradient_preview_tex = None;
            return;
        };
        let stops = crate::tools::normalize_stops(&self.gradient_stops);
        let w = self.doc.width.max(1);
        let h = self.doc.height.max(1);
        let pw = 192usize;
        let ph = ((h as f32 / w as f32) * pw as f32).clamp(12.0, 192.0) as usize;
        let mix = |sig: u64, v: f32| -> u64 { sig.rotate_left(9) ^ (v.to_bits() as u64) };
        let mut sig = 0xcbf29ce484222325u64;
        sig = mix(mix(mix(mix(sig, g.start.0), g.start.1), g.end.0), g.end.1);
        sig = mix(sig, match self.gradient_kind {
            GradientKind::Linear => 0.0,
            GradientKind::Radial => 1.0,
        });
        for st in &stops {
            sig = mix(sig, st.pos);
            for c in st.color {
                sig = (sig ^ c as u64).wrapping_mul(1099511628211);
            }
        }
        if sig == self.gradient_preview_sig && self.gradient_preview_tex.is_some() {
            return;
        }
        self.gradient_preview_sig = sig;
        let dx = g.end.0 - g.start.0;
        let dy = g.end.1 - g.start.1;
        let len2 = (dx * dx + dy * dy).max(1e-4);
        let radius = len2.sqrt();
        let radial = matches!(self.gradient_kind, GradientKind::Radial);
        let mut buf = vec![0u8; pw * ph * 4];
        for y in 0..ph {
            let py = (y as f32 + 0.5) / ph as f32 * h as f32;
            for x in 0..pw {
                let px = (x as f32 + 0.5) / pw as f32 * w as f32;
                let t = if radial {
                    ((px - g.start.0).hypot(py - g.start.1) / radius).clamp(0.0, 1.0)
                } else {
                    (((px - g.start.0) * dx + (py - g.start.1) * dy) / len2).clamp(0.0, 1.0)
                };
                let c = crate::tools::sample_stops(&stops, t);
                let i = (y * pw + x) * 4;
                buf[i..i + 4].copy_from_slice(&c);
            }
        }
        let img = egui::ColorImage::from_rgba_unmultiplied([pw, ph], &buf);
        self.gradient_preview_tex = Some(ctx.load_texture("gradient_preview", img, egui::TextureOptions::LINEAR));
    }

    /// Mark the gradient as edited from the editor window: preview updates instantly, the layer
    /// write is debounced (0.3 s after the last change) so dragging a slider never blocks the UI.
    pub fn gradient_marked_dirty(&mut self, ctx: &egui::Context) {
        self.refresh_gradient_preview(ctx);
        self.gradient_pending_apply = true;
        self.gradient_pending_since = ctx.input(|i| i.time);
        ctx.request_repaint_after(std::time::Duration::from_millis(320));
    }

    /// Called every frame: flush a pending debounced gradient application (or the pending
    /// transform commit/cancel requested by the toolbar buttons / shortcuts).
    pub fn flush_gradient_pending(&mut self, ctx: &egui::Context) {
        let now = ctx.input(|i| i.time);
        if self.gradient_pending_apply && now - self.gradient_pending_since >= 0.3 {
            self.gradient_pending_apply = false;
            if self.gradient.is_some() {
                self.apply_gradient_session(ctx, true);
            }
        }
    }

    /// Replace the stops by a named preset (keeps the current axis).
    pub fn set_gradient_preset(&mut self, ctx: &egui::Context, name: &str) {
        self.gradient_preset = name.to_string();
        self.gradient_stops = crate::app::preset_stops(name, self.fg, self.bg);
        self.gradient_marked_dirty(ctx);
    }

    /// Insert a stop at `pos` with the interpolated colour; returns its index.
    pub fn add_gradient_stop(&mut self, pos: f32) -> usize {
        let stops = crate::tools::normalize_stops(&self.gradient_stops);
        let c = crate::tools::sample_stops(&stops, pos);
        self.gradient_stops.push(crate::tools::GradientStop::new(pos.clamp(0.001, 0.999), c));
        self.gradient_stops.len() - 1
    }

    /// Remove stop `i` (never drops below two stops).
    pub fn remove_gradient_stop(&mut self, i: usize) -> bool {
        if self.gradient_stops.len() <= 2 || i >= self.gradient_stops.len() {
            return false;
        }
        self.gradient_stops.remove(i);
        true
    }

    /// Document-space positions of the current axis handles (start, end, stops) for hit tests.
    fn gradient_hit_doc(&self, x: f32, y: f32) -> Option<GradientHandle> {
        let g = self.gradient.as_ref()?;
        let zoom = self.zoom.max(0.05);
        let rad = 12.0 / zoom;
        let dx = g.end.0 - g.start.0;
        let dy = g.end.1 - g.start.1;
        // Selected stop's delete button (top-right of its handle) — hit it first.
        if let Some(i) = self.gradient_selected() {
            if let Some(st) = self.gradient_stops.get(i) {
                let hx = g.start.0 + dx * st.pos;
                let hy = g.start.1 + dy * st.pos;
                let bx = hx + 13.0 / zoom;
                let by = hy - 13.0 / zoom;
                if (x - bx).hypot(y - by) <= 8.0 / zoom && st.pos > 0.002 && st.pos < 0.998 {
                    return Some(GradientHandle::Stop(usize::MAX - i)); // delete sentinel
                }
            }
        }
        for (i, st) in self.gradient_stops.iter().enumerate() {
            let hx = g.start.0 + dx * st.pos;
            let hy = g.start.1 + dy * st.pos;
            if (x - hx).hypot(y - hy) <= rad {
                if st.pos <= 0.002 {
                    return Some(GradientHandle::AxisStart);
                } else if st.pos >= 0.998 {
                    return Some(GradientHandle::AxisEnd);
                }
                return Some(GradientHandle::Stop(i));
            }
        }
        if (x - g.start.0).hypot(y - g.start.1) <= rad {
            return Some(GradientHandle::AxisStart);
        }
        if (x - g.end.0).hypot(y - g.end.1) <= rad {
            return Some(GradientHandle::AxisEnd);
        }
        None
    }

    /// The currently selected gradient stop index if it is an interior stop.
    pub fn gradient_selected(&self) -> Option<usize> {
        let g = self.gradient.as_ref()?;
        let i = g.selected?;
        let st = self.gradient_stops.get(i)?;
        if st.pos > 0.002 && st.pos < 0.998 {
            Some(i)
        } else {
            None
        }
    }

    pub fn gradient_dragging(&self) -> bool {
        self.gradient
            .as_ref()
            .map_or(false, |g| g.drag.is_some() || g.drag_add.is_some())
    }

    fn gradient_pointer_down(&mut self, ctx: &egui::Context, x: f32, y: f32) {
        if self.gradient.is_none() {
            let a = self.doc.active;
            let Some(base) = self.begin_layer_edit() else { return };
            let w = self.doc.width as f32;
            let h = self.doc.height as f32;
            let cx = w * 0.5;
            let cy = h * 0.5;
            let len = (w.min(h) * 0.35).max(20.0);
            self.gradient = Some(GradientSession {
                layer: a,
                base,
                start: (cx - len, cy),
                end: (cx + len, cy),
                drag: None,
                prev_axis: None,
                drag_add: None,
                drag_new: false,
                drag_delete: false,
                drag_moved: false,
                applied: false,
                selected: None,
            });
            self.gradient_preview_sig = 0;
            self.show_gradient_editor = true;
        }
        let zoom = self.zoom.max(0.05);
        let hit = self.gradient_hit_doc(x, y);
        if let Some(GradientHandle::Stop(k)) = hit {
            if k >= usize::MAX / 2 {
                // delete button next to the selected stop
                let i = usize::MAX - k;
                let stops = self.gradient_stops.len();
                if stops > 2 && i < stops {
                    self.gradient_stops.remove(i);
                    if let Some(g) = self.gradient.as_mut() {
                        g.selected = None;
                    }
                    self.gradient_marked_dirty(ctx);
                } else {
                    self.toast(ctx, "渐变至少需要两个色标");
                }
                return;
            }
        }
        let (start, end) = {
            let g = self.gradient.as_ref().unwrap();
            (g.start, g.end)
        };
        let dx = end.0 - start.0;
        let dy = end.1 - start.1;
        let len2 = (dx * dx + dy * dy).max(1e-4);
        let t_axis = (((x - start.0) * dx + (y - start.1) * dy) / len2).clamp(0.0, 1.0);
        let px = start.0 + dx * t_axis;
        let py = start.1 + dy * t_axis;
        let perp = (x - px).hypot(y - py);
        let g = self.gradient.as_mut().unwrap();
        g.drag_moved = false;
        g.drag_delete = false;
        g.drag_new = false;
        g.drag_add = None;
        match hit {
            Some(h) => {
                g.drag = Some(h);
                if let GradientHandle::Stop(i) = h {
                    g.selected = Some(i);
                }
            }
            None => {
                if perp <= 9.0 / zoom && t_axis > 0.004 && t_axis < 0.996 {
                    // on the axis: add a colour stop on release (unless dragged away)
                    g.drag_add = Some(t_axis);
                } else {
                    // start drawing a brand-new axis
                    g.prev_axis = Some(((start.0, start.1), (end.0, end.1)));
                    g.start = (x, y);
                    g.end = (x, y);
                    g.drag = Some(GradientHandle::AxisEnd);
                    g.drag_new = true;
                }
            }
        }
        self.refresh_gradient_preview(ctx);
    }

    fn update_gradient_drag(&mut self, ctx: &egui::Context, x: f32, y: f32) {
        let zoom = self.zoom.max(0.05);
        let Some((sx0, sy0)) = self.drag_start else { return };
        let Some(g) = self.gradient.as_mut() else { return };
        if (x - sx0).hypot(y - sy0) > 3.0 / zoom {
            g.drag_moved = true;
        }
        let Some(h) = g.drag else { return };
        let (start, end) = (g.start, g.end);
        let dx = end.0 - start.0;
        let dy = end.1 - start.1;
        let len2 = (dx * dx + dy * dy).max(1e-4);
        let mut changed = true;
        match h {
            GradientHandle::AxisStart => {
                g.start = (x, y);
            }
            GradientHandle::AxisEnd => {
                g.end = (x, y);
            }
            GradientHandle::Stop(i) => {
                let t = (((x - start.0) * dx + (y - start.1) * dy) / len2).clamp(0.001, 0.999);
                if let Some(st) = self.gradient_stops.get_mut(i) {
                    st.pos = t;
                }
                let hx = start.0 + dx * t;
                let hy = start.1 + dy * t;
                g.drag_delete = (x - hx).hypot(y - hy) > 36.0 / zoom;
                if !g.drag_moved {
                    changed = false;
                }
            }
        }
        if changed {
            self.refresh_gradient_preview(ctx);
        }
    }

    fn gradient_pointer_up(&mut self, ctx: &egui::Context, _x: f32, _y: f32) {
        let zoom = self.zoom.max(0.05);
        let Some(g) = self.gradient.clone() else { return };
        let mut session = g.clone();
        let mut apply = false;
        let mut refresh = false;
        if let Some(t) = g.drag_add {
            session.drag_add = None;
            session.drag = None;
            if !g.drag_moved {
                let stops = crate::tools::normalize_stops(&self.gradient_stops);
                let c = crate::tools::sample_stops(&stops, t);
                self.gradient_stops.push(crate::tools::GradientStop::new(t.clamp(0.001, 0.999), c));
                let ni = self.gradient_stops.len() - 1;
                session.selected = Some(ni);
                apply = true;
                refresh = true;
                self.toast(ctx, "已添加色标 — 在渐变面板里改颜色，或直接拖动色标调整过渡位置");
            }
        } else if let Some(h) = g.drag {
            match h {
                GradientHandle::AxisEnd if g.drag_new => {
                    let len = (g.end.0 - g.start.0).hypot(g.end.1 - g.start.1);
                    if g.drag_moved && len > 4.0 / zoom {
                        apply = true;
                        refresh = true;
                    } else if let Some((ps, pe)) = g.prev_axis {
                        // plain click on empty canvas: restore the previous axis
                        session.start = ps;
                        session.end = pe;
                        refresh = true;
                    }
                }
                GradientHandle::Stop(i) => {
                    if g.drag_delete && self.gradient_stops.len() > 2 {
                        self.gradient_stops.remove(i);
                        session.selected = None;
                        apply = true;
                        refresh = true;
                    } else if !g.drag_moved {
                        session.selected = Some(i);
                    } else if i < self.gradient_stops.len() {
                        apply = true;
                        refresh = true;
                    }
                }
                GradientHandle::AxisStart | GradientHandle::AxisEnd => {
                    if g.drag_moved {
                        apply = true;
                        refresh = true;
                    }
                }
            }
        }
        session.drag = None;
        session.drag_moved = false;
        session.drag_delete = false;
        session.drag_new = false;
        session.prev_axis = None;
        self.gradient = Some(session);
        if refresh {
            self.refresh_gradient_preview(ctx);
        }
        if apply {
            self.apply_gradient_session(ctx, true);
        }
    }

    /// Called when the Gradient tool is selected: create the default axis & open the editor if needed.
    pub fn ensure_gradient_session(&mut self, ctx: &egui::Context) {
        if self.gradient.is_some() {
            return;
        }
        let a = self.doc.active;
        let Some(base) = self.begin_layer_edit() else { return };
        let w = self.doc.width as f32;
        let h = self.doc.height as f32;
        let len = (w.min(h) * 0.35).max(20.0);
        self.gradient = Some(GradientSession {
            layer: a,
            base,
            start: (w * 0.5 - len, h * 0.5),
            end: (w * 0.5 + len, h * 0.5),
            drag: None,
            prev_axis: None,
            drag_add: None,
            drag_new: false,
            drag_delete: false,
            drag_moved: false,
            applied: false,
            selected: None,
        });
        self.gradient_preview_sig = 0;
        self.refresh_gradient_preview(ctx);
        // Paint the default axis straight away so the canvas shows a gradient as soon as the
        // Gradient tool is selected (one undo step; dragging/editing re-applies from the base).
        self.apply_gradient_session(ctx, true);
    }

    // ================= round-12: Move / Transform box =================

    pub fn transform_dragging(&self) -> bool {
        self.transform.as_ref().map_or(false, |t| t.drag != 0)
    }

    /// Destination corners (TL, TR, BR, BL) of the transform box for the current mode.
    /// Mode 0 derives them from the affine parameters; modes 1/2 use the stored quad.
    fn transform_corners(&self, t: &TransformState) -> [(f32, f32); 4] {
        if t.mode != 0 {
            return t.quad;
        }
        let (x0, y0, x1, y1) = t.bounds;
        let hw = (x1 - x0) * 0.5;
        let hh = (y1 - y0) * 0.5;
        let cx = (x0 + x1) * 0.5 + t.tx;
        let cy = (y0 + y1) * 0.5 + t.ty;
        let (sn, cs) = t.angle.sin_cos();
        let pt = |lx: f32, ly: f32| -> (f32, f32) {
            let ax = lx * t.sx;
            let ay = ly * t.sy;
            (cx + ax * cs - ay * sn, cy + ax * sn + ay * cs)
        };
        [pt(-hw, -hh), pt(hw, -hh), pt(hw, hh), pt(-hw, hh)]
    }

    /// Switch the transform box between 自由变换 (0), 透视 (1) and 自定义四角变形 (2).
    /// Switching keeps the current shape: the affine box seeds the quad, and going back to the
    /// affine mode derives translation / scale / rotation from the quad.
    pub fn set_transform_mode(&mut self, mode: u8) {
        let mode = mode.min(2);
        let Some(t) = self.transform.as_ref() else { return };
        if t.mode == mode {
            return;
        }
        let cur = self.transform_corners(t);
        let bounds = t.bounds;
        let Some(t) = self.transform.as_mut() else { return };
        if mode == 0 {
            let cxm = (cur[0].0 + cur[1].0 + cur[2].0 + cur[3].0) * 0.25;
            let cym = (cur[0].1 + cur[1].1 + cur[2].1 + cur[3].1) * 0.25;
            let txv = cur[1].0 - cur[0].0;
            let tyv = cur[1].1 - cur[0].1;
            let lx = cur[3].0 - cur[0].0;
            let ly = cur[3].1 - cur[0].1;
            let bw = ((bounds.2 - bounds.0) as f32).max(0.5);
            let bh = ((bounds.3 - bounds.1) as f32).max(0.5);
            let angle = tyv.atan2(txv);
            let sx = txv.hypot(tyv) / bw;
            let mut sy = lx.hypot(ly) / bh;
            if txv * ly - tyv * lx < 0.0 {
                sy = -sy;
            }
            t.angle = angle;
            t.sx = sx.max(0.02);
            t.sy = if sy.abs() < 0.02 { 0.02 } else { sy };
            t.tx = cxm - (bounds.0 + bounds.2) * 0.5;
            t.ty = cym - (bounds.1 + bounds.3) * 0.5;
            t.mode = 0;
        } else {
            t.quad = cur;
            t.mode = mode;
        }
        t.dirty = true;
        self.apply_transform_preview();
    }

    /// Screen-space handle positions of the transform box: ids 2..5 corners (TL, TR, BR, BL),
    /// 6..9 edges (T, R, B, L), 10 rotate. (id 1 = interior move, tested separately.)
    /// In 透视 / 自定义 modes only the 4 free corners, the rotate knob and the interior exist.
    pub fn transform_handle_points(&self, canvas: Rect) -> Vec<(u8, Pos2)> {
        let Some(t) = self.transform.as_ref() else { return Vec::new() };
        if t.mode != 0 {
            let q = t.quad;
            let mut v: Vec<(u8, Pos2)> = Vec::new();
            for i in 0..4 {
                v.push((2 + i as u8, self.doc_to_screen(canvas, q[i].0, q[i].1)));
            }
            // rotate knob above the middle of the top edge
            let mt = ((q[0].0 + q[1].0) * 0.5, (q[0].1 + q[1].1) * 0.5);
            let cx = (q[0].0 + q[1].0 + q[2].0 + q[3].0) * 0.25;
            let cy = (q[0].1 + q[1].1 + q[2].1 + q[3].1) * 0.25;
            let dx = mt.0 - cx;
            let dy = mt.1 - cy;
            let len = dx.hypot(dy).max(0.001);
            let rot_extra = 30.0 / self.zoom.max(0.05);
            v.push((10, self.doc_to_screen(canvas, mt.0 + dx / len * rot_extra, mt.1 + dy / len * rot_extra)));
            return v;
        }
        let c0x = (t.bounds.0 + t.bounds.2) * 0.5 + t.tx;
        let c0y = (t.bounds.1 + t.bounds.3) * 0.5 + t.ty;
        let hw = (t.bounds.2 - t.bounds.0) * 0.5 * t.sx.abs();
        let hh = (t.bounds.3 - t.bounds.1) * 0.5 * t.sy.abs();
        let (sn, cs) = t.angle.sin_cos();
        let pt = |lx: f32, ly: f32| -> Pos2 {
            let dx = lx * cs - ly * sn;
            let dy = lx * sn + ly * cs;
            self.doc_to_screen(canvas, c0x + dx, c0y + dy)
        };
        let rot_extra = 30.0 / self.zoom.max(0.05);
        vec![
            (2, pt(-hw, -hh)),
            (3, pt(hw, -hh)),
            (4, pt(hw, hh)),
            (5, pt(-hw, hh)),
            (6, pt(0.0, -hh)),
            (7, pt(hw, 0.0)),
            (8, pt(0.0, hh)),
            (9, pt(-hw, 0.0)),
            (10, pt(0.0, -hh - rot_extra)),
        ]
    }

    fn transform_hit(&self, x: f32, y: f32) -> Option<u8> {
        let t = self.transform.as_ref()?;
        let canvas = self.last_canvas;
        let p = self.doc_to_screen(canvas, x, y);
        for (id, hp) in self.transform_handle_points(canvas) {
            if p.distance(hp) <= 11.0 {
                return Some(id);
            }
        }
        if t.mode != 0 {
            // interior test: inside the quad (ray cast on the 4 edges)
            let q = t.quad;
            let mut inside = false;
            let mut j = 3usize;
            for i in 0..4 {
                let (xi, yi) = q[i];
                let (xj, yj) = q[j];
                if ((yi > y) != (yj > y)) && (x < (xj - xi) * (y - yi) / (yj - yi + 1e-9) + xi) {
                    inside = !inside;
                }
                j = i;
            }
            return if inside { Some(1) } else { None };
        }
        let c0x = (t.bounds.0 + t.bounds.2) * 0.5 + t.tx;
        let c0y = (t.bounds.1 + t.bounds.3) * 0.5 + t.ty;
        let hw = (t.bounds.2 - t.bounds.0) * 0.5 * t.sx.abs();
        let hh = (t.bounds.3 - t.bounds.1) * 0.5 * t.sy.abs();
        let (sn, cs) = t.angle.sin_cos();
        let dx = x - c0x;
        let dy = y - c0y;
        let lx = dx * cs + dy * sn;
        let ly = -dx * sn + dy * cs;
        if lx.abs() <= hw && ly.abs() <= hh {
            return Some(1);
        }
        None
    }

    fn begin_transform_box(&mut self, ctx: &egui::Context, x: f32, y: f32) {
        if self.transform.is_some() {
            return;
        }
        let a = self.doc.active;
        let Some(before) = self.begin_layer_edit() else { return };
        let w = self.doc.width;
        let h = self.doc.height;
        let mask = self.selection.as_ref().map(|s| s.mask.clone());
        let bounds = match &self.selection {
            Some(s) if s.is_active() && s.bounds.2 > s.bounds.0 && s.bounds.3 > s.bounds.1 => {
                (s.bounds.0 as f32, s.bounds.1 as f32, s.bounds.2 as f32, s.bounds.3 as f32)
            }
            _ => match crate::tools::content_bounds(&self.doc.layers[a].px, w, h, None) {
                Some(b) => b,
                None => {
                    self.toast(ctx, "当前图层是空的 — 请切换到有内容的图层，或先用选区圈定内容");
                    return;
                }
            },
        };
        let cx = (bounds.0 + bounds.2) * 0.5;
        let cy = (bounds.1 + bounds.3) * 0.5;
        self.transform = Some(TransformState {
            layer: a,
            before: before.clone(),
            src: before,
            src_mask: mask,
            bounds,
            src_cx: cx,
            src_cy: cy,
            tx: 0.0,
            ty: 0.0,
            sx: 1.0,
            sy: 1.0,
            angle: 0.0,
            drag: 1,
            drag_start: (x, y),
            base_tx: 0.0,
            base_ty: 0.0,
            base_sx: 1.0,
            base_sy: 1.0,
            base_angle: 0.0,
            dirty: false,
            mode: 0,
            quad: [
                (bounds.0, bounds.1),
                (bounds.2, bounds.1),
                (bounds.2, bounds.3),
                (bounds.0, bounds.3),
            ],
            base_quad: [
                (bounds.0, bounds.1),
                (bounds.2, bounds.1),
                (bounds.2, bounds.3),
                (bounds.0, bounds.3),
            ],
            last_bbox: None,
        });
        // Cut the moving pixels out of the base right away and paint the identity frame, so the
        // first preview frame only has to restore / repaint its own small AABB.
        if let Some(t) = self.transform.as_ref() {
            let layer = &mut self.doc.layers[t.layer];
            if t.src_mask.is_some() {
                crate::tools::restore_layer_rect(&mut layer.px, w, h, &t.before, t.src_mask.as_deref(), (0, 0, w, h));
            } else {
                layer.px.fill(0);
            }
        }
        self.apply_transform_preview();
        ctx.request_repaint();
    }

    /// Render the current transform box parameters onto the layer (from the untouched `before`
    /// pixels). Performance: only the destination AABB is recomputed, the previous preview frame
    /// is restored in place (no whole-layer copy) and only the union of both regions is marked
    /// dirty, so the texture upload per pointer move is tiny even on large documents.
    pub fn apply_transform_preview(&mut self) {
        let w = self.doc.width;
        let h = self.doc.height;
        let Some(mut t) = self.transform.take() else { return };
        if t.layer >= self.doc.layers.len() || t.before.len() != w * h * 4 || t.src.len() != w * h * 4 {
            self.transform = None;
            return;
        }
        let prev = t.last_bbox;
        let new_bbox = {
            let layer = &mut self.doc.layers[t.layer];
            // 1) restore the region painted by the previous frame to the untouched base
            if let Some(p) = prev {
                crate::tools::restore_layer_rect(&mut layer.px, w, h, &t.before, t.src_mask.as_deref(), p);
            }
            // 2) paint the new frame
            if t.mode == 0 {
                crate::tools::blit_affine(&mut layer.px, w, h, &t.src, t.src_mask.as_deref(), t.bounds, t.tx, t.ty, t.sx, t.sy, t.angle)
            } else {
                crate::tools::blit_quad(&mut layer.px, w, h, &t.src, t.src_mask.as_deref(), t.bounds, &t.quad, t.mode == 1)
            }
        };
        let nb = new_bbox.map(|b| {
            (
                b.0.saturating_sub(1).min(w),
                b.1.saturating_sub(1).min(h),
                (b.2 + 1).min(w),
                (b.3 + 1).min(h),
            )
        });
        let mut dirty: Option<(usize, usize, usize, usize)> = nb;
        if let Some(p) = prev {
            dirty = Some(match dirty {
                None => p,
                Some(d) => (d.0.min(p.0), d.1.min(p.1), d.2.max(p.2), d.3.max(p.3)),
            });
        }
        if let Some(d) = dirty {
            if d.2 > d.0 && d.3 > d.1 {
                self.mark_dirty(d);
            }
        }
        t.last_bbox = nb;
        self.transform = Some(t);
    }

    fn transform_pointer_down(&mut self, x: f32, y: f32) {
        let Some(hit) = self.transform_hit(x, y) else { return };
        if let Some(t) = self.transform.as_mut() {
            t.drag = hit;
            t.drag_start = (x, y);
            t.base_tx = t.tx;
            t.base_ty = t.ty;
            t.base_sx = t.sx;
            t.base_sy = t.sy;
            t.base_angle = t.angle;
            t.base_quad = t.quad;
        }
    }

    fn transform_pointer_move(&mut self, x: f32, y: f32) {
        let Some((h, mode)) = self.transform.as_ref().map(|t| (t.drag, t.mode)) else { return };
        if h == 0 {
            return;
        }
        if mode != 0 {
            // ---- 透视 / 自定义四角模式 ----
            let Some(t) = self.transform.as_mut() else { return };
            let dx = x - t.drag_start.0;
            let dy = y - t.drag_start.1;
            let base = t.base_quad;
            let cen = |q: &[(f32, f32); 4]| -> (f32, f32) {
                ((q[0].0 + q[1].0 + q[2].0 + q[3].0) * 0.25, (q[0].1 + q[1].1 + q[2].1 + q[3].1) * 0.25)
            };
            match h {
                2..=5 => {
                    let i = (h - 2) as usize;
                    t.quad = base;
                    t.quad[i] = (base[i].0 + dx, base[i].1 + dy);
                }
                1 => {
                    for i in 0..4 {
                        t.quad[i] = (base[i].0 + dx, base[i].1 + dy);
                    }
                }
                10 => {
                    let (cx, cy) = cen(&base);
                    let a0 = (t.drag_start.1 - cy).atan2(t.drag_start.0 - cx);
                    let a1 = (y - cy).atan2(x - cx);
                    let ang = a1 - a0;
                    let (sn, cs) = ang.sin_cos();
                    for i in 0..4 {
                        let vx = base[i].0 - cx;
                        let vy = base[i].1 - cy;
                        t.quad[i] = (cx + vx * cs - vy * sn, cy + vx * sn + vy * cs);
                    }
                }
                _ => {}
            }
            t.dirty = true;
            self.apply_transform_preview();
            return;
        }
        {
            let Some(t) = self.transform.as_mut() else { return };
            match h {
                1 => {
                    t.tx = t.base_tx + (x - t.drag_start.0);
                    t.ty = t.base_ty + (y - t.drag_start.1);
                }
                2..=9 => {
                    let c0x = (t.bounds.0 + t.bounds.2) * 0.5 + t.tx;
                    let c0y = (t.bounds.1 + t.bounds.3) * 0.5 + t.ty;
                    let hw = ((t.bounds.2 - t.bounds.0) * 0.5).max(1.0);
                    let hh = ((t.bounds.3 - t.bounds.1) * 0.5).max(1.0);
                    let (sn, cs) = t.angle.sin_cos();
                    let dx = x - c0x;
                    let dy = y - c0y;
                    let lx = dx * cs + dy * sn;
                    let ly = -dx * sn + dy * cs;
                    let sign_x = if t.sx < 0.0 { -1.0 } else { 1.0 };
                    let sign_y = if t.sy < 0.0 { -1.0 } else { 1.0 };
                    let nx = (lx.abs() / hw).max(0.04) * sign_x;
                    let ny = (ly.abs() / hh).max(0.04) * sign_y;
                    match h {
                        2 | 3 | 4 | 5 => {
                            t.sx = nx;
                            t.sy = ny;
                        }
                        6 | 8 => t.sy = ny,
                        7 | 9 => t.sx = nx,
                        _ => {}
                    }
                }
                10 => {
                    let c0x = (t.bounds.0 + t.bounds.2) * 0.5 + t.tx;
                    let c0y = (t.bounds.1 + t.bounds.3) * 0.5 + t.ty;
                    let a0 = (t.drag_start.1 - c0y).atan2(t.drag_start.0 - c0x);
                    let a1 = (y - c0y).atan2(x - c0x);
                    t.angle = t.base_angle + (a1 - a0);
                }
                _ => {}
            }
            t.dirty = true;
        }
        self.apply_transform_preview();
    }

    fn transform_pointer_up(&mut self) {
        if let Some(t) = self.transform.as_mut() {
            t.drag = 0;
        }
    }

    /// Commit the transform box (undo step). Called by ✓, Enter or switching tools.
    pub fn commit_transform(&mut self, ctx: &egui::Context) {
        let Some(t) = self.transform.take() else { return };
        if t.layer < self.doc.layers.len() && self.doc.layers[t.layer].px.len() == t.before.len() {
            let init = [(t.bounds.0, t.bounds.1), (t.bounds.2, t.bounds.1), (t.bounds.2, t.bounds.3), (t.bounds.0, t.bounds.3)];
            let quad_moved = t.mode != 0
                && (0..4).any(|i| {
                    (t.quad[i].0 - init[i].0).abs() > 0.01 || (t.quad[i].1 - init[i].1).abs() > 0.01
                });
            let moved = t.tx != 0.0 || t.ty != 0.0 || (t.sx - 1.0).abs() > 1e-4 || (t.sy - 1.0).abs() > 1e-4 || t.angle.abs() > 1e-4 || quad_moved;
            if moved {
                let before = t.before.clone();
                self.history.record_layer_change(t.layer, &before, &mut self.doc);
            }
        }
        if self.selection.is_some() {
            // the mask was transformed with its pixels; rebuilding it is out of scope — drop it
            self.selection = None;
        }
        self.mark_full_dirty();
        self.toast(ctx, "已应用变换");
    }

    /// Discard the transform box and restore the layer.
    pub fn cancel_transform(&mut self, ctx: &egui::Context) {
        let Some(t) = self.transform.take() else { return };
        if t.layer < self.doc.layers.len() && self.doc.layers[t.layer].px.len() == t.before.len() {
            self.doc.layers[t.layer].px.copy_from_slice(&t.before);
        }
        self.mark_full_dirty();
        self.toast(ctx, "已取消变换 — 图层恢复原样");
    }

    /// Flip the transform box horizontally / vertically (also works in 透视 / 自定义 modes).
    pub fn flip_transform(&mut self, horizontal: bool) {
        if let Some(t) = self.transform.as_mut() {
            if t.mode != 0 {
                let q = t.quad;
                let cx = (q[0].0 + q[1].0 + q[2].0 + q[3].0) * 0.25;
                let cy = (q[0].1 + q[1].1 + q[2].1 + q[3].1) * 0.25;
                if horizontal {
                    // mirror left-right and swap the corner order so TL stays TL
                    let m = |p: (f32, f32)| (2.0 * cx - p.0, p.1);
                    t.quad = [m(q[1]), m(q[0]), m(q[3]), m(q[2])];
                } else {
                    let m = |p: (f32, f32)| (p.0, 2.0 * cy - p.1);
                    t.quad = [m(q[3]), m(q[2]), m(q[1]), m(q[0])];
                }
            } else if horizontal {
                t.sx = -t.sx;
            } else {
                t.sy = -t.sy;
            }
            t.dirty = true;
        }
        self.apply_transform_preview();
    }

    /// Open the "new document" dialog prefilled from the current document.
    pub fn open_new_doc_dialog(&mut self) {
        let dpi = self.doc.dpi.max(1);
        self.new_doc = Some(NewDocState {
            w: self.doc.width.to_string(),
            h: self.doc.height.to_string(),
            dpi: dpi.to_string(),
            unit: 0,
            transparent: false,
        });
    }

    /// Create a document from the dialog fields (custom pixel size + resolution).
    pub fn create_document_from_dialog(&mut self, ctx: &egui::Context) {
        let Some(d) = self.new_doc.take() else { return };
        let Some((w, h)) = d.pixel_size() else {
            self.toast(ctx, "请输入有效的宽度和高度");
            return;
        };
        let dpi = d.dpi_value().round().clamp(1.0, 2400.0) as u32;
        self.new_document_with(w, h, dpi, d.transparent);
        self.toast(ctx, format!("已新建 {} × {}（{} DPI）", w, h, dpi));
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
                self.brush_tab = 1;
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

    /// Execute one of the 8 expanded Puck ring slots using the user's 环形菜单 bindings.
    pub fn run_ring_action(&mut self, ctx: &egui::Context, i: usize) {
        let slots = crate::ring::normalize_ring_slots(self.ring_slots.clone());
        let cmd = slots.get(i).map(|s| s.cmd.clone()).unwrap_or_else(|| "none".into());
        self.run_ring_cmd(ctx, &cmd);
    }

    /// Run a ring-menu command by id (also used by the preferences test button).
    pub fn run_ring_cmd(&mut self, ctx: &egui::Context, cmd: &str) {
        match cmd {
            "ruler" => self.toggle_ruler(ctx),
            "ellipse" => self.toggle_ellipse_guide(ctx),
            "layers" => {
                self.show_layers = !self.show_layers;
                let msg = if self.show_layers { "图层面板" } else { "图层面板已关闭" };
                self.toast(ctx, msg);
            }
            "sym_x" => {
                self.toggle_sym(2);
                let on = self.sym_mode == 2;
                self.toast(ctx, if on { "X 对称已开启（上下镜像）" } else { "对称已关闭" });
            }
            "sym_y" => {
                self.toggle_sym(1);
                let on = self.sym_mode == 1;
                self.toast(ctx, if on { "Y 对称已开启（左右镜像）" } else { "对称已关闭" });
            }
            "sym_off" => {
                if self.sym_mode != 0 {
                    let m = self.sym_mode;
                    self.toggle_sym(m);
                }
                self.toast(ctx, "对称已关闭");
            }
            "actual" => {
                self.actual_size();
                self.toast(ctx, "实际大小（100%）");
            }
            "nav_puck" => self.toggle_nav_puck(ctx),
            "fit" => {
                let c = self.last_canvas;
                self.fit_view(c);
                self.toast(ctx, "适合窗口");
            }
            "zoom_in" => {
                self.apply_zoom_action(2);
                self.toast(ctx, format!("放大 {:.0}%", self.zoom * 100.0));
            }
            "zoom_out" => {
                self.apply_zoom_action(3);
                self.toast(ctx, format!("缩小 {:.0}%", self.zoom * 100.0));
            }
            "rot_left" => {
                self.rotate_view_left(ctx);
                self.toast(ctx, format!("画布左旋 {:.0}°", self.view_rot.to_degrees()));
            }
            "rot_right" => {
                self.rotate_view_right(ctx);
                self.toast(ctx, format!("画布右旋 {:.0}°", self.view_rot.to_degrees()));
            }
            "hide_ui" => {
                self.ui_hidden = !self.ui_hidden;
                let msg = if self.ui_hidden { "面板已隐藏 — 按 T 恢复" } else { "面板已恢复" };
                self.toast(ctx, msg);
            }
            "fullscreen" => self.toggle_fullscreen(ctx),
            "undo" => self.undo(),
            "redo" => self.redo(),
            "save" => {
                if let Some(p) = self.doc.file.clone() {
                    self.save_project_path(ctx, &p);
                } else {
                    self.dialog = Some(self.make_dialog_now(DialogKind::SaveProject));
                }
            }
            "save_as" => self.dialog = Some(self.make_dialog_now(DialogKind::SaveProject)),
            "export_png" => self.dialog = Some(self.make_dialog_now(DialogKind::ExportPng)),
            "export_tiff" => self.dialog = Some(self.make_dialog_now(DialogKind::ExportTiff)),
            "open_image" => self.dialog = Some(self.make_dialog_now(DialogKind::OpenImage)),
            "open_project" => self.dialog = Some(self.make_dialog_now(DialogKind::OpenProject)),
            "new_doc" => self.open_new_doc_dialog(),
            "cut" => self.cut_selection(ctx),
            "copy" => self.copy_selection(ctx),
            "copy_merged" => self.copy_merged(ctx),
            "paste" => self.paste_clipboard(ctx),
            "clear" => self.delete_selection(ctx),
            "select_all" => self.select_all(ctx),
            "deselect" => self.clear_selection(),
            "invert_sel" => self.invert_selection(ctx),
            "flip_h" => self.transform_selection(ctx, TransformKind::FlipH),
            "flip_v" => self.transform_selection(ctx, TransformKind::FlipV),
            "rot_cw" => self.transform_selection(ctx, TransformKind::Rotate90Cw),
            "rot_ccw" => self.transform_selection(ctx, TransformKind::Rotate90Ccw),
            "tool_brush" => {
                if let Some(i) = self.presets.iter().position(|p| p.params.blend == crate::brush::DabBlend::Paint) {
                    self.pick_brush_preset(i);
                }
            }
            "tool_eraser" => {
                if let Some(i) = self.presets.iter().position(|p| p.params.blend == crate::brush::DabBlend::Erase) {
                    self.pick_brush_preset(i);
                } else {
                    self.set_tool(Tool::Eraser);
                }
            }
            "tool_lasso_fill" => self.set_tool(Tool::LassoFill),
            "tool_bucket" => self.set_tool(Tool::Bucket),
            "tool_transform" => self.set_tool(Tool::Move),
            "tool_gradient" => self.set_tool(Tool::Gradient),
            "tool_text" => self.set_tool(Tool::Text),
            "brush_picker" => {
                self.show_brush_library = false;
                self.show_brush_picker = true;
            }
            "brush_library" => {
                self.show_brush_picker = false;
                self.brush_tab = 0;
                self.show_brush_library = true;
            }
            "color_editor" => self.show_color_editor = true,
            "gradient_editor" => {
                self.set_tool(Tool::Gradient);
                self.ensure_gradient_session(ctx);
                self.show_gradient_editor = true;
            }
            "prefs" => self.show_prefs = true,
            _ => {
                self.toast(ctx, "该环形菜单槽位尚未绑定命令（可在 首选项 ▸ 环形菜单 中设置）");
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
                self.brush_tab = 0;
                self.open_brush_panel();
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
                self.brush_tab = 1;
                self.show_brush_library = true;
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
        // ---- round-12: pen side-button right click / eraser ----
        // A pen barrel button (Windows WM_POINTER / Linux evdev) synthesises a right-click; while
        // the eraser (pen tail / eraser button) is active right-clicks never open menus.
        let pen_right_held = crate::tablet::pen_right_held();
        // The pen's synthetic right-click press is a ONE-SHOT edge: consume the latch here.
        // (Leaving it set made `secondary_pressed` true on every following frame — the ring was
        // reopened and dismissed each frame, which flashed the whole canvas and froze the UI.)
        let pen_right_pressed = std::mem::take(&mut self.pen_right_latch);
        let secondary_pressed = (secondary_pressed || pen_right_pressed) && !self.pen_eraser_active;
        let secondary_down = secondary_down || (pen_right_held && !self.pen_eraser_active);
        let extra_pressed = ctx.input(|i| {
            i.pointer.button_pressed(egui::PointerButton::Extra1) || i.pointer.button_pressed(egui::PointerButton::Extra2)
        });
        // Selecting the Gradient tool creates the default axis straight away so the on-canvas
        // handles and the gradient editor are usable without having to drag first.
        if self.tool == Tool::Gradient && self.gradient.is_none() && !self.ui_hidden && self.stroke.is_none() {
            self.ensure_gradient_session(ctx);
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
            let old_hover = ring.hover;
            ring.hover = ring_hit(ring.center, mouse);
            // Repaint only when the hovered slot changes. Requesting a repaint on every frame
            // while the wheel is open keeps the whole canvas redrawing at full rate (flicker).
            let hover_changed = old_hover != ring.hover;
            if ring.sec_armed {
                // Opened by a right-press / pen side button / long press. Drag to a slot and
                // release to run it; a tap with the pen tip or left mouse button also runs the
                // hovered slot. Releasing in the middle leaves the wheel open (sticky).
                if primary_pressed {
                    ring.sec_armed = false;
                    if let Some(i) = ring.hover {
                        self.run_ring_action(ctx, i);
                    } else {
                        self.puck_ring = Some(ring);
                    }
                    return;
                }
                if secondary_released || !secondary_down {
                    ring.sec_armed = false;
                    if let Some(i) = ring.hover {
                        self.run_ring_action(ctx, i);
                    } else {
                        self.puck_ring = Some(ring);
                    }
                } else {
                    self.puck_ring = Some(ring);
                    if hover_changed {
                        ctx.request_repaint();
                    }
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
                    if hover_changed {
                        ctx.request_repaint();
                    }
                }
                return;
            }
            if held {
                self.puck_ring = Some(ring);
                if hover_changed {
                    ctx.request_repaint();
                }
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
                    // Clicking the Brush Puck opens the brush panel (compact picker or the full
                    // 画笔调制 / 画笔库 window, per preferences); it auto-hides on canvas touch.
                    self.open_brush_panel();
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
                        self.long_press = None;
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

        // Right-press (or a pen's extra button) on a Puck opens the expanded Puck ring instead of the canvas radial
        if (secondary_pressed || extra_pressed) && over_canvas && !want_ui && !self.ui_hidden {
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
                    self.long_press = None;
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
                    self.long_press = Some(LongPress { kind: LongPressKind::BrushPuck, start: p, t0: now, fired: false });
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
                        self.long_press = Some(LongPress { kind: LongPressKind::ColorPuck, start: p, t0: now, fired: false });
                        return;
                    }
                }
            }
        }

        if want_ui && self.stroke.is_none() && self.drag_tool.is_none() && !self.transform_dragging() && !self.gradient_dragging() {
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
                if self.show_brush_picker {
                    self.show_brush_picker = false;
                }
                // Hold Alt with a painting tool to sample a colour (like the original's temporary eyedropper)
                if modifiers.alt && self.transform.is_none() && matches!(self.tool, Tool::Brush | Tool::Eraser | Tool::Smudge) {
                    self.pick_color_at(ctx, x, y);
                } else {
                    self.on_pointer_down(ctx, x, y, shift, modifiers.alt);
                }
            }
        } else if primary_down {
            let grad_active = self.tool == Tool::Gradient && self.gradient.is_some();
            if self.stroke.is_some() || self.drag_tool.is_some() || grad_active || self.transform_dragging() {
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
            let grad_active = self.tool == Tool::Gradient && self.gradient.is_some();
            if self.stroke.is_some() || self.drag_tool.is_some() || grad_active || self.transform_dragging() {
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
            // Close chip drawn above the ruler centre: click it to turn the ruler off.
            if p.distance(sc + Vec2::new(0.0, -22.0)) <= 12.0 {
                self.ruler = None;
                self.guide_drag = None;
                self.toast_ctx("已关闭标尺（直线辅助线）");
                return true;
            }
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
        // Ruler / Ellipse guide snapping applies to every freehand painting tool and the line tool.
        let (x, y) = match self.tool {
            Tool::Brush | Tool::Eraser | Tool::Smudge | Tool::Line => self.constrain_point(x, y),
            _ => (x, y),
        };
        self.drag_start = Some((x, y));
        self.drag_current = Some((x, y));
        self.stroke_origin = (x, y);
        self.pointer_speed = 0.0;
        self.last_move_t = ctx.input(|i| i.time);
        self.last_move_x = x;
        self.last_move_y = y;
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
                let (tilt_v, tilt_d) = self.effective_tilt();
                stroke.set_tilt(tilt_v, tilt_d);
                stroke.set_zoom(self.zoom);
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
                let inside_sel = mask_owned
                    .as_ref()
                    .map_or(false, |m| m.get(iy * w + ix).map_or(false, |v| *v > 127));
                let (bbox, filled_sel) = {
                    let layer = &mut self.doc.layers[a];
                    if let (true, Some(m)) = (inside_sel, &mask_owned) {
                        // Sketchbook-style "fill selection": a click inside the selection fills the
                        // whole selection with the foreground colour (no colour-similarity needed).
                        (tools::fill_selection(layer, w, h, m, color), true)
                    } else if let Some(m) = &mask_owned {
                        // Clicking outside the selection floods only the unselected area.
                        let inv: Vec<u8> = m.iter().map(|v| if *v > 127 { 0 } else { 255 }).collect();
                        (tools::flood_fill(layer, w, h, ix, iy, color, tol, Some(&inv)), false)
                    } else {
                        (tools::flood_fill(layer, w, h, ix, iy, color, tol, None), false)
                    }
                };
                self.history.record_layer_change(a, &before, &mut self.doc);
                if let Some(b) = bbox {
                    self.mark_dirty((b.0.saturating_sub(1), b.1.saturating_sub(1), b.2 + 1, b.3 + 1));
                }
                self.push_history_color(self.fg);
                if filled_sel {
                    self.toast(ctx, "已用前景色填充整个选区（选区填充）");
                }
                self.drag_tool = None;
            }
            Tool::Gradient => {
                // Multi-stop gradient: the axis is edited in-place on the canvas (see
                // gradient_pointer_down / apply_gradient_session); pixels are written once on release.
                self.gradient_pointer_down(ctx, x, y);
                self.drag_tool = None;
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
                if self.transform.is_some() {
                    // Box is already active: grab a handle (move / scale / rotate).
                    self.transform_pointer_down(x, y);
                } else {
                    self.begin_transform_box(ctx, x, y);
                }
                self.drag_tool = None;
            }
            Tool::LassoFill => {
                // 柳叶笔 / lasso fill: collect a freehand loop and fill it on release.
                self.drag_tool = Some(Tool::LassoFill);
                self.lasso_pts.clear();
                self.lasso_pts.push((x, y));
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
        // Active transform box / gradient axis drags own the pointer.
        if self.transform_dragging() {
            self.transform_pointer_move(x, y);
            self.drag_current = Some((x, y));
            return;
        }
        if self.tool == Tool::Gradient && self.gradient.is_some() {
            self.update_gradient_drag(ctx, x, y);
            self.drag_current = Some((x, y));
            return;
        }
        // Straight line tool also snaps to the active guide.
        if self.drag_tool == Some(Tool::Line) {
            let (sx, sy) = self.constrain_point(x, y);
            self.drag_current = Some((sx, sy));
        } else {
            self.drag_current = Some((x, y));
        }
        let press = self.effective_pressure();
        let (tilt_v, tilt_d) = self.effective_tilt();
        if self.stroke.is_some() {
            let speed = self.sample_pointer_speed(ctx, x, y);
            let (x, y) = self.constrain_point(x, y);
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
                    s.set_speed(speed);
                    s.set_tilt(tilt_v, tilt_d);
                    s.begin(layer, &ctxd, self.stroke_origin.0, self.stroke_origin.1);
                    s.to(layer, &ctxd, x, y);
                    s.finish(layer, &ctxd);
                    if let Some(b) = s.bbox {
                        self.mark_dirty((b.0.saturating_sub(1), b.1.saturating_sub(1), b.2 + 1, b.3 + 1));
                    }
                }
            } else if let Some(s) = &mut self.stroke {
                s.set_pressure(press);
                s.set_speed(speed);
                s.set_tilt(tilt_v, tilt_d);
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
        // Collect freehand loop points for the Lasso / LassoFill tools.
        if matches!(self.drag_tool, Some(Tool::Lasso) | Some(Tool::LassoFill)) {
            // Freehand loops are never snapped to a guide: the shape being enclosed is what the
            // user traces around, so the live preview and the final fill match the drag exactly.
            let (lx0, ly0) = (x, y);
            if let Some(&(lx, ly)) = self.lasso_pts.last() {
                if (lx - lx0).powi(2) + (ly - ly0).powi(2) > 4.0 {
                    self.lasso_pts.push((lx0, ly0));
                }
            }
        }
        let _ = alt;
    }

    fn on_pointer_up(&mut self, ctx: &egui::Context, x: f32, y: f32, alt: bool) {
        self.drag_current = Some((x, y));
        if self.transform_dragging() {
            self.transform_pointer_up();
            self.drag_start = None;
            return;
        }
        if self.tool == Tool::Gradient && self.gradient.is_some() {
            self.gradient_pointer_up(ctx, x, y);
            self.drag_start = None;
            return;
        }
        if self.stroke.is_some() {
            let (sx, sy) = self.constrain_point(x, y);
            let _ = (sx, sy);
        }
        if let Some(mut stroke) = self.stroke.take() {
            let a = self.stroke_layer;
            // Complete the pending curve half-segment at the release point; stabilized
            // strokes also catch up to the cursor before closing.
            if stroke.active && a < self.doc.layers.len() {
                let w = self.doc.width;
                let h = self.doc.height;
                let (x, y) = self.constrain_point(x, y);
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
            Tool::LassoFill => {
                // 柳叶笔 / 选区填充: fill the closed freehand loop with the foreground colour.
                let pts = std::mem::take(&mut self.lasso_pts);
                if pts.len() >= 3 {
                    if let Some(before) = self.begin_layer_edit() {
                        let color = [self.fg[0], self.fg[1], self.fg[2], 255];
                        let mask_owned = self.selection.as_ref().map(|s| s.mask.clone());
                        let bbox = {
                            let layer = &mut self.doc.layers[a];
                            tools::fill_polygon_aa(layer, w, h, &pts, color, mask_owned.as_deref())
                        };
                        self.history.record_layer_change(a, &before, &mut self.doc);
                        if let Some(b) = bbox {
                            self.mark_dirty((b.0.saturating_sub(1), b.1.saturating_sub(1), b.2 + 1, b.3 + 1));
                        }
                        self.push_history_color(self.fg);
                        self.toast(ctx, "柳叶笔：已填充闭合轮廓");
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
            2 => {
                self.brush_tab = 1;
                self.show_brush_library = true;
            }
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
            self.show_brush_picker = false;
            self.show_gradient_editor = false;
            self.show_custom_colors = false;
            if self.transform.is_some() {
                self.cancel_transform(ctx);
            }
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
                self.open_new_doc_dialog();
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
                if self.transform.is_some() {
                    self.commit_transform(ctx);
                } else if self.crop_rect.is_some() {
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
                            'K' => egui::Key::K,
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
        if self.tool == t {
            return;
        }
        if self.tool == Tool::Move && self.transform.is_some() {
            // leaving the Move tool commits the transform box
            self.commit_transform_quiet();
        }
        if self.tool == Tool::Gradient && t != Tool::Gradient {
            // the applied gradient pixels stay on the layer; drop the axis session
            self.end_gradient_session();
            self.show_gradient_editor = false;
        }
        if t == Tool::Gradient {
            self.show_gradient_editor = true;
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

    /// Commit the transform box without a toast (used when switching tools).
    fn commit_transform_quiet(&mut self) {
        let Some(t) = self.transform.take() else { return };
        if t.layer < self.doc.layers.len() && self.doc.layers[t.layer].px.len() == t.before.len() {
            let moved = t.tx != 0.0 || t.ty != 0.0 || (t.sx - 1.0).abs() > 1e-4 || (t.sy - 1.0).abs() > 1e-4 || t.angle.abs() > 1e-4;
            if moved {
                let before = t.before.clone();
                self.history.record_layer_change(t.layer, &before, &mut self.doc);
            }
        }
        if self.selection.is_some() {
            self.selection = None;
        }
        self.mark_full_dirty();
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

    /// Re-import lookup (round-20): find the existing non-built-in preset that an incoming
    /// `.skbrushes` brush should update in place. Matching prefers the XML source name
    /// (`source_id`: e.g. `Custom 10569`), because one pack can hold two brushes with the same
    /// display name (`基本` pack has two 「自定义画笔」: Custom 10574 smudge and Custom 10569
    /// airbrush). Only legacy entries without a `source_id` fall back to matching by display name.
    pub(crate) fn reimport_pos(presets: &[crate::brush::BrushPreset], group: &str, source_id: &str, name: &str) -> Option<usize> {
        if !source_id.is_empty() {
            if let Some(i) = presets.iter().position(|p| !p.builtin && p.group == group && p.source_id == source_id) {
                return Some(i);
            }
        }
        presets.iter().position(|p| !p.builtin && p.group == group && p.source_id.is_empty() && p.name == name)
    }

    /// Import a `.skbrushes` pack: every brush is appended to the library in the "导入" group.
    pub fn import_brushes_path(&mut self, ctx: &egui::Context, path: &std::path::Path) -> bool {
        match crate::brushimport::import_file(path) {
            Ok(list) => {
                let mut added = 0usize;
                let mut updated = 0usize;
                let mut stamped = 0usize;
                let mut approx = 0usize;
                let mut first_group: Option<String> = None;
                for b in list {
                    let group = if b.group.trim().is_empty() {
                        crate::brush::IMPORTED_GROUP.to_string()
                    } else {
                        b.group.trim().to_string()
                    };
                    if first_group.is_none() {
                        first_group = Some(group.clone());
                    }
                    if b.stamp.is_some() {
                        stamped += 1;
                    }
                    if b.approximated {
                        approx += 1;
                    }
                    // Re-importing a pack updates its brushes in place instead of piling up
                    // "Name (2)" copies. 定位优先用来源标识（XML 原始笔刷名）：同一个包里可以有
                    // 多支同名笔刷（基本包的两支「自定义画笔」= Custom 10574 smudge / Custom 10569
                    // airbrush），按显示名匹配会把先导入的一支覆盖成后一支（round-20 修复）；
                    // 旧数据没有 source_id 时仍按同名同组匹配并顺手补上标识。
                    let new_params = b.params.clamped();
                    let pos = Self::reimport_pos(&self.presets, &group, &b.source_id, &b.name);
                    if let Some(i) = pos {
                        let p = &mut self.presets[i];
                        let old_params = p.params;
                        let old_stamp = p.stamp.clone();
                        p.params = new_params;
                        p.stamp = b.stamp.clone();
                        p.source_id = b.source_id.clone();
                        if p.params != old_params || p.stamp.as_ref().map(|s| (s.w, s.h, &s.data)) != old_stamp.as_ref().map(|s| (s.w, s.h, &s.data)) {
                            updated += 1;
                        }
                        added += 1;
                        continue;
                    }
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
                    let mut preset = crate::brush::BrushPreset::new(&name, &group, b.params);
                    preset.builtin = false;
                    preset.stamp = b.stamp;
                    preset.source_id = b.source_id;
                    self.presets.push(preset);
                    added += 1;
                }
                // Switch the library to the group the imported brushes landed in.
                let target = first_group.unwrap_or_else(|| crate::brush::IMPORTED_GROUP.to_string());
                let groups = crate::brush::preset_groups_with(&self.presets);
                if let Some(gi) = groups.iter().position(|g| g == &target) {
                    self.lib_group = gi;
                }
                let fname = path.file_name().map(|s| s.to_string_lossy().to_string()).unwrap_or_default();
                let approx_note = if approx > 0 { format!("，其中 {approx} 支（模糊/锐化）为近似实现") } else { String::new() };
                let verb = if updated > 0 {
                    format!("导入 {added} 支画笔（更新 {updated} 支")
                } else {
                    format!("导入 {added} 支画笔（")
                };
                self.toast(ctx, format!("已从 {fname} {verb}{stamped} 支带笔尖图案{approx_note}）"));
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
    fn on_exit(&mut self, _gl: Option<&eframe::glow::Context>) {
        if self.screenshot_path.is_none() {
            crate::brushstore::save(&self.presets);
        }
    }

    fn update(&mut self, ctx: &egui::Context, _frame: &mut eframe::Frame) {
        // Pen side buttons / eraser + long-press detector (round-12)
        self.begin_frame_tablet(ctx);
        self.flush_gradient_pending(ctx);
        #[cfg(windows)]
        if !self.pen_hook_tried {
            use raw_window_handle::{HasWindowHandle, RawWindowHandle};
            if let Ok(h) = _frame.window_handle() {
                if let RawWindowHandle::Win32(w) = h.as_raw() {
                    crate::pen_win::install(w.hwnd.get() as isize);
                    self.pen_hook_tried = true;
                }
            }
        }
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

        self.tick_continuous_stroke(ctx);
        self.ui_windows(ctx);
        self.ui_overlays_foreground(ctx);
        self.ui_toolbar_floating(ctx);
        self.flush_settings(ctx);
        self.autosave_brushes(ctx);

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
