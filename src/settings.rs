//! Persisted user settings: floating-panel positions, Lagoon corner and tablet pressure options.
//!
//! Stored as `settings.json` in the per-user data directory (see [`crate::store::data_dir`]).

use serde::{Deserialize, Serialize};

pub const SETTINGS_NAME: &str = "settings.json";

/// `lagoon_corner` values.
pub const CORNER_BOTTOM_LEFT: u8 = 0;
pub const CORNER_BOTTOM_RIGHT: u8 = 1;
pub const CORNER_TOP_LEFT: u8 = 2;
pub const CORNER_TOP_RIGHT: u8 = 3;

#[derive(Clone, Debug, Serialize, Deserialize)]
#[serde(default)]
pub struct Settings {
    // ---- layout (all optional: `None` = built-in default position) ----
    pub palette_pos: Option<[f32; 2]>,
    pub toolbar_pos: Option<[f32; 2]>,
    /// Offset from the canvas top-left corner.
    pub brush_puck: Option<[f32; 2]>,
    pub color_puck: Option<[f32; 2]>,
    pub lagoon_corner: u8,
    pub layer_editor_pos: Option<[f32; 2]>,
    pub color_editor_pos: Option<[f32; 2]>,
    pub brush_library_pos: Option<[f32; 2]>,
    pub custom_colors_pos: Option<[f32; 2]>,
    // ---- tablet / pressure ----
    pub pressure_enabled: bool,
    /// Pressure scales the brush diameter (between `pressure_min_size` and 100%).
    pub pressure_size: bool,
    /// Pressure scales opacity / flow (between `pressure_min_opacity` and 100%).
    pub pressure_opacity: bool,
    pub pressure_min_size: f32,
    pub pressure_min_opacity: f32,
    // ---- interaction (round-8) ----
    /// Two-finger pan / pinch / rotate and multi-finger taps & swipes.
    pub touch_gestures: bool,
    /// When on, finger touch never draws (only pen / mouse draws); gestures still work.
    pub pen_mode: bool,
    /// Brush outline mode: 0 = auto, 1 = always, 2 = off.
    pub brush_outline_mode: u8,
    pub brush_crosshair: bool,
    pub brush_stamp: bool,
    // ---- round-12: pen buttons, brush panel mode, long-press ----
    /// 点击画笔 Puck 打开的面板：0 = 简洁选择（默认），1 = 完整调制。
    pub brush_panel_mode: u8,
    /// 笔侧键 1 / 2：0 = 右键（Puck 环 / 菜单），1 = 橡皮擦，2 = 忽略。
    pub pen_side1: u8,
    pub pen_side2: u8,
    /// 笔尾 / 触控板橡皮擦自动切换为橡皮擦工具。
    pub pen_eraser_auto: bool,
    /// 长按 0.5 秒作为右键（无侧键时打开 Puck 环 / 图层轮盘）。
    pub long_press_menu: bool,
    // ---- round-13: customisable ring menu (首选项 ▸ 环形菜单) ----
    /// 8 slots of the expanded Puck ring: command id + icon id each.
    pub ring_slots: Vec<crate::ring::RingSlot>,
}

impl Default for Settings {
    fn default() -> Self {
        Self {
            palette_pos: None,
            toolbar_pos: None,
            brush_puck: None,
            color_puck: None,
            lagoon_corner: CORNER_BOTTOM_LEFT,
            layer_editor_pos: None,
            color_editor_pos: None,
            brush_library_pos: None,
            custom_colors_pos: None,
            pressure_enabled: true,
            pressure_size: true,
            pressure_opacity: false,
            pressure_min_size: 0.20,
            pressure_min_opacity: 0.35,
            touch_gestures: true,
            pen_mode: false,
            brush_outline_mode: 0,
            brush_crosshair: false,
            brush_stamp: false,
            brush_panel_mode: 0,
            pen_side1: 0,
            pen_side2: 1,
            pen_eraser_auto: true,
            long_press_menu: true,
            ring_slots: crate::ring::default_ring_slots(),
        }
    }
}

impl Settings {
    pub fn clamped(mut self) -> Self {
        self.lagoon_corner = self.lagoon_corner.min(CORNER_TOP_RIGHT);
        self.pressure_min_size = self.pressure_min_size.clamp(0.05, 1.0);
        self.pressure_min_opacity = self.pressure_min_opacity.clamp(0.05, 1.0);
        self.brush_outline_mode = self.brush_outline_mode.min(2);
        self.brush_panel_mode = self.brush_panel_mode.min(1);
        self.pen_side1 = self.pen_side1.min(2);
        self.pen_side2 = self.pen_side2.min(2);
        self.ring_slots = crate::ring::normalize_ring_slots(std::mem::take(&mut self.ring_slots));
        self
    }

    pub fn load() -> Self {
        let Some(p) = crate::store::settings_path() else { return Self::default() };
        let Ok(text) = std::fs::read_to_string(p) else { return Self::default() };
        serde_json::from_str::<Self>(&text).unwrap_or_default().clamped()
    }

    pub fn save(&self) {
        let Some(p) = crate::store::settings_path() else { return };
        if let Some(dir) = p.parent() {
            let _ = std::fs::create_dir_all(dir);
        }
        let _ = std::fs::write(&p, serde_json::to_string_pretty(self).unwrap_or_default());
    }
}

/// Scale factor derived from pen pressure for the brush diameter.
/// `pressure` is 0..=1; returns a multiplier in `[min_size, 1]`.
pub fn pressure_size_scale(pressure: f32, enabled: bool, min_size: f32) -> f32 {
    if !enabled {
        return 1.0;
    }
    let min = min_size.clamp(0.02, 1.0);
    min + (1.0 - min) * pressure.clamp(0.0, 1.0)
}

/// Scale factor derived from pen pressure for opacity / flow: in `[min_opacity, 1]`.
pub fn pressure_opacity_scale(pressure: f32, enabled: bool, min_opacity: f32) -> f32 {
    if !enabled {
        return 1.0;
    }
    let min = min_opacity.clamp(0.02, 1.0);
    min + (1.0 - min) * pressure.clamp(0.0, 1.0)
}

#[cfg(test)]
pub fn roundtrip_for_test(s: &Settings) -> Settings {
    let text = serde_json::to_string(s).unwrap();
    serde_json::from_str::<Settings>(&text).unwrap().clamped()
}
