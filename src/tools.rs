//! Paint tools: selection masks, flood fill, gradient, shape rasterization, layer move.

use crate::doc::Layer;

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Tool {
    Brush,
    Eraser,
    Smudge,
    Pick,
    Bucket,
    Gradient,
    Line,
    Rect,
    Ellipse,
    SelectRect,
    SelectEllipse,
    Lasso,
    MagicWand,
    Move,
    Crop,
    Text,
    /// 柳叶笔 / 选区填充：drag a freehand loop and fill it with the foreground colour.
    LassoFill,
}

impl Tool {
    pub const ALL: [Tool; 17] = [
        Tool::Crop,
        Tool::SelectRect,
        Tool::SelectEllipse,
        Tool::Lasso,
        Tool::MagicWand,
        Tool::Move,
        Tool::Text,
        Tool::Brush,
        Tool::Eraser,
        Tool::Smudge,
        Tool::Bucket,
        Tool::Gradient,
        Tool::Line,
        Tool::Rect,
        Tool::Ellipse,
        Tool::Pick,
        Tool::LassoFill,
    ];
    pub fn label(self) -> &'static str {
        match self {
            Tool::Crop => "裁剪",
            Tool::SelectRect => "矩形选框",
            Tool::SelectEllipse => "椭圆选框",
            Tool::Lasso => "套索",
            Tool::MagicWand => "魔棒",
            Tool::Move => "移动图层",
            Tool::Text => "文本",
            Tool::Brush => "画笔",
            Tool::Eraser => "橡皮擦",
            Tool::Smudge => "涂抹",
            Tool::Bucket => "油漆桶",
            Tool::Gradient => "渐变",
            Tool::Line => "直线",
            Tool::Rect => "矩形",
            Tool::Ellipse => "椭圆",
            Tool::Pick => "吸管",
            Tool::LassoFill => "柳叶笔（套索填充）",
        }
    }
    pub fn hint(self) -> &'static str {
        match self {
            Tool::Crop => "拖出一个矩形，然后按 Enter 或点击“裁剪”按钮应用；按 Esc 取消",
            Tool::SelectRect => "拖动以框选；按住 Shift 加选，按住 Alt 减选；按 Ctrl+D 取消选择",
            Tool::SelectEllipse => "拖动以创建椭圆选区",
            Tool::Lasso => "拖动绘制任意形状来选取",
            Tool::MagicWand => "点击某个颜色区域进行选择",
            Tool::Move => "拖动以移动当前图层的像素",
            Tool::Text => "点击画布放置文字",
            Tool::Brush | Tool::Eraser | Tool::Smudge => "拖动即可绘画；按住 Shift 画直线，[ ] 调整画笔大小",
            Tool::Bucket => "点击以填充该区域（容差在“编辑 > 首选项”中设置）",
            Tool::Gradient => "从起点拖到终点；颜色从前景色渐变到透明",
            Tool::Line | Tool::Rect | Tool::Ellipse => "拖动以在当前图层上绘制形状",
            Tool::Pick => "点击以拾取画布上的颜色",
            Tool::LassoFill => "按住拖动画出闭合轮廓，松开即用前景色填充（柳叶笔 / 选区填充）",
        }
    }
    pub fn shortcut(self) -> &'static str {
        match self {
            Tool::Crop => "C",
            Tool::Brush => "B",
            Tool::Eraser => "",
            Tool::Smudge => "S",
            Tool::Pick => "I",
            Tool::Bucket => "F",
            Tool::Gradient => "G",
            Tool::Line => "L",
            Tool::Rect => "",
            Tool::Ellipse => "O",
            Tool::SelectRect => "M",
            Tool::SelectEllipse => "N",
            Tool::Lasso => "Q",
            Tool::MagicWand => "W",
            Tool::Move => "V",
            Tool::Text => "",
            Tool::LassoFill => "K",
        }
    }
}

pub type BBox = (usize, usize, usize, usize);

#[inline]
pub fn pixel_at(px: &[u8], w: usize, x: usize, y: usize) -> [u8; 4] {
    let i = (y * w + x) * 4;
    [px[i], px[i + 1], px[i + 2], px[i + 3]]
}

#[inline]
pub fn write_pixel(px: &mut [u8], w: usize, x: usize, y: usize, c: [u8; 4]) {
    let i = (y * w + x) * 4;
    px[i] = c[0];
    px[i + 1] = c[1];
    px[i + 2] = c[2];
    px[i + 3] = c[3];
}

/// Blend `rgb` with coverage `a` over the pixel at index `i` (straight RGBA).
#[inline]
pub fn blend_over(px: &mut [u8], i: usize, rgb: [f32; 3], a: f32) {
    if a <= 0.0005 {
        return;
    }
    let da = px[i + 3] as f32 / 255.0;
    let dr = px[i] as f32 / 255.0;
    let dg = px[i + 1] as f32 / 255.0;
    let db = px[i + 2] as f32 / 255.0;
    let oa = a + da * (1.0 - a);
    if oa <= 0.0 {
        return;
    }
    let rr = ((rgb[0] * a + dr * da * (1.0 - a)) / oa).clamp(0.0, 1.0);
    let gg = ((rgb[1] * a + dg * da * (1.0 - a)) / oa).clamp(0.0, 1.0);
    let bb = ((rgb[2] * a + db * da * (1.0 - a)) / oa).clamp(0.0, 1.0);
    px[i] = (rr * 255.0 + 0.5) as u8;
    px[i + 1] = (gg * 255.0 + 0.5) as u8;
    px[i + 2] = (bb * 255.0 + 0.5) as u8;
    px[i + 3] = (oa.clamp(0.0, 1.0) * 255.0 + 0.5) as u8;
}

#[inline]
fn allowed(selection: Option<&[u8]>, w: usize, x: usize, y: usize) -> bool {
    match selection {
        Some(m) => m.get(y * w + x).map_or(false, |v| *v > 127),
        None => true,
    }
}

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum SelectOp {
    Replace,
    Add,
    Subtract,
}

#[derive(Clone)]
pub struct Selection {
    pub mask: Vec<u8>,
    pub bounds: BBox,
    pub label: &'static str,
}

impl Selection {
    pub fn is_active(&self) -> bool {
        !self.mask.is_empty()
    }

    /// Recompute `bounds` after the mask was translated; drop the selection if it became empty.
    pub fn recompute_bounds(&mut self, w: usize, h: usize) {
        let n = w * h;
        if self.mask.len() != n {
            self.mask.clear();
            self.bounds = (0, 0, 0, 0);
            return;
        }
        let mut b: Option<(usize, usize, usize, usize)> = None;
        for y in 0..h {
            for x in 0..w {
                if self.mask[y * w + x] > 127 {
                    match &mut b {
                        None => b = Some((x, y, x + 1, y + 1)),
                        Some(o) => {
                            o.0 = o.0.min(x);
                            o.1 = o.1.min(y);
                            o.2 = o.2.max(x + 1);
                            o.3 = o.3.max(y + 1);
                        }
                    }
                }
            }
        }
        match b {
            Some(bb) => self.bounds = bb,
            None => {
                self.mask.clear();
                self.bounds = (0, 0, 0, 0);
            }
        }
    }
}

impl Selection {
    /// Wrap an arbitrary mask (empty → `None`), computing its bounds.
    pub fn from_mask(mask: Vec<u8>, w: usize, h: usize) -> Option<Selection> {
        if mask.len() != w * h {
            return None;
        }
        let mut sel = Selection { mask, bounds: (0, 0, 0, 0), label: "选区" };
        sel.recompute_bounds(w, h);
        if sel.is_active() {
            Some(sel)
        } else {
            None
        }
    }

    pub fn select_all(w: usize, h: usize) -> Selection {
        Selection { mask: vec![255; w * h], bounds: (0, 0, w, h), label: "选区" }
    }

    /// Add another mask to this selection (Shift-drag / "add to selection").
    pub fn union_with(&mut self, other: &[u8], w: usize, h: usize) {
        if self.mask.len() == w * h && other.len() == w * h {
            for (a, b) in self.mask.iter_mut().zip(other.iter()) {
                if *b > 127 {
                    *a = 255;
                }
            }
            self.recompute_bounds(w, h);
        }
    }

    /// Cut another mask out of this selection (Alt-drag / "subtract from selection").
    pub fn subtract_mask(&mut self, other: &[u8], w: usize, h: usize) {
        if self.mask.len() == w * h && other.len() == w * h {
            for (a, b) in self.mask.iter_mut().zip(other.iter()) {
                if *b > 127 {
                    *a = 0;
                }
            }
            self.recompute_bounds(w, h);
        }
    }

    /// Flip the selection: everything outside it becomes selected.
    pub fn invert(&mut self, w: usize, h: usize) {
        if self.mask.len() == w * h {
            for v in self.mask.iter_mut() {
                *v = if *v > 127 { 0 } else { 255 };
            }
            self.recompute_bounds(w, h);
        }
    }
}

/// Combine an existing selection with a freshly drawn one according to the modifier keys.
pub fn combine_selection(
    existing: Option<Selection>,
    new: Option<Selection>,
    op: SelectOp,
    w: usize,
    h: usize,
) -> Option<Selection> {
    match op {
        SelectOp::Replace => new,
        SelectOp::Add => match (existing, new) {
            (Some(mut e), Some(n)) => {
                e.union_with(&n.mask, w, h);
                if e.is_active() { Some(e) } else { None }
            }
            (Some(e), None) => Some(e),
            (None, n) => n,
        },
        SelectOp::Subtract => match (existing, new) {
            (Some(mut e), Some(n)) => {
                e.subtract_mask(&n.mask, w, h);
                if e.is_active() { Some(e) } else { None }
            }
            (Some(e), None) => Some(e),
            (None, _) => None,
        },
    }
}

pub fn rect_selection(w: usize, h: usize, x0: f32, y0: f32, x1: f32, y1: f32) -> Option<Selection> {
    let ax = x0.min(x1).floor().clamp(0.0, w as f32) as usize;
    let ay = y0.min(y1).floor().clamp(0.0, h as f32) as usize;
    let bx = x0.max(x1).ceil().clamp(0.0, w as f32) as usize;
    let by = y0.max(y1).ceil().clamp(0.0, h as f32) as usize;
    if bx <= ax || by <= ay {
        return None;
    }
    let mut mask = vec![0u8; w * h];
    for y in ay..by {
        for x in ax..bx {
            mask[y * w + x] = 255;
        }
    }
    Some(Selection { mask, bounds: (ax, ay, bx, by), label: "矩形" })
}

pub fn ellipse_selection(w: usize, h: usize, x0: f32, y0: f32, x1: f32, y1: f32) -> Option<Selection> {
    let ax = x0.min(x1).floor().clamp(0.0, w as f32) as usize;
    let ay = y0.min(y1).floor().clamp(0.0, h as f32) as usize;
    let bx = x0.max(x1).ceil().clamp(0.0, w as f32) as usize;
    let by = y0.max(y1).ceil().clamp(0.0, h as f32) as usize;
    if bx <= ax + 1 || by <= ay + 1 {
        return None;
    }
    let cx = (ax + bx) as f32 * 0.5;
    let cy = (ay + by) as f32 * 0.5;
    let rx = (bx - ax) as f32 * 0.5;
    let ry = (by - ay) as f32 * 0.5;
    let mut mask = vec![0u8; w * h];
    for y in ay..by {
        for x in ax..bx {
            let dx = (x as f32 + 0.5 - cx) / rx;
            let dy = (y as f32 + 0.5 - cy) / ry;
            if dx * dx + dy * dy <= 1.0 {
                mask[y * w + x] = 255;
            }
        }
    }
    Some(Selection { mask, bounds: (ax, ay, bx, by), label: "椭圆" })
}

pub fn polygon_selection(w: usize, h: usize, pts: &[(f32, f32)]) -> Option<Selection> {
    if pts.len() < 3 {
        return None;
    }
    let mut minx = f32::MAX;
    let mut maxx = f32::MIN;
    let mut miny = f32::MAX;
    let mut maxy = f32::MIN;
    for &(x, y) in pts {
        minx = minx.min(x);
        maxx = maxx.max(x);
        miny = miny.min(y);
        maxy = maxy.max(y);
    }
    let ax = minx.floor().clamp(0.0, w as f32) as usize;
    let ay = miny.floor().clamp(0.0, h as f32) as usize;
    let bx = (maxx.ceil() as usize).min(w);
    let by = (maxy.ceil() as usize).min(h);
    if bx <= ax || by <= ay {
        return None;
    }
    let mut mask = vec![0u8; w * h];
    let n = pts.len();
    for y in ay..by {
        let sy = y as f32 + 0.5;
        let mut xs: Vec<f32> = Vec::new();
        for i in 0..n {
            let (x0, y0) = pts[i];
            let (x1, y1) = pts[(i + 1) % n];
            if (y0 <= sy && y1 > sy) || (y1 <= sy && y0 > sy) {
                let t = (sy - y0) / (y1 - y0);
                xs.push(x0 + t * (x1 - x0));
            }
        }
        xs.sort_by(|a, b| a.partial_cmp(b).unwrap_or(std::cmp::Ordering::Equal));
        let mut k = 0;
        while k + 1 < xs.len() {
            let s = xs[k].ceil().max(0.0) as usize;
            let e = (xs[k + 1].floor().max(0.0) as usize).min(w);
            for x in s..e {
                mask[y * w + x] = 255;
            }
            k += 2;
        }
    }
    Some(Selection { mask, bounds: (ax, ay, bx, by), label: "套索" })
}

fn color_diff(a: [u8; 4], b: [u8; 4]) -> u32 {
    let d0 = (a[0] as i32 - b[0] as i32).abs();
    let d1 = (a[1] as i32 - b[1] as i32).abs();
    let d2 = (a[2] as i32 - b[2] as i32).abs();
    let d3 = (a[3] as i32 - b[3] as i32).abs();
    (d0.max(d1).max(d2).max(d3)) as u32
}

/// Contiguous or global magic-wand mask from `src` (RGBA buffer).
pub fn magic_wand_mask(src: &[u8], w: usize, h: usize, x: usize, y: usize, tolerance: u32, contiguous: bool) -> Option<Selection> {
    if x >= w || y >= h {
        return None;
    }
    let target = pixel_at(src, w, x, y);
    let mut mask = vec![0u8; w * h];
    let mut minx = x;
    let mut maxx = x;
    let mut miny = y;
    let mut maxy = y;
    if !contiguous {
        for yy in 0..h {
            for xx in 0..w {
                if color_diff(pixel_at(src, w, xx, yy), target) <= tolerance {
                    mask[yy * w + xx] = 255;
                    minx = minx.min(xx);
                    maxx = maxx.max(xx);
                    miny = miny.min(yy);
                    maxy = maxy.max(yy);
                }
            }
        }
    } else {
        let mut stack = vec![(x, y)];
        let mut seen = vec![false; w * h];
        seen[y * w + x] = true;
        while let Some((cx, cy)) = stack.pop() {
            mask[cy * w + cx] = 255;
            minx = minx.min(cx);
            maxx = maxx.max(cx);
            miny = miny.min(cy);
            maxy = maxy.max(cy);
            let mut push = |nx: usize, ny: usize, stack: &mut Vec<(usize, usize)>, seen: &mut Vec<bool>| {
                let idx = ny * w + nx;
                if !seen[idx] && color_diff(pixel_at(src, w, nx, ny), target) <= tolerance {
                    seen[idx] = true;
                    stack.push((nx, ny));
                }
            };
            if cx > 0 {
                push(cx - 1, cy, &mut stack, &mut seen);
            }
            if cx + 1 < w {
                push(cx + 1, cy, &mut stack, &mut seen);
            }
            if cy > 0 {
                push(cx, cy - 1, &mut stack, &mut seen);
            }
            if cy + 1 < h {
                push(cx, cy + 1, &mut stack, &mut seen);
            }
        }
    }
    if maxx < minx {
        return None;
    }
    Some(Selection { mask, bounds: (minx, miny, maxx + 1, maxy + 1), label: "魔棒" })
}

/// Flood fill the active layer at (x, y) with `color`. Returns the changed bounds.
pub fn flood_fill(
    layer: &mut Layer,
    w: usize,
    h: usize,
    x: usize,
    y: usize,
    color: [u8; 4],
    tolerance: u32,
    selection: Option<&[u8]>,
) -> Option<BBox> {
    if x >= w || y >= h {
        return None;
    }
    let target = pixel_at(&layer.px, w, x, y);
    if color_diff(color, target) == 0 && target == color {
        return None;
    }
    let mut seen = vec![false; w * h];
    let mut stack = vec![(x, y)];
    seen[y * w + x] = true;
    let mut b: Option<BBox> = None;
    while let Some((cx, cy)) = stack.pop() {
        if !allowed(selection, w, cx, cy) {
            continue;
        }
        if color_diff(pixel_at(&layer.px, w, cx, cy), target) > tolerance {
            continue;
        }
        write_pixel(&mut layer.px, w, cx, cy, color);
        match &mut b {
            None => b = Some((cx, cy, cx + 1, cy + 1)),
            Some(o) => {
                o.0 = o.0.min(cx);
                o.1 = o.1.min(cy);
                o.2 = o.2.max(cx + 1);
                o.3 = o.3.max(cy + 1);
            }
        }
        let mut push = |nx: usize, ny: usize, stack: &mut Vec<(usize, usize)>, seen: &mut Vec<bool>| {
            let idx = ny * w + nx;
            if !seen[idx] {
                seen[idx] = true;
                stack.push((nx, ny));
            }
        };
        if cx > 0 {
            push(cx - 1, cy, &mut stack, &mut seen);
        }
        if cx + 1 < w {
            push(cx + 1, cy, &mut stack, &mut seen);
        }
        if cy > 0 {
            push(cx, cy - 1, &mut stack, &mut seen);
        }
        if cy + 1 < h {
            push(cx, cy + 1, &mut stack, &mut seen);
        }
    }
    b
}

pub fn clear_mask(layer: &mut Layer, w: usize, h: usize, mask: Option<&[u8]>) -> Option<BBox> {
    let mut b: Option<BBox> = None;
    match mask {
        Some(m) => {
            for y in 0..h {
                for x in 0..w {
                    if m[y * w + x] > 127 {
                        let i = (y * w + x) * 4;
                        if layer.px[i + 3] != 0 || layer.px[i] != 0 || layer.px[i + 1] != 0 || layer.px[i + 2] != 0 {
                            layer.px[i..i + 4].copy_from_slice(&[0, 0, 0, 0]);
                            match &mut b {
                                None => b = Some((x, y, x + 1, y + 1)),
                                Some(o) => {
                                    o.0 = o.0.min(x);
                                    o.1 = o.1.min(y);
                                    o.2 = o.2.max(x + 1);
                                    o.3 = o.3.max(y + 1);
                                }
                            }
                        }
                    }
                }
            }
        }
        None => {
            for p in layer.px.chunks_exact_mut(4) {
                p.copy_from_slice(&[0, 0, 0, 0]);
            }
            b = Some((0, 0, w, h));
        }
    }
    b
}

/// One colour stop of a custom gradient (position 0..=1 along the gradient axis).
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct GradientStop {
    pub pos: f32,
    pub color: [u8; 4],
}

impl GradientStop {
    pub fn new(pos: f32, color: [u8; 4]) -> Self {
        Self { pos: pos.clamp(0.0, 1.0), color }
    }
}

/// Normalise stop positions (clamp, sort, keep the first at 0 and the last at 1 when they exist).
pub fn normalize_stops(stops: &[GradientStop]) -> Vec<GradientStop> {
    let mut out: Vec<GradientStop> = stops
        .iter()
        .map(|s| GradientStop { pos: s.pos.clamp(0.0, 1.0), color: s.color })
        .collect();
    out.sort_by(|a, b| a.pos.partial_cmp(&b.pos).unwrap_or(std::cmp::Ordering::Equal));
    out
}

/// Sample a multi-stop gradient at `t` (0..=1) with linear interpolation between stops.
pub fn sample_stops(stops: &[GradientStop], t: f32) -> [u8; 4] {
    if stops.is_empty() {
        return [0, 0, 0, 0];
    }
    let t = t.clamp(0.0, 1.0);
    let first = stops[0];
    if t <= first.pos {
        return first.color;
    }
    let last = stops[stops.len() - 1];
    if t >= last.pos {
        return last.color;
    }
    let mut prev = first;
    for &s in stops.iter().skip(1) {
        if t <= s.pos {
            let span = (s.pos - prev.pos).max(1e-6);
            let f = ((t - prev.pos) / span).clamp(0.0, 1.0);
            let mut c = [0u8; 4];
            for k in 0..4 {
                c[k] = (prev.color[k] as f32 + (s.color[k] as f32 - prev.color[k] as f32) * f + 0.5) as u8;
            }
            return c;
        }
        prev = s;
    }
    last.color
}

/// Linear gradient from p0 (colour a) to p1 (colour b), composited over the active layer.
/// Pixels past `p1` get the end colour, pixels before `p0` get the start colour (Sketchbook behaviour).
pub fn apply_gradient(
    layer: &mut Layer,
    w: usize,
    h: usize,
    p0: (f32, f32),
    p1: (f32, f32),
    ca: [u8; 4],
    cb: [u8; 4],
    selection: Option<&[u8]>,
) -> Option<BBox> {
    gradient_fill(layer, w, h, p0, p1, crate::app::GradientKind::Linear, ca, cb, selection)
}

/// Gradient tool fill. `p0` is the drag origin (start colour), `p1` the drag end
/// (end colour / radius for the radial style). Only pixels allowed by `selection` are touched.
pub fn gradient_fill(
    layer: &mut Layer,
    w: usize,
    h: usize,
    p0: (f32, f32),
    p1: (f32, f32),
    kind: crate::app::GradientKind,
    ca: [u8; 4],
    cb: [u8; 4],
    selection: Option<&[u8]>,
) -> Option<BBox> {
    let stops = [GradientStop::new(0.0, ca), GradientStop::new(1.0, cb)];
    gradient_fill_stops(layer, w, h, p0, p1, kind, &stops, selection)
}

/// Multi-stop gradient fill (custom colours / transitions, like the original Sketchbook gradient
/// with several colour stops along its axis). `p0` is the axis start (t = 0), `p1` the axis end
/// (t = 1, or the radius for the radial style).
pub fn gradient_fill_stops(
    layer: &mut Layer,
    w: usize,
    h: usize,
    p0: (f32, f32),
    p1: (f32, f32),
    kind: crate::app::GradientKind,
    stops: &[GradientStop],
    selection: Option<&[u8]>,
) -> Option<BBox> {
    let stops = normalize_stops(stops);
    if stops.is_empty() {
        return None;
    }
    let dx = p1.0 - p0.0;
    let dy = p1.1 - p0.1;
    let len2 = dx * dx + dy * dy;
    if len2 < 1e-3 {
        return None;
    }
    let radius = len2.sqrt();
    let radial = matches!(kind, crate::app::GradientKind::Radial);
    // Precompute a 256-entry colour LUT: per-pixel work is then one lookup + one alpha blend
    // instead of scanning the stop list, which keeps big canvases responsive.
    let mut lut = [[0u8; 4]; 256];
    for (k, e) in lut.iter_mut().enumerate() {
        *e = sample_stops(&stops, k as f32 / 255.0);
    }
    let mut b: Option<BBox> = None;
    let px_buf = &mut layer.px;
    for y in 0..h {
        let py = y as f32 + 0.5;
        let row = y * w;
        for x in 0..w {
            if let Some(m) = selection {
                if m.get(row + x).map_or(true, |v| *v <= 127) {
                    continue;
                }
            }
            let t = if radial {
                let d = (x as f32 + 0.5 - p0.0).hypot(py - p0.1);
                (d / radius).clamp(0.0, 1.0)
            } else {
                (((x as f32 + 0.5 - p0.0) * dx + (py - p0.1) * dy) / len2).clamp(0.0, 1.0)
            };
            let c = lut[((t * 255.0 + 0.5) as usize).min(255)];
            let a = c[3] as f32 / 255.0;
            if a <= 0.002 {
                continue;
            }
            let i = (row + x) * 4;
            blend_over(px_buf, i, [c[0] as f32 / 255.0, c[1] as f32 / 255.0, c[2] as f32 / 255.0], a);
            match &mut b {
                None => b = Some((x, y, x + 1, y + 1)),
                Some(o) => {
                    o.0 = o.0.min(x);
                    o.1 = o.1.min(y);
                    o.2 = o.2.max(x + 1);
                    o.3 = o.3.max(y + 1);
                }
            }
        }
    }
    b
}

/// 柳叶笔 / lasso fill: fill a closed freehand polygon with anti-aliased coverage (4 sub-scanlines
/// per pixel row, fractional horizontal coverage at the edges). Only pixels allowed by `selection`
/// are touched. Returns the modified bounding box.
pub fn fill_polygon_aa(
    layer: &mut Layer,
    w: usize,
    h: usize,
    pts: &[(f32, f32)],
    color: [u8; 4],
    selection: Option<&[u8]>,
) -> Option<BBox> {
    if pts.len() < 3 {
        return None;
    }
    let mut minx = f32::MAX;
    let mut maxx = f32::MIN;
    let mut miny = f32::MAX;
    let mut maxy = f32::MIN;
    for &(x, y) in pts {
        minx = minx.min(x);
        maxx = maxx.max(x);
        miny = miny.min(y);
        maxy = maxy.max(y);
    }
    let ax = minx.floor().clamp(0.0, w as f32) as usize;
    let ay = miny.floor().clamp(0.0, h as f32) as usize;
    let bx = (maxx.ceil() as usize).min(w);
    let by = (maxy.ceil() as usize).min(h);
    if bx <= ax || by <= ay {
        return None;
    }
    let bw = bx - ax;
    let bh = by - ay;
    let mut cov = vec![0f32; bw * bh];
    let n = pts.len();
    const SUB: usize = 4;
    let mut xs: Vec<f32> = Vec::new();
    for row in 0..bh {
        for k in 0..SUB {
            let sy = (ay + row) as f32 + (k as f32 + 0.5) / SUB as f32;
            xs.clear();
            for i in 0..n {
                let (x0, y0) = pts[i];
                let (x1, y1) = pts[(i + 1) % n];
                if (y0 <= sy && y1 > sy) || (y1 <= sy && y0 > sy) {
                    let t = (sy - y0) / (y1 - y0);
                    xs.push(x0 + t * (x1 - x0));
                }
            }
            xs.sort_by(|a, b| a.partial_cmp(b).unwrap_or(std::cmp::Ordering::Equal));
            let mut j = 0;
            let wgt = 1.0 / SUB as f32;
            while j + 1 < xs.len() {
                let s = (xs[j] - ax as f32).max(0.0);
                let e = (xs[j + 1] - ax as f32).min(bw as f32);
                if e > s {
                    let c0 = s.floor() as usize;
                    let c1 = (e.ceil() as usize).min(bw);
                    if c0 < c1 {
                        if c0 == c1 - 1 {
                            cov[row * bw + c0] += wgt * (e - s);
                        } else {
                            cov[row * bw + c0] += wgt * ((c0 as f32 + 1.0) - s).clamp(0.0, 1.0);
                            for cx in (c0 + 1)..(c1 - 1) {
                                cov[row * bw + cx] += wgt;
                            }
                            let lastc = c1 - 1;
                            let frac = (e - lastc as f32).clamp(0.0, 1.0);
                            if frac > 0.0 {
                                cov[row * bw + lastc] += wgt * frac;
                            }
                        }
                    }
                }
                j += 2;
            }
        }
    }
    let alpha = color[3] as f32 / 255.0;
    let rgb = [color[0] as f32 / 255.0, color[1] as f32 / 255.0, color[2] as f32 / 255.0];
    let mut b: Option<BBox> = None;
    for row in 0..bh {
        for col in 0..bw {
            let c = cov[row * bw + col];
            if c <= 0.002 {
                continue;
            }
            let x = ax + col;
            let y = ay + row;
            if let Some(m) = selection {
                if m.get(y * w + x).map_or(true, |v| *v <= 127) {
                    continue;
                }
            }
            let i = (y * w + x) * 4;
            blend_over(&mut layer.px, i, rgb, (c * alpha).clamp(0.0, 1.0));
            match &mut b {
                None => b = Some((x, y, x + 1, y + 1)),
                Some(o) => {
                    o.0 = o.0.min(x);
                    o.1 = o.1.min(y);
                    o.2 = o.2.max(x + 1);
                    o.3 = o.3.max(y + 1);
                }
            }
        }
    }
    b
}

fn dist_to_segment(px: f32, py: f32, x0: f32, y0: f32, x1: f32, y1: f32) -> f32 {
    let vx = x1 - x0;
    let vy = y1 - y0;
    let l2 = vx * vx + vy * vy;
    let t = if l2 < 1e-6 { 0.0 } else { (((px - x0) * vx + (py - y0) * vy) / l2).clamp(0.0, 1.0) };
    let qx = x0 + t * vx;
    let qy = y0 + t * vy;
    ((px - qx).powi(2) + (py - qy).powi(2)).sqrt()
}

pub fn raster_line(
    layer: &mut Layer,
    w: usize,
    h: usize,
    x0: f32,
    y0: f32,
    x1: f32,
    y1: f32,
    thickness: f32,
    color: [u8; 4],
    selection: Option<&[u8]>,
) -> Option<BBox> {
    let half = (thickness * 0.5).max(0.5);
    let minx = (x0.min(x1) - half - 1.0).floor().clamp(0.0, w as f32) as usize;
    let maxx = (x0.max(x1) + half + 2.0).ceil().clamp(0.0, w as f32) as usize;
    let miny = (y0.min(y1) - half - 1.0).floor().clamp(0.0, h as f32) as usize;
    let maxy = (y0.max(y1) + half + 2.0).ceil().clamp(0.0, h as f32) as usize;
    let rgb = [color[0] as f32 / 255.0, color[1] as f32 / 255.0, color[2] as f32 / 255.0];
    let ca = color[3] as f32 / 255.0;
    let mut b: Option<BBox> = None;
    for y in miny..maxy.min(h) {
        for x in minx..maxx.min(w) {
            if !allowed(selection, w, x, y) {
                continue;
            }
            let d = dist_to_segment(x as f32 + 0.5, y as f32 + 0.5, x0, y0, x1, y1);
            let cov = (half + 0.5 - d).clamp(0.0, 1.0);
            if cov <= 0.002 {
                continue;
            }
            let i = (y * w + x) * 4;
            blend_over(&mut layer.px, i, rgb, cov * ca);
            match &mut b {
                None => b = Some((x, y, x + 1, y + 1)),
                Some(o) => {
                    o.0 = o.0.min(x);
                    o.1 = o.1.min(y);
                    o.2 = o.2.max(x + 1);
                    o.3 = o.3.max(y + 1);
                }
            }
        }
    }
    b
}

pub fn raster_rect(
    layer: &mut Layer,
    w: usize,
    h: usize,
    x0: f32,
    y0: f32,
    x1: f32,
    y1: f32,
    thickness: f32,
    color: [u8; 4],
    selection: Option<&[u8]>,
) -> Option<BBox> {
    let ax = x0.min(x1);
    let ay = y0.min(y1);
    let bx = x0.max(x1);
    let by = y0.max(y1);
    let half = (thickness * 0.5).max(0.5);
    let rgb = [color[0] as f32 / 255.0, color[1] as f32 / 255.0, color[2] as f32 / 255.0];
    let ca = color[3] as f32 / 255.0;
    let minx = (ax - half - 1.0).floor().clamp(0.0, w as f32) as usize;
    let maxx = (bx + half + 2.0).ceil().clamp(0.0, w as f32) as usize;
    let miny = (ay - half - 1.0).floor().clamp(0.0, h as f32) as usize;
    let maxy = (by + half + 2.0).ceil().clamp(0.0, h as f32) as usize;
    let mut b: Option<BBox> = None;
    for y in miny..maxy.min(h) {
        for x in minx..maxx.min(w) {
            if !allowed(selection, w, x, y) {
                continue;
            }
            let px = x as f32 + 0.5;
            let py = y as f32 + 0.5;
            // distance to the rectangle outline
            let inside = px >= ax && px <= bx && py >= ay && py <= by;
            let d = if inside {
                (px - ax).min(bx - px).min(py - ay).min(by - py)
            } else {
                let cx = px.clamp(ax, bx);
                let cy = py.clamp(ay, by);
                ((px - cx).powi(2) + (py - cy).powi(2)).sqrt()
            };
            let cov = (half + 0.5 - d).clamp(0.0, 1.0);
            if cov <= 0.002 {
                continue;
            }
            let i = (y * w + x) * 4;
            blend_over(&mut layer.px, i, rgb, cov * ca);
            match &mut b {
                None => b = Some((x, y, x + 1, y + 1)),
                Some(o) => {
                    o.0 = o.0.min(x);
                    o.1 = o.1.min(y);
                    o.2 = o.2.max(x + 1);
                    o.3 = o.3.max(y + 1);
                }
            }
        }
    }
    b
}

pub fn raster_ellipse(
    layer: &mut Layer,
    w: usize,
    h: usize,
    x0: f32,
    y0: f32,
    x1: f32,
    y1: f32,
    thickness: f32,
    color: [u8; 4],
    selection: Option<&[u8]>,
) -> Option<BBox> {
    let ax = x0.min(x1);
    let ay = y0.min(y1);
    let bx = x0.max(x1);
    let by = y0.max(y1);
    let cx = (ax + bx) * 0.5;
    let cy = (ay + by) * 0.5;
    let rx = ((bx - ax) * 0.5).max(1.0);
    let ry = ((by - ay) * 0.5).max(1.0);
    let half = (thickness * 0.5).max(0.5);
    let rgb = [color[0] as f32 / 255.0, color[1] as f32 / 255.0, color[2] as f32 / 255.0];
    let ca = color[3] as f32 / 255.0;
    let minx = (ax - half - 2.0).floor().clamp(0.0, w as f32) as usize;
    let maxx = (bx + half + 2.0).ceil().clamp(0.0, w as f32) as usize;
    let miny = (ay - half - 2.0).floor().clamp(0.0, h as f32) as usize;
    let maxy = (by + half + 2.0).ceil().clamp(0.0, h as f32) as usize;
    let mut b: Option<BBox> = None;
    for y in miny..maxy.min(h) {
        for x in minx..maxx.min(w) {
            if !allowed(selection, w, x, y) {
                continue;
            }
            let px = x as f32 + 0.5 - cx;
            let py = y as f32 + 0.5 - cy;
            let f = ((px / rx).powi(2) + (py / ry).powi(2)).sqrt();
            // approximate distance to the ellipse outline in pixels
            let grad = ((px / (rx * rx)).powi(2) + (py / (ry * ry)).powi(2)).sqrt();
            let d = if grad > 1e-5 { ((f - 1.0) / grad).abs() } else { 0.0 };
            let cov = (half + 0.5 - d).clamp(0.0, 1.0);
            if cov <= 0.002 {
                continue;
            }
            let i = (y * w + x) * 4;
            blend_over(&mut layer.px, i, rgb, cov * ca);
            match &mut b {
                None => b = Some((x, y, x + 1, y + 1)),
                Some(o) => {
                    o.0 = o.0.min(x);
                    o.1 = o.1.min(y);
                    o.2 = o.2.max(x + 1);
                    o.3 = o.3.max(y + 1);
                }
            }
        }
    }
    b
}

/// Shift the whole layer by (dx, dy) pixels, filling the vacated area with transparency.
pub fn move_layer(layer: &mut Layer, w: usize, h: usize, dx: i32, dy: i32) -> bool {
    if dx == 0 && dy == 0 {
        return false;
    }
    let mut out = vec![0u8; w * h * 4];
    for y in 0..h {
        let ny = y as i32 + dy;
        if ny < 0 || ny >= h as i32 {
            continue;
        }
        for x in 0..w {
            let nx = x as i32 + dx;
            if nx < 0 || nx >= w as i32 {
                continue;
            }
            let s = (y * w + x) * 4;
            let d = (ny as usize * w + nx as usize) * 4;
            out[d..d + 4].copy_from_slice(&layer.px[s..s + 4]);
        }
    }
    layer.px = out;
    true
}

/// Move pixels: whole layer when `mask` is `None`, otherwise only the masked (selected)
/// pixels, leaving a transparent hole behind (Sketchbook-style selection move).
pub fn move_layer_masked(layer: &mut Layer, w: usize, h: usize, dx: i32, dy: i32, mask: Option<&[u8]>) -> bool {
    let Some(mask) = mask else {
        return move_layer(layer, w, h, dx, dy);
    };
    if dx == 0 && dy == 0 {
        return false;
    }
    let src = layer.px.clone();
    // 1. cut selected pixels out of the source
    for y in 0..h {
        for x in 0..w {
            if mask[y * w + x] > 127 {
                let i = (y * w + x) * 4;
                layer.px[i..i + 4].copy_from_slice(&[0, 0, 0, 0]);
            }
        }
    }
    // 2. paste them at the offset position (over the surviving pixels)
    for y in 0..h {
        for x in 0..w {
            if mask[y * w + x] <= 127 {
                continue;
            }
            let nx = x as i32 + dx;
            let ny = y as i32 + dy;
            if nx < 0 || ny < 0 || nx >= w as i32 || ny >= h as i32 {
                continue;
            }
            let s = (y * w + x) * 4;
            let d = (ny as usize * w + nx as usize) * 4;
            if src[s + 3] == 0 {
                continue;
            }
            layer.px[d..d + 4].copy_from_slice(&src[s..s + 4]);
        }
    }
    true
}

/// Translate a selection mask by (dx, dy), keeping pixels that leave the canvas dropped.
pub fn shift_mask(mask: &mut [u8], w: usize, h: usize, dx: i32, dy: i32) {
    if dx == 0 && dy == 0 {
        return;
    }
    let src = mask.to_vec();
    for v in mask.iter_mut() {
        *v = 0;
    }
    for y in 0..h {
        for x in 0..w {
            if src[y * w + x] <= 127 {
                continue;
            }
            let nx = x as i32 + dx;
            let ny = y as i32 + dy;
            if nx < 0 || ny < 0 || nx >= w as i32 || ny >= h as i32 {
                continue;
            }
            mask[ny as usize * w + nx as usize] = 255;
        }
    }
}

/// Paint pixels inside a selection mask with a solid colour (Edit > Fill Selection).
pub fn fill_selection(layer: &mut Layer, w: usize, h: usize, mask: &[u8], color: [u8; 4]) -> Option<BBox> {
    let mut b: Option<BBox> = None;
    for y in 0..h {
        for x in 0..w {
            if mask[y * w + x] <= 127 {
                continue;
            }
            let i = (y * w + x) * 4;
            blend_over(&mut layer.px, i, [color[0] as f32 / 255.0, color[1] as f32 / 255.0, color[2] as f32 / 255.0], color[3] as f32 / 255.0);
            match &mut b {
                None => b = Some((x, y, x + 1, y + 1)),
                Some(o) => {
                    o.0 = o.0.min(x);
                    o.1 = o.1.min(y);
                    o.2 = o.2.max(x + 1);
                    o.3 = o.3.max(y + 1);
                }
            }
        }
    }
    b
}

/// A rectangular piece of pixels lifted from a layer (copy / cut / paste / transforms).
/// `mask` holds 0/255 coverage for every pixel of the clip; `ox`/`oy` remember where the
/// clip was taken from so pasting drops it back in place.
#[derive(Clone)]
pub struct Clip {
    pub w: usize,
    pub h: usize,
    pub rgba: Vec<u8>,
    pub mask: Vec<u8>,
    pub ox: i64,
    pub oy: i64,
}

/// Lift the masked pixels inside `bounds` off `layer`.
pub fn extract_clip(layer: &Layer, w: usize, h: usize, bounds: BBox, mask: Option<&[u8]>) -> Clip {
    let (x0, y0) = (bounds.0.min(w), bounds.1.min(h));
    let (x1, y1) = (bounds.2.min(w).max(x0), bounds.3.min(h).max(y0));
    let cw = x1 - x0;
    let ch = y1 - y0;
    let mut rgba = vec![0u8; cw * ch * 4];
    let mut m = vec![0u8; cw * ch];
    for y in 0..ch {
        for x in 0..cw {
            let sx = x0 + x;
            let sy = y0 + y;
            let inside = match mask {
                Some(ms) if ms.len() == w * h => ms[sy * w + sx] > 127,
                _ => true,
            };
            if !inside {
                continue;
            }
            let si = (sy * w + sx) * 4;
            let di = (y * cw + x) * 4;
            rgba[di..di + 4].copy_from_slice(&layer.px[si..si + 4]);
            m[y * cw + x] = 255;
        }
    }
    Clip { w: cw, h: ch, rgba, mask: m, ox: x0 as i64, oy: y0 as i64 }
}

/// Composite a clip onto `layer` with its top-left at `(ox, oy)`.
/// Returns the changed bounding box and the selection that matches the pasted pixels.
pub fn paste_clip(layer: &mut Layer, w: usize, h: usize, clip: &Clip, ox: i64, oy: i64) -> (Option<BBox>, Option<Selection>) {
    let mut b: Option<BBox> = None;
    let mut full = vec![0u8; w * h];
    for cy in 0..clip.h {
        for cx in 0..clip.w {
            if clip.mask[cy * clip.w + cx] <= 127 {
                continue;
            }
            let dx = ox + cx as i64;
            let dy = oy + cy as i64;
            if dx < 0 || dy < 0 || dx >= w as i64 || dy >= h as i64 {
                continue;
            }
            let (ux, uy) = (dx as usize, dy as usize);
            let si = (cy * clip.w + cx) * 4;
            let a = clip.rgba[si + 3] as f32 / 255.0;
            if a > 0.0 {
                let di = (uy * w + ux) * 4;
                blend_over(
                    &mut layer.px,
                    di,
                    [
                        clip.rgba[si] as f32 / 255.0,
                        clip.rgba[si + 1] as f32 / 255.0,
                        clip.rgba[si + 2] as f32 / 255.0,
                    ],
                    a,
                );
            }
            full[uy * w + ux] = 255;
            union_bbox(&mut b, (ux, uy, ux + 1, uy + 1));
        }
    }
    (b, Selection::from_mask(full, w, h))
}

fn union_bbox(b: &mut Option<BBox>, n: BBox) {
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

/// Mirror a clip left/right.
pub fn flip_clip_h(c: &Clip) -> Clip {
    let mut rgba = vec![0u8; c.w * c.h * 4];
    let mut mask = vec![0u8; c.w * c.h];
    for y in 0..c.h {
        for x in 0..c.w {
            let sx = c.w - 1 - x;
            let di = (y * c.w + x) * 4;
            let si = (y * c.w + sx) * 4;
            rgba[di..di + 4].copy_from_slice(&c.rgba[si..si + 4]);
            mask[y * c.w + x] = c.mask[y * c.w + sx];
        }
    }
    Clip { w: c.w, h: c.h, rgba, mask, ox: c.ox, oy: c.oy }
}

/// Mirror a clip top/bottom.
pub fn flip_clip_v(c: &Clip) -> Clip {
    let mut rgba = vec![0u8; c.w * c.h * 4];
    let mut mask = vec![0u8; c.w * c.h];
    for y in 0..c.h {
        let sy = c.h - 1 - y;
        for x in 0..c.w {
            let di = (y * c.w + x) * 4;
            let si = (sy * c.w + x) * 4;
            rgba[di..di + 4].copy_from_slice(&c.rgba[si..si + 4]);
            mask[y * c.w + x] = c.mask[sy * c.w + x];
        }
    }
    Clip { w: c.w, h: c.h, rgba, mask, ox: c.ox, oy: c.oy }
}

/// Rotate a clip by 90° clockwise (width and height swap).
pub fn rotate_clip_cw(c: &Clip) -> Clip {
    let nw = c.h;
    let nh = c.w;
    let mut rgba = vec![0u8; nw * nh * 4];
    let mut mask = vec![0u8; nw * nh];
    for y in 0..c.h {
        for x in 0..c.w {
            let nx = c.h - 1 - y;
            let ny = x;
            let si = (y * c.w + x) * 4;
            let di = (ny * nw + nx) * 4;
            rgba[di..di + 4].copy_from_slice(&c.rgba[si..si + 4]);
            mask[ny * nw + nx] = c.mask[y * c.w + x];
        }
    }
    Clip { w: nw, h: nh, rgba, mask, ox: c.ox, oy: c.oy }
}

/// Rotate a clip by 90° counter-clockwise (width and height swap).
pub fn rotate_clip_ccw(c: &Clip) -> Clip {
    let nw = c.h;
    let nh = c.w;
    let mut rgba = vec![0u8; nw * nh * 4];
    let mut mask = vec![0u8; nw * nh];
    for y in 0..c.h {
        for x in 0..c.w {
            let nx = y;
            let ny = c.w - 1 - x;
            let si = (y * c.w + x) * 4;
            let di = (ny * nw + nx) * 4;
            rgba[di..di + 4].copy_from_slice(&c.rgba[si..si + 4]);
            mask[ny * nw + nx] = c.mask[y * c.w + x];
        }
    }
    Clip { w: nw, h: nh, rgba, mask, ox: c.ox, oy: c.oy }
}

/// Colour-adjust one RGBA pixel for Image ▸ Adjust.
///
/// `kind`: 0 Brightness/Contrast (`p0` brightness −100..100, `p1` contrast −100..100),
/// 1 Hue/Saturation (`p0` hue shift °, `p1` saturation −100..100), 2 Color Balance
/// (`p0` cyan↔red, `p1` magenta↔green, `p2` yellow↔blue), 3 Grayscale, 4 Invert.
/// Alpha is preserved; fully transparent pixels are returned unchanged.
pub fn adjust_pixel(kind: u8, px: [u8; 4], p0: f32, p1: f32, p2: f32) -> [u8; 4] {
    let (r, g, b, a) = (px[0], px[1], px[2], px[3]);
    if a == 0 {
        return px;
    }
    let out = match kind {
        0 => {
            let add = p0 * 2.55;
            let f = if p1 >= 0.0 { (1.0 + p1 / 100.0).powi(2) } else { (1.0 + p1 / 100.0).max(0.0) };
            let map = |v: u8| -> u8 { ((v as f32 - 128.0) * f + 128.0 + add).clamp(0.0, 255.0) as u8 };
            [map(r), map(g), map(b)]
        }
        1 => {
            let (h, s, v) = crate::app::rgb_to_hsv([r, g, b]);
            let nh = (h + p0 / 360.0).rem_euclid(1.0);
            let ns = (s * (1.0 + p1 / 100.0)).clamp(0.0, 1.0);
            crate::app::hsv_to_rgb(nh, ns, v)
        }
        2 => [
            (r as f32 + p0 * 2.55).clamp(0.0, 255.0) as u8,
            (g as f32 + p1 * 2.55).clamp(0.0, 255.0) as u8,
            (b as f32 + p2 * 2.55).clamp(0.0, 255.0) as u8,
        ],
        3 => {
            let l = (0.299 * r as f32 + 0.587 * g as f32 + 0.114 * b as f32 + 0.5) as u8;
            [l, l, l]
        }
        _ => [255 - r, 255 - g, 255 - b],
    };
    [out[0], out[1], out[2], a]
}

/// Bounding box of the pixels that would be moved: the selection bounds when a mask is given,
/// otherwise the tight bounds of the non-transparent pixels. `None` when nothing is there.
pub fn content_bounds(px: &[u8], w: usize, h: usize, mask: Option<&[u8]>) -> Option<(f32, f32, f32, f32)> {
    if px.len() < w * h * 4 || w == 0 || h == 0 {
        return None;
    }
    let mut minx = usize::MAX;
    let mut miny = usize::MAX;
    let mut maxx = 0usize;
    let mut maxy = 0usize;
    let mut any = false;
    for y in 0..h {
        for x in 0..w {
            let i = y * w + x;
            let solid = if let Some(m) = mask {
                m.get(i).map_or(false, |v| *v > 127)
            } else {
                px[i * 4 + 3] > 0
            };
            if solid {
                any = true;
                minx = minx.min(x);
                miny = miny.min(y);
                maxx = maxx.max(x + 1);
                maxy = maxy.max(y + 1);
            }
        }
    }
    if any {
        Some((minx as f32, miny as f32, maxx as f32, maxy as f32))
    } else {
        None
    }
}

/// One bilinear tap of the source image (premultiplied by alpha and the selection mask).
/// Returns `(alpha, r, g, b)` already multiplied by the bilinear weight `wgt`.
#[inline(always)]
fn tap_src(src: &[u8], mask: Option<&[u8]>, w: usize, h: usize, ix: i32, iy: i32, wgt: f32) -> (f32, f32, f32, f32) {
    if wgt <= 0.0001 || ix < 0 || iy < 0 || ix >= w as i32 || iy >= h as i32 {
        return (0.0, 0.0, 0.0, 0.0);
    }
    let si = iy as usize * w + ix as usize;
    let mut wgt = wgt;
    if let Some(m) = mask {
        let mv = unsafe { *m.get_unchecked(si) } as f32 * (1.0 / 255.0);
        if mv <= 0.002 {
            return (0.0, 0.0, 0.0, 0.0);
        }
        wgt *= mv;
    }
    let k = si * 4;
    let a = src[k + 3] as f32 * (1.0 / 255.0);
    if a <= 0.001 {
        return (0.0, 0.0, 0.0, 0.0);
    }
    let aw = a * wgt;
    (
        aw,
        src[k] as f32 * (1.0 / 255.0) * aw,
        src[k + 1] as f32 * (1.0 / 255.0) * aw,
        src[k + 2] as f32 * (1.0 / 255.0) * aw,
    )
}

/// Sample the source at fractional pixel coordinates `(fx, fy)` (pixel centres at +0.5) and blend
/// the premultiplied bilinear result over `dst` at pixel `(x, y)`. Returns true when a pixel was
/// written.
#[inline(always)]
fn sample_and_blend(
    dst: &mut [u8],
    w: usize,
    src: &[u8],
    mask: Option<&[u8]>,
    x: usize,
    y: usize,
    fx: f32,
    fy: f32,
) -> bool {
    let h = dst.len() / (w.max(1) * 4);
    if fx < -1.0 || fy < -1.0 || fx > w as f32 || fy > h as f32 {
        return false;
    }
    let xf = fx.floor();
    let yf = fy.floor();
    let wx = fx - xf;
    let wy = fy - yf;
    let ix = xf as i32;
    let iy = yf as i32;
    let iwx = 1.0 - wx;
    let iwy = 1.0 - wy;
    let (a00, r00, g00, b00) = tap_src(src, mask, w, h, ix, iy, iwx * iwy);
    let (a10, r10, g10, b10) = tap_src(src, mask, w, h, ix + 1, iy, wx * iwy);
    let (a01, r01, g01, b01) = tap_src(src, mask, w, h, ix, iy + 1, iwx * wy);
    let (a11, r11, g11, b11) = tap_src(src, mask, w, h, ix + 1, iy + 1, wx * wy);
    let cov = a00 + a10 + a01 + a11;
    if cov <= 0.002 {
        return false;
    }
    let inv = 1.0 / cov;
    let rgb = [
        ((r00 + r10 + r01 + r11) * inv).clamp(0.0, 1.0),
        ((g00 + g10 + g01 + g11) * inv).clamp(0.0, 1.0),
        ((b00 + b10 + b01 + b11) * inv).clamp(0.0, 1.0),
    ];
    let di = (y * w + x) * 4;
    blend_over(dst, di, rgb, cov.min(1.0));
    true
}

/// Restore `dst` to the untouched base (`before`, with the masked area cleared) inside `rect`
/// `(x0, y0, x1, y1)`. Used to erase the previous preview frame of the transform box without
/// copying the whole layer.
pub fn restore_layer_rect(
    dst: &mut [u8],
    w: usize,
    h: usize,
    before: &[u8],
    mask: Option<&[u8]>,
    rect: (usize, usize, usize, usize),
) {
    let x0 = rect.0.min(w);
    let y0 = rect.1.min(h);
    let x1 = rect.2.min(w);
    let y1 = rect.3.min(h);
    if dst.len() != w * h * 4 || before.len() != dst.len() || x0 >= x1 || y0 >= y1 {
        return;
    }
    for y in y0..y1 {
        let row = y * w;
        let r0 = (row + x0) * 4;
        let r1 = (row + x1) * 4;
        match mask {
            None => {
                // No selection: the whole layer is the moving content, so its base is empty.
                dst[r0..r1].fill(0);
            }
            Some(m) if m.len() == w * h => {
                dst[r0..r1].copy_from_slice(&before[r0..r1]);
                for x in x0..x1 {
                    if m[row + x] > 127 {
                        let k = (row + x) * 4;
                        dst[k..k + 4].copy_from_slice(&[0, 0, 0, 0]);
                    }
                }
            }
            _ => {
                dst[r0..r1].fill(0);
            }
        }
    }
}

/// Destination bounding box of a transformed source rectangle (clipped to the document).
fn affine_dst_bbox(w: usize, h: usize, bounds: (f32, f32, f32, f32), tx: f32, ty: f32, sx: f32, sy: f32, angle: f32) -> Option<(usize, usize, usize, usize)> {
    let (x0, y0, x1, y1) = bounds;
    let bw = x1 - x0;
    let bh = y1 - y0;
    if bw <= 0.5 || bh <= 0.5 {
        return None;
    }
    let hw = bw * 0.5;
    let hh = bh * 0.5;
    let cx = (x0 + x1) * 0.5 + tx;
    let cy = (y0 + y1) * 0.5 + ty;
    let sxv = if sx.abs() < 0.02 { 0.02 } else { sx };
    let syv = if sy.abs() < 0.02 { 0.02 } else { sy };
    let (sn, cs) = angle.sin_cos();
    let mut minx = f32::MAX;
    let mut miny = f32::MAX;
    let mut maxx = f32::MIN;
    let mut maxy = f32::MIN;
    for (lx, ly) in [(-hw, -hh), (hw, -hh), (hw, hh), (-hw, hh)] {
        let px = cx + lx * sxv * cs - ly * syv * sn;
        let py = cy + lx * sxv * sn + ly * syv * cs;
        minx = minx.min(px);
        maxx = maxx.max(px);
        miny = miny.min(py);
        maxy = maxy.max(py);
    }
    let bx0 = ((minx.floor() - 1.0).max(0.0) as usize).min(w);
    let by0 = ((miny.floor() - 1.0).max(0.0) as usize).min(h);
    let bx1 = ((maxx.ceil() + 1.0).max(0.0) as usize).min(w);
    let by1 = ((maxy.ceil() + 1.0).max(0.0) as usize).min(h);
    if bx0 >= bx1 || by0 >= by1 {
        return None;
    }
    Some((bx0, by0, bx1, by1))
}

/// Fast affine blit: writes the transformed `src` pixels into `dst` (which must already be the
/// untouched base inside the destination area). No full-layer copy: only the destination AABB is
/// visited, and the inverse mapping is evaluated incrementally per row (no divisions in the
/// inner loop). Returns the tight bbox of the pixels written.
pub fn blit_affine(
    dst: &mut [u8],
    w: usize,
    h: usize,
    src: &[u8],
    mask: Option<&[u8]>,
    bounds: (f32, f32, f32, f32),
    tx: f32,
    ty: f32,
    sx: f32,
    sy: f32,
    angle: f32,
) -> Option<BBox> {
    let (bx0, by0, bx1, by1) = affine_dst_bbox(w, h, bounds, tx, ty, sx, sy, angle)?;
    let (x0, y0, x1, y1) = bounds;
    let c0x = (x0 + x1) * 0.5;
    let c0y = (y0 + y1) * 0.5;
    let cx = c0x + tx;
    let cy = c0y + ty;
    let sxv = if sx.abs() < 0.02 { 0.02 } else { sx };
    let syv = if sy.abs() < 0.02 { 0.02 } else { sy };
    let (sn, cs) = angle.sin_cos();
    let du = cs / sxv;
    let dv = -sn / syv;
    let mut changed: Option<BBox> = None;
    for y in by0..by1 {
        let py = y as f32 + 0.5 - cy;
        // inverse map of x = bx0
        let px0 = bx0 as f32 + 0.5 - cx;
        let mut u = c0x + (px0 * cs + py * sn) / sxv;
        let mut v = c0y + (-px0 * sn + py * cs) / syv;
        let row = y * w;
        for x in bx0..bx1 {
            if sample_and_blend(dst, w, src, mask, x, y, u - 0.5, v - 0.5) {
                match &mut changed {
                    None => changed = Some((x, y, x + 1, y + 1)),
                    Some(o) => {
                        o.0 = o.0.min(x);
                        o.1 = o.1.min(y);
                        o.2 = o.2.max(x + 1);
                        o.3 = o.3.max(y + 1);
                    }
                }
            }
            u += du;
            v += dv;
        }
        let _ = row;
    }
    changed
}

/// Solve the 8 coefficients of the homography mapping the unit square (0,0),(1,0),(1,1),(0,1) to
/// `q` (TL, TR, BR, BL). Returns `None` when the quad is degenerate.
fn homography_from_unit(q: &[(f32, f32); 4]) -> Option<[f32; 9]> {
    // Standard 8x8 linear system for the projective map.
    let (x0, y0) = q[0];
    let (x1, y1) = q[1];
    let (x2, y2) = q[2];
    let (x3, y3) = q[3];
    let dx1 = x1 - x2;
    let dx2 = x3 - x2;
    let dx3 = x0 - x1 + x2 - x3;
    let dy1 = y1 - y2;
    let dy2 = y3 - y2;
    let dy3 = y0 - y1 + y2 - y3;
    let den = dx1 * dy2 - dx2 * dy1;
    let (g, h);
    if den.abs() < 1e-7 {
        g = 0.0;
        h = 0.0;
    } else {
        g = (dx3 * dy2 - dx2 * dy3) / den;
        h = (dx1 * dy3 - dx3 * dy1) / den;
    }
    let a = x1 - x0 + g * x1;
    let b = x3 - x0 + h * x3;
    let c = x0;
    let d = y1 - y0 + g * y1;
    let e = y3 - y0 + h * y3;
    let f = y0;
    Some([a, b, c, d, e, f, g, h, 1.0])
}

/// Invert a 3x3 matrix (row-major). `None` when singular.
fn invert3(m: &[f32; 9]) -> Option<[f32; 9]> {
    let a = m[0];
    let b = m[1];
    let c = m[2];
    let d = m[3];
    let e = m[4];
    let f = m[5];
    let g = m[6];
    let h = m[7];
    let i = m[8];
    let det = a * (e * i - f * h) - b * (d * i - f * g) + c * (d * h - e * g);
    if det.abs() < 1e-9 {
        return None;
    }
    let id = 1.0 / det;
    Some([
        (e * i - f * h) * id,
        (c * h - b * i) * id,
        (b * f - c * e) * id,
        (f * g - d * i) * id,
        (a * i - c * g) * id,
        (c * d - a * f) * id,
        (d * h - e * g) * id,
        (b * g - a * h) * id,
        (a * e - b * d) * id,
    ])
}

/// Inverse bilinear map: given the destination point `p` and the quad `q` (TL, TR, BR, BL),
/// return `(u, v)` in `[0,1]²` or `None` when `p` lies outside the quad.
#[inline]
fn inverse_bilinear(q: &[(f32, f32); 4], p: (f32, f32)) -> Option<(f32, f32)> {
    let ex = q[1].0 - q[0].0;
    let ey = q[1].1 - q[0].1;
    let fx = q[3].0 - q[0].0;
    let fy = q[3].1 - q[0].1;
    let gx = q[0].0 - q[1].0 + q[2].0 - q[3].0;
    let gy = q[0].1 - q[1].1 + q[2].1 - q[3].1;
    let hx = p.0 - q[0].0;
    let hy = p.1 - q[0].1;
    let cross = |ax: f32, ay: f32, bx: f32, by: f32| ax * by - ay * bx;
    let k2 = cross(gx, gy, fx, fy);
    let k1 = cross(ex, ey, fx, fy) + cross(hx, hy, gx, gy);
    let k0 = cross(hx, hy, ex, ey);
    let v;
    if k2.abs() < 1e-7 {
        if k1.abs() < 1e-7 {
            return None;
        }
        v = -k0 / k1;
    } else {
        let w = k1 * k1 - 4.0 * k0 * k2;
        if w < 0.0 {
            return None;
        }
        let sq = w.sqrt();
        let v1 = (-k1 - sq) / (2.0 * k2);
        let v2 = (-k1 + sq) / (2.0 * k2);
        v = if v1 >= -0.001 && v1 <= 1.001 { v1 } else { v2 };
    }
    if !(-0.001..=1.001).contains(&v) {
        return None;
    }
    let den = ex + gx * v;
    let u = if den.abs() > 1e-7 {
        (hx - fx * v) / den
    } else {
        let deny = ey + gy * v;
        if deny.abs() < 1e-7 {
            return None;
        }
        (hy - fy * v) / deny
    };
    if !(-0.001..=1.001).contains(&u) {
        return None;
    }
    Some((u.clamp(0.0, 1.0), v.clamp(0.0, 1.0)))
}

/// Perspective / custom-quad transform blit (CSP-style 透视变形 / 自定义四角变形).
///
/// `quad` holds the destination positions (document space) of the source rectangle's corners in
/// TL, TR, BR, BL order. With `perspective = true` the mapping is a true projective homography
/// (keystone / perspective distortion); with `perspective = false` it is a bilinear warp (each
/// corner can be dragged freely, edges stay straight). Writes only inside the quad's AABB.
pub fn blit_quad(
    dst: &mut [u8],
    w: usize,
    h: usize,
    src: &[u8],
    mask: Option<&[u8]>,
    bounds: (f32, f32, f32, f32),
    quad: &[(f32, f32); 4],
    perspective: bool,
) -> Option<BBox> {
    let (x0, y0, x1, y1) = bounds;
    let bw = x1 - x0;
    let bh = y1 - y0;
    if bw <= 0.5 || bh <= 0.5 {
        return None;
    }
    let mut minx = f32::MAX;
    let mut miny = f32::MAX;
    let mut maxx = f32::MIN;
    let mut maxy = f32::MIN;
    for (px, py) in quad {
        minx = minx.min(*px);
        maxx = maxx.max(*px);
        miny = miny.min(*py);
        maxy = maxy.max(*py);
    }
    let bx0 = ((minx.floor() - 1.0).max(0.0) as usize).min(w);
    let by0 = ((miny.floor() - 1.0).max(0.0) as usize).min(h);
    let bx1 = ((maxx.ceil() + 1.0).max(0.0) as usize).min(w);
    let by1 = ((maxy.ceil() + 1.0).max(0.0) as usize).min(h);
    if bx0 >= bx1 || by0 >= by1 {
        return None;
    }
    let inv = if perspective {
        let hm = homography_from_unit(quad)?;
        Some(invert3(&hm)?)
    } else {
        None
    };
    let mut changed: Option<BBox> = None;
    for y in by0..by1 {
        let py = y as f32 + 0.5;
        for x in bx0..bx1 {
            let px = x as f32 + 0.5;
            let uv = match &inv {
                Some(m) => {
                    let wv = m[6] * px + m[7] * py + m[8];
                    if wv.abs() < 1e-7 {
                        continue;
                    }
                    let u = (m[0] * px + m[1] * py + m[2]) / wv;
                    let v = (m[3] * px + m[4] * py + m[5]) / wv;
                    if !(-0.0005..=1.0005).contains(&u) || !(-0.0005..=1.0005).contains(&v) {
                        continue;
                    }
                    (u.clamp(0.0, 1.0), v.clamp(0.0, 1.0))
                }
                None => match inverse_bilinear(quad, (px, py)) {
                    Some(uv) => uv,
                    None => continue,
                },
            };
            let fx = x0 + uv.0 * bw - 0.5;
            let fy = y0 + uv.1 * bh - 0.5;
            if sample_and_blend(dst, w, src, mask, x, y, fx, fy) {
                match &mut changed {
                    None => changed = Some((x, y, x + 1, y + 1)),
                    Some(o) => {
                        o.0 = o.0.min(x);
                        o.1 = o.1.min(y);
                        o.2 = o.2.max(x + 1);
                        o.3 = o.3.max(y + 1);
                    }
                }
            }
        }
    }
    changed
}

/// Render a transformed copy of the layer contents (the Move tool's transform box).
///
/// `before` is the untouched layer, `src` the pixels that are being moved, `mask` an optional
/// selection restricting which source pixels participate, and `bounds` the source rectangle that
/// is mapped (its centre is the anchor). The mapping is translate `(tx, ty)` → scale `(sx, sy)`
/// → rotate `angle` around that centre; destination pixels are inverse-mapped with bilinear
/// premultiplied sampling. The moved region is cut out of `before` first, so the layer ends up
/// showing the transformed pixels in their new place with a clean hole where they came from.
pub fn transform_layer(
    dst: &mut [u8],
    w: usize,
    h: usize,
    before: &[u8],
    src: &[u8],
    mask: Option<&[u8]>,
    bounds: (f32, f32, f32, f32),
    tx: f32,
    ty: f32,
    sx: f32,
    sy: f32,
    angle: f32,
) -> Option<BBox> {
    if dst.len() != w * h * 4 || before.len() != dst.len() || src.len() != dst.len() {
        return None;
    }
    dst.copy_from_slice(before);
    // 1) cut the moving pixels out of the base layer
    if let Some(m) = mask {
        for i in 0..w * h {
            if m.get(i).map_or(false, |v| *v > 127) {
                let k = i * 4;
                dst[k..k + 4].copy_from_slice(&[0, 0, 0, 0]);
            }
        }
    } else {
        dst.fill(0);
    }
    blit_affine(dst, w, h, src, mask, bounds, tx, ty, sx, sy, angle)
}

/// Ear-clipping triangulation of a simple polygon (used for the live Lasso-fill preview).
///
/// Returns index triples into `pts`. The polygon is first decimated to at most 96 vertices so
/// the preview stays cheap at 60 fps; duplicate / collinear neighbours are skipped. Degenerate
/// or self-intersecting input simply yields fewer triangles (the preview still shows the outline).
pub fn triangulate_polygon(pts: &[(f32, f32)]) -> Vec<[usize; 3]> {
    let n0 = pts.len();
    if n0 < 3 {
        return Vec::new();
    }
    // Decimate long paths but keep the first / last vertex.
    let mut idx: Vec<usize> = Vec::with_capacity(n0.min(96) + 1);
    if n0 <= 96 {
        idx.extend(0..n0);
    } else {
        let step = (n0 as f32 / 94.0).ceil() as usize;
        let mut i = 0usize;
        while i < n0 {
            idx.push(i);
            i += step;
        }
        if *idx.last().unwrap() != n0 - 1 {
            idx.push(n0 - 1);
        }
    }
    // Drop consecutive duplicates.
    let mut ring: Vec<usize> = Vec::with_capacity(idx.len());
    for i in idx {
        if let Some(&p) = ring.last() {
            if (pts[p].0 - pts[i].0).abs() < 0.01 && (pts[p].1 - pts[i].1).abs() < 0.01 {
                continue;
            }
        }
        ring.push(i);
    }
    if ring.len() > 2 {
        let f = ring[0];
        let l = *ring.last().unwrap();
        if (pts[f].0 - pts[l].0).abs() < 0.01 && (pts[f].1 - pts[l].1).abs() < 0.01 {
            ring.pop();
        }
    }
    if ring.len() < 3 {
        return Vec::new();
    }
    let area2 = |r: &[usize]| -> f32 {
        let mut s = 0.0f32;
        for i in 0..r.len() {
            let a = pts[r[i]];
            let b = pts[r[(i + 1) % r.len()]];
            s += a.0 * b.1 - b.0 * a.1;
        }
        s
    };
    if area2(&ring) < 0.0 {
        ring.reverse();
    }
    let cross = |a: (f32, f32), b: (f32, f32), c: (f32, f32)| -> f32 {
        (b.0 - a.0) * (c.1 - a.1) - (b.1 - a.1) * (c.0 - a.0)
    };
    let in_tri = |p: (f32, f32), a: (f32, f32), b: (f32, f32), c: (f32, f32)| -> bool {
        let d1 = cross(a, b, p);
        let d2 = cross(b, c, p);
        let d3 = cross(c, a, p);
        d1 >= -1e-4 && d2 >= -1e-4 && d3 >= -1e-4
    };
    let mut out: Vec<[usize; 3]> = Vec::new();
    let mut guard = 0usize;
    while ring.len() > 3 && guard < 4000 {
        guard += 1;
        let m = ring.len();
        let mut clipped = false;
        for i in 0..m {
            let ia = ring[(i + m - 1) % m];
            let ib = ring[i];
            let ic = ring[(i + 1) % m];
            let (a, b, c) = (pts[ia], pts[ib], pts[ic]);
            if cross(a, b, c) <= 1e-5 {
                continue; // reflex or collinear
            }
            let mut contains = false;
            for &j in ring.iter() {
                if j == ia || j == ib || j == ic {
                    continue;
                }
                if in_tri(pts[j], a, b, c) {
                    contains = true;
                    break;
                }
            }
            if contains {
                continue;
            }
            out.push([ia, ib, ic]);
            ring.remove(i);
            clipped = true;
            break;
        }
        if !clipped {
            break;
        }
    }
    if ring.len() == 3 {
        let (a, b, c) = (pts[ring[0]], pts[ring[1]], pts[ring[2]]);
        if cross(a, b, c).abs() > 1e-4 {
            out.push([ring[0], ring[1], ring[2]]);
        }
    }
    out
}
