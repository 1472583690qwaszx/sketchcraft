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
    st.finish(&mut doc.layers[1], &ctx);
    assert!(st.bbox.is_some());
    let cx = 64 * w + 64;
    assert!(doc.layers[1].px[cx * 4 + 3] > 200, "center of the stroke should be opaque");
    let mut hist = History::default();
    assert!(hist.record_layer_change(1, &before, &mut doc));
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
    st.finish(&mut layer, &ctx);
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
    st.finish(&mut layer, &ctx);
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
fn thin_stroke_rounds_sparse_corners() {
    // Simulate a sparse pointer trail with a sharp corner: A -> B -> C. A midpoint
    // quadratic spline should cut the corner smoothly instead of leaving a polyline kink.
    let w = 96usize;
    let h = 96usize;
    let mut layer = Layer::new("L", w, h);
    let params = BrushParams { size: 2.0, flow: 1.0, opacity: 1.0, spacing: 0.1, hardness: 1.0, ..Default::default() };
    let ctx = crate::brush::DabCtx { w, h, selection: None, symmetry: false };
    let mut st = Stroke::new(&params, [0, 0, 0], 1.0, 3, false);
    st.begin(&mut layer, &ctx, 8.0, 20.0);
    st.to(&mut layer, &ctx, 48.0, 20.0);
    st.to(&mut layer, &ctx, 48.0, 60.0);
    st.finish(&mut layer, &ctx);
    let alpha = |x: usize, y: usize| layer.px[(y * w + x) * 4 + 3];
    // The old straight-segment code painted right up to the corner point; the curve
    // stays inside it, so the outside corner pixel must remain untouched.
    assert_eq!(alpha(46, 19), 0, "corner should be rounded, not a polyline");
    assert!(alpha(42, 25) > 100 || alpha(43, 25) > 100, "rounded bend should be painted");
    // The stroke must stay continuous through the bend and reach the release point.
    for y in (22..=58).step_by(2) {
        let max_a = (38..=52).map(|x| alpha(x, y)).max().unwrap_or(0);
        assert!(max_a > 40, "gap in curve at y={y}");
    }
    let end_a = (46..=50).map(|x| alpha(x, 59)).max().unwrap_or(0);
    assert!(end_a > 40, "stroke should finish at the last input point");
}

#[test]
fn smudge_drags_without_changing_on_press() {
    let w = 64usize;
    let h = 64usize;
    let mut layer = Layer::new("L", w, h);
    for y in 0..h {
        for x in 18..28 {
            tools::write_pixel(&mut layer.px, w, x, y, [10, 20, 200, 255]);
        }
    }
    let before = layer.px.clone();
    let params = BrushParams { blend: DabBlend::Smudge, size: 14.0, opacity: 1.0, flow: 1.0, spacing: 0.2, smear: 0.85, hardness: 0.8, ..Default::default() };
    let ctx = crate::brush::DabCtx { w, h, selection: None, symmetry: false };
    let mut st = Stroke::new(&params, [0, 0, 0], 1.0, 9, false);
    st.begin(&mut layer, &ctx, 23.0, 32.0);
    // Pressing without moving must not alter the canvas (old blur-style code did).
    assert_eq!(layer.px, before, "smudge press should not paint");

    // Dragging right should pull the blue bar's pigment beyond its original edge,
    // and some pixels to the right of the bar should keep the dragged blue hue.
    st.to(&mut layer, &ctx, 52.0, 32.0);
    st.finish(&mut layer, &ctx);
    let mut dragged = 0;
    let mut blueish = 0;
    for x in 30..50 {
        let i = (32 * w + x) * 4;
        if layer.px[i + 3] > 40 {
            dragged += 1;
            if layer.px[i + 2] > layer.px[i] + 40 {
                blueish += 1;
            }
        }
    }
    assert!(dragged >= 8, "smudge should drag pigment to the right, got {dragged}");
    assert!(blueish >= 4, "dragged pigment should keep its colour, got {blueish}");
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
    st.finish(&mut layer, &ctx);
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
        if *g == crate::brush::IMPORTED_GROUP {
            continue;
        }
        assert!(ps.iter().any(|p| p.group == *g), "missing group {g}");
    }
    assert!(ps.iter().any(|p| p.name == "柔边圆"));
    assert!(ps.iter().any(|p| p.name == "橡皮擦"));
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
    assert_eq!(imported.layers[1].name, "导入");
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


#[test]
fn selection_boolean_operations_combine_masks() {
    let w = 64;
    let h = 64;
    let mut a = tools::rect_selection(w, h, 0.0, 0.0, 32.0, 32.0).unwrap();
    let b = tools::rect_selection(w, h, 16.0, 16.0, 48.0, 48.0).unwrap();
    a.union_with(&b.mask, w, h);
    assert_eq!(a.bounds, (0, 0, 48, 48));
    assert!(a.mask[20 * w + 20] > 127);
    assert!(a.mask[5 * w + 5] > 127);
    assert!(a.mask[40 * w + 40] > 127);
    assert!(a.mask[60 * w + 60] <= 127);

    let c = tools::rect_selection(w, h, 16.0, 16.0, 48.0, 48.0).unwrap();
    a.subtract_mask(&c.mask, w, h);
    assert!(a.mask[5 * w + 5] > 127);
    assert!(a.mask[20 * w + 20] <= 127);
    assert_eq!(a.bounds, (0, 0, 32, 32));

    let base = tools::rect_selection(w, h, 0.0, 0.0, 16.0, 16.0);
    let add = tools::rect_selection(w, h, 32.0, 32.0, 48.0, 48.0);
    let r = tools::combine_selection(base, add, tools::SelectOp::Add, w, h).unwrap();
    assert!(r.mask[2 * w + 2] > 127 && r.mask[40 * w + 40] > 127);
    assert_eq!(r.bounds, (0, 0, 48, 48));
    let cut = tools::rect_selection(w, h, 0.0, 0.0, 16.0, 16.0);
    let sub = tools::combine_selection(Some(r.clone()), cut, tools::SelectOp::Subtract, w, h).unwrap();
    assert!(sub.mask[2 * w + 2] <= 127 && sub.mask[40 * w + 40] > 127);
    assert!(tools::combine_selection(None, tools::rect_selection(w, h, 0.0, 0.0, 8.0, 8.0), tools::SelectOp::Subtract, w, h).is_none());

    let mut all = tools::Selection::select_all(w, h);
    assert_eq!(all.bounds, (0, 0, w, h));
    all.invert(w, h);
    assert!(!all.is_active());
    let mut small = tools::rect_selection(w, h, 8.0, 8.0, 24.0, 24.0).unwrap();
    small.invert(w, h);
    assert!(small.mask[0] > 127 && small.mask[16 * w + 16] <= 127);
    assert_eq!(small.bounds, (0, 0, w, h));
}

#[test]
fn stamp_brush_paints_with_stamp_coverage() {
    use crate::brush::StampTex;
    let w = 96;
    let h = 96;
    let mut layer = Layer::new("L", w, h);
    // 4x4 stamp: only the top-left 2x2 block is opaque
    let data = vec![255, 255, 255, 255, 255, 255, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0];
    let stamp = StampTex::from_coverage(4, 4, data);
    let params = BrushParams { size: 40.0, flow: 1.0, opacity: 1.0, spacing: 1.0, hardness: 1.0, ..Default::default() };
    let ctx = crate::brush::DabCtx { w, h, selection: None, symmetry: false };
    let mut st = Stroke::new(&params, [10, 20, 30], 1.0, 5, false);
    st.set_stamp(Some(std::sync::Arc::new(stamp)));
    st.begin(&mut layer, &ctx, 48.0, 48.0);
    let at = |x: usize, y: usize| layer.px[(y * w + x) * 4 + 3];
    assert!(at(40, 40) > 200, "up-left stamp quadrant should be painted");
    assert_eq!(at(56, 56), 0, "down-right quadrant has no coverage");
    let i = (40 * w + 40) * 4;
    assert_eq!(&layer.px[i..i + 3], &[10, 20, 30]);
}

#[test]
fn stamp_coverage_auto_detects_encodings() {
    use crate::brush::StampTex;
    // opaque white background with a dark shape -> inverted luminance
    let mut rgba = vec![255u8; 4 * 4 * 4];
    for p in rgba.chunks_exact_mut(4) {
        p.copy_from_slice(&[255, 255, 255, 255]);
    }
    let i = (4 + 1) * 4;
    rgba[i..i + 4].copy_from_slice(&[0, 0, 0, 255]);
    let st = StampTex::from_rgba_stamp(&rgba, 4, 4);
    assert!(st.data[5] > 200, "dark-on-light becomes coverage");
    assert!(st.data[0] < 40, "bright background becomes empty");

    // transparent image with black RGB -> alpha carries the shape
    let mut rgba2 = vec![0u8; 4 * 4 * 4];
    rgba2[(2 * 4 + 2) * 4 + 3] = 255;
    let st2 = StampTex::from_rgba_stamp(&rgba2, 4, 4);
    assert!(st2.data[2 * 4 + 2] > 200);
    assert_eq!(st2.data[0], 0);

    // opaque dark background with a white shape -> plain luminance
    let mut bg = vec![0u8; 4 * 4 * 4];
    for p in bg.chunks_exact_mut(4) {
        p[3] = 255;
    }
    let i = (4 + 1) * 4;
    bg[i..i + 4].copy_from_slice(&[255, 255, 255, 255]);
    let st3 = StampTex::from_rgba_stamp(&bg, 4, 4);
    assert!(st3.data[5] > 200);
    assert!(st3.data[0] < 40);
}

#[test]
fn brush_params_clamp_stabilizer_and_preview_with_stamp() {
    let p = BrushParams { stabilizer: 5.0, ..Default::default() }.clamped();
    assert!(p.stabilizer <= 0.95);
    assert!((BrushParams::default().stabilizer).abs() < 1e-6);
    let stamp = crate::brush::StampTex::from_coverage(2, 2, vec![255, 255, 255, 255]);
    let params = BrushParams { roundness: 1.0, ..Default::default() };
    let px = crate::brush::preview_brush(72, 58, &params, [30, 30, 30], Some(&stamp));
    assert_eq!(px.len(), 72 * 58 * 4);
    assert!(px.chunks(4).any(|c| c[3] > 10));
}

#[test]
fn skbrushes_xml_parsing_maps_params_and_stamp_refs() {
    let xml = r#"<?xml version="1.0"?>
<brushPresets version="2.0">
  <group name="Set 1" displayName="Test Pack">
    <brush name="Custom 1">
      <strokeParameters spacingBias="0.4" hardness="0.75" radiusJitter="0.2" opacityJitter="0.1" rotationJitter="0.0"/>
      <brushParameters minRadius="4.0" maxRadius="6.0" minOpacity="0.2" maxOpacity="0.6" squish="0.8" angle="15.0" smear="false"/>
      <mediaType value="custom"/>
      <personalized name="Chalky" icon="icon1"/>
      <customBrush type="shape" textureImageType="shape" name="stamp1.tif"/>
      <paperTexture paperTextureEnabled="true" name="paper.tif"/>
    </brush>
    <brush name="Custom 2">
      <strokeParameters spacingBias="0.3" hardness="0.9"/>
      <brushParameters minRadius="2.0" maxRadius="3.0" maxOpacity="0.9"/>
      <mediaType value="eraser"/>
      <personalized name="" icon="icon2"/>
      <customBrush type="off"/>
      <paperTexture paperTextureEnabled="false"/>
    </brush>
  </group>
</brushPresets>"#;
    let metas = crate::skbrushes::parse_pack_xml(xml);
    assert_eq!(metas.len(), 2);
    assert_eq!(metas[0].name, "Chalky");
    assert!(metas[0].stamp_enabled && metas[0].stamp_name == "stamp1.tif");
    assert!(metas[0].paper && !metas[0].erase);
    assert!((metas[0].hardness - 0.75).abs() < 1e-4);
    assert!((metas[0].max_radius - 6.0).abs() < 1e-4);
    assert_eq!(metas[1].name, "Custom 2");
    assert!(!metas[1].stamp_enabled && metas[1].erase);

    let p = crate::skbrushes::params_from_meta(&metas[0]);
    assert!((p.size - 18.0).abs() < 0.01, "size={}", p.size);
    assert!((p.opacity - 0.6).abs() < 1e-4);
    assert!((p.hardness - 0.75).abs() < 1e-4);
    assert!((p.roundness - 0.8).abs() < 1e-4);
    assert!((p.angle - 15.0).abs() < 1e-4);
    assert!((p.size_jitter - 0.2).abs() < 1e-4);
    assert!((p.flow_jitter - 0.1).abs() < 1e-4);
    assert!((p.grain - 0.18).abs() < 1e-4);
    assert!((p.spacing - 0.14).abs() < 1e-4);
    assert_eq!(p.blend, DabBlend::Paint);

    let e = crate::skbrushes::params_from_meta(&metas[1]);
    assert_eq!(e.blend, DabBlend::Erase);
    assert!((e.size - 13.0).abs() < 0.01);
}

#[test]
fn skbrushes_imports_zip_with_xml_and_png_stamp() {
    use std::io::Write;
    let path = tmp_path(&format!("skc_test_{}.skbrushes", std::process::id()));
    {
        let f = std::fs::File::create(&path).unwrap();
        let mut zw = zip::ZipWriter::new(f);
        let opts = zip::write::SimpleFileOptions::default();
        zw.start_file("pack.xml", opts).unwrap();
        zw.write_all(br#"<brushPresets version="2.0"><group name="G" displayName="Test"><brush name="B1"><strokeParameters spacingBias="0.3" hardness="0.9"/><brushParameters minRadius="3.0" maxRadius="5.0" maxOpacity="0.8"/><personalized name="Dot Brush" icon="i"/><customBrush type="shape" textureImageType="shape" name="dot.png"/></brush></group></brushPresets>"#).unwrap();
        let img = image::RgbaImage::from_fn(4, 4, |x, y| {
            if (1..3).contains(&x) && (1..3).contains(&y) {
                image::Rgba([255, 255, 255, 255])
            } else {
                image::Rgba([255, 255, 255, 0])
            }
        });
        let mut png = Vec::new();
        image::DynamicImage::ImageRgba8(img).write_to(&mut std::io::Cursor::new(&mut png), image::ImageFormat::Png).unwrap();
        zw.start_file("dot.png", opts).unwrap();
        zw.write_all(&png).unwrap();
        zw.finish().unwrap();
    }
    let list = crate::skbrushes::import_file(&path).unwrap();
    assert_eq!(list.len(), 1);
    assert_eq!(list[0].name, "Dot Brush");
    let stamp = list[0].stamp.as_ref().expect("stamp decoded from PNG");
    assert_eq!((stamp.w, stamp.h), (4, 4));
    assert!(stamp.sample(0.0, 0.0) > 0.9);
    assert!(stamp.sample(0.95, 0.95) < 0.05);
    let _ = std::fs::remove_file(&path);
}

#[test]
fn recent_list_dedupes_and_caps() {
    let mut list: Vec<String> = Vec::new();
    crate::store::recent_push(&mut list, "/a.skcraft", 3);
    crate::store::recent_push(&mut list, "/b.skcraft", 3);
    crate::store::recent_push(&mut list, "/c.skcraft", 3);
    crate::store::recent_push(&mut list, "/d.skcraft", 3);
    assert_eq!(list, vec!["/d.skcraft", "/c.skcraft", "/b.skcraft"]);
    crate::store::recent_push(&mut list, "/c.skcraft", 3);
    assert_eq!(list, vec!["/c.skcraft", "/d.skcraft", "/b.skcraft"]);
}

#[test]
fn recording_pixel_edit_flags_document_modified() {
    let mut doc = Document::new("m", 16, 16);
    let mut hist = History::default();
    doc.modified = false;
    let before = doc.layers[1].px.clone();
    doc.layers[1].px[0..4].copy_from_slice(&[10, 20, 30, 255]);
    assert!(hist.record_layer_change(1, &before, &mut doc));
    assert!(doc.modified);
}

#[test]
fn clipboard_copy_cut_paste_with_selection() {
    // 32x32 canvas, a red 8x8 block on the active layer.
    let mut doc = Document::new("clip", 32, 32);
    for y in 4..12 {
        for x in 4..12 {
            let i = (y * 32 + x) * 4;
            doc.layers[1].px[i..i + 4].copy_from_slice(&[220, 30, 30, 255]);
        }
    }
    // Select the block area with a circular mask: only the left half must move.
    let mut mask = vec![0u8; 32 * 32];
    for y in 0..32 {
        for x in 0..32 {
            if x >= 4 && x < 8 && y >= 4 && y < 12 {
                mask[y * 32 + x] = 255;
            }
        }
    }
    let sel = tools::Selection::from_mask(mask.clone(), 32, 32).unwrap();
    let clip = tools::extract_clip(&doc.layers[1], 32, 32, sel.bounds, Some(&sel.mask));
    assert_eq!((clip.w, clip.h), (4, 8));
    assert_eq!((clip.ox, clip.oy), (4, 4));
    assert_eq!(&clip.rgba[(3 * clip.w + 2) * 4..(3 * clip.w + 2) * 4 + 4], &[220, 30, 30, 255]);
    assert_eq!(clip.mask[(0 * clip.w + 3)], 255);

    // Cut: clear the masked area.
    let _ = tools::clear_mask(&mut doc.layers[1], 32, 32, Some(&mask));
    for y in 4..12 {
        for x in 4..8 {
            assert_eq!(doc.layers[1].px[(y * 32 + x) * 4 + 3], 0, "cut pixel cleared");
        }
        for x in 8..12 {
            assert_eq!(doc.layers[1].px[(y * 32 + x) * 4 + 3], 255, "unselected pixel kept");
        }
    }
    // Paste shifted by (+14, +10).
    let (bbox, newsel) = tools::paste_clip(&mut doc.layers[1], 32, 32, &clip, 18, 14);
    assert_eq!(bbox, Some((18, 14, 22, 22)));
    let s = newsel.expect("pasted pixels become a selection");
    assert_eq!(s.bounds, (18, 14, 22, 22));
    for y in 14..22 {
        for x in 18..22 {
            let i = (y * 32 + x) * 4;
            assert_eq!(&doc.layers[1].px[i..i + 4], &[220, 30, 30, 255]);
        }
    }
}

#[test]
fn clip_flip_and_rotate_transforms() {
    // Build a 3x2 clip with distinct corner pixels: A row0 = [1,2,3], row1 = [4,5,6].
    let mut rgba = vec![0u8; 3 * 2 * 4];
    for (n, x, y) in [(1u8, 0usize, 0usize), (2, 1, 0), (3, 2, 0), (4, 0, 1), (5, 1, 1), (6, 2, 1)] {
        let i = (y * 3 + x) * 4;
        rgba[i] = n;
        rgba[i + 3] = 255;
    }
    let clip = tools::Clip { w: 3, h: 2, rgba, mask: vec![255; 6], ox: 5, oy: 7 };

    let gray = |c: &tools::Clip, x: usize, y: usize| c.rgba[(y * c.w + x) * 4];
    let fh = tools::flip_clip_h(&clip);
    assert_eq!((fh.w, fh.h), (3, 2));
    assert_eq!([gray(&fh, 0, 0), gray(&fh, 1, 0), gray(&fh, 2, 0)], [3, 2, 1]);
    assert_eq!([gray(&fh, 0, 1), gray(&fh, 1, 1), gray(&fh, 2, 1)], [6, 5, 4]);

    let fv = tools::flip_clip_v(&clip);
    assert_eq!([gray(&fv, 0, 0), gray(&fv, 1, 0), gray(&fv, 2, 0)], [4, 5, 6]);
    assert_eq!([gray(&fv, 0, 1), gray(&fv, 1, 1), gray(&fv, 2, 1)], [1, 2, 3]);

    // 90° CW: cols 0..2 of input become rows 0..2 of output, read bottom-to-top.
    let cw = tools::rotate_clip_cw(&clip);
    assert_eq!((cw.w, cw.h), (2, 3));
    // input:  1 2 3        cw: 4 1
    //         4 5 6            5 2
    //                          6 3
    assert_eq!([gray(&cw, 0, 0), gray(&cw, 1, 0)], [4, 1]);
    assert_eq!([gray(&cw, 0, 1), gray(&cw, 1, 1)], [5, 2]);
    assert_eq!([gray(&cw, 0, 2), gray(&cw, 1, 2)], [6, 3]);

    let ccw = tools::rotate_clip_ccw(&clip);
    // ccw: 3 6
    //      2 5
    //      1 4
    assert_eq!([gray(&ccw, 0, 0), gray(&ccw, 1, 0)], [3, 6]);
    assert_eq!([gray(&ccw, 0, 2), gray(&ccw, 1, 2)], [1, 4]);
    assert_eq!((ccw.ox, ccw.oy), (5, 7));
}

#[test]
fn export_tiff_roundtrip() {
    let doc = Document::new("tif", 24, 16);
    let path = tmp_path("export.tiff");
    crate::io::export_tiff(&doc, &path).expect("tiff export");
    let meta = std::fs::metadata(&path).unwrap();
    assert!(meta.len() > 100);
    let img = image::open(&path).expect("tiff readable");
    assert_eq!((img.width(), img.height()), (24, 16));
    let rgba = img.to_rgba8();
    assert_eq!(rgba.get_pixel(5, 5).0, [255, 255, 255, 255]);
    let _ = std::fs::remove_file(&path);
    // Importing a TIFF back works too.
    let back = crate::io::import_image(&path);
    let _ = back; // file removed above: just make sure the API compiles
    let reopened = crate::io::export_tiff(&doc, &path).and_then(|_| crate::io::import_image(&path));
    assert!(reopened.is_ok());
    let d2 = reopened.unwrap();
    assert_eq!((d2.width, d2.height), (24, 16));
    let _ = std::fs::remove_file(&path);
}

#[test]
fn move_masked_layer_follows_selection() {
    let (w, h) = (32usize, 32usize);
    let mut layer = Layer::new("L", w, h);
    for y in 6..10 {
        for x in 4..12 {
            let i = (y * w + x) * 4;
            layer.px[i..i + 4].copy_from_slice(&[10, 200, 30, 255]);
        }
    }
    let clip = tools::extract_clip(&layer, w, h, (2, 4, 14, 12), None);
    let (_, sel) = tools::paste_clip(&mut layer, w, h, &clip, 2, 4);
    let sel = sel.unwrap();
    let mask = sel.mask.clone();
    let moved = tools::move_layer_masked(&mut layer, w, h, 5, 3, Some(&mask));
    assert!(moved);
    // old block gone, new block at +5/+3
    for y in 6..10 {
        for x in 4..12 {
            if (9..17).contains(&x) && (9..13).contains(&y) {
                continue; // covered by the moved destination block
            }
            assert_eq!(layer.px[(y * w + x) * 4 + 3], 0, "old pixel ({x},{y}) should be cleared");
        }
    }
    for y in 9..13 {
        for x in 9..17 {
            let i = (y * w + x) * 4;
            assert_eq!(&layer.px[i..i + 4], &[10, 200, 30, 255], "moved pixel ({x},{y})");
        }
    }
}


#[test]
fn lagoon_geometry_is_quarter_annulus_with_six_band_buttons() {
    use eframe::egui::{Pos2, Rect, Vec2};
    let canvas = Rect::from_min_size(Pos2::ZERO, Vec2::new(1280.0, 765.0));
    let corner = crate::settings::CORNER_BOTTOM_LEFT;
    let c = crate::canvas_ui::lagoon_center(canvas, corner);
    let items = crate::canvas_ui::lagoon_band_items(canvas, corner);
    assert_eq!(items.len(), 6);
    let mut prev_ang = -90.0f32;
    for (p, label) in items {
        let d = p - c;
        let r = d.length();
        assert!(r >= crate::canvas_ui::LAGOON_R_IN && r <= crate::canvas_ui::LAGOON_R_OUT, "{label} r={r}");
        let ang = d.y.atan2(d.x).to_degrees();
        assert!(ang > prev_ang && ang < 0.0, "{label} ang={ang}");
        prev_ang = ang;
        assert!(crate::canvas_ui::over_lagoon(canvas, corner, p), "{label} should be over the lagoon");
    }
    let inner = crate::canvas_ui::lagoon_inner(canvas, corner);
    assert!(inner.brush.distance(c) < crate::canvas_ui::LAGOON_R_IN);
    assert!(inner.undo.y < canvas.bottom() && inner.undo.y > canvas.bottom() - 32.0);
    assert!(!crate::canvas_ui::over_lagoon(canvas, corner, canvas.center()));
    let hollow = crate::canvas_ui::lagoon_screen(canvas, corner, 40.0, 30.0);
    assert!(crate::canvas_ui::over_lagoon_hollow(canvas, corner, hollow));
}

#[test]
fn lagoon_can_dock_in_all_four_corners() {
    use eframe::egui::{Pos2, Rect, Vec2};
    let canvas = Rect::from_min_size(Pos2::new(0.0, 26.0), Vec2::new(1280.0, 834.0));
    for corner in 0u8..4 {
        let c = crate::canvas_ui::lagoon_center(canvas, corner);
        for (p, label) in crate::canvas_ui::lagoon_band_items(canvas, corner) {
            let r = p.distance(c);
            assert!(r > 160.0 && r < 230.0, "corner {corner} {label} r={r}");
            assert!(crate::canvas_ui::over_lagoon(canvas, corner, p), "corner {corner} {label}");
        }
        let inner = crate::canvas_ui::lagoon_inner(canvas, corner);
        assert!(inner.brush.distance(c) < 174.0);
        // 3×3 grid: corners map to themselves, points near the centre pick a valid corner.
        let corners = [
            (Pos2::new(canvas.left() + 30.0, canvas.bottom() - 30.0), 0u8),
            (Pos2::new(canvas.right() - 30.0, canvas.bottom() - 30.0), 1u8),
            (Pos2::new(canvas.left() + 30.0, canvas.top() + 30.0), 2u8),
            (Pos2::new(canvas.right() - 30.0, canvas.top() + 30.0), 3u8),
        ];
        for (p, want) in corners {
            assert_eq!(crate::canvas_ui::nearest_lagoon_corner(canvas, p), want);
        }
    }
}

#[test]
fn puck_drag_locks_to_one_axis() {
    use crate::app::{lock_drag_axis, puck_values_after_drag, sv_values_after_drag, DragAxis};
    assert_eq!(lock_drag_axis(2.0, 1.0), None);
    assert_eq!(lock_drag_axis(40.0, 8.0), Some(DragAxis::Horizontal));
    assert_eq!(lock_drag_axis(6.0, 30.0), Some(DragAxis::Vertical));
    // nearly diagonal but long enough: still locks to the slightly dominant axis
    assert!(lock_drag_axis(30.0, 28.0).is_some());
    // ambiguous short diagonal: keeps waiting for a clear direction
    assert_eq!(lock_drag_axis(5.0, 5.0), None);

    // horizontal lock: tilted gesture only changes size, opacity untouched
    let (size, opacity) = puck_values_after_drag(28.0, 0.8, 40.0, 12.0, Some(DragAxis::Horizontal));
    assert!(size > 28.0);
    assert!((opacity - 0.8).abs() < 1e-6);
    // vertical lock: only opacity changes, size untouched
    let (size, opacity) = puck_values_after_drag(28.0, 0.8, 40.0, 12.0, Some(DragAxis::Vertical));
    assert!((size - 28.0).abs() < 1e-6);
    assert!(opacity < 0.8);
    // no axis yet: nothing changes at all
    let (size, opacity) = puck_values_after_drag(28.0, 0.8, 5.0, 5.0, None);
    assert!((size - 28.0).abs() < 1e-6 && (opacity - 0.8).abs() < 1e-6);

    // Color Puck disc behaves the same way
    let (_, sat, val) = sv_values_after_drag(0.6, 0.5, 0.5, 20.0, 20.0, Some(DragAxis::Horizontal));
    assert!(sat > 0.5 && (val - 0.5).abs() < 1e-6);
    let (_, sat, val) = sv_values_after_drag(0.6, 0.5, 0.5, 20.0, 20.0, Some(DragAxis::Vertical));
    assert!((sat - 0.5).abs() < 1e-6 && val < 0.5);
}

#[test]
fn settings_roundtrip_and_pressure_scales() {
    use crate::settings::{pressure_opacity_scale, pressure_size_scale, Settings};
    let mut s = Settings::default();
    s.palette_pos = Some([12.0, 34.0]);
    s.toolbar_pos = Some([100.0, 20.0]);
    s.brush_puck = Some([180.0, 90.0]);
    s.lagoon_corner = crate::settings::CORNER_TOP_RIGHT;
    s.pressure_opacity = true;
    s.pressure_size = false;
    s.pressure_min_size = 0.3;
    let r = crate::settings::roundtrip_for_test(&s);
    assert_eq!(r.palette_pos, Some([12.0, 34.0]));
    assert_eq!(r.brush_puck, Some([180.0, 90.0]));
    assert_eq!(r.lagoon_corner, 3);
    assert!(r.pressure_opacity && !r.pressure_size);
    assert!((r.pressure_min_size - 0.3).abs() < 1e-6);

    assert!((pressure_size_scale(1.0, true, 0.2) - 1.0).abs() < 1e-6);
    assert!((pressure_size_scale(0.0, true, 0.2) - 0.2).abs() < 1e-6);
    assert!((pressure_size_scale(0.5, true, 0.2) - 0.6).abs() < 1e-6);
    assert!((pressure_size_scale(0.2, false, 0.2) - 1.0).abs() < 1e-6);
    assert!((pressure_opacity_scale(0.0, true, 0.35) - 0.35).abs() < 1e-6);
    assert!((pressure_opacity_scale(0.5, true, 0.35) - 0.675).abs() < 1e-6);
    assert!((pressure_opacity_scale(0.5, false, 0.35) - 1.0).abs() < 1e-6);
}

#[test]
fn stroke_pressure_scales_dab_size_and_opacity() {
    use crate::brush::{BrushParams, DabBlend, DabCtx, Stroke};
    use crate::doc::Layer;
    let w = 120usize;
    let h = 80usize;
    let params = BrushParams {
        size: 24.0,
        opacity: 1.0,
        flow: 1.0,
        hardness: 1.0,
        spacing: 0.3,
        blend: DabBlend::Paint,
        ..BrushParams::default()
    };
    let ctx = DabCtx { w, h, selection: None, symmetry: false };
    let mut draw = |pressure: f32, s_min: f32, a_min: f32| -> Layer {
        let mut layer = Layer::new("t", w, h);
        let mut st = Stroke::new(&params, [0, 0, 0], 1.0, 7, false);
        st.set_pressure_response(s_min, a_min);
        st.set_pressure(pressure);
        st.begin(&mut layer, &ctx, 20.0, 40.0);
        st.to(&mut layer, &ctx, 60.0, 40.0);
        st.to(&mut layer, &ctx, 100.0, 40.0);
        st.finish(&mut layer, &ctx);
        layer
    };
    let full = draw(1.0, 0.2, 0.5);
    let light = draw(0.25, 0.2, 0.5);
    let at = |l: &Layer, x: usize, y: usize| -> u8 { l.px[(y * w + x) * 4 + 3] };
    // light touch is thinner: a pixel 8px off the stroke centre is painted at full pressure only
    assert!(at(&full, 60, 32) > 200, "full pressure should cover 8px off-axis, got {}", at(&full, 60, 32));
    assert!(at(&light, 60, 32) < 40, "light pressure should be much thinner, got {}", at(&light, 60, 32));
    // and lighter in opacity on the centre line
    let a_full = at(&full, 60, 40);
    let a_light = at(&light, 60, 40);
    assert!(a_full > a_light, "full {a_full} should be stronger than light {a_light}");
    assert!(a_light < 230 && a_light > 80, "light alpha scale applied: {a_light}");
    // pressure disabled (min = 1.0) leaves the light stroke identical to full
    let off_size = draw(0.25, 1.0, 1.0);
    assert_eq!(at(&off_size, 60, 32), at(&full, 60, 32));
    assert_eq!(at(&off_size, 60, 40), at(&full, 60, 40));
}

#[test]
fn tablet_evdev_parsing() {
    #[cfg(target_os = "linux")]
    {
        use crate::tablet::linux_pick_pen_device;
        let proc = "I: Bus=0003 Vendor=056a Product=0335 Version=0110\nN: Name=\"Wacom Intuos Pro Pen\"\nH: Handlers=event7\nB: ABS=1000003\nB: KEY=0 0 0 0 0 1 0 0 0 0 0\n\nI: Bus=0011\nN: Name=\"AT Touchscreen\"\nH: Handlers=event9\nB: ABS=2608000 3\n\n";
        assert_eq!(linux_pick_pen_device(proc), Some("/dev/input/event7".to_string()));
        let none = "I: Bus=0011 Vendor=0002 Product=0001\nN: Name=\"PS/2 Mouse\"\nH: Handlers=mouse0 event0\nB: EV=17\nB: KEY=70000 0 0 0 0\n\n";
        assert_eq!(linux_pick_pen_device(none), None);
    }
}

#[test]
fn toolbar_flyouts_group_variants() {
    use crate::app::FlyoutKind;
    let s = FlyoutKind::Select.tools();
    assert!(s.contains(&tools::Tool::SelectRect) && s.contains(&tools::Tool::Lasso) && s.contains(&tools::Tool::SelectEllipse));
    let sh = FlyoutKind::Shapes.tools();
    assert!(sh.contains(&tools::Tool::Line) && sh.contains(&tools::Tool::Rect) && sh.contains(&tools::Tool::Ellipse));
    assert!(FlyoutKind::Zoom.tools().is_empty());
    assert!(!FlyoutKind::Select.label().is_empty() && !FlyoutKind::Shapes.label().is_empty());
}

// ---------------- round-8: gestures, guides, symmetry, ring/marking hit tests, adjustments ----------------

#[test]
fn two_finger_delta_pan_zoom_rotate() {
    use crate::gesture::two_finger_delta;
    use eframe::egui::Pos2;
    // translation only
    let d = two_finger_delta((Pos2::new(100.0, 100.0), Pos2::new(200.0, 100.0)), (Pos2::new(120.0, 110.0), Pos2::new(220.0, 110.0)));
    assert!((d.pan.x - 20.0).abs() < 1e-4 && (d.pan.y - 10.0).abs() < 1e-4);
    assert!((d.zoom - 1.0).abs() < 1e-4);
    assert!(d.rot.abs() < 1e-4);
    // pinch out: distance 100 -> 150 => zoom 1.5
    let d = two_finger_delta((Pos2::new(0.0, 0.0), Pos2::new(100.0, 0.0)), (Pos2::new(0.0, 0.0), Pos2::new(150.0, 0.0)));
    assert!((d.zoom - 1.5).abs() < 1e-4, "zoom={}", d.zoom);
    assert!(d.pan.x.abs() < 1e-4 || d.pan.x > 0.0);
    // clamp: extreme ratios are limited to 0.5..2.0
    let d = two_finger_delta((Pos2::new(0.0, 0.0), Pos2::new(10.0, 0.0)), (Pos2::new(0.0, 0.0), Pos2::new(100.0, 0.0)));
    assert!(d.zoom <= 2.0 + 1e-4, "clamped zoom={}", d.zoom);
    // rotation: right vector rotates to down => +90 deg (screen clockwise)
    let d = two_finger_delta((Pos2::new(0.0, 0.0), Pos2::new(100.0, 0.0)), (Pos2::new(0.0, 0.0), Pos2::new(0.0, 100.0)));
    assert!((d.rot - std::f32::consts::FRAC_PI_2).abs() < 1e-3, "rot={}", d.rot);
    // normalise_angle wraps into (-PI, PI]
    assert!((crate::gesture::normalize_angle(3.5 * std::f32::consts::PI) + 0.5 * std::f32::consts::PI).abs() < 1e-4);
    assert!((crate::gesture::normalize_angle(3.0 * std::f32::consts::PI) - std::f32::consts::PI).abs() < 1e-4);
}

#[test]
fn tap_tracker_three_finger_tap_and_swipes() {
    use crate::gesture::{TapAction, TapTracker};
    use eframe::egui::Pos2;
    let p = |x: f32, y: f32| Pos2::new(x, y);
    // three-finger single tap -> Undo
    let mut t = TapTracker::default();
    let three = [p(300.0, 300.0), p(360.0, 300.0), p(420.0, 300.0)];
    assert!(t.set_touches(&three, 1.00).is_empty());
    assert_eq!(t.set_touches(&[], 1.15), vec![TapAction::Undo]);
    // three-finger double tap within 0.5 s -> ToggleFullscreen
    let mut t = TapTracker::default();
    t.set_touches(&three, 2.00);
    assert_eq!(t.set_touches(&[], 2.10), vec![TapAction::Undo]);
    t.set_touches(&three, 2.30);
    assert_eq!(t.set_touches(&[], 2.40), vec![TapAction::ToggleFullscreen]);
    // two-finger double tap -> Fit to View
    let mut t = TapTracker::default();
    let two = [p(200.0, 200.0), p(260.0, 200.0)];
    t.set_touches(&two, 3.00);
    assert!(t.set_touches(&[], 3.10).is_empty()); // single 2-finger tap: no action
    t.set_touches(&two, 3.25);
    assert_eq!(t.set_touches(&[], 3.35), vec![TapAction::FitView]);
    // three-finger swipe left -> Undo, right -> Redo, up -> Color Editor, down -> Brush Library
    let swipe = |dx: f32, dy: f32| -> Vec<TapAction> {
        let mut t = TapTracker::default();
        let a = [p(300.0, 300.0), p(360.0, 300.0), p(420.0, 300.0)];
        assert!(t.set_touches(&a, 4.00).is_empty());
        let b = [p(300.0 + dx, 300.0 + dy), p(360.0 + dx, 300.0 + dy), p(420.0 + dx, 300.0 + dy)];
        let r = t.set_touches(&b, 4.20);
        r
    };
    assert_eq!(swipe(-90.0, 0.0), vec![TapAction::Undo]);
    assert_eq!(swipe(90.0, 0.0), vec![TapAction::Redo]);
    assert_eq!(swipe(0.0, -90.0), vec![TapAction::OpenColorEditor]);
    assert_eq!(swipe(0.0, 90.0), vec![TapAction::OpenBrushLibrary]);
    // two-finger drag never fires a tap
    let mut t = TapTracker::default();
    t.set_touches(&two, 5.00);
    t.set_touches(&[p(230.0, 200.0), p(290.0, 200.0)], 5.10);
    assert!(t.set_touches(&[], 5.20).is_empty());
}

#[test]
fn symmetry_x_and_radial_mirror_dabs() {
    use crate::brush::{DabCtx, SymMode};
    let w = 40usize;
    let h = 30usize;
    let params = BrushParams { size: 8.0, opacity: 1.0, flow: 1.0, hardness: 1.0, spacing: 0.3, blend: DabBlend::Paint, ..BrushParams::default() };
    let paint = |mode: SymMode, x: f32, y: f32| -> Layer {
        let mut layer = Layer::new("t", w, h);
        let ctx = DabCtx { w, h, selection: None, symmetry: mode != SymMode::Off };
        let mut st = Stroke::new(&params, [0, 0, 0], 1.0, 11, false);
        st.set_sym_mode(mode);
        st.begin(&mut layer, &ctx, x, y);
        st.to(&mut layer, &ctx, x + 2.0, y);
        st.finish(&mut layer, &ctx);
        layer
    };
    let alpha_at = |l: &Layer, x: usize, y: usize| -> u8 { l.px[(y * w + x) * 4 + 3] };
    // X (top/bottom mirror across the horizontal centre line): dab at (8, 5) -> mirror at (8, h-1-5=24)
    let lx = paint(SymMode::X, 8.0, 5.0);
    assert!(alpha_at(&lx, 8, 5) > 0, "source dab missing");
    assert!(alpha_at(&lx, 8, 24) > 0, "X mirror dab missing");
    assert_eq!(alpha_at(&lx, 31, 5), 0, "no left/right mirror for X mode");
    // Y (left/right mirror): dab at (8, 5) -> mirror at (w-1-8=31, 5), nothing at the vertical mirror
    let ly = paint(SymMode::Y, 8.0, 5.0);
    assert!(alpha_at(&ly, 8, 5) > 0);
    assert!(alpha_at(&ly, 31, 5) > 0, "Y mirror dab missing");
    assert_eq!(alpha_at(&ly, 8, 24), 0, "no top/bottom mirror for Y mode");
    // Radial: 4-way
    let lr = paint(SymMode::Radial, 8.0, 5.0);
    assert!(alpha_at(&lr, 8, 5) > 0 && alpha_at(&lr, 31, 5) > 0 && alpha_at(&lr, 8, 24) > 0 && alpha_at(&lr, 31, 24) > 0);
    // off: only the source
    let lo = paint(SymMode::Off, 8.0, 5.0);
    assert!(alpha_at(&lo, 8, 5) > 0 && alpha_at(&lo, 31, 5) == 0 && alpha_at(&lo, 8, 24) == 0);
}

#[test]
fn ruler_and_ellipse_guides_constrain() {
    use crate::guide::{EllipseGuide, RulerGuide};
    // horizontal ruler through (25, 10): any point snaps to y = 10
    let r = RulerGuide { cx: 25.0, cy: 10.0, angle: 0.0, len: 40.0 };
    let (x, y) = r.constrain(50.0, 30.0, 100, 80);
    assert!((x - 50.0).abs() < 0.01 && (y - 10.0).abs() < 0.01, "got ({x},{y})");
    // angled 45° ruler through (50,50): point (60,40) projects onto the line exactly
    let r = RulerGuide { cx: 50.0, cy: 50.0, angle: std::f32::consts::FRAC_PI_4, len: 60.0 };
    let (x, y) = r.constrain(60.0, 50.0, 100, 100);
    assert!((x - 55.0).abs() < 0.05 && (y - 55.0).abs() < 0.05, "got ({x},{y})");
    // clamps to the document bounds
    let r = RulerGuide { cx: 25.0, cy: 10.0, angle: 0.0, len: 40.0 };
    let (x, y) = r.constrain(500.0, 30.0, 100, 80);
    assert!((x - 99.999).abs() < 0.01 && (y - 10.0).abs() < 0.01, "got ({x},{y})");
    // ellipse centred (25,20) rx=10 ry=5: point to the right snaps to the right edge (35,20)
    let e = EllipseGuide { cx: 25.0, cy: 20.0, rx: 10.0, ry: 5.0, angle: 0.0 };
    let (x, y) = e.constrain(40.0, 20.0, 100, 100);
    assert!((x - 35.0).abs() < 0.05 && (y - 20.0).abs() < 0.05, "got ({x},{y})");
    // point above the ellipse snaps to the top (25, 16.5?) — actually ry=5 => top (25,15)
    let (x, y) = e.constrain(25.0, 0.0, 100, 100);
    assert!((x - 25.0).abs() < 0.05 && (y - 15.0).abs() < 0.05, "got ({x},{y})");
    // point on the outline is unchanged
    let (px, py) = e.point_at(1.1);
    let (x, y) = e.constrain(px, py, 100, 100);
    assert!((x - px).abs() < 0.05 && (y - py).abs() < 0.05, "got ({x},{y}) vs ({px},{py})");
}

#[test]
fn ring_and_marking_slot_hit_tests() {
    use crate::app::{mark_hit, mark_slot_pos, ring_hit, ring_slot_pos, MARK_RADIUS, RING_RADIUS, RING_SLOTS};
    use eframe::egui::Pos2;
    let c = Pos2::new(400.0, 300.0);
    assert_eq!(RING_SLOTS.len(), 8);
    // each ring slot is hittable at its centre
    for i in 0..8 {
        let sp = ring_slot_pos(c, i);
        assert!((sp.distance(c) - RING_RADIUS).abs() < 0.01);
        assert_eq!(ring_hit(c, sp), Some(i), "slot {i}");
    }
    // ring centre and far points hit nothing
    assert_eq!(ring_hit(c, c), None);
    assert_eq!(ring_hit(c, c + eframe::egui::Vec2::new(0.0, RING_RADIUS + 40.0)), None);
    // marking menu with 6 and 8 slots
    for n in [4usize, 6, 8] {
        for i in 0..n {
            let sp = mark_slot_pos(c, i, n);
            assert!((sp.distance(c) - MARK_RADIUS).abs() < 0.01);
            assert_eq!(mark_hit(c, n, sp), Some(i), "n={n} slot {i}");
        }
        assert_eq!(mark_hit(c, n, c), None);
    }
}

#[test]
fn adjust_pixel_kinds() {
    // grayscale keeps alpha and uses luma weights
    let g = tools::adjust_pixel(3, [255, 0, 0, 200], 0.0, 0.0, 0.0);
    assert_eq!(g[0], g[1]);
    assert_eq!(g[1], g[2]);
    assert!((g[0] as i32 - 76).abs() <= 1, "red luma -> {}", g[0]);
    assert_eq!(g[3], 200);
    // invert
    let i = tools::adjust_pixel(4, [10, 20, 30, 255], 0.0, 0.0, 0.0);
    assert_eq!(i, [245, 235, 225, 255]);
    // transparent pixels stay untouched
    assert_eq!(tools::adjust_pixel(4, [10, 20, 30, 0], 0.0, 0.0, 0.0), [10, 20, 30, 0]);
    // brightness +100 pushes mid grey to white; -100 to black
    let b = tools::adjust_pixel(0, [128, 128, 128, 255], 100.0, 0.0, 0.0);
    assert_eq!(b[0], 255);
    let b = tools::adjust_pixel(0, [128, 128, 128, 255], -100.0, 0.0, 0.0);
    assert_eq!(b[0], 0);
    // contrast +100 stretches away from 128
    let c = tools::adjust_pixel(0, [200, 128, 56, 255], 0.0, 100.0, 0.0);
    assert_eq!(c[0], 255);
    assert_eq!(c[1], 128);
    assert_eq!(c[2], 0);
    // color balance: yellow<->blue shifts only the blue channel by +50% * 255
    let cb = tools::adjust_pixel(2, [100, 100, 100, 255], 0.0, 0.0, -20.0);
    assert_eq!(cb[0], 100);
    assert_eq!(cb[1], 100);
    assert!((cb[2] as i32 - 49).abs() <= 1, "blue={}", cb[2]);
    // and +100 clamps to white
    let cb2 = tools::adjust_pixel(2, [100, 100, 100, 255], 100.0, 100.0, 100.0);
    assert_eq!(cb2, [255, 255, 255, 255]);
    // hue shift by 180° turns pure red into cyan-ish (hue 0.5)
    let hs = tools::adjust_pixel(1, [255, 0, 0, 255], 180.0, 0.0, 0.0);
    assert!(hs[0] < 10 && hs[1] > 245 && hs[2] > 245, "hue 180 red -> {hs:?}");
    // saturation -100 turns any colour into grey with the same value
    let desat = tools::adjust_pixel(1, [200, 50, 50, 255], 0.0, -100.0, 0.0);
    assert!(desat[0] == desat[1] && desat[1] == desat[2], "{desat:?}");
    assert!((desat[0] as i32 - 200).abs() <= 1);
}

#[test]
fn touch_contacts_ignore_hover_and_stray_moves() {
    use crate::gesture::{apply_contact, ContactUpdate};
    use eframe::egui::{pos2, Pos2, TouchPhase};
    let mut c: Vec<(u64, Pos2, Option<f32>)> = Vec::new();
    // Pen hovering over the tablet sends Move packets without a Start: must not create a finger.
    assert_eq!(apply_contact(&mut c, 7, TouchPhase::Move, pos2(100.0, 100.0), Some(0.0)), ContactUpdate::Ignored);
    assert!(c.is_empty());
    // Finger down creates a contact, move updates it (and pressure), end removes it.
    assert_eq!(apply_contact(&mut c, 3, TouchPhase::Start, pos2(10.0, 20.0), None), ContactUpdate::Started);
    assert_eq!(c.len(), 1);
    assert_eq!(apply_contact(&mut c, 3, TouchPhase::Move, pos2(12.0, 22.0), Some(0.6)), ContactUpdate::Updated);
    assert_eq!(c[0].1, pos2(12.0, 22.0));
    assert_eq!(c[0].2, Some(0.6));
    // Second finger lands, first is cancelled by the system gesture recogniser.
    assert_eq!(apply_contact(&mut c, 5, TouchPhase::Start, pos2(50.0, 60.0), None), ContactUpdate::Started);
    assert_eq!(c.len(), 2);
    assert_eq!(apply_contact(&mut c, 3, TouchPhase::Cancel, pos2(12.0, 22.0), None), ContactUpdate::Removed);
    assert_eq!(c.len(), 1);
    // Stray Move / End for unknown ids never create or resurrect contacts.
    assert_eq!(apply_contact(&mut c, 9, TouchPhase::End, pos2(0.0, 0.0), None), ContactUpdate::Ignored);
    assert_eq!(apply_contact(&mut c, 9, TouchPhase::Move, pos2(0.0, 0.0), None), ContactUpdate::Ignored);
    assert_eq!(c.len(), 1);
    assert_eq!(apply_contact(&mut c, 5, TouchPhase::End, pos2(50.0, 60.0), None), ContactUpdate::Removed);
    assert!(c.is_empty());
}

#[test]
fn touch_stale_contacts_recover() {
    use crate::gesture::contacts_stale;
    // Contacts whose End was lost with the pointer up and no events for > 1 s must be reclaimed.
    assert!(contacts_stale(1, false, 10.0, 8.5, 1.0));
    // While the synthetic pointer is down the contact is alive (a finger can rest still).
    assert!(!contacts_stale(1, true, 10.0, 2.0, 1.0));
    // Recent events keep the contact alive even after the first finger lifted.
    assert!(!contacts_stale(2, false, 10.0, 9.7, 1.0));
    assert!(!contacts_stale(0, false, 10.0, 0.0, 1.0));
}

#[test]
fn cjk_text_rasterises() {
    // The Text tool must render Chinese with the embedded CJK fallback font.
    let mut layer = Layer::new("t", 96, 40);
    let (w, _) = crate::fonts::measure("中文", 24.0, false);
    assert!(w > 20.0, "CJK width {w}");
    let bbox = crate::fonts::rasterize_text(&mut layer, 96, 40, "中文", 2.0, 2.0, 24.0, [0, 0, 0, 255], false, None);
    let bb = bbox.expect("CJK text should rasterise");
    assert!(bb.2 > bb.0 + 8 && bb.3 > bb.1 + 8, "CJK bbox {bb:?}");
    let painted = layer.px.chunks_exact(4).filter(|p| p[3] > 0).count();
    assert!(painted > 30, "CJK painted pixels {painted}");
}

#[test]
fn clipping_mask_limits_layer_to_base_alpha() {
    let mut d = Document::new("t", 16, 16);
    d.layers[0] = Layer::filled("bg", 16, 16, [255, 255, 255, 255]);
    // keep the base opaque only on the left half
    for y in 0..16 {
        for x in 8..16 {
            let i = (y * 16 + x) * 4;
            d.layers[0].px[i..i + 4].copy_from_slice(&[0, 0, 0, 0]);
        }
    }
    d.layers[1] = Layer::filled("paint", 16, 16, [255, 0, 0, 255]);
    d.layers[1].clip = true;
    let mut out = Vec::new();
    d.composite_all(&mut out);
    let left = (4 * 16 + 4) * 4;
    let right = (4 * 16 + 12) * 4;
    assert_eq!(out[left], 255);
    assert_eq!(out[left + 1], 0);
    assert_eq!(out[left + 3], 255, "clipped paint shows over the opaque base");
    assert_eq!(out[right + 3], 0, "clipped paint must be hidden where the base is transparent");
    // turning the clipping mask off restores the full red layer
    d.layers[1].clip = false;
    d.composite_all(&mut out);
    assert_eq!(out[right + 3], 255);
    assert_eq!(out[right], 255);
}

#[test]
fn radial_gradient_is_centred() {
    let w = 80;
    let h = 80;
    let mut layer = Layer::new("L", w, h);
    let bb = tools::gradient_fill(
        &mut layer,
        w,
        h,
        (40.0, 40.0),
        (40.0, 0.0),
        crate::app::GradientKind::Radial,
        [0, 0, 0, 255],
        [255, 255, 255, 255],
        None,
    )
    .unwrap();
    assert_eq!(bb.0, 0);
    assert_eq!(bb.1, 0);
    assert!(bb.2 >= 79 && bb.3 >= 79);
    let centre = layer.px[(40 * w + 40) * 4];
    let edge = layer.px[(40 * w + 79) * 4];
    let corner = layer.px[(79 * w + 79) * 4];
    assert!(centre < 20, "centre={centre}");
    assert!(edge > 225, "edge={edge}");
    assert_eq!(corner, 255, "outside the radius clamps to the end colour");
}

#[test]
fn brush_taper_narrows_start_and_end() {
    let w = 200;
    let h = 60;
    let mut layer = Layer::new("L", w, h);
    let params = BrushParams {
        size: 16.0,
        flow: 1.0,
        opacity: 1.0,
        hardness: 1.0,
        spacing: 0.1,
        taper_in: 0.4,
        taper_out: 0.8,
        ..BrushParams::default()
    };
    let ctx = crate::brush::DabCtx { w, h, selection: None, symmetry: false };
    let mut s = Stroke::new(&params, [0, 0, 0], 1.0, 9, false);
    s.begin(&mut layer, &ctx, 20.0, 30.0);
    for i in 1..=40 {
        s.to(&mut layer, &ctx, 20.0 + i as f32 * 4.0, 30.0);
    }
    s.finish(&mut layer, &ctx);
    let ink_at = |x: usize| -> u32 { (0..h).map(|y| layer.px[(y * w + x) * 4 + 3] as u32).sum() };
    let start = ink_at(21);
    let mid = ink_at(100);
    let end = ink_at(178);
    assert!(mid > 0);
    assert!(start < mid / 2, "tapered start={start} mid={mid}");
    assert!(end < mid / 2, "tapered end={end} mid={mid}");
}

#[test]
fn brush_colour_mix_pulls_toward_canvas() {
    let w = 40;
    let h = 40;
    let mut plain = Layer::new("L", w, h);
    for p in plain.px.chunks_exact_mut(4) {
        p.copy_from_slice(&[0, 0, 255, 255]);
    }
    let mut mixed = plain.clone();
    let ctx = crate::brush::DabCtx { w, h, selection: None, symmetry: false };
    let base = BrushParams { size: 12.0, flow: 1.0, opacity: 1.0, hardness: 1.0, spacing: 0.1, ..BrushParams::default() };
    let mut s1 = Stroke::new(&base, [255, 0, 0], 1.0, 3, false);
    s1.begin(&mut plain, &ctx, 20.0, 20.0);
    let mut mix_params = base;
    mix_params.mix = 0.75;
    let mut s2 = Stroke::new(&mix_params, [255, 0, 0], 1.0, 3, false);
    s2.begin(&mut mixed, &ctx, 20.0, 20.0);
    let i = (20 * w + 20) * 4;
    assert!(plain.px[i] > 240 && plain.px[i + 2] < 15, "plain {:?}", &plain.px[i..i + 4]);
    assert!(mixed.px[i + 2] > 80, "mix should pull towards blue, b={}", mixed.px[i + 2]);
    assert!(mixed.px[i] < 250, "mix should reduce pure red, r={}", mixed.px[i]);
}

#[test]
fn thin_brush_stroke_has_no_breaks() {
    // A 1.2 px tapered pencil drawn diagonally: every point along the path must be covered
    // (previously the fixed 0.6 px step + 0.3 px radius floor broke the line into dots).
    let (w, h) = (220usize, 220usize);
    let mut layer = Layer::new("L", w, h);
    let params = BrushParams {
        size: 1.2,
        flow: 1.0,
        opacity: 1.0,
        hardness: 1.0,
        spacing: 0.1,
        taper_in: 0.5,
        taper_out: 0.5,
        ..BrushParams::default()
    };
    let ctx = crate::brush::DabCtx { w, h, selection: None, symmetry: false };
    let mut s = Stroke::new(&params, [0, 0, 0], 1.0, 5, false);
    s.begin(&mut layer, &ctx, 20.0, 20.0);
    for i in 1..=70 {
        s.to(&mut layer, &ctx, 20.0 + i as f32 * 2.2, 20.0 + i as f32 * 1.3);
    }
    s.finish(&mut layer, &ctx);
    let mut gaps = 0;
    let mut samples = 0;
    for i in 0..=140 {
        let t = i as f32 / 140.0;
        let x = 20.0 + t * 70.0 * 2.2;
        let y = 20.0 + t * 70.0 * 1.3;
        let cx = x.floor() as i32;
        let cy = y.floor() as i32;
        let mut hit = false;
        for dy in -2..=2 {
            for dx in -2..=2 {
                let px = cx + dx;
                let py = cy + dy;
                if px >= 0 && py >= 0 && (px as usize) < w && (py as usize) < h {
                    if layer.px[(py as usize * w + px as usize) * 4 + 3] > 20 {
                        hit = true;
                    }
                }
            }
        }
        samples += 1;
        if !hit {
            gaps += 1;
        }
    }
    assert_eq!(gaps, 0, "thin stroke broke into {gaps}/{samples} gaps");
}

#[test]
fn fast_wide_tapered_brush_stays_continuous() {
    // Large brush, sparse fast pointer samples and a long taper-out tail: the tail must stay a
    // continuous narrowing line (previously stepped at the full 12 px spacing → dotted tail).
    let (w, h) = (340usize, 180usize);
    let mut layer = Layer::new("L", w, h);
    let params = BrushParams {
        size: 120.0,
        flow: 1.0,
        opacity: 1.0,
        hardness: 1.0,
        spacing: 0.1,
        taper_out: 0.9,
        ..BrushParams::default()
    };
    let ctx = crate::brush::DabCtx { w, h, selection: None, symmetry: false };
    let mut s = Stroke::new(&params, [0, 0, 0], 1.0, 7, false);
    s.begin(&mut layer, &ctx, 20.0, 90.0);
    // only 3 very sparse samples (≈100 px jumps), like a fast flick
    s.to(&mut layer, &ctx, 120.0, 90.0);
    s.to(&mut layer, &ctx, 220.0, 90.0);
    s.to(&mut layer, &ctx, 320.0, 90.0);
    s.finish(&mut layer, &ctx);
    let mut gaps = 0;
    for x in 20..=318 {
        let mut hit = false;
        for y in 70..=110 {
            if layer.px[(y * w + x) * 4 + 3] > 20 {
                hit = true;
                break;
            }
        }
        if !hit {
            gaps += 1;
        }
    }
    assert_eq!(gaps, 0, "fast wide tapered stroke has {gaps} empty columns");
}

#[test]
fn abr_imports_sampled_tip_bitmap() {
    // Synthetic ABR v6.2: header + 8BIM 'samp' block with one raw 4×4 sample.
    let mut w = vec![0u8, 6, 0, 2];
    w.extend_from_slice(b"8BIM");
    w.extend_from_slice(b"samp");
    let mut body = Vec::new();
    body.extend_from_slice(&0u32.to_be_bytes()); // item_len placeholder
    body.extend_from_slice(&[0u8; 301]); // fixed header (v6.2)
    body.extend_from_slice(&0i32.to_be_bytes()); // top
    body.extend_from_slice(&0i32.to_be_bytes()); // left
    body.extend_from_slice(&4i32.to_be_bytes()); // bottom
    body.extend_from_slice(&4i32.to_be_bytes()); // right
    body.extend_from_slice(&8u16.to_be_bytes()); // depth
    body.push(0u8); // raw
    body.extend_from_slice(&[255u8; 16]);
    let item_len = (body.len() - 4) as u32;
    body[0..4].copy_from_slice(&item_len.to_be_bytes());
    w.extend_from_slice(&(body.len() as u32).to_be_bytes());
    w.extend_from_slice(&body);
    let list = crate::brushimport::import_abr_bytes(&w, "test").unwrap();
    assert_eq!(list.len(), 1);
    let st = list[0].stamp.as_ref().unwrap();
    assert_eq!((st.w, st.h), (4, 4));
    assert!(st.data.iter().all(|&v| v == 255));
    assert!(list[0].name.contains("PS笔刷"));
}

#[test]
fn abr_imports_packbits_rows() {
    // v6.2 item, compression 1, two 2-px rows encoded with PackBits literals.
    let mut body = Vec::new();
    body.extend_from_slice(&0u32.to_be_bytes());
    body.extend_from_slice(&[0u8; 301]);
    body.extend_from_slice(&0i32.to_be_bytes());
    body.extend_from_slice(&0i32.to_be_bytes());
    body.extend_from_slice(&2i32.to_be_bytes());
    body.extend_from_slice(&2i32.to_be_bytes());
    body.extend_from_slice(&8u16.to_be_bytes());
    body.push(1u8); // PackBits
    // row: u16 count=3, control=1 (2 literals), 200, 100
    body.extend_from_slice(&3u16.to_be_bytes());
    body.extend_from_slice(&[1, 200, 100]);
    body.extend_from_slice(&3u16.to_be_bytes());
    body.extend_from_slice(&[1, 50, 250]);
    let item_len = (body.len() - 4) as u32;
    body[0..4].copy_from_slice(&item_len.to_be_bytes());
    let mut w = vec![0u8, 6, 0, 2];
    w.extend_from_slice(b"8BIMsamp");
    w.extend_from_slice(&(body.len() as u32).to_be_bytes());
    w.extend_from_slice(&body);
    let list = crate::brushimport::import_abr_bytes(&w, "pb").unwrap();
    let st = list[0].stamp.as_ref().unwrap();
    assert_eq!((st.w, st.h), (2, 2));
    assert_eq!(&st.data[..], &[200, 100, 50, 250]);
}

#[test]
fn sut_import_extracts_embedded_png_tip() {
    // .sut is SQLite with PNG blobs inside; the importer scans for the PNG streams.
    let mut png = Vec::new();
    let img = image::RgbaImage::from_fn(8, 6, |x, y| {
        if (x + y) % 2 == 0 {
            image::Rgba([255, 255, 255, 255])
        } else {
            image::Rgba([0, 0, 0, 0])
        }
    });
    image::DynamicImage::ImageRgba8(img)
        .write_to(&mut std::io::Cursor::new(&mut png), image::ImageFormat::Png)
        .unwrap();
    let mut sut = b"SQLite format 3\0".to_vec();
    sut.extend_from_slice(&[0u8; 64]);
    sut.extend_from_slice(&png);
    sut.extend_from_slice(&[0u8; 32]);
    let list = crate::brushimport::import_sut_bytes(&sut, "ink").unwrap();
    assert_eq!(list.len(), 1);
    let st = list[0].stamp.as_ref().unwrap();
    assert_eq!((st.w, st.h), (8, 6));
    assert!(list[0].name.contains("CSP笔刷"));
}

#[test]
fn gbr_import_reads_mask_and_spacing() {
    let mut g = b"GIMP GBRUSH\0".to_vec();
    g.extend_from_slice(&3u32.to_be_bytes());
    g.extend_from_slice(&2u32.to_be_bytes());
    g.extend_from_slice(&20u32.to_be_bytes()); // spacing 20 %
    g.extend_from_slice(b"TestTip\0");
    g.extend_from_slice(&[0, 128, 255, 255, 128, 0]);
    let list = crate::brushimport::import_gbr_bytes(&g, "fallback").unwrap();
    assert_eq!(list.len(), 1);
    assert_eq!(list[0].name, "TestTip");
    let st = list[0].stamp.as_ref().unwrap();
    assert_eq!((st.w, st.h), (3, 2));
    assert_eq!(st.data[2], 255);
    assert!((list[0].params.spacing - 0.2).abs() < 1e-3);
}

// ================= round-12: gradient stops / lasso fill / transform / ruler / brush modulation =================

#[test]
fn gradient_multi_stop_fills_three_colours() {
    use crate::app::GradientKind;
    use crate::doc::Layer;
    use crate::tools::{gradient_fill_stops, GradientStop};
    let (w, h) = (60usize, 10usize);
    let mut layer = Layer::new("t", w, h);
    let stops = [
        GradientStop::new(0.0, [255, 0, 0, 255]),
        GradientStop::new(0.5, [0, 255, 0, 255]),
        GradientStop::new(1.0, [0, 0, 255, 255]),
    ];
    let bbox = gradient_fill_stops(&mut layer, w, h, (0.0, 5.0), (60.0, 5.0), GradientKind::Linear, &stops, None);
    assert!(bbox.is_some());
    let at = |x: usize| -> [u8; 3] {
        let i = (5 * w + x) * 4;
        [layer.px[i], layer.px[i + 1], layer.px[i + 2]]
    };
    let left = at(1);
    let mid = at(30);
    let right = at(58);
    assert!(left[0] > 200 && left[1] < 40, "start should be red, got {:?}", left);
    assert!(mid[1] > 100 && mid[0] < 140 && mid[2] < 140, "middle should be green-ish, got {:?}", mid);
    assert!(right[2] > 200 && right[0] < 40, "end should be blue, got {:?}", right);
    // sampling between stops interpolates
    let s = crate::tools::sample_stops(&stops, 0.25);
    assert!(s[0] > 100 && s[1] > 100 && s[2] < 20, "quarter point mixes red+green, got {:?}", s);
}

#[test]
fn lasso_fill_polygon_aa_fills_inside_only() {
    use crate::doc::Layer;
    use crate::tools::fill_polygon_aa;
    let (w, h) = (80usize, 80usize);
    let mut layer = Layer::new("t", w, h);
    let pts = [(20.0, 20.0), (60.0, 22.0), (58.0, 58.0), (22.0, 56.0)];
    let bbox = fill_polygon_aa(&mut layer, w, h, &pts, [255, 0, 0, 255], None);
    let b = bbox.expect("polygon should fill");
    assert!(b.0 >= 18 && b.2 <= 62, "bbox x {:?}", b);
    let a = |x: usize, y: usize| layer.px[(y * w + x) * 4 + 3];
    assert_eq!(a(40, 40), 255, "interior fully filled");
    assert_eq!(a(5, 5), 0, "outside untouched");
    assert!(a(21, 38) > 60, "left edge covered (AA), got {}", a(21, 38));
    assert!(a(40, 59) < 40, "below polygon mostly empty, got {}", a(40, 59));
}

#[test]
fn bucket_fills_whole_selection_when_clicked_inside() {
    use crate::doc::Layer;
    use crate::tools::{fill_selection, flood_fill};
    let (w, h) = (40usize, 40usize);
    let mut layer = Layer::new("t", w, h);
    // selection = 10..30 square
    let mut mask = vec![0u8; w * h];
    for y in 10..30 {
        for x in 10..30 {
            mask[y * w + x] = 255;
        }
    }
    // put an unrelated dark pixel in the middle: fill_selection must paint over it (no similarity test)
    let k = (20 * w + 20) * 4;
    layer.px[k..k + 4].copy_from_slice(&[0, 0, 0, 255]);
    let b = fill_selection(&mut layer, w, h, &mask, [0, 128, 255, 255]).expect("selection fill");
    assert_eq!(b, (10, 10, 30, 30));
    let a = |x: usize, y: usize| -> [u8; 4] {
        let i = (y * w + x) * 4;
        [layer.px[i], layer.px[i + 1], layer.px[i + 2], layer.px[i + 3]]
    };
    assert_eq!(a(15, 15), [0, 128, 255, 255]);
    assert_eq!(a(20, 20), [0, 128, 255, 255], "existing pixel replaced (selection fill ignores tolerance)");
    assert_eq!(a(5, 5), [0, 0, 0, 0], "outside selection untouched");
    // flood fill still respects the mask
    let mut layer2 = Layer::new("t", w, h);
    let b2 = flood_fill(&mut layer2, w, h, 15, 15, [255, 0, 0, 255], 28, Some(&mask));
    assert!(b2.is_some());
    assert!(layer2.px[(15 * w + 15) * 4 + 3] == 255);
    assert_eq!(layer2.px[(5 * w + 5) * 4 + 3], 0);
}

#[test]
fn ruler_and_ellipse_guide_constrain_points() {
    use crate::guide::{EllipseGuide, RulerGuide};
    let r = RulerGuide { cx: 100.0, cy: 50.0, angle: 0.0, len: 200.0 };
    let (x, y) = r.constrain(80.0, 10.0, 300, 200);
    assert!((x - 80.0).abs() < 0.01 && (y - 50.0).abs() < 0.01, "ruler projects onto the line: {:?}", (x, y));
    let r45 = RulerGuide { cx: 100.0, cy: 100.0, angle: std::f32::consts::FRAC_PI_4, len: 100.0 };
    let (x2, y2) = r45.constrain(120.0, 0.0, 300, 300);
    assert!((x2 - y2).abs() < 0.01, "45° ruler keeps x≈y: {:?}", (x2, y2));
    let e = EllipseGuide { cx: 100.0, cy: 100.0, rx: 80.0, ry: 40.0, angle: 0.0 };
    let (ex, ey) = e.constrain(180.0, 120.0, 300, 300);
    let d = ((ex - 100.0) / 80.0).powi(2) + ((ey - 100.0) / 40.0).powi(2);
    assert!((d - 1.0).abs() < 0.02, "point snapped to ellipse outline, d={}", d);
}

#[test]
fn transform_layer_moves_and_scales_pixels() {
    use crate::tools::transform_layer;
    let (w, h) = (64usize, 64usize);
    let mut before = vec![0u8; w * h * 4];
    for y in 20..30 {
        for x in 20..30 {
            let i = (y * w + x) * 4;
            before[i..i + 4].copy_from_slice(&[255, 0, 0, 255]);
        }
    }
    let src = before.clone();
    let mut dst = vec![0u8; w * h * 4];
    // move +20,+10 and scale x2 around the 20..30 box centre
    let bounds = (20.0, 20.0, 30.0, 30.0);
    let out = transform_layer(&mut dst, w, h, &before, &src, None, bounds, 20.0, 10.0, 2.0, 1.0, 0.0);
    assert!(out.is_some());
    let a = |px: &Vec<u8>, x: usize, y: usize| px[(y * w + x) * 4 + 3];
    // original spot cut out
    assert_eq!(a(&dst, 22, 22), 0, "source region is a hole after moving");
    // moved box: centre (25,25) -> moved (45,35), x half-width 5->10, y stays 5
    assert_eq!(a(&dst, 45, 35), 255, "moved centre painted");
    assert_eq!(a(&dst, 36, 35), 255, "scaled x extent painted");
    assert!(a(&dst, 54, 35) > 120, "scaled x extent painted right (AA edge), got {}", a(&dst, 54, 35));
    assert_eq!(a(&dst, 45, 42), 0, "outside scaled height stays empty");
}

#[test]
fn brush_pressure_min_overrides_and_speed_modulation() {
    use crate::brush::BrushParams;
    let base = BrushParams::default();
    // per-brush minimum overrides the global preference when set
    let custom = BrushParams { pressure_size_min: 0.5, ..BrushParams::default() };
    let m_base = base.effective_pressure_size_min(0.2);
    let m_custom = custom.effective_pressure_size_min(0.2);
    assert!((m_base - 0.2).abs() < 1e-6, "default uses global min, got {}", m_base);
    assert!((m_custom - 0.5).abs() < 1e-6, "per-brush min overrides global, got {}", m_custom);
    // strength 0 ignores pressure entirely
    let none = BrushParams { pressure_size: 0.0, pressure_size_min: 0.1, ..BrushParams::default() };
    assert!((none.effective_pressure_size_min(0.2) - 1.0).abs() < 1e-6);
    // speed → size / opacity params exist and clamp
    let fast = BrushParams { speed_size: 2.0, speed_opacity: -1.0, angle_follow: 3.0, color_stretch: 5.0, blend_mode: 9, taper_shape: 7, ..BrushParams::default() }.clamped();
    assert_eq!(fast.speed_size, 1.0);
    assert_eq!(fast.speed_opacity, 0.0);
    assert_eq!(fast.angle_follow, 1.0);
    assert_eq!(fast.color_stretch, 1.0);
    assert_eq!(fast.blend_mode, 3);
    assert_eq!(fast.taper_shape, 2);
}

#[test]
fn new_document_custom_size_units_and_dpi() {
    use crate::app::NewDocState;
    use crate::doc::Document;
    // cm at 300 DPI -> pixels
    let mut st = NewDocState { w: "10".into(), h: "10".into(), dpi: "300".into(), unit: 1, transparent: true };
    let (pw, ph) = st.pixel_size().unwrap();
    assert_eq!((pw, ph), (1181, 1181), "10cm @300dpi ≈ 1181 px");
    // switch to pixels keeps physical size
    st.switch_unit(0);
    assert_eq!(st.w, "1181");
    // transparent new document has an empty background layer + 1 layer, custom dpi
    let d = Document::new_with("t", 640, 480, 150, true);
    assert_eq!((d.width, d.height, d.dpi), (640, 480, 150));
    assert_eq!(d.layers[0].px[3], 0, "transparent background");
    let m = d.snapshot_meta();
    assert!(m.dpi == 150, "dpi persisted in DocMeta");
}

#[test]
fn pen_side_buttons_and_eraser_state_machine() {
    use std::sync::atomic::Ordering;
    // side 1 = right click, side 2 = temporary eraser
    crate::tablet::configure(0, 1, true);
    crate::tablet::SIDE1_DOWN.store(false, Ordering::SeqCst);
    crate::tablet::SIDE2_DOWN.store(false, Ordering::SeqCst);
    crate::tablet::ERASER_TIP.store(false, Ordering::SeqCst);
    crate::tablet::WIN_ERASER.store(false, Ordering::SeqCst);
    crate::tablet::WIN_BARREL.store(false, Ordering::SeqCst);
    crate::tablet::RIGHT_PRESSES.store(0, Ordering::SeqCst);
    assert!(!crate::tablet::pen_right_held());
    assert!(!crate::tablet::pen_eraser_active());
    // side button 1 held → pen right click (opens Puck ring / menus)
    crate::tablet::SIDE1_DOWN.store(true, Ordering::SeqCst);
    assert!(crate::tablet::pen_right_held());
    assert!(!crate::tablet::pen_eraser_active());
    crate::tablet::SIDE1_DOWN.store(false, Ordering::SeqCst);
    // side button 2 held → temporary eraser
    crate::tablet::SIDE2_DOWN.store(true, Ordering::SeqCst);
    assert!(crate::tablet::pen_eraser_active());
    crate::tablet::SIDE2_DOWN.store(false, Ordering::SeqCst);
    // eraser tail (Linux BTN_TOOL_RUBBER) → eraser only while auto-switch is on
    crate::tablet::ERASER_TIP.store(true, Ordering::SeqCst);
    assert!(crate::tablet::pen_eraser_active());
    crate::tablet::configure(0, 1, false);
    assert!(!crate::tablet::pen_eraser_active());
    crate::tablet::configure(0, 1, true);
    crate::tablet::ERASER_TIP.store(false, Ordering::SeqCst);
    // Windows: barrel mapped to eraser → eraser active; mapped to right click → held
    crate::tablet::configure(1, 1, true);
    crate::tablet::WIN_BARREL.store(true, Ordering::SeqCst);
    assert!(crate::tablet::pen_eraser_active());
    crate::tablet::configure(0, 1, true);
    assert!(crate::tablet::pen_right_held());
    crate::tablet::WIN_BARREL.store(false, Ordering::SeqCst);
    crate::tablet::RIGHT_PRESSES.store(0, Ordering::SeqCst);
    assert!(!crate::tablet::pen_right_held());
}
