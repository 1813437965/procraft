//! A canvas whose texture copies are drawn, as on PowerVR's OpenGL ES (see `stale.rs` in the crate),
//! on a real GPU (skipped where the machine has none).
#![allow(clippy::unwrap_used, clippy::indexing_slicing)]

use procraft_engine::brush::Rendering;
use procraft_engine::document::{BlendMode, Document, LayerId};
use procraft_engine::geom::{IRect, Vec2};
use procraft_engine::stroke::Stamp;
use procraft_gpu::{Canvas, Gpu, StrokeStyle, StrokeTool, WindowFault, Windows};

const W: u32 = 96;
const H: u32 = 64;

/// A layer of lines: opaque colour on a few diagonals (another set for each `seed`), clear between.
fn lines(seed: u32) -> Vec<u8> {
    let mut rgba = vec![0u8; (W * H * 4) as usize];
    for (i, px) in rgba.as_chunks_mut::<4>().0.iter_mut().enumerate() {
        let (x, y) = (i as u32 % W, i as u32 / W);
        if (x + 3 * y + 5 * seed) % 13 < 2 {
            *px = [(40 * seed) as u8, 20, 200 - (30 * seed) as u8, 255];
        }
    }
    rgba
}

fn stroke(canvas: &mut Canvas, layer: LayerId, rgb: [f32; 3], stamps: &[Stamp]) {
    canvas.begin_stroke(layer, StrokeStyle::new(StrokeTool::Paint, rgb, 1.0));
    canvas.add_stamps(stamps);
    canvas.end_stroke();
}

fn shown(gpu: &Gpu, doc: &mut Document, canvas: &mut Canvas, pictures: &mut Vec<Vec<u8>>) {
    canvas.render(gpu, doc, None);
    assert_eq!(gpu.errors(), 0, "GPU validation errors");
    pictures.push(canvas.read_composite(gpu).unwrap());
}

/// The picture after each step of the report: an artwork of three layers opened on a device of
/// little memory (lines on the two below, the top one worked on), so the composite is made around a
/// picture of the layers below it; a dot on the top layer; a stroke across; that undone; the middle
/// layer made Multiply (composited through the other texture of its pair).
fn steps(gpu: &Gpu) -> Vec<Vec<u8>> {
    let mut doc = Document::new(W, H);
    let bottom = doc.current();
    let middle = doc.add_layer();
    let top = doc.add_layer();
    assert!(doc.set_current(top));
    // opened as the app opens an artwork: its layers go up into a canvas with a budget (room for a
    // few layers: little memory)
    let mut canvas = Canvas::unfilled(gpu, &doc).unwrap();
    canvas.set_resident_budget(8 * u64::from(W * H * 4));
    let all = Some(IRect::new(0, 0, W as i32, H as i32));
    canvas.upload_layer_painted(gpu, bottom, &lines(1), all).unwrap();
    canvas.upload_layer_painted(gpu, middle, &lines(2), all).unwrap();
    canvas.fill_rest(gpu, &doc);
    let mut pictures = Vec::new();
    shown(gpu, &mut doc, &mut canvas, &mut pictures);
    assert!(canvas.composites_cached(), "made around its caches");
    stroke(&mut canvas, top, [0.1, 0.1, 0.1], &[Stamp::round(Vec2::new(20.0, 20.0), 4.0, 1.0)]);
    shown(gpu, &mut doc, &mut canvas, &mut pictures);
    let across: Vec<Stamp> =
        (0..40).map(|i| Stamp::round(Vec2::new(4.0 + i as f32 * 2.2, 56.0 - i as f32 * 1.2), 3.0, 1.0)).collect();
    stroke(&mut canvas, top, [0.9, 0.2, 0.1], &across);
    shown(gpu, &mut doc, &mut canvas, &mut pictures);
    canvas.undo();
    shown(gpu, &mut doc, &mut canvas, &mut pictures);
    let before = doc.clone();
    doc.set_blend(middle, BlendMode::Multiply);
    canvas.record_document(before);
    shown(gpu, &mut doc, &mut canvas, &mut pictures);
    pictures
}

/// A canvas made around its caches, its copies drawn, shows at each step what it shows with the
/// GPU's own copies, texel for texel: as an artwork opens the whole drawing (no pixel of it clear,
/// as the composite left clear by PowerVR's copy showed), and after a dot, everything outside it
/// as it was.
#[test]
fn a_canvas_made_around_its_caches_shows_the_whole_drawing_with_its_copies_drawn() {
    let Ok(gpu) = Gpu::headless() else { return eprintln!("skipped: no GPU") };
    // (the GPU's own copies first, whatever the tests run as)
    gpu.draw_copies(false);
    let copied = steps(&gpu);
    assert_eq!(gpu.copies_drawn_count(), 0);
    gpu.draw_copies(true);
    let drawn = steps(&gpu);
    gpu.draw_copies(false);
    let count = gpu.copies_drawn_count();
    eprintln!("{count} copies drawn ({:?})", gpu.adapter.get_info().backend);
    // the picture of the layers below copied in, and the undo step's pixels kept and put back,
    // each copy drawn
    assert!(count >= 3, "copies drawn: {count}");
    assert_eq!(gpu.copies_not_drawn_count(), 0, "copies copied as before");
    for (step, (c, d)) in copied.iter().zip(&drawn).enumerate() {
        assert!(c == d, "step {step}: drawn, not as copied");
    }
    // opened: the background and the lines below, every pixel
    let opened = &drawn[0];
    assert!(opened.chunks(4).all(|p| p[3] == 255), "the composite has clear pixels");
    let at = |x: u32, y: u32| ((y * W + x) * 4) as usize;
    // (a line of the bottom layer's, one of the middle's, and neither)
    assert_eq!(&opened[at(8, 0)..at(8, 0) + 4], &[40, 20, 170, 255]);
    assert_eq!(&opened[at(3, 0)..at(3, 0) + 4], &[80, 20, 140, 255]);
    assert_eq!(&opened[at(0, 0)..at(0, 0) + 4], &[255, 255, 255, 255]);
    // the dot changed nothing outside its box
    let dot = IRect::new(14, 14, 27, 27);
    let mut changed_outside = 0;
    for (i, (a, b)) in opened.chunks(4).zip(drawn[1].chunks(4)).enumerate() {
        let (x, y) = ((i as u32 % W) as i32, (i as u32 / W) as i32);
        let inside = x >= dot.x0 && x < dot.x1 && y >= dot.y0 && y < dot.y1;
        if !inside && a != b {
            changed_outside += 1;
        }
    }
    assert_eq!(changed_outside, 0, "pixels outside the dot changed");
    assert!(drawn[1] != drawn[0], "the dot shows");
    assert_eq!(gpu.errors(), 0);
}

/// A stroke drawn a frame at a time with its tip ahead of it, as a finger draws: the stroke's
/// texture under each tip copied aside before it is drawn and copied back the frame after.
/// Returns the layer as the stroke left it.
fn drawn_with_tips(gpu: &Gpu, style: StrokeStyle) -> Vec<u8> {
    let mut doc = Document::new(W, H);
    let layer = doc.current();
    let mut canvas = Canvas::new(gpu, &doc).unwrap();
    canvas.render(gpu, &mut doc, None);
    // a curve along the canvas, its stamps a pixel and a half apart
    let stamps: Vec<Stamp> = (0..60)
        .map(|i| {
            let t = i as f32 / 59.0;
            Stamp::round(Vec2::new(8.0 + 80.0 * t, 52.0 - 40.0 * (std::f32::consts::PI * t).sin()), 4.5, 1.0)
        })
        .collect();
    canvas.begin_stroke(layer, style);
    for (i, lot) in stamps.chunks(5).enumerate() {
        canvas.add_stamps(lot);
        let ahead = (i + 1) * 5;
        canvas.set_tip(stamps.get(ahead..(ahead + 4).min(stamps.len())).unwrap_or_default());
        canvas.render(gpu, &mut doc, None);
    }
    canvas.end_stroke();
    canvas.render(gpu, &mut doc, None);
    assert_eq!(gpu.errors(), 0, "GPU validation errors");
    canvas.read_layer(gpu, layer).unwrap()
}

/// A stroke's tip, saved under and put back by copies of the stroke's texture every frame, has
/// those copies drawn where copies are, none left to the driver, and the stroke lays texel for
/// texel as with the GPU's own copies, its glazes too. On a Galaxy A02's PowerVR Rogue GE8100
/// (OpenGL ES, a build whose copies the driver made), each stroke after the first lost whole
/// blocks of 16 pixels along one side: a copy reading the texture as it was before what was just
/// drawn into it puts back, the frame after, a tip's rectangle without the stamps laid there.
#[test]
fn a_stroke_s_tip_is_saved_and_put_back_by_drawn_copies_and_lays_as_with_the_gpu_s_own() {
    let Ok(gpu) = Gpu::headless() else { return eprintln!("skipped: no GPU") };
    for rendering in [Rendering::BuildUp, Rendering::Gradual] {
        let style = StrokeStyle { rendering, ..StrokeStyle::new(StrokeTool::Paint, [0.1, 0.2, 0.6], 1.0) };
        gpu.draw_copies(false);
        let copied = drawn_with_tips(&gpu, style);
        let before = (gpu.copies_drawn_count(), gpu.copies_not_drawn_count());
        gpu.draw_copies(true);
        let drawn = drawn_with_tips(&gpu, style);
        gpu.draw_copies(false);
        let count = gpu.copies_drawn_count() - before.0;
        eprintln!("{rendering:?}: {count} copies drawn ({:?})", gpu.adapter.get_info().backend);
        // the 11 tips saved, and each put back the frame after: 20 at the least
        assert!(count >= 20, "{rendering:?}: copies drawn {count}");
        assert_eq!(gpu.copies_not_drawn_count(), before.1, "{rendering:?}: copies copied as before");
        let painted = drawn.chunks(4).filter(|p| p[3] > 0).count();
        assert!(painted > 1000, "{rendering:?}: the stroke laid {painted} pixels");
        let apart = copied.chunks(4).zip(drawn.chunks(4)).filter(|(a, b)| a != b).count();
        assert_eq!(apart, 0, "{rendering:?}: {apart} pixels drawn, not as copied");
    }
}

/// A smudge across a red and blue edge, laid a frame at a time, its windows as `how` says (drawn
/// back into the layer or copied back, each in a submission of its own or not; none: as the device
/// has them): the layer before, and after.
fn smudged(gpu: &Gpu, how: Option<(bool, bool)>) -> (Vec<u8>, Vec<u8>) {
    let mut doc = Document::new(W, H);
    let layer = doc.current();
    let mut canvas = Canvas::new(gpu, &doc).unwrap();
    if let Some((back, apart)) = how {
        canvas.set_windows_drawn_back(back);
        canvas.set_windows_apart(apart);
    }
    let mut rgba = vec![0u8; (W * H * 4) as usize];
    for (i, px) in rgba.as_chunks_mut::<4>().0.iter_mut().enumerate() {
        *px = if (i as u32 % W) < W / 2 { [200, 0, 0, 255] } else { [0, 120, 255, 255] };
    }
    canvas.upload_layer(gpu, layer, &rgba).unwrap();
    canvas.render(gpu, &mut doc, None);
    let before = canvas.read_layer(gpu, layer).unwrap();
    let stamps: Vec<Stamp> = (0..40)
        .map(|i| Stamp {
            time_ms: f64::from(i) * 8.0,
            distance: i as f32 * 1.5,
            ..Stamp::round(Vec2::new(20.0 + i as f32 * 1.5, 32.0), 9.0, 1.0)
        })
        .collect();
    canvas.begin_stroke(layer, StrokeStyle::new(StrokeTool::Smudge, [0.0; 3], 1.0));
    for lot in stamps.chunks(4) {
        canvas.add_stamps(lot);
        canvas.render(gpu, &mut doc, None);
    }
    canvas.end_stroke();
    canvas.render(gpu, &mut doc, None);
    assert_eq!(gpu.errors(), 0, "GPU validation errors");
    (before, canvas.read_layer(gpu, layer).unwrap())
}

/// How many pixels of two pictures differ, and by how much a channel at most.
fn apart(a: &[u8], b: &[u8]) -> (usize, u8) {
    let pixels = a.chunks(4).zip(b.chunks(4)).filter(|(p, q)| p != q).count();
    (pixels, a.iter().zip(b).map(|(x, y)| x.abs_diff(*y)).max().unwrap_or(0))
}

/// A smudge dragged across a red and blue edge, a frame at a time, moves the paint, and the same
/// texel for texel however its windows go: drawn back into the layer or copied back, each in a
/// submission of its own or all in one, with the GPU's own texture copies or drawn ones (every
/// way an OpenGL ES device takes them: a moto g56's PowerVR BXM, its copies drawn and its windows
/// drawn back and sent apart, smudged nothing). And on a device whose windows its check finds
/// wrong (see `window_check.rs` in the crate), the same smudge in fragment passes moves as much
/// paint, within a step or two of 8 bits; on one whose windows are only wrong drawn back, the
/// same texel for texel.
#[test]
fn a_smudge_moves_paint_the_same_however_its_windows_and_copies_go() {
    let Ok(gpu) = Gpu::headless() else { return eprintln!("skipped: no GPU") };
    if !gpu.computes() {
        return eprintln!("skipped: no compute passes");
    }
    let backend = gpu.adapter.get_info().backend;
    let (before, plain) = smudged(&gpu, Some((false, false)));
    let (moved, _) = apart(&before, &plain);
    eprintln!("{moved} pixels moved ({backend:?})");
    assert!(moved > 800, "a smudge moved {moved} pixels");
    for drawn in [false, true] {
        for (back, sent_apart) in [(false, false), (true, true), (true, false), (false, true)] {
            gpu.draw_copies(drawn);
            let (was, after) = smudged(&gpu, Some((back, sent_apart)));
            gpu.draw_copies(false);
            let (unlike, _) = apart(&after, &plain);
            let how = format!("copies drawn {drawn}, windows drawn back {back}, sent apart {sent_apart}");
            assert_eq!(was, before, "{how}: the layer before");
            assert_eq!(unlike, 0, "{how}: {unlike} pixels unlike the plain run's");
        }
    }
    for (fault, found) in [
        (WindowFault::ComputeIdle, Windows::Unsound),
        (WindowFault::CopyStale, Windows::Unsound),
        (WindowFault::BackIdle, Windows::CopiedBack),
    ] {
        let faulty = Gpu::headless().unwrap();
        faulty.emulate_window_fault(fault);
        let (was, after) = smudged(&faulty, None);
        assert_eq!(faulty.windows_found(), Some(found), "{fault:?}");
        let (moved_so, _) = apart(&was, &after);
        let (unlike, most) = apart(&after, &plain);
        eprintln!("{fault:?} ({found:?}): {moved_so} pixels moved, {unlike} unlike the plain run's, by {most} at most");
        assert_eq!(was, before, "{fault:?}: the layer before");
        assert!(moved_so > 800, "{fault:?}: a smudge moved {moved_so} pixels");
        match found {
            Windows::Unsound => assert!(most <= 2, "{fault:?}: {most} apart from the compute passes'"),
            _ => assert_eq!(unlike, 0, "{fault:?}: {unlike} pixels unlike the plain run's"),
        }
        assert_eq!(faulty.errors(), 0);
    }
}
