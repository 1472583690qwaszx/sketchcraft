//! Text tool: rasterize a line of text into the active layer with fontdue + an embedded
//! open-licensed font (DejaVu Sans, Bitstream Vera license).

use crate::doc::Layer;
use fontdue::{Font, FontSettings};

static REGULAR: &[u8] = include_bytes!("../assets/DejaVuSans.ttf");
static BOLD: &[u8] = include_bytes!("../assets/DejaVuSans-Bold.ttf");

/// Register DejaVu Sans as a UI fallback font so symbol glyphs (▲ ✕ ❐ …) render.
pub fn install_ui_fonts(ctx: &egui::Context) {
    let mut defs = egui::FontDefinitions::default();
    defs.font_data
        .insert("dejavu".to_owned(), std::sync::Arc::new(egui::FontData::from_static(REGULAR)));
    defs.font_data
        .insert("dejavu_bold".to_owned(), std::sync::Arc::new(egui::FontData::from_static(BOLD)));
    for fam in [egui::FontFamily::Proportional, egui::FontFamily::Monospace] {
        let list = defs.families.entry(fam).or_default();
        list.push("dejavu".to_owned());
    }
    ctx.set_fonts(defs);
}

fn load(bold: bool) -> Option<Font> {
    Font::from_bytes(if bold { BOLD } else { REGULAR }, FontSettings::default()).ok()
}

/// Measure a single line's width and height in pixels at `px_size`.
pub fn measure(text: &str, px_size: f32, bold: bool) -> (f32, f32) {
    let font = match load(bold) {
        Some(f) => f,
        None => return (0.0, px_size),
    };
    let mut width = 0.0f32;
    for ch in text.chars() {
        let m = font.metrics(ch, px_size);
        width += m.advance_width;
    }
    (width, px_size * 1.25)
}

/// Rasterize `text` into the layer, top-left at (x, y) in canvas pixels (y is the top of the line).
/// Returns the changed bounds.
pub fn rasterize_text(
    layer: &mut Layer,
    w: usize,
    h: usize,
    text: &str,
    x: f32,
    y: f32,
    px_size: f32,
    color: [u8; 4],
    bold: bool,
    selection: Option<&[u8]>,
) -> Option<(usize, usize, usize, usize)> {
    if text.is_empty() || px_size < 1.0 {
        return None;
    }
    let font = load(bold)?;
    let lm = font
        .horizontal_line_metrics(px_size)
        .unwrap_or(fontdue::LineMetrics { ascent: px_size * 0.8, descent: -px_size * 0.2, line_gap: 0.0, new_line_size: px_size * 1.2 });
    let baseline = y + lm.ascent;
    let mut pen_x = x;
    let mut b: Option<(usize, usize, usize, usize)> = None;
    let rgb = [color[0] as f32 / 255.0, color[1] as f32 / 255.0, color[2] as f32 / 255.0];
    let ca = color[3] as f32 / 255.0;

    for ch in text.chars() {
        let (m, bmp) = font.rasterize(ch, px_size);
        if m.width > 0 && m.height > 0 {
            let gx0 = (pen_x + m.xmin as f32).round() as i32;
            let gy0 = (baseline - (m.ymin + m.height as i32) as f32).round() as i32;
            for row in 0..m.height {
                for col in 0..m.width {
                    let cov = bmp[row * m.width + col] as f32 / 255.0;
                    if cov <= 0.002 {
                        continue;
                    }
                    let px = gx0 + col as i32;
                    let py = gy0 + row as i32;
                    if px < 0 || py < 0 || px >= w as i32 || py >= h as i32 {
                        continue;
                    }
                    let (ux, uy) = (px as usize, py as usize);
                    if let Some(mask) = selection {
                        if mask.get(uy * w + ux).map_or(true, |v| *v <= 127) {
                            continue;
                        }
                    }
                    let i = (uy * w + ux) * 4;
                    crate::tools::blend_over(&mut layer.px, i, rgb, cov * ca);
                    match &mut b {
                        None => b = Some((ux, uy, ux + 1, uy + 1)),
                        Some(o) => {
                            o.0 = o.0.min(ux);
                            o.1 = o.1.min(uy);
                            o.2 = o.2.max(ux + 1);
                            o.3 = o.3.max(uy + 1);
                        }
                    }
                }
            }
        }
        pen_x += m.advance_width;
    }
    b
}
