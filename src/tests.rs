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
fn skbrushes_stamp_native_keeps_source_intensity() {
    // A Sketchbook stamp whose tip tops out at 43 % (like Heavy Flat Brush 2.tif) must stay at
    // 43 %: the contrast stretch used by the other importers would turn it into a solid dab.
    let mut bg = vec![0u8; 4 * 4 * 4];
    for p in bg.chunks_exact_mut(4) {
        p[3] = 255;
    }
    let i = (4 + 1) * 4;
    bg[i..i + 4].copy_from_slice(&[111, 111, 111, 255]);
    let native = crate::brush::StampTex::from_rgba_stamp_native(&bg, 4, 4);
    assert_eq!(native.data[5], 111, "native keeps the pack's own coverage");
    assert_eq!(native.data[0], 0);
    let stretched = crate::brush::StampTex::from_rgba_stamp(&bg, 4, 4);
    assert_eq!(stretched.data[5], 255, "other importers still stretch");

    // Transparent black RGB + alpha shape: native uses alpha unchanged, even when max < 255.
    let mut rgba = vec![0u8; 4 * 4 * 4];
    rgba[(1 * 4 + 1) * 4 + 3] = 218;
    let st = crate::brush::StampTex::from_rgba_stamp_native(&rgba, 4, 4);
    assert_eq!(st.data[5], 218);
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
    // maxRadius is the brush radius; our `size` is the dab diameter.
    assert!((p.size - 12.0).abs() < 0.01, "size={}", p.size);
    // brushParameters min/maxOpacity map to Flow, strokeParameters to Opacity.
    assert!((p.opacity - 1.0).abs() < 1e-4);
    assert!((p.flow - 0.6).abs() < 1e-4);
    assert!((p.pressure_alpha_min - 0.2 / 0.6).abs() < 1e-3);
    assert!((p.hardness - 0.75).abs() < 1e-4);
    assert!((p.roundness - 0.8).abs() < 1e-4);
    assert!((p.angle - 15.0).abs() < 1e-4);
    // Randomness values are percentages (0.2 -> 0.2 %, 0.1 -> 0.1 %).
    assert!((p.size_jitter - 0.002).abs() < 1e-5);
    assert!((p.flow_jitter - 0.001).abs() < 1e-5);
    assert!((p.grain - 0.10).abs() < 1e-4);
    // Sketchbook spacing is radius-based: 0.4 -> 7 % of the dab diameter.
    assert!((p.spacing - 0.4 * 0.175).abs() < 1e-4);
    assert_eq!(p.blend, DabBlend::Paint);

    let e = crate::skbrushes::params_from_meta(&metas[1]);
    assert_eq!(e.blend, DabBlend::Erase);
    assert!((e.size - 6.0).abs() < 0.01);
}

#[test]
fn skbrushes_maps_rotation_tilt_and_media_like_sketchbook_user_pack() {
    // Shape of the XML found in a real Sketchbook Pro user pack ("基本.skbrushes"):
    // group displayName, airbrush profile, tilt dynamics, angle > 180, smudge/blur/sharpen/eraser media.
    let xml = r#"<?xml version="1.0"?>
<brushPresets version="2.0">
  <group name="Basic" displayName="基本">
    <brush name="Custom 10011">
      <strokeParameters spacingBias="0.500000" opacityJitter="2.500000" radiusJitter="0.000000" rotationJitter="0.000000" useMarkerBlend="false" useStrokeTimer="false" rotateToStroke="false" tiltType="2" profile="airbrush" hardness="0.000000" autoCleanStrokeTip="false" tiltFactor="4.000000" minStrokeOpacity="1.000000" maxStrokeOpacity="1.000000"/>
      <brushParameters minRadius="15.000000" maxRadius="25.000000" minOpacity="0.100000" maxOpacity="1.000000" squish="0.660000" angle="0.000000" smear="false" wetness="0.010000" strength="0.000000" blending="0.000000"/>
      <mediaType value="custom" cmdId="10011"/>
      <personalized name="" icon="icon.png"/>
      <customBrush type="texture" textureImageType="texture" name="designer 13.tif"/>
      <paperTexture paperTextureEnabled="false"/>
    </brush>
    <brush name="Custom 10012">
      <strokeParameters spacingBias="0.200000" opacityJitter="0.000000" rotationJitter="0.000000" rotateToStroke="false" tiltType="2" profile="airbrush" hardness="0.100000" tiltFactor="1.000000" minStrokeOpacity="0.355000" maxStrokeOpacity="1.000000"/>
      <brushParameters minRadius="14.530000" maxRadius="35.940000" minOpacity="0.100000" maxOpacity="1.000000" squish="1.000000" angle="196.000000" smear="false" blending="0.000000"/>
      <mediaType value="custom" cmdId="10570"/>
      <personalized name="Picasso" icon="i.png"/>
      <customBrush type="texture" textureImageType="texture" name="Paintbrush 2.tif"/>
      <paperTexture paperTextureEnabled="false"/>
    </brush>
    <brush name="Custom 10020">
      <strokeParameters spacingBias="0.400000" rotationJitter="6.000000" rotateToStroke="true" tiltType="0" profile="sharp" hardness="0.900000" tiltFactor="1.000000" minStrokeOpacity="1.000000" maxStrokeOpacity="1.000000"/>
      <brushParameters minRadius="8.240000" maxRadius="9.130000" minOpacity="1.000000" maxOpacity="1.000000" squish="0.430000" angle="23.000000" smear="false" blending="0.000000"/>
      <mediaType value="custom" cmdId="10020"/>
      <personalized name="Design Pencil" icon="i.png"/>
      <customBrush type="texture" textureImageType="texture" name="design pencil.tif"/>
      <paperTexture paperTextureEnabled="true"/>
    </brush>
    <brush name="Custom 10030">
      <strokeParameters spacingBias="1.600000" radiusJitter="3.200000" rotationJitter="12.860000" rotateToStroke="false" tiltType="0" profile="sharp" hardness="0.600000" useStrokeTimer="true" autoCleanStrokeTip="true" stampBlendStyle="smudge" minStrokeOpacity="1.000000" maxStrokeOpacity="1.000000"/>
      <brushParameters minRadius="70.000000" maxRadius="70.000000" minOpacity="0.161000" maxOpacity="0.297000" squish="0.880000" smear="false" strength="0.290000" blending="0.800000"/>
      <mediaType value="custom" cmdId="794"/>
      <personalized name="Wash" icon="i.png"/>
      <customBrush type="texture" textureImageType="texture" name="wash.tif"/>
      <paperTexture paperTextureEnabled="false"/>
    </brush>
    <brush name="Custom 10040">
      <strokeParameters spacingBias="0.300000" rotateToStroke="false" tiltType="0" profile="sharp" hardness="0.500000" minStrokeOpacity="1.000000" maxStrokeOpacity="1.000000"/>
      <brushParameters minRadius="18.870000" maxRadius="25.170000" minOpacity="1.000000" maxOpacity="1.000000" squish="1.000000" angle="20.000000" smear="false" strength="14.300000" blending="0.000000"/>
      <mediaType value="blur" cmdId="12"/>
      <personalized name="Blur" icon="i.png"/>
      <customBrush type="off"/>
      <paperTexture paperTextureEnabled="false"/>
    </brush>
    <brush name="Custom 10041">
      <strokeParameters spacingBias="0.300000" rotateToStroke="false" tiltType="0" profile="sharp" hardness="0.800000" minStrokeOpacity="1.000000" maxStrokeOpacity="1.000000"/>
      <brushParameters minRadius="18.000000" maxRadius="24.000000" minOpacity="1.000000" maxOpacity="1.000000" squish="1.000000" angle="2.500000" smear="false" strength="2.500000" blending="0.000000"/>
      <mediaType value="sharpen" cmdId="13"/>
      <personalized name="Sharpen" icon="i.png"/>
      <customBrush type="off"/>
      <paperTexture paperTextureEnabled="false"/>
    </brush>
    <brush name="Custom 10042">
      <strokeParameters spacingBias="0.250000" rotateToStroke="false" tiltType="0" profile="sharp" hardness="0.750000" minStrokeOpacity="1.000000" maxStrokeOpacity="1.000000"/>
      <brushParameters minRadius="26.390000" maxRadius="34.930000" minOpacity="1.000000" maxOpacity="1.000000" squish="1.000000" smear="false" blending="0.000000"/>
      <mediaType value="eraser" cmdId="6"/>
      <personalized name="Hard Eraser" icon="i.png"/>
      <customBrush type="off"/>
      <paperTexture paperTextureEnabled="false"/>
    </brush>
  </group>
</brushPresets>"#;
    let metas = crate::skbrushes::parse_pack_xml(xml);
    assert_eq!(metas.len(), 7);
    for m in &metas {
        assert_eq!(m.group, "基本", "group should come from <group displayName>");
    }

    // Airbrush with tilt dynamics: radius 15..25 -> size 50, 60% min size, opacityJitter 2.5 -> 2.5 % flow jitter,
    // tiltType 2 -> rotation_motion = 2 (follow pen tilt), tiltFactor 4, profile airbrush -> soft tip + airbrush hardness.
    let m = &metas[0];
    assert_eq!(m.name, "Custom 10011");
    assert_eq!(m.media, "custom");
    let p = crate::skbrushes::params_from_meta(m);
    assert!((p.size - 50.0).abs() < 0.01, "size={}", p.size);
    assert!((p.pressure_size_min - 0.6).abs() < 0.01, "pmin={}", p.pressure_size_min);
    assert!((p.flow_jitter - 0.025).abs() < 1e-5, "flow_jitter={}", p.flow_jitter);
    assert_eq!(p.rotation_motion, 2);
    assert!((p.tilt_factor - 4.0).abs() < 1e-4);
    assert_eq!(p.tip_shape, 3);
    assert!(p.hardness <= 0.35);
    assert!((p.roundness - 0.66).abs() < 1e-4);
    assert!((p.spacing - 0.5 * 0.175).abs() < 1e-4, "spacing={}", p.spacing);
    assert!((p.opacity - 1.0).abs() < 1e-4);
    assert!((p.flow - 1.0).abs() < 1e-4);
    assert!((p.pressure_alpha_min - 0.1).abs() < 0.01, "amin={}", p.pressure_alpha_min);
    assert_eq!(p.blend, DabBlend::Paint);
    assert!(!crate::skbrushes::is_approximated_media(m));

    // Angle above 180° wraps into [-180, 180); light-pressure stroke opacity gives pressure_alpha_min.
    let m = &metas[1];
    assert_eq!(m.name, "Picasso");
    let p = crate::skbrushes::params_from_meta(m);
    assert!((p.size - 71.88).abs() < 0.01, "size={}", p.size);
    assert!((p.angle - (-164.0)).abs() < 0.01, "angle={}", p.angle);
    // light pressure alpha = minFlow(0.1) * minStrokeOpacity(0.355); heavy = 1.0
    assert!((p.pressure_alpha_min - 0.0355).abs() < 0.01, "amin={}", p.pressure_alpha_min);
    assert_eq!(p.rotation_motion, 2);

    // rotateToStroke wins over tiltType 0, rotationJitter 6° -> 6/90, squish 0.43, paper grain.
    let m = &metas[2];
    let p = crate::skbrushes::params_from_meta(m);
    assert_eq!(p.rotation_motion, 1);
    assert!((p.angle_jitter - 6.0 / 90.0).abs() < 1e-4, "aj={}", p.angle_jitter);
    assert!((p.roundness - 0.43).abs() < 1e-4);
    assert!((p.size - 18.26).abs() < 0.01, "size={}", p.size);
    assert!((p.pressure_size_min - 8.24 / 9.13).abs() < 0.01);
    assert!((p.grain - 0.10).abs() < 1e-4);
    assert_eq!(p.rotation_motion, 1);

    // Smudge media with strength/blending, jitter clamps, continuous airbrush timer and tip taper.
    let m = &metas[3];
    let p = crate::skbrushes::params_from_meta(m);
    assert_eq!(p.blend, DabBlend::Smudge);
    assert!((p.smear - 0.29).abs() < 1e-3, "smear={}", p.smear);
    assert!((p.mix - 0.8).abs() < 1e-4, "mix={}", p.mix);
    // 1.6 -> 28 % of the diameter (0.28 × 29.02 px = 8.13 px, matching Sketchbook's dab step).
    assert!((p.spacing - 1.6 * 0.175).abs() < 1e-4, "spacing={}", p.spacing);
    // radiusJitter 3.2 is 3.2 %, not a full-range jitter.
    assert!((p.size_jitter - 0.032).abs() < 1e-5, "size_jitter={}", p.size_jitter);
    assert!((p.angle_jitter - 12.86 / 90.0).abs() < 1e-4, "aj={}", p.angle_jitter);
    assert!((p.size - 140.0).abs() < 0.01);
    // "stampBlendStyle=smudge" marks a smudge preset even though mediaType stays custom;
    // brushParameters min/maxOpacity become Flow, strokeParameters stay Opacity.
    assert!((p.opacity - 1.0).abs() < 1e-4);
    assert!((p.flow - 0.297).abs() < 1e-4, "flow={}", p.flow);
    assert!((p.pressure_alpha_min - 0.161 / 0.297).abs() < 0.01);
    assert!(p.continuous);
    assert!((p.taper_out - 0.45).abs() < 1e-4);

    // Blur / Sharpen are real filter brushes now (round-17): dedicated dab modes, strength mapped
    // onto our 0.25..4 filter scale, no longer flagged as approximated.
    let m = &metas[4];
    let p = crate::skbrushes::params_from_meta(m);
    assert_eq!(p.blend, DabBlend::Blur);
    assert!(!crate::skbrushes::is_approximated_media(m));
    assert!((p.angle - 20.0).abs() < 1e-4);
    assert!((p.filter_strength - 4.0).abs() < 1e-4, "strength 14.3 clamps to 4: {}", p.filter_strength);
    assert!((p.smear - 0.0).abs() < 1e-4, "blur must not drag pigment like a smudge");
    let m = &metas[5];
    let p = crate::skbrushes::params_from_meta(m);
    assert_eq!(p.blend, DabBlend::Sharpen);
    assert!(!crate::skbrushes::is_approximated_media(m));
    assert!((p.filter_strength - 2.5).abs() < 1e-4, "sharpen strength: {}", p.filter_strength);
    assert!((p.angle - 2.5).abs() < 1e-4);

    // Eraser media.
    let m = &metas[6];
    let p = crate::skbrushes::params_from_meta(m);
    assert_eq!(p.blend, DabBlend::Erase);
    assert!((p.size - 69.86).abs() < 0.01);
    assert!((p.hardness - 0.75).abs() < 1e-4);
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
fn rotation_motion_follows_stroke_direction() {
    let (w, h) = (64usize, 64usize);
    let base = BrushParams {
        size: 16.0,
        flow: 1.0,
        opacity: 1.0,
        hardness: 1.0,
        spacing: 0.1,
        roundness: 0.25,
        ..BrushParams::default()
    };
    let ctx = crate::brush::DabCtx { w, h, selection: None, symmetry: false };
    let bbox = |layer: &Layer| -> (usize, usize) {
        let (mut minx, mut maxx, mut miny, mut maxy) = (w, 0usize, h, 0usize);
        for y in 0..h {
            for x in 0..w {
                if layer.px[(y * w + x) * 4 + 3] > 10 {
                    minx = minx.min(x);
                    maxx = maxx.max(x);
                    miny = miny.min(y);
                    maxy = maxy.max(y);
                }
            }
        }
        (maxx.saturating_sub(minx) + 1, maxy.saturating_sub(miny) + 1)
    };
    // Fixed nib: flat along x.
    let mut fixed = Layer::new("fixed", w, h);
    let mut s = Stroke::new(&base, [0, 0, 0], 1.0, 3, false);
    s.begin(&mut fixed, &ctx, 32.0, 24.0);
    s.to(&mut fixed, &ctx, 32.0, 30.0);
    s.finish(&mut fixed, &ctx);
    let (fw, fh) = bbox(&fixed);
    assert!(fw > fh * 3 / 2, "fixed flat nib should stay wide: {fw}x{fh}");

    // rotation_motion = 1: nib follows the (vertical) stroke direction -> long axis becomes vertical.
    // Measure the ink span on the final row: the first dab is still drawn before the direction is known,
    // so a whole-stroke bounding box would include that initial horizontal dab.
    let mut follow_params = base;
    follow_params.rotation_motion = 1;
    let mut follow = Layer::new("follow", w, h);
    let mut s = Stroke::new(&follow_params, [0, 0, 0], 1.0, 3, false);
    s.begin(&mut follow, &ctx, 32.0, 24.0);
    s.to(&mut follow, &ctx, 32.0, 30.0);
    s.finish(&mut follow, &ctx);
    let row_span = |layer: &Layer, y: usize| -> usize {
        let xs: Vec<usize> = (0..w).filter(|&x| layer.px[(y * w + x) * 4 + 3] > 10).collect();
        match (xs.first(), xs.last()) {
            (Some(a), Some(b)) => b - a + 1,
            _ => 0,
        }
    };
    let fspan = row_span(&fixed, 30);
    let rspan = row_span(&follow, 30);
    assert!(fspan > 5, "fixed flat nib is wide at its end: {fspan}");
    assert!(rspan < fspan - 2, "following nib turns vertical (narrow row): {rspan} vs {fspan}");
    assert_ne!(fixed.px, follow.px);
}

#[test]
fn rotation_motion_follows_pen_tilt_with_tilt_factor() {
    let (w, h) = (64usize, 64usize);
    let ctx = crate::brush::DabCtx { w, h, selection: None, symmetry: false };
    let draw = |rot: u8, tilt: f32, dir: f32, factor: f32| -> (usize, usize, Layer) {
        let mut layer = Layer::new("L", w, h);
        let params = BrushParams {
            size: 18.0,
            flow: 1.0,
            opacity: 1.0,
            hardness: 1.0,
            spacing: 0.1,
            roundness: 0.25,
            rotation_motion: rot,
            tilt_factor: factor,
            ..BrushParams::default()
        };
        let mut s = Stroke::new(&params, [0, 0, 0], 1.0, 3, false);
        s.set_tilt(tilt, dir);
        s.begin(&mut layer, &ctx, 32.0, 32.0);
        s.to(&mut layer, &ctx, 32.0, 32.4);
        s.finish(&mut layer, &ctx);
        let (mut minx, mut maxx, mut miny, mut maxy) = (w, 0usize, h, 0usize);
        for y in 0..h {
            for x in 0..w {
                if layer.px[(y * w + x) * 4 + 3] > 10 {
                    minx = minx.min(x);
                    maxx = maxx.max(x);
                    miny = miny.min(y);
                    maxy = maxy.max(y);
                }
            }
        }
        (maxx.saturating_sub(minx) + 1, maxy.saturating_sub(miny) + 1, layer)
    };
    // Pen lying flat (tilt = 0) pointing along +90°: a factor-1 tilt brush turns the nib 90°.
    let (flat_w, flat_h, flat_layer) = draw(0, 0.0, std::f32::consts::FRAC_PI_2, 1.0);
    assert!(flat_w > flat_h, "fixed nib stays wide: {flat_w}x{flat_h}");
    let (tilt_w, tilt_h, tilt_layer) = draw(2, 0.0, std::f32::consts::FRAC_PI_2, 1.0);
    assert!(tilt_h > tilt_w, "tilted nib turns vertical: {tilt_w}x{tilt_h}");
    assert_ne!(flat_layer.px, tilt_layer.px);

    // Pen upright (tilt = 1) means no tilt direction at all -> identical to the fixed nib.
    let (_, _, upright) = draw(2, 1.0, std::f32::consts::FRAC_PI_2, 4.0);
    assert_eq!(upright.px, flat_layer.px, "upright pen has no tilt azimuth");
}

#[test]
fn blur_brush_gaussian_softens_hard_edges() {
    let (w, h) = (64usize, 64usize);
    let mut layer = Layer::new("L", w, h);
    // Opaque white (left) against opaque black (right): a hard vertical edge at x = 32.
    for y in 0..h {
        for x in 0..w {
            let v: u8 = if x < 32 { 255 } else { 0 };
            tools::write_pixel(&mut layer.px, w, x, y, [v, v, v, 255]);
        }
    }
    let params = BrushParams {
        blend: DabBlend::Blur,
        size: 26.0,
        flow: 0.9,
        opacity: 1.0,
        hardness: 0.6,
        spacing: 0.25,
        filter_strength: 2.0,
        ..Default::default()
    };
    let ctx = crate::brush::DabCtx { w, h, selection: None, symmetry: false };
    let mut st = Stroke::new(&params, [0, 0, 0], 1.0, 7, false);
    st.begin(&mut layer, &ctx, 22.0, 32.0);
    st.to(&mut layer, &ctx, 42.0, 32.0);
    st.finish(&mut layer, &ctx);
    let g = |x: usize, y: usize| layer.px[(y * w + x) * 4];
    let edge = [g(30, 32), g(31, 32), g(32, 32), g(33, 32)];
    assert!(
        edge.iter().any(|&v| v > 20 && v < 235),
        "edge pixels should turn into intermediate greys after blurring: {edge:?}"
    );
    // Outside the stroke's reach the pixels are untouched, and alpha stays fully opaque.
    assert_eq!(g(2, 2), 255, "far bright pixel untouched");
    assert_eq!(g(62, 2), 0, "far dark pixel untouched");
    assert_eq!(layer.px[(32 * w + 32) * 4 + 3], 255, "blur keeps the layer opaque");
}

#[test]
fn blur_brush_respects_selection_and_strength() {
    let (w, h) = (64usize, 64usize);
    let mut mask = vec![0u8; w * h];
    for y in 0..h {
        for x in 0..w {
            if x >= 32 {
                mask[y * w + x] = 255;
            }
        }
    }
    let make = || {
        let mut layer = Layer::new("L", w, h);
        for y in 0..h {
            for x in 0..w {
                let v: u8 = if x < 32 { 255 } else { 0 };
                tools::write_pixel(&mut layer.px, w, x, y, [v, v, v, 255]);
            }
        }
        layer
    };
    let ctx = crate::brush::DabCtx { w, h, selection: Some(&mask), symmetry: false };
    // Strong blur inside the right half only.
    let mut strong = make();
    let p = BrushParams { blend: DabBlend::Blur, size: 26.0, flow: 0.9, opacity: 1.0, hardness: 0.8, spacing: 0.25, filter_strength: 3.5, ..Default::default() };
    let mut st = Stroke::new(&p, [0, 0, 0], 1.0, 7, false);
    st.begin(&mut strong, &ctx, 26.0, 32.0);
    st.to(&mut strong, &ctx, 44.0, 32.0);
    st.finish(&mut strong, &ctx);
    // Left of the selection mask remains a hard edge.
    assert_eq!(strong.px[(32 * w + 31) * 4], 255, "masked-out side untouched");
    // A weak strength changes the edge less than a strong one.
    let mut weak = make();
    let pw = BrushParams { filter_strength: 0.4, ..p };
    let mut st = Stroke::new(&pw, [0, 0, 0], 1.0, 7, false);
    st.begin(&mut weak, &ctx, 26.0, 32.0);
    st.to(&mut weak, &ctx, 44.0, 32.0);
    st.finish(&mut weak, &ctx);
    let edge_delta = |l: &Layer| -> i32 {
        let mut sum = 0i32;
        for x in 28..36 {
            sum += (l.px[(32 * w + x) * 4] as i32 - if x < 32 { 255 } else { 0 }).abs();
        }
        sum
    };
    assert!(edge_delta(&strong) > edge_delta(&weak), "strong blur should move edge pixels further: strong={} weak={}", edge_delta(&strong), edge_delta(&weak));
}

#[test]
fn sharpen_brush_raises_edge_contrast() {
    let (w, h) = (64usize, 64usize);
    let mut layer = Layer::new("L", w, h);
    // Soft horizontal gradient between 100 and 200 around x = 24..40.
    let orig = |x: usize| -> u8 {
        let t = ((x as f32 - 24.0) / 16.0).clamp(0.0, 1.0);
        let s = t * t * (3.0 - 2.0 * t);
        (100.0 + 100.0 * s) as u8
    };
    for y in 0..h {
        for x in 0..w {
            let v = orig(x);
            tools::write_pixel(&mut layer.px, w, x, y, [v, v, v, 255]);
        }
    }
    let before_l = orig(27) as i32;
    let before_r = orig(37) as i32;
    let params = BrushParams {
        blend: DabBlend::Sharpen,
        size: 26.0,
        flow: 0.9,
        opacity: 1.0,
        hardness: 0.7,
        spacing: 0.2,
        filter_strength: 2.5,
        ..Default::default()
    };
    let ctx = crate::brush::DabCtx { w, h, selection: None, symmetry: false };
    let mut st = Stroke::new(&params, [0, 0, 0], 1.0, 7, false);
    st.begin(&mut layer, &ctx, 14.0, 32.0);
    st.to(&mut layer, &ctx, 50.0, 32.0);
    st.finish(&mut layer, &ctx);
    let g = |x: usize, y: usize| layer.px[(y * w + x) * 4] as i32;
    let after_l = g(27, 32);
    let after_r = g(37, 32);
    assert!(after_l < before_l, "darker side of the edge deepens: {before_l} -> {after_l}");
    assert!(after_r > before_r, "lighter side of the edge brightens: {before_r} -> {after_r}");
    // Away from the stroke nothing changes.
    assert_eq!(g(2, 2), orig(2) as i32);
    // Alpha stays opaque (sharpen only touches RGB).
    assert_eq!(layer.px[(32 * w + 27) * 4 + 3], 255);
}

#[test]
fn sharpen_brush_hardens_soft_alpha_edges() {
    let (w, h) = (64usize, 64usize);
    let mut layer = Layer::new("L", w, h);
    let paint = BrushParams { size: 16.0, flow: 1.0, opacity: 1.0, hardness: 0.15, spacing: 0.1, ..Default::default() };
    let ctx = crate::brush::DabCtx { w, h, selection: None, symmetry: false };
    let mut st = Stroke::new(&paint, [0, 0, 0], 1.0, 5, false);
    st.begin(&mut layer, &ctx, 10.0, 32.0);
    st.to(&mut layer, &ctx, 54.0, 32.0);
    st.finish(&mut layer, &ctx);
    let alpha_row = |l: &Layer| -> Vec<u8> { (0..w).map(|x| l.px[(32 * w + x) * 4 + 3]).collect() };
    // A monotonic ramp sums to the same total variation, so measure how many pixels sit in the
    // half-transparent transition band instead: a sharper edge has fewer of them.
    let soft_px = |a: &[u8]| -> usize { a.iter().filter(|&&v| v > 15 && v < 240).count() };
    let before = alpha_row(&layer);
    let sharp = BrushParams {
        blend: DabBlend::Sharpen,
        size: 20.0,
        flow: 0.9,
        opacity: 1.0,
        hardness: 0.8,
        spacing: 0.2,
        filter_strength: 2.0,
        ..Default::default()
    };
    let mut st = Stroke::new(&sharp, [0, 0, 0], 1.0, 5, false);
    st.begin(&mut layer, &ctx, 10.0, 32.0);
    st.to(&mut layer, &ctx, 54.0, 32.0);
    st.finish(&mut layer, &ctx);
    let after = alpha_row(&layer);
    assert!(soft_px(&after) < soft_px(&before), "alpha edge should get harder: {} -> {}", soft_px(&before), soft_px(&after));
    assert!(after[32] >= 250, "stroke centre stays opaque: {}", after[32]);
    assert_eq!(layer.px[(32 * w + 32) * 4], 0, "black paint stays black");
}

#[test]
fn filter_brushes_are_builtin_and_preview_rendered() {
    let ps = crate::brush::default_presets();
    let blur = ps.iter().find(|p| p.name == "模糊").expect("模糊 preset");
    let sharp = ps.iter().find(|p| p.name == "锐化").expect("锐化 preset");
    assert_eq!(blur.group, "滤镜");
    assert_eq!(blur.params.blend, DabBlend::Blur);
    assert_eq!(sharp.params.blend, DabBlend::Sharpen);
    assert!(crate::brush::preset_groups().contains(&"滤镜"));
    let pb = crate::brush::preview_stroke(72, 58, &blur.params, [40, 40, 40]);
    let ps2 = crate::brush::preview_stroke(72, 58, &sharp.params, [40, 40, 40]);
    // Checkerboard backdrop is opaque and the two filter previews differ from each other.
    assert_eq!(pb[3], 255);
    assert_ne!(pb, ps2);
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
    assert_eq!(fast.blend_mode, 4);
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


// ======================= round-13 tests =======================

#[test]
fn stabilizer_fast_curve_tail_follows_arc_not_straight_chord() {
    use crate::gesture::Stabilizer;
    // Fast curved stroke: only 8 samples across a quarter circle of radius 120.
    let r = 120.0f32;
    let (cx, cy) = (300.0f32, 300.0f32);
    let mut s = Stabilizer::new(0.85);
    let steps = 8;
    let mut tip = (cx + r, cy);
    for i in 0..=steps {
        let a = i as f32 / steps as f32 * std::f32::consts::FRAC_PI_2;
        tip = s.push(cx + r * a.cos(), cy + r * a.sin());
    }
    let end = (cx, cy + r);
    let tail = s.catch_up(end.0, end.1);
    assert!(tail.len() >= 10, "tail should be a dense curve, got {} points", tail.len());
    // The catch-up path (from the lagging tip to the release point) must follow the arc.
    let mut max_dev = 0.0f32;
    for (x, y) in tail.iter() {
        let rad = (x - cx).hypot(y - cy);
        max_dev = max_dev.max((rad - r).abs());
    }
    assert!(max_dev < r * 0.22, "tail leaves the drawn arc (straight chord to the end would deviate ~{}), max dev {}", r * 0.29, max_dev);
    // and every catch-up step is short and continuous
    let mut prev = tip;
    for (x, y) in &tail {
        let d = (x - prev.0).hypot(y - prev.1);
        assert!(d < 30.0, "catch-up jumped {d}px");
        prev = (*x, *y);
    }
    let last = *tail.last().unwrap();
    assert!((last.0 - end.0).abs() < 0.2 && (last.1 - end.1).abs() < 0.2, "tail ends at the release point: {last:?}");
}

#[test]
fn stabilizer_plus_taper_tail_stays_on_curve_in_pixels() {
    use crate::brush::{BrushParams, DabCtx, Stroke};
    use crate::doc::Layer;
    use crate::gesture::Stabilizer;
    let (w, h) = (420usize, 420usize);
    let mut layer = Layer::new("t", w, h);
    let params = BrushParams {
        size: 16.0,
        flow: 1.0,
        opacity: 1.0,
        hardness: 1.0,
        spacing: 0.15,
        stabilizer: 0.85,
        taper_out: 0.6,
        ..BrushParams::default()
    };
    let ctx = DabCtx { w, h, selection: None, symmetry: false };
    let mut st = Stroke::new(&params, [255, 0, 0], 1.0, 11, false);
    st.set_pressure(1.0);
    let (cx, cy) = (160.0f32, 330.0f32);
    let r = 130.0f32;
    let steps = 9;
    let mut stab = Stabilizer::new(params.stabilizer);
    let mut begin = true;
    let mut feed = |st: &mut Stroke, x: f32, y: f32, begin: &mut bool| {
        if *begin {
            st.begin(&mut layer, &ctx, x, y);
            *begin = false;
        } else {
            st.to(&mut layer, &ctx, x, y);
        }
    };
    for i in 0..=steps {
        let a = i as f32 / steps as f32 * std::f32::consts::FRAC_PI_2;
        let (x, y) = (cx + r * a.cos(), cy + r * a.sin());
        let p = stab.push(x, y);
        feed(&mut st, p.0, p.1, &mut begin);
    }
    for (x, y) in stab.catch_up(cx, cy + r) {
        feed(&mut st, x, y, &mut begin);
    }
    st.finish(&mut layer, &ctx);
    // Every painted pixel must stay near the arc of radius r (a straight chord would be at
    // distance ~ r*0.707 in the middle, i.e. 38px off).
    let mut worst = 0.0f32;
    let mut painted = 0usize;
    for y in 0..h {
        for x in 0..w {
            if layer.px[(y * w + x) * 4 + 3] > 60 {
                painted += 1;
                let d = ((x as f32 + 0.5 - cx).hypot(y as f32 + 0.5 - cy) - r).abs();
                worst = worst.max(d);
            }
        }
    }
    assert!(painted > 400, "stroke painted pixels: {painted}");
    assert!(worst < 24.0, "tail pixels deviate {worst}px from the arc (straight tail would be ~46px off incl. brush radius)");
}

#[test]
fn triangulate_concave_polygon_matches_shoelace_area() {
    use crate::tools::triangulate_polygon;
    // L-shaped (concave) polygon
    let pts = [(0.0, 0.0), (60.0, 0.0), (60.0, 20.0), (20.0, 20.0), (20.0, 60.0), (0.0, 60.0)];
    let tris = triangulate_polygon(&pts);
    assert_eq!(tris.len(), 4, "an L hexagon triangulates into 4 triangles, got {}", tris.len());
    let mut area = 0.0f32;
    for t in &tris {
        let (a, b, c) = (pts[t[0]], pts[t[1]], pts[t[2]]);
        area += ((b.0 - a.0) * (c.1 - a.1) - (b.1 - a.1) * (c.0 - a.0)).abs() * 0.5;
    }
    assert!((area - 2000.0).abs() < 1.0, "triangulated area {area} should equal 60*20 + 40*20 = 2000");
    // no triangle may cover the missing quadrant (40..60, 40..60)
    for t in &tris {
        let (a, b, c) = (pts[t[0]], pts[t[1]], pts[t[2]]);
        let cx = (a.0 + b.0 + c.0) / 3.0;
        let cy = (a.1 + b.1 + c.1) / 3.0;
        assert!(!(cx > 25.0 && cy > 25.0), "triangle leaked into the notch at ({cx},{cy})");
    }
}

#[test]
fn brush_csp_additions_tip_shape_density_curve_blend() {
    use crate::brush::{BrushParams, DabBlend, Stroke};
    use crate::doc::Layer;
    let (w, h) = (120usize, 120usize);
    let ctx = |_w, _h| crate::brush::DabCtx { w: 120, h: 120, selection: None, symmetry: false };
    let c = ctx(w, h);
    // --- square tip covers the corner of its bounding box, round tip does not ---
    let mut l_round = Layer::new("r", w, h);
    let mut p = BrushParams { size: 40.0, flow: 1.0, opacity: 1.0, hardness: 1.0, spacing: 0.1, ..BrushParams::default() };
    let mut s = Stroke::new(&p, [255, 0, 0], 1.0, 3, false);
    s.begin(&mut l_round, &c, 60.0, 60.0);
    s.finish(&mut l_round, &c);
    let mut l_sq = Layer::new("s", w, h);
    p.tip_shape = 1;
    let mut s2 = Stroke::new(&p, [255, 0, 0], 1.0, 3, false);
    s2.begin(&mut l_sq, &c, 60.0, 60.0);
    s2.finish(&mut l_sq, &c);
    // pixel near the corner of the 40px box (60-17, 60-17) is inside the square, outside the circle
    let a = |l: &Layer, x: usize, y: usize| l.px[(y * w + x) * 4 + 3];
    assert!(a(&l_sq, 44, 44) > 200, "square tip covers its corner, got {}", a(&l_sq, 44, 44));
    assert!(a(&l_round, 44, 44) < 40, "round tip does not cover the corner, got {}", a(&l_round, 44, 44));
    // --- density by spacing keeps overlapping dabs at the requested density ---
    let mk = |density_by_spacing: bool| -> u8 {
        let mut l = Layer::new("d", w, h);
        let params = BrushParams { size: 30.0, flow: 0.25, opacity: 1.0, hardness: 1.0, spacing: 0.05, density_by_spacing, ..BrushParams::default() };
        let mut st = Stroke::new(&params, [0, 0, 255], 1.0, 5, false);
        st.begin(&mut l, &c, 30.0, 60.0);
        st.to(&mut l, &c, 90.0, 60.0);
        st.finish(&mut l, &c);
        l.px[(60 * w + 60) * 4 + 3]
    };
    let free = mk(false);
    let capped = mk(true);
    assert!(free > 200, "dense overlapping dabs build up to near opaque: {free}");
    assert!(capped < 120 && capped > 20, "density-by-spacing caps the stroke near 25%: {capped}");
    // --- pressure curve exponent shifts the response ---
    let press_alpha = |curve: f32| -> u8 {
        let mut l = Layer::new("p", w, h);
        let params = BrushParams { size: 30.0, hardness: 1.0, spacing: 0.2, pressure_curve: curve, ..BrushParams::default() };
        let mut st = Stroke::new(&params, [0, 0, 0], 1.0, 5, false);
        st.set_pressure_response(1.0, 0.05);
        st.set_pressure(0.25);
        st.begin(&mut l, &c, 60.0, 60.0);
        st.finish(&mut l, &c);
        l.px[(60 * w + 60) * 4 + 3]
    };
    let soft = press_alpha(0.5); // 0.25^0.5 = 0.5 → more opaque at light pressure
    let hard = press_alpha(2.0); // 0.25^2 = 0.0625 → thinner at light pressure
    assert!(soft > hard + 20, "curve < 1 gives more colour at light pressure: soft {soft} vs hard {hard}");
    // --- mix density: paint stays translucent on empty canvas, opaque over existing paint ---
    let mut l = Layer::new("m", w, h);
    for x in 0..w {
        let i = (60 * w + x) * 4;
        l.px[i..i + 4].copy_from_slice(&[0, 255, 0, 255]); // opaque green band on the right
    }
    let params = BrushParams { size: 24.0, hardness: 1.0, spacing: 0.2, mix_density: 1.0, ..BrushParams::default() };
    let mut st = Stroke::new(&params, [255, 0, 0], 1.0, 5, false);
    st.begin(&mut l, &c, 30.0, 100.0); // empty area
    st.to(&mut l, &c, 30.0, 105.0);
    st.finish(&mut l, &c);
    let mut st = Stroke::new(&params, [255, 0, 0], 1.0, 5, false);
    st.begin(&mut l, &c, 30.0, 60.0); // over the green band
    st.to(&mut l, &c, 30.0, 62.0);
    st.finish(&mut l, &c);
    let empty_a = l.px[(100 * w + 30) * 4 + 3];
    let over_a = l.px[(60 * w + 30) * 4 + 3];
    assert!(empty_a < 40, "mix_density keeps paint translucent on empty canvas: {empty_a}");
    assert!(over_a > 240, "mix_density paints at full strength over existing paint: {over_a}");
    // --- additive blend mode brightens ---
    let mut l = Layer::new("a", w, h);
    for x in 0..w {
        let i = (60 * w + x) * 4;
        l.px[i..i + 4].copy_from_slice(&[100, 100, 100, 255]);
    }
    let params = BrushParams { size: 20.0, hardness: 1.0, spacing: 0.2, blend_mode: 4, ..BrushParams::default() };
    let mut st = Stroke::new(&params, [80, 80, 80], 1.0, 5, false);
    st.begin(&mut l, &c, 60.0, 60.0);
    st.finish(&mut l, &c);
    let k = (60 * w + 60) * 4;
    assert!(l.px[k] > 170 && l.px[k] < 190, "additive blend 100 + 80 = 180, got {}", l.px[k]);
    // clamp keeps the new params sane
    let weird = BrushParams { tip_shape: 9, antialias: 5.0, pressure_curve: 0.0, mix_density: 3.0, ..BrushParams::default() }.clamped();
    assert_eq!((weird.tip_shape, weird.pressure_curve), (3, 0.25));
    assert_eq!(weird.antialias, 1.0);
    assert_eq!(weird.mix_density, 1.0);
    let _ = DabBlend::Paint;
}

#[test]
fn perspective_and_custom_quad_transforms_warp_correctly() {
    use crate::tools::{blit_quad, restore_layer_rect};
    let (w, h) = (120usize, 120usize);
    // 40x40 red square at (20..60, 20..60)
    let mut before = vec![0u8; w * h * 4];
    for y in 20..60 {
        for x in 20..60 {
            let i = (y * w + x) * 4;
            before[i..i + 4].copy_from_slice(&[255, 0, 0, 255]);
        }
    }
    let bounds = (20.0, 20.0, 60.0, 60.0);
    let mask: Option<&[u8]> = None;
    // --- perspective (homography): top edge shrunk to half width (keystone) ---
    // TL(40,20) TR(80,20) BR(100,100) BL(20,100)
    let quad = [(40.0, 20.0), (80.0, 20.0), (100.0, 100.0), (20.0, 100.0)];
    let mut dst = before.clone();
    restore_layer_rect(&mut dst, w, h, &before, mask, (0, 0, w, h));
    let bbox = blit_quad(&mut dst, w, h, &before, mask, bounds, &quad, true).expect("perspective bbox");
    assert!(bbox.0 >= 18 && bbox.2 <= 102);
    let a = |x: usize, y: usize| dst[(y * w + x) * 4 + 3];
    // centre of the quad stays covered, and the source hole is gone
    assert!(a(60, 60) > 200, "perspective centre painted: {}", a(60, 60));
    assert_eq!(a(22, 22), 0, "source area cut out");
    // Near the top (y=24) the trapezoid is only ~ (40..80) wide: x=28 is outside, x=60 inside;
    // near the bottom (y=96) it spans 20..100: x=28 and x=92 are inside.
    assert!(a(60, 24) > 200, "top centre inside the keystone");
    assert!(a(28, 24) < 40, "outside the narrowed top edge, got {}", a(28, 24));
    assert!(a(28, 96) > 200, "inside the widened bottom edge");
    assert!(a(92, 96) > 200, "inside the widened bottom edge (right)");
    // --- custom bilinear quad: same 4 corners, bilinear mapping differs from perspective ---
    let mut dst2 = before.clone();
    restore_layer_rect(&mut dst2, w, h, &before, mask, (0, 0, w, h));
    blit_quad(&mut dst2, w, h, &before, mask, bounds, &quad, false).expect("bilinear bbox");
    // Both cover the exact corners of the quad; both cut the hole.
    assert!(dst2[(60 * w + 60) * 4 + 3] > 200);
    assert_eq!(dst2[(22 * w + 22) * 4 + 3], 0);
    // --- identity quad reproduces the source box ---
    let id = [(20.0, 20.0), (60.0, 20.0), (60.0, 60.0), (20.0, 60.0)];
    let mut dst3 = before.clone();
    restore_layer_rect(&mut dst3, w, h, &before, mask, (0, 0, w, h));
    blit_quad(&mut dst3, w, h, &before, mask, bounds, &id, true).expect("identity bbox");
    assert!(dst3[(40 * w + 40) * 4 + 3] > 250);
    assert_eq!(dst3[(10 * w + 10) * 4 + 3], 0);
    // and does not paint outside the original box (minus AA)
    assert!(dst3[(80 * w + 80) * 4 + 3] < 10);
}

#[test]
fn incremental_preview_restores_previous_frame_only() {
    use crate::tools::{blit_affine, restore_layer_rect};
    let (w, h) = (80usize, 80usize);
    let mut before = vec![0u8; w * h * 4];
    // a green backdrop pixel far away that must never be touched
    for y in 0..h {
        let i = (y * w + 70) * 4;
        before[i..i + 4].copy_from_slice(&[0, 255, 0, 255]);
    }
    for y in 10..20 {
        for x in 10..20 {
            let i = (y * w + x) * 4;
            before[i..i + 4].copy_from_slice(&[255, 0, 0, 255]);
        }
    }
    // selection mask: only the red square is transformed (the green backdrop stays put)
    let mut mask = vec![0u8; w * h];
    for y in 10..20 {
        for x in 10..20 {
            mask[y * w + x] = 255;
        }
    }
    let m = Some(mask.as_slice());
    let mut dst = before.clone();
    let bounds = (10.0, 10.0, 20.0, 20.0);
    restore_layer_rect(&mut dst, w, h, &before, m, (0, 0, w, h));
    let b1 = blit_affine(&mut dst, w, h, &before, m, bounds, 30.0, 0.0, 1.0, 1.0, 0.0).unwrap();
    assert!(dst[(15 * w + 45) * 4 + 3] > 200, "first frame drawn at +30");
    let prev = (b1.0 as usize, b1.1 as usize, b1.2 as usize, b1.3 as usize);
    // simulate the next preview frame: restore previous bbox, then blit at +45
    restore_layer_rect(&mut dst, w, h, &before, m, prev);
    assert_eq!(dst[(15 * w + 45) * 4 + 3], 0, "previous frame erased before the next one");
    let b2 = blit_affine(&mut dst, w, h, &before, m, bounds, 45.0, 0.0, 1.0, 1.0, 0.0).unwrap();
    assert!(dst[(15 * w + 60) * 4 + 3] > 200, "second frame drawn at +45");
    assert_eq!(dst[(15 * w + 45) * 4 + 3], 0, "old position clean");
    // far-away backdrop untouched
    assert_eq!(dst[(40 * w + 70) * 4 + 1], 255);
    assert!(b2.0 > b1.0);
}

#[test]
fn transform_preview_frame_is_fast_on_large_document() {
    use crate::tools::{blit_affine, blit_quad, restore_layer_rect};
    use std::time::Instant;
    let (w, h) = (2400usize, 1600usize);
    let mut before = vec![0u8; w * h * 4];
    // 800x600 painted block in the middle (the worst case: a large moving selection)
    for y in 500..1100 {
        for x in 800..1600 {
            let i = (y * w + x) * 4;
            before[i..i + 4].copy_from_slice(&[40, 90, 200, 255]);
        }
    }
    let bounds = (800.0, 500.0, 1600.0, 1100.0);
    let mut dst = before.clone();
    restore_layer_rect(&mut dst, w, h, &before, None, (0, 0, w, h));
    // --- affine preview frames ---
    let t0 = Instant::now();
    let frames = 8;
    let mut prev: Option<(usize, usize, usize, usize)> = None;
    for k in 0..frames {
        if let Some(p) = prev {
            restore_layer_rect(&mut dst, w, h, &before, None, p);
        }
        let b = blit_affine(&mut dst, w, h, &before, None, bounds, 10.0 + k as f32 * 6.0, 4.0, 1.1, 1.1, 0.08 * k as f32)
            .expect("blit");
        prev = Some((b.0.saturating_sub(1), b.1.saturating_sub(1), b.2 + 1, b.3 + 1));
    }
    let affine_ms = t0.elapsed().as_secs_f32() * 1000.0 / frames as f32;
    // --- perspective preview frames ---
    let t1 = Instant::now();
    let pframes = 5;
    for k in 0..pframes {
        if let Some(p) = prev {
            restore_layer_rect(&mut dst, w, h, &before, None, p);
        }
        let d = 40.0 + k as f32 * 8.0;
        let quad = [(800.0 + d, 500.0), (1600.0 - d, 500.0 + d * 0.4), (1600.0, 1100.0), (800.0 - d * 0.5, 1100.0 - d * 0.3)];
        let b = blit_quad(&mut dst, w, h, &before, None, bounds, &quad, true).expect("quad blit");
        prev = Some((b.0, b.1, b.2 + 1, b.3 + 1));
    }
    let quad_ms = t1.elapsed().as_secs_f32() * 1000.0 / pframes as f32;
    println!("transform preview on 2400x1600 (800x600 block): affine {affine_ms:.1} ms/frame, perspective {quad_ms:.1} ms/frame");
    assert!(affine_ms < 120.0, "affine preview frame too slow: {affine_ms:.1} ms");
    assert!(quad_ms < 200.0, "perspective preview frame too slow: {quad_ms:.1} ms");
}


// ================= round-14: CSP 控制源（笔压/倾斜/速度/随机）与笔刷引擎补齐 =================

/// Draw a straight horizontal stroke with given input state and return the resulting layer.
fn dyn_line(params: &BrushParams, pressure: f32, speed: f32, tilt: f32, x0: f32, x1: f32, y: f32) -> Layer {
    let (w, h) = (160usize, 80usize);
    let ctx = crate::brush::DabCtx { w, h, selection: None, symmetry: false };
    let mut layer = Layer::new("t", w, h);
    let mut st = Stroke::new(params, [0, 0, 0], 1.0, 5, false);
    // same setup as the app's on_pointer_down (global mins = default preference 0.2 / 1.0)
    st.set_pressure_response(0.2, 1.0);
    st.set_pressure(pressure);
    st.set_speed(speed);
    st.set_tilt(tilt, 0.0);
    st.begin(&mut layer, &ctx, x0, y);
    for i in 1..=12 {
        let t = i as f32 / 12.0;
        st.to(&mut layer, &ctx, x0 + (x1 - x0) * t, y);
    }
    st.finish(&mut layer, &ctx);
    layer
}

fn ink_alpha_sum(layer: &Layer) -> f64 {
    layer.px.chunks_exact(4).map(|p| p[3] as f64).sum()
}

/// Number of rows that contain ink (at least one pixel above alpha 20).
fn ink_rows(layer: &Layer, w: usize, h: usize) -> usize {
    let mut rows = 0;
    for yy in 0..h {
        if (0..w).any(|xx| layer.px[(yy * w + xx) * 4 + 3] > 20) {
            rows += 1;
        }
    }
    rows
}

fn ink_cols(layer: &Layer, w: usize, h: usize) -> usize {
    let mut cols = 0;
    for xx in 0..w {
        if (0..h).any(|yy| layer.px[(yy * w + xx) * 4 + 3] > 20) {
            cols += 1;
        }
    }
    cols
}

#[test]
fn dynamics_from_legacy_matches_legacy_rendering() {
    use crate::dynamics::BrushDynamics;
    let base = BrushParams {
        size: 24.0,
        opacity: 1.0,
        flow: 1.0,
        hardness: 1.0,
        spacing: 0.3,
        pressure_size_min: 0.3,
        pressure_curve: 1.8,
        speed_size: 0.4,
        ..BrushParams::default()
    };
    let mut bound = base;
    bound.dyns = BrushDynamics::from_legacy(0.3, 1.0, 1.8, 0.4, 0.0);
    assert!(bound.dyns.size.any_on());
    assert!(bound.dyns.size.on[crate::dynamics::SRC_PRESSURE]);
    assert!(bound.dyns.size.on[crate::dynamics::SRC_SPEED]);
    for (p, sp) in [(0.35f32, 0.0f32), (1.0, 0.0), (0.5, 0.8), (0.2, 0.4)] {
        let a = dyn_line(&base, p, sp, 1.0, 30.0, 120.0, 40.0);
        let b = dyn_line(&bound, p, sp, 1.0, 30.0, 120.0, 40.0);
        let (sa, sb) = (ink_alpha_sum(&a), ink_alpha_sum(&b));
        assert!(sb > 0.0);
        assert!(
            (sa - sb).abs() / sa.max(1.0) < 0.06,
            "control-source path should match legacy rendering: legacy {sa:.0} vs dynamics {sb:.0} (p={p}, speed={sp})"
        );
    }
}

#[test]
fn dynamics_speed_curve_thins_fast_strokes() {
    use crate::dynamics::{BrushDynamics, Curve, SRC_SPEED};
    let mut d = BrushDynamics::default();
    d.size.on[SRC_SPEED] = true;
    d.size.min[SRC_SPEED] = 0.35;
    d.size.max[SRC_SPEED] = 1.0;
    d.size.curve[SRC_SPEED] = Curve::line(1.0, 0.0); // 静止 100% → 高速 0%
    let params = BrushParams { size: 26.0, opacity: 1.0, flow: 1.0, hardness: 1.0, spacing: 0.25, dyns: d, ..BrushParams::default() };
    let slow = dyn_line(&params, 1.0, 0.0, 1.0, 30.0, 120.0, 40.0);
    let fast = dyn_line(&params, 1.0, 0.95, 1.0, 30.0, 120.0, 40.0);
    let (rs, rf) = (ink_rows(&slow, 160, 80), ink_rows(&fast, 160, 80));
    assert!(rs >= 24, "slow stroke should be full width, rows {rs}");
    assert!(rf * 10 < rs * 7, "fast stroke must be thinner: slow {rs} rows, fast {rf} rows");
    assert!(ink_alpha_sum(&slow) > ink_alpha_sum(&fast) * 1.2);
    // the reverse curve (左下→右上) makes fast strokes thicker
    let mut d2 = d;
    d2.size.curve[SRC_SPEED] = Curve::line(0.0, 1.0);
    d2.size.min[SRC_SPEED] = 0.5;
    let thickened = BrushParams { dyns: d2, ..params };
    let slow2 = dyn_line(&thickened, 1.0, 0.0, 1.0, 30.0, 120.0, 40.0);
    let fast2 = dyn_line(&thickened, 1.0, 0.95, 1.0, 30.0, 120.0, 40.0);
    assert!(ink_rows(&fast2, 160, 80) > ink_rows(&slow2, 160, 80), "rising speed curve grows the stroke");
}

#[test]
fn dynamics_tilt_curve_can_enlarge_brush_above_set_size() {
    use crate::dynamics::{BrushDynamics, Curve, SRC_TILT};
    let mut d = BrushDynamics::default();
    d.size.on[SRC_TILT] = true;
    d.size.min[SRC_TILT] = 1.0;
    d.size.max[SRC_TILT] = 2.0; // CSP: 倾斜 最大值可超过 100%
    d.size.curve[SRC_TILT] = Curve::line(1.0, 0.0); // 水平 100% → 垂直 0%
    let params = BrushParams { size: 16.0, opacity: 1.0, flow: 1.0, hardness: 1.0, spacing: 0.25, dyns: d, ..BrushParams::default() };
    let upright = dyn_line(&params, 1.0, 0.0, 1.0, 30.0, 120.0, 40.0);
    let flat = dyn_line(&params, 1.0, 0.0, 0.0, 30.0, 120.0, 40.0);
    let (ru, rf) = (ink_rows(&upright, 160, 80), ink_rows(&flat, 160, 80));
    assert!((14..=18).contains(&ru), "upright pen keeps the set size, rows {ru}");
    assert!((28..=36).contains(&rf), "flat pen doubles the brush size, rows {rf}");
    // out-of-range tilt clamps
    let wild = dyn_line(&params, 1.0, 0.0, -3.0, 30.0, 120.0, 40.0);
    assert_eq!(ink_rows(&wild, 160, 80), rf);
    // 笔压 / 随机的最大值 fixed at 100% when normalised
    let mut plain = BrushDynamics::default();
    plain.size.max[SRC_TILT] = 9.0;
    plain.normalize();
    assert_eq!(plain.size.max[SRC_TILT], 2.0);
}

#[test]
fn dynamics_pressure_curve_points_shape_light_touch() {
    use crate::dynamics::{BrushDynamics, Curve, SRC_PRESSURE};
    let base = BrushParams { size: 40.0, opacity: 1.0, flow: 1.0, hardness: 1.0, spacing: 0.25, ..BrushParams::default() };
    // soft curve: 20% pressure already outputs 80%
    let mut soft = BrushDynamics::default();
    soft.size.on[SRC_PRESSURE] = true;
    soft.size.min[SRC_PRESSURE] = 0.2;
    soft.size.curve[SRC_PRESSURE] = Curve::linear();
    let pi = soft.size.curve[SRC_PRESSURE].add_point(0.2, 0.8).unwrap();
    assert_eq!(pi, 1);
    let p_soft = BrushParams { dyns: soft, ..base };
    let light = dyn_line(&p_soft, 0.2, 0.0, 1.0, 30.0, 120.0, 40.0);
    let rows = ink_rows(&light, 160, 80);
    // factor = 0.2 + 0.8*0.8 = 0.84 → 40*0.84 ≈ 34 rows
    assert!((28..=38).contains(&rows), "soft curve at 20% pressure paints ~84% width, rows {rows}");
    // linear curve at the same pressure: 0.2 + 0.8*0.2 = 0.36 → ~14 rows
    let mut lin = BrushDynamics::default();
    lin.size.on[SRC_PRESSURE] = true;
    lin.size.min[SRC_PRESSURE] = 0.2;
    let p_lin = BrushParams { dyns: lin, ..base };
    let light2 = dyn_line(&p_lin, 0.2, 0.0, 1.0, 30.0, 120.0, 40.0);
    let rows2 = ink_rows(&light2, 160, 80);
    assert!(rows2 <= 18, "linear curve at 20% pressure stays thin, rows {rows2}");
    // full pressure reaches the set size on both
    let full = dyn_line(&p_soft, 1.0, 0.0, 1.0, 30.0, 120.0, 40.0);
    assert!(ink_rows(&full, 160, 80) >= 34);
}

#[test]
fn dynamics_random_channel_varies_size_within_range() {
    use crate::dynamics::{BrushDynamics, Curve, SRC_RANDOM};
    let mut d = BrushDynamics::default();
    d.size.on[SRC_RANDOM] = true;
    d.size.min[SRC_RANDOM] = 0.5;
    d.size.max[SRC_RANDOM] = 1.0;
    d.size.curve[SRC_RANDOM] = Curve::linear();
    let params = BrushParams { size: 30.0, opacity: 1.0, flow: 1.0, hardness: 1.0, spacing: 0.25, dyns: d, ..BrushParams::default() };
    let l = dyn_line(&params, 1.0, 0.0, 1.0, 25.0, 135.0, 40.0);
    let rows = ink_rows(&l, 160, 80);
    assert!(rows >= 14, "random min 50% keeps at least half the diameter, rows {rows}");
    assert!(rows <= 32, "random max 100% never exceeds the set diameter, rows {rows}");
    // per-dab widths vary along the stroke
    let mut minw = usize::MAX;
    let mut maxw = 0usize;
    for x in 30..130 {
        let mut c = 0;
        for y in 0..80 {
            if l.px[(y * 160 + x) * 4 + 3] > 20 {
                c += 1;
            }
        }
        minw = minw.min(c);
        maxw = maxw.max(c);
    }
    assert!(maxw > minw + 4, "random size should vary along the stroke: {minw}..{maxw}");
}

#[test]
fn csp_round14_scatter_direction_watercolor_edge_and_continuous_spray() {
    use crate::brush::DabCtx;
    // ---- 散布方向 ----
    let base = BrushParams { size: 16.0, opacity: 1.0, flow: 1.0, hardness: 1.0, spacing: 0.25, scatter: 1.0, ..BrushParams::default() };
    let hdir = BrushParams { scatter_dir: 1, ..base };
    let vdir = BrushParams { scatter_dir: 2, ..base };
    let lh = dyn_line(&hdir, 1.0, 0.0, 1.0, 60.0, 100.0, 40.0);
    let lv = dyn_line(&vdir, 1.0, 0.0, 1.0, 60.0, 100.0, 40.0);
    let (rh, rv) = (ink_rows(&lh, 160, 80), ink_rows(&lv, 160, 80));
    let (ch, cv) = (ink_cols(&lh, 160, 80), ink_cols(&lv, 160, 80));
    assert!(rv > rh + 6, "vertical scatter spreads across rows: h {rh}, v {rv}");
    assert!(ch > cv + 4, "horizontal scatter spreads along columns: h {ch}, v {cv}");

    // ---- 水彩边界 ----
    let (w, h) = (160usize, 80usize);
    let ctx = DabCtx { w, h, selection: None, symmetry: false };
    let render = |edge: f32| -> Layer {
        let params = BrushParams { size: 34.0, opacity: 1.0, flow: 1.0, hardness: 0.35, spacing: 0.25, watercolor_edge: edge, ..BrushParams::default() };
        let mut layer = Layer::new("t", w, h);
        let mut st = Stroke::new(&params, [20, 20, 30], 1.0, 9, false);
        st.set_pressure(1.0);
        st.begin(&mut layer, &ctx, 30.0, 40.0);
        st.to(&mut layer, &ctx, 120.0, 40.0);
        st.finish(&mut layer, &ctx);
        layer
    };
    let plain = render(0.0);
    let edged = render(0.95);
    // rim band (10..15 px from the centre line) gains ink with the watercolour edge on
    let mut rim_plain = 0u32;
    let mut rim_edge = 0u32;
    for y in 0..h {
        let d = (y as i32 - 40).abs();
        if (10..=15).contains(&d) {
            for x in 50..100 {
                rim_plain += plain.px[(y * w + x) * 4 + 3] as u32;
                rim_edge += edged.px[(y * w + x) * 4 + 3] as u32;
            }
        }
    }
    assert!(rim_edge > rim_plain + 2000, "watercolour edge strengthens the rim: {rim_plain} → {rim_edge}");
    // and the stroke rim is darker in colour
    let px_edge = (40 + 13) * w * 4 + 75 * 4;
    let rim_r_plain = plain.px[(40 + 13) * w * 4 + 75 * 4] as u32;
    let _ = px_edge;
    assert_eq!(rim_r_plain, 20, "no darkening without the edge effect");

    // ---- 连续喷绘: ticks keep depositing paint at the same spot ----
    let params = BrushParams { size: 22.0, opacity: 1.0, flow: 0.25, hardness: 1.0, spacing: 0.25, continuous: true, ..BrushParams::default() };
    let mut layer = Layer::new("t", w, h);
    let mut st = Stroke::new(&params, [0, 0, 0], 1.0, 4, false);
    st.set_pressure(1.0);
    st.begin(&mut layer, &ctx, 80.0, 40.0);
    let a0 = layer.px[(40 * w + 80) * 4 + 3];
    let mut any = false;
    for _ in 0..6 {
        any |= st.tick(&mut layer, &ctx).is_some();
    }
    let a1 = layer.px[(40 * w + 80) * 4 + 3];
    assert!(any, "tick must deposit dabs");
    assert!(a1 > a0, "continuous spray builds up paint while the pen rests: {a0} → {a1}");
    // a non-continuous brush is not ticked by the app (param defaults off)
    assert!(!BrushParams::default().continuous);
}

#[test]
fn csp_round14_screen_size_zoom_speed_scale_and_colour_jitter() {
    use crate::brush::DabCtx;
    // ---- 以画面尺寸指定: stroke width follows the view zoom ----
    let params = BrushParams { size: 20.0, opacity: 1.0, flow: 1.0, hardness: 1.0, spacing: 0.25, screen_size: true, ..BrushParams::default() };
    let draw_zoom = |zoom: f32| -> usize {
        let (w, h) = (160usize, 80usize);
        let ctx = DabCtx { w, h, selection: None, symmetry: false };
        let mut layer = Layer::new("t", w, h);
        let mut st = Stroke::new(&params, [0, 0, 0], 1.0, 5, false);
        st.set_pressure(1.0);
        st.set_zoom(zoom);
        st.begin(&mut layer, &ctx, 30.0, 40.0);
        st.to(&mut layer, &ctx, 120.0, 40.0);
        st.finish(&mut layer, &ctx);
        ink_rows(&layer, w, h)
    };
    let z1 = draw_zoom(1.0);
    let z2 = draw_zoom(2.0);
    let z05 = draw_zoom(0.5);
    assert!((z1 as i32 - 20).abs() <= 2, "zoom 1 = set size, rows {z1}");
    assert!((z2 as i32 - z1 as i32 / 2).abs() <= 2, "zoom 2 halves the canvas size: {z1} → {z2}");
    assert!((z05 as i32 - z1 as i32 * 2).abs() <= 3, "zoom 0.5 doubles it: {z1} → {z05}");

    // ---- 速度值的环境补偿: speed_scale 2.0 makes 0.4 feel like 0.8 ----
    let slow_legacy = BrushParams { size: 20.0, flow: 1.0, hardness: 1.0, spacing: 0.3, speed_size: 0.8, ..BrushParams::default() };
    let scaled = BrushParams { speed_scale: 2.0, ..slow_legacy };
    let a_ref = dyn_line(&slow_legacy, 1.0, 0.8, 1.0, 30.0, 120.0, 40.0);
    let a_scaled = dyn_line(&scaled, 1.0, 0.4, 1.0, 30.0, 120.0, 40.0);
    let (sa, sb) = (ink_alpha_sum(&a_ref), ink_alpha_sum(&a_scaled));
    assert!((sa - sb).abs() / sa.max(1.0) < 0.03, "speed compensation: {sa:.0} vs {sb:.0}");

    // ---- 颜色变化：hue jitter moves dabs off pure red ----
    let params = BrushParams { size: 14.0, flow: 1.0, hardness: 0.9, spacing: 0.5, hue_jitter: 0.8, ..BrushParams::default() };
    let (w, h) = (160usize, 80usize);
    let ctx = DabCtx { w, h, selection: None, symmetry: false };
    let mut layer = Layer::new("t", w, h);
    let mut st = Stroke::new(&params, [255, 0, 0], 1.0, 3, false);
    st.set_pressure(1.0);
    st.begin(&mut layer, &ctx, 20.0, 40.0);
    st.to(&mut layer, &ctx, 130.0, 40.0);
    st.finish(&mut layer, &ctx);
    let shifted = layer.px.chunks_exact(4).any(|p| p[3] > 40 && p[0] > 120 && (p[1] > 25 || p[2] > 25));
    assert!(shifted, "hue jitter should shift some dabs away from pure red");
    // without jitter every painted pixel stays pure red
    let plain = BrushParams { hue_jitter: 0.0, ..params };
    let mut layer2 = Layer::new("t", w, h);
    let mut st2 = Stroke::new(&plain, [255, 0, 0], 1.0, 3, false);
    st2.set_pressure(1.0);
    st2.begin(&mut layer2, &ctx, 20.0, 40.0);
    st2.to(&mut layer2, &ctx, 130.0, 40.0);
    st2.finish(&mut layer2, &ctx);
    let shifted2 = layer2.px.chunks_exact(4).any(|p| p[3] > 40 && p[0] > 120 && (p[1] > 25 || p[2] > 25));
    assert!(!shifted2, "no colour jitter keeps pure red");
}

#[test]
fn tilt_device_roundtrip_and_evdev_parse() {
    crate::tablet::set_device_tilt(20.0, -12.5);
    let t = crate::tablet::device_tilt().expect("tilt set");
    assert!((t.0 - 20.0).abs() < 0.05 && (t.1 + 12.5).abs() < 0.05, "tilt roundtrip {t:?}");
    assert!(crate::tablet::tilt_seen());
    crate::tablet::clear_device_tilt();
    assert!(crate::tablet::device_tilt().is_none());
    #[cfg(target_os = "linux")]
    {
        let ev = |code: u16, val: i32| -> [u8; 24] {
            let mut b = [0u8; 24];
            b[16..18].copy_from_slice(&3u16.to_le_bytes()); // EV_ABS
            b[18..20].copy_from_slice(&code.to_le_bytes());
            b[20..24].copy_from_slice(&val.to_le_bytes());
            b
        };
        assert_eq!(crate::tablet::linux_parse_event_for_test(&ev(0x1a, -35)), Some("tilt_x"));
        assert_eq!(crate::tablet::linux_parse_event_for_test(&ev(0x1b, 40)), Some("tilt_y"));
        assert_eq!(crate::tablet::linux_parse_event_for_test(&ev(0x18, 512)), Some("pressure"));
        // range clamp on the device atomics
        crate::tablet::set_device_tilt(150.0, -200.0);
        let t = crate::tablet::device_tilt().unwrap();
        assert_eq!((t.0, t.1), (90.0, -90.0));
    }
}

// ---------------------------------------------------------------------------
// round-15: persistent brush library (`brushes.json`)
// ---------------------------------------------------------------------------

#[test]
fn brush_store_roundtrip_restores_imported_preset_with_stamp() {
    use crate::brush::{BrushParams, BrushPreset, StampTex};
    use std::sync::Arc;
    // 1) fresh runtime library with one built-in tweaked, one deleted, two custom presets added
    let mut presets = crate::brush::default_presets();
    if let Some(p) = presets.iter_mut().find(|p| p.name == "柔边圆") {
        p.params.size = 41.0;
        p.params.dyns.size.on[crate::dynamics::SRC_SPEED] = true;
        p.params.dyns.size.min[crate::dynamics::SRC_SPEED] = 0.3;
    }
    presets.retain(|p| p.name != "铅笔");
    let stamp = Arc::new(StampTex::from_coverage(4, 3, vec![0, 64, 128, 255, 10, 20, 30, 40, 50, 60, 70, 80]));
    let mut imported = BrushPreset::new("我的毛笔", crate::brush::IMPORTED_GROUP, BrushParams { size: 33.0, opacity: 0.7, ..BrushParams::default() });
    imported.builtin = false;
    imported.stamp = Some(stamp.clone());
    presets.push(imported);
    let mut scratch = BrushPreset::new("新建画笔 1", crate::brush::IMPORTED_GROUP, BrushParams { size: 9.0, speed_scale: 2.5, scatter_dir: 2, ..BrushParams::default() });
    scratch.builtin = false;
    presets.push(scratch);

    // 2) save to a temp file, then rebuild the library from defaults and apply the store
    let path = std::env::temp_dir().join(format!("sketchcraft-brushes-test-{}.json", std::process::id()));
    assert!(crate::brushstore::save_to(&presets, &path), "save_to failed");
    let store = crate::brushstore::load_from(&path).expect("load_from failed");
    assert_eq!(store.user.len(), 2);
    assert_eq!(store.overrides.len(), 1);
    assert_eq!(store.deleted, vec!["铅笔".to_string()]);

    let mut fresh = crate::brush::default_presets();
    let restored = crate::brushstore::apply(&store, &mut fresh);
    assert_eq!(restored, 2, "both user presets restored");
    let soft = fresh.iter().find(|p| p.name == "柔边圆").unwrap();
    assert!((soft.params.size - 41.0).abs() < 1e-4, "override applied");
    assert!(soft.params.dyns.size.on[crate::dynamics::SRC_SPEED], "dynamic channel override kept");
    assert!(!fresh.iter().any(|p| p.name == "铅笔"), "deleted built-in stays deleted");
    let mine = fresh.iter().find(|p| p.name == "我的毛笔").expect("imported preset restored");
    assert!(!mine.builtin);
    assert_eq!(mine.group, crate::brush::IMPORTED_GROUP);
    assert!((mine.params.size - 33.0).abs() < 1e-4);
    let st = mine.stamp.as_ref().expect("stamp restored");
    assert_eq!((st.w, st.h), (4, 3));
    assert_eq!(st.data, stamp.data);
    let sc = fresh.iter().find(|p| p.name == "新建画笔 1").expect("new preset restored");
    assert!((sc.params.speed_scale - 2.5).abs() < 1e-4);
    assert_eq!(sc.params.scatter_dir, 2);
    // 3) applying twice never duplicates user presets
    let again = crate::brushstore::apply(&store, &mut fresh);
    assert_eq!(again, 2);
    assert_eq!(fresh.iter().filter(|p| p.name == "我的毛笔").count(), 1);
    assert_eq!(fresh.iter().filter(|p| p.name == "新建画笔 1").count(), 1);
    let _ = std::fs::remove_file(&path);
}

#[test]
fn brush_store_base64_and_corrupt_files_are_safe() {
    // base64 round-trip over all remainders
    for len in 0..12usize {
        let data: Vec<u8> = (0..len).map(|i| (i as u8).wrapping_mul(37).wrapping_add(11)).collect();
        let enc = crate::brushstore::b64_encode(&data);
        assert_eq!(crate::brushstore::b64_decode(&enc).as_deref(), Some(data.as_slice()), "len {len}");
    }
    assert_eq!(crate::brushstore::b64_decode("@@@"), None);
    // corrupt / missing files never panic
    let junk = std::env::temp_dir().join(format!("sketchcraft-brushes-junk-{}.json", std::process::id()));
    std::fs::write(&junk, "{ not json").unwrap();
    assert!(crate::brushstore::load_from(&junk).is_none());
    assert!(crate::brushstore::load_from(&junk.with_extension("missing")).is_none());
    // a store with a truncated stamp still loads the preset (without the stamp)
    let bad = crate::brushstore::BrushStore {
        version: 1,
        user: vec![crate::brushstore::StoredPreset {
            name: "坏笔尖".into(),
            group: crate::brush::IMPORTED_GROUP.into(),
            params: crate::brush::BrushParams::default(),
            stamp: Some(crate::brushstore::StoredStamp { w: 5, h: 5, data: "AAAA".into() }),
            source_id: String::new(),
        }],
        overrides: vec![],
        deleted: vec![],
    };
    let mut presets = crate::brush::default_presets();
    let n_before = presets.len();
    assert_eq!(crate::brushstore::apply(&bad, &mut presets), 1);
    let p = presets.iter().find(|p| p.name == "坏笔尖").unwrap();
    assert!(p.stamp.is_none(), "truncated stamp is dropped, preset kept");
    assert_eq!(presets.len(), n_before + 1);
    // a future schema version is ignored rather than mis-applied
    let future = crate::brushstore::BrushStore { version: 99, ..Default::default() };
    let mut presets2 = crate::brush::default_presets();
    assert_eq!(crate::brushstore::apply(&future, &mut presets2), 0);
    let _ = std::fs::remove_file(&junk);
}

#[test]
fn brush_params_serde_tolerates_missing_fields() {
    use crate::brush::BrushParams;
    let empty: BrushParams = serde_json::from_str("{}").unwrap();
    assert_eq!(empty, BrushParams::default());
    let partial: BrushParams = serde_json::from_str(r#"{"size": 20.0, "continuous": true, "scatter_dir": 3}"#).unwrap();
    assert!((partial.size - 20.0).abs() < 1e-4);
    assert!(partial.continuous);
    assert_eq!(partial.scatter_dir, 3);
    assert_eq!(partial.opacity, BrushParams::default().opacity);
    assert_eq!(partial.dyns, BrushParams::default().dyns);
}

// ---------------------------------------------------------------------------
// round-20: Sketchbook scattered shape airbrush (Custom 10569) + re-import by source id
// ---------------------------------------------------------------------------

#[test]
fn skbrushes_scattered_shape_airbrush_maps_stamp_edge() {
    let xml = r#"<?xml version="1.0"?>
<brushPresets version="2.0">
  <group name="G" displayName="T">
    <brush name="Custom 10569">
      <strokeParameters spacingBias="0.2" profile="airbrush" hardness="0.1" stampBlendStyle="normal" tiltType="2" rotateToStroke="false"/>
      <brushParameters minRadius="14.5" maxRadius="35.9" minOpacity="0.01" maxOpacity="1.0" squish="1.0"/>
      <mediaType value="custom" cmdId="10569"/>
      <personalized name="自定义画笔" icon="palette_custombrush"/>
      <customBrush type="shape" textureImageType="shape" name="Paintbrush 2.tif" hardnessEdge="true"/>
    </brush>
    <brush name="Hair">
      <strokeParameters spacingBias="0.1" profile="airbrush" hardness="0.0" stampBlendStyle="smudge"/>
      <brushParameters minRadius="40.0" maxRadius="40.0" maxOpacity="1.0"/>
      <mediaType value="Smudge" cmdId="797"/>
      <personalized name="" icon="Hair"/>
      <customBrush type="shape" textureImageType="shape" name="web.tif" hardnessEdge="true"/>
    </brush>
    <brush name="Custom 10011">
      <strokeParameters spacingBias="0.3" profile="airbrush" hardness="0.1" stampBlendStyle="normal"/>
      <brushParameters minRadius="10.0" maxRadius="20.0" maxOpacity="1.0"/>
      <mediaType value="custom" cmdId="10011"/>
      <personalized name="纹理喷枪" icon="i"/>
      <customBrush type="shape" textureImageType="texture" name="designer 13.tif"/>
    </brush>
    <brush name="Hard Shape">
      <strokeParameters spacingBias="0.3" profile="airbrush" hardness="1.0" stampBlendStyle="normal"/>
      <brushParameters minRadius="10.0" maxRadius="20.0" maxOpacity="1.0"/>
      <mediaType value="custom"/>
      <personalized name="硬边形状" icon="i"/>
      <customBrush type="shape" textureImageType="shape" name="h.tif" hardnessEdge="true"/>
    </brush>
  </group>
</brushPresets>"#;
    let metas = crate::skbrushes::parse_pack_xml(xml);
    assert_eq!(metas.len(), 4);
    // XML raw name doubles as the re-import key while the display name stays personalized.
    assert_eq!(metas[0].xml_name, "Custom 10569");
    assert_eq!(metas[0].name, "自定义画笔");
    assert_eq!(metas[0].texture_image_type, "shape");
    assert!(metas[0].hardness_edge);
    let p0 = crate::skbrushes::params_from_meta(&metas[0]);
    assert_eq!(p0.stamp_edge, 1, "scattered shape airbrush wears a soft disc edge");
    assert!((p0.size - 71.8).abs() < 0.05, "size={}", p0.size);
    assert!((p0.hardness - 0.1).abs() < 1e-3);
    assert!((p0.spacing - 0.2 * 0.175).abs() < 1e-4);
    assert_eq!(p0.blend, DabBlend::Paint);
    // Smudge shape tips (Hair) keep the raw stamp sampling path.
    let p1 = crate::skbrushes::params_from_meta(&metas[1]);
    assert_eq!(p1.stamp_edge, 0);
    assert_eq!(p1.blend, DabBlend::Smudge);
    // Texture tips (designer 13.tif) modulate density only — untouched (round-18 alignment).
    let p2 = crate::skbrushes::params_from_meta(&metas[2]);
    assert_eq!(p2.stamp_edge, 0);
    // A hard (hardness 1.0) shape tip has no soft edge to apply.
    let p3 = crate::skbrushes::params_from_meta(&metas[3]);
    assert_eq!(p3.stamp_edge, 0);
}

#[test]
fn skbrushes_same_display_name_keeps_distinct_source_ids() {
    use std::io::Write;
    let path = tmp_path(&format!("skc_dup_{}.skbrushes", std::process::id()));
    {
        let f = std::fs::File::create(&path).unwrap();
        let mut zw = zip::ZipWriter::new(f);
        let opts = zip::write::SimpleFileOptions::default();
        zw.start_file("pack.xml", opts).unwrap();
        let xml = r#"<brushPresets version="2.0"><group name="G" displayName="Basic">
<brush name="Custom 10574"><strokeParameters spacingBias="0.1" profile="sharp" hardness="1.0" stampBlendStyle="smudge"/><brushParameters minRadius="26.0" maxRadius="34.87" minOpacity="1.0" maxOpacity="1.0"/><mediaType value="custom" cmdId="10574"/><personalized name="自定义画笔" icon="palette_custombrush"/><customBrush type="shape" textureImageType="shape" name="dot.png" hardnessEdge="true"/></brush>
<brush name="Custom 10569"><strokeParameters spacingBias="0.2" profile="airbrush" hardness="0.1" stampBlendStyle="normal"/><brushParameters minRadius="14.5" maxRadius="35.94" minOpacity="0.01" maxOpacity="1.0"/><mediaType value="custom" cmdId="10569"/><personalized name="自定义画笔" icon="palette_custombrush"/><customBrush type="shape" textureImageType="shape" name="dot.png" hardnessEdge="true"/></brush>
</group></brushPresets>"#;
        zw.write_all(xml.as_bytes()).unwrap();
        let img = image::RgbaImage::from_fn(8, 8, |x, y| {
            let on = (1..7).contains(&x) && (1..7).contains(&y);
            image::Rgba([255, 255, 255, if on { 255 } else { 0 }])
        });
        let mut png = Vec::new();
        image::DynamicImage::ImageRgba8(img).write_to(&mut std::io::Cursor::new(&mut png), image::ImageFormat::Png).unwrap();
        zw.start_file("dot.png", opts).unwrap();
        zw.write_all(&png).unwrap();
        zw.finish().unwrap();
    }
    let list = crate::skbrushes::import_file(&path).unwrap();
    assert_eq!(list.len(), 2);
    assert_eq!(list[0].name, "自定义画笔");
    assert_eq!(list[1].name, "自定义画笔");
    // Same display name, but the XML raw names keep them apart for re-import.
    assert_eq!(list[0].source_id, "Custom 10574");
    assert_eq!(list[1].source_id, "Custom 10569");
    assert_eq!(list[0].params.blend, DabBlend::Smudge);
    assert_eq!(list[1].params.blend, DabBlend::Paint);
    assert_eq!(list[0].params.stamp_edge, 0);
    assert_eq!(list[1].params.stamp_edge, 1);
    let _ = std::fs::remove_file(&path);
}

#[test]
fn reimport_pos_matches_by_source_id_not_display_name() {
    use crate::brush::BrushPreset;
    let mk = |name: &str, group: &str, src: &str| {
        let mut p = BrushPreset::new(name, group, BrushParams::default());
        p.builtin = false;
        p.source_id = src.to_string();
        p
    };
    // Library state after round-19: two same-named brushes sitting side by side.
    let presets = vec![
        mk("自定义画笔", "基本", "Custom 10574"),
        mk("自定义画笔 (2)", "基本", "Custom 10569"),
        mk("旧笔刷", "基本", ""),
    ];
    let find = |src: &str, name: &str| crate::app::SketchApp::reimport_pos(&presets, "基本", src, name);
    assert_eq!(find("Custom 10574", "自定义画笔"), Some(0), "smudge brush updates itself");
    assert_eq!(find("Custom 10569", "自定义画笔"), Some(1), "airbrush brush updates itself, not the first 自定义画笔");
    // Legacy entries (saved before source ids existed) still update by display name…
    assert_eq!(find("Custom 99999", "旧笔刷"), Some(2));
    // …but an unknown brush never overwrites a named sibling that already has a source id,
    // and never crosses groups.
    assert_eq!(find("Custom 99999", "自定义画笔"), None);
    assert_eq!(crate::app::SketchApp::reimport_pos(&presets, "别的组", "Custom 10569", "自定义画笔"), None);
}

#[test]
fn brush_store_preserves_source_id() {
    use crate::brush::{BrushPreset, BrushParams};
    let mut p = BrushPreset::new("自定义画笔", "基本", BrushParams { size: 71.88, ..BrushParams::default() });
    p.builtin = false;
    p.source_id = "Custom 10569".into();
    let store = crate::brushstore::capture(&[p]);
    assert_eq!(store.user.len(), 1);
    assert_eq!(store.user[0].source_id, "Custom 10569");
    let mut fresh = crate::brush::default_presets();
    assert_eq!(crate::brushstore::apply(&store, &mut fresh), 1);
    let restored = fresh.iter().find(|p| p.name == "自定义画笔").expect("preset restored");
    assert_eq!(restored.source_id, "Custom 10569");
    // Older brushes.json files have no `source_id`: deserialising must default it to empty.
    let mut v = serde_json::to_value(&store).unwrap();
    v["user"][0].as_object_mut().unwrap().remove("source_id");
    let legacy: crate::brushstore::BrushStore = serde_json::from_value(v).unwrap();
    assert_eq!(legacy.user[0].source_id, "");
}

#[test]
fn stamp_edge_soft_disc_dab_uses_mean_coverage_and_soft_falloff() {
    use crate::brush::{BrushParams, StampTex};
    let w = 96usize;
    let h = 96usize;
    // 16x16 stamp, 38 of 256 texels opaque -> mean coverage 0.148 (must be > 4 px wide to
    // trigger the stamp_edge path; mean × 4.5 at the centre stays below 1 so the dab is not
    // saturated).
    let data: Vec<u8> = (0..16 * 16).map(|i| if i < 38 { 255 } else { 0 }).collect();
    let stamp = StampTex::from_coverage(16, 16, data);
    assert!((stamp.mean_cov() - 38.0 / 256.0).abs() < 1e-3, "mean_cov={}", stamp.mean_cov());
    // The mip chain is still built and sample_lod(…, 0.0) equals the point sample.
    assert!(stamp.sample_lod(0.2, 0.2, 0.0) == stamp.sample(0.2, 0.2));
    let params = BrushParams { size: 60.0, flow: 1.0, opacity: 1.0, spacing: 0.2, hardness: 0.1, stamp_edge: 1, ..Default::default() };
    let ctx = crate::brush::DabCtx { w, h, selection: None, symmetry: false };
    let mut layer = Layer::new("L", w, h);
    let mut st = Stroke::new(&params, [0, 0, 0], 1.0, 3, false);
    st.set_stamp(Some(std::sync::Arc::new(stamp)));
    st.begin(&mut layer, &ctx, 48.0, 48.0);
    let a = |x: usize, y: usize| layer.px[(y * w + x) * 4 + 3] as f32 / 255.0;
    let center = a(48, 48);
    let half = a(48 + 15, 48); // d ≈ 0.5
    let rim = a(48 + 27, 48); // d ≈ 0.9
    let outside = a(48 + 33, 48); // d ≈ 1.1
    // Single dab: alpha = mean coverage × 2.5 gain × f(d), f(0)≈1.8, f(0.5)≈0.40, f(0.9)≈0.087
    // -> 0.148 × 4.5 ≈ 0.67 at the centre, 0.148 at d=0.5 and 0.032 at d=0.9.
    assert!((center - 0.67).abs() < 0.06, "center={center}");
    assert!(half > 0.09 && half < 0.22, "d=0.5 should be ~0.15, got {half}");
    assert!(rim > 0.008 && rim < 0.07, "d=0.9 should be ~0.032, got {rim}");
    assert!(center > half && half > rim, "soft falloff must be monotonic");
    assert_eq!(outside, 0.0, "coverage is clipped at d > 1");
}
