//! Importer for `.skbrushes` brush packs: ZIP archives holding an XML manifest
//! (names, brush/stroke parameters, stamp references) and PNG/TIFF stamp images.
//!
//! Only data files chosen by the user are read; nothing is bundled with the app.

use crate::brush::{BrushParams, DabBlend, StampTex};
use std::collections::HashMap;
use std::io::Read;
use std::path::Path;
use std::sync::Arc;

pub struct ImportedBrush {
    pub name: String,
    pub params: BrushParams,
    pub stamp: Option<Arc<StampTex>>,
}

#[derive(Default, Debug, Clone)]
pub struct Meta {
    pub name: String,
    pub stamp_name: String,
    pub stamp_enabled: bool,
    pub paper: bool,
    pub erase: bool,
    pub min_radius: f32,
    pub max_radius: f32,
    #[allow(dead_code)]
    pub min_opacity: f32,
    pub max_opacity: f32,
    pub hardness: f32,
    pub spacing_bias: f32,
    pub radius_jitter: f32,
    pub opacity_jitter: f32,
    pub rotation_jitter: f32,
    pub squish: f32,
    pub angle: f32,
    pub smear: bool,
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
    let start = block.find(&format!("<{}", name))?;
    // must be followed by whitespace or '>' or '/'
    let after = block.as_bytes().get(start + 1 + name.len()).copied()?;
    if !(after.is_ascii_whitespace() || after == b'>' || after == b'/' || after == b'?') {
        return None;
    }
    let end = block[start..].find('>')? + start + 1;
    Some(&block[start..end])
}

fn fnum(tag: Option<&str>, key: &str, fallback: f32) -> f32 {
    tag.and_then(|t| attr(t, key)).and_then(|v| v.trim().parse::<f32>().ok()).unwrap_or(fallback)
}

/// Parse the pack manifest into one `Meta` per `<brush>` entry.
pub fn parse_pack_xml(xml: &str) -> Vec<Meta> {
    let mut out = Vec::new();
    let mut from = 0usize;
    while let Some(rel) = xml[from..].find("<brush ") {
        let start = from + rel;
        let Some(rel_end) = xml[start..].find("</brush>") else { break };
        let end = start + rel_end + "</brush>".len();
        let block = &xml[start..end];
        from = end;
        let open = &block[..block.find('>').map(|i| i + 1).unwrap_or(block.len())];
        let raw_name = attr(open, "name").unwrap_or_default();

        let pers = find_tag(block, "personalized");
        let pname = pers.and_then(|t| attr(t, "name")).unwrap_or_default();
        let name = if pname.trim().is_empty() { raw_name.trim().to_string() } else { pname.trim().to_string() };

        let media = find_tag(block, "mediaType").and_then(|t| attr(t, "value")).unwrap_or_default();
        let erase = media.to_lowercase().contains("eraser");

        let cb = find_tag(block, "customBrush");
        let cb_type = cb.and_then(|t| attr(t, "type")).unwrap_or_else(|| "off".to_string());
        let stamp_name = cb.and_then(|t| attr(t, "name")).unwrap_or_default();
        let stamp_enabled = cb_type.to_lowercase() != "off" && !stamp_name.is_empty();

        let paper = find_tag(block, "paperTexture")
            .map(|t| attr(t, "paperTextureEnabled").map(|v| v == "true").unwrap_or(false))
            .unwrap_or(false);

        let bp = find_tag(block, "brushParameters");
        let sp = find_tag(block, "strokeParameters");

        out.push(Meta {
            name,
            stamp_name,
            stamp_enabled,
            paper,
            erase,
            min_radius: fnum(bp, "minRadius", 2.0),
            max_radius: fnum(bp, "maxRadius", 4.0),
            min_opacity: fnum(bp, "minOpacity", 0.3),
            max_opacity: fnum(bp, "maxOpacity", 0.9),
            hardness: fnum(sp, "hardness", 0.8),
            spacing_bias: fnum(sp, "spacingBias", 0.3),
            radius_jitter: fnum(sp, "radiusJitter", 0.0),
            opacity_jitter: fnum(sp, "opacityJitter", 0.0),
            rotation_jitter: fnum(sp, "rotationJitter", 0.0),
            squish: fnum(bp, "squish", 1.0),
            angle: fnum(bp, "angle", 0.0),
            smear: bp.and_then(|t| attr(t, "smear")).map(|v| v == "true").unwrap_or(false),
        });
    }
    out
}

/// Map pack metadata onto the app's brush model.
pub fn params_from_meta(m: &Meta) -> BrushParams {
    let radius = ((m.min_radius + m.max_radius) * 0.5).max(1.0);
    let mut p = BrushParams {
        size: (radius * 2.0 + 8.0).clamp(8.0, 160.0),
        opacity: if m.max_opacity > 0.01 { m.max_opacity.clamp(0.05, 1.0) } else { 0.9 },
        flow: 0.85,
        hardness: m.hardness.clamp(0.0, 1.0),
        spacing: if m.spacing_bias > 0.001 { (m.spacing_bias * 0.35).clamp(0.04, 0.5) } else { 0.12 },
        roundness: if m.squish > 0.0 { m.squish.clamp(0.1, 1.0) } else { 1.0 },
        angle: m.angle.clamp(-90.0, 90.0),
        size_jitter: m.radius_jitter.clamp(0.0, 1.0),
        flow_jitter: m.opacity_jitter.clamp(0.0, 1.0),
        angle_jitter: m.rotation_jitter.clamp(0.0, 1.0),
        grain: if m.paper { 0.18 } else { 0.0 },
        grain_scale: 1.6,
        scatter: 0.0,
        blend: if m.erase { DabBlend::Erase } else if m.smear { DabBlend::Smudge } else { DabBlend::Paint },
        smear: if m.smear { 0.6 } else { 0.0 },
        stabilizer: 0.0,
        taper_in: 0.0,
        taper_out: 0.0,
        mix: 0.0,
        ..BrushParams::default()
    };
    if p.blend == DabBlend::Smudge && p.size < 16.0 {
        p.size = 16.0;
    }
    p.clamped()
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
    // Stamps larger than 512 px are downscaled (box/triangle) to keep dab sampling fast.
    let (tex, tw, th) = if w.max(h) > 512 {
        let scale = 512.0 / w.max(h) as f32;
        let nw = ((w as f32 * scale).round() as u32).max(1);
        let nh = ((h as f32 * scale).round() as u32).max(1);
        let small = image::imageops::resize(&rgba, nw, nh, image::imageops::FilterType::Triangle);
        (StampTex::from_rgba_stamp(small.as_raw(), nw as usize, nh as usize), nw as usize, nh as usize)
    } else {
        (StampTex::from_rgba_stamp(rgba.as_raw(), w, h), w, h)
    };
    let _ = (tw, th);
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
        out.push(ImportedBrush { name, params: params_from_meta(&m), stamp });
    }
    Ok(out)
}
