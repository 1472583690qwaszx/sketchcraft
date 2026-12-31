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
}

impl Tool {
    pub const ALL: [Tool; 16] = [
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

/// Linear gradient from p0 (colour a) to p1 (colour b), composited over the active layer.
/// Linear gradient from `p0` (colour `ca`) to `p1` (colour `cb`); every pixel past `p1`
/// gets the end colour, pixels before `p0` get the start colour (Sketchbook behaviour).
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
    let dx = p1.0 - p0.0;
    let dy = p1.1 - p0.1;
    let len2 = dx * dx + dy * dy;
    if len2 < 1e-3 {
        return None;
    }
    let radius = len2.sqrt();
    let mut b: Option<BBox> = None;
    for y in 0..h {
        for x in 0..w {
            if !allowed(selection, w, x, y) {
                continue;
            }
            let px = x as f32 + 0.5;
            let py = y as f32 + 0.5;
            let t = match kind {
                crate::app::GradientKind::Linear => (((px - p0.0) * dx + (py - p0.1) * dy) / len2).clamp(0.0, 1.0),
                crate::app::GradientKind::Radial => {
                    let d = (px - p0.0).hypot(py - p0.1);
                    (d / radius).clamp(0.0, 1.0)
                }
            };
            let r = ca[0] as f32 + (cb[0] as f32 - ca[0] as f32) * t;
            let g = ca[1] as f32 + (cb[1] as f32 - ca[1] as f32) * t;
            let bl = ca[2] as f32 + (cb[2] as f32 - ca[2] as f32) * t;
            let a = (ca[3] as f32 + (cb[3] as f32 - ca[3] as f32) * t) / 255.0;
            if a <= 0.002 {
                continue;
            }
            let i = (y * w + x) * 4;
            blend_over(&mut layer.px, i, [r / 255.0, g / 255.0, bl / 255.0], a);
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
