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

// ---------------- brush stabilizer (SAI2 / CSP style) ----------------

/// Weighted-window stroke stabilizer.
///
/// Raw pointer samples are kept in a sliding window; the pen position is the weighted average
/// of that window (weights grow toward the newest sample), so the cursor lags behind the hand
/// by roughly half a window — a smooth, steady line instead of a rubber-banded one.
///
/// When the stroke ends, [`catch_up`] slides the window forward one sample at a time by
/// feeding copies of the final point, so the remaining tail **follows the real path** and
/// eases into the release point instead of snapping there with a straight chord (the classic
/// "tail drawn as a line" artefact of naive exponential smoothing).
#[derive(Clone, Debug)]
pub struct Stabilizer {
    /// Maximum number of raw samples kept (1 = no smoothing).
    pub cap: usize,
    tail: std::collections::VecDeque<(f32, f32)>,
    last_raw: Option<(f32, f32)>,
}

impl Stabilizer {
    pub fn new(strength: f32) -> Self {
        let strength = strength.clamp(0.0, 1.0);
        // 0 → 1 sample (off), 1.0 → 21 samples. SAI-like feel without being unusably laggy.
        let cap = if strength <= 0.01 { 1 } else { 1 + (strength * 20.0).round() as usize };
        Self { cap, tail: std::collections::VecDeque::with_capacity(cap + 1), last_raw: None }
    }

    pub fn is_active(&self) -> bool {
        self.cap > 1
    }

    fn avg(&self) -> (f32, f32) {
        let n = self.tail.len();
        if n == 0 {
            return self.last_raw.unwrap_or((0.0, 0.0));
        }
        let mut sw = 0.0f32;
        let mut sx = 0.0f32;
        let mut sy = 0.0f32;
        for (i, (x, y)) in self.tail.iter().enumerate() {
            let w = (i + 1) as f32;
            sw += w;
            sx += x * w;
            sy += y * w;
        }
        (sx / sw, sy / sw)
    }

    /// Feed a raw pointer sample; returns the stabilised pen position.
    /// Samples closer than `min_dist` to the previous raw sample are ignored.
    pub fn push(&mut self, x: f32, y: f32) -> (f32, f32) {
        if self.cap <= 1 {
            self.last_raw = Some((x, y));
            return (x, y);
        }
        let far_enough = match self.last_raw {
            None => true,
            Some((lx, ly)) => (x - lx).hypot(y - ly) >= 0.6,
        };
        if far_enough {
            self.last_raw = Some((x, y));
            self.tail.push_back((x, y));
            while self.tail.len() > self.cap {
                self.tail.pop_front();
            }
        }
        self.avg()
    }

    /// End of stroke: catch up to the release point **along the real path** of the still-queued
    /// raw samples, then return the pen positions to paint (the tip is already painted up to
    /// `avg()`; the returned points continue from there).
    ///
    /// A naive "feed copies of the end point into the window" approach makes every remaining
    /// position a weighted blend of the old window and the end point, which is a straight chord:
    /// on fast curved strokes that chord cuts the corner and the tail visibly snaps into a
    /// straight line. Walking the stored polyline instead keeps the tail on the curve the hand
    /// actually drew, and only the very last few pixels blend into the release point.
    pub fn catch_up(&mut self, x: f32, y: f32) -> Vec<(f32, f32)> {
        let end = (x, y);
        if self.cap <= 1 || self.tail.len() < 2 {
            self.tail.clear();
            self.last_raw = Some(end);
            return vec![end];
        }
        let tip = self.avg();
        // Path the hand travelled after the lagging tip: start from the queued sample nearest to
        // the tip, then follow every stored sample in order, and finish at the release point.
        let mut k = 0usize;
        let mut best = f32::MAX;
        for (i, p) in self.tail.iter().enumerate() {
            let d = (p.0 - tip.0).powi(2) + (p.1 - tip.1).powi(2);
            if d < best {
                best = d;
                k = i;
            }
        }
        let mut path: Vec<(f32, f32)> = Vec::with_capacity(self.tail.len() - k + 2);
        path.push(tip);
        for p in self.tail.iter().skip(k) {
            let last = *path.last().unwrap();
            if (p.0 - last.0).hypot(p.1 - last.1) > 0.05 {
                path.push(*p);
            }
        }
        let last = *path.last().unwrap();
        if (end.0 - last.0).hypot(end.1 - last.1) > 0.05 {
            path.push(end);
        } else {
            // snap the final point to the exact release position
            if let Some(l) = path.last_mut() {
                *l = end;
            }
        }
        // Walk the polyline emitting points at a steady spacing so the tail is painted as a
        // continuous curve instead of a few long straight segments.
        let total: f32 = path.windows(2).map(|w| (w[1].0 - w[0].0).hypot(w[1].1 - w[0].1)).sum();
        let step = (total / 240.0).clamp(0.75, 2.5);
        let mut out: Vec<(f32, f32)> = Vec::new();
        let mut carry = 0.0f32;
        for w in path.windows(2) {
            let (ax, ay) = w[0];
            let (bx, by) = w[1];
            let seg = (bx - ax).hypot(by - ay);
            if seg <= 1e-5 {
                continue;
            }
            let mut d = step - carry;
            while d <= seg {
                let t = d / seg;
                out.push((ax + (bx - ax) * t, ay + (by - ay) * t));
                d += step;
            }
            carry = seg - (d - step);
        }
        // Always finish exactly on the release point.
        let tail_end = *out.last().unwrap_or(&tip);
        if (tail_end.0 - end.0).hypot(tail_end.1 - end.1) > 0.05 {
            out.push(end);
        }
        // Reset the window so a following stroke starts clean.
        self.tail.clear();
        self.tail.push_back(end);
        self.last_raw = Some(end);
        out
    }

    pub fn reset(&mut self) {
        self.tail.clear();
        self.last_raw = None;
    }
}

#[cfg(test)]
mod stabilizer_tests {
    use super::Stabilizer;

    #[test]
    fn stabilizer_off_passes_points_through() {
        let mut s = Stabilizer::new(0.0);
        assert!(!s.is_active());
        assert_eq!(s.push(10.0, 20.0), (10.0, 20.0));
        assert_eq!(s.catch_up(30.0, 40.0), vec![(30.0, 40.0)]);
    }

    #[test]
    fn stabilizer_lags_then_weighted_average_is_inside_window() {
        let mut s = Stabilizer::new(0.5); // ~11 samples
        assert!(s.is_active());
        for i in 0..30 {
            s.push(i as f32 * 2.0, 0.0);
        }
        let (x, y) = s.push(60.0, 0.0);
        // lags behind the newest raw sample (60) but stays ahead of the oldest kept ones
        assert!(x < 60.0 && x > 40.0, "x={x}");
        assert_eq!(y, 0.0);
    }

    #[test]
    fn stabilizer_tail_follows_curved_path_not_straight_chord() {
        // Draw a quarter circle, then release at the end point.
        let mut s = Stabilizer::new(0.8);
        let r = 80.0f32;
        let cx = 200.0f32;
        let cy = 200.0f32;
        let steps = 40;
        let mut last_raw = (cx + r, cy);
        for i in 0..=steps {
            let a = i as f32 / steps as f32 * std::f32::consts::FRAC_PI_2;
            let p = (cx + r * a.cos(), cy + r * a.sin());
            s.push(p.0, p.1);
            last_raw = p;
        }
        let tail = s.catch_up(200.0, 280.0);
        // Trim the first point (where the pen was when the stroke was released).
        let pts: Vec<(f32, f32)> = tail.iter().skip(1).cloned().collect();
        assert!(pts.len() >= 2, "tail should have several catch-up samples: {pts:?}");
        // Each catch-up step should be a short, smooth movement…
        for w in tail.windows(2) {
            let d = (w[1].0 - w[0].0).hypot(w[1].1 - w[0].1);
            assert!(d < 25.0, "catch-up step too large ({d}px): it jumps instead of following the tail");
        }
        // …and stay near the circle instead of cutting a straight chord to the end point.
        for (x, y) in &pts {
            let rad = (x - cx).hypot(y - cy);
            if rad > 1.0 && *y < 279.0 {
                assert!(rad > r * 0.80 && rad < r * 1.20, "tail left the curve: ({x},{y}) r={rad}");
            }
        }
        let end = tail.last().unwrap();
        assert!((end.0 - last_raw.0).abs() < 1.0 && (end.1 - last_raw.1).abs() < 1.0, "tail must end at the release point: {end:?}");
    }
}
