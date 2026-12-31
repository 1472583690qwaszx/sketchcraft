//! On-canvas guides (Ruler / Ellipse): freehand strokes snap to the guide outline.
//!
//! These are session-only overlays like in the original app (`R` toggles the Ruler,
//! `E` toggles the Ellipse guide; both are also reachable from the expanded Puck ring).

/// A straight-edge ruler: centre, direction angle (radians, screen/document space) and length.
#[derive(Clone, Copy, Debug)]
pub struct RulerGuide {
    pub cx: f32,
    pub cy: f32,
    pub angle: f32,
    pub len: f32,
}

impl RulerGuide {
    /// Document-space end points of the ruler.
    pub fn endpoints(&self) -> ((f32, f32), (f32, f32)) {
        let (s, c) = self.angle.sin_cos();
        let hx = c * self.len * 0.5;
        let hy = s * self.len * 0.5;
        ((self.cx - hx, self.cy - hy), (self.cx + hx, self.cy + hy))
    }

    /// Project a document point onto the ruler's infinite line, clamped to the document.
    pub fn constrain(&self, x: f32, y: f32, w: usize, h: usize) -> (f32, f32) {
        let (s, c) = self.angle.sin_cos();
        let dx = x - self.cx;
        let dy = y - self.cy;
        let t = dx * c + dy * s;
        let px = self.cx + c * t;
        let py = self.cy + s * t;
        (
            px.clamp(0.0, (w as f32 - 0.001).max(0.0)),
            py.clamp(0.0, (h as f32 - 0.001).max(0.0)),
        )
    }
}

/// An ellipse guide: centre, radii and rotation angle (radians).
#[derive(Clone, Copy, Debug)]
pub struct EllipseGuide {
    pub cx: f32,
    pub cy: f32,
    pub rx: f32,
    pub ry: f32,
    pub angle: f32,
}

impl EllipseGuide {
    /// Point on the ellipse outline for parameter `t` (radians).
    pub fn point_at(&self, t: f32) -> (f32, f32) {
        let (s, c) = self.angle.sin_cos();
        let lx = self.rx * t.cos();
        let ly = self.ry * t.sin();
        (self.cx + lx * c - ly * s, self.cy + lx * s + ly * c)
    }

    /// Snap a document point to the nearest point on the ellipse outline, clamped to the document.
    pub fn constrain(&self, x: f32, y: f32, w: usize, h: usize) -> (f32, f32) {
        let (s, c) = self.angle.sin_cos();
        let dx = x - self.cx;
        let dy = y - self.cy;
        let lx = dx * c + dy * s;
        let ly = -dx * s + dy * c;
        let t = (ly / self.ry.max(1.0)).atan2(lx / self.rx.max(1.0));
        let (px, py) = self.point_at(t);
        (
            px.clamp(0.0, (w as f32 - 0.001).max(0.0)),
            py.clamp(0.0, (h as f32 - 0.001).max(0.0)),
        )
    }
}
