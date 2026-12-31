//! Touch gesture helpers: two-finger pan / pinch / rotate maths and tap / swipe classification.
//!
//! The pure functions here are unit-tested without a real touch screen; the input layer
//! feeds raw `egui::Event::Touch` positions into [`TapTracker`] and applies the returned
//! [`TapAction`]s / [`TwoFingerDelta`]s to the canvas view.

use eframe::egui::{Pos2, Vec2};

/// How one raw touch event changed the active contact list.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ContactUpdate {
    Started,
    Updated,
    Removed,
    Ignored,
}

/// Apply one `Event::Touch` packet to the active contact set.
///
/// Only `Start` can create a contact. `Move` packets for unknown ids (pen hover, duplicate
/// packets, a finger that started while another gesture was in progress) must never create a
/// phantom contact — doing so used to freeze the canvas.
pub fn apply_contact(
    contacts: &mut Vec<(u64, Pos2, Option<f32>)>,
    id: u64,
    phase: eframe::egui::TouchPhase,
    pos: Pos2,
    force: Option<f32>,
) -> ContactUpdate {
    match phase {
        eframe::egui::TouchPhase::Start => {
            if let Some(t) = contacts.iter_mut().find(|t| t.0 == id) {
                t.1 = pos;
                if force.is_some() {
                    t.2 = force;
                }
            } else {
                contacts.push((id, pos, force));
            }
            ContactUpdate::Started
        }
        eframe::egui::TouchPhase::Move => {
            if let Some(t) = contacts.iter_mut().find(|t| t.0 == id) {
                t.1 = pos;
                if force.is_some() {
                    t.2 = force;
                }
                ContactUpdate::Updated
            } else {
                ContactUpdate::Ignored
            }
        }
        eframe::egui::TouchPhase::End | eframe::egui::TouchPhase::Cancel => {
            let before = contacts.len();
            contacts.retain(|t| t.0 != id);
            if contacts.len() != before {
                ContactUpdate::Removed
            } else {
                ContactUpdate::Ignored
            }
        }
    }
}

/// Contacts whose `End` was lost must not freeze the canvas: treat them as stale when the
/// synthetic pointer is up and nothing has been reported for `timeout` seconds.
pub fn contacts_stale(contact_count: usize, pointer_down: bool, now: f64, last_event: f64, timeout: f64) -> bool {
    contact_count > 0 && !pointer_down && now - last_event > timeout
}

/// Normalise an angle to `(-PI, PI]`.
pub fn normalize_angle(a: f32) -> f32 {
    let t = std::f32::consts::TAU;
    let mut x = a % t;
    if x > std::f32::consts::PI {
        x -= t;
    }
    if x < -std::f32::consts::PI {
        x += t;
    }
    x
}

/// Delta of a two-finger gesture between the previous and current finger pair.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct TwoFingerDelta {
    /// Centroid movement in screen pixels (canvas pan).
    pub pan: Vec2,
    /// Ratio `cur_distance / prev_distance` (canvas zoom factor).
    pub zoom: f32,
    /// Signed angle change in radians (canvas rotation).
    pub rot: f32,
}

/// Compute pan / zoom / rotation from two consecutive two-finger samples.
pub fn two_finger_delta(prev: (Pos2, Pos2), cur: (Pos2, Pos2)) -> TwoFingerDelta {
    let prev_c = Pos2::new((prev.0.x + prev.1.x) * 0.5, (prev.0.y + prev.1.y) * 0.5);
    let cur_c = Pos2::new((cur.0.x + cur.1.x) * 0.5, (cur.0.y + cur.1.y) * 0.5);
    let pan = cur_c - prev_c;
    let pv = prev.1 - prev.0;
    let cv = cur.1 - cur.0;
    let pd = pv.length();
    let cd = cv.length();
    let zoom = if pd > 1.0 && cd > 1.0 { (cd / pd).clamp(0.5, 2.0) } else { 1.0 };
    let rot = if pd > 1.0 && cd > 1.0 { normalize_angle(cv.angle() - pv.angle()) } else { 0.0 };
    TwoFingerDelta { pan, zoom, rot }
}

/// High-level actions produced by multi-finger taps and three-finger swipes.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum TapAction {
    FitView,
    Undo,
    Redo,
    ToggleFullscreen,
    OpenColorEditor,
    OpenBrushLibrary,
}

/// Classifier for two- / three-finger taps and three-finger swipes.
#[derive(Clone, Debug)]
pub struct TapTracker {
    active: bool,
    /// Number of fingers that belong to the initial tap (fingers landing within 120 ms count together).
    tap_fingers: usize,
    max_fingers: usize,
    start_time: f64,
    /// Time when the first finger of the contact lifted (stops the tap duration clock).
    tap_end_time: Option<f64>,
    start_pos: Pos2,
    cur_pos: Pos2,
    moved: f32,
    swipe_fired: bool,
    last_multi_tap: Option<(usize, f64)>,
}

impl Default for TapTracker {
    fn default() -> Self {
        Self {
            active: false,
            tap_fingers: 0,
            max_fingers: 0,
            start_time: 0.0,
            tap_end_time: None,
            start_pos: Pos2::ZERO,
            cur_pos: Pos2::ZERO,
            moved: 0.0,
            swipe_fired: false,
            last_multi_tap: None,
        }
    }
}

impl TapTracker {
    pub fn is_active(&self) -> bool {
        self.active
    }

    /// Feed the currently active touch points (in screen coordinates) for this frame.
    /// Returns any action that fires on this frame (swipe on threshold, taps on release).
    pub fn set_touches(&mut self, pts: &[Pos2], now: f64) -> Vec<TapAction> {
        let mut out = Vec::new();
        if !pts.is_empty() {
            let mut cx = 0.0;
            let mut cy = 0.0;
            for p in pts {
                cx += p.x;
                cy += p.y;
            }
            let c = Pos2::new(cx / pts.len() as f32, cy / pts.len() as f32);
            if !self.active {
                self.active = true;
                self.tap_fingers = pts.len();
                self.max_fingers = pts.len();
                self.start_time = now;
                self.tap_end_time = None;
                self.start_pos = c;
                self.cur_pos = c;
                self.moved = 0.0;
                self.swipe_fired = false;
            } else {
                if pts.len() > self.max_fingers {
                    self.max_fingers = pts.len();
                    // Fingers landing almost together form one multi-finger tap.
                    if self.tap_end_time.is_none() && now - self.start_time < 0.12 && self.moved < 14.0 {
                        self.tap_fingers = pts.len();
                    }
                }
                if pts.len() == self.max_fingers && self.tap_end_time.is_none() {
                    self.cur_pos = c;
                    let d = (c - self.start_pos).length();
                    if d > self.moved {
                        self.moved = d;
                    }
                } else if pts.len() < self.max_fingers && self.tap_end_time.is_none() {
                    self.tap_end_time = Some(now);
                }
            }
            if self.max_fingers >= 3
                && self.tap_fingers >= 3
                && !self.swipe_fired
                && self.moved >= 60.0
                && now - self.start_time <= 1.2
            {
                self.swipe_fired = true;
                let delta = self.cur_pos - self.start_pos;
                if delta.x.abs() >= delta.y.abs() {
                    out.push(if delta.x < 0.0 { TapAction::Undo } else { TapAction::Redo });
                } else {
                    out.push(if delta.y < 0.0 { TapAction::OpenColorEditor } else { TapAction::OpenBrushLibrary });
                }
            }
            return out;
        }
        // all fingers lifted → decide whether the completed contact was a tap
        if self.active {
            self.active = false;
            let dur = self.tap_end_time.unwrap_or(now) - self.start_time;
            let fingers = self.tap_fingers;
            if !self.swipe_fired && fingers == self.max_fingers && dur < 0.40 && self.moved < 14.0 && fingers >= 2 {
                let double = matches!(self.last_multi_tap, Some((f, t)) if f == fingers && now - t < 0.5);
                self.last_multi_tap = Some((fingers, now));
                match (fingers, double) {
                    (2, true) => out.push(TapAction::FitView),
                    (3, false) => out.push(TapAction::Undo),
                    (3, true) => out.push(TapAction::ToggleFullscreen),
                    _ => {}
                }
            } else if !self.swipe_fired {
                self.last_multi_tap = None;
            }
        }
        out
    }
}
