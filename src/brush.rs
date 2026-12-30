//! Stamp-based brush engine (parameter model mirrors the studied brush fields:
//! size/opacity/flow/hardness/spacing, roundness+angle, jitter, grain, scatter, erase, smudge).

use crate::doc::Layer;

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum DabBlend {
    Paint,
    Erase,
    Smudge,
}

#[derive(Clone, Copy, Debug)]
pub struct BrushParams {
    /// Stamp diameter in canvas pixels.
    pub size: f32,
    pub opacity: f32,
    pub flow: f32,
    pub hardness: f32,
    /// Spacing as a fraction of the diameter.
    pub spacing: f32,
    /// Aspect ratio of the stamp (1 = round).
    pub roundness: f32,
    /// Stamp rotation in degrees.
    pub angle: f32,
    pub size_jitter: f32,
    pub flow_jitter: f32,
    pub angle_jitter: f32,
    /// Procedural paper grain strength.
    pub grain: f32,
    pub grain_scale: f32,
    /// Random position scatter (spray / stipple).
    pub scatter: f32,
    pub blend: DabBlend,
    /// Smudge carry strength for the Smudge tool.
    pub smear: f32,
}

impl Default for BrushParams {
    fn default() -> Self {
        Self {
            size: 14.0,
            opacity: 1.0,
            flow: 0.9,
            hardness: 0.8,
            spacing: 0.12,
            roundness: 1.0,
            angle: 0.0,
            size_jitter: 0.0,
            flow_jitter: 0.0,
            angle_jitter: 0.0,
            grain: 0.0,
            grain_scale: 1.6,
            scatter: 0.0,
            blend: DabBlend::Paint,
            smear: 0.0,
        }
    }
}

impl BrushParams {
    pub fn clamped(mut self) -> Self {
        self.size = self.size.clamp(1.0, 800.0);
        self.opacity = self.opacity.clamp(0.0, 1.0);
        self.flow = self.flow.clamp(0.01, 1.0);
        self.hardness = self.hardness.clamp(0.0, 1.0);
        self.spacing = self.spacing.clamp(0.02, 1.0);
        self.roundness = self.roundness.clamp(0.08, 1.0);
        self.size_jitter = self.size_jitter.clamp(0.0, 1.0);
        self.flow_jitter = self.flow_jitter.clamp(0.0, 1.0);
        self.angle_jitter = self.angle_jitter.clamp(0.0, 1.0);
        self.grain = self.grain.clamp(0.0, 1.0);
        self.grain_scale = self.grain_scale.clamp(0.4, 8.0);
        self.scatter = self.scatter.clamp(0.0, 1.0);
        self.smear = self.smear.clamp(0.0, 1.0);
        self
    }
}

#[derive(Clone, Debug)]
pub struct BrushPreset {
    pub name: String,
    pub group: &'static str,
    pub params: BrushParams,
    pub builtin: bool,
}

impl BrushPreset {
    pub fn new(name: &str, group: &'static str, params: BrushParams) -> Self {
        Self {
            name: name.to_string(),
            group,
            params: params.clamped(),
            builtin: true,
        }
    }
}

fn p(name: &str, group: &'static str, params: BrushParams) -> BrushPreset {
    BrushPreset::new(name, group, params)
}

/// The built-in library (30+ presets across pencils, markers, inks, paint, dry media, erasers, smudge).
pub fn default_presets() -> Vec<BrushPreset> {
    let d = BrushParams::default;
    vec![
        // Pencils
        p("Pencil", "Pencils", BrushParams { size: 4.0, flow: 0.22, hardness: 0.3, grain: 0.55, spacing: 0.12, ..d() }),
        p("2B Pencil", "Pencils", BrushParams { size: 7.0, flow: 0.3, hardness: 0.25, grain: 0.6, spacing: 0.12, ..d() }),
        p("6B Pencil", "Pencils", BrushParams { size: 12.0, flow: 0.38, hardness: 0.22, grain: 0.7, spacing: 0.14, ..d() }),
        p("Mechanical Pencil", "Pencils", BrushParams { size: 2.4, flow: 0.55, hardness: 0.78, grain: 0.22, spacing: 0.1, ..d() }),
        p("Colored Pencil", "Pencils", BrushParams { size: 6.0, flow: 0.4, hardness: 0.45, grain: 0.8, spacing: 0.12, ..d() }),
        // Markers
        p("Marker", "Markers", BrushParams { size: 18.0, flow: 0.65, hardness: 0.92, roundness: 0.35, angle: 45.0, spacing: 0.1, ..d() }),
        p("Copic Broad", "Markers", BrushParams { size: 24.0, flow: 0.55, hardness: 0.95, roundness: 0.28, angle: 40.0, spacing: 0.08, ..d() }),
        p("Copic Fine", "Markers", BrushParams { size: 5.0, flow: 0.8, hardness: 0.92, spacing: 0.12, ..d() }),
        p("Highlighter", "Markers", BrushParams { size: 26.0, flow: 0.32, hardness: 0.85, roundness: 0.3, angle: 45.0, spacing: 0.1, ..d() }),
        p("Chisel Tip", "Markers", BrushParams { size: 30.0, flow: 0.72, hardness: 0.9, roundness: 0.22, angle: 55.0, spacing: 0.08, ..d() }),
        // Inks
        p("Ink Pen", "Inks", BrushParams { size: 3.2, flow: 0.95, hardness: 0.96, spacing: 0.1, ..d() }),
        p("Fineliner", "Inks", BrushParams { size: 2.0, flow: 1.0, hardness: 0.98, spacing: 0.08, ..d() }),
        p("Brush Pen", "Inks", BrushParams { size: 14.0, flow: 0.7, hardness: 0.55, roundness: 0.55, spacing: 0.1, ..d() }),
        p("Calligraphy", "Inks", BrushParams { size: 16.0, flow: 0.85, hardness: 0.9, roundness: 0.18, angle: 35.0, spacing: 0.08, ..d() }),
        p("Sumi Ink", "Inks", BrushParams { size: 22.0, flow: 0.45, hardness: 0.35, grain: 0.25, spacing: 0.1, ..d() }),
        // Paint
        p("Soft Round", "Paint", BrushParams { size: 28.0, flow: 0.55, hardness: 0.15, spacing: 0.12, ..d() }),
        p("Hard Round", "Paint", BrushParams { size: 14.0, flow: 0.9, hardness: 0.9, spacing: 0.1, ..d() }),
        p("Airbrush", "Paint", BrushParams { size: 48.0, flow: 0.07, hardness: 0.02, spacing: 0.08, ..d() }),
        p("Fine Airbrush", "Paint", BrushParams { size: 22.0, flow: 0.12, hardness: 0.05, spacing: 0.08, ..d() }),
        p("Spray", "Paint", BrushParams { size: 36.0, flow: 0.25, hardness: 0.3, grain: 0.15, scatter: 0.6, spacing: 0.05, ..d() }),
        p("Paint Brush", "Paint", BrushParams { size: 22.0, flow: 0.7, hardness: 0.5, grain: 0.12, spacing: 0.12, ..d() }),
        p("Acrylic", "Paint", BrushParams { size: 26.0, flow: 0.8, hardness: 0.7, grain: 0.15, spacing: 0.1, ..d() }),
        p("Oil Paint", "Paint", BrushParams { size: 32.0, flow: 0.65, hardness: 0.4, grain: 0.2, spacing: 0.14, ..d() }),
        p("Watercolor", "Paint", BrushParams { size: 56.0, flow: 0.18, hardness: 0.05, grain: 0.3, grain_scale: 3.0, spacing: 0.1, ..d() }),
        p("Gouache", "Paint", BrushParams { size: 30.0, flow: 0.7, hardness: 0.6, grain: 0.08, spacing: 0.12, ..d() }),
        // Dry media
        p("Charcoal", "Dry", BrushParams { size: 20.0, flow: 0.35, hardness: 0.28, grain: 0.85, grain_scale: 1.2, spacing: 0.14, ..d() }),
        p("Chalk", "Dry", BrushParams { size: 16.0, flow: 0.55, hardness: 0.5, grain: 0.75, spacing: 0.12, ..d() }),
        p("Sponge", "Dry", BrushParams { size: 30.0, flow: 0.35, hardness: 0.55, grain: 0.9, grain_scale: 1.8, scatter: 0.4, spacing: 0.1, ..d() }),
        p("Bristle", "Dry", BrushParams { size: 20.0, flow: 0.5, hardness: 0.45, grain: 0.65, roundness: 0.5, spacing: 0.12, ..d() }),
        p("Stipple", "Dry", BrushParams { size: 8.0, flow: 0.6, hardness: 0.8, grain: 0.5, scatter: 0.9, spacing: 0.35, ..d() }),
        // Erasers
        p("Eraser", "Erasers", BrushParams { size: 20.0, flow: 0.9, hardness: 0.8, spacing: 0.12, blend: DabBlend::Erase, ..d() }),
        p("Soft Eraser", "Erasers", BrushParams { size: 40.0, flow: 0.5, hardness: 0.08, spacing: 0.1, blend: DabBlend::Erase, ..d() }),
        p("Hard Eraser", "Erasers", BrushParams { size: 8.0, flow: 1.0, hardness: 0.98, spacing: 0.08, blend: DabBlend::Erase, ..d() }),
        // Smudge
        p("Smudge", "Smudge", BrushParams { size: 30.0, flow: 0.65, hardness: 0.35, spacing: 0.06, blend: DabBlend::Smudge, smear: 0.7, ..d() }),
        p("Blender", "Smudge", BrushParams { size: 40.0, flow: 0.4, hardness: 0.15, spacing: 0.06, blend: DabBlend::Smudge, smear: 0.5, ..d() }),
    ]
}

pub fn preset_groups() -> Vec<&'static str> {
    vec!["Pencils", "Markers", "Inks", "Paint", "Dry", "Erasers", "Smudge"]
}

/// Tiny deterministic RNG (xorshift64*).
pub struct Rng(u64);

impl Rng {
    pub fn new(seed: u64) -> Self {
        Self(seed | 1)
    }
    pub fn next_u32(&mut self) -> u32 {
        let mut x = self.0;
        x ^= x >> 12;
        x ^= x << 25;
        x ^= x >> 27;
        self.0 = x;
        (x.wrapping_mul(0x2545F4914F6CDD1D) >> 32) as u32
    }
    pub fn f32(&mut self) -> f32 {
        (self.next_u32() >> 8) as f32 / 16777216.0
    }
}

/// Procedural paper grain (per-pixel speckle + a slower octave).
#[inline]
fn hash2(x: i32, y: i32, seed: u32) -> f32 {
    let mut h = (x as u32).wrapping_mul(374761393) ^ (y as u32).wrapping_mul(668265263) ^ seed;
    h = (h ^ (h >> 13)).wrapping_mul(1274126177);
    h ^= h >> 16;
    (h & 0xFFFF) as f32 / 65535.0
}

#[inline]
fn grain_at(x: i32, y: i32, scale: f32) -> f32 {
    let fine = hash2(x, y, 0x9E37);
    let sx = (x as f32 / scale.max(0.5)).floor() as i32;
    let sy = (y as f32 / scale.max(0.5)).floor() as i32;
    let block = hash2(sx, sy, 0x51ED);
    (fine * 0.65 + block * 0.35).clamp(0.0, 1.0)
}

pub struct DabCtx<'a> {
    pub w: usize,
    pub h: usize,
    pub selection: Option<&'a [u8]>,
    pub symmetry: bool,
}

impl<'a> DabCtx<'a> {
    #[inline]
    fn allowed(&self, x: usize, y: usize) -> bool {
        match self.selection {
            Some(m) => m.get(y * self.w + x).map_or(false, |v| *v > 127),
            None => true,
        }
    }
}

type BBox = (usize, usize, usize, usize);

fn union(b: &mut Option<BBox>, n: BBox) {
    match b {
        None => *b = Some(n),
        Some(o) => {
            o.0 = o.0.min(n.0);
            o.1 = o.1.min(n.1);
            o.2 = o.2.max(n.2);
            o.3 = o.3.max(n.3);
        }
    }
}

/// One dab of paint or erase at (cx, cy) in canvas pixels.
fn single_dab(
    layer: &mut Layer,
    ctx: &DabCtx,
    cx: f32,
    cy: f32,
    radius: f32,
    rgb: [f32; 3],
    params: &BrushParams,
    alpha: f32,
    angle_rad: f32,
    seed: u32,
) -> Option<BBox> {
    let w = ctx.w;
    let h = ctx.h;
    let aspect = params.roundness.max(0.05);
    let r = radius.max(0.35);
    let reach = r + 1.0;
    let x0 = ((cx - reach).floor() as i64).max(0) as usize;
    let y0 = ((cy - reach).floor() as i64).max(0) as usize;
    let x1 = ((cx + reach).ceil() as i64).min(w as i64).max(0) as usize;
    let y1 = ((cy + reach).ceil() as i64).min(h as i64).max(0) as usize;
    if x0 >= x1 || y0 >= y1 {
        return None;
    }
    let (sin_a, cos_a) = angle_rad.sin_cos();
    let hd = params.hardness.clamp(0.0, 1.0);
    let grain = params.grain;
    let gscale = params.grain_scale;
    let erase = params.blend == DabBlend::Erase;
    let px = &mut layer.px;
    let mut touched: Option<BBox> = None;

    for y in y0..y1 {
        for x in x0..x1 {
            if !ctx.allowed(x, y) {
                continue;
            }
            let dx = x as f32 + 0.5 - cx;
            let dy = y as f32 + 0.5 - cy;
            // rotate into stamp space (ellipse with roundness along x)
            let rx = dx * cos_a + dy * sin_a;
            let ry = -dx * sin_a + dy * cos_a;
            let d = ((rx * rx + (ry / aspect) * (ry / aspect)) / (r * r)).sqrt();
            if d > 1.0 {
                continue;
            }
            let mut cov = if hd >= 0.995 {
                1.0
            } else {
                let t = ((1.0 - d) / (1.0 - hd)).clamp(0.0, 1.0);
                t * t * (3.0 - 2.0 * t)
            };
            if grain > 0.0 {
                let g = grain_at(x as i32, y as i32, gscale);
                cov *= 1.0 - grain * g;
            }
            let a = cov * alpha;
            if a <= 0.0005 {
                continue;
            }
            let i = (y * w + x) * 4;
            if erase {
                let da = px[i + 3] as f32 / 255.0;
                let na = da * (1.0 - a);
                let na8 = (na.clamp(0.0, 1.0) * 255.0 + 0.5) as u8;
                if na8 != px[i + 3] {
                    px[i + 3] = na8;
                    union(&mut touched, (x, y, x + 1, y + 1));
                }
            } else {
                let da = px[i + 3] as f32 / 255.0;
                let dr = px[i] as f32 / 255.0;
                let dg = px[i + 1] as f32 / 255.0;
                let db = px[i + 2] as f32 / 255.0;
                let out_a = a + da * (1.0 - a);
                if out_a <= 0.0 {
                    continue;
                }
                let rr = ((rgb[0] * a + dr * da * (1.0 - a)) / out_a).clamp(0.0, 1.0);
                let gg = ((rgb[1] * a + dg * da * (1.0 - a)) / out_a).clamp(0.0, 1.0);
                let bb = ((rgb[2] * a + db * da * (1.0 - a)) / out_a).clamp(0.0, 1.0);
                let nr = (rr * 255.0 + 0.5) as u8;
                let ng = (gg * 255.0 + 0.5) as u8;
                let nb = (bb * 255.0 + 0.5) as u8;
                let na = (out_a.clamp(0.0, 1.0) * 255.0 + 0.5) as u8;
                if px[i] != nr || px[i + 1] != ng || px[i + 2] != nb || px[i + 3] != na {
                    px[i] = nr;
                    px[i + 1] = ng;
                    px[i + 2] = nb;
                    px[i + 3] = na;
                    union(&mut touched, (x, y, x + 1, y + 1));
                }
            }
            let _ = seed;
        }
    }
    touched
}

/// One smudge dab: pulls a carried colour across the layer and refreshes it from what is under the dab.
fn smudge_single(
    layer: &mut Layer,
    ctx: &DabCtx,
    cx: f32,
    cy: f32,
    radius: f32,
    params: &BrushParams,
    carry: &mut [f32; 4],
    angle_rad: f32,
) -> Option<BBox> {
    let w = ctx.w;
    let h = ctx.h;
    let aspect = params.roundness.max(0.05);
    let r = radius.max(1.0);
    let reach = r + 1.0;
    let x0 = ((cx - reach).floor() as i64).max(0) as usize;
    let y0 = ((cy - reach).floor() as i64).max(0) as usize;
    let x1 = ((cx + reach).ceil() as i64).min(w as i64).max(0) as usize;
    let y1 = ((cy + reach).ceil() as i64).min(h as i64).max(0) as usize;
    if x0 >= x1 || y0 >= y1 {
        return None;
    }
    let (sin_a, cos_a) = angle_rad.sin_cos();
    let hd = params.hardness.clamp(0.0, 0.98);
    let strength = (params.smear.max(0.05) * params.flow).clamp(0.02, 1.0);
    let mut sum = [0.0f32; 4];
    let mut wsum = 0.0f32;
    let mut touched: Option<BBox> = None;
    let px = &mut layer.px;

    // Pass 1: mix carried colour in and sample the layer.
    for y in y0..y1 {
        for x in x0..x1 {
            if !ctx.allowed(x, y) {
                continue;
            }
            let dx = x as f32 + 0.5 - cx;
            let dy = y as f32 + 0.5 - cy;
            let rx = dx * cos_a + dy * sin_a;
            let ry = -dx * sin_a + dy * cos_a;
            let d = ((rx * rx + (ry / aspect) * (ry / aspect)) / (r * r)).sqrt();
            if d > 1.0 {
                continue;
            }
            let t = ((1.0 - d) / (1.0 - hd)).clamp(0.0, 1.0);
            let cov = t * t * (3.0 - 2.0 * t);
            let i = (y * w + x) * 4;
            let dr = px[i] as f32 / 255.0;
            let dg = px[i + 1] as f32 / 255.0;
            let db = px[i + 2] as f32 / 255.0;
            let da = px[i + 3] as f32 / 255.0;
            sum[0] += dr * da * cov;
            sum[1] += dg * da * cov;
            sum[2] += db * da * cov;
            sum[3] += da * cov;
            wsum += cov;

            let a = cov * strength * 0.55;
            if a <= 0.001 {
                continue;
            }
            // Mix straight RGBA towards carry colour.
            let ca = carry[3];
            let out_a = a * ca + da * (1.0 - a * ca);
            if out_a <= 0.001 {
                continue;
            }
            let rr = ((carry[0] * a * ca + dr * da * (1.0 - a * ca)) / out_a).clamp(0.0, 1.0);
            let gg = ((carry[1] * a * ca + dg * da * (1.0 - a * ca)) / out_a).clamp(0.0, 1.0);
            let bb = ((carry[2] * a * ca + db * da * (1.0 - a * ca)) / out_a).clamp(0.0, 1.0);
            let nr = (rr * 255.0 + 0.5) as u8;
            let ng = (gg * 255.0 + 0.5) as u8;
            let nb = (bb * 255.0 + 0.5) as u8;
            let na = (out_a.clamp(0.0, 1.0) * 255.0 + 0.5) as u8;
            if px[i] != nr || px[i + 1] != ng || px[i + 2] != nb || px[i + 3] != na {
                px[i] = nr;
                px[i + 1] = ng;
                px[i + 2] = nb;
                px[i + 3] = na;
                union(&mut touched, (x, y, x + 1, y + 1));
            }
        }
    }
    // Pass 2: refresh the carried colour towards the sampled average.
    if sum[3] > 0.0001 && wsum > 0.0 {
        let avg = [sum[0] / sum[3], sum[1] / sum[3], sum[2] / sum[3], (sum[3] / wsum).min(1.0)];
        let k = strength.clamp(0.0, 1.0);
        for c in 0..4 {
            carry[c] = carry[c] * (1.0 - k) + avg[c] * k;
        }
        if carry[3] < 0.01 {
            carry[3] = 0.0;
        }
    }
    touched
}

pub struct Stroke {
    pub blend: DabBlend,
    pub params: BrushParams,
    pub rgb: [f32; 3],
    pub opacity: f32,
    pub active: bool,
    pub start: (f32, f32),
    pub last: (f32, f32),
    pub residual: f32,
    pub carry: [f32; 4],
    pub carry_init: bool,
    pub rng: Rng,
    pub angle_rad: f32,
    pub bbox: Option<BBox>,
    pub sym: bool,
}

impl Stroke {
    pub fn new(params: &BrushParams, color: [u8; 3], opacity: f32, seed: u64, sym: bool) -> Self {
        let angle_rad = params.angle.to_radians();
        Self {
            blend: params.blend,
            params: params.clamped(),
            rgb: [color[0] as f32 / 255.0, color[1] as f32 / 255.0, color[2] as f32 / 255.0],
            opacity: opacity.clamp(0.0, 1.0),
            active: false,
            start: (0.0, 0.0),
            last: (0.0, 0.0),
            residual: 0.0,
            carry: [0.0, 0.0, 0.0, 0.0],
            carry_init: false,
            rng: Rng::new(seed),
            angle_rad,
            bbox: None,
            sym,
        }
    }

    pub fn begin(&mut self, layer: &mut Layer, ctx: &DabCtx, x: f32, y: f32) {
        self.active = true;
        self.start = (x, y);
        self.last = (x, y);
        self.residual = 0.0;
        self.carry_init = false;
        self.bbox = None;
        let mut b = None;
        self.one_dab(layer, ctx, x, y, &mut b);
        if let Some(b) = b {
            union(&mut self.bbox, b);
        }
    }

    /// Continue the stroke to (x, y), leaving evenly spaced dabs along the way.
    pub fn to(&mut self, layer: &mut Layer, ctx: &DabCtx, x: f32, y: f32) {
        if !self.active {
            self.begin(layer, ctx, x, y);
            return;
        }
        let (lx, ly) = self.last;
        let dx = x - lx;
        let dy = y - ly;
        let dist = (dx * dx + dy * dy).sqrt();
        if dist < 0.05 {
            return;
        }
        let diameter = self.params.size * 0.5 * 2.0;
        let mut step = (diameter * self.params.spacing).max(0.6);
        if self.blend == DabBlend::Smudge {
            step = (self.params.size * self.params.spacing.max(0.02)).max(0.7);
        }
        let nx = dx / dist;
        let ny = dy / dist;
        let mut traveled = step - self.residual.min(step);
        let mut b = None;
        while traveled <= dist {
            let px = lx + nx * traveled;
            let py = ly + ny * traveled;
            self.one_dab(layer, ctx, px, py, &mut b);
            traveled += step;
        }
        self.residual = dist - (traveled - step);
        self.last = (x, y);
        if let Some(b) = b {
            union(&mut self.bbox, b);
        }
    }

    fn one_dab(&mut self, layer: &mut Layer, ctx: &DabCtx, x: f32, y: f32, acc: &mut Option<BBox>) {
        let mut r = self.params.size * 0.5;
        if self.params.size_jitter > 0.0 {
            let j = self.params.size_jitter;
            r *= 1.0 - j * self.rng.f32() * 0.85;
            r = r.max(0.3);
        }
        let mut flow = self.params.flow;
        if self.params.flow_jitter > 0.0 {
            flow *= 1.0 - self.params.flow_jitter * self.rng.f32() * 0.8;
        }
        let mut angle = self.angle_rad;
        if self.params.angle_jitter > 0.0 {
            angle += (self.rng.f32() - 0.5) * std::f32::consts::PI * self.params.angle_jitter;
        }
        let mut px = x;
        let mut py = y;
        if self.params.scatter > 0.0 {
            let s = self.params.scatter * self.params.size * 0.5;
            px += (self.rng.f32() - 0.5) * 2.0 * s;
            py += (self.rng.f32() - 0.5) * 2.0 * s;
        }
        let alpha = (flow * self.opacity).clamp(0.0, 1.0);
        let mut paint = |cx: f32, cy: f32| -> Option<BBox> {
            match self.blend {
                DabBlend::Paint | DabBlend::Erase => single_dab(layer, ctx, cx, cy, r, self.rgb, &self.params, alpha, angle, 0),
                DabBlend::Smudge => {
                    if !self.carry_init {
                        // Seed the carried colour from the pixel under the cursor.
                        let ix = cx.floor() as i64;
                        let iy = cy.floor() as i64;
                        if ix >= 0 && iy >= 0 && (ix as usize) < ctx.w && (iy as usize) < ctx.h {
                            let i = (iy as usize * ctx.w + ix as usize) * 4;
                            self.carry = [
                                layer.px[i] as f32 / 255.0,
                                layer.px[i + 1] as f32 / 255.0,
                                layer.px[i + 2] as f32 / 255.0,
                                layer.px[i + 3] as f32 / 255.0,
                            ];
                        }
                        self.carry_init = true;
                    }
                    let mut c = self.carry;
                    let res = smudge_single(layer, ctx, cx, cy, r, &self.params, &mut c, angle);
                    self.carry = c;
                    res
                }
            }
        };
        if let Some(b) = paint(px, py) {
            union(acc, b);
        }
        if self.sym && ctx.w > 1 {
            let mx = (ctx.w as f32) - px;
            if let Some(b) = paint(mx, py) {
                union(acc, b);
            }
        }
    }
}

/// Render a small brush preview stroke into a tiny RGBA buffer (used by the library/palette icons).
pub fn preview_stroke(w: usize, h: usize, params: &BrushParams, rgb: [u8; 3]) -> Vec<u8> {
    let mut layer = Layer::new("preview", w, h);
    let mut pr = params.clone();
    let max_dim = 18.0f32;
    if pr.size > max_dim {
        pr.size = max_dim;
    }
    if pr.size < 3.0 {
        pr.size = 3.0;
    }
    pr.spacing = pr.spacing.min(0.3);
    let blend = pr.blend;
    if blend == DabBlend::Erase {
        // draw on a grey background so the erase mark is visible
        for p in layer.px.chunks_exact_mut(4) {
            p.copy_from_slice(&[190, 195, 200, 255]);
        }
        let mut s = Stroke::new(&pr, rgb, 0.9, 7, false);
        s.params.size = 8.0;
        let ctx = DabCtx { w, h, selection: None, symmetry: false };
        let y = h as f32 * 0.5;
        s.begin(&mut layer, &ctx, w as f32 * 0.18, y);
        let mut i = 1;
        while i <= 24 {
            let t = i as f32 / 24.0;
            let x = w as f32 * (0.18 + 0.64 * t);
            let yy = y + (t * std::f32::consts::TAU * 2.0).sin() * h as f32 * 0.12;
            s.to(&mut layer, &ctx, x, yy);
            i += 1;
        }
        return layer.px;
    }
    if blend == DabBlend::Smudge {
        // show a soft smear: gradient background + smudged blob
        for y in 0..h {
            for x in 0..w {
                let i = (y * w + x) * 4;
                let t = x as f32 / w as f32;
                let v = (0.35 + 0.45 * t) * 255.0;
                layer.px[i] = v as u8;
                layer.px[i + 1] = (v * 0.6) as u8;
                layer.px[i + 2] = (v * 0.9) as u8;
                layer.px[i + 3] = 255;
            }
        }
        let mut s = Stroke::new(&pr, rgb, 1.0, 7, false);
        s.params.size = 12.0;
        let ctx = DabCtx { w, h, selection: None, symmetry: false };
        let y = h as f32 * 0.5;
        s.begin(&mut layer, &ctx, w as f32 * 0.2, y);
        let mut i = 1;
        while i <= 20 {
            let t = i as f32 / 20.0;
            let x = w as f32 * (0.2 + 0.6 * t);
            let yy = y + (t * std::f32::consts::TAU).sin() * h as f32 * 0.18;
            s.to(&mut layer, &ctx, x, yy);
            i += 1;
        }
        return layer.px;
    }

    let mut s = Stroke::new(&pr, rgb, 1.0, 7, false);
    let ctx = DabCtx { w, h, selection: None, symmetry: false };
    let y = h as f32 * 0.5;
    s.begin(&mut layer, &ctx, w as f32 * 0.14, y);
    let mut i = 1;
    while i <= 28 {
        let t = i as f32 / 28.0;
        let x = w as f32 * (0.14 + 0.72 * t);
        let yy = y + (t * std::f32::consts::TAU * 1.5).sin() * h as f32 * 0.16;
        s.to(&mut layer, &ctx, x, yy);
        i += 1;
    }
    layer.px
}
