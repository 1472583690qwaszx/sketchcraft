//! Importer for `.skbrushes` brush packs (Sketchbook Pro / Sketchbook brush sets): ZIP archives
//! holding an XML manifest (groups, names, brush/stroke parameters, stamp references) and
//! PNG/TIFF stamp images.
//!
//! Only data files chosen by the user are read; nothing is bundled with the app.
//!
//! Parameter mapping is based on the attributes produced by Sketchbook itself and on the values
//! Sketchbook stores back into its `UserBrushes` database after importing a set (with its Brush
//! Properties panel in mind):
//!
//! | Sketchbook XML | Brush Properties | Our model |
//! |---|---|---|
//! | `brushParameters.maxRadius` | Size | `size = 2 * maxRadius` (px diameter) |
//! | `minRadius` / `maxRadius` | Size with Light / Heavy Pressure | `pressure_size_min = min / max` |
//! | `strokeParameters.maxStrokeOpacity` | Opacity | `opacity` |
//! | `minStrokeOpacity` / `maxStrokeOpacity` | Opacity with Light / Heavy Pressure | `pressure_alpha_min` |
//! | `strokeParameters.spacingBias` | Spacing (0.1 = 10%) | `spacing` |
//! | `brushParameters.squish` | Roundness | `roundness` |
//! | `brushParameters.angle` | Rotation (degrees) | `angle` |
//! | `strokeParameters.hardness` + `profile` | Nib Edge / profile | `hardness`, `tip_shape` |
//! | `rotateToStroke` / `tiltType` | Rotation Dynamics (stroke / tilt) | `rotation_motion` |
//! | `tiltFactor` | Tilt sensitivity | `tilt_factor` |
//! | `radiusJitter` | Size Randomness | `size_jitter` |
//! | `opacityJitter` | Flow Randomness | `flow_jitter` |
//! | `rotationJitter` | Rotation Randomness | `angle_jitter` (degrees → ±90°×j) |
//! | `useStrokeTimer` | Continuous airbrush | `continuous` |
//! | `customBrush` | Brush tip shape/texture | `stamp` image from the pack |
//! | `mediaType` | Eraser / Smudge / Blur / Sharpen | `blend` (`DabBlend::Erase / Smudge / Blur / Sharpen`) |
//! | `brushParameters.strength` (Blur / Sharpen) | Filter strength | `filter_strength` |

use crate::brush::{BrushParams, DabBlend, StampTex};
use std::collections::HashMap;
use std::io::Read;
use std::path::Path;
use std::sync::Arc;

pub struct ImportedBrush {
    pub name: String,
    pub group: String,
    pub params: BrushParams,
    pub stamp: Option<Arc<StampTex>>,
    /// 来源标识（`.skbrushes` 为 XML 里 `<brush name="...">` 的原始名，如 `Custom 10569`）。
    /// 同一包里可能有多个同名笔刷（基本包有两支「自定义画笔」），重新导入时用它来定位
    /// 应当原地更新的那一条，而不是按显示名误伤同名兄弟。
    pub source_id: String,
    /// True when the source tool type has no exact equivalent here (all Sketchbook media types
    /// now have a dedicated implementation, so this is kept at `false` for forward compatibility).
    pub approximated: bool,
}

#[derive(Default, Debug, Clone)]
pub struct Meta {
    pub name: String,
    /// XML `<brush name="...">` 原始名（`Custom 10569` 等），用作重导入定位键。
    pub xml_name: String,
    pub group: String,
    pub media: String,
    /// `strokeParameters stampBlendStyle` — "normal", "smudge" or "eraser". This is what marks
    /// Sketchbook's smudge-tool presets (Wash / Blending / Hair) whose mediaType stays "custom".
    pub stamp_blend: String,
    pub stamp_name: String,
    pub stamp_enabled: bool,
    pub erase: bool,
    pub smear: bool,
    pub min_radius: f32,
    pub max_radius: f32,
    pub min_opacity: f32,
    pub max_opacity: f32,
    pub min_stroke_opacity: f32,
    pub max_stroke_opacity: f32,
    pub hardness: f32,
    pub profile: String,
    pub spacing_bias: f32,
    pub spacing_noise: f32,
    pub radius_jitter: f32,
    pub opacity_jitter: f32,
    pub stroke_opacity_jitter: f32,
    pub rotation_jitter: f32,
    pub squish: f32,
    pub angle: f32,
    pub tilt_type: u8,
    pub tilt_factor: f32,
    pub rotate_to_stroke: bool,
    pub use_stroke_timer: bool,
    pub scale_saturation: bool,
    pub use_marker_blend: bool,
    pub wetness: f32,
    pub strength: f32,
    pub blending: f32,
    pub dilution: f32,
    pub paper: bool,
    pub auto_clean_tip: bool,
    /// `<customBrush textureImageType="shape|texture">` — 图案是笔尖形状（受 软边/硬度边缘
    /// 约束）还是纹理（只调制浓度、不改变笔尖轮廓）。
    pub texture_image_type: String,
    /// `<customBrush hardnessEdge="true">` — 笔尖形状是否带硬度软边。
    pub hardness_edge: bool,
}

fn unescape(s: &str) -> String {
    s.replace("&lt;", "<").replace("&gt;", ">").replace("&quot;", "\"").replace("&apos;", "'").replace("&amp;", "&")
}

/// Value of `key="..."` inside an XML tag string. The key must be preceded by whitespace,
/// so `name` does not match `displayName` or `minRadius` does not match `Radius`.
fn attr(tag: &str, key: &str) -> Option<String> {
    let pat = format!("{}=\"", key);
    let bytes = tag.as_bytes();
    let mut from = 0usize;
    while let Some(rel) = tag[from..].find(&pat) {
        let pos = from + rel;
        if pos == 0 || !bytes[pos - 1].is_ascii_whitespace() {
            from = pos + pat.len();
            continue;
        }
        let start = pos + pat.len();
        let end = start + tag[start..].find('"')?;
        return Some(unescape(&tag[start..end]));
    }
    None
}

fn find_tag<'a>(block: &'a str, name: &str) -> Option<&'a str> {
    let mut from = 0usize;
    while let Some(rel) = block[from..].find(&format!("<{}", name)) {
        let start = from + rel;
        // must be followed by whitespace or '>' or '/'
        let after = block.as_bytes().get(start + 1 + name.len()).copied()?;
        if !(after.is_ascii_whitespace() || after == b'>' || after == b'/' || after == b'?') {
            from = start + 1 + name.len();
            continue;
        }
        let end = block[start..].find('>')? + start + 1;
        return Some(&block[start..end]);
    }
    None
}

fn fnum(tag: Option<&str>, key: &str, fallback: f32) -> f32 {
    tag.and_then(|t| attr(t, key)).and_then(|v| v.trim().parse::<f32>().ok()).unwrap_or(fallback)
}

fn bval(tag: Option<&str>, key: &str, fallback: bool) -> bool {
    tag.and_then(|t| attr(t, key)).map(|v| v.trim() == "true").unwrap_or(fallback)
}

fn parse_brush(block: &str, group: &str) -> Meta {
    let open = &block[..block.find('>').map(|i| i + 1).unwrap_or(block.len())];
    let raw_name = attr(open, "name").unwrap_or_default();

    let pers = find_tag(block, "personalized");
    let pname = pers.and_then(|t| attr(t, "name")).unwrap_or_default();
    let name = if pname.trim().is_empty() { raw_name.trim().to_string() } else { pname.trim().to_string() };

    let media = find_tag(block, "mediaType").and_then(|t| attr(t, "value")).unwrap_or_default();
    let media_l = media.to_lowercase();
    let erase = media_l.contains("eraser");

    let cb = find_tag(block, "customBrush");
    let cb_type = cb.and_then(|t| attr(t, "type")).unwrap_or_else(|| "off".to_string());
    let stamp_name = cb.and_then(|t| attr(t, "name")).unwrap_or_default();
    let stamp_enabled = cb_type.to_lowercase() != "off" && !stamp_name.is_empty();
    let texture_image_type = cb.and_then(|t| attr(t, "textureImageType")).unwrap_or_default().to_lowercase();
    let hardness_edge = bval(cb, "hardnessEdge", false);

    let pt = find_tag(block, "paperTexture");
    let paper = bval(pt, "paperTextureEnabled", false);

    let bp = find_tag(block, "brushParameters");
    let sp = find_tag(block, "strokeParameters");

    let smear = bval(bp, "smear", false) || media_l.contains("smudge");
    let stamp_blend = sp.and_then(|t| attr(t, "stampBlendStyle")).unwrap_or_default().to_lowercase();
    let profile = sp.and_then(|t| attr(t, "profile")).unwrap_or_else(|| "sharp".to_string());
    let tilt_type = sp
        .and_then(|t| attr(t, "tiltType"))
        .and_then(|v| v.trim().parse::<u8>().ok())
        .unwrap_or(0)
        .min(2);

    Meta {
        name,
        xml_name: raw_name.trim().to_string(),
        group: group.to_string(),
        media,
        stamp_blend,
        stamp_name,
        stamp_enabled,
        erase,
        smear,
        min_radius: fnum(bp, "minRadius", 2.0),
        max_radius: fnum(bp, "maxRadius", 4.0),
        min_opacity: fnum(bp, "minOpacity", 1.0),
        max_opacity: fnum(bp, "maxOpacity", 1.0),
        min_stroke_opacity: fnum(sp, "minStrokeOpacity", 0.0),
        max_stroke_opacity: fnum(sp, "maxStrokeOpacity", 0.0),
        hardness: fnum(sp, "hardness", 0.8),
        profile,
        spacing_bias: fnum(sp, "spacingBias", 0.1),
        spacing_noise: fnum(sp, "spacingNoise", 0.0),
        radius_jitter: fnum(sp, "radiusJitter", 0.0),
        opacity_jitter: fnum(sp, "opacityJitter", 0.0),
        stroke_opacity_jitter: fnum(sp, "strokeOpacityJitter", 0.0),
        rotation_jitter: fnum(sp, "rotationJitter", 0.0),
        squish: fnum(bp, "squish", 1.0),
        angle: fnum(bp, "angle", 0.0),
        tilt_type,
        tilt_factor: fnum(sp, "tiltFactor", 1.0),
        rotate_to_stroke: bval(sp, "rotateToStroke", false),
        use_stroke_timer: bval(sp, "useStrokeTimer", false),
        scale_saturation: bval(sp, "scaleSaturation", false),
        use_marker_blend: bval(sp, "useMarkerBlend", false),
        wetness: fnum(bp, "wetness", 0.01),
        strength: fnum(bp, "strength", 0.0),
        blending: fnum(bp, "blending", 0.0),
        dilution: fnum(bp, "dilution", 0.0),
        paper,
        auto_clean_tip: bval(sp, "autoCleanStrokeTip", false),
        texture_image_type,
        hardness_edge,
    }
}

/// Parse the pack manifest into one `Meta` per `<brush>` entry, keeping each `<group>`'s
/// display name (Sketchbook stores e.g. `name="Basic" displayName="基本"`).
pub fn parse_pack_xml(xml: &str) -> Vec<Meta> {
    let mut out = Vec::new();
    // Collect (start, end, group_name) spans of groups; brushes outside any group use "".
    let mut spans: Vec<(usize, usize, String)> = Vec::new();
    let mut from = 0usize;
    while let Some(rel) = xml[from..].find("<group ") {
        let start = from + rel;
        let tag_end = xml[start..].find('>').map(|i| start + i + 1).unwrap_or(xml.len());
        let head = &xml[start..tag_end];
        let gname = {
            let d = attr(head, "displayName").unwrap_or_default();
            if d.trim().is_empty() { attr(head, "name").unwrap_or_default() } else { d }
        };
        let end = match xml[tag_end..].find("</group>") {
            Some(i) => tag_end + i,
            None => xml.len(),
        };
        spans.push((tag_end, end, gname.trim().to_string()));
        from = (end + "</group>".len()).min(xml.len());
        if from >= xml.len() {
            break;
        }
    }
    if spans.is_empty() {
        spans.push((0, xml.len(), String::new()));
    }
    for (s, e, gname) in spans {
        let mut p = s;
        while let Some(rel) = xml[p..e].find("<brush ") {
            let bs = p + rel;
            let be = match xml[bs..e].find("</brush>") {
                Some(i) => bs + i + "</brush>".len(),
                None => e,
            };
            let block = &xml[bs..be];
            let mut m = parse_brush(block, &gname);
            if m.name.is_empty() && m.stamp_name.is_empty() {
                // not a real brush entry
            } else {
                if m.name.is_empty() {
                    m.name = "Imported Brush".to_string();
                }
                out.push(m);
            }
            p = be;
        }
    }
    out
}

/// Map Sketchbook brush metadata onto the app's brush model.
pub fn params_from_meta(m: &Meta) -> BrushParams {
    let media_l = m.media.to_lowercase();
    let is_blur = media_l == "blur";
    let is_sharpen = media_l == "sharpen";
    let is_pen_eraser = media_l.contains("eraser") || m.stamp_blend == "eraser";
    let is_smudge = m.smear || media_l == "smudge" || m.stamp_blend == "smudge";
    let is_eraser = m.erase || is_pen_eraser;

    // Sketchbook "Size" is shown as maxRadius; our `size` is the dab diameter in pixels.
    let max_r = m.max_radius.max(0.25);
    let min_r = m.min_radius.clamp(0.0, max_r);
    let profile_l = m.profile.to_lowercase();
    let is_airbrush = profile_l == "airbrush";
    let size = (max_r * 2.0).clamp(2.0, 500.0);

    // Pressure response ranges (Size / Opacity with Light ↔ Heavy pressure).
    let has_size_range = (max_r - min_r) > (max_r * 0.02).max(0.01);
    let pressure_size_min = if has_size_range { (min_r / max_r).clamp(0.02, 1.0) } else { 1.0 };

    // Sketchbook's Brush Properties distinguish two opacity-like ranges:
    //   * Opacity with Light/Heavy Pressure  -> strokeParameters min/maxStrokeOpacity
    //   * Flow with Light/Heavy Pressure     -> brushParameters min/maxOpacity
    // (The SQLite store confirms this: minimumFlow/maximumFlow hold the latter pair.)
    let (max_op, min_op) = if m.max_stroke_opacity > 0.005 {
        (m.max_stroke_opacity, m.min_stroke_opacity.clamp(0.0, m.max_stroke_opacity))
    } else {
        (1.0, 1.0)
    };
    let (max_flow, min_flow) = if m.max_opacity > 0.005 {
        (m.max_opacity.clamp(0.0, 1.0), m.min_opacity.clamp(0.0, m.max_opacity).clamp(0.0, 1.0))
    } else {
        (1.0, 1.0)
    };
    // In this engine a dab's alpha = flow * opacity * pressure response, so fold both the
    // flow range and the stroke-opacity range into a single light-pressure ratio:
    //   heavy = max_flow * max_op, light = min_flow * min_op.
    let pressure_alpha_min = {
        let heavy = max_flow * max_op;
        let light = min_flow * min_op;
        if (heavy - light) > 0.01 && heavy > 0.001 { (light / heavy).clamp(0.02, 1.0) } else { 1.0 }
    };

    // Rotation dynamics: follow stroke (1) or follow pen tilt (2).
    let rotation_motion = if m.rotate_to_stroke {
        1
    } else if m.tilt_type > 0 {
        m.tilt_type.min(2)
    } else {
        0
    };

    let tip_shape = if is_airbrush { 3 } else { 0 };
    let hardness = if is_airbrush { m.hardness.clamp(0.0, 0.35) } else { m.hardness.clamp(0.0, 1.0) };

    // Media mapping. Sketchbook's Blur / Sharpen are tool presets that filter the paint under
    // the brush; the engine has matching `Blur` / `Sharpen` dab modes (round-17). Smudge presets
    // keep the pigment-dragging model, with `strength` as the carry amount.
    let blend = if is_eraser {
        DabBlend::Erase
    } else if is_blur {
        DabBlend::Blur
    } else if is_sharpen {
        DabBlend::Sharpen
    } else if is_smudge {
        DabBlend::Smudge
    } else {
        DabBlend::Paint
    };
    let smear = if is_smudge && !is_blur {
        if m.strength > 0.005 { m.strength.clamp(0.15, 1.0) } else { 0.5 }
    } else {
        0.0
    };
    // Filter strength for Blur / Sharpen: the pack stores raw tool strengths (Blur 14.3,
    // Sharpen 2.5); map them onto our 0.25..4 strength scale.
    let filter_strength = if is_blur {
        m.strength.clamp(0.5, 4.0)
    } else if is_sharpen {
        m.strength.clamp(0.2, 4.0)
    } else {
        1.0
    };

    let mut p = BrushParams {
        size,
        opacity: max_op.clamp(0.05, 1.0),
        flow: max_flow.clamp(0.01, 1.0),
        hardness,
        // Sketchbook's Spacing (0.1 = "10 %") is measured against the brush *radius*, and its
        // on-canvas dab step is much tighter than spacingBias × diameter: a hard round brush
        // with spacingBias 1.6 (maxRadius 14.512) leaves a scalloped edge every 8.15 px in
        // Sketchbook, i.e. step = 0.175 × spacingBias × diameter. Our `spacing` is a fraction of
        // the diameter, so the ratio maps directly (round-16 used spacingBias itself, which made
        // 1.6-spacing brushes break up into dots and texture brushes look like square chains).
        spacing: (m.spacing_bias * 0.175).clamp(0.02, 1.0),
        roundness: if m.squish > 0.02 { m.squish.clamp(0.08, 1.0) } else { 1.0 },
        // Rotation in degrees (Sketchbook stores 0..360; 196° is a real value in user sets).
        // Normalised to [-180, 180) which is equivalent for an ellipse and fits our UI range.
        angle: {
            let a = m.angle.rem_euclid(360.0);
            if a > 180.0 { a - 360.0 } else { a }
        },
        // Size / Flow Randomness are percentages in Sketchbook's XML (radiusJitter 3.2 = 3.2 %,
        // opacityJitter 2.5 = 2.5 %); our jitters are 0..1 fractions (round-16 clamped them to
        // 1.0, which randomised the dab size by up to 85 % and the flow by up to 80 %).
        size_jitter: (m.radius_jitter / 100.0).clamp(0.0, 1.0),
        flow_jitter: (m.opacity_jitter / 100.0).clamp(0.0, 1.0),
        // Our angle jitter spans ±90° × j, so j = degrees / 90 reproduces Sketchbook's ±deg.
        angle_jitter: (m.rotation_jitter / 90.0).clamp(0.0, 1.0),
        // Sketchbook's paper texture overlays a fine tooth on every dab; approximated by the
        // procedural grain (kept light — the imported brush is nearly solid in Sketchbook).
        grain: if m.paper { 0.10 } else { 0.0 },
        grain_scale: 1.6,
        scatter: 0.0,
        blend,
        smear,
        filter_strength,
        stabilizer: 0.0,
        taper_in: 0.0,
        taper_out: if m.auto_clean_tip { 0.45 } else { 0.0 },
        mix: if is_smudge && !is_blur { m.blending.clamp(0.0, 0.95) } else { 0.0 },
        pressure_size_min,
        pressure_alpha_min,
        tip_shape,
        continuous: m.use_stroke_timer,
        rotation_motion,
        tilt_factor: m.tilt_factor.clamp(0.25, 4.0),
        // 笔尖图案软边 (round-20): Sketchbook 把图案分为 shape（笔尖形状，仍受 软边/硬度边缘
        // 约束）与 texture（纹理，只调制浓度）。散点形状笔尖（Custom 10569「自定义画笔」
        // profile=airbrush、hardness 0.1、textureImageType=shape、hardnessEdge=true）在原版里
        // 是「图案覆盖率 × 软边衰减」：实测原版整线径向 α 由中心 0.99 平滑降到 r=0.9 处
        // 约 0.13 — 直接取图案会因 dabs 重叠把整条线填成硬边实心块。texture 型（Custom 10011
        // …）不受影响。其它 profile 的 shape 笔尖（Heavy Flat / Design Pencil 等）保持原样，
        // 避免破坏 round-18 已逐支对齐的结果。
        stamp_edge: if m.stamp_enabled
            && profile_l == "airbrush"
            && m.stamp_blend != "smudge"
            && m.stamp_blend != "eraser"
            && (m.texture_image_type == "shape" || m.hardness_edge)
            && m.hardness < 0.995
        {
            1
        } else {
            0
        },
        // Wet media: a clearly positive wetness maps to our watercolour rim approximation.
        watercolor_edge: if m.wetness > 0.2 { (m.wetness * 0.5).clamp(0.0, 1.0) } else { 0.0 },
        ..BrushParams::default()
    };
    if p.blend == DabBlend::Smudge && p.size < 16.0 {
        p.size = 16.0;
    }
    // Keep the remaining un-mapped Sketchbook fields referenced for clarity (this pack keeps them
    // at their defaults; documented in CHECK_REPORT ch. 20/21).
    let _ = (m.scale_saturation, m.use_marker_blend, m.stroke_opacity_jitter, m.spacing_noise, m.dilution);
    p = p.clamped();
    p
}

/// True when the source brush is a Sketchbook tool preset without a 1:1 equivalent.
/// Blur / Sharpen gained dedicated `DabBlend::Blur` / `DabBlend::Sharpen` implementations in
/// round-17, so no media type is approximated any more; the hook stays for future tool types.
pub fn is_approximated_media(_m: &Meta) -> bool {
    false
}

fn find_entry(names: &[String], want: &str) -> Option<String> {
    let want_l = want.to_lowercase();
    let want_base = want_l.rsplit(['/', '\\']).next().unwrap_or(&want_l).to_string();
    names
        .iter()
        .filter(|n| !n.starts_with("__MACOSX") && !n.starts_with("._") && !n.contains("/._"))
        .find(|n| {
            let l = n.to_lowercase();
            l == want_l || l.ends_with(&format!("/{}", want_l)) || l.rsplit('/').next() == Some(want_base.as_str())
        })
        .cloned()
}

fn load_stamp(zip: &mut zip::ZipArchive<std::fs::File>, names: &[String], want: &str) -> Option<Arc<StampTex>> {
    let entry = find_entry(names, want)?;
    let mut file = zip.by_name(&entry).ok()?;
    let mut bytes = Vec::new();
    if file.size() > 64 * 1024 * 1024 {
        return None;
    }
    file.read_to_end(&mut bytes).ok()?;
    let img = image::load_from_memory(&bytes).ok()?;
    let rgba = img.to_rgba8();
    let (w, h) = (rgba.width() as usize, rgba.height() as usize);
    if w == 0 || h == 0 {
        return None;
    }
    // Keep the source's intensity scale: Sketchbook stamps are calibrated coverage maps and a
    // contrast stretch would brighten brushes whose tip never reaches full white (see
    // `StampTex::from_rgba_stamp_native`).
    let tex = if w.max(h) > 512 {
        let scale = 512.0 / w.max(h) as f32;
        let nw = ((w as f32 * scale).round() as u32).max(1);
        let nh = ((h as f32 * scale).round() as u32).max(1);
        let small = image::imageops::resize(&rgba, nw, nh, image::imageops::FilterType::Triangle);
        StampTex::from_rgba_stamp_native(small.as_raw(), nw as usize, nh as usize)
    } else {
        StampTex::from_rgba_stamp_native(rgba.as_raw(), w, h)
    };
    Some(Arc::new(tex))
}

/// Import every brush in a `.skbrushes` pack.
pub fn import_file(path: &Path) -> Result<Vec<ImportedBrush>, String> {
    let file = std::fs::File::open(path).map_err(|e| format!("Cannot open {}: {e}", path.display()))?;
    let mut zip = zip::ZipArchive::new(file).map_err(|e| format!("Not a brush pack archive: {e}"))?;
    let mut names = Vec::with_capacity(zip.len());
    for i in 0..zip.len() {
        if let Ok(f) = zip.by_index(i) {
            names.push(f.name().to_string());
        }
    }
    let xml_name = names
        .iter()
        .find(|n| {
            let l = n.to_lowercase();
            !n.starts_with("__MACOSX") && !n.starts_with("._") && !n.contains("/._") && l.ends_with(".xml")
        })
        .cloned()
        .ok_or_else(|| "No brush pack metadata (.xml) found in the archive".to_string())?;
    let mut xml = String::new();
    zip.by_name(&xml_name)
        .map_err(|e| format!("Cannot read manifest: {e}"))?
        .read_to_string(&mut xml)
        .map_err(|e| format!("Cannot read manifest: {e}"))?;
    let metas = parse_pack_xml(&xml);
    if metas.is_empty() {
        return Err("The brush pack contains no brushes".to_string());
    }
    let mut cache: HashMap<String, Option<Arc<StampTex>>> = HashMap::new();
    let mut out = Vec::with_capacity(metas.len());
    for m in metas {
        let stamp = if m.stamp_enabled {
            if let Some(v) = cache.get(&m.stamp_name) {
                v.clone()
            } else {
                let v = load_stamp(&mut zip, &names, &m.stamp_name);
                cache.insert(m.stamp_name.clone(), v.clone());
                v
            }
        } else {
            None
        };
        let name = if m.name.is_empty() { "Imported Brush".to_string() } else { m.name.clone() };
        out.push(ImportedBrush {
            name,
            group: m.group.clone(),
            params: params_from_meta(&m),
            stamp,
            source_id: m.xml_name.clone(),
            approximated: is_approximated_media(&m),
        });
    }
    Ok(out)
}
