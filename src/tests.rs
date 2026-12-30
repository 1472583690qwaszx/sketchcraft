//! Kernel tests for Sketchcraft (M1): document/compositing, brush engine, editing tools,
//! undo history, text rasterisation and project/PNG I/O.

use crate::brush::{BrushParams, DabBlend, Stroke};
use crate::doc::{BlendMode, Document, Layer};
use crate::history::{extract_rect, History};
use crate::tools;

fn tmp_path(name: &str) -> std::path::PathBuf {
    let mut p = std::env::temp_dir();
    p.push(format!("sketchcraft_test_{}_{}", std::process::id(), name));
    p
}

#[test]
fn document_defaults() {
    let d = Document::new("t", 64, 48);
    assert_eq!(d.layers.len(), 2);
    assert_eq!(d.active, 1);
    assert_eq!(d.pixel_len(), 64 * 48 * 4);
    let bg = &d.layers[0];
    assert_eq!(&bg.px[0..4], &[255, 255, 255, 255]);
    assert_eq!(d.layers[1].px[3], 0);
    assert!(!d.layers[0].locked);
}

#[test]
fn composite_normal_opacity_blend() {
    let mut d = Document::new("t", 8, 8);
    d.layers[1] = Layer::filled("red", 8, 8, [255, 0, 0, 255]);
    d.layers[1].opacity = 0.5;
    let mut out = Vec::new();
    d.composite_all(&mut out);
    assert_eq!(out.len(), 8 * 8 * 4);
    // 50% red over white -> (255, ~128, ~128)
    assert_eq!(out[0], 255);
    assert!((out[1] as i32 - 128).abs() <= 1, "g={}", out[1]);
    assert!((out[2] as i32 - 128).abs() <= 1, "b={}", out[2]);
    assert_eq!(out[3], 255);
}

#[test]
fn blend_mode_channels() {
    assert!((BlendMode::Multiply.channel(0.5, 0.5) - 0.25).abs() < 1e-5);
    assert!((BlendMode::Screen.channel(0.5, 0.5) - 0.75).abs() < 1e-5);
    assert!((BlendMode::Darken.channel(0.3, 0.6) - 0.3).abs() < 1e-5);
    assert!((BlendMode::Lighten.channel(0.3, 0.6) - 0.6).abs() < 1e-5);
    assert!((BlendMode::Difference.channel(0.7, 0.2) - 0.5).abs() < 1e-5);
    assert!((BlendMode::Add.channel(0.6, 0.6) - 1.0).abs() < 1e-5);
    assert_eq!(BlendMode::ALL.len(), 14);
    for b in BlendMode::ALL {
        assert!(!b.label().is_empty());
    }
}

#[test]
fn hidden_layer_is_not_composited() {
    let mut d = Document::new("t", 4, 4);
    d.layers[1] = Layer::filled("black", 4, 4, [0, 0, 0, 255]);
    d.layers[1].visible = false;
    let mut out = Vec::new();
    d.composite_all(&mut out);
    assert_eq!(&out[0..4], &[255, 255, 255, 255]);
}

#[test]
fn merge_down_and_flatten() {
    let mut d = Document::new("t", 8, 8);
    d.layers[1] = Layer::filled("red", 8, 8, [255, 0, 0, 255]);
    d.layers[1].opacity = 0.5;
    assert!(d.merge_down());
    assert_eq!(d.layers.len(), 1);
    let px = &d.layers[0].px;
    assert_eq!(px[0], 255);
    assert!((px[1] as i32 - 128).abs() <= 1);

    let mut d = Document::new("t", 8, 8);
    d.layers[1] = Layer::filled("blue", 8, 8, [0, 0, 255, 255]);
    d.flatten();
    assert_eq!(d.layers.len(), 1);
    assert_eq!(&d.layers[0].px[0..4], &[0, 0, 255, 255]);
    assert_eq!(d.active, 0);
}

#[test]
fn crop_and_resize_canvas() {
    let mut d = Document::new("t", 16, 16);
    d.layers[1] = Layer::new("L", 16, 16);
    tools::write_pixel(&mut d.layers[1].px, 16, 5, 6, [10, 20, 30, 255]);
    d.crop(4, 5, 8, 8);
    assert_eq!((d.width, d.height), (8, 8));
    let i = (1 * 8 + 1) * 4;
    assert_eq!(&d.layers[1].px[i..i + 4], &[10, 20, 30, 255]);

    let mut d = Document::new("t", 8, 8);
    d.resize_canvas(12, 10, 2, -1);
    assert_eq!((d.width, d.height), (12, 10));
    assert_eq!(d.layers[0].px.len(), 12 * 10 * 4);
}

#[test]
fn brush_stroke_paints_and_is_undoable() {
    let w = 128;
    let h = 128;
    let mut doc = Document::new("t", w, h);
    let before = doc.layers[1].px.clone();
    let params = BrushParams { size: 20.0, flow: 1.0, opacity: 1.0, spacing: 0.2, hardness: 1.0, ..Default::default() };
    let ctx = crate::brush::DabCtx { w, h, selection: None, symmetry: false };
    let mut st = Stroke::new(&params, [0, 0, 0], 1.0, 7, false);
    st.begin(&mut doc.layers[1], &ctx, 20.0, 20.0);
    st.to(&mut doc.layers[1], &ctx, 100.0, 100.0);
    assert!(st.bbox.is_some());
    let cx = 64 * w + 64;
    assert!(doc.layers[1].px[cx * 4 + 3] > 200, "center of the stroke should be opaque");
    let mut hist = History::default();
    assert!(hist.record_layer_change(1, &before, &doc));
    assert!(hist.undo(&mut doc));
    assert_eq!(doc.layers[1].px, before);
    assert!(hist.redo(&mut doc));
    assert!(doc.layers[1].px[cx * 4 + 3] > 200);
}

#[test]
fn brush_spacing_is_respected() {
    let w = 128;
    let h = 128;
    let mut layer = Layer::new("L", w, h);
    // spacing == 1.0 -> one dab per brush diameter (size 2 -> step 2 px)
    let params = BrushParams { size: 2.0, flow: 1.0, opacity: 1.0, spacing: 1.0, hardness: 1.0, scatter: 0.0, ..Default::default() };
    let ctx = crate::brush::DabCtx { w, h, selection: None, symmetry: false };
    let mut st = Stroke::new(&params, [0, 0, 0], 1.0, 3, false);
    st.begin(&mut layer, &ctx, 10.0, 10.0);
    // move less than one spacing step: no second dab yet
    st.to(&mut layer, &ctx, 11.9, 10.0);
    assert_eq!(layer.px[(10 * w + 11) * 4 + 3], 0);
    assert!(layer.px[(10 * w + 10) * 4 + 3] > 200);
    // once we cross the step another dab lands at x = 12
    st.to(&mut layer, &ctx, 12.5, 10.0);
    assert!(layer.px[(10 * w + 11) * 4 + 3] > 200);
}

#[test]
fn eraser_blend_removes_alpha() {
    let w = 64;
    let h = 64;
    let mut layer = Layer::filled("ink", w, h, [0, 0, 0, 255]);
    let params = BrushParams { blend: DabBlend::Erase, size: 24.0, flow: 1.0, opacity: 1.0, spacing: 0.2, hardness: 1.0, ..Default::default() };
    let ctx = crate::brush::DabCtx { w, h, selection: None, symmetry: false };
    let mut st = Stroke::new(&params, [0, 0, 0], 1.0, 11, false);
    st.begin(&mut layer, &ctx, 32.0, 32.0);
    let c = (32 * w + 32) * 4;
    assert_eq!(layer.px[c + 3], 0);
    let corner = (2 * w + 2) * 4;
    assert_eq!(layer.px[corner + 3], 255);
}

#[test]
fn smudge_drag_moves_pigment() {
    let w = 64;
    let h = 64;
    let mut layer = Layer::new("L", w, h);
    // Paint a vertical black bar at x=20..30
    for y in 0..h {
        for x in 20..30 {
            tools::write_pixel(&mut layer.px, w, x, y, [0, 0, 0, 255]);
        }
    }
    let params = BrushParams { blend: DabBlend::Smudge, size: 16.0, opacity: 1.0, flow: 1.0, spacing: 0.2, smear: 0.8, ..Default::default() };
    let ctx = crate::brush::DabCtx { w, h, selection: None, symmetry: false };
    let mut st = Stroke::new(&params, [0, 0, 0], 1.0, 5, false);
    st.begin(&mut layer, &ctx, 25.0, 32.0);
    st.to(&mut layer, &ctx, 50.0, 32.0);
    // Some pigment should now exist beyond the bar's original right edge
    let mut found = false;
    for x in 34..48 {
        if layer.px[(32 * w + x) * 4 + 3] > 20 {
            found = true;
        }
    }
    assert!(found, "smudge should drag pigment to the right");
}

#[test]
fn brush_respects_selection_mask() {
    let w = 64;
    let h = 64;
    let mut layer = Layer::new("L", w, h);
    let mut mask = vec![0u8; w * h];
    for y in 0..h {
        for x in 0..(w / 2) {
            mask[y * w + x] = 255;
        }
    }
    let params = BrushParams { size: 30.0, flow: 1.0, opacity: 1.0, spacing: 0.2, hardness: 1.0, ..Default::default() };
    let ctx = crate::brush::DabCtx { w, h, selection: Some(&mask), symmetry: false };
    let mut st = Stroke::new(&params, [0, 0, 0], 1.0, 1, false);
    st.begin(&mut layer, &ctx, 5.0, 32.0);
    st.to(&mut layer, &ctx, 60.0, 32.0);
    // right side clipped
    assert_eq!(layer.px[(32 * w + 55) * 4 + 3], 0);
    // left side painted
    assert!(layer.px[(32 * w + 20) * 4 + 3] > 200);
}

#[test]
fn symmetry_paints_mirrored_dab() {
    let w = 64;
    let h = 64;
    let mut layer = Layer::new("L", w, h);
    let params = BrushParams { size: 10.0, flow: 1.0, opacity: 1.0, spacing: 0.2, hardness: 1.0, ..Default::default() };
    let ctx = crate::brush::DabCtx { w, h, selection: None, symmetry: true };
    let mut st = Stroke::new(&params, [0, 0, 0], 1.0, 2, true);
    st.begin(&mut layer, &ctx, 10.0, 20.0);
    let a = layer.px[(20 * w + 10) * 4 + 3];
    let b = layer.px[(20 * w + (w - 1 - 10)) * 4 + 3];
    assert!(a > 200 && b > 200, "a={a} b={b}");
}

#[test]
fn default_presets_cover_all_groups() {
    let ps = crate::brush::default_presets();
    assert!(ps.len() >= 30);
    let groups = crate::brush::preset_groups();
    for g in &groups {
        assert!(ps.iter().any(|p| p.group == *g), "missing group {g}");
    }
    assert!(ps.iter().any(|p| p.name == "Soft Round"));
    assert!(ps.iter().any(|p| p.name == "Eraser"));
    for p in &ps {
        assert!(p.params.size >= 1.0 && p.params.spacing > 0.0);
    }
}

#[test]
fn preview_stroke_produces_ink() {
    let ps = crate::brush::default_presets();
    let p = &ps[0].params;
    let px = crate::brush::preview_stroke(72, 58, p, [20, 20, 20]);
    assert_eq!(px.len(), 72 * 58 * 4);
    assert!(px.chunks(4).any(|c| c[3] > 10));
}

#[test]
fn selection_shapes() {
    let s = tools::rect_selection(100, 80, 10.0, 12.0, 30.0, 22.0).unwrap();
    assert_eq!(s.bounds, (10, 12, 30, 22));
    assert_eq!(s.mask.iter().filter(|v| **v > 127).count(), 20 * 10);

    let e = tools::ellipse_selection(100, 80, 10.0, 10.0, 50.0, 50.0).unwrap();
    let count = e.mask.iter().filter(|v| **v > 127).count();
    assert!(count > 1000 && count < 1600, "ellipse area {count}");

    let poly = tools::polygon_selection(100, 100, &[(10.0, 10.0), (60.0, 10.0), (10.0, 60.0)]).unwrap();
    assert!(poly.mask.iter().filter(|v| **v > 127).count() > 1000);
    assert!(tools::rect_selection(100, 100, 5.0, 5.0, 5.0, 9.0).is_none());
}

#[test]
fn magic_wand_connected_region() {
    let w = 20;
    let h = 20;
    let mut layer = Layer::filled("bg", w, h, [255, 255, 255, 255]);
    for y in 4..7 {
        for x in 4..7 {
            tools::write_pixel(&mut layer.px, w, x, y, [0, 0, 0, 255]);
        }
    }
    let sel = tools::magic_wand_mask(&layer.px, w, h, 5, 5, 20, true).unwrap();
    assert_eq!(sel.mask.iter().filter(|v| **v > 127).count(), 9);
    assert_eq!(sel.bounds, (4, 4, 7, 7));
}

#[test]
fn flood_fill_stops_at_outline() {
    let w = 64;
    let h = 64;
    let mut layer = Layer::new("L", w, h);
    tools::raster_rect(&mut layer, w, h, 10.0, 10.0, 40.0, 40.0, 4.0, [0, 0, 0, 255], None).unwrap();
    let bb = tools::flood_fill(&mut layer, w, h, 25, 25, [255, 0, 0, 255], 16, None).unwrap();
    assert!(bb.0 >= 12 && bb.2 <= 39, "fill stays inside: {bb:?}");
    let inside = (25 * w + 25) * 4;
    assert_eq!(&layer.px[inside..inside + 4], &[255, 0, 0, 255]);
    let outside = (2 * w + 2) * 4;
    assert_eq!(layer.px[outside + 3], 0);
}

#[test]
fn linear_gradient_ramp() {
    let w = 100;
    let h = 8;
    let mut layer = Layer::new("L", w, h);
    let bb = tools::apply_gradient(&mut layer, w, h, (0.0, 4.0), (100.0, 4.0), [0, 0, 0, 255], [255, 255, 255, 255], None).unwrap();
    assert!(bb.0 == 0 && bb.2 >= 99);
    let left = layer.px[(4 * w + 1) * 4];
    let right = layer.px[(4 * w + 98) * 4];
    assert!(left < 30, "left={left}");
    assert!(right > 225, "right={right}");
    let mid = layer.px[(4 * w + 50) * 4];
    assert!((mid as i32 - 128).abs() < 20, "mid={mid}");
}

#[test]
fn shape_rasterisers_draw() {
    let w = 80;
    let h = 80;
    let mut layer = Layer::new("L", w, h);
    assert!(tools::raster_line(&mut layer, w, h, 5.0, 5.0, 60.0, 60.0, 3.0, [0, 0, 0, 255], None).is_some());
    assert!(tools::raster_rect(&mut layer, w, h, 10.0, 10.0, 40.0, 40.0, 2.0, [0, 0, 0, 255], None).is_some());
    assert!(tools::raster_ellipse(&mut layer, w, h, 40.0, 40.0, 75.0, 70.0, 2.0, [0, 0, 0, 255], None).is_some());
    // the hollow rect's centre must remain transparent
    assert_eq!(layer.px[(25 * w + 12) * 4 + 3], 0);
    // its edge is painted
    assert!(layer.px[(10 * w + 12) * 4 + 3] > 200);
}

#[test]
fn move_layer_masked_moves_only_selection() {
    let w = 32;
    let h = 32;
    let mut layer = Layer::new("L", w, h);
    tools::write_pixel(&mut layer.px, w, 5, 5, [255, 0, 0, 255]);
    tools::write_pixel(&mut layer.px, w, 20, 20, [0, 255, 0, 255]);
    let sel = tools::rect_selection(w, h, 0.0, 0.0, 10.0, 10.0).unwrap();
    tools::move_layer_masked(&mut layer, w, h, 3, 4, Some(&sel.mask));
    // red moved, old spot clear
    assert_eq!(layer.px[(5 * w + 5) * 4 + 3], 0);
    assert_eq!(&layer.px[((5 + 4) * w + (5 + 3)) * 4..((5 + 4) * w + (5 + 3)) * 4 + 4], &[255, 0, 0, 255]);
    // green outside selection untouched
    assert_eq!(&layer.px[(20 * w + 20) * 4..(20 * w + 20) * 4 + 4], &[0, 255, 0, 255]);
}

#[test]
fn delete_and_fill_selection() {
    let w = 32;
    let h = 32;
    let mut layer = Layer::filled("L", w, h, [255, 255, 255, 255]);
    let sel = tools::rect_selection(w, h, 4.0, 4.0, 12.0, 12.0).unwrap();
    tools::clear_mask(&mut layer, w, h, Some(&sel.mask)).unwrap();
    assert_eq!(layer.px[(5 * w + 5) * 4 + 3], 0);
    assert_eq!(layer.px[(20 * w + 20) * 4 + 3], 255);
    tools::fill_selection(&mut layer, w, h, &sel.mask, [0, 0, 255, 255]).unwrap();
    assert_eq!(&layer.px[(5 * w + 5) * 4..(5 * w + 5) * 4 + 4], &[0, 0, 255, 255]);
}

#[test]
fn history_pixels_and_snapshots() {
    let w = 16;
    let h = 16;
    let mut doc = Document::new("t", w, h);
    let before = doc.layers[1].px.clone();
    tools::write_pixel(&mut doc.layers[1].px, w, 1, 1, [1, 2, 3, 255]);
    tools::write_pixel(&mut doc.layers[1].px, w, 9, 9, [4, 5, 6, 255]);
    let bb = crate::history::changed_bbox(&before, &doc.layers[1].px, w, h).unwrap();
    assert_eq!(bb, (1, 1, 10, 10));
    let rect = extract_rect(&before, w, bb);
    assert_eq!(rect.len(), 9 * 9 * 4);
    let mut hist = History::default();
    hist.push_pixels(1, bb, rect);
    assert!(hist.can_undo() && !hist.can_redo());
    assert!(hist.undo(&mut doc));
    assert_eq!(doc.layers[1].px, before);
    assert!(hist.can_redo());
    assert!(hist.redo(&mut doc));
    assert_eq!(doc.layers[1].px[(9 * w + 9) * 4 + 0], 4);

    // structural snapshot
    let mut doc = Document::new("t", 8, 8);
    let snap = doc.clone();
    let extra = Layer::filled("L2", 8, 8, [9, 9, 9, 255]);
    doc.insert_layer(2, extra);
    doc.active = 2;
    let mut hist = History::default();
    hist.push_snapshot(snap);
    assert!(hist.undo(&mut doc));
    assert_eq!(doc.layers.len(), 2);
    assert_eq!(doc.active, 1);
    assert!(hist.redo(&mut doc));
    assert_eq!(doc.layers.len(), 3);
    assert_eq!(doc.active, 2);
}

#[test]
fn history_limit_is_enforced() {
    let mut doc = Document::new("t", 4, 4);
    let mut hist = History::default();
    for i in 0..50 {
        let mut l = Layer::filled("x", 4, 4, [i as u8, 0, 0, 255]);
        l.name = format!("L{i}");
        doc.insert_layer(1, l);
        hist.push_snapshot(doc.clone());
    }
    // cannot undo more than the limit of 32 steps
    let mut n = 0;
    while hist.undo(&mut doc) {
        n += 1;
        if n > 100 {
            break;
        }
    }
    assert!(n <= 32, "undo steps {n}");
}

#[test]
fn text_rasterisation_draws_glyphs() {
    let w = 200;
    let h = 64;
    let mut layer = Layer::new("L", w, h);
    let bb = crate::fonts::rasterize_text(&mut layer, w, h, "Sketchcraft", 10.0, 10.0, 32.0, [0, 0, 0, 255], false, None).unwrap();
    assert!(bb.2 > bb.0 + 50 && bb.3 > bb.1 + 10, "bbox {bb:?}");
    assert!(layer.px.chunks(4).any(|c| c[3] > 128));
    let (mw, mh) = crate::fonts::measure("Sketchcraft", 32.0, false);
    assert!(mw > 50.0 && mh > 30.0);
    // selection mask restricts the raster
    let mask = vec![0u8; w * h];
    let mut layer2 = Layer::new("L", w, h);
    assert!(crate::fonts::rasterize_text(&mut layer2, w, h, "X", 5.0, 5.0, 40.0, [0, 0, 0, 255], true, Some(&mask)).is_none());
}

#[test]
fn project_roundtrip_and_png_export() {
    let mut doc = Document::new("roundtrip", 40, 30);
    doc.layers[1] = Layer::filled("Ink", 40, 30, [12, 34, 56, 255]);
    doc.layers[1].opacity = 0.75;
    doc.layers[1].blend = BlendMode::Multiply;
    let second = Layer::filled("Top", 40, 30, [200, 100, 50, 128]);
    doc.insert_layer(2, second);
    doc.active = 2;

    let proj = tmp_path("roundtrip.skcraft");
    crate::io::save_project(&doc, &proj).unwrap();
    let loaded = crate::io::load_project(&proj).unwrap();
    assert_eq!((loaded.width, loaded.height), (40, 30));
    assert_eq!(loaded.layers.len(), 3);
    assert_eq!(loaded.layers[1].name, "Ink");
    assert_eq!(loaded.layers[1].px, doc.layers[1].px);
    assert_eq!(loaded.layers[2].px, doc.layers[2].px);
    assert!((loaded.layers[1].opacity - 0.75).abs() < 1e-3);
    assert_eq!(loaded.active, 2);
    let _ = std::fs::remove_file(&proj);

    let png = tmp_path("export.png");
    crate::io::export_png(&doc, &png).unwrap();
    let img = image::open(&png).unwrap().to_rgb8();
    assert_eq!(img.dimensions(), (40, 30));
    // pixel where only Background + Ink (0.75 multiply) + Top are composited
    let mut comp = Vec::new();
    doc.composite_all(&mut comp);
    let p = img.get_pixel(10, 10);
    assert!((p[0] as i32 - comp[(10 * 40 + 10) * 4] as i32).abs() <= 2);

    // importing an opaque PNG produces a white Background + an "Imported" layer holding the pixels
    let imported = crate::io::import_image(&png).unwrap();
    assert_eq!((imported.width, imported.height), (40, 30));
    assert_eq!(imported.layers.len(), 2);
    assert_eq!(imported.active, 1);
    assert_eq!(imported.layers[1].name, "Imported");
    let q = img.get_pixel(0, 0);
    assert_eq!(&imported.layers[1].px[0..4], &[q[0], q[1], q[2], 255]);
    assert_eq!(&imported.layers[0].px[0..4], &[255, 255, 255, 255]);
    let _ = std::fs::remove_file(&png);
}

#[test]
fn project_file_has_magic_header() {
    let doc = Document::new("magic", 8, 8);
    let proj = tmp_path("magic.skcraft");
    crate::io::save_project(&doc, &proj).unwrap();
    let bytes = std::fs::read(&proj).unwrap();
    assert_eq!(&bytes[..8], b"SKCRAFT1");
    let bad = tmp_path("bad.skcraft");
    std::fs::write(&bad, b"not a project").unwrap();
    assert!(crate::io::load_project(&bad).is_err());
    let _ = std::fs::remove_file(&proj);
    let _ = std::fs::remove_file(&bad);
}

#[test]
fn hsv_roundtrip() {
    for rgb in [[0, 0, 0], [255, 255, 255], [255, 0, 0], [12, 200, 77], [128, 128, 128]] {
        let (h, s, v) = crate::app::rgb_to_hsv(rgb);
        let back = crate::app::hsv_to_rgb(h, s, v);
        for i in 0..3 {
            assert!((back[i] as i32 - rgb[i] as i32).abs() <= 1, "{rgb:?} -> {back:?}");
        }
    }
}
