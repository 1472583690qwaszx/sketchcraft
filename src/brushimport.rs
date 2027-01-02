//! Importers for brush files from other painting software.
//!
//! Supported formats:
//! - Photoshop `.abr` (v6 / v7, sampled stamp brushes)
//! - Clip Studio Paint `.sut` (SQLite package; embedded brush-tip PNG images are extracted)
//! - Sketchbook `.skbrushes` (zip + XML manifest, see `skbrushes.rs`)
//! - GIMP `.gbr` (single-channel brush mask)
//! - SAI2 / generic brush-tip textures (`.bmp`, `.png`, `.jpg`, `.tif`)
//!
//! Only user-selected files are read; nothing is downloaded.

use crate::brush::{BrushParams, StampTex};
use crate::skbrushes::ImportedBrush;
use std::path::Path;
use std::sync::Arc;

fn be_u16(b: &[u8]) -> u16 {
    u16::from_be_bytes([b[0], b[1]])
}
fn be_u32(b: &[u8]) -> u32 {
    u32::from_be_bytes([b[0], b[1], b[2], b[3]])
}

fn find_bytes(hay: &[u8], needle: &[u8], from: usize) -> Option<usize> {
    if from >= hay.len() || needle.is_empty() {
        return None;
    }
    hay[from..].windows(needle.len()).position(|w| w == needle).map(|p| p + from)
}

/// Shrink a stamp larger than 512 px with a triangle filter so dab sampling stays fast.
fn limit_stamp(tex: StampTex) -> Arc<StampTex> {
    let (w, h) = (tex.w, tex.h);
    if w.max(h) <= 512 || w == 0 || h == 0 {
        return Arc::new(tex);
    }
    let scale = 512.0 / w.max(h) as f32;
    let nw = ((w as f32 * scale).round() as u32).max(1);
    let nh = ((h as f32 * scale).round() as u32).max(1);
    let Some(img) = image::GrayImage::from_raw(w as u32, h as u32, tex.data) else {
        return Arc::new(StampTex::from_coverage(w, h, vec![0; w * h]));
    };
    let small = image::imageops::resize(&img, nw, nh, image::imageops::FilterType::Triangle);
    Arc::new(StampTex::from_coverage(nw as usize, nh as usize, small.into_raw()))
}

fn stamp_params(size: f32, spacing: f32, hardness: f32) -> BrushParams {
    BrushParams {
        size: size.clamp(4.0, 400.0),
        opacity: 1.0,
        flow: 0.9,
        hardness: hardness.clamp(0.0, 1.0),
        spacing: spacing.clamp(0.04, 1.0),
        ..BrushParams::default()
    }
}

/// Dispatch on the file extension and import every brush contained in the file.
pub fn import_file(path: &Path) -> Result<Vec<ImportedBrush>, String> {
    let ext = path.extension().map(|e| e.to_string_lossy().to_lowercase()).unwrap_or_default();
    match ext.as_str() {
        "skbrushes" | "skbrush" => crate::skbrushes::import_file(path),
        "abr" => {
            let bytes = std::fs::read(path).map_err(|e| format!("无法读取文件：{e}"))?;
            let stem = path.file_stem().map(|s| s.to_string_lossy().to_string()).unwrap_or_else(|| "PS".into());
            import_abr_bytes(&bytes, &stem)
        }
        "sut" | "sutp" => {
            let bytes = std::fs::read(path).map_err(|e| format!("无法读取文件：{e}"))?;
            let stem = path.file_stem().map(|s| s.to_string_lossy().to_string()).unwrap_or_else(|| "CSP".into());
            import_sut_bytes(&bytes, &stem)
        }
        "gbr" => {
            let bytes = std::fs::read(path).map_err(|e| format!("无法读取文件：{e}"))?;
            let stem = path.file_stem().map(|s| s.to_string_lossy().to_string()).unwrap_or_else(|| "GBR".into());
            import_gbr_bytes(&bytes, &stem)
        }
        "bmp" | "png" | "jpg" | "jpeg" | "tif" | "tiff" => import_image_tip(path),
        "sai2" | "conf" | "ini" => Err(
            "SAI2 没有公开的笔刷设置文件格式：请导入 SAI2 的笔尖纹理（brushform 文件夹中的 .bmp / .png），或先转为 PS .abr / CSP .sut / Sketchbook .skbrushes".into(),
        ),
        _ => Err(format!(
            "不支持的画笔格式 .{ext}（支持：.abr / .sut / .skbrushes / .gbr / 笔尖 .bmp .png .jpg .tif）"
        )),
    }
}

// ---------------- Photoshop ABR ----------------

/// Import a Photoshop `.abr` (v6/v7 sampled stamps; modern format written since CS2).
pub fn import_abr_bytes(bytes: &[u8], stem: &str) -> Result<Vec<ImportedBrush>, String> {
    if bytes.len() < 8 {
        return Err("ABR 文件过短".into());
    }
    let major = be_u16(bytes);
    let minor = be_u16(&bytes[2..]);
    if major < 6 {
        return Err(format!(
            "暂不支持旧版 ABR（v{major}.{minor}）：请在 Photoshop 中重新导出为现代 .abr（v6/v7），或使用 GIMP/Krita 转换"
        ));
    }
    // v6.1 uses a 47-byte fixed item header; v6.2/v7 use 301 bytes.
    let fixed = if minor == 1 { 47 } else { 301 };
    let mut stamps: Vec<StampTex> = Vec::new();
    let mut pos = 4usize;
    while pos + 12 <= bytes.len() {
        if &bytes[pos..pos + 4] != b"8BIM" {
            pos += 1;
            continue;
        }
        let key = &bytes[pos + 4..pos + 8];
        let len = be_u32(&bytes[pos + 8..]) as usize;
        let body_start = pos + 12;
        let body_end = body_start.saturating_add(len).min(bytes.len());
        if key == b"samp" {
            parse_abr_samp(&bytes[body_start..body_end], fixed, &mut stamps);
        }
        pos = body_end.max(pos + 1);
    }
    if stamps.is_empty() {
        return Err("ABR 中没有找到可用的笔尖图像（仅支持采样/bitmap 笔刷；程序化笔刷将被忽略）".into());
    }
    let n = stamps.len();
    let list = stamps
        .into_iter()
        .enumerate()
        .map(|(i, tex)| {
            let size = tex.w.max(tex.h) as f32;
            let name = if n > 1 { format!("PS笔刷 · {stem} {}", i + 1) } else { format!("PS笔刷 · {stem}") };
            ImportedBrush {
                name,
                group: crate::brush::IMPORTED_GROUP.to_string(),
                params: stamp_params(size, 0.14, 0.85),
                stamp: Some(limit_stamp(tex)),
                source_id: String::new(),
                approximated: false,
            }
        })
        .collect();
    Ok(list)
}

fn parse_abr_samp(block: &[u8], fixed: usize, out: &mut Vec<StampTex>) {
    let mut p = 0usize;
    while p + 4 <= block.len() {
        let item_len = be_u32(&block[p..]) as usize;
        if item_len == 0 {
            p += 4;
            continue;
        }
        let item_start = p + 4;
        let item_end = item_start.saturating_add(item_len).min(block.len());
        let q = item_start + fixed;
        if q + 19 <= item_end {
            let top = be_u32(&block[q..]) as i64;
            let left = be_u32(&block[q + 4..]) as i64;
            let bottom = be_u32(&block[q + 8..]) as i64;
            let right = be_u32(&block[q + 12..]) as i64;
            let depth = be_u16(&block[q + 16..]);
            let comp = block[q + 18];
            let w = (right - left).unsigned_abs() as usize;
            let h = (bottom - top).unsigned_abs() as usize;
            if w > 0 && h > 0 && w <= 4096 && h <= 4096 && w * h <= 16 * 1024 * 1024 {
                let data = &block[q + 19..item_end];
                let mut pix = vec![0u8; w * h];
                let mut ok = false;
                if comp == 0 {
                    if depth == 16 && data.len() >= w * h * 2 {
                        // high byte of each big-endian 16-bit sample
                        for i in 0..w * h {
                            pix[i] = data[i * 2];
                        }
                        ok = true;
                    } else if data.len() >= w * h {
                        pix.copy_from_slice(&data[..w * h]);
                        ok = true;
                    }
                } else if comp == 1 {
                    // PackBits, one block per row; each row starts with a 16-bit byte count.
                    let mut rp = 0usize;
                    let mut decoded_any = false;
                    for y in 0..h {
                        if rp + 2 > data.len() {
                            break;
                        }
                        let row_count = be_u16(&data[rp..]) as usize;
                        rp += 2;
                        let row_end = (rp + row_count).min(data.len());
                        let mut x = 0usize;
                        let mut cp = rp;
                        while cp < row_end && x < w {
                            let n = data[cp] as i32;
                            cp += 1;
                            if n < 128 {
                                let count = (n + 1) as usize;
                                let take = count.min(row_end.saturating_sub(cp)).min(w - x);
                                if take > 0 {
                                    pix[y * w + x..y * w + x + take].copy_from_slice(&data[cp..cp + take]);
                                    x += take;
                                }
                                cp = (cp + count).min(row_end);
                            } else if n > 128 {
                                let count = (257 - n) as usize;
                                if cp < row_end {
                                    let v = data[cp];
                                    cp += 1;
                                    let take = count.min(w - x);
                                    for k in 0..take {
                                        pix[y * w + x + k] = v;
                                    }
                                    x += take;
                                }
                            }
                        }
                        rp = row_end;
                        decoded_any = true;
                    }
                    ok = decoded_any;
                }
                if ok && pix.iter().any(|&v| v > 0) {
                    out.push(StampTex::from_coverage(w, h, pix));
                }
            }
        }
        let pad = (4 - (item_len % 4)) % 4;
        p = item_end.saturating_add(pad).max(p + 4);
    }
}

// ---------------- Clip Studio Paint SUT ----------------

/// Extract brush-tip PNG images embedded in a CSP `.sut` material package.
///
/// `.sut` is a SQLite database whose `MaterialFile.FileData` blobs contain PNG streams
/// (typically a brush-tip thumbnail); scanning for PNG signatures works without SQLite.
pub fn import_sut_bytes(bytes: &[u8], stem: &str) -> Result<Vec<ImportedBrush>, String> {
    let sig = b"\x89PNG\r\n\x1a\n";
    let mut best: Option<StampTex> = None;
    let mut from = 0usize;
    let mut found = 0usize;
    while let Some(start) = find_bytes(bytes, sig, from) {
        let Some(iend) = find_bytes(bytes, b"IEND", start + sig.len()) else { break };
        let end = iend + 8;
        if end <= bytes.len() {
            if let Ok(img) = image::load_from_memory(&bytes[start..end]) {
                let rgba = img.to_rgba8();
                let (w, h) = (rgba.width() as usize, rgba.height() as usize);
                if w > 0 && h > 0 {
                    found += 1;
                    let tex = StampTex::from_rgba_stamp(rgba.as_raw(), w, h);
                    let better = best.as_ref().map_or(true, |b| tex.w * tex.h > b.w * b.h);
                    if better {
                        best = Some(tex);
                    }
                }
            }
        }
        from = end.max(start + sig.len());
    }
    let Some(tex) = best else {
        return Err(if found == 0 {
            "CSP .sut 中没有提取到笔尖图像（该笔刷可能只包含矢量/程序化参数）".into()
        } else {
            "CSP .sut 中的图像无法解码".into()
        });
    };
    let size = tex.w.max(tex.h) as f32;
    Ok(vec![ImportedBrush {
        name: format!("CSP笔刷 · {stem}"),
        group: crate::brush::IMPORTED_GROUP.to_string(),
        params: stamp_params(size, 0.14, 0.85),
        stamp: Some(limit_stamp(tex)),
        source_id: String::new(),
        approximated: false,
    }])
}

// ---------------- GIMP GBR ----------------

/// GIMP `.gbr` brush: 12-byte magic `GIMP GBRUSH`, then BE u32 width/height/spacing,
/// NUL-terminated UTF-8 name and a width×height 8-bit coverage mask.
pub fn import_gbr_bytes(bytes: &[u8], stem: &str) -> Result<Vec<ImportedBrush>, String> {
    if bytes.len() < 24 || !bytes.starts_with(b"GIMP GBRUSH") {
        return Err("不是有效的 GIMP .gbr 文件".into());
    }
    let w = be_u32(&bytes[12..]) as usize;
    let h = be_u32(&bytes[16..]) as usize;
    let spacing_raw = be_u32(&bytes[20..]) as f32;
    if w == 0 || h == 0 || w > 4096 || h > 4096 || w * h > 16 * 1024 * 1024 {
        return Err("GBR 笔尖尺寸无效".into());
    }
    let mut p = 24usize;
    let name_start = p;
    while p < bytes.len() && bytes[p] != 0 {
        p += 1;
    }
    let name = String::from_utf8_lossy(&bytes[name_start..p]).trim().to_string();
    p += 1;
    if p + w * h > bytes.len() {
        return Err("GBR 像素数据不完整".into());
    }
    let data = bytes[p..p + w * h].to_vec();
    let tex = StampTex::from_coverage(w, h, data);
    // GIMP spacing is a percentage of the brush diameter (e.g. 10 = 10%).
    let spacing = if spacing_raw > 0.0 { (spacing_raw / 100.0).clamp(0.04, 1.0) } else { 0.14 };
    Ok(vec![ImportedBrush {
        name: if name.is_empty() { format!("GBR笔刷 · {stem}") } else { name },
        group: crate::brush::IMPORTED_GROUP.to_string(),
        params: stamp_params(tex.w.max(tex.h) as f32, spacing, 0.85),
        stamp: Some(limit_stamp(tex)),
        source_id: String::new(),
        approximated: false,
    }])
}

// ---------------- SAI2 / generic brush tip images ----------------

fn import_image_tip(path: &Path) -> Result<Vec<ImportedBrush>, String> {
    let bytes = std::fs::read(path).map_err(|e| format!("无法读取文件：{e}"))?;
    let img = image::load_from_memory(&bytes).map_err(|e| format!("图像无法解码：{e}"))?;
    let rgba = img.to_rgba8();
    let (w, h) = (rgba.width() as usize, rgba.height() as usize);
    if w == 0 || h == 0 {
        return Err("图像尺寸无效".into());
    }
    let tex = StampTex::from_rgba_stamp(rgba.as_raw(), w, h);
    let stem = path.file_stem().map(|s| s.to_string_lossy().to_string()).unwrap_or_else(|| "笔尖".into());
    let ext = path.extension().map(|e| e.to_string_lossy().to_lowercase()).unwrap_or_default();
    let prefix = if ext == "bmp" { "SAI2笔尖" } else { "笔尖" };
    Ok(vec![ImportedBrush {
        name: format!("{prefix} · {stem}"),
        group: crate::brush::IMPORTED_GROUP.to_string(),
        params: stamp_params(tex.w.max(tex.h) as f32 * 0.5, 0.14, 0.85),
        stamp: Some(limit_stamp(tex)),
        source_id: String::new(),
        approximated: false,
    }])
}
