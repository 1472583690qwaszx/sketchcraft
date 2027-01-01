//! CSP-style dynamics（控制源 / 影响源）.
//!
//! Every brush parameter that can react to pen input owns a [`DynChannel`]. A channel lists the
//! four CSP inputs — 笔压 (pen pressure), 倾斜 (tilt), 速度 (stroke speed) and 随机 (random) —
//! each with its own on/off switch, output range (最小值 / 最大值) and a 0..1 → 0..1 curve edited
//! on a graph (up to 16 control points, like CLIP STUDIO PAINT's 影响源设置).
//!
//! * `value = min + (max - min) * curve(input)` — for 笔压 / 随机 only 最小值 is exposed (max is
//!   100%); 倾斜 and 速度 also expose 最大值, which may go up to 200% so a tilted pen or fast
//!   stroke can make a brush *larger* than the set size.
//! * When several inputs are enabled for one parameter their outputs **multiply** (CSP behaviour:
//!   each source scales the parameter independently).
//! * Curves interpolate with a monotone cubic Hermite spline (no overshoot past the control
//!   points, smooth between them).
//!
//! The type is `Copy` (fixed-size point storage) because [`crate::brush::BrushParams`] is copied
//! per stroke / per panel refresh.

use serde::de::Error as DeError;
use serde::ser::SerializeSeq;
use serde::{Deserialize, Deserializer, Serialize, Serializer};

pub const SRC_PRESSURE: usize = 0;
pub const SRC_TILT: usize = 1;
pub const SRC_SPEED: usize = 2;
pub const SRC_RANDOM: usize = 3;
pub const SRC_COUNT: usize = 4;

/// Maximum control points per curve (CSP allows up to 16).
pub const MAX_POINTS: usize = 16;

pub const SRC_NAMES: [&str; SRC_COUNT] = ["笔压", "倾斜", "速度", "随机"];

/// Upper bound of the 最大值 slider per input (tilt / speed can boost above the base value).
pub const SRC_MAX_LIMIT: [f32; SRC_COUNT] = [1.0, 2.0, 2.0, 1.0];

/// Whether the input exposes a 最大值 slider (CSP: only 倾斜 and 速度 do).
pub const SRC_HAS_MAX: [bool; SRC_COUNT] = [false, true, true, false];

/// Horizontal-axis captions under the three graphs in the 控制源设置 dialog.
pub const SRC_AXIS_LABELS: [[&str; 3]; SRC_COUNT] = [
    ["0%", "笔压", "100%"],
    ["水平", "倾斜", "垂直"],
    ["静止", "速度", "高速"],
    ["", "", ""],
];

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct CurvePoint {
    pub x: f32,
    pub y: f32,
}

/// Piecewise smooth 0..1 → 0..1 response curve (monotone cubic Hermite through its points).
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Curve {
    pts: [CurvePoint; MAX_POINTS],
    n: u8,
}

impl Default for Curve {
    fn default() -> Self {
        Self::linear()
    }
}

impl Serialize for Curve {
    fn serialize<S: Serializer>(&self, s: S) -> Result<S::Ok, S::Error> {
        let n = self.len();
        let mut seq = s.serialize_seq(Some(n))?;
        for p in &self.pts[..n] {
            seq.serialize_element(&[p.x, p.y])?;
        }
        seq.end()
    }
}

impl<'de> Deserialize<'de> for Curve {
    fn deserialize<D: Deserializer<'de>>(d: D) -> Result<Self, D::Error> {
        let raw = Vec::<[f32; 2]>::deserialize(d)?;
        if raw.len() < 2 {
            return Err(D::Error::custom("curve needs at least 2 points"));
        }
        let mut c = Self::linear();
        c.n = 0;
        for xy in raw.into_iter().take(MAX_POINTS) {
            let i = c.n as usize;
            c.pts[i] = CurvePoint { x: xy[0], y: xy[1] };
            c.n += 1;
        }
        c.normalize();
        Ok(c)
    }
}

impl Curve {
    pub fn linear() -> Self {
        Self::from_two(0.0, 0.0, 1.0, 1.0)
    }

    fn from_two(x0: f32, y0: f32, x1: f32, y1: f32) -> Self {
        let mut pts = [CurvePoint { x: 0.0, y: 0.0 }; MAX_POINTS];
        pts[0] = CurvePoint { x: x0.clamp(0.0, 1.0), y: y0.clamp(0.0, 1.0) };
        pts[1] = CurvePoint { x: x1.clamp(0.0, 1.0), y: y1.clamp(0.0, 1.0) };
        Self { pts, n: 2 }
    }

    /// Straight line from `(0, y0)` to `(1, y1)` (used for speed curves, e.g. 静止=100% → 高速=0%).
    pub fn line(y0: f32, y1: f32) -> Self {
        Self::from_two(0.0, y0, 1.0, y1)
    }

    /// Samples of `y = x^exp` (the legacy pen-pressure exponent expressed as a CSP curve).
    pub fn from_power(exp: f32) -> Self {
        let e = exp.clamp(0.25, 4.0);
        if (e - 1.0).abs() < 0.01 {
            return Self::linear();
        }
        let mut c = Self { pts: [CurvePoint { x: 0.0, y: 0.0 }; MAX_POINTS], n: 0 };
        let samples = 9;
        for i in 0..samples {
            let x = i as f32 / (samples - 1) as f32;
            c.pts[i] = CurvePoint { x, y: x.powf(e).clamp(0.0, 1.0) };
        }
        c.n = samples as u8;
        c
    }

    pub fn len(&self) -> usize {
        (self.n as usize).clamp(2, MAX_POINTS)
    }

    pub fn is_empty(&self) -> bool {
        false
    }

    pub fn points(&self) -> &[CurvePoint] {
        &self.pts[..self.len()]
    }

    pub fn point(&self, i: usize) -> Option<CurvePoint> {
        self.points().get(i).copied()
    }

    /// True when the curve is the identity line `y = x` (two points, (0,0) and (1,1)).
    pub fn is_identity(&self) -> bool {
        let p = self.points();
        p.len() == 2 && p[0].y < 0.004 && p[1].y > 0.996 && p[0].x < 0.004 && p[1].x > 0.996
    }

    /// Clamp, sort by x, de-duplicate, pin both endpoints and cap at [`MAX_POINTS`].
    pub fn normalize(&mut self) {
        let n = (self.n as usize).min(MAX_POINTS).max(2);
        for i in 0..n {
            self.pts[i].x = self.pts[i].x.clamp(0.0, 1.0);
            self.pts[i].y = self.pts[i].y.clamp(0.0, 1.0);
        }
        // insertion sort (n <= 16, stable)
        for i in 1..n {
            let mut j = i;
            while j > 0 && self.pts[j - 1].x > self.pts[j].x {
                self.pts.swap(j - 1, j);
                j -= 1;
            }
        }
        // drop interior points that collapsed onto the same x
        let mut out: [CurvePoint; MAX_POINTS] = [CurvePoint { x: 0.0, y: 0.0 }; MAX_POINTS];
        let mut m = 0usize;
        for i in 0..n {
            let p = self.pts[i];
            if m > 0 && (p.x - out[m - 1].x).abs() < 1e-3 {
                if i == n - 1 {
                    // keep the right endpoint, drop the earlier twin
                    out[m - 1] = p;
                }
                continue;
            }
            out[m] = p;
            m += 1;
        }
        let mut count = m.min(MAX_POINTS);
        // pin endpoints
        if out[0].x > 1e-3 {
            if count + 1 <= MAX_POINTS {
                for k in (0..count).rev() {
                    out[k + 1] = out[k];
                }
                out[0] = CurvePoint { x: 0.0, y: out[1].y };
                count += 1;
            } else {
                out[0] = CurvePoint { x: 0.0, y: out[0].y };
            }
        } else {
            out[0].x = 0.0;
        }
        if out[count - 1].x < 1.0 - 1e-3 {
            if count + 1 <= MAX_POINTS {
                out[count] = CurvePoint { x: 1.0, y: out[count - 1].y };
                count += 1;
            } else {
                out[count - 1] = CurvePoint { x: 1.0, y: out[count - 1].y };
            }
        } else {
            out[count - 1].x = 1.0;
        }
        self.pts = out;
        self.n = count as u8;
    }

    /// Evaluate the curve at `x` (clamped to 0..1). Monotone cubic Hermite interpolation.
    pub fn eval(&self, x: f32) -> f32 {
        let p = self.points();
        let n = p.len();
        let x = if x.is_nan() { 0.0 } else { x.clamp(0.0, 1.0) };
        if x <= p[0].x {
            return p[0].y.clamp(0.0, 1.0);
        }
        if x >= p[n - 1].x {
            return p[n - 1].y.clamp(0.0, 1.0);
        }
        let mut i = 0;
        while i + 2 < n && x > p[i + 1].x {
            i += 1;
        }
        let p0 = p[i];
        let p1 = p[i + 1];
        let h = p1.x - p0.x;
        if h <= 1e-6 {
            return p1.y.clamp(0.0, 1.0);
        }
        let t = ((x - p0.x) / h).clamp(0.0, 1.0);
        let d = (p1.y - p0.y) / h;
        // secant slopes of the neighbouring spans
        let d_prev = if i == 0 { d } else { (p0.y - p[i - 1].y) / (p0.x - p[i - 1].x).max(1e-6) };
        let d_next = if i + 2 >= n { d } else { (p[i + 2].y - p1.y) / (p[i + 2].x - p1.x).max(1e-6) };
        // Fritsch–Carlson monotone tangents (clamped to 3× the local secant)
        let mut m0 = if i == 0 { d } else { (p1.y - p[i - 1].y) / (p1.x - p[i - 1].x).max(1e-6) };
        let mut m1 = if i + 2 >= n { d } else { (p[i + 2].y - p0.y) / (p[i + 2].x - p0.x).max(1e-6) };
        let lim = 3.0 * d.abs();
        if d.abs() < 1e-7 {
            m0 = 0.0;
            m1 = 0.0;
        } else {
            if d_prev * d <= 0.0 {
                m0 = 0.0;
            } else {
                m0 = m0.abs().min(lim) * d.signum();
            }
            if d_next * d <= 0.0 {
                m1 = 0.0;
            } else {
                m1 = m1.abs().min(lim) * d.signum();
            }
        }
        let t2 = t * t;
        let t3 = t2 * t;
        let h00 = 2.0 * t3 - 3.0 * t2 + 1.0;
        let h10 = t3 - 2.0 * t2 + t;
        let h01 = -2.0 * t3 + 3.0 * t2;
        let h11 = t3 - t2;
        let y = h00 * p0.y + h10 * h * m0 + h01 * p1.y + h11 * h * m1;
        y.clamp(0.0, 1.0)
    }

    /// Insert a point at `(x, y)` (or move the existing point when one is already within 2% of
    /// `x`). Returns the index of the new / moved point, or `None` when the curve is full.
    pub fn add_point(&mut self, x: f32, y: f32) -> Option<usize> {
        let x = x.clamp(0.0, 1.0);
        let y = y.clamp(0.0, 1.0);
        let n = self.len();
        // existing point very close in x → move it instead of stacking
        for i in 0..n {
            if (self.pts[i].x - x).abs() < 0.02 {
                self.pts[i].y = y;
                if i != 0 && i != n - 1 {
                    self.pts[i].x = x;
                }
                return Some(i);
            }
        }
        if n >= MAX_POINTS {
            return None;
        }
        // insertion index
        let mut at = n;
        for i in 0..n {
            if self.pts[i].x > x {
                at = i;
                break;
            }
        }
        for k in (at..n).rev() {
            self.pts[k + 1] = self.pts[k];
        }
        self.pts[at] = CurvePoint { x, y };
        self.n = (n + 1) as u8;
        Some(at)
    }

    /// Delete point `i`; the two endpoints cannot be removed.
    pub fn remove_point(&mut self, i: usize) -> bool {
        let n = self.len();
        if i == 0 || i + 1 >= n {
            return false;
        }
        for k in i..n - 1 {
            self.pts[k] = self.pts[k + 1];
        }
        self.n = (n - 1) as u8;
        true
    }

    /// Move point `i` without re-sorting: `x` stays strictly between its neighbours (endpoints
    /// keep x = 0 / 1), `y` is clamped to 0..1.
    pub fn set_point(&mut self, i: usize, x: f32, y: f32) {
        let n = self.len();
        if i >= n {
            return;
        }
        let lo = if i == 0 { 0.0 } else { self.pts[i - 1].x + 0.005 };
        let hi = if i + 1 >= n { 1.0 } else { self.pts[i + 1].x - 0.005 };
        let nx = if i == 0 {
            0.0
        } else if i + 1 >= n {
            1.0
        } else if hi > lo {
            x.clamp(lo, hi)
        } else {
            self.pts[i].x
        };
        self.pts[i].x = nx;
        self.pts[i].y = y.clamp(0.0, 1.0);
    }

    pub fn reset_linear(&mut self) {
        *self = Self::linear();
    }
}

/// The latest pen / stroke state sampled once per dab and fed to every [`DynChannel`].
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct DynInputs {
    /// Raw pen pressure 0..1 (before any curve).
    pub pressure: f32,
    /// Pen tilt as 0 = 水平 .. 1 = 垂直 (CSP's 倾斜 graph runs 水平 → 垂直).
    pub tilt: f32,
    /// Stroke speed 0 = 静止 .. 1 = 高速.
    pub speed: f32,
}

impl DynInputs {
    /// Mouse / no-input defaults: full pressure, upright pen, resting speed.
    pub const NEUTRAL: Self = Self { pressure: 1.0, tilt: 1.0, speed: 0.0 };

    pub fn input(&self, src: usize) -> f32 {
        match src {
            SRC_PRESSURE => self.pressure,
            SRC_TILT => self.tilt,
            SRC_SPEED => self.speed,
            _ => 0.5,
        }
    }
}

/// One parameter's control sources (CSP 控制源设置 dialog contents).
#[derive(Clone, Copy, Debug, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct DynChannel {
    /// Per-source enable check box.
    pub on: [bool; SRC_COUNT],
    /// Output floor (最小值, 0..1).
    pub min: [f32; SRC_COUNT],
    /// Output ceiling (最大值, up to [`SRC_MAX_LIMIT`]; fixed to 1 for 笔压 / 随机).
    pub max: [f32; SRC_COUNT],
    /// Response curve per source (evaluated on the 0..1 source input).
    pub curve: [Curve; SRC_COUNT],
}

impl Default for DynChannel {
    fn default() -> Self {
        Self {
            on: [false; SRC_COUNT],
            min: [0.0; SRC_COUNT],
            max: [1.0; SRC_COUNT],
            curve: std::array::from_fn(|_| Curve::linear()),
        }
    }
}

impl DynChannel {
    pub fn any_on(&self) -> bool {
        self.on.iter().any(|&b| b)
    }

    pub fn enabled_count(&self) -> usize {
        self.on.iter().filter(|&&b| b).count()
    }

    pub fn normalize(&mut self) {
        for s in 0..SRC_COUNT {
            self.min[s] = self.min[s].clamp(0.0, 1.0);
            self.max[s] = self.max[s].clamp(0.0, SRC_MAX_LIMIT[s]);
            if !SRC_HAS_MAX[s] {
                self.max[s] = 1.0;
            }
            self.curve[s].normalize();
        }
    }

    /// Output of a single source: `min + (max - min) * curve(input)`.
    pub fn source_value(&self, src: usize, input: f32) -> f32 {
        let c = self.curve[src].eval(input.clamp(0.0, 1.0));
        (self.min[src] + (self.max[src] - self.min[src]) * c).max(0.0)
    }

    /// Combined multiplier for one dab. Enabled sources multiply (CSP behaviour).
    pub fn factor(&self, inp: &DynInputs) -> f32 {
        let mut f = 1.0f32;
        for s in 0..SRC_COUNT {
            if self.on[s] {
                f *= self.source_value(s, inp.input(s));
            }
        }
        f
    }

    /// Like [`Self::factor`] but draws the 随机 sample lazily — only when 随机 is enabled, so
    /// brushes that do not use it keep the exact legacy random sequence.
    pub fn factor_with(&self, inp: &DynInputs, mut rand: impl FnMut() -> f32) -> f32 {
        let mut f = 1.0f32;
        for s in 0..SRC_COUNT {
            if !self.on[s] {
                continue;
            }
            let v = if s == SRC_RANDOM { rand().clamp(0.0, 1.0) } else { inp.input(s) };
            f *= self.source_value(s, v);
        }
        f
    }

    /// A stable "signature" of the enabled sources for UI glyphs (bit mask of `on`).
    pub fn mask(&self) -> u8 {
        let mut m = 0u8;
        for s in 0..SRC_COUNT {
            if self.on[s] {
                m |= 1 << s;
            }
        }
        m
    }
}

// ---- brush channels ----

pub const CH_SIZE: usize = 0;
pub const CH_OPACITY: usize = 1;
pub const CH_DENSITY: usize = 2;
pub const CH_SCATTER: usize = 3;
pub const CH_ANGLE: usize = 4;
pub const CH_MIX: usize = 5;
pub const CH_COUNT: usize = 6;

pub const CH_NAMES: [&str; CH_COUNT] = ["笔刷尺寸", "不透明度", "笔刷浓度", "散布", "笔尖角度", "混色"];

/// The description line shown under the dialog title (CSP wording style).
pub const CH_DESC: [&str; CH_COUNT] = [
    "进行与工具的大小（笔画粗细）有关的设置。",
    "进行与笔刷不透明度（每个落点的覆盖浓度）有关的设置。",
    "进行与笔刷浓度（每个落点的颜料量）有关的设置。",
    "进行与落点散布（偏离笔画路径的距离）有关的设置。",
    "进行与笔尖旋转角度有关的设置（输出 50% = 不旋转，0% = -180°，100% = +180°）。",
    "进行与混色（与画布底色混合的比例）有关的设置。",
];

/// All control-source channels of one brush (`BrushParams::dyns`).
#[derive(Clone, Copy, Debug, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct BrushDynamics {
    pub size: DynChannel,
    pub opacity: DynChannel,
    pub density: DynChannel,
    pub scatter: DynChannel,
    pub angle: DynChannel,
    pub mix: DynChannel,
}

impl Default for BrushDynamics {
    fn default() -> Self {
        Self {
            size: DynChannel::default(),
            opacity: DynChannel::default(),
            density: DynChannel::default(),
            scatter: DynChannel::default(),
            angle: DynChannel::default(),
            mix: DynChannel::default(),
        }
    }
}

impl BrushDynamics {
    pub fn channel(&self, ch: usize) -> &DynChannel {
        match ch {
            CH_SIZE => &self.size,
            CH_OPACITY => &self.opacity,
            CH_DENSITY => &self.density,
            CH_SCATTER => &self.scatter,
            CH_ANGLE => &self.angle,
            _ => &self.mix,
        }
    }

    pub fn channel_mut(&mut self, ch: usize) -> &mut DynChannel {
        match ch {
            CH_SIZE => &mut self.size,
            CH_OPACITY => &mut self.opacity,
            CH_DENSITY => &mut self.density,
            CH_SCATTER => &mut self.scatter,
            CH_ANGLE => &mut self.angle,
            _ => &mut self.mix,
        }
    }

    pub fn normalize(&mut self) {
        for ch in 0..CH_COUNT {
            self.channel_mut(ch).normalize();
        }
    }

    /// True when at least one channel has a bound source (the engine then stops using the
    /// legacy single-field pressure / speed formulas for that channel).
    pub fn any_active(&self) -> bool {
        (0..CH_COUNT).any(|ch| self.channel(ch).any_on())
    }

    pub fn active_channels(&self) -> usize {
        (0..CH_COUNT).filter(|ch| self.channel(*ch).any_on()).count()
    }

    /// Equivalent dynamics for the legacy per-brush fields. Shown in the 控制源设置 dialog when
    /// a brush has not been edited there yet, and written back verbatim on 确定 — the formulas
    /// match `one_dab`'s legacy branch exactly:
    ///
    /// * size ← 笔压 (min = effective minimum diameter, curve = `x^pressure_curve`)
    /// * size ← 速度 (min = 1 − 0.6·speed_size, curve 静止=100% → 高速=0%)
    /// * opacity ← 笔压 (min = effective minimum opacity, curve = `x^pressure_curve`)
    /// * opacity ← 速度 (min = 1 − 0.7·speed_opacity, curve 静止=100% → 高速=0%)
    pub fn from_legacy(
        size_min: f32,
        alpha_min: f32,
        pressure_curve: f32,
        speed_size: f32,
        speed_opacity: f32,
    ) -> Self {
        let mut d = Self::default();
        let smin = size_min.clamp(0.02, 1.0);
        if smin < 0.999 {
            d.size.on[SRC_PRESSURE] = true;
            d.size.min[SRC_PRESSURE] = smin;
            d.size.max[SRC_PRESSURE] = 1.0;
            d.size.curve[SRC_PRESSURE] = Curve::from_power(pressure_curve);
        }
        let ss = speed_size.clamp(0.0, 1.0);
        if ss > 0.005 {
            d.size.on[SRC_SPEED] = true;
            d.size.min[SRC_SPEED] = (1.0 - 0.6 * ss).clamp(0.0, 1.0);
            d.size.max[SRC_SPEED] = 1.0;
            d.size.curve[SRC_SPEED] = Curve::line(1.0, 0.0);
        }
        let amin = alpha_min.clamp(0.02, 1.0);
        if amin < 0.999 {
            d.opacity.on[SRC_PRESSURE] = true;
            d.opacity.min[SRC_PRESSURE] = amin;
            d.opacity.max[SRC_PRESSURE] = 1.0;
            d.opacity.curve[SRC_PRESSURE] = Curve::from_power(pressure_curve);
        }
        let so = speed_opacity.clamp(0.0, 1.0);
        if so > 0.005 {
            d.opacity.on[SRC_SPEED] = true;
            d.opacity.min[SRC_SPEED] = (1.0 - 0.7 * so).clamp(0.0, 1.0);
            d.opacity.max[SRC_SPEED] = 1.0;
            d.opacity.curve[SRC_SPEED] = Curve::line(1.0, 0.0);
        }
        d
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn close(a: f32, b: f32, tol: f32) -> bool {
        (a - b).abs() <= tol
    }

    #[test]
    fn curve_linear_and_power_sampling() {
        let l = Curve::linear();
        assert!(l.is_identity());
        for i in 0..=10 {
            let x = i as f32 / 10.0;
            assert!(close(l.eval(x), x, 1e-4), "linear at {x}: {}", l.eval(x));
        }
        // x^2 sampled at 9 points: exact at the samples, close in between
        let sq = Curve::from_power(2.0);
        assert!(close(sq.eval(0.5), 0.25, 0.012));
        assert!(close(sq.eval(0.25), 0.0625, 0.008));
        assert!(close(sq.eval(1.0), 1.0, 1e-4));
        // x^0.5: concave — light pressure produces a large output
        let sqr = Curve::from_power(0.5);
        assert!(close(sqr.eval(0.25), 0.5, 0.02));
        assert!(sqr.eval(0.2) > 0.4);
        // points are clamped to 0..1
        assert_eq!(Curve::from_power(99.0).eval(0.5).is_finite(), true);
        assert!(Curve::from_power(0.0).eval(0.5) > 0.0);
    }

    #[test]
    fn curve_add_drag_delete_and_cap() {
        let mut c = Curve::linear();
        let i = c.add_point(0.5, 0.9).unwrap();
        assert_eq!(i, 1);
        assert_eq!(c.len(), 3);
        assert!(close(c.eval(0.5), 0.9, 1e-3));
        // cannot drag past the neighbour / endpoints keep x pinned
        c.set_point(1, 0.0, 0.7);
        assert!(c.point(1).unwrap().x > 0.0);
        c.set_point(0, 0.4, 0.2);
        assert_eq!(c.point(0).unwrap().x, 0.0);
        assert!(close(c.point(0).unwrap().y, 0.2, 1e-6));
        // endpoints cannot be removed, interior points can
        assert!(!c.remove_point(0));
        assert!(!c.remove_point(c.len() - 1));
        assert!(c.remove_point(1));
        assert_eq!(c.len(), 2);
        // cap at 16 points
        let mut many = Curve::linear();
        for k in 1..40 {
            let x = k as f32 / 40.0;
            let _ = many.add_point(x, x);
        }
        assert!(many.len() <= MAX_POINTS);
        // curve stays monotone (no overshoot) between (0,0),(0.5,0.5),(1,1)
        let mut mono = Curve::linear();
        mono.add_point(0.5, 0.5).unwrap();
        let mut prev = 0.0;
        for i in 0..=100 {
            let y = mono.eval(i as f32 / 100.0);
            assert!(y + 1e-4 >= prev, "not monotone at {i}: {y} < {prev}");
            prev = y;
        }
    }

    #[test]
    fn channel_min_max_and_product() {
        let mut c = DynChannel::default();
        c.on[SRC_PRESSURE] = true;
        c.min[SRC_PRESSURE] = 0.3;
        let inp0 = DynInputs { pressure: 0.0, ..DynInputs::NEUTRAL };
        let inp1 = DynInputs { pressure: 1.0, ..DynInputs::NEUTRAL };
        assert!(close(c.factor(&inp0), 0.3, 1e-5));
        assert!(close(c.factor(&inp1), 1.0, 1e-5));
        // speed keeps the straight 0..1 curve; two sources multiply
        c.on[SRC_SPEED] = true;
        c.min[SRC_SPEED] = 0.5;
        c.max[SRC_SPEED] = 1.0;
        c.curve[SRC_SPEED] = Curve::line(1.0, 0.0);
        let inp = DynInputs { pressure: 1.0, tilt: 1.0, speed: 1.0 };
        assert!(close(c.factor(&inp), 0.5, 1e-5));
        let inp = DynInputs { pressure: 0.0, tilt: 1.0, speed: 0.0 };
        assert!(close(c.factor(&inp), 0.3 * 1.0, 1e-5));
        // tilt max can exceed 100%: horizontal pen doubles the size
        let mut t = DynChannel::default();
        t.on[SRC_TILT] = true;
        t.min[SRC_TILT] = 1.0;
        t.max[SRC_TILT] = 2.0;
        t.curve[SRC_TILT] = Curve::line(1.0, 0.0);
        assert!(close(t.factor(&DynInputs { tilt: 0.0, ..DynInputs::NEUTRAL }), 2.0, 1e-5));
        assert!(close(t.factor(&DynInputs { tilt: 1.0, ..DynInputs::NEUTRAL }), 1.0, 1e-5));
        // normalisation keeps 笔压 max at 100%
        let mut z = DynChannel::default();
        z.max[SRC_PRESSURE] = 1.8;
        z.max[SRC_TILT] = 9.0;
        z.normalize();
        assert_eq!(z.max[SRC_PRESSURE], 1.0);
        assert_eq!(z.max[SRC_TILT], 2.0);
    }

    #[test]
    fn random_source_is_lazy_and_called_only_when_enabled() {
        let plain = DynChannel::default();
        let inp = DynInputs::NEUTRAL;
        let mut calls = 0;
        let f = plain.factor_with(&inp, || {
            calls += 1;
            0.5
        });
        assert_eq!(f, 1.0);
        assert_eq!(calls, 0);
        let mut r = DynChannel::default();
        r.on[SRC_RANDOM] = true;
        r.min[SRC_RANDOM] = 0.4;
        let f = r.factor_with(&inp, || {
            calls += 1;
            0.5
        });
        assert_eq!(calls, 1);
        assert!(close(f, 0.7, 1e-5));
    }

    #[test]
    fn from_legacy_matches_engine_formulas() {
        // legacy: size_scale = (smin + (1-smin)*p^e) * (1 - 0.6*ss*speed)
        let cases = [(0.2f32, 0.35f32, 1.6f32, 0.5f32, 0.4f32), (0.6, 1.0, 0.5, 0.0, 0.0), (1.0, 1.0, 1.0, 0.0, 0.0)];
        for (smin, amin, exp, ss, so) in cases {
            let d = BrushDynamics::from_legacy(smin, amin, exp, ss, so);
            for p in [0.0f32, 0.2, 0.5, 1.0] {
                for sp in [0.0f32, 0.5, 1.0] {
                    let inp = DynInputs { pressure: p, tilt: 1.0, speed: sp };
                    let legacy_size = (smin + (1.0 - smin) * p.powf(exp)) * (1.0 - 0.6 * ss * sp);
                    let legacy_alpha = (amin + (1.0 - amin) * p.powf(exp)) * (1.0 - 0.7 * so * sp);
                    assert!(
                        close(d.size.factor(&inp), legacy_size, 0.02),
                        "size p={p} sp={sp}: {} vs {legacy_size}",
                        d.size.factor(&inp)
                    );
                    assert!(
                        close(d.opacity.factor(&inp), legacy_alpha, 0.02),
                        "alpha p={p} sp={sp}: {} vs {legacy_alpha}",
                        d.opacity.factor(&inp)
                    );
                }
            }
        }
        // fully opaque, no speed → nothing bound (engine keeps the legacy path)
        let none = BrushDynamics::from_legacy(1.0, 1.0, 1.0, 0.0, 0.0);
        assert!(!none.any_active());
    }

    #[test]
    fn dynamics_serde_roundtrip_and_clamp() {
        let mut d = BrushDynamics::default();
        d.size.on[SRC_PRESSURE] = true;
        d.size.min[SRC_PRESSURE] = 0.25;
        d.size.curve[SRC_PRESSURE].add_point(0.4, 0.8).unwrap();
        d.scatter.on[SRC_TILT] = true;
        d.scatter.max[SRC_TILT] = 2.0;
        d.angle.on[SRC_RANDOM] = true;
        d.angle.min[SRC_RANDOM] = 0.2;
        d.normalize();
        let text = serde_json::to_string(&d).unwrap();
        let back: BrushDynamics = serde_json::from_str(&text).unwrap();
        assert_eq!(d, back);
        // missing fields fall back to defaults (older saved data)
        let partial: BrushDynamics =
            serde_json::from_str("{\"size\":{\"on\":[true,false,false,false]},\"opacity\":{\"min\":[0.4,0.0,0.0,0.0]}}").unwrap();
        assert!(partial.size.on[SRC_PRESSURE]);
        assert!(!partial.opacity.any_on());
        assert_eq!(partial.opacity.min[SRC_PRESSURE], 0.4);
        assert_eq!(partial.scatter, DynChannel::default());
        // oversize values are clamped on normalize
        let mut wild = d;
        wild.size.min[SRC_PRESSURE] = 9.0;
        wild.size.max[SRC_TILT] = 99.0;
        wild.normalize();
        assert_eq!(wild.size.min[SRC_PRESSURE], 1.0);
        assert_eq!(wild.size.max[SRC_TILT], 2.0);
    }
}
