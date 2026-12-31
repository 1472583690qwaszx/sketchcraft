//! Text tool: rasterize a line of text into the active layer with fontdue + embedded
//! open-licensed fonts (DejaVu Sans for Latin, Droid Sans Fallback for CJK).

use crate::doc::Layer;
use fontdue::{Font, FontSettings};

static REGULAR: &[u8] = include_bytes!("../assets/DejaVuSans.ttf");
static BOLD: &[u8] = include_bytes!("../assets/DejaVuSans-Bold.ttf");
/// CJK fallback font (Droid Sans Fallback, Apache License 2.0) — also used for the Chinese UI.
static CJK: &[u8] = include_bytes!("../assets/DroidSansFallbackFull.ttf");

/// Characters that need the CJK font (Chinese, Japanese, Korean, full-width punctuation).
fn needs_cjk(ch: char) -> bool {
    matches!(
        ch as u32,
        0x2E80..=0x9FFF | 0xF900..=0xFAFF | 0xFE30..=0xFE4F | 0xFF00..=0xFFEF | 0x3000..=0x303F
    )
}

/// Register DejaVu Sans + Droid Sans Fallback as UI fonts so symbol glyphs and Chinese render.
pub fn install_ui_fonts(ctx: &egui::Context) {
    let mut defs = egui::FontDefinitions::default();
    defs.font_data
        .insert("dejavu".to_owned(), std::sync::Arc::new(egui::FontData::from_static(REGULAR)));
    defs.font_data
        .insert("dejavu_bold".to_owned(), std::sync::Arc::new(egui::FontData::from_static(BOLD)));
    defs.font_data
        .insert("cjk".to_owned(), std::sync::Arc::new(egui::FontData::from_static(CJK)));
    for fam in [egui::FontFamily::Proportional, egui::FontFamily::Monospace] {
        let list = defs.families.entry(fam).or_default();
        list.push("dejavu".to_owned());
        list.push("cjk".to_owned());
    }
    ctx.set_fonts(defs);
}

fn load(bold: bool) -> Option<(Font, Font)> {
    let latin = Font::from_bytes(if bold { BOLD } else { REGULAR }, FontSettings::default()).ok()?;
    let cjk = Font::from_bytes(CJK, FontSettings::default()).ok()?;
    Some((latin, cjk))
}

fn pick<'a>(fonts: &'a (Font, Font), ch: char) -> &'a Font {
    if needs_cjk(ch) {
        &fonts.1
    } else {
        &fonts.0
    }
}

/// Measure a single line's width and height in pixels at `px_size`.
pub fn measure(text: &str, px_size: f32, bold: bool) -> (f32, f32) {
    let fonts = match load(bold) {
        Some(f) => f,
        None => return (0.0, px_size),
    };
    let mut width = 0.0f32;
    for ch in text.chars() {
        let m = pick(&fonts, ch).metrics(ch, px_size);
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
    let fonts = load(bold)?;
    let lm = fonts
        .0
        .horizontal_line_metrics(px_size)
        .unwrap_or(fontdue::LineMetrics { ascent: px_size * 0.8, descent: -px_size * 0.2, line_gap: 0.0, new_line_size: px_size * 1.2 });
    let baseline = y + lm.ascent;
    let mut pen_x = x;
    let mut b: Option<(usize, usize, usize, usize)> = None;
    let rgb = [color[0] as f32 / 255.0, color[1] as f32 / 255.0, color[2] as f32 / 255.0];
    let ca = color[3] as f32 / 255.0;

    for ch in text.chars() {
        let font = pick(&fonts, ch);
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
