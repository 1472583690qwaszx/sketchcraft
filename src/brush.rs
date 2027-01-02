//! Stamp-based brush engine (parameter model mirrors the studied brush fields:
//! size/opacity/flow/hardness/spacing, roundness+angle, jitter, grain, scatter, erase, smudge).

use crate::doc::Layer;
use crate::dynamics::{BrushDynamics, DynInputs};
use serde::{Deserialize, Serialize};

#[derive(Clone, Copy, PartialEq, Eq, Debug, Serialize, Deserialize)]
pub enum DabBlend {
    Paint,
    Erase,
    Smudge,
    /// 模糊笔刷：Gaussian-blurs the pixels under the dab.
    Blur,
    /// 锐化笔刷：unsharp-mask sharpening of the pixels under the dab.
    Sharpen,
}

#[derive(Clone, Copy, Debug, PartialEq, Serialize, Deserialize)]
#[serde(default)]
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
    /// Filter strength for Blur / Sharpen brushes (1 = normal, up to 4).
    pub filter_strength: f32,
    /// Input smoothing (0 = draw exactly under the cursor, 0.95 = heavy lag).
    pub stabilizer: f32,
    /// Taper-in: the stroke starts narrow and reaches full width over this fraction (0 = off).
    pub taper_in: f32,
    /// Taper-out: the stroke narrows smoothly to a point over the last stretch (0 = off).
    pub taper_out: f32,
    /// Colour mixing with the paint already under the brush (0 = pure paint, 1 = fully mixed).
    pub mix: f32,
    // ---- CSP-style modulation (round-12) ----
    /// Strength of the pen-pressure → diameter response for this brush (0..1).
    pub pressure_size: f32,
    /// Strength of the pen-pressure → opacity response for this brush (0..1).
    pub pressure_opacity: f32,
    /// Speed → size: fast strokes get thinner (0 = off, 1 = up to 60% thinner at full speed).
    pub speed_size: f32,
    /// Tip angle follows the stroke direction (0 = fixed angle, 1 = fully follows the drag).
    pub angle_follow: f32,
    /// Taper curve: 0 = smoothstep, 1 = linear, 2 = slow-in (quadratic).
    pub taper_shape: u8,
    /// Colour stretch: pull the paint towards the colour already on the canvas (0..1).
    pub color_stretch: f32,
    /// Brush blending: 0 normal, 1 multiply, 2 screen, 3 overlay.
    pub blend_mode: u8,
    /// Per-brush minimum diameter fraction at zero pressure (0 = follow the app-wide preference).
    pub pressure_size_min: f32,
    /// Per-brush minimum opacity fraction at zero pressure (0 = follow the app-wide preference).
    pub pressure_alpha_min: f32,
    /// Speed → opacity: fast strokes thin out in density (0 = off, 1 = up to 70% lighter).
    pub speed_opacity: f32,
    // ---- CSP-aligned additions (round-13) ----
    /// Brush tip shape: 0 round, 1 square, 2 bristle (rough edge), 3 airbrush (soft falloff).
    pub tip_shape: u8,
    /// Anti-aliasing feather in pixels (CSP 消除锯齿, independent of the brush diameter; 0 = off).
    pub antialias: f32,
    /// Pen-pressure response curve exponent (CSP 笔压曲线): <1 softer start, >1 harder start.
    pub pressure_curve: f32,
    /// Paint density (CSP 颜料浓度): how much the dab's transparency follows the existing paint
    /// underneath (0 = normal paint, 1 = paint only shows on already-painted areas).
    pub mix_density: f32,
    /// CSP 依间距调整笔刷浓度: overlapping dabs of one stroke never exceed the set density,
    /// so painting does not get darker just because the spacing is small.
    pub density_by_spacing: bool,
    // ---- CSP-aligned additions (round-14, second batch) ----
    /// 以画面尺寸指定: the brush keeps its on-screen size regardless of the canvas zoom.
    pub screen_size: bool,
    /// 最低 1 像素: weak pressure keeps at least a 1 px dab (off = allow thinner-than-1px dabs).
    pub min_one_px: bool,
    /// 连续喷绘: holding the pen still keeps depositing paint (airbrush behaviour).
    pub continuous: bool,
    /// 散布方向: 0 random (round), 1 horizontal, 2 vertical, 3 along the stroke.
    pub scatter_dir: u8,
    /// 颜色变化：per-dab hue jitter (0..1 of the colour wheel).
    pub hue_jitter: f32,
    /// 颜色变化：per-dab saturation jitter.
    pub sat_jitter: f32,
    /// 颜色变化：per-dab brightness jitter.
    pub bright_jitter: f32,
    /// 水彩边界: darken / strengthen the rim of each stroke (0 = off).
    pub watercolor_edge: f32,
    /// 速度值的环境补偿: scales the speed input before the speed curves (1 = neutral).
    pub speed_scale: f32,
    // ---- Sketchbook 笔刷包导入：旋转动态 (round-16) ----
    /// Rotation dynamics (Sketchbook 旋转动态): 0 fixed, 1 follows the stroke direction,
    /// 2 follows the pen's tilt direction.
    pub rotation_motion: u8,
    /// Tilt sensitivity (Sketchbook tiltFactor; 1 default, up to 4).
    pub tilt_factor: f32,
    /// 笔尖图案软边（Sketchbook 的「形状 + 硬度边缘(hardnessEdge)」）：0 = 图案按原样取覆盖率；
    /// 1 = 散点形状喷枪的平滑软边圆盘（图案平均覆盖率 × 密度增益 × 软边衰减，见 single_dab）；
    /// 2 = 保留未用。Sketchbook 的散点 shape 笔尖（Custom 10569「自定义画笔」/ Paintbrush 2.tif）
    /// 画出来是平滑浓实的软边粗线，而不是逐纹素采样得到的散点颗粒（round-20）。
    pub stamp_edge: u8,
    // ---- CSP dynamics / 控制源 (round-14) ----
    /// Per-parameter control sources (笔压 / 倾斜 / 速度 / 随机 曲线). A channel with at least
    /// one enabled source takes over that parameter from the legacy single-field formulas below.
    pub dyns: BrushDynamics,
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
            filter_strength: 1.0,
            stabilizer: 0.0,
            taper_in: 0.0,
            taper_out: 0.0,
            mix: 0.0,
            pressure_size: 1.0,
            pressure_opacity: 1.0,
            speed_size: 0.0,
            angle_follow: 0.0,
            taper_shape: 0,
            color_stretch: 0.0,
            blend_mode: 0,
            pressure_size_min: 0.0,
            pressure_alpha_min: 0.0,
            speed_opacity: 0.0,
            tip_shape: 0,
            antialias: 0.0,
            pressure_curve: 1.0,
            mix_density: 0.0,
            density_by_spacing: false,
            screen_size: false,
            min_one_px: true,
            continuous: false,
            scatter_dir: 0,
            hue_jitter: 0.0,
            sat_jitter: 0.0,
            bright_jitter: 0.0,
            watercolor_edge: 0.0,
            speed_scale: 1.0,
            rotation_motion: 0,
            tilt_factor: 1.0,
            stamp_edge: 0,
            dyns: BrushDynamics::default(),
        }
    }
}

impl BrushParams {
    pub fn clamped(mut self) -> Self {
        self.size = self.size.clamp(1.0, 800.0);
        self.opacity = self.opacity.clamp(0.0, 1.0);
        self.flow = self.flow.clamp(0.01, 1.0);
        self.hardness = self.hardness.clamp(0.0, 1.0);
        self.spacing = self.spacing.clamp(0.02, 2.0);
        self.roundness = self.roundness.clamp(0.08, 1.0);
        self.size_jitter = self.size_jitter.clamp(0.0, 1.0);
        self.flow_jitter = self.flow_jitter.clamp(0.0, 1.0);
        self.angle_jitter = self.angle_jitter.clamp(0.0, 1.0);
        self.grain = self.grain.clamp(0.0, 1.0);
        self.grain_scale = self.grain_scale.clamp(0.4, 8.0);
        self.scatter = self.scatter.clamp(0.0, 1.0);
        self.smear = self.smear.clamp(0.0, 1.0);
        self.filter_strength = self.filter_strength.clamp(0.0, 4.0);
        self.stabilizer = self.stabilizer.clamp(0.0, 0.95);
        self.taper_in = self.taper_in.clamp(0.0, 1.0);
        self.taper_out = self.taper_out.clamp(0.0, 1.0);
        self.mix = self.mix.clamp(0.0, 0.95);
        self.pressure_size = self.pressure_size.clamp(0.0, 1.0);
        self.pressure_opacity = self.pressure_opacity.clamp(0.0, 1.0);
        self.speed_size = self.speed_size.clamp(0.0, 1.0);
        self.angle_follow = self.angle_follow.clamp(0.0, 1.0);
        self.taper_shape = self.taper_shape.min(2);
        self.color_stretch = self.color_stretch.clamp(0.0, 1.0);
        self.blend_mode = self.blend_mode.min(4);
        self.pressure_size_min = self.pressure_size_min.clamp(0.0, 1.0);
        self.pressure_alpha_min = self.pressure_alpha_min.clamp(0.0, 1.0);
        self.speed_opacity = self.speed_opacity.clamp(0.0, 1.0);
        self.tip_shape = self.tip_shape.min(3);
        self.antialias = self.antialias.clamp(0.0, 1.0);
        self.pressure_curve = self.pressure_curve.clamp(0.25, 4.0);
        self.mix_density = self.mix_density.clamp(0.0, 1.0);
        self.scatter_dir = self.scatter_dir.min(3);
        self.hue_jitter = self.hue_jitter.clamp(0.0, 1.0);
        self.sat_jitter = self.sat_jitter.clamp(0.0, 1.0);
        self.bright_jitter = self.bright_jitter.clamp(0.0, 1.0);
        self.watercolor_edge = self.watercolor_edge.clamp(0.0, 1.0);
        self.speed_scale = self.speed_scale.clamp(0.25, 4.0);
        self.rotation_motion = self.rotation_motion.min(2);
        self.tilt_factor = self.tilt_factor.clamp(0.25, 4.0);
        self.stamp_edge = self.stamp_edge.min(2);
        self.dyns.normalize();
        self
    }

    /// Effective minimum diameter fraction at zero pressure: the brush's own value when set,
    /// folded with the app-wide preference and the per-brush pressure-strength switch.
    pub fn effective_pressure_size_min(&self, global_min: f32) -> f32 {
        let base = if self.pressure_size_min > 0.001 { self.pressure_size_min } else { global_min };
        (1.0 - (1.0 - base.clamp(0.02, 1.0)) * self.pressure_size.clamp(0.0, 1.0)).clamp(0.02, 1.0)
    }

    /// Effective minimum opacity fraction at zero pressure (same rules as the size minimum).
    pub fn effective_pressure_alpha_min(&self, global_min: f32) -> f32 {
        let base = if self.pressure_alpha_min > 0.001 { self.pressure_alpha_min } else { global_min };
        (1.0 - (1.0 - base.clamp(0.02, 1.0)) * self.pressure_opacity.clamp(0.0, 1.0)).clamp(0.02, 1.0)
    }
}

/// A square/rectangular greyscale coverage map used as a stamp for brush dabs
/// (imported from `.skbrushes` packs, where stamps are PNG/TIFF images).
#[derive(Clone, Debug)]
struct StampMip {
    w: usize,
    h: usize,
    data: Vec<u8>,
}

#[derive(Clone, Debug)]
pub struct StampTex {
    pub w: usize,
    pub h: usize,
    /// Coverage 0..=255, row-major, `w * h` bytes.
    pub data: Vec<u8>,
    /// 2× box-filtered downsample chain (1/2, 1/4, … of `data`), used to sample the stamp
    /// without aliasing when it is drawn much smaller than its pixel size (round-20).
    mips: Vec<StampMip>,
    /// Mean coverage over the whole stamp (0..=1). Used by `stamp_edge == 1`: Sketchbook
    /// smears a scattered shape tip (Paintbrush 2.tif) into a smooth soft disc, so the dab
    /// only carries the tip's average density weighted by the hardness edge (round-20).
    mean_cov: f32,
}

impl StampTex {
    fn with_mips(w: usize, h: usize, data: Vec<u8>) -> Self {
        let mut mips: Vec<StampMip> = Vec::new();
        let (mut cw, mut ch) = (w, h);
        let mut cur: Vec<u8> = data.clone();
        while cw > 2 && ch > 2 {
            let (nw, nh) = ((cw / 2).max(1), (ch / 2).max(1));
            let mut next = vec![0u8; nw * nh];
            for y in 0..nh {
                for x in 0..nw {
                    let sx = (x * 2).min(cw - 1);
                    let sy = (y * 2).min(ch - 1);
                    let sx1 = (sx + 1).min(cw - 1);
                    let sy1 = (sy + 1).min(ch - 1);
                    let s = cur[sy * cw + sx] as u32
                        + cur[sy * cw + sx1] as u32
                        + cur[sy1 * cw + sx] as u32
                        + cur[sy1 * cw + sx1] as u32;
                    next[y * nw + x] = ((s + 2) / 4) as u8;
                }
            }
            mips.push(StampMip { w: nw, h: nh, data: next.clone() });
            cur = next;
            cw = nw;
            ch = nh;
        }
        let mean_cov = if w * h > 0 {
            data.iter().map(|&v| v as u32).sum::<u32>() as f32 / (w * h) as f32 / 255.0
        } else {
            0.0
        };
        Self { w, h, data, mips, mean_cov }
    }

    pub fn from_coverage(w: usize, h: usize, data: Vec<u8>) -> Self {
        Self::with_mips(w, h, data)
    }

    /// Mean coverage over the whole stamp (0..=1), used by `stamp_edge == 1` (round-20).
    pub fn mean_cov(&self) -> f32 {
        self.mean_cov
    }

    /// Build a coverage map from straight RGBA8 pixels: `luminance * alpha`.
    /// Works both for white-on-transparent stamps and opaque greyscale stamps.
    pub fn from_rgba(rgba: &[u8], w: usize, h: usize) -> Self {
        let n = w * h;
        let mut data = Vec::with_capacity(n);
        for i in 0..n {
            let p = &rgba[i * 4..i * 4 + 4];
            let lum = (p[0] as u32 * 299 + p[1] as u32 * 587 + p[2] as u32 * 114) / 1000;
            let a = p[3] as u32;
            data.push(((lum * a + 127) / 255) as u8);
        }
        Self::with_mips(w, h, data)
    }

    /// Build a coverage map from a pack stamp image, auto-detecting how the shape is encoded:
    /// transparent images use the alpha channel; opaque images use luminance, inverted when
    /// the background (border) is bright. The result is contrast-stretched to the full 0..=255 range.
    pub fn from_rgba_stamp(rgba: &[u8], w: usize, h: usize) -> Self {
        Self::from_rgba_stamp_impl(rgba, w, h, true)
    }

    /// Like [`Self::from_rgba_stamp`] but keeps the source's own intensity scale instead of
    /// stretching it to 0..=255. Sketchbook `.skbrushes` packs store calibrated coverage maps
    /// (e.g. `Heavy Flat Brush 2.tif` peaks at 43 % and `Scrathes.tif` at 78 %); stretching them
    /// would make the imported brush lay down far more paint than it does in Sketchbook itself.
    pub fn from_rgba_stamp_native(rgba: &[u8], w: usize, h: usize) -> Self {
        Self::from_rgba_stamp_impl(rgba, w, h, false)
    }

    fn from_rgba_stamp_impl(rgba: &[u8], w: usize, h: usize, stretch: bool) -> Self {
        let n = w * h;
        if n == 0 || rgba.len() < n * 4 {
            let v = vec![0; n];
            return Self::with_mips(w, h, v);
        }
        let mut alpha_min = 255u32;
        for i in 0..n {
            alpha_min = alpha_min.min(rgba[i * 4 + 3] as u32);
        }
        let use_alpha = alpha_min < 200;
        let lum_at = |i: usize| -> u32 {
            let p = &rgba[i * 4..i * 4 + 4];
            (p[0] as u32 * 299 + p[1] as u32 * 587 + p[2] as u32 * 114) / 1000
        };
        let invert = if use_alpha {
            false
        } else {
            // Mean luminance of the border ring decides whether the stamp is dark-on-light.
            let mut sum = 0.0f32;
            let mut cnt = 0.0f32;
            for x in 0..w {
                sum += lum_at(x) as f32 + lum_at((h - 1) * w + x) as f32;
                cnt += 2.0;
                for y in 1..h.saturating_sub(1) {
                    sum += lum_at(y * w + x) as f32;
                    cnt += 1.0;
                }
            }
            sum / cnt.max(1.0) > 127.5
        };
        let mut data = Vec::with_capacity(n);
        for i in 0..n {
            let v = if use_alpha {
                rgba[i * 4 + 3] as u32
            } else {
                let l = lum_at(i);
                if invert {
                    255 - l
                } else {
                    l
                }
            };
            data.push(v as u8);
        }
        // Contrast stretch so faint textures still read as a stamp (other importers only).
        if stretch {
            let mn = *data.iter().min().unwrap_or(&0) as f32;
            let mx = *data.iter().max().unwrap_or(&255) as f32;
            if mx > mn {
                for v in data.iter_mut() {
                    *v = (((*v as f32 - mn) * 255.0 / (mx - mn)).round()).clamp(0.0, 255.0) as u8;
                }
            }
        }
        Self::with_mips(w, h, data)
    }

    /// Bilinear sample with stamp-space coordinates `u, v` in `[-1, 1]`.
    #[inline]
    pub fn sample(&self, u: f32, v: f32) -> f32 {
        if u < -1.0 || u > 1.0 || v < -1.0 || v > 1.0 || self.w == 0 || self.h == 0 {
            return 0.0;
        }
        let fx = (u * 0.5 + 0.5) * (self.w as f32 - 1.0);
        let fy = (v * 0.5 + 0.5) * (self.h as f32 - 1.0);
        let x0 = fx.floor().max(0.0) as usize;
        let y0 = fy.floor().max(0.0) as usize;
        let x1 = (x0 + 1).min(self.w - 1);
        let y1 = (y0 + 1).min(self.h - 1);
        let tx = fx - fx.floor();
        let ty = fy - fy.floor();
        let at = |x: usize, y: usize| self.data[y * self.w + x] as f32 / 255.0;
        let top = at(x0, y0) * (1.0 - tx) + at(x1, y0) * tx;
        let bot = at(x0, y1) * (1.0 - tx) + at(x1, y1) * tx;
        top * (1.0 - ty) + bot * ty
    }

    fn sample_level(w: usize, h: usize, data: &[u8], u: f32, v: f32) -> f32 {
        if w == 0 || h == 0 {
            return 0.0;
        }
        let fx = (u * 0.5 + 0.5) * (w as f32 - 1.0);
        let fy = (v * 0.5 + 0.5) * (h as f32 - 1.0);
        let x0 = fx.floor().max(0.0) as usize;
        let y0 = fy.floor().max(0.0) as usize;
        let x1 = (x0 + 1).min(w - 1);
        let y1 = (y0 + 1).min(h - 1);
        let tx = fx - fx.floor();
        let ty = fy - fy.floor();
        let at = |x: usize, y: usize| data[y * w + x] as f32 / 255.0;
        let top = at(x0, y0) * (1.0 - tx) + at(x1, y0) * tx;
        let bot = at(x0, y1) * (1.0 - tx) + at(x1, y1) * tx;
        top * (1.0 - ty) + bot * ty
    }

    /// Mip-filtered sample: `lod` is log2(source texels per screen pixel). When the stamp is
    /// drawn much smaller than its stored resolution a plain bilinear lookup only reads a few
    /// texels per pixel and loses most of the scattered dots — the averaged mip levels keep the
    /// stamp's local coverage (round-20, Sketchbook 散点形状笔刷).
    pub fn sample_lod(&self, u: f32, v: f32, lod: f32) -> f32 {
        if u < -1.0 || u > 1.0 || v < -1.0 || v > 1.0 {
            return 0.0;
        }
        if lod <= 0.6 || self.mips.is_empty() {
            return self.sample(u, v);
        }
        let ltop = self.mips.len() as f32;
        let lodc = lod.min(ltop);
        let l0 = lodc.floor() as usize;
        let frac = lodc - l0 as f32;
        let get = |l: usize| -> (usize, usize, &[u8]) {
            if l == 0 || l > self.mips.len() {
                (self.w, self.h, &self.data[..])
            } else {
                let m = &self.mips[l - 1];
                (m.w, m.h, &m.data[..])
            }
        };
        let (w0, h0, d0) = get(l0);
        let a = Self::sample_level(w0, h0, d0, u, v);
        if frac < 0.02 {
            return a;
        }
        let l1 = (l0 + 1).min(self.mips.len());
        let (w1, h1, d1) = get(l1.max(1));
        let b = Self::sample_level(w1, h1, d1, u, v);
        a * (1.0 - frac) + b * frac
    }
}

#[derive(Clone, Debug)]
pub struct BrushPreset {
    pub name: String,
    pub group: String,
    pub params: BrushParams,
    pub builtin: bool,
    /// Optional image stamp (imported presets); `None` uses the analytic round/elliptic dab.
    pub stamp: Option<std::sync::Arc<StampTex>>,
    /// 导入来源标识（`.skbrushes` 的 XML 原始笔刷名）；空 = 内置或其它格式导入。
    /// 重导入同一笔刷包时据此原地更新，避免按名字误更新同名的另一支笔刷。
    pub source_id: String,
}

impl BrushPreset {
    pub fn new(name: &str, group: &str, params: BrushParams) -> Self {
        Self {
            name: name.to_string(),
            group: group.to_string(),
            params: params.clamped(),
            builtin: true,
            stamp: None,
            source_id: String::new(),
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
        p("铅笔", "铅笔", BrushParams { size: 4.0, flow: 0.22, hardness: 0.3, grain: 0.55, spacing: 0.12, taper_in: 0.18, taper_out: 0.3, ..d() }),
        p("2B 铅笔", "铅笔", BrushParams { size: 7.0, flow: 0.3, hardness: 0.25, grain: 0.6, spacing: 0.12, taper_in: 0.2, taper_out: 0.35, ..d() }),
        p("6B 铅笔", "铅笔", BrushParams { size: 12.0, flow: 0.38, hardness: 0.22, grain: 0.7, spacing: 0.14, taper_in: 0.22, taper_out: 0.4, ..d() }),
        p("自动铅笔", "铅笔", BrushParams { size: 2.4, flow: 0.55, hardness: 0.78, grain: 0.22, spacing: 0.1, taper_in: 0.1, taper_out: 0.22, ..d() }),
        p("彩色铅笔", "铅笔", BrushParams { size: 6.0, flow: 0.4, hardness: 0.45, grain: 0.8, spacing: 0.12, taper_in: 0.2, taper_out: 0.32, mix: 0.15, ..d() }),
        // Markers
        p("马克笔", "马克笔", BrushParams { size: 18.0, flow: 0.65, hardness: 0.92, roundness: 0.35, angle: 45.0, spacing: 0.1, ..d() }),
        p("Copic 宽头", "马克笔", BrushParams { size: 24.0, flow: 0.55, hardness: 0.95, roundness: 0.28, angle: 40.0, spacing: 0.08, ..d() }),
        p("Copic 细头", "马克笔", BrushParams { size: 5.0, flow: 0.8, hardness: 0.92, spacing: 0.12, ..d() }),
        p("荧光笔", "马克笔", BrushParams { size: 26.0, flow: 0.32, hardness: 0.85, roundness: 0.3, angle: 45.0, spacing: 0.1, ..d() }),
        p("扁头", "马克笔", BrushParams { size: 30.0, flow: 0.72, hardness: 0.9, roundness: 0.22, angle: 55.0, spacing: 0.08, ..d() }),
        // Inks
        p("墨水笔", "墨水", BrushParams { size: 3.2, flow: 0.95, hardness: 0.96, spacing: 0.1, taper_in: 0.12, taper_out: 0.28, ..d() }),
        p("针管笔", "墨水", BrushParams { size: 2.0, flow: 1.0, hardness: 0.98, spacing: 0.08, ..d() }),
        p("毛笔", "墨水", BrushParams { size: 14.0, flow: 0.7, hardness: 0.55, roundness: 0.55, spacing: 0.1, taper_in: 0.55, taper_out: 0.7, mix: 0.15, ..d() }),
        p("书法笔", "墨水", BrushParams { size: 16.0, flow: 0.85, hardness: 0.9, roundness: 0.18, angle: 35.0, spacing: 0.08, taper_in: 0.35, taper_out: 0.75, ..d() }),
        p("墨汁", "墨水", BrushParams { size: 22.0, flow: 0.45, hardness: 0.35, grain: 0.25, spacing: 0.1, taper_in: 0.4, taper_out: 0.55, mix: 0.2, ..d() }),
        // Paint
        p("柔边圆", "颜料", BrushParams { size: 28.0, flow: 0.55, hardness: 0.15, spacing: 0.12, ..d() }),
        p("硬边圆", "颜料", BrushParams { size: 14.0, flow: 0.9, hardness: 0.9, spacing: 0.1, ..d() }),
        p("喷枪", "颜料", BrushParams { size: 48.0, flow: 0.07, hardness: 0.02, spacing: 0.08, ..d() }),
        p("精细喷枪", "颜料", BrushParams { size: 22.0, flow: 0.12, hardness: 0.05, spacing: 0.08, ..d() }),
        p("喷雾", "颜料", BrushParams { size: 36.0, flow: 0.25, hardness: 0.3, grain: 0.15, scatter: 0.6, spacing: 0.05, ..d() }),
        p("油画笔", "颜料", BrushParams { size: 22.0, flow: 0.7, hardness: 0.5, grain: 0.12, spacing: 0.12, taper_in: 0.15, taper_out: 0.3, mix: 0.35, ..d() }),
        p("丙烯", "颜料", BrushParams { size: 26.0, flow: 0.8, hardness: 0.7, grain: 0.15, spacing: 0.1, taper_in: 0.12, taper_out: 0.25, mix: 0.15, ..d() }),
        p("油画颜料", "颜料", BrushParams { size: 32.0, flow: 0.65, hardness: 0.4, grain: 0.2, spacing: 0.14, taper_in: 0.15, taper_out: 0.3, mix: 0.42, ..d() }),
        p("水彩", "颜料", BrushParams { size: 56.0, flow: 0.18, hardness: 0.05, grain: 0.3, grain_scale: 3.0, spacing: 0.1, taper_in: 0.3, taper_out: 0.4, mix: 0.5, ..d() }),
        p("水粉", "颜料", BrushParams { size: 30.0, flow: 0.7, hardness: 0.6, grain: 0.08, spacing: 0.12, taper_in: 0.15, taper_out: 0.3, mix: 0.25, ..d() }),
        // Dry media
        p("炭笔", "干媒介", BrushParams { size: 20.0, flow: 0.35, hardness: 0.28, grain: 0.85, grain_scale: 1.2, spacing: 0.14, taper_in: 0.2, taper_out: 0.35, ..d() }),
        p("粉笔", "干媒介", BrushParams { size: 16.0, flow: 0.55, hardness: 0.5, grain: 0.75, spacing: 0.12, taper_in: 0.15, taper_out: 0.28, mix: 0.2, ..d() }),
        p("海绵", "干媒介", BrushParams { size: 30.0, flow: 0.35, hardness: 0.55, grain: 0.9, grain_scale: 1.8, scatter: 0.4, spacing: 0.1, ..d() }),
        p("鬃毛", "干媒介", BrushParams { size: 20.0, flow: 0.5, hardness: 0.45, grain: 0.65, roundness: 0.5, spacing: 0.12, ..d() }),
        p("点绘", "干媒介", BrushParams { size: 8.0, flow: 0.6, hardness: 0.8, grain: 0.5, scatter: 0.9, spacing: 0.35, ..d() }),
        // Erasers
        p("橡皮擦", "橡皮擦", BrushParams { size: 20.0, flow: 0.9, hardness: 0.8, spacing: 0.12, blend: DabBlend::Erase, ..d() }),
        p("软橡皮", "橡皮擦", BrushParams { size: 40.0, flow: 0.5, hardness: 0.08, spacing: 0.1, blend: DabBlend::Erase, ..d() }),
        p("硬橡皮", "橡皮擦", BrushParams { size: 8.0, flow: 1.0, hardness: 0.98, spacing: 0.08, blend: DabBlend::Erase, ..d() }),
        // Smudge
        p("涂抹", "涂抹", BrushParams { size: 30.0, flow: 0.65, hardness: 0.35, spacing: 0.06, blend: DabBlend::Smudge, smear: 0.7, ..d() }),
        p("调和笔", "涂抹", BrushParams { size: 40.0, flow: 0.4, hardness: 0.15, spacing: 0.06, blend: DabBlend::Smudge, smear: 0.5, ..d() }),
        // Filters (Sketchbook-style Blur / Sharpen brushes)
        p("模糊", "滤镜", BrushParams { size: 50.0, flow: 0.9, hardness: 0.5, spacing: 0.3, blend: DabBlend::Blur, filter_strength: 2.0, ..d() }),
        p("锐化", "滤镜", BrushParams { size: 40.0, flow: 0.9, hardness: 0.5, spacing: 0.25, blend: DabBlend::Sharpen, filter_strength: 1.8, ..d() }),
    ]
}

/// Group name used by presets imported from `.skbrushes` packs.
pub const IMPORTED_GROUP: &str = "导入";

pub fn preset_groups() -> Vec<&'static str> {
    vec!["铅笔", "马克笔", "墨水", "颜料", "干媒介", "橡皮擦", "涂抹", "滤镜", IMPORTED_GROUP]
}

/// All visible groups: the built-in ones followed by any extra group names carried by the
/// presets (e.g. a group imported from a Sketchbook brush set such as「基本」).
pub fn preset_groups_with(presets: &[BrushPreset]) -> Vec<String> {
    let mut out: Vec<String> = preset_groups().iter().map(|s| s.to_string()).collect();
    for p in presets {
        if !p.group.is_empty() && !out.iter().any(|g| g == &p.group) {
            out.push(p.group.clone());
        }
    }
    out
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
    stamp: Option<&StampTex>,
    mix_mul: f32,
    seed: u32,
) -> Option<BBox> {
    let w = ctx.w;
    let h = ctx.h;
    let aspect = params.roundness.max(0.05);
    // 最低 1 像素 (default): never let the stamp shrink below half a pixel — a sub-pixel dab
    // covers almost no pixel centre and breaks very thin strokes into dots. Turned off, the
    // brush may fade to a hairline (0.12 px) under minimal pressure.
    let r = radius.max(if params.min_one_px { 0.5 } else { 0.12 });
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
            let outside = if stamp.is_none() && params.tip_shape == 1 {
                // square tip: bounding-box test instead of the circle test
                rx.abs().max((ry / aspect).abs()) > r
            } else {
                d > 1.0
            };
            if outside {
                continue;
            }
            let mut cov = if let Some(st) = stamp {
                // 笔尖图案软边 (round-20): Sketchbook 的 shape 笔尖仍受「软边/笔尖锐度」约束。
                // Custom 10569「自定义画笔」(Paintbrush 2.tif 散点形状, airbrush, hardness 0.1) 在
                // 原版里画出的是平滑浓实的软边粗线（整线径向 α：中心 0.99、r=0.4 0.75、r=0.5 0.62、
                // r=0.6 0.49、r=0.8 0.30、r=0.9 0.22、r=0.95 0.13），看不到散点颗粒 —— 原版把
                // 1024 纹素的散点图在 ~72 px 直径上抹平了：单个 dab 只留下图案的平均覆盖率
                // （再乘 2.5 密度增益，原版单 dab 中心 α≈0.64），外面裹一圈由 hardness 决定的
                // 软边衰减 f(d)=0.06+0.94·(1-d)^1.55·(1+0.85·(1-d)^4)。逐纹素采样或降 mip 都会
                // 保留 8~16 px 的散点斑块（重叠后中心到不了饱和，边缘出现波纹；round-20 实测过
                // mip 采样 + 逐 dab 旋转，仍有明显颗粒）。该组合实测整线径向 α：r=0.22 0.83、
                // 0.33 0.79、0.45 0.71、0.56 0.60、0.67 0.45、0.78 0.30、0.89 0.14（线宽 68 px），
                // 与原版逐点吻合（r=0.4 目标 0.75 / 0.6 0.49 / 0.8 0.30 / 0.9 0.22）。
                let s = if params.stamp_edge == 1 && hd < 0.995 && st.w > 4 {
                    let t = (1.0 - d).clamp(0.0, 1.0);
                    (st.mean_cov * 2.5).min(1.0) * (0.06 + 0.94 * t.powf(1.55) * (1.0 + 0.85 * t.powf(4.0)))
                } else {
                    st.sample(rx / r, ry / (r * aspect))
                };
                s
            } else {
                match params.tip_shape {
                    1 => {
                        // 方形笔尖: square / superellipse coverage with the same hardness feather.
                        let q = (rx.abs().max((ry / aspect).abs())) / r;
                        if q > 1.0 {
                            0.0
                        } else if hd >= 0.995 {
                            1.0
                        } else {
                            let t = ((1.0 - q) / (1.0 - hd)).clamp(0.0, 1.0);
                            t * t * (3.0 - 2.0 * t)
                        }
                    }
                    2 => {
                        // 毛刷: irregular bristle edge (stable per-pixel noise ring around the rim).
                        let edge = (1.0 - d) * r;
                        let rough = 1.0 + 0.55 * (hash2(x as i32, y as i32, 0x2F6B) - 0.5);
                        let aa = if params.antialias > 0.001 { params.antialias * 1.5 + 0.6 } else { 1.0 };
                        let t = (edge / (aa * rough.max(0.35))).clamp(0.0, 1.0);
                        let base = if hd >= 0.995 { 1.0 } else { let u = ((1.0 - d) / (1.0 - hd)).clamp(0.0, 1.0); u * u * (3.0 - 2.0 * u) };
                        (base * t).clamp(0.0, 1.0)
                    }
                    3 => {
                        // 喷枪: very soft gaussian-like falloff regardless of hardness.
                        let t = 1.0 - d;
                        t * t * (0.35 + 0.65 * (1.0 - hd))
                    }
                    _ => {
                        if hd >= 0.995 {
                            1.0
                        } else {
                            let t = ((1.0 - d) / (1.0 - hd)).clamp(0.0, 1.0);
                            t * t * (3.0 - 2.0 * t)
                        }
                    }
                }
            };
            // CSP 消除锯齿: a fixed-width feather (in pixels) independent of the brush size.
            if params.antialias > 0.001 && params.tip_shape != 2 && stamp.is_none() {
                let edge_px = (1.0 - d) * r;
                let feather = params.antialias * 1.5;
                if edge_px < feather && d > 0.0001 {
                    cov *= (edge_px / feather).clamp(0.0, 1.0);
                }
            }
            if grain > 0.0 {
                let g = grain_at(x as i32, y as i32, gscale);
                // Fade the speckle on sub-pixel/thin stamps so a 1 px line stays continuous
                // instead of breaking into alternating dark and pale pixels.
                let att = (r * 0.6).clamp(0.15, 1.0);
                cov *= 1.0 - grain * g * att;
            }
            let mut a = cov * alpha;
            // CSP 水彩边界: strengthen the rim of the dab (where the coverage rolls off) and
            // darken its colour slightly, giving the stroke a painted-in watercolour outline.
            let mut edge_k = 0.0f32;
            if params.watercolor_edge > 0.001 && !erase && cov > 0.01 {
                let band = (cov * (1.0 - cov) * 4.0).clamp(0.0, 1.0);
                edge_k = band * params.watercolor_edge;
                a = (a + (1.0 - a) * edge_k * 0.55).min(1.0);
            }
            // CSP 颜料浓度: the dab's transparency is mixed with the transparency of the paint
            // already on the layer — on empty (transparent) areas the colour stays translucent,
            // on already-painted areas it lays down at full strength.
            if !erase && params.mix_density > 0.001 {
                let da0 = px[(y * w + x) * 4 + 3] as f32 / 255.0;
                a *= 1.0 - params.mix_density * (1.0 - da0);
            }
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
                let dark = 1.0 - 0.35 * edge_k;
                let rgb = [rgb[0] * dark, rgb[1] * dark, rgb[2] * dark];
                let out_a = a + da * (1.0 - a);
                if out_a <= 0.0 {
                    continue;
                }
                // Colour Mix (like SAI's 混色 / CSP's 混色): pull the dab colour towards the paint
                // already on the canvas, weighted by how much opaque paint is under the dab.
                let mx = (params.mix * mix_mul * da).clamp(0.0, 0.95);
                let (sr, sg, sb) = if mx > 0.001 {
                    (rgb[0] * (1.0 - mx) + dr * mx, rgb[1] * (1.0 - mx) + dg * mx, rgb[2] * (1.0 - mx) + db * mx)
                } else {
                    (rgb[0], rgb[1], rgb[2])
                };
                // CSP-style colour stretch: the stroke colour gradually picks up the paint
                // underneath, so a loaded brush blends into what is already on the canvas.
                let cs = (params.color_stretch * da).clamp(0.0, 0.95);
                let (sr, sg, sb) = if cs > 0.001 {
                    (sr * (1.0 - cs) + dr * cs, sg * (1.0 - cs) + dg * cs, sb * (1.0 - cs) + db * cs)
                } else {
                    (sr, sg, sb)
                };
                // CSP-style brush blending (normal / multiply / screen / overlay).
                let (sr, sg, sb) = match params.blend_mode {
                    1 => (sr * dr, sg * dg, sb * db),
                    2 => (1.0 - (1.0 - sr) * (1.0 - dr), 1.0 - (1.0 - sg) * (1.0 - dg), 1.0 - (1.0 - sb) * (1.0 - db)),
                    3 => (
                        crate::doc::BlendMode::Overlay.channel(sr, dr),
                        crate::doc::BlendMode::Overlay.channel(sg, dg),
                        crate::doc::BlendMode::Overlay.channel(sb, db),
                    ),
                    4 => ((sr + dr).min(1.0), (sg + dg).min(1.0), (sb + db).min(1.0)),
                    _ => (sr, sg, sb),
                };
                let rr = ((sr * a + dr * da * (1.0 - a)) / out_a).clamp(0.0, 1.0);
                let gg = ((sg * a + dg * da * (1.0 - a)) / out_a).clamp(0.0, 1.0);
                let bb = ((sb * a + db * da * (1.0 - a)) / out_a).clamp(0.0, 1.0);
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

/// One smudge dab: drags the pigment that was under the previous dab position onto the
/// current dab position (displacement model). `shift` is the vector from the previous dab
/// centre to this one; the source pixels are shifted by `-shift` before being blended in
/// with the dab's soft coverage. A snapshot of the source region is taken first so a dab
/// never feeds on its own output.
fn smudge_single(
    layer: &mut Layer,
    ctx: &DabCtx,
    cx: f32,
    cy: f32,
    radius: f32,
    params: &BrushParams,
    shift: (f32, f32),
    angle_rad: f32,
) -> Option<BBox> {
    let (sx, sy) = shift;
    if sx.abs() < 0.05 && sy.abs() < 0.05 {
        return None;
    }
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
    // Snapshot the source window (dest bbox shifted by -shift, one extra pixel for bilinear).
    let src_x0 = ((x0 as f32 - sx) - 1.0).floor() as i64;
    let src_y0 = ((y0 as f32 - sy) - 1.0).floor() as i64;
    let src_x1 = (((x1 - 1) as f32 - sx) + 2.0).ceil() as i64;
    let src_y1 = (((y1 - 1) as f32 - sy) + 2.0).ceil() as i64;
    let sw = (src_x1 - src_x0).max(1) as usize;
    let sh = (src_y1 - src_y0).max(1) as usize;
    let mut snap = vec![0u8; sw * sh * 4];
    for yy in 0..sh {
        let ly = src_y0 + yy as i64;
        if ly < 0 || ly >= h as i64 {
            continue;
        }
        let row = ly as usize * w;
        for xx in 0..sw {
            let lx = src_x0 + xx as i64;
            if lx < 0 || lx >= w as i64 {
                continue;
            }
            let si = (row + lx as usize) * 4;
            let di = (yy * sw + xx) * 4;
            snap[di..di + 4].copy_from_slice(&layer.px[si..si + 4]);
        }
    }
    // Premultiplied bilinear fetch from the snapshot, in layer pixel coordinates
    // (pixel centres sit at integer + 0.5).
    let fetch = |fx: f32, fy: f32| -> [f32; 4] {
        let u = fx - 0.5;
        let v = fy - 0.5;
        let ix = u.floor();
        let iy = v.floor();
        let tx = u - ix;
        let ty = v - iy;
        let at = |gx: i64, gy: i64| -> [f32; 4] {
            let xx = gx - src_x0;
            let yy = gy - src_y0;
            if xx < 0 || yy < 0 || xx >= sw as i64 || yy >= sh as i64 {
                return [0.0; 4];
            }
            let i = (yy as usize * sw + xx as usize) * 4;
            let a = snap[i + 3] as f32 / 255.0;
            [
                snap[i] as f32 / 255.0 * a,
                snap[i + 1] as f32 / 255.0 * a,
                snap[i + 2] as f32 / 255.0 * a,
                a,
            ]
        };
        let c00 = at(ix as i64, iy as i64);
        let c10 = at(ix as i64 + 1, iy as i64);
        let c01 = at(ix as i64, iy as i64 + 1);
        let c11 = at(ix as i64 + 1, iy as i64 + 1);
        let mut out = [0.0f32; 4];
        for c in 0..4 {
            let top = c00[c] * (1.0 - tx) + c10[c] * tx;
            let bot = c01[c] * (1.0 - tx) + c11[c] * tx;
            out[c] = top * (1.0 - ty) + bot * ty;
        }
        out
    };

    let (sin_a, cos_a) = angle_rad.sin_cos();
    let hd = params.hardness.clamp(0.0, 0.98);
    let strength = (params.smear.max(0.05) * params.flow).clamp(0.03, 1.0);
    let grain = params.grain;
    let gscale = params.grain_scale;
    let mut touched: Option<BBox> = None;
    let px = &mut layer.px;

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
            let mut cov = t * t * (3.0 - 2.0 * t);
            if grain > 0.0 {
                cov *= 1.0 - grain * grain_at(x as i32, y as i32, gscale);
            }
            let a = (cov * strength).clamp(0.0, 1.0);
            if a <= 0.0008 {
                continue;
            }
            let s = fetch(x as f32 + 0.5 - sx, y as f32 + 0.5 - sy);
            let i = (y * w + x) * 4;
            let da = px[i + 3] as f32 / 255.0;
            let dpr = px[i] as f32 / 255.0 * da;
            let dpg = px[i + 1] as f32 / 255.0 * da;
            let dpb = px[i + 2] as f32 / 255.0 * da;
            let oa = s[3] * a + da * (1.0 - a);
            if oa <= 0.001 {
                continue;
            }
            let or = (s[0] * a + dpr * (1.0 - a)) / oa;
            let og = (s[1] * a + dpg * (1.0 - a)) / oa;
            let ob = (s[2] * a + dpb * (1.0 - a)) / oa;
            let nr = (or.clamp(0.0, 1.0) * 255.0 + 0.5) as u8;
            let ng = (og.clamp(0.0, 1.0) * 255.0 + 0.5) as u8;
            let nb = (ob.clamp(0.0, 1.0) * 255.0 + 0.5) as u8;
            let na = (oa.clamp(0.0, 1.0) * 255.0 + 0.5) as u8;
            if px[i] != nr || px[i + 1] != ng || px[i + 2] != nb || px[i + 3] != na {
                px[i] = nr;
                px[i + 1] = ng;
                px[i + 2] = nb;
                px[i + 3] = na;
                union(&mut touched, (x, y, x + 1, y + 1));
            }
        }
    }
    touched
}

/// Separable Gaussian blur of the layer pixels inside the window `[x0,x1) × [y0,y1)` (expanded by
/// the kernel margin, clamped to the layer). Returns `(kernel_radius, cols, blurred)` where each
/// `blurred` entry is premultiplied RGBA in 0..1 and column `j` maps to layer x `x0 + j - k`.
fn gaussian_window(
    px: &[u8],
    w: usize,
    h: usize,
    x0: usize,
    y0: usize,
    x1: usize,
    y1: usize,
    sigma: f32,
) -> (usize, usize, Vec<[f32; 4]>) {
    let k = ((sigma * 2.5).ceil() as i64).clamp(1, 32);
    let sigma = sigma.max(0.3);
    let weights: Vec<f32> = (-k..=k)
        .map(|i| {
            let t = i as f32 / sigma;
            (-0.5 * t * t).exp()
        })
        .collect();
    let sum: f32 = weights.iter().sum::<f32>().max(1e-6);
    let cols = (x1 - x0) + 2 * k as usize;
    let rows = y1 - y0;
    let at = |x: i64, y: i64| -> [f32; 4] {
        let xx = x.clamp(0, w as i64 - 1) as usize;
        let yy = y.clamp(0, h as i64 - 1) as usize;
        let i = (yy * w + xx) * 4;
        let a = px[i + 3] as f32 / 255.0;
        [
            px[i] as f32 / 255.0 * a,
            px[i + 1] as f32 / 255.0 * a,
            px[i + 2] as f32 / 255.0 * a,
            a,
        ]
    };
    // Horizontal pass.
    let mut hbuf = vec![[0.0f32; 4]; cols * rows];
    for (ry, y) in (y0..y1).enumerate() {
        for j in 0..cols {
            let lx = x0 as i64 + j as i64 - k;
            let mut acc = [0.0f32; 4];
            for t in -k..=k {
                let wt = weights[(t + k) as usize];
                let c = at(lx + t, y as i64);
                acc[0] += c[0] * wt;
                acc[1] += c[1] * wt;
                acc[2] += c[2] * wt;
                acc[3] += c[3] * wt;
            }
            hbuf[ry * cols + j] = acc;
        }
    }
    // Vertical pass.
    let mut out = vec![[0.0f32; 4]; cols * rows];
    let norm = sum * sum;
    for ry in 0..rows {
        for j in 0..cols {
            let mut acc = [0.0f32; 4];
            for t in -k..=k {
                let wt = weights[(t + k) as usize];
                let sy = (ry as i64 + t).clamp(0, rows as i64 - 1) as usize;
                let c = hbuf[sy * cols + j];
                acc[0] += c[0] * wt;
                acc[1] += c[1] * wt;
                acc[2] += c[2] * wt;
                acc[3] += c[3] * wt;
            }
            out[ry * cols + j] = [acc[0] / norm, acc[1] / norm, acc[2] / norm, acc[3] / norm];
        }
    }
    (k as usize, cols, out)
}

/// One 模糊 dab: blurs the pixels under the stamp with a Gaussian kernel whose radius scales
/// with the brush size and 滤镜强度 (`filter_strength`). The blurred pixels are blended back by
/// the dab's soft coverage × alpha, so the stroke accumulates a real Gaussian blur.
fn blur_single(
    layer: &mut Layer,
    ctx: &DabCtx,
    cx: f32,
    cy: f32,
    radius: f32,
    params: &BrushParams,
    alpha: f32,
    angle_rad: f32,
) -> Option<BBox> {
    let w = ctx.w;
    let h = ctx.h;
    let strength = params.filter_strength.clamp(0.0, 4.0);
    if strength <= 0.001 || alpha <= 0.0005 {
        return None;
    }
    let r = radius.max(1.0);
    let aspect = params.roundness.max(0.05);
    let reach = r + 1.0;
    let x0 = ((cx - reach).floor() as i64).max(0) as usize;
    let y0 = ((cy - reach).floor() as i64).max(0) as usize;
    let x1 = ((cx + reach).ceil() as i64).min(w as i64).max(0) as usize;
    let y1 = ((cy + reach).ceil() as i64).min(h as i64).max(0) as usize;
    if x0 >= x1 || y0 >= y1 {
        return None;
    }
    let sigma = (r * 0.22 * strength.sqrt()).clamp(0.8, 16.0);
    let (k, cols, blurred) = gaussian_window(&layer.px, w, h, x0, y0, x1, y1, sigma);
    let (sin_a, cos_a) = angle_rad.sin_cos();
    let hd = params.hardness.clamp(0.0, 0.98);
    let grain = params.grain;
    let gscale = params.grain_scale;
    let px = &mut layer.px;
    let mut touched: Option<BBox> = None;
    for y in y0..y1 {
        let ry_idx = y - y0;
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
            let mut cov = t * t * (3.0 - 2.0 * t);
            if grain > 0.0 {
                cov *= 1.0 - grain * grain_at(x as i32, y as i32, gscale);
            }
            let a = (cov * alpha).clamp(0.0, 1.0);
            if a <= 0.0008 {
                continue;
            }
            let b = blurred[ry_idx * cols + (x - x0) + k];
            let i = (y * w + x) * 4;
            let da = px[i + 3] as f32 / 255.0;
            let dpr = px[i] as f32 / 255.0 * da;
            let dpg = px[i + 1] as f32 / 255.0 * da;
            let dpb = px[i + 2] as f32 / 255.0 * da;
            let oa = b[3] * a + da * (1.0 - a);
            if oa <= 0.001 {
                continue;
            }
            let or = (b[0] * a + dpr * (1.0 - a)) / oa;
            let og = (b[1] * a + dpg * (1.0 - a)) / oa;
            let ob = (b[2] * a + dpb * (1.0 - a)) / oa;
            let nr = (or.clamp(0.0, 1.0) * 255.0 + 0.5) as u8;
            let ng = (og.clamp(0.0, 1.0) * 255.0 + 0.5) as u8;
            let nb = (ob.clamp(0.0, 1.0) * 255.0 + 0.5) as u8;
            let na = (oa.clamp(0.0, 1.0) * 255.0 + 0.5) as u8;
            if px[i] != nr || px[i + 1] != ng || px[i + 2] != nb || px[i + 3] != na {
                px[i] = nr;
                px[i + 1] = ng;
                px[i + 2] = nb;
                px[i + 3] = na;
                union(&mut touched, (x, y, x + 1, y + 1));
            }
        }
    }
    touched
}

/// One 锐化 dab: unsharp-mask sharpening (`dst + amount × (dst − blurred)`) on the
/// premultiplied RGBA of the pixels under the stamp (alpha included, so antialiased edges of
/// soft strokes sharpen as well), blended back by the dab coverage.
fn sharpen_single(
    layer: &mut Layer,
    ctx: &DabCtx,
    cx: f32,
    cy: f32,
    radius: f32,
    params: &BrushParams,
    alpha: f32,
    angle_rad: f32,
) -> Option<BBox> {
    let w = ctx.w;
    let h = ctx.h;
    let strength = params.filter_strength.clamp(0.0, 4.0);
    if strength <= 0.001 || alpha <= 0.0005 {
        return None;
    }
    let r = radius.max(1.0);
    let aspect = params.roundness.max(0.05);
    let reach = r + 1.0;
    let x0 = ((cx - reach).floor() as i64).max(0) as usize;
    let y0 = ((cy - reach).floor() as i64).max(0) as usize;
    let x1 = ((cx + reach).ceil() as i64).min(w as i64).max(0) as usize;
    let y1 = ((cy + reach).ceil() as i64).min(h as i64).max(0) as usize;
    if x0 >= x1 || y0 >= y1 {
        return None;
    }
    let sigma = (r * 0.10 * strength.sqrt()).clamp(0.6, 4.0);
    let (k, cols, blurred) = gaussian_window(&layer.px, w, h, x0, y0, x1, y1, sigma);
    let amount = (0.45 + 0.55 * strength).min(2.6);
    let (sin_a, cos_a) = angle_rad.sin_cos();
    let hd = params.hardness.clamp(0.0, 0.98);
    let px = &mut layer.px;
    let mut touched: Option<BBox> = None;
    for y in y0..y1 {
        let ry_idx = y - y0;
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
            let a = (cov * alpha).clamp(0.0, 1.0);
            if a <= 0.0008 {
                continue;
            }
            let i = (y * w + x) * 4;
            // Work in premultiplied RGBA: soft brush edges on transparent layers live in the
            // alpha channel (e.g. black paint has RGB 0 everywhere), so the alpha edge must be
            // sharpened too or the unsharp mask would be a no-op on antialiased strokes.
            let da = px[i + 3] as f32 / 255.0;
            let dpr = px[i] as f32 / 255.0 * da;
            let dpg = px[i + 1] as f32 / 255.0 * da;
            let dpb = px[i + 2] as f32 / 255.0 * da;
            if da <= 0.002 && dpr <= 0.002 && dpg <= 0.002 && dpb <= 0.002 {
                continue;
            }
            let b = blurred[ry_idx * cols + (x - x0) + k];
            let spr = (dpr + amount * (dpr - b[0])).clamp(0.0, 1.0);
            let spg = (dpg + amount * (dpg - b[1])).clamp(0.0, 1.0);
            let spb = (dpb + amount * (dpb - b[2])).clamp(0.0, 1.0);
            let sa = (da + amount * (da - b[3])).clamp(0.0, 1.0);
            // Blend the sharpened result back by the dab coverage × alpha.
            let npr = dpr + (spr - dpr) * a;
            let npg = dpg + (spg - dpg) * a;
            let npb = dpb + (spb - dpb) * a;
            let na = da + (sa - da) * a;
            let (nr, ng, nb, na8) = if na <= 0.002 {
                (0u8, 0u8, 0u8, 0u8)
            } else {
                (
                    ((npr / na).clamp(0.0, 1.0) * 255.0 + 0.5) as u8,
                    ((npg / na).clamp(0.0, 1.0) * 255.0 + 0.5) as u8,
                    ((npb / na).clamp(0.0, 1.0) * 255.0 + 0.5) as u8,
                    (na.clamp(0.0, 1.0) * 255.0 + 0.5) as u8,
                )
            };
            if px[i] != nr || px[i + 1] != ng || px[i + 2] != nb || px[i + 3] != na8 {
                px[i] = nr;
                px[i + 1] = ng;
                px[i + 2] = nb;
                px[i + 3] = na8;
                union(&mut touched, (x, y, x + 1, y + 1));
            }
        }
    }
    touched
}

/// Symmetry mode used while stamping brush dabs.
/// `X` mirrors across the horizontal centre line (top/bottom), `Y` across the vertical
/// centre line (left/right), `Radial` stamps the 4-way mirrored set.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum SymMode {
    Off,
    X,
    Y,
    Radial,
}

impl SymMode {
    pub fn from_code(v: u8) -> Self {
        match v {
            1 => Self::Y,
            2 => Self::X,
            3 => Self::Radial,
            _ => Self::Off,
        }
    }
}

pub struct Stroke {
    pub blend: DabBlend,
    pub params: BrushParams,
    pub rgb: [f32; 3],
    pub opacity: f32,
    pub active: bool,
    pub start: (f32, f32),
    /// Last point dabs were spaced from (used for the spacing residual).
    pub last: (f32, f32),
    /// Last raw input point (control point of the pending quadratic segment).
    pub prev_in: (f32, f32),
    /// Current end of the smoothed path (a midpoint between consecutive raw inputs).
    pub cur: (f32, f32),
    pub residual: f32,
    /// Previous dab centre used by the smudge displacement vector.
    pub smudge_last: Option<(f32, f32)>,
    pub rng: Rng,
    pub angle_rad: f32,
    pub bbox: Option<BBox>,
    pub sym_mode: SymMode,
    pub stamp: Option<std::sync::Arc<StampTex>>,
    /// Current pen pressure (0..=1); set by the input layer before each segment.
    pub pressure: f32,
    /// Pressure at the previous dab position (interpolated along each segment).
    pub pressure_prev: f32,
    /// Minimum diameter multiplier at zero pressure (1.0 = pressure does not scale size).
    pub pressure_size_min: f32,
    /// Minimum opacity multiplier at zero pressure (1.0 = pressure does not scale opacity).
    pub pressure_alpha_min: f32,
    /// Pending raw input points held back so the tail can be tapered on release.
    pub tail: std::collections::VecDeque<(f32, f32)>,
    /// Taper-out length in canvas pixels (0 = off).
    pub tail_len: f32,
    /// Taper-in length in canvas pixels (0 = off).
    pub taper_in_len: f32,
    /// Distance painted so far (drives the taper-in envelope).
    pub ink_dist: f32,
    /// Current width multiplier applied to dabs (taper-in × taper-out).
    pub cur_scale: f32,
    /// Width multiplier at the end of the previous emitted segment (for smooth interpolation).
    pub scale_prev: f32,
    /// Smoothed pointer speed for the speed → size modulation (0..1).
    pub speed: f32,
    /// Direction of the stroke so far (radians), used by the angle-follow modulation.
    pub dir_angle: f32,
    /// Pen tilt as 0 = 水平 .. 1 = 垂直 (CSP 倾斜 axis); mouse input stays upright (1.0).
    pub tilt: f32,
    /// Azimuth of the pen tilt in radians (0 = along +x); reserved for direction-aware sources.
    pub tilt_dir: f32,
    /// View zoom at stroke start (used by 以画面尺寸指定: size is divided by it).
    pub zoom: f32,
}

/// Narrowest width multiplier at the tapered ends of a stroke.
const TAPER_MIN: f32 = 0.12;

#[inline]
fn taper_smooth(t: f32) -> f32 {
    let t = t.clamp(0.0, 1.0);
    t * t * (3.0 - 2.0 * t)
}

/// Taper envelope curve selected by `shape` (CSP-style 笔锋曲线).
#[inline]
fn taper_curve(t: f32, shape: u8) -> f32 {
    let t = t.clamp(0.0, 1.0);
    match shape {
        1 => t,
        2 => t * t,
        _ => taper_smooth(t),
    }
}

impl Stroke {
    pub fn new(params: &BrushParams, color: [u8; 3], opacity: f32, seed: u64, sym: bool) -> Self {
        let angle_rad = params.angle.to_radians();
        let clamped = params.clamped();
        let span = clamped.size * 3.0 + 14.0;
        let taper_in_len = if clamped.taper_in > 0.01 { (clamped.taper_in * span).max(4.0) } else { 0.0 };
        let tail_len = if clamped.taper_out > 0.01 { (clamped.taper_out * span).max(6.0) } else { 0.0 };
        Self {
            sym_mode: if sym { SymMode::Y } else { SymMode::Off },
            blend: clamped.blend,
            params: clamped,
            rgb: [color[0] as f32 / 255.0, color[1] as f32 / 255.0, color[2] as f32 / 255.0],
            opacity: opacity.clamp(0.0, 1.0),
            active: false,
            start: (0.0, 0.0),
            last: (0.0, 0.0),
            prev_in: (0.0, 0.0),
            cur: (0.0, 0.0),
            residual: 0.0,
            smudge_last: None,
            rng: Rng::new(seed),
            angle_rad,
            bbox: None,
            stamp: None,
            pressure: 1.0,
            pressure_prev: 1.0,
            pressure_size_min: 1.0,
            pressure_alpha_min: 1.0,
            tail: std::collections::VecDeque::new(),
            tail_len,
            taper_in_len,
            ink_dist: 0.0,
            cur_scale: 1.0,
            scale_prev: 1.0,
            speed: 0.0,
            dir_angle: angle_rad,
            tilt: 1.0,
            tilt_dir: 0.0,
            zoom: 1.0,
        }
    }

    /// Width multiplier for the taper-in envelope at painted distance `d`.
    fn scale_in_at(&self, d: f32) -> f32 {
        if self.taper_in_len <= 0.5 {
            1.0
        } else {
            TAPER_MIN + (1.0 - TAPER_MIN) * taper_curve(d / self.taper_in_len, self.params.taper_shape)
        }
    }

    /// Smoothed pointer speed for the speed → size modulation (0 = slow, 1 = fast).
    pub fn set_speed(&mut self, speed: f32) {
        self.speed = speed.clamp(0.0, 1.0);
    }

    /// Pen tilt for the next segment: `tilt` is 0 = 水平 .. 1 = 垂直 (CSP 倾斜 graph axis),
    /// `dir` the tilt azimuth in radians.
    pub fn set_tilt(&mut self, tilt: f32, dir: f32) {
        self.tilt = tilt.clamp(0.0, 1.0);
        self.tilt_dir = dir;
    }

    /// Canvas view zoom at the start of the stroke (for 以画面尺寸指定).
    pub fn set_zoom(&mut self, zoom: f32) {
        self.zoom = zoom.clamp(0.05, 64.0);
    }

    /// Effective brush diameter in canvas pixels: constant on screen when 以画面尺寸指定 is on.
    pub fn eff_size(&self) -> f32 {
        let z = if self.params.screen_size { self.zoom.max(0.05) } else { 1.0 };
        self.params.size / z
    }

    /// 最低 1 像素 floor for the dab radius.
    fn min_radius(&self) -> f32 {
        if self.params.min_one_px { 0.5 } else { 0.12 }
    }

    /// CSP 连续喷绘: deposit one more dab at the current position (the app loop calls this while
    /// the pen rests on the canvas).
    pub fn tick(&mut self, layer: &mut Layer, ctx: &DabCtx) -> Option<BBox> {
        if !self.active {
            return None;
        }
        let (x, y) = self.last;
        let p = self.pressure;
        self.one_dab(layer, ctx, x, y, p)
    }

    /// Set the pen pressure for the next segment (0..=1). Mouse input stays at 1.0.
    pub fn set_pressure(&mut self, p: f32) {
        self.pressure = p.clamp(0.0, 1.0);
    }

    /// Configure how pressure modulates the stroke: `size_min` / `alpha_min` are the
    /// multipliers at zero pressure (1.0 disables that channel).
    pub fn set_pressure_response(&mut self, size_min: f32, alpha_min: f32) {
        // Per-brush minimums (set from the brush property window) override the app-wide
        // preference; the per-brush pressure strength (0..1) scales the response curve.
        let bsize = if self.params.pressure_size_min > 0.001 {
            self.params.pressure_size_min
        } else {
            size_min
        };
        let balpha = if self.params.pressure_alpha_min > 0.001 {
            self.params.pressure_alpha_min
        } else {
            alpha_min
        };
        let ps = self.params.pressure_size.clamp(0.0, 1.0);
        let pa = self.params.pressure_opacity.clamp(0.0, 1.0);
        self.pressure_size_min = (1.0 - (1.0 - bsize.clamp(0.02, 1.0)) * ps).clamp(0.02, 1.0);
        self.pressure_alpha_min = (1.0 - (1.0 - balpha.clamp(0.02, 1.0)) * pa).clamp(0.02, 1.0);
    }

    /// Set the symmetry mode used by subsequent dabs (X / Y / Radial 4-way mirror).
    pub fn set_sym_mode(&mut self, mode: SymMode) {
        self.sym_mode = mode;
    }

    /// Attach (or clear) an image stamp; when set the dab coverage comes from the stamp texture.
    pub fn set_stamp(&mut self, stamp: Option<std::sync::Arc<StampTex>>) {
        self.stamp = stamp;
    }

    pub fn begin(&mut self, layer: &mut Layer, ctx: &DabCtx, x: f32, y: f32) {
        self.active = true;
        self.start = (x, y);
        self.last = (x, y);
        self.prev_in = (x, y);
        self.cur = (x, y);
        self.residual = 0.0;
        self.smudge_last = Some((x, y));
        self.bbox = None;
        self.pressure_prev = self.pressure;
        self.tail.clear();
        self.ink_dist = 0.0;
        self.cur_scale = self.scale_in_at(0.0);
        self.scale_prev = self.cur_scale;
        if let Some(b) = self.one_dab(layer, ctx, x, y, self.pressure) {
            union(&mut self.bbox, b);
        }
    }

    /// Continue the stroke to the next input point `(x, y)`.
    ///
    /// Consecutive inputs are joined with a midpoint quadratic spline: the path runs from the
    /// previous midpoint through the previous input (used as control point) to the midpoint
    /// between the previous input and the new one. This cuts every corner smoothly and keeps
    /// the direction continuous, so thin brushes no longer show straight polyline segments
    /// between sparse pointer samples. The last half segment is completed by [`Stroke::finish`].
    ///
    /// When the brush has a taper-out (收笔收尖), the newest inputs are held in a small queue
    /// and only flushed once the pointer is far enough ahead; `finish()` then draws that tail
    /// with a shrinking width so the stroke ends in a clean point that follows the real path.
    pub fn to(&mut self, layer: &mut Layer, ctx: &DabCtx, x: f32, y: f32) {
        if !self.active {
            self.begin(layer, ctx, x, y);
            return;
        }
        if self.tail_len > 0.5 {
            self.tail.push_back((x, y));
            loop {
                let n = self.tail.len();
                if n < 2 {
                    break;
                }
                let mut len = 0.0f32;
                let mut px = self.cur;
                for q in &self.tail {
                    len += (q.0 - px.0).hypot(q.1 - px.1);
                    px = *q;
                }
                if len <= self.tail_len {
                    break;
                }
                let p = self.tail.pop_front().unwrap();
                self.raw_to(layer, ctx, p.0, p.1, None);
            }
            return;
        }
        self.raw_to(layer, ctx, x, y, None);
    }

    /// Feed one raw input point into the midpoint spline, optionally forcing a width multiplier.
    fn raw_to(&mut self, layer: &mut Layer, ctx: &DabCtx, x: f32, y: f32, forced: Option<f32>) {
        let c = self.prev_in;
        if (c.0 - x).abs() < 0.05 && (c.1 - y).abs() < 0.05 {
            if let Some(f) = forced {
                self.cur_scale = f;
                self.scale_prev = f;
            }
            return;
        }
        let p0 = self.cur;
        let mid = ((c.0 + x) * 0.5, (c.1 + y) * 0.5);
        self.emit_quad(layer, ctx, p0, c, mid, forced);
        self.cur = mid;
        self.prev_in = (x, y);
        if let Some(f) = forced {
            self.cur_scale = f;
            self.scale_prev = f;
        }
    }

    /// Complete the pending half segment up to the final input point (call on pointer up).
    /// For brushes with taper-out the held-back tail is drawn here with a shrinking width.
    pub fn finish(&mut self, layer: &mut Layer, ctx: &DabCtx) {
        if !self.active {
            return;
        }
        if self.tail_len > 0.5 && !self.tail.is_empty() {
            // Rebuild the still-pending path (from `cur` through the last control point to the
            // release point) as a dense polyline. The taper envelope is then applied strictly over
            // the last `tail_len` pixels, so sparse/fast pointer samples no longer leave a whole
            // half-segment pale or dotted, and the tail stays continuous.
            let pts: Vec<(f32, f32)> = self.tail.drain(..).collect();
            let mut segs: Vec<((f32, f32), (f32, f32), (f32, f32))> = Vec::new();
            let mut cur = self.cur;
            let mut prev = self.prev_in;
            for p in &pts {
                if (prev.0 - p.0).abs() < 0.05 && (prev.1 - p.1).abs() < 0.05 {
                    continue;
                }
                let mid = ((prev.0 + p.0) * 0.5, (prev.1 + p.1) * 0.5);
                segs.push((cur, prev, mid));
                cur = mid;
                prev = *p;
            }
            if (cur.0 - prev.0).abs() > 0.01 || (cur.1 - prev.1).abs() > 0.01 {
                segs.push((cur, prev, prev));
                cur = prev;
            }
            if segs.is_empty() {
                self.cur = cur;
                self.prev_in = prev;
                self.last = cur;
                return;
            }
            let mut poly: Vec<(f32, f32)> = vec![segs[0].0];
            for (p0, c, p2) in &segs {
                let len = (c.0 - p0.0).hypot(c.1 - p0.1) + (p2.0 - c.0).hypot(p2.1 - c.1);
                if len < 0.05 {
                    continue;
                }
                let steps = ((len / 1.0).ceil() as usize).clamp(2, 2048);
                for i in 1..=steps {
                    let t = i as f32 / steps as f32;
                    let mt = 1.0 - t;
                    let x = mt * mt * p0.0 + 2.0 * mt * t * c.0 + t * t * p2.0;
                    let y = mt * mt * p0.1 + 2.0 * mt * t * c.1 + t * t * p2.1;
                    poly.push((x, y));
                }
            }
            if poly.len() < 2 {
                self.cur = poly[0];
                self.prev_in = poly[0];
                self.last = poly[0];
                self.cur_scale = TAPER_MIN;
                self.scale_prev = TAPER_MIN;
                return;
            }
            let mut total = 0.0f32;
            let mut cum: Vec<f32> = Vec::with_capacity(poly.len());
            cum.push(0.0);
            for i in 1..poly.len() {
                total += (poly[i].0 - poly[i - 1].0).hypot(poly[i].1 - poly[i - 1].1);
                cum.push(total);
            }
            let tail_len = self.tail_len.min(total).max(0.001);
            let last_idx = poly.len() - 1;
            // continue evenly-spaced dabs from the last painted position
            self.last = poly[0];
            self.pressure_prev = self.pressure;
            self.cur_scale = 1.0;
            self.scale_prev = 1.0;
            for i in 1..poly.len() {
                let remaining = (total - cum[i]).max(0.0);
                let t = (remaining / tail_len).clamp(0.0, 1.0);
                let sc = TAPER_MIN + (1.0 - TAPER_MIN) * taper_curve(t, self.params.taper_shape);
                let sc = if i == last_idx { TAPER_MIN } else { sc };
                self.cur_scale = sc;
                self.emit_to(layer, ctx, poly[i].0, poly[i].1, Some(sc));
                self.cur_scale = sc;
                self.scale_prev = sc;
            }
            self.cur = poly[last_idx];
            self.prev_in = self.cur;
            self.last = self.cur;
            self.cur_scale = TAPER_MIN;
            self.scale_prev = TAPER_MIN;
            return;
        }
        let c = self.prev_in;
        let p0 = self.cur;
        if (p0.0 - c.0).abs() > 0.01 || (p0.1 - c.1).abs() > 0.01 {
            self.emit_quad(layer, ctx, p0, c, c, None);
            self.cur = c;
            self.last = c;
        }
    }

    /// Lay dabs along one quadratic Bezier `p0 -> (control) c -> p2`.
    fn emit_quad(
        &mut self,
        layer: &mut Layer,
        ctx: &DabCtx,
        p0: (f32, f32),
        c: (f32, f32),
        p2: (f32, f32),
        forced: Option<f32>,
    ) {
        let len = (c.0 - p0.0).hypot(c.1 - p0.1) + (p2.0 - c.0).hypot(p2.1 - c.1);
        if len < 0.05 {
            return;
        }
        let steps = ((len / 2.5).ceil() as usize).clamp(2, 512);
        for i in 1..=steps {
            let t = i as f32 / steps as f32;
            let mt = 1.0 - t;
            let x = mt * mt * p0.0 + 2.0 * mt * t * c.0 + t * t * p2.0;
            let y = mt * mt * p0.1 + 2.0 * mt * t * c.1 + t * t * p2.1;
            self.emit_to(layer, ctx, x, y, forced);
        }
    }

    /// Leave evenly spaced dabs along the straight segment from `last` to `(x, y)`.
    fn emit_to(&mut self, layer: &mut Layer, ctx: &DabCtx, x: f32, y: f32, forced: Option<f32>) {
        if !self.active {
            self.begin(layer, ctx, x, y);
            return;
        }
        let (lx, ly) = self.last;
        let dx = x - lx;
        let dy = y - ly;
        let dist = (dx * dx + dy * dy).sqrt();
        if dist < 1e-4 {
            // Only guard the degenerate zero-length case here. Small steps (the dense end of a
            // quadratic spline or near-duplicate inputs) must still run through the spacing
            // logic below, otherwise the spacing residual stalls and the final dab of a tapered
            // tail is never emitted — leaving the very tip of a fast, wide stroke blank.
            self.last = (x, y);
            return;
        }
        let nx = dx / dist;
        let ny = dy / dist;
        // Track the stroke direction for the angle-follow modulation (smoothly).
        let da_new = dy.atan2(dx);
        let mut d = da_new - self.dir_angle;
        while d > std::f32::consts::PI {
            d -= std::f32::consts::TAU;
        }
        while d < -std::f32::consts::PI {
            d += std::f32::consts::TAU;
        }
        self.dir_angle += d * 0.55;
        let p_from = self.pressure_prev;
        let p_to = self.pressure;
        let s_from = self.scale_prev;
        let s_to = match forced {
            Some(f) => f,
            None => self.scale_in_at(self.ink_dist + dist),
        };
        // Dab spacing must follow the *effective* stamp radius (pen pressure + taper envelope),
        // otherwise a shrinking 0.1x taper tail or a sub-pixel thin brush is still stepped at the
        // full nominal diameter and breaks up into isolated dots when moving fast.
        let size_eff = self.eff_size();
        let r_eff = (size_eff * 0.5)
            * (self.pressure_size_min + (1.0 - self.pressure_size_min) * p_from.min(p_to))
            * s_from.min(s_to).clamp(TAPER_MIN, 1.0);
        let r_eff = r_eff.max(0.5);
        let spacing = self.params.spacing.max(0.02);
        let mut step = (size_eff * spacing).clamp(0.2, 600.0);
        // Guarantee stamp overlap for continuous brushes (spacing <= 0.5) even when the
        // effective radius shrinks (pressure / taper). Presets with spacing > 0.5 are intentional
        // dotted brushes and keep their full spacing.
        if spacing <= 0.5 {
            step = step.min((2.0 * r_eff * 0.85).max(0.25));
        }
        let mut traveled = step - self.residual.min(step);
        while traveled <= dist {
            let px = lx + nx * traveled;
            let py = ly + ny * traveled;
            // Interpolate pen pressure and the width envelope along the segment.
            let along = (traveled / dist).clamp(0.0, 1.0);
            let press = p_from + (p_to - p_from) * along;
            self.cur_scale = s_from + (s_to - s_from) * along;
            if let Some(b) = self.one_dab(layer, ctx, px, py, press) {
                union(&mut self.bbox, b);
            }
            traveled += step;
        }
        self.ink_dist += dist;
        self.cur_scale = s_to;
        self.scale_prev = s_to;
        self.residual = dist - (traveled - step);
        self.last = (x, y);
        self.pressure_prev = p_to;
    }

    fn one_dab(&mut self, layer: &mut Layer, ctx: &DabCtx, x: f32, y: f32, press: f32) -> Option<BBox> {
        let size_eff = self.eff_size();
        let min_r = self.min_radius();
        let mut r = size_eff * 0.5;
        if self.params.size_jitter > 0.0 {
            let j = self.params.size_jitter;
            r *= 1.0 - j * self.rng.f32() * 0.85;
            r = r.max(0.3);
        }
        // Pen pressure: shrinks the stamp diameter and/or thins opacity towards the minimums.
        // CSP-style pressure curve: the raw pressure is first shaped by an exponent so a light
        // touch can start softer (curve < 1) or harder (curve > 1) without changing the range.
        let press_raw = press.clamp(0.0, 1.0);
        let curve = self.params.pressure_curve.clamp(0.25, 4.0);
        let press = if (curve - 1.0).abs() > 0.01 { press_raw.powf(curve) } else { press_raw };
        // CSP 控制源 (round-14): a channel with any bound source (笔压 / 倾斜 / 速度 / 随机)
        // takes over from the legacy single-field formulas; unbound channels keep the old path.
        let dyns = self.params.dyns;
        // 速度值的环境补偿: scale the speed input before every speed curve.
        let speed_in = (self.speed.clamp(0.0, 1.0) * self.params.speed_scale).clamp(0.0, 1.0);
        let dyn_inp = DynInputs {
            pressure: press_raw,
            tilt: self.tilt.clamp(0.0, 1.0),
            speed: speed_in,
        };
        let size_scale = if dyns.size.any_on() {
            dyns.size.factor_with(&dyn_inp, || self.rng.f32())
        } else {
            let legacy_alpha = self.pressure_size_min + (1.0 - self.pressure_size_min) * press;
            // CSP-style speed → size: fast strokes thin out (最多 60%).
            legacy_alpha * (1.0 - self.params.speed_size * 0.6 * speed_in)
        };
        r *= size_scale;
        // Taper-envelope multiplier (start / end of the stroke narrows).
        r = (r * self.cur_scale.clamp(TAPER_MIN, 1.0)).max(min_r);
        let mut flow = self.params.flow;
        if dyns.density.any_on() {
            flow *= dyns.density.factor_with(&dyn_inp, || self.rng.f32());
        }
        if self.params.flow_jitter > 0.0 {
            flow *= 1.0 - self.params.flow_jitter * self.rng.f32() * 0.8;
        }
        let mut angle = self.angle_rad;
        if dyns.angle.any_on() {
            // 50% = no rotation; 0% = -180°, 100% = +180° (max may exceed 100% → multiple turns).
            let k = dyns.angle.factor_with(&dyn_inp, || self.rng.f32());
            angle += (k - 0.5) * std::f32::consts::TAU;
        }
        let follow = if self.params.rotation_motion == 1 {
            1.0
        } else {
            self.params.angle_follow.clamp(0.0, 1.0)
        };
        if follow > 0.0 {
            // Tip follows the stroke direction (e.g. calligraphy / chisel brushes).
            let mut d = self.dir_angle - self.angle_rad;
            while d > std::f32::consts::PI {
                d -= std::f32::consts::TAU;
            }
            while d < -std::f32::consts::PI {
                d += std::f32::consts::TAU;
            }
            angle += d * follow;
        }
        if self.params.rotation_motion == 2 {
            // Sketchbook 旋转动态：倾斜 — the nib turns with the pen's tilt azimuth; the
            // tilt sensitivity scales how quickly the tip reaches the tilt direction.
            let amount = ((1.0 - self.tilt.clamp(0.0, 1.0)) * self.params.tilt_factor).clamp(0.0, 1.0);
            angle += self.tilt_dir * amount;
        }
        if self.params.angle_jitter > 0.0 {
            angle += (self.rng.f32() - 0.5) * std::f32::consts::PI * self.params.angle_jitter;
        }
        let mut px = x;
        let mut py = y;
        let scatter_eff = if dyns.scatter.any_on() {
            self.params.scatter * dyns.scatter.factor_with(&dyn_inp, || self.rng.f32())
        } else {
            self.params.scatter
        };
        if scatter_eff > 0.0 {
            let s = scatter_eff * size_eff * 0.5;
            // Two samples per dab (keeps the legacy random sequence identical); 散布方向 picks
            // which axes they drive: 0 round, 1 horizontal, 2 vertical, 3 along the stroke.
            let a = self.rng.f32();
            let b = self.rng.f32();
            match self.params.scatter_dir {
                1 => px += (a - 0.5) * 2.0 * s,
                2 => py += (b - 0.5) * 2.0 * s,
                3 => {
                    let k = (a - 0.5) * 2.0 * s;
                    px += self.dir_angle.cos() * k;
                    py += self.dir_angle.sin() * k;
                }
                _ => {
                    px += (a - 0.5) * 2.0 * s;
                    py += (b - 0.5) * 2.0 * s;
                }
            }
        }
        let alpha_scale = if dyns.opacity.any_on() {
            dyns.opacity.factor_with(&dyn_inp, || self.rng.f32())
        } else {
            let legacy = self.pressure_alpha_min + (1.0 - self.pressure_alpha_min) * press;
            let speed_a = if self.params.speed_opacity > 0.0 {
                1.0 - self.params.speed_opacity * 0.7 * speed_in
            } else {
                1.0
            };
            legacy * speed_a
        };
        let mix_mul = if dyns.mix.any_on() {
            dyns.mix.factor_with(&dyn_inp, || self.rng.f32())
        } else {
            1.0
        };
        let mut alpha = (flow * self.opacity * alpha_scale).clamp(0.0, 1.0);
        // CSP 依间距调整笔刷浓度: with dense spacing many dabs overlap the same pixel, which
        // would otherwise multiply the opacity far beyond the set value. Invert the build-up so
        // the accumulated alpha over one stroke converges to the requested density.
        if self.params.density_by_spacing && self.params.spacing < 0.5 {
            let overlaps = (1.0 / self.params.spacing.max(0.02)).max(1.0);
            alpha = 1.0 - (1.0 - alpha).powf(1.0 / overlaps);
        }
        // 颜色变化：per-dab hue / saturation / brightness jitter (random, CSP 颜色变化).
        let mut dab_rgb = self.rgb;
        if self.params.hue_jitter > 0.001 || self.params.sat_jitter > 0.001 || self.params.bright_jitter > 0.001 {
            let h0 = (self.rng.f32() - 0.5) * 2.0 * self.params.hue_jitter;
            let s0 = (self.rng.f32() - 0.5) * 2.0 * self.params.sat_jitter;
            let v0 = (self.rng.f32() - 0.5) * 2.0 * self.params.bright_jitter;
            let (mut hh, mut ss, mut vv) = crate::app::rgb_to_hsv(self.rgb.map(|c| (c.clamp(0.0, 1.0) * 255.0 + 0.5) as u8));
            hh = (hh + h0).rem_euclid(1.0);
            ss = (ss + s0 * 0.5).clamp(0.0, 1.0);
            vv = (vv + v0 * 0.5).clamp(0.0, 1.0);
            let c = crate::app::hsv_to_rgb(hh, ss, vv);
            dab_rgb = [c[0] as f32 / 255.0, c[1] as f32 / 255.0, c[2] as f32 / 255.0];
        }
        let shift = if self.blend == DabBlend::Smudge {
            self.smudge_last.map(|(lx, ly)| (px - lx, py - ly))
        } else {
            None
        };
        let sym = self.sym_mode;
        let mut acc: Option<BBox> = None;
        {
            let blend = self.blend;
            let rgb = dab_rgb;
            let params = &self.params;
            let stamp = self.stamp.as_deref();
            let mut paint = |cx: f32, cy: f32, sh: Option<(f32, f32)>| -> Option<BBox> {
                match blend {
                    DabBlend::Paint | DabBlend::Erase => {
                        single_dab(layer, ctx, cx, cy, r, rgb, params, alpha, angle, stamp, mix_mul, 0)
                    }
                    DabBlend::Smudge => match sh {
                        Some(s) => smudge_single(layer, ctx, cx, cy, r, params, s, angle),
                        None => None,
                    },
                    DabBlend::Blur => blur_single(layer, ctx, cx, cy, r, params, alpha, angle),
                    DabBlend::Sharpen => sharpen_single(layer, ctx, cx, cy, r, params, alpha, angle),
                }
            };
            if let Some(b) = paint(px, py, shift) {
                union(&mut acc, b);
            }
            let mut mirrored = |cx: f32, cy: f32, fx: bool, fy: bool| {
                let msh = shift.map(|(sx, sy)| (if fx { -sx } else { sx }, if fy { -sy } else { sy }));
                if let Some(b) = paint(cx, cy, msh) {
                    union(&mut acc, b);
                }
            };
            let wf = ctx.w as f32;
            let hf = ctx.h as f32;
            match sym {
                SymMode::Off => {}
                SymMode::Y => {
                    if ctx.w > 1 {
                        mirrored(wf - px, py, true, false);
                    }
                }
                SymMode::X => {
                    if ctx.h > 1 {
                        mirrored(px, hf - py, false, true);
                    }
                }
                SymMode::Radial => {
                    if ctx.w > 1 {
                        mirrored(wf - px, py, true, false);
                    }
                    if ctx.h > 1 {
                        mirrored(px, hf - py, false, true);
                    }
                    if ctx.w > 1 && ctx.h > 1 {
                        mirrored(wf - px, hf - py, true, true);
                    }
                }
            }
        }
        if self.blend == DabBlend::Smudge {
            self.smudge_last = Some((px, py));
        }
        acc
    }
}

/// Render a small brush preview stroke into a tiny RGBA buffer (used by the library/palette icons).
pub fn preview_stroke(w: usize, h: usize, params: &BrushParams, rgb: [u8; 3]) -> Vec<u8> {
    preview_brush(w, h, params, rgb, None)
}

/// Like [`preview_stroke`], optionally rendering with an image stamp.
pub fn preview_brush(w: usize, h: usize, params: &BrushParams, rgb: [u8; 3], stamp: Option<&StampTex>) -> Vec<u8> {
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
        s.stamp = stamp.map(|st| std::sync::Arc::new(st.clone()));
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
        s.finish(&mut layer, &ctx);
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
        s.stamp = stamp.map(|st| std::sync::Arc::new(st.clone()));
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
        s.finish(&mut layer, &ctx);
        return layer.px;
    }

    if matches!(blend, DabBlend::Blur | DabBlend::Sharpen) {
        // Light checkerboard so the blur / sharpen effect is visible in the thumbnail.
        for y in 0..h {
            for x in 0..w {
                let i = (y * w + x) * 4;
                let tile = ((x / 7) + (y / 7)) % 2 == 0;
                let v = if tile { 226 } else { 250 };
                layer.px[i] = v;
                layer.px[i + 1] = v;
                layer.px[i + 2] = v;
                layer.px[i + 3] = 255;
            }
        }
        pr.opacity = 1.0;
        pr.flow = 0.95;
    }

    let mut s = Stroke::new(&pr, rgb, 1.0, 7, false);
    s.stamp = stamp.map(|st| std::sync::Arc::new(st.clone()));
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
    s.finish(&mut layer, &ctx);
    layer.px
}
