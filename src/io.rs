//! File I/O: PNG/TIFF export, image import (PNG/JPEG/TIFF) and the native `.skcraft` project format
//! (magic + JSON header + one PNG per layer).

use crate::doc::{DocMeta, Document, Layer};
use image::ImageEncoder;
use std::path::Path;

const MAGIC: &[u8; 8] = b"SKCRAFT1";

fn encode_png(px: &[u8], w: usize, h: usize) -> Result<Vec<u8>, String> {
    let mut out = Vec::new();
    let enc = image::codecs::png::PngEncoder::new(&mut out);
    enc.write_image(px, w as u32, h as u32, image::ExtendedColorType::Rgba8)
        .map_err(|e| format!("PNG encode failed: {e}"))?;
    Ok(out)
}

fn decode_png(bytes: &[u8]) -> Result<(usize, usize, Vec<u8>), String> {
    let img = image::load_from_memory(bytes).map_err(|e| format!("PNG decode failed: {e}"))?;
    let rgba = img.to_rgba8();
    let (w, h) = (rgba.width() as usize, rgba.height() as usize);
    Ok((w, h, rgba.into_raw()))
}

pub fn export_png(doc: &Document, path: &Path) -> Result<(), String> {
    let mut buf = Vec::new();
    doc.composite_all(&mut buf);
    let rgba = image::RgbaImage::from_raw(doc.width as u32, doc.height as u32, buf)
        .ok_or_else(|| "composite buffer size mismatch".to_string())?;
    rgba.save(path).map_err(|e| format!("could not write {}: {e}", path.display()))
}

/// Export the flattened document as a TIFF image (format is chosen by the file extension).
pub fn export_tiff(doc: &Document, path: &Path) -> Result<(), String> {
    let mut buf = Vec::new();
    doc.composite_all(&mut buf);
    let rgba = image::RgbaImage::from_raw(doc.width as u32, doc.height as u32, buf)
        .ok_or_else(|| "composite buffer size mismatch".to_string())?;
    rgba.save(path).map_err(|e| format!("could not write {}: {e}", path.display()))
}

pub fn save_project(doc: &Document, path: &Path) -> Result<(), String> {
    let meta = doc.snapshot_meta();
    let header = serde_json::to_vec(&meta).map_err(|e| format!("manifest encode failed: {e}"))?;
    let mut out = Vec::new();
    out.extend_from_slice(MAGIC);
    out.extend_from_slice(&(header.len() as u32).to_le_bytes());
    out.extend_from_slice(&header);
    for l in &doc.layers {
        let png = encode_png(&l.px, doc.width, doc.height)?;
        out.extend_from_slice(&(png.len() as u32).to_le_bytes());
        out.extend_from_slice(&png);
    }
    std::fs::write(path, out).map_err(|e| format!("could not write {}: {e}", path.display()))
}

pub fn load_project(path: &Path) -> Result<Document, String> {
    let data = std::fs::read(path).map_err(|e| format!("could not read {}: {e}", path.display()))?;
    if data.len() < 12 || &data[..8] != MAGIC {
        return Err("Not a Sketchcraft project file".to_string());
    }
    let hlen = u32::from_le_bytes([data[8], data[9], data[10], data[11]]) as usize;
    if 12 + hlen > data.len() {
        return Err("Damaged project header".to_string());
    }
    let meta: DocMeta = serde_json::from_slice(&data[12..12 + hlen]).map_err(|e| format!("Damaged project manifest: {e}"))?;
    let mut pos = 12 + hlen;
    let mut layers = Vec::new();
    for lm in &meta.layers {
        if pos + 4 > data.len() {
            return Err("Damaged layer data".to_string());
        }
        let n = u32::from_le_bytes([data[pos], data[pos + 1], data[pos + 2], data[pos + 3]]) as usize;
        pos += 4;
        if pos + n > data.len() {
            return Err("Damaged layer data".to_string());
        }
        let (w, h, px) = decode_png(&data[pos..pos + n])?;
        pos += n;
        if w != meta.width || h != meta.height {
            return Err("Layer size does not match the canvas".to_string());
        }
        layers.push(Layer {
            name: lm.name.clone(),
            visible: lm.visible,
            opacity: lm.opacity,
            blend: lm.blend,
            locked: lm.locked,
            px,
        });
    }
    let active = meta.active.min(layers.len().saturating_sub(1));
    Ok(Document {
        width: meta.width,
        height: meta.height,
        layers,
        active,
        name: meta.name,
        file: Some(path.to_path_buf()),
        modified: false,
    })
}

/// Open an image file (PNG/JPEG/TIFF) as a new document: an opaque image becomes the Background layer.
pub fn import_image(path: &Path) -> Result<Document, String> {
    let img = image::open(path).map_err(|e| format!("could not open {}: {e}", path.display()))?;
    let rgba = img.to_rgba8();
    let (w, h) = (rgba.width() as usize, rgba.height() as usize);
    let px = rgba.into_raw();
    let opaque = px.chunks_exact(4).all(|p| p[3] == 255);
    let mut doc = Document::new(&crate::io::file_stem(path), w, h);
    if opaque {
        doc.layers = vec![Layer::filled("Background", w, h, [255, 255, 255, 255]), {
            let mut l = Layer::new("Imported", w, h);
            l.px = px;
            l
        }];
        doc.active = 1;
    } else {
        let mut l = Layer::new("Imported", w, h);
        l.px = px;
        doc.layers = vec![l];
        doc.active = 0;
    }
    doc.modified = true;
    Ok(doc)
}

pub fn file_stem(path: &Path) -> String {
    path.file_stem().map(|s| s.to_string_lossy().to_string()).unwrap_or_else(|| "Untitled".to_string())
}
