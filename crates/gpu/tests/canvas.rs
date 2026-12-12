//! The canvas on a real GPU (skipped where the machine has none).
#![allow(clippy::unwrap_used, clippy::indexing_slicing)]

use procraft_engine::brush::{Brush, Rendering, Shape, Source, Taper};
use procraft_engine::document::Document;
use procraft_engine::geom::{Homography, Vec2};
use procraft_engine::input::{Pointer, Sample};
use procraft_engine::profile::Profile;
use procraft_engine::stroke::{PickUp, Warp, WarpKind};
use procraft_engine::stroke::{Stamp, StrokeBuilder, Tint};
use procraft_engine::textures::TEXTURE_SIZE;
use procraft_engine::view::View;
use procraft_gpu::{Backdrop, Canvas, Gpu, Resample, StrokeStyle, StrokeTool, SurroundGrid, Target, TipKind, wgpu};

fn gpu() -> Option<Gpu> {
    match Gpu::headless() {
        Ok(g) => Some(g),
        Err(e) => {
            eprintln!("skipped: {e}");
            None
        }
    }
}

/// Fails the test if the GPU reported validation errors by its end.
struct NoErrors<'a>(&'a Gpu);

impl Drop for NoErrors<'_> {
    fn drop(&mut self) {
        if !std::thread::panicking() {
            assert_eq!(self.0.errors(), 0, "GPU validation errors");
        }
    }
}

fn style(tool: StrokeTool, opacity: f32) -> StrokeStyle {
    StrokeStyle::new(tool, [0.0; 3], opacity)
}

fn pixel(px: &[u8], width: u32, x: u32, y: u32) -> [u8; 4] {
    let i = ((y * width + x) * 4) as usize;
    [px[i], px[i + 1], px[i + 2], px[i + 3]]
}

fn dot(at: Vec2, radius: f32) -> Stamp {
    Stamp::round(at, radius, 1.0)
}

#[test]
fn paint_undo_redo() {
    let Some(gpu) = gpu() else { return };
    let _check = NoErrors(&gpu);
    let mut doc = Document::new(64, 64);
    let mut canvas = Canvas::new(&gpu, &doc).unwrap();
    canvas.render(&gpu, &mut doc, None);
    assert_eq!(pixel(&canvas.read_composite(&gpu).unwrap(), 64, 32, 32), [255, 255, 255, 255]);

    canvas.begin_stroke(doc.current(), style(StrokeTool::Paint, 1.0));
    canvas.add_stamps(&[dot(Vec2::new(32.0, 32.0), 8.0)]);
    canvas.render(&gpu, &mut doc, None);
    // drawn live, before the stroke ends
    assert_eq!(pixel(&canvas.read_composite(&gpu).unwrap(), 64, 32, 32), [0, 0, 0, 255]);
    canvas.end_stroke();
    canvas.render(&gpu, &mut doc, None);
    let px = canvas.read_composite(&gpu).unwrap();
    assert_eq!(pixel(&px, 64, 32, 32), [0, 0, 0, 255]);
    assert_eq!(pixel(&px, 64, 2, 2), [255, 255, 255, 255]);
    assert_eq!(pixel(&canvas.read_layer(&gpu, doc.current()).unwrap(), 64, 32, 32), [0, 0, 0, 255]);
    assert!(canvas.can_undo());

    canvas.undo();
    canvas.render(&gpu, &mut doc, None);
    assert_eq!(pixel(&canvas.read_composite(&gpu).unwrap(), 64, 32, 32), [255, 255, 255, 255]);
    assert!(canvas.can_redo());
    canvas.redo();
    canvas.render(&gpu, &mut doc, None);
    assert_eq!(pixel(&canvas.read_composite(&gpu).unwrap(), 64, 32, 32), [0, 0, 0, 255]);
}

/// Queue snapshots of a red stroke on white before reading them, so a CPU wait between frames
/// cannot hide the flicker. Transparent regions reveal the dark surround grid in the displayed row.
#[test]
fn painting_frames_keep_the_rest_of_the_canvas_visible() {
    let Some(gpu) = gpu() else { return };
    let _check = NoErrors(&gpu);
    if gpu.device.limits().max_texture_dimension_2d < 2880 {
        return;
    }
    let size = (1440, 960);
    let format = wgpu::TextureFormat::Bgra8Unorm;
    let (target, view) = window_target(&gpu, size, format);
    let mut doc = Document::new(2880, 1920);
    let mut canvas = Canvas::new(&gpu, &doc).unwrap();
    let to_screen = View::centred(Vec2::new(1440.0, 960.0), 0.5, 0.0, size).unwrap().to_screen();
    let frames = 48;
    let row = (2880_u64 * 4).next_multiple_of(512); // D3D12 texture placement alignment
    let shots = gpu.device.create_buffer(&wgpu::BufferDescriptor {
        label: Some("painting frames"),
        size: frames * 2 * row,
        usage: wgpu::BufferUsages::COPY_DST | wgpu::BufferUsages::MAP_READ,
        mapped_at_creation: false,
    });
    let red = StrokeStyle::new(StrokeTool::Paint, [1.0, 0.0, 0.0], 1.0);
    let layer = doc.current();
    canvas.begin_stroke(layer, red);
    for frame in 0..frames {
        if frame == frames / 2 {
            canvas.end_stroke();
            canvas.begin_dual_stroke(
                layer,
                StrokeStyle { color: red.color, ..long_wet_style() },
                procraft_gpu::SecondStroke { style: red, mode: 0, threshold: -1.0, classic: false },
            );
        }
        let stamps: Vec<_> =
            (0..6).map(|n| dot(Vec2::new(250.0 + (frame * 6 + n) as f32 * 8.0, 960.0), 75.0)).collect();
        if frame >= frames / 2 {
            canvas.add_second_stamps(&stamps);
        }
        canvas.add_stamps(&stamps);
        if frame + 1 == frames {
            canvas.end_stroke();
        }
        let mut shown = shown_on(&view, format, size, to_screen, None);
        shown.grid = Some(SurroundGrid { spacing: 24.0, width: 1.0, color: [0.3; 3], ..Default::default() });
        shown.backdrop =
            Some(Backdrop { regions: &[[0., 0., 90., 900., 12., 1.]], windows: &[], sigma: 24., window_sigma: 4. });
        canvas.render(&gpu, &mut doc, Some(shown));
        let mut encoder = gpu.device.create_command_encoder(&Default::default());
        for (index, texture) in [canvas.composite_texture(), &target].into_iter().enumerate() {
            let mut source = texture.as_image_copy();
            source.origin.y = texture.height() / 2;
            encoder.copy_texture_to_buffer(
                source,
                wgpu::TexelCopyBufferInfo {
                    buffer: &shots,
                    layout: wgpu::TexelCopyBufferLayout {
                        offset: (2 * frame + index as u64) * row,
                        ..Default::default()
                    },
                },
                wgpu::Extent3d { width: texture.width(), height: 1, depth_or_array_layers: 1 },
            );
        }
        gpu.queue.submit([encoder.finish()]);
    }
    shots.slice(..).map_async(wgpu::MapMode::Read, |_| {});
    gpu.wait().unwrap();
    let bytes = shots.slice(..).get_mapped_range().unwrap();
    for (index, shot) in bytes.chunks_exact(row as usize).enumerate() {
        let composite = index % 2 == 0;
        let (width, red_channel) = if composite { (2880, 0) } else { (1440, 2) };
        let pixels = &shot[..4 * width];
        // Skip the antialiased edges and the frosted panel on the left.
        for (x, p) in pixels.as_chunks::<4>().0.iter().enumerate().take(width - 2).skip(100) {
            assert!(p[red_channel] >= 253 && p[3] >= 253, "frame {}, composite {composite}, x {x}: {p:?}", index / 2);
        }
        let painted_x = if composite { 250 } else { 125 };
        assert!(pixels[4 * painted_x + 1] < 10, "first stamp missing in row {index}");
    }
}

#[test]
fn steps_run_together_over_one_another_undo_and_redo_whole() {
    let Some(gpu) = gpu() else { return };
    let _check = NoErrors(&gpu);
    let mut doc = Document::new(96, 96);
    let mut canvas = Canvas::new(&gpu, &doc).unwrap();
    let layer = doc.current();
    let stroke = |canvas: &mut Canvas, colour: [f32; 3], at: Vec2, radius: f32| {
        canvas.begin_stroke(layer, StrokeStyle::new(StrokeTool::Paint, colour, 1.0));
        canvas.add_stamps(&[dot(at, radius)]);
        canvas.end_stroke();
    };
    stroke(&mut canvas, [0.2, 0.2, 0.9], Vec2::new(30.0, 30.0), 20.0);
    canvas.render(&gpu, &mut doc, None);
    let before = canvas.read_layer(&gpu, layer).unwrap();
    // three strokes, each over the last, made one step
    canvas.mark_steps();
    stroke(&mut canvas, [0.9, 0.1, 0.1], Vec2::new(40.0, 40.0), 22.0);
    stroke(&mut canvas, [0.1, 0.8, 0.2], Vec2::new(50.0, 45.0), 18.0);
    stroke(&mut canvas, [0.9, 0.9, 0.1], Vec2::new(45.0, 55.0), 25.0);
    canvas.collapse_steps();
    canvas.render(&gpu, &mut doc, None);
    let after = canvas.read_layer(&gpu, layer).unwrap();
    assert!(after != before);
    // undone and redone twice: each time all three or none, every pixel as it was
    for _ in 0..2 {
        canvas.undo();
        canvas.render(&gpu, &mut doc, None);
        assert!(canvas.read_layer(&gpu, layer).unwrap() == before, "undone");
        canvas.redo();
        canvas.render(&gpu, &mut doc, None);
        assert!(canvas.read_layer(&gpu, layer).unwrap() == after, "redone");
    }
    // and the first stroke undone after them
    canvas.undo();
    canvas.undo();
    canvas.render(&gpu, &mut doc, None);
    assert!(canvas.read_layer(&gpu, layer).unwrap().iter().all(|&v| v == 0));
}

#[test]
fn a_whole_layer_kept_in_a_step_let_go_undoes_as_it_should() {
    let Some(gpu) = gpu() else { return };
    let _check = NoErrors(&gpu);
    let mut doc = Document::new(80, 80);
    let mut canvas = Canvas::new(&gpu, &doc).unwrap();
    let layer = doc.current();
    let stroke = |canvas: &mut Canvas, colour: [f32; 3], at: Vec2| {
        canvas.begin_stroke(layer, StrokeStyle::new(StrokeTool::Paint, colour, 1.0));
        canvas.add_stamps(&[dot(at, 15.0)]);
        canvas.end_stroke();
    };
    stroke(&mut canvas, [0.9, 0.1, 0.1], Vec2::new(25.0, 25.0));
    canvas.render(&gpu, &mut doc, None);
    let red = canvas.read_layer(&gpu, layer).unwrap();
    // cleared and undone: the redo keeps the whole layer
    canvas.clear_layer(layer);
    canvas.undo();
    canvas.render(&gpu, &mut doc, None);
    assert!(canvas.read_layer(&gpu, layer).unwrap() == red);
    // another stroke drops that redo; cleared again, the whole layer kept in its texture
    stroke(&mut canvas, [0.1, 0.2, 0.9], Vec2::new(55.0, 50.0));
    canvas.render(&gpu, &mut doc, None);
    let both = canvas.read_layer(&gpu, layer).unwrap();
    canvas.clear_layer(layer);
    canvas.render(&gpu, &mut doc, None);
    assert!(canvas.read_layer(&gpu, layer).unwrap().iter().all(|&v| v == 0));
    for _ in 0..2 {
        canvas.undo();
        canvas.render(&gpu, &mut doc, None);
        assert!(canvas.read_layer(&gpu, layer).unwrap() == both, "undone");
        canvas.redo();
        canvas.render(&gpu, &mut doc, None);
        assert!(canvas.read_layer(&gpu, layer).unwrap().iter().all(|&v| v == 0), "redone");
    }
    canvas.undo();
    canvas.undo();
    canvas.render(&gpu, &mut doc, None);
    assert!(canvas.read_layer(&gpu, layer).unwrap() == red);
}

/// Both layers' pixels after each step.
type States = Vec<(Vec<u8>, Vec<u8>)>;

/// Nine steps over two layers on a canvas of a device whose layers' textures are given `budget`
/// bytes, its newest two steps kept on the GPU: strokes and a whole layer cleared (read back in
/// several bands as it is packed). The layers after each step.
fn steps_to_pack(gpu: &Gpu, budget: u64) -> (Document, Canvas, States) {
    let mut doc = Document::new(1100, 1000);
    let mut canvas = Canvas::new(gpu, &doc).unwrap();
    canvas.set_resident_budget(budget);
    canvas.keep_recent_history(Some(0));
    let first = doc.current();
    let second = doc.add_layer();
    let read = |canvas: &Canvas| (canvas.read_layer(gpu, first).unwrap(), canvas.read_layer(gpu, second).unwrap());
    canvas.render(gpu, &mut doc, None);
    let mut states = vec![read(&canvas)];
    for i in 0..9u8 {
        if i == 5 {
            canvas.clear_layer(first);
        } else {
            let layer = if i % 3 == 2 { second } else { first };
            let k = f32::from(i) / 9.0;
            canvas.begin_stroke(layer, StrokeStyle::new(StrokeTool::Paint, [k, 0.5, 1.0 - k], 0.8));
            canvas.add_stamps(&[dot(Vec2::new(10.0 + f32::from(i) * 11.0, 20.0 + f32::from(i) * 6.0), 9.0)]);
            canvas.end_stroke();
        }
        canvas.render(gpu, &mut doc, None);
        states.push(read(&canvas));
    }
    (doc, canvas, states)
}

/// The layers of `doc`'s canvas as each was after the steps `states` follows: undone all the way,
/// then redone.
fn undo_and_redo_through(gpu: &Gpu, doc: &mut Document, canvas: &mut Canvas, states: &[(Vec<u8>, Vec<u8>)]) {
    let ids: Vec<_> = doc.layers().iter().map(|l| l.id).collect();
    let read = |canvas: &Canvas| (canvas.read_layer(gpu, ids[0]).unwrap(), canvas.read_layer(gpu, ids[1]).unwrap());
    for i in (0..states.len() - 1).rev() {
        canvas.undo();
        canvas.render(gpu, doc, None);
        assert!(read(canvas) == states[i], "undone to {i}");
    }
    assert!(!canvas.can_undo());
    for (i, state) in states.iter().enumerate().skip(1) {
        canvas.redo();
        canvas.render(gpu, doc, None);
        assert!(read(canvas) == *state, "redone to {i}");
    }
}

#[test]
fn older_steps_kept_compressed_off_the_gpu_undo_and_redo_as_they_were() {
    let Some(gpu) = gpu() else { return };
    let _check = NoErrors(&gpu);
    let (mut doc, mut canvas, states) = steps_to_pack(&gpu, 1 << 30);
    canvas.pack_history_now(&gpu);
    assert!(canvas.history_packed_bytes() > 0, "nothing packed");
    // the newest two left on the GPU, a stroke's region each: the whole layer cleared is packed
    let layer = 1100 * 1000 * 4;
    assert!(canvas.history_bytes() < layer / 4, "{} bytes still on the GPU", canvas.history_bytes());
    undo_and_redo_through(&gpu, &mut doc, &mut canvas, &states);
    // packed again once redone, and again as it was
    canvas.pack_history_now(&gpu);
    assert!(canvas.history_packed_bytes() > 0);
    undo_and_redo_through(&gpu, &mut doc, &mut canvas, &states);
}

/// A tablet of more memory (12 GB: its layers given 2.9 GB) keeps the older steps compressed off
/// the GPU too, as one of little memory does, and they undo and redo as they were: kept on the GPU,
/// a long session's history held 768 MB on such a tablet (one whose GPU shares its memory), which
/// the system closed for memory as soon as it was put away. Without a budget (a computer's GPU of
/// its own) they all stay on it.
#[test]
fn a_tablet_of_more_memory_keeps_older_steps_compressed_too() {
    let Some(gpu) = gpu() else { return };
    let _check = NoErrors(&gpu);
    let (mut doc, mut canvas, states) = steps_to_pack(&gpu, 2900 << 20);
    canvas.pack_history_now(&gpu);
    let (_, mut computer, _) = steps_to_pack(&gpu, 0);
    computer.pack_history_now(&gpu);
    println!(
        "the history on the GPU {} KB, {} KB packed; without a budget {} KB on the GPU, {} KB packed",
        canvas.history_bytes() >> 10,
        canvas.history_packed_bytes() >> 10,
        computer.history_bytes() >> 10,
        computer.history_packed_bytes() >> 10
    );
    // the newest two left on the GPU, a stroke's region each: the whole layer cleared is packed
    let layer = 1100 * 1000 * 4;
    assert!(canvas.history_packed_bytes() > 0, "nothing packed");
    assert!(canvas.history_bytes() < layer / 4, "{} bytes still on the GPU", canvas.history_bytes());
    undo_and_redo_through(&gpu, &mut doc, &mut canvas, &states);
    assert_eq!(computer.history_packed_bytes(), 0, "packed without a budget");
    assert!(computer.history_bytes() >= layer, "the layer cleared not kept on the GPU without a budget");
}

#[test]
fn steps_undone_while_their_pixels_are_being_packed_come_back_as_they_were() {
    let Some(gpu) = gpu() else { return };
    let _check = NoErrors(&gpu);
    let (mut doc, mut canvas, states) = steps_to_pack(&gpu, 1 << 30);
    // a lot being packed (started by the last render, as the app's would be), undone under it
    assert!(canvas.wants_render(), "no packing under way");
    undo_and_redo_through(&gpu, &mut doc, &mut canvas, &states);
    canvas.pack_history_now(&gpu);
    undo_and_redo_through(&gpu, &mut doc, &mut canvas, &states);
}

#[test]
fn stroke_opacity_caps_build_up() {
    let Some(gpu) = gpu() else { return };
    let _check = NoErrors(&gpu);
    let mut doc = Document::new(64, 64);
    let mut canvas = Canvas::new(&gpu, &doc).unwrap();
    canvas.begin_stroke(doc.current(), style(StrokeTool::Paint, 0.5));
    // forty overlapping stamps: the stroke still only reaches its opacity
    let stamps: Vec<Stamp> = (0..40).map(|i| dot(Vec2::new(30.0 + i as f32 * 0.1, 32.0), 10.0)).collect();
    canvas.add_stamps(&stamps);
    canvas.end_stroke();
    canvas.render(&gpu, &mut doc, None);
    let [r, g, b, a] = pixel(&canvas.read_composite(&gpu).unwrap(), 64, 32, 32);
    assert!((126..=129).contains(&r) && r == g && g == b && a == 255, "got {r} {g} {b} {a}");
}

#[test]
fn erase_and_cancel() {
    let Some(gpu) = gpu() else { return };
    let _check = NoErrors(&gpu);
    let mut doc = Document::new(64, 64);
    let mut canvas = Canvas::new(&gpu, &doc).unwrap();
    canvas.begin_stroke(doc.current(), style(StrokeTool::Paint, 1.0));
    canvas.add_stamps(&[dot(Vec2::new(32.0, 32.0), 12.0)]);
    canvas.end_stroke();
    canvas.begin_stroke(doc.current(), style(StrokeTool::Erase, 1.0));
    canvas.add_stamps(&[dot(Vec2::new(32.0, 32.0), 4.0)]);
    canvas.render(&gpu, &mut doc, None);
    // the eraser shows while it is drawn
    assert_eq!(pixel(&canvas.read_composite(&gpu).unwrap(), 64, 32, 32), [255, 255, 255, 255]);
    canvas.end_stroke();
    canvas.render(&gpu, &mut doc, None);
    let layer = canvas.read_layer(&gpu, doc.current()).unwrap();
    assert_eq!(pixel(&layer, 64, 32, 32)[3], 0);
    assert_eq!(pixel(&layer, 64, 32, 24), [0, 0, 0, 255]);

    canvas.begin_stroke(doc.current(), style(StrokeTool::Paint, 1.0));
    canvas.add_stamps(&[dot(Vec2::new(5.0, 5.0), 3.0)]);
    canvas.cancel_stroke();
    canvas.render(&gpu, &mut doc, None);
    assert_eq!(pixel(&canvas.read_composite(&gpu).unwrap(), 64, 5, 5), [255, 255, 255, 255]);
}

#[test]
fn a_built_stroke_with_taper_and_clear() {
    let Some(gpu) = gpu() else { return };
    let _check = NoErrors(&gpu);
    let mut doc = Document::new(200, 100);
    let mut canvas = Canvas::new(&gpu, &doc).unwrap();
    let brush = Brush {
        streamline: 0.0,
        pen_taper: Taper { start: 0.0, end: 0.3, size: 1.0, opacity: 0.0 },
        ..Brush::round_pen()
    };
    let mut stroke = StrokeBuilder::new(brush, 12.0, Pointer::Stylus);
    canvas.begin_stroke(doc.current(), style(StrokeTool::Paint, 1.0));
    let samples: Vec<Sample> =
        (0..=20).map(|i| Sample::at(Vec2::new(10.0 + i as f32 * 9.0, 50.0), 1.0, i as f64 * 8.0)).collect();
    canvas.add_stamps(&stroke.add(&samples));
    canvas.replace_stamps(&stroke.finish());
    canvas.end_stroke();
    canvas.render(&gpu, &mut doc, None);
    let px = canvas.read_composite(&gpu).unwrap();
    // full width in the middle, tapered to nothing at the end
    assert_eq!(pixel(&px, 200, 60, 55), [0, 0, 0, 255]);
    assert_eq!(pixel(&px, 200, 188, 55), [255, 255, 255, 255]);

    canvas.clear_layer(doc.current());
    canvas.render(&gpu, &mut doc, None);
    assert_eq!(pixel(&canvas.read_composite(&gpu).unwrap(), 200, 60, 50), [255, 255, 255, 255]);
    canvas.undo();
    canvas.render(&gpu, &mut doc, None);
    assert_eq!(pixel(&canvas.read_composite(&gpu).unwrap(), 200, 60, 50), [0, 0, 0, 255]);
}

#[test]
fn draws_to_a_target_through_the_view() {
    let Some(gpu) = gpu() else { return };
    let _check = NoErrors(&gpu);
    let mut doc = Document::new(100, 100);
    let mut canvas = Canvas::new(&gpu, &doc).unwrap();
    canvas.begin_stroke(doc.current(), style(StrokeTool::Paint, 1.0));
    canvas.add_stamps(&[dot(Vec2::new(25.0, 25.0), 10.0)]);
    canvas.end_stroke();
    let format = wgpu::TextureFormat::Rgba8Unorm;
    let target = gpu.device.create_texture(&wgpu::TextureDescriptor {
        label: None,
        size: wgpu::Extent3d { width: 200, height: 100, depth_or_array_layers: 1 },
        mip_level_count: 1,
        sample_count: 1,
        dimension: wgpu::TextureDimension::D2,
        format,
        usage: wgpu::TextureUsages::RENDER_ATTACHMENT | wgpu::TextureUsages::COPY_SRC,
        view_formats: &[],
    });
    let view = target.create_view(&Default::default());
    // the canvas fits the middle 100×100 of a 200×100 target
    let to_screen = View::fit((100, 100), (200, 100)).to_screen();
    canvas.render(
        &gpu,
        &mut doc,
        Some(Target {
            view: &view,
            format,
            size: (200, 100),
            to_screen,
            surround: [0.2, 0.2, 0.2],
            grid: None,
            selection: None,
            backdrop: None,
            convert: None,
            lut: None,
            crisp_from: f32::INFINITY,
            look: None,
            traced: false,
        }),
    );
    let px = read(&gpu, &target, 200, 100);
    assert_eq!(pixel(&px, 200, 10, 50), [51, 51, 51, 255], "surround");
    assert_eq!(pixel(&px, 200, 75, 25), [0, 0, 0, 255], "the dot");
    assert_eq!(pixel(&px, 200, 125, 75), [255, 255, 255, 255], "canvas");
}

#[test]
fn zoomed_in_to_its_mark_the_canvas_shows_each_pixel_as_a_square() {
    let Some(gpu) = gpu() else { return };
    let _check = NoErrors(&gpu);
    let mut doc = Document::new(4, 4);
    let mut canvas = Canvas::new(&gpu, &doc).unwrap();
    // the top row: two pixels painted, one partly, one not
    canvas.begin_stroke(doc.current(), style(StrokeTool::Paint, 1.0));
    canvas.add_stamps(&[dot(Vec2::new(0.0, 0.0), 2.5)]);
    canvas.end_stroke();
    let format = wgpu::TextureFormat::Rgba8Unorm;
    let target = gpu.device.create_texture(&wgpu::TextureDescriptor {
        label: None,
        size: wgpu::Extent3d { width: 100, height: 100, depth_or_array_layers: 1 },
        mip_level_count: 1,
        sample_count: 1,
        dimension: wgpu::TextureDimension::D2,
        format,
        usage: wgpu::TextureUsages::RENDER_ATTACHMENT | wgpu::TextureUsages::COPY_SRC,
        view_formats: &[],
    });
    let view = target.create_view(&Default::default());
    // 25 target pixels to a canvas pixel
    let to_screen = View::fit((4, 4), (100, 100)).to_screen();
    let mut row = |crisp_from: f32| {
        canvas.render(
            &gpu,
            &mut doc,
            Some(Target {
                view: &view,
                format,
                size: (100, 100),
                to_screen,
                surround: [0.2, 0.2, 0.2],
                grid: None,
                selection: None,
                backdrop: None,
                convert: None,
                lut: None,
                crisp_from,
                look: None,
                traced: false,
            }),
        );
        let px = read(&gpu, &target, 100, 100);
        (0..100).map(|x| pixel(&px, 100, x, 12)).collect::<Vec<_>>()
    };
    let crisp = row(25.0);
    for square in crisp.chunks(25) {
        assert!(square.iter().all(|p| Some(p) == square.first()), "{square:?}");
    }
    assert_ne!(crisp.first(), crisp.last());
    // short of the mark, smoothed between them
    let smooth = row(26.0);
    assert!(smooth.chunks(25).any(|square| square.iter().any(|p| Some(p) != square.first())), "{smooth:?}");
}

#[test]
fn zoomed_out_the_canvas_averages_its_pixels() {
    let Some(gpu) = gpu() else { return };
    let _check = NoErrors(&gpu);
    let mut doc = Document::new(16, 16);
    let mut canvas = Canvas::new(&gpu, &doc).unwrap();
    // Alternating black and white columns on a 16x16 canvas: zoomed out 4x onto a 4x4 target,
    // a single bilinear sample aliases to mostly one colour, while multi-tap downsampling averages.
    let mut stamps = Vec::new();
    for y in 0..16 {
        for x in (0..16).step_by(2) {
            stamps.push(dot(Vec2::new(x as f32 + 0.5, y as f32 + 0.5), 0.5));
        }
    }
    canvas.begin_stroke(doc.current(), style(StrokeTool::Paint, 1.0));
    canvas.add_stamps(&stamps);
    canvas.end_stroke();
    let format = wgpu::TextureFormat::Rgba8Unorm;
    let target = gpu.device.create_texture(&wgpu::TextureDescriptor {
        label: None,
        size: wgpu::Extent3d { width: 4, height: 4, depth_or_array_layers: 1 },
        mip_level_count: 1,
        sample_count: 1,
        dimension: wgpu::TextureDimension::D2,
        format,
        usage: wgpu::TextureUsages::RENDER_ATTACHMENT | wgpu::TextureUsages::COPY_SRC,
        view_formats: &[],
    });
    let view = target.create_view(&Default::default());
    let to_screen = View::fit((16, 16), (4, 4)).to_screen();
    canvas.render(
        &gpu,
        &mut doc,
        Some(Target {
            view: &view,
            format,
            size: (4, 4),
            to_screen,
            surround: [0.2, 0.2, 0.2],
            grid: None,
            selection: None,
            backdrop: None,
            convert: None,
            lut: None,
            crisp_from: f32::INFINITY,
            look: None,
            traced: false,
        }),
    );
    let px = read(&gpu, &target, 4, 4);
    let center = pixel(&px, 4, 1, 1);
    assert!(
        (40..=215).contains(&center[0]) && (40..=215).contains(&center[1]) && (40..=215).contains(&center[2]),
        "expected antialiased gray when zoomed out 4x, got {center:?}"
    );
}

/// A white canvas `side` pixels square with `layer` (premultiplied RGBA8) over it, shown through
/// each of `views` onto a white target `size` pixels: what each shows.
fn shown_zoomed(gpu: &Gpu, side: u32, layer: Vec<u8>, size: (u32, u32), views: &[View]) -> Vec<Vec<u8>> {
    let mut doc = Document::new(side, side);
    doc.background = [1.0, 1.0, 1.0];
    let mut canvas = Canvas::new(gpu, &doc).unwrap();
    canvas.put_layer(doc.current(), layer);
    let format = wgpu::TextureFormat::Rgba8Unorm;
    let target = gpu.device.create_texture(&wgpu::TextureDescriptor {
        label: Some("zoomed out"),
        size: wgpu::Extent3d { width: size.0, height: size.1, depth_or_array_layers: 1 },
        mip_level_count: 1,
        sample_count: 1,
        dimension: wgpu::TextureDimension::D2,
        format,
        usage: wgpu::TextureUsages::RENDER_ATTACHMENT | wgpu::TextureUsages::COPY_SRC,
        view_formats: &[],
    });
    let target_view = target.create_view(&Default::default());
    views
        .iter()
        .map(|view| {
            canvas.render(
                gpu,
                &mut doc,
                Some(Target {
                    view: &target_view,
                    format,
                    size,
                    to_screen: view.to_screen(),
                    surround: [1.0, 1.0, 1.0],
                    grid: None,
                    selection: None,
                    backdrop: None,
                    convert: None,
                    lut: None,
                    crisp_from: f32::INFINITY,
                    look: None,
                    traced: false,
                }),
            );
            read(gpu, &target, size.0, size.1)
        })
        .collect()
}

/// A canvas `side` pixels square, a black line a pixel wide down its middle (premultiplied RGBA8).
fn line_down_the_middle(side: u32) -> Vec<u8> {
    let mut layer = vec![0u8; (side * side * 4) as usize];
    for y in 0..side {
        layer[((y * side + side / 2) * 4 + 3) as usize] = 255;
    }
    layer
}

/// How much ink a row of target pixels shows (each pixel's darkness, summed: the target pixels a
/// line takes up across it).
fn ink_along(px: &[u8], width: u32, y: u32) -> f32 {
    (0..width).map(|x| 1.0 - f32::from(pixel(px, width, x, y)[0]) / 255.0).sum()
}

/// Zoomed out to 4 canvas pixels a target pixel, a line a canvas pixel wide shows the same ink
/// (what its target pixels take of it, summed across it) wherever it lies against them: no gap
/// where it falls between their middles, no beat as it moves. One tap a target pixel showed it
/// whole at one place and not at all at another (from 1.6 canvas pixels a target pixel: between 2
/// middles), and a grid of 2 by 2 taps beat by a tenth (at 2.5). Turned, its ink along it keeps
/// within a tenth of what it should be (an average along the canvas's sides alone beat by up to
/// two fifths along a line turned an eighth).
#[test]
fn zoomed_out_a_thin_line_shows_the_same_ink_wherever_it_lies() {
    let Some(gpu) = gpu() else { return };
    let _check = NoErrors(&gpu);
    let side = 512u32;
    let layer = line_down_the_middle(side);
    let middle = side as f32 / 2.0;
    // a level for each target pixel the line touches, and one more
    let slack = |span: f32| (2.0 + (1.0 / span).ceil()) / 255.0;
    let size = (48u32, 8u32);
    for span in [1.1f32, 1.6, 2.5, 3.3, 4.0] {
        // the line moved across a target pixel in sixteenths
        let views: Vec<View> = (0..16)
            .map(|p| View::centred(Vec2::new(middle + p as f32 / 16.0 * span, middle), 1.0 / span, 0.0, size).unwrap())
            .collect();
        let inks: Vec<f32> = shown_zoomed(&gpu, side, layer.clone(), size, &views)
            .iter()
            .map(|px| ink_along(px, size.0, size.1 / 2))
            .collect();
        let (least, most) = inks.iter().fold((f32::MAX, f32::MIN), |(l, m), &i| (l.min(i), m.max(i)));
        let wide = 1.0 / span;
        println!("{span} canvas pixels a target pixel: ink {least:.4} to {most:.4}, the line {wide:.4} wide");
        assert!(least >= wide - slack(span) && most <= wide + slack(span), "{span}: {least} to {most}, not {wide}");
    }
    // turned: each row of target pixels crosses the line once, slanting
    let size = (64u32, 64u32);
    for (span, degrees) in [(4.0f32, 20.0f32), (4.0, 45.0), (2.5, 33.0), (3.0, 30.0), (1.6, 45.0)] {
        let turned = View::centred(Vec2::new(middle + 0.3, middle), 1.0 / span, degrees.to_radians(), size).unwrap();
        let px = shown_zoomed(&gpu, side, layer.clone(), size, &[turned]).remove(0);
        let inks: Vec<f32> = (8..size.1 - 8).map(|y| ink_along(&px, size.0, y)).collect();
        let (least, most) = inks.iter().fold((f32::MAX, f32::MIN), |(l, m), &i| (l.min(i), m.max(i)));
        let wide = 1.0 / span / degrees.to_radians().cos();
        println!("{span} turned {degrees}°: ink along it {least:.4} to {most:.4}, the line {wide:.4} across");
        let off = (most - wide).max(wide - least);
        assert!(off <= wide * 0.1 + slack(span) * 2.0, "{span} turned {degrees}°: {least} to {most}, not {wide}");
    }
}

/// Zoomed further out than 4 canvas pixels a target pixel, 16 taps can't take in every canvas
/// pixel under a target pixel, and a thin line's ink beats as it moves: but by no more than a grid
/// of 4 by 4 taps along the target pixels' sides shows it (worked out here for the same views), or
/// than a twentieth of its true width where the exact average is blended into that (4 to 4.1).
#[test]
fn zoomed_far_out_a_thin_line_shows_no_worse_than_a_grid_of_taps() {
    let Some(gpu) = gpu() else { return };
    let _check = NoErrors(&gpu);
    let side = 512u32;
    let layer = line_down_the_middle(side);
    let middle = side as f32 / 2.0;
    let size = (48u32, 48u32);
    // the line's darkness a tap at canvas point `p` reads: canvas pixels' middles in proportion
    // (the line fills column side / 2, top to bottom)
    let column = (side / 2) as f32 + 0.5;
    let tap = |p: Vec2| (1.0 - (p.x - column).abs()).max(0.0);
    let cases = [(4.05f32, 0.0f32), (4.05, 20.0), (5.5, 0.0), (5.5, 20.0), (5.5, 45.0), (8.0, 0.0), (8.0, 30.0)];
    for (span, degrees) in cases.into_iter().chain([(12.0, 0.0), (12.0, 45.0)]) {
        let wide = 1.0 / span / degrees.to_radians().cos();
        // the worst either is off the line's true width, across 8 places a target pixel apart
        let (mut ours, mut grid) = (0.0f32, 0.0f32);
        let views: Vec<View> = (0..8)
            .map(|p| {
                let at = Vec2::new(middle + p as f32 / 8.0 * span, middle);
                View::centred(at, 1.0 / span, degrees.to_radians(), size).unwrap()
            })
            .collect();
        let shots = shown_zoomed(&gpu, side, layer.clone(), size, &views);
        for (view, px) in views.iter().zip(&shots) {
            let to_canvas = view.to_screen().inverse().unwrap();
            let on_canvas = |x: f32, y: f32| to_canvas.apply(Vec2::new(x, y));
            for y in 12..size.1 - 12 {
                let read: f32 = (0..size.0)
                    .map(|x| {
                        let (x, y) = (x as f32 + 0.5, y as f32 + 0.5);
                        let at = on_canvas(x, y);
                        let across = on_canvas(x + 1.0, y) - at;
                        let down = on_canvas(x, y + 1.0) - at;
                        let taps = (0..16).map(|k| {
                            let (i, j) = ((k % 4) as f32 - 1.5, (k / 4) as f32 - 1.5);
                            tap(at + across * (i / 4.0) + down * (j / 4.0))
                        });
                        taps.sum::<f32>() / 16.0
                    })
                    .sum();
                ours = ours.max((ink_along(px, size.0, y) - wide).abs());
                grid = grid.max((read - wide).abs());
            }
        }
        println!("{span} turned {degrees}°: ink off by {ours:.4} at most, a grid's by {grid:.4}, the line {wide:.4}");
        // a level for each target pixel the line touches, and two more
        let slack = (4.0 + wide.ceil()) / 255.0;
        assert!(ours <= grid.max(wide * 0.05) + slack, "{span} turned {degrees}°: {ours} off, a grid {grid}");
    }
}

/// Zooming out, nothing jumps: just under and just over the spans where the average starts (1
/// canvas pixel a target pixel), where it takes another tap (2, 3, 4), where it blends into a grid
/// of taps and where the grid alone takes over (4, 4.1), and where a grid of taps went from 2 by 2
/// to 4 by 4 (2.5), the view shows the same, to a level or three (the view itself moves a 300th
/// of a pixel at its sides, and a tap's weights are kept to 256ths). Further out the grid's taps
/// follow the view as it zooms, and noise a pixel apart moves with them, but nothing switches.
#[test]
fn zooming_out_the_canvas_changes_only_as_smoothly_as_the_view() {
    let Some(gpu) = gpu() else { return };
    let _check = NoErrors(&gpu);
    let side = 512u32;
    // opaque greys at random, each pixel its own
    let mut seed = 0x2545_f491_u32;
    let layer: Vec<u8> = (0..side * side)
        .flat_map(|_| {
            seed ^= seed << 13;
            seed ^= seed >> 17;
            seed ^= seed << 5;
            let v = (seed >> 24) as u8;
            [v, v, v, 255]
        })
        .collect();
    let size = (64u32, 64u32);
    let centre = Vec2::new(256.37, 255.71);
    let mut views = Vec::new();
    let spans = [1.001f32, 2.0, 2.5, 3.0, 4.0, 4.1];
    for span in spans {
        for by in [0.9999f32, 1.0001] {
            views.push(View::centred(centre, 1.0 / (span * by), 0.0, size).unwrap());
        }
    }
    let shots = shown_zoomed(&gpu, side, layer, size, &views);
    let jumps: Vec<(f32, u8)> = spans
        .iter()
        .zip(shots.chunks(2))
        .map(|(&span, pair)| {
            let most = pair[0].chunks(4).zip(pair[1].chunks(4)).map(|(a, b)| a[0].abs_diff(b[0])).max().unwrap();
            println!("across {span} canvas pixels a target pixel: {most} levels at most");
            (span, most)
        })
        .collect();
    assert!(jumps.iter().all(|&(_, most)| most <= 3), "{jumps:?}");
}

/// What the canvas costs a frame on a tablet's screen (2560 by 1600) zoomed out, a 4096 pixel
/// square canvas of noise: at 100% (one tap a pixel, the whole screen), then further out, waiting
/// for the GPU each time. A target pixel takes 16 taps at most (32 while the exact average blends
/// into a grid of taps, from 4 to 4.1 canvas pixels a target pixel), however far out and however
/// large the canvas; past 100% each frame costs at most 4 ms more than at 100% (the blend's sliver
/// is printed, not held to that). Run with `--ignored --nocapture`.
#[test]
#[ignore]
fn zoomed_out_cost() {
    let Some(gpu) = gpu() else { return };
    let (w, h) = (2560u32, 1600u32);
    let side = 4096u32;
    let mut doc = Document::new(side, side);
    let mut canvas = Canvas::new(&gpu, &doc).unwrap();
    let mut seed = 0x9e37_79b9_u32;
    let layer: Vec<u8> = (0..side * side)
        .flat_map(|_| {
            seed ^= seed << 13;
            seed ^= seed >> 17;
            seed ^= seed << 5;
            let v = (seed >> 24) as u8;
            [v, v, v, 255]
        })
        .collect();
    canvas.put_layer(doc.current(), layer);
    let format = wgpu::TextureFormat::Rgba8Unorm;
    let target = gpu.device.create_texture(&wgpu::TextureDescriptor {
        label: Some("zoomed out cost"),
        size: wgpu::Extent3d { width: w, height: h, depth_or_array_layers: 1 },
        mip_level_count: 1,
        sample_count: 1,
        dimension: wgpu::TextureDimension::D2,
        format,
        usage: wgpu::TextureUsages::RENDER_ATTACHMENT | wgpu::TextureUsages::COPY_SRC,
        view_formats: &[],
    });
    let view = target.create_view(&Default::default());
    let centre = Vec2::new(side as f32 / 2.0, side as f32 / 2.0);
    let mut frames = |span: f32| {
        let to_screen = View::centred(centre, 1.0 / span, 0.0, (w, h)).unwrap().to_screen();
        let mut each: Vec<f64> = (0..120)
            .map(|_| {
                let t = std::time::Instant::now();
                canvas.render(
                    &gpu,
                    &mut doc,
                    Some(Target {
                        view: &view,
                        format,
                        size: (w, h),
                        to_screen,
                        surround: [0.15, 0.15, 0.15],
                        grid: None,
                        selection: None,
                        backdrop: None,
                        convert: None,
                        lut: None,
                        crisp_from: f32::INFINITY,
                        look: None,
                        traced: false,
                    }),
                );
                gpu.flush();
                t.elapsed().as_secs_f64() * 1000.0
            })
            .collect();
        each.drain(..20);
        each.sort_by(f64::total_cmp);
        (each[each.len() / 2], each[each.len() * 9 / 10])
    };
    frames(1.0);
    let mut over = Vec::new();
    for round in 0..2 {
        let (whole, whole_90) = frames(1.0);
        println!("round {round}: 100% {whole:.3} ms (90% {whole_90:.3})");
        for span in [1.1f32, 1.6, 2.56, 4.0, 4.05, 4.25, 8.0, 15.0, 30.0] {
            let (ms, ms_90) = frames(span);
            println!("round {round}: {:.1}% {ms:.3} ms (90% {ms_90:.3}), {:+.3} ms", 100.0 / span, ms - whole);
            let blending = span > 4.0 && span < 4.1;
            if round == 1 && ms - whole > 4.0 && !blending {
                over.push((span, ms, whole));
            }
        }
    }
    // (each printed before any fails)
    assert!(over.is_empty(), "more than 4 ms over 100% (span, ms, ms at 100%): {over:?}");
}

#[test]
fn the_surround_grid_is_fixed_to_the_target() {
    let Some(gpu) = gpu() else { return };
    let _check = NoErrors(&gpu);
    let mut doc = Document::new(10, 10);
    let mut canvas = Canvas::new(&gpu, &doc).unwrap();
    let format = wgpu::TextureFormat::Rgba8Unorm;
    let target = gpu.device.create_texture(&wgpu::TextureDescriptor {
        label: None,
        size: wgpu::Extent3d { width: 100, height: 100, depth_or_array_layers: 1 },
        mip_level_count: 1,
        sample_count: 1,
        dimension: wgpu::TextureDimension::D2,
        format,
        usage: wgpu::TextureUsages::RENDER_ATTACHMENT | wgpu::TextureUsages::COPY_SRC,
        view_formats: &[],
    });
    let view = target.create_view(&Default::default());
    // a tiny canvas in the top-left corner, the rest surround with a line every 20 px from y = 10
    let to_screen = View::fit((10, 10), (10, 10)).to_screen();
    let grid = SurroundGrid {
        spacing: 20.0,
        origin: [0.0, 10.0],
        top: 10.0,
        width: 2.0,
        color: [1.0, 0.0, 0.0],
        picture: None,
        border: None,
    };
    canvas.render(
        &gpu,
        &mut doc,
        Some(Target {
            view: &view,
            format,
            size: (100, 100),
            to_screen,
            surround: [0.2, 0.2, 0.2],
            grid: Some(grid),
            selection: None,
            backdrop: None,
            convert: None,
            lut: None,
            crisp_from: f32::INFINITY,
            look: None,
            traced: false,
        }),
    );
    let px = read(&gpu, &target, 100, 100);
    assert_eq!(pixel(&px, 100, 40, 30), [255, 0, 0, 255], "on a line across and down");
    assert_eq!(pixel(&px, 100, 39, 55), [255, 0, 0, 255], "on a line down, the pixel left of it");
    assert_eq!(pixel(&px, 100, 50, 45), [51, 51, 51, 255], "between lines");
    assert_eq!(pixel(&px, 100, 50, 5), [51, 51, 51, 255], "above the origin");
    assert_eq!(pixel(&px, 100, 5, 5), [255, 255, 255, 255], "the canvas covers the grid");
    // a line wider than its pixels smooths into the ones beside it
    let grid = SurroundGrid {
        spacing: 20.0,
        origin: [41.0, 0.0],
        top: 0.0,
        width: 8.0 / 3.0,
        color: [1.0, 0.0, 0.0],
        picture: None,
        border: None,
    };
    canvas.render(
        &gpu,
        &mut doc,
        Some(Target {
            view: &view,
            format,
            size: (100, 100),
            to_screen,
            surround: [0.2, 0.2, 0.2],
            grid: Some(grid),
            selection: None,
            backdrop: None,
            convert: None,
            lut: None,
            crisp_from: f32::INFINITY,
            look: None,
            traced: false,
        }),
    );
    let px = read(&gpu, &target, 100, 100);
    assert_eq!(pixel(&px, 100, 40, 50), [255, 0, 0, 255]);
    assert_eq!(pixel(&px, 100, 41, 50), [255, 0, 0, 255]);
    for x in [39, 42] {
        let side = pixel(&px, 100, x, 50);
        // a third of the way from the surround (51) to the line
        assert!((side[0] as i32 - 119).abs() <= 2 && (side[1] as i32 - 34).abs() <= 2, "{x}: {side:?}");
    }
    assert_eq!(pixel(&px, 100, 43, 50), [51, 51, 51, 255]);
}

/// A canvas whose background is hidden shows the surround through it: a line round it, just
/// outside its edge, shows where it ends (#421), as wide as asked, its corners square, smoothed
/// where the edge falls between pixels; the canvas itself isn't touched, and without the line
/// nothing is drawn there.
#[test]
fn a_line_round_the_canvas_shows_just_outside_its_edge() {
    use procraft_engine::geom::Affine;
    let Some(gpu) = gpu() else { return };
    let _check = NoErrors(&gpu);
    let mut doc = Document::new(10, 10);
    doc.background_visible = false;
    let mut canvas = Canvas::new(&gpu, &doc).unwrap();
    let format = wgpu::TextureFormat::Rgba8Unorm;
    let target = gpu.device.create_texture(&wgpu::TextureDescriptor {
        label: None,
        size: wgpu::Extent3d { width: 100, height: 100, depth_or_array_layers: 1 },
        mip_level_count: 1,
        sample_count: 1,
        dimension: wgpu::TextureDimension::D2,
        format,
        usage: wgpu::TextureUsages::RENDER_ATTACHMENT | wgpu::TextureUsages::COPY_SRC,
        view_formats: &[],
    });
    let view = target.create_view(&Default::default());
    // the canvas 40 pixels square from (30, 30) (from `left` across), no grid lines anywhere
    let mut draw = |left: f32, border: Option<procraft_gpu::CanvasBorder>| {
        let to_screen = Affine { a: 4.0, b: 0.0, c: 0.0, d: 4.0, e: left, f: 30.0 };
        let grid =
            SurroundGrid { spacing: 1000.0, origin: [500.0, 500.0], width: 0.0, border, ..SurroundGrid::default() };
        canvas.render(
            &gpu,
            &mut doc,
            Some(Target {
                view: &view,
                format,
                size: (100, 100),
                to_screen,
                surround: [0.2, 0.2, 0.2],
                grid: Some(grid),
                selection: None,
                backdrop: None,
                convert: None,
                lut: None,
                crisp_from: f32::INFINITY,
                look: None,
                traced: false,
            }),
        );
        read(&gpu, &target, 100, 100)
    };
    let red = Some(procraft_gpu::CanvasBorder { color: [1.0, 0.0, 0.0], width: 2.0 });
    let px = draw(30.0, red);
    let surround = [51, 51, 51, 255];
    // two pixels wide outside each side, the canvas inside showing the surround through it
    assert_eq!(pixel(&px, 100, 27, 50), surround);
    assert_eq!(pixel(&px, 100, 28, 50), [255, 0, 0, 255]);
    assert_eq!(pixel(&px, 100, 29, 50), [255, 0, 0, 255]);
    assert_eq!(pixel(&px, 100, 30, 50), surround, "the canvas's own edge");
    assert_eq!(pixel(&px, 100, 50, 50), surround);
    assert_eq!(pixel(&px, 100, 69, 50), surround);
    assert_eq!(pixel(&px, 100, 70, 50), [255, 0, 0, 255]);
    assert_eq!(pixel(&px, 100, 71, 50), [255, 0, 0, 255]);
    assert_eq!(pixel(&px, 100, 72, 50), surround);
    assert_eq!(pixel(&px, 100, 50, 28), [255, 0, 0, 255]);
    assert_eq!(pixel(&px, 100, 50, 71), [255, 0, 0, 255]);
    // square corners
    assert_eq!(pixel(&px, 100, 28, 28), [255, 0, 0, 255]);
    assert_eq!(pixel(&px, 100, 71, 71), [255, 0, 0, 255]);
    // half a pixel along: the edge between pixels, the line smoothed over three of them, as much
    // line in all
    let px = draw(30.5, red);
    let row: Vec<f32> = (26..32).map(|x| (f32::from(pixel(&px, 100, x, 50)[0]) - 51.0) / 204.0).collect();
    let line: f32 = row.iter().sum();
    assert!((line - 2.0).abs() < 0.05, "{row:?}");
    assert!((row[2] - 0.5).abs() < 0.05 && (row[3] - 1.0).abs() < 0.02 && (row[4] - 0.5).abs() < 0.05, "{row:?}");
    // none asked: nothing there
    let px = draw(30.0, None);
    for x in [28, 29, 70, 71] {
        assert_eq!(pixel(&px, 100, x, 50), surround, "{x}");
    }
}

#[test]
fn a_frosted_region_shows_what_is_behind_it_blurred() {
    let Some(gpu) = gpu() else { return };
    let _check = NoErrors(&gpu);
    let mut doc = Document::new(100, 100);
    let mut canvas = Canvas::new(&gpu, &doc).unwrap();
    let format = wgpu::TextureFormat::Rgba8Unorm;
    let target = gpu.device.create_texture(&wgpu::TextureDescriptor {
        label: None,
        size: wgpu::Extent3d { width: 400, height: 100, depth_or_array_layers: 1 },
        mip_level_count: 1,
        sample_count: 1,
        dimension: wgpu::TextureDimension::D2,
        format,
        usage: wgpu::TextureUsages::RENDER_ATTACHMENT | wgpu::TextureUsages::COPY_SRC,
        view_formats: &[],
    });
    let view = target.create_view(&Default::default());
    // the white canvas on the left quarter, the dark surround right of it from x = 100, and a
    // region across that edge
    let to_screen = View::fit((100, 100), (100, 100)).to_screen();
    let regions = [[40.0, 10.0, 300.0, 90.0, 12.0, 1.0]];
    canvas.render(
        &gpu,
        &mut doc,
        Some(Target {
            view: &view,
            format,
            size: (400, 100),
            to_screen,
            surround: [0.0, 0.0, 0.0],
            grid: None,
            selection: None,
            backdrop: Some(Backdrop { regions: &regions, windows: &[], sigma: 24.0, window_sigma: 2.0 }),
            convert: None,
            lut: None,
            crisp_from: f32::INFINITY,
            look: None,
            traced: false,
        }),
    );
    let px = read(&gpu, &target, 400, 100);
    let red = |x: u32, y: u32| pixel(&px, 400, x, y)[0];
    // outside the region: as it was
    assert_eq!(red(20, 50), 255, "canvas left of the region");
    assert_eq!(red(350, 50), 0, "surround right of the region");
    assert_eq!(red(70, 5), 255, "canvas above the region");
    // inside: the edge spread out, falling from white to dark across it
    let (a, b, c, d) = (red(50, 50), red(90, 50), red(110, 50), red(150, 50));
    assert!(a > b && b > c && c > d, "{a} {b} {c} {d}");
    assert!((150..250).contains(&b) && (5..105).contains(&c), "{b} {c}");
    assert!(red(250, 50) < 3 && a > 240, "far from the edge: {}", red(250, 50));
    // the rounded corner leaves the canvas as it was
    assert_eq!(red(41, 11), 255);
}

/// The glass's blurred scene is drawn again only when what it shows could have changed: kept
/// while the canvas stays put and changes only far from the glass, drawn again when the view
/// moves or the canvas changes near it, and then as a canvas that never kept one shows it.
#[test]
fn the_glass_is_blurred_again_only_when_what_it_shows_changes() {
    let Some(gpu) = gpu() else { return };
    let _check = NoErrors(&gpu);
    let format = wgpu::TextureFormat::Rgba8Unorm;
    let (w, h) = (400u32, 100u32);
    let make_target = || {
        gpu.device.create_texture(&wgpu::TextureDescriptor {
            label: Some("glass kept"),
            size: wgpu::Extent3d { width: w, height: h, depth_or_array_layers: 1 },
            mip_level_count: 1,
            sample_count: 1,
            dimension: wgpu::TextureDimension::D2,
            format,
            usage: wgpu::TextureUsages::RENDER_ATTACHMENT | wgpu::TextureUsages::COPY_SRC,
            view_formats: &[],
        })
    };
    let target = make_target();
    let view = target.create_view(&Default::default());
    // a 300 square canvas a pixel to a pixel at the left of the window; the glass over its top
    // right corner (x 250 to 300, y 0 to 30) and the surround past it
    let regions = [[250.0, 0.0, 390.0, 30.0, 8.0, 1.0]];
    let backdrop = Some(Backdrop { regions: &regions, windows: &[], sigma: 24.0, window_sigma: 2.0 });
    let fitted = View::centred(Vec2::new(150.0, 150.0), 1.0, 0.0, (300, 300)).unwrap().to_screen();
    let show = |canvas: &mut Canvas, doc: &mut Document, view: &wgpu::TextureView, to_screen| {
        canvas.render(
            &gpu,
            doc,
            Some(Target {
                view,
                format,
                size: (w, h),
                to_screen,
                surround: [0.0, 0.0, 0.0],
                grid: None,
                selection: None,
                backdrop,
                convert: None,
                lut: None,
                crisp_from: f32::INFINITY,
                look: None,
                traced: false,
            }),
        );
    };
    let mut doc = Document::new(300, 300);
    let mut canvas = Canvas::new(&gpu, &doc).unwrap();
    show(&mut canvas, &mut doc, &view, fitted);
    assert_eq!(canvas.frosts(), 1);
    // nothing changed: kept
    show(&mut canvas, &mut doc, &view, fitted);
    assert_eq!(canvas.frosts(), 1);
    // a stroke at the bottom left, far from the glass: the canvas drawn again, the glass kept
    let layer = doc.current();
    canvas.begin_stroke(layer, style(StrokeTool::Paint, 1.0));
    canvas.add_stamps(&[dot(Vec2::new(40.0, 260.0), 10.0)]);
    let composites = canvas.composites();
    show(&mut canvas, &mut doc, &view, fitted);
    canvas.end_stroke();
    show(&mut canvas, &mut doc, &view, fitted);
    assert!(canvas.composites() > composites);
    assert_eq!(canvas.frosts(), 1, "a change far from the glass");
    // one under it: blurred again
    canvas.begin_stroke(layer, style(StrokeTool::Paint, 1.0));
    canvas.add_stamps(&[dot(Vec2::new(280.0, 20.0), 10.0)]);
    show(&mut canvas, &mut doc, &view, fitted);
    canvas.end_stroke();
    show(&mut canvas, &mut doc, &view, fitted);
    let after = canvas.frosts();
    assert!(after > 1, "a change under the glass");
    // the view moved: blurred again
    let moved = View::centred(Vec2::new(152.0, 150.0), 1.0, 0.0, (300, 300)).unwrap().to_screen();
    show(&mut canvas, &mut doc, &view, moved);
    assert_eq!(canvas.frosts(), after + 1);
    show(&mut canvas, &mut doc, &view, fitted);
    assert_eq!(canvas.frosts(), after + 2);
    // another far away, kept: what shows is as a canvas that drew its glass afresh shows it
    canvas.begin_stroke(layer, style(StrokeTool::Paint, 1.0));
    canvas.add_stamps(&[dot(Vec2::new(60.0, 240.0), 10.0)]);
    canvas.end_stroke();
    show(&mut canvas, &mut doc, &view, fitted);
    assert_eq!(canvas.frosts(), after + 2);
    let kept = read(&gpu, &target, w, h);
    let fresh_target = make_target();
    let fresh_view = fresh_target.create_view(&Default::default());
    let mut fresh = Canvas::new(&gpu, &doc).unwrap();
    for (at, r) in [(Vec2::new(40.0, 260.0), 10.0), (Vec2::new(280.0, 20.0), 10.0), (Vec2::new(60.0, 240.0), 10.0)] {
        fresh.begin_stroke(layer, style(StrokeTool::Paint, 1.0));
        fresh.add_stamps(&[dot(at, r)]);
        fresh.end_stroke();
    }
    show(&mut fresh, &mut doc, &fresh_view, fitted);
    let drawn = read(&gpu, &fresh_target, w, h);
    assert_eq!(kept, drawn);
    // and the glass shows the stroke under it, blurred: darker than the white canvas there
    assert!(pixel(&kept, w, 280, 20)[0] < 250, "{:?}", pixel(&kept, w, 280, 20));
}

/// A canvas with a hard edge at x = 100 shown in a 400 x 100 target, under `backdrop`.
fn frosted_edge(gpu: &Gpu, regions: &[[f32; 6]], windows: &[[f32; 6]]) -> Vec<u8> {
    let mut doc = Document::new(100, 100);
    doc.background = [1.0, 1.0, 1.0];
    let mut canvas = Canvas::new(gpu, &doc).unwrap();
    let format = wgpu::TextureFormat::Rgba8Unorm;
    let target = gpu.device.create_texture(&wgpu::TextureDescriptor {
        label: Some("glass target"),
        size: wgpu::Extent3d { width: 400, height: 100, depth_or_array_layers: 1 },
        mip_level_count: 1,
        sample_count: 1,
        dimension: wgpu::TextureDimension::D2,
        format,
        usage: wgpu::TextureUsages::RENDER_ATTACHMENT | wgpu::TextureUsages::COPY_SRC,
        view_formats: &[],
    });
    let view = target.create_view(&Default::default());
    canvas.render(
        gpu,
        &mut doc,
        Some(Target {
            view: &view,
            format,
            size: (400, 100),
            to_screen: View::fit((100, 100), (100, 100)).to_screen(),
            surround: [0.0, 0.0, 0.0],
            grid: None,
            selection: None,
            backdrop: Some(Backdrop { regions, windows, sigma: 24.0, window_sigma: 2.0 }),
            convert: None,
            lut: None,
            crisp_from: f32::INFINITY,
            look: None,
            traced: false,
        }),
    );
    read(gpu, &target, 400, 100)
}

#[test]
fn a_window_in_the_glass_only_softens_what_is_behind() {
    let Some(gpu) = gpu() else { return };
    let _check = NoErrors(&gpu);
    // frost across the edge, and a window in it lower down
    let frost = [[40.0, 0.0, 300.0, 100.0, 0.0, 1.0]];
    let window = [[40.0, 50.0, 300.0, 100.0, 0.0, 1.0]];
    let px = frosted_edge(&gpu, &frost, &window);
    let red = |x: u32, y: u32| pixel(&px, 400, x, y)[0];
    // the frost spreads the edge far; through the window it stays near the edge
    assert!((30..240).contains(&red(120, 20)), "frost 20 past the edge: {}", red(120, 20));
    assert!(red(120, 75) < 10, "window 20 past the edge: {}", red(120, 75));
    assert!(red(80, 75) > 245, "window 20 short of the edge: {}", red(80, 75));
    // softened all the same: a pixel beside the edge is neither
    assert!((20..235).contains(&red(99, 75)), "at the edge: {}", red(99, 75));
    // a window with no frost anywhere still draws
    let alone = frosted_edge(&gpu, &[], &window);
    assert!((20..235).contains(&pixel(&alone, 400, 99, 75)[0]));
    assert_eq!(pixel(&alone, 400, 99, 25)[0], 255, "above the window: as it was");
}

/// The white canvas on black with its left edge at x = 200 of a 400 x 200 target, frost over the
/// target's left quarter and a window across the edge, as a screen of `density` pixels a point
/// has them (the frost blurred 23.5 points, the window `window_pt`); row 100 across the window
/// (x 150 to 250), and where it rises from 10% to 90% of white (target pixels, between pixels).
fn edge_through_a_window(gpu: &Gpu, density: f32, window_pt: f32) -> (Vec<u8>, f32, f32) {
    let mut doc = Document::new(100, 100);
    doc.background = [1.0, 1.0, 1.0];
    let mut canvas = Canvas::new(gpu, &doc).unwrap();
    let format = wgpu::TextureFormat::Rgba8Unorm;
    let target = gpu.device.create_texture(&wgpu::TextureDescriptor {
        label: Some("thin glass"),
        size: wgpu::Extent3d { width: 400, height: 200, depth_or_array_layers: 1 },
        mip_level_count: 1,
        sample_count: 1,
        dimension: wgpu::TextureDimension::D2,
        format,
        usage: wgpu::TextureUsages::RENDER_ATTACHMENT | wgpu::TextureUsages::COPY_SRC,
        view_formats: &[],
    });
    let view = target.create_view(&Default::default());
    let regions = [[0.0, 0.0, 100.0, 200.0, 0.0, 1.0]];
    let windows = [[150.0, 40.0, 250.0, 160.0, 0.0, 1.0]];
    canvas.render(
        gpu,
        &mut doc,
        Some(Target {
            view: &view,
            format,
            size: (400, 200),
            to_screen: procraft_engine::geom::Affine { a: 2.0, b: 0.0, c: 0.0, d: 2.0, e: 200.0, f: 0.0 },
            surround: [0.0, 0.0, 0.0],
            grid: None,
            selection: None,
            backdrop: Some(Backdrop {
                regions: &regions,
                windows: &windows,
                sigma: 23.5 * density,
                window_sigma: window_pt * density,
            }),
            convert: None,
            lut: None,
            crisp_from: f32::INFINITY,
            look: None,
            traced: false,
        }),
    );
    let px = read(gpu, &target, 400, 200);
    let row: Vec<u8> = (150..250).map(|x| pixel(&px, 400, x, 100)[0]).collect();
    // where the row first reaches `v`, between the pixels either side
    let reaches = |v: f32| {
        let i = row.iter().position(|&p| f32::from(p) >= v).unwrap();
        let (a, b) = (f32::from(row[i.saturating_sub(1)]), f32::from(row[i]));
        150.0 + i as f32 - if b > a { (b - v) / (b - a) } else { 0.0 }
    };
    (row.clone(), reaches(0.1 * 255.0), reaches(0.9 * 255.0))
}

#[test]
fn the_slider_tracks_thin_glass_softens_an_edge_by_its_own_blur_at_every_density() {
    let Some(gpu) = gpu() else { return };
    let _check = NoErrors(&gpu);
    // a Gaussian of sigma s takes an edge from 10% to 90% over 2.563 s
    for density in [1.0, 1.5, 2.0, 2.625, 3.0] {
        let sigma = 1.9 * density;
        let (row, x10, x90) = edge_through_a_window(&gpu, density, 1.9);
        let width = x90 - x10;
        // as the window's blur has it (and the canvas's own smoothed edge, about a pixel)
        let (least, most) = (0.7 * 2.563 * sigma, 1.25 * 2.563 * sigma + 1.5);
        // the panels' small scene spread over a texel, as the window showed it before (and still
        // does over a model)
        let (_, c10, c90) = edge_through_a_window(&gpu, density, 0.0);
        println!(
            "density {density}: 10-90% over {width:.2} px (sigma {sigma:.2}: {:.2}); over the panels' scene {:.2}",
            2.563 * sigma,
            c90 - c10
        );
        assert!((least..=most).contains(&width), "density {density}: {width:.2} px, not {least:.2}..{most:.2}");
        assert!(width < c90 - c10, "density {density}: no sharper than the panels' scene");
        // centred on the edge, at x 200 (pixel 199's middle is 199.5)
        assert!(((x10 + x90) / 2.0 - 200.0).abs() < 1.0, "density {density}: {x10} {x90}");
        // rising all the way, black to white, with no steps back
        assert!(row.windows(2).all(|w| u16::from(w[1]) + 1 >= u16::from(w[0])), "density {density}: {row:?}");
        assert_eq!((row[0], row[99]), (0, 255), "density {density}");
    }
}

#[test]
fn a_window_in_the_glass_shows_a_slanted_edge_without_steps() {
    let Some(gpu) = gpu() else { return };
    let _check = NoErrors(&gpu);
    // the white canvas turned 30 degrees on black, its edge running down through a window; the
    // frost's 24 px blur draws the scene four times smaller, whose texels would show as steps
    let mut doc = Document::new(100, 100);
    doc.background = [1.0, 1.0, 1.0];
    let mut canvas = Canvas::new(&gpu, &doc).unwrap();
    let format = wgpu::TextureFormat::Rgba8Unorm;
    let target = gpu.device.create_texture(&wgpu::TextureDescriptor {
        label: Some("slanted glass"),
        size: wgpu::Extent3d { width: 400, height: 200, depth_or_array_layers: 1 },
        mip_level_count: 1,
        sample_count: 1,
        dimension: wgpu::TextureDimension::D2,
        format,
        usage: wgpu::TextureUsages::RENDER_ATTACHMENT | wgpu::TextureUsages::COPY_SRC,
        view_formats: &[],
    });
    let view = target.create_view(&Default::default());
    let turned =
        View::centred(procraft_engine::geom::Vec2::new(50.0, 50.0), 1.6, 30f32.to_radians(), (400, 200)).unwrap();
    let window = [[0.0, 0.0, 400.0, 200.0, 0.0, 1.0]];
    canvas.render(
        &gpu,
        &mut doc,
        Some(Target {
            view: &view,
            format,
            size: (400, 200),
            to_screen: turned.to_screen(),
            surround: [0.0, 0.0, 0.0],
            grid: None,
            selection: None,
            backdrop: Some(Backdrop { regions: &[], windows: &window, sigma: 24.0, window_sigma: 2.0 }),
            convert: None,
            lut: None,
            crisp_from: f32::INFINITY,
            look: None,
            traced: false,
        }),
    );
    let px = read(&gpu, &target, 400, 200);
    // where each row first turns light, going in from the left: along a straight edge it moves
    // a little each row, never in jumps of a texel's size
    let crossing = |y: u32| (0..400u32).find(|&x| pixel(&px, 400, x, y)[0] >= 128);
    let rows: Vec<u32> = (60..140).filter_map(crossing).collect();
    assert!(rows.len() > 70, "the edge crosses the rows looked at");
    let jumps: Vec<u32> = rows.windows(2).map(|w| w[0].abs_diff(w[1])).collect();
    let most = jumps.iter().copied().max().unwrap_or(0);
    assert!(most <= 2, "the edge jumps {most} px between rows: {jumps:?}");
}

/// The white 100 square canvas shown on black in a 400 x 200 target through `view`, read back.
fn shown_on_black(gpu: &Gpu, view: &View) -> Vec<u8> {
    let mut doc = Document::new(100, 100);
    doc.background = [1.0, 1.0, 1.0];
    let mut canvas = Canvas::new(gpu, &doc).unwrap();
    let format = wgpu::TextureFormat::Rgba8Unorm;
    let target = gpu.device.create_texture(&wgpu::TextureDescriptor {
        label: Some("canvas edge"),
        size: wgpu::Extent3d { width: 400, height: 200, depth_or_array_layers: 1 },
        mip_level_count: 1,
        sample_count: 1,
        dimension: wgpu::TextureDimension::D2,
        format,
        usage: wgpu::TextureUsages::RENDER_ATTACHMENT | wgpu::TextureUsages::COPY_SRC,
        view_formats: &[],
    });
    let target_view = target.create_view(&Default::default());
    canvas.render(
        gpu,
        &mut doc,
        Some(Target {
            view: &target_view,
            format,
            size: (400, 200),
            to_screen: view.to_screen(),
            surround: [0.0, 0.0, 0.0],
            grid: None,
            selection: None,
            backdrop: None,
            convert: None,
            lut: None,
            crisp_from: f32::INFINITY,
            look: None,
            traced: false,
        }),
    );
    read(gpu, &target, 400, 200)
}

#[test]
fn a_turned_canvas_s_sides_are_smooth_and_an_upright_one_s_stay_sharp() {
    let Some(gpu) = gpu() else { return };
    let _check = NoErrors(&gpu);
    // turned 30 degrees: along each row its left side crosses, a pixel there is partly covered
    // (drawn all or nothing before: steps along the side)
    let turned =
        View::centred(procraft_engine::geom::Vec2::new(50.0, 50.0), 1.6, 30f32.to_radians(), (400, 200)).unwrap();
    let px = shown_on_black(&gpu, &turned);
    let red = |x: u32, y: u32| pixel(&px, 400, x, y)[0];
    let mut rows = 0;
    for y in 60..120 {
        let Some(x) = (0..400u32).find(|&x| red(x, y) > 0) else { continue };
        rows += 1;
        assert!(red(x, y) < 250, "row {y}: the first lit pixel ({x}) is all canvas: {}", red(x, y));
        // and past it, the canvas whole
        assert_eq!(red(x + 3, y), 255, "row {y}");
    }
    assert_eq!(rows, 60, "the side crosses every row looked at");
    // a pixel well outside is untouched, one well inside all canvas
    assert_eq!(red(200, 100), 255);
    assert_eq!(red(5, 5), 0);
    // upright, a whole pixel to a canvas pixel, on whole pixels: as sharp as ever
    let upright = View::centred(procraft_engine::geom::Vec2::new(50.0, 50.0), 1.0, 0.0, (400, 200)).unwrap();
    let px = shown_on_black(&gpu, &upright);
    assert!(px.chunks(4).all(|p| p[0] == 0 || p[0] == 255), "an upright canvas's edge stays hard");
    assert_eq!(pixel(&px, 400, 150, 50)[0], 255);
    assert_eq!(pixel(&px, 400, 249, 149)[0], 255);
    assert_eq!(pixel(&px, 400, 250, 150)[0], 0);
    assert_eq!(pixel(&px, 400, 149, 49)[0], 0);
}

/// A turned canvas, its edge worked out from the view as it is drawn (not by the shader's
/// derivatives, which a PowerVR B-Series' Vulkan drew nothing of the canvas with), covers as many
/// target pixels as its area at the zoom, at every turn: the white 100 square at 1.2, 14400
/// pixels (170 across its diagonal, within the 200 high target); within 0.2% (a wrong pixel size along the edge, the edge smoothed over a canvas pixel
/// in place of a target pixel, say, is 10 or more times that), and its middle all canvas.
#[test]
fn a_turned_canvas_covers_its_area_in_target_pixels_with_its_edge_smoothed_from_the_view() {
    let Some(gpu) = gpu() else { return };
    let _check = NoErrors(&gpu);
    let area = 100.0 * 100.0 * 1.2f64 * 1.2;
    for degrees in [0.0f32, 7.0, 30.0, 45.0, 90.0, 133.0] {
        let view =
            View::centred(procraft_engine::geom::Vec2::new(50.0, 50.0), 1.2, degrees.to_radians(), (400, 200)).unwrap();
        let px = shown_on_black(&gpu, &view);
        let covered: f64 = px.chunks(4).map(|p| f64::from(p[0]) / 255.0).sum();
        let off = (covered / area - 1.0).abs();
        println!("turned {degrees}°: {covered:.1} target pixels covered against {area:.1} ({:.3}% off)", off * 100.0);
        assert!(off < 0.002, "turned {degrees}°: {covered:.1} pixels covered against {area:.1}");
        assert_eq!(pixel(&px, 400, 200, 100)[0], 255, "turned {degrees}°: the middle");
    }
}

/// What the glass over the bars costs a frame: the canvas shown with and without it, at the
/// tablet's size, waiting for the GPU each time. Run with `--ignored --nocapture`.
#[test]
#[ignore]
fn glass_cost() {
    let Some(gpu) = gpu() else { return };
    let (w, h) = (2560u32, 1600u32);
    let mut doc = Document::new(2732, 2048);
    doc.background = [0.8, 0.7, 0.6];
    let mut canvas = Canvas::new(&gpu, &doc).unwrap();
    let format = wgpu::TextureFormat::Rgba8Unorm;
    let target = gpu.device.create_texture(&wgpu::TextureDescriptor {
        label: Some("glass cost"),
        size: wgpu::Extent3d { width: w, height: h, depth_or_array_layers: 1 },
        mip_level_count: 1,
        sample_count: 1,
        dimension: wgpu::TextureDimension::D2,
        format,
        usage: wgpu::TextureUsages::RENDER_ATTACHMENT | wgpu::TextureUsages::COPY_SRC,
        view_formats: &[],
    });
    let view = target.create_view(&Default::default());
    let to_screen = View::fit((2732, 2048), (w, h)).to_screen();
    // the top bar and the side bar, 2 pixels a point, and its two tracks
    let regions = [[0.0, 0.0, 2560.0, 88.0, 0.0, 1.0], [-40.0, 260.0, 102.0, 1298.0, 40.0, 1.0]];
    let windows = [[10.0, 272.0, 90.0, 612.0, 26.0, 1.0], [10.0, 756.0, 90.0, 1096.0, 26.0, 1.0]];
    let sigma = 47.0;
    let mut frames = |backdrop: Option<Backdrop<'_>>| {
        let mut each: Vec<f64> = (0..240)
            .map(|_| {
                let t = std::time::Instant::now();
                canvas.render(
                    &gpu,
                    &mut doc,
                    Some(Target {
                        view: &view,
                        format,
                        size: (w, h),
                        to_screen,
                        surround: [0.15, 0.15, 0.15],
                        grid: None,
                        selection: None,
                        backdrop,
                        convert: None,
                        lut: None,
                        crisp_from: f32::INFINITY,
                        look: None,
                        traced: false,
                    }),
                );
                gpu.flush();
                t.elapsed().as_secs_f64() * 1000.0
            })
            .collect();
        each.drain(..40);
        each.sort_by(f64::total_cmp);
        (each[each.len() / 2], each[each.len() * 9 / 10])
    };
    let glass = Some(Backdrop { regions: &regions, windows: &windows, sigma, window_sigma: 3.8 });
    for round in 0..3 {
        let (none, none_90) = frames(None);
        let (with, with_90) = frames(glass);
        println!(
            "round {round}: no glass {none:.3} ms (90% {none_90:.3}), glass {with:.3} ms (90% {with_90:.3}), +{:.3} ms",
            with - none
        );
    }
}

#[test]
fn the_canvas_is_shown_in_the_targets_colour_space() {
    let Some(gpu) = gpu() else { return };
    let _check = NoErrors(&gpu);
    let mut doc = Document::new(10, 10);
    doc.background = [1.0, 0.0, 0.0];
    let mut canvas = Canvas::new(&gpu, &doc).unwrap();
    let format = wgpu::TextureFormat::Rgba8Unorm;
    let target = gpu.device.create_texture(&wgpu::TextureDescriptor {
        label: None,
        size: wgpu::Extent3d { width: 10, height: 10, depth_or_array_layers: 1 },
        mip_level_count: 1,
        sample_count: 1,
        dimension: wgpu::TextureDimension::D2,
        format,
        usage: wgpu::TextureUsages::RENDER_ATTACHMENT | wgpu::TextureUsages::COPY_SRC,
        view_formats: &[],
    });
    let view = target.create_view(&Default::default());
    // an sRGB canvas on a Display P3 screen: its red is P3's (234, 51, 35)
    let convert = Some(Profile::Srgb.matrix_to(Profile::DisplayP3));
    canvas.render(
        &gpu,
        &mut doc,
        Some(Target {
            view: &view,
            format,
            size: (10, 10),
            to_screen: View::fit((10, 10), (10, 10)).to_screen(),
            surround: [0.0; 3],
            grid: None,
            selection: None,
            backdrop: None,
            convert,
            lut: None,
            crisp_from: f32::INFINITY,
            look: None,
            traced: false,
        }),
    );
    let px = read(&gpu, &target, 10, 10);
    let [r, g, b, _] = pixel(&px, 10, 5, 5);
    assert!(r.abs_diff(234) <= 1 && g.abs_diff(51) <= 1 && b.abs_diff(35) <= 1, "{r} {g} {b}");
}

#[test]
fn a_colour_table_moves_the_canvas_colours() {
    let Some(gpu) = gpu() else { return };
    let _check = NoErrors(&gpu);
    let mut doc = Document::new(10, 10);
    doc.background = [1.0, 0.25, 0.0];
    let mut canvas = Canvas::new(&gpu, &doc).unwrap();
    let format = wgpu::TextureFormat::Rgba8Unorm;
    let target = gpu.device.create_texture(&wgpu::TextureDescriptor {
        label: None,
        size: wgpu::Extent3d { width: 10, height: 10, depth_or_array_layers: 1 },
        mip_level_count: 1,
        sample_count: 1,
        dimension: wgpu::TextureDimension::D2,
        format,
        usage: wgpu::TextureUsages::RENDER_ATTACHMENT | wgpu::TextureUsages::COPY_SRC,
        view_formats: &[],
    });
    let view = target.create_view(&Default::default());
    // a table turning each colour round (red to green to blue to red) and inverting it
    let grid = 17;
    let mut values = Vec::new();
    for r in 0..grid {
        for g in 0..grid {
            for b in 0..grid {
                let v = |i: usize| 1.0 - i as f32 / (grid - 1) as f32;
                values.extend([v(b), v(r), v(g)]);
            }
        }
    }
    let lut = canvas.display_lut(&gpu, &procraft_engine::cms::Lut { grid, outputs: 3, values });
    canvas.render(
        &gpu,
        &mut doc,
        Some(Target {
            view: &view,
            format,
            size: (10, 10),
            to_screen: View::fit((10, 10), (10, 10)).to_screen(),
            surround: [0.0; 3],
            grid: None,
            selection: None,
            backdrop: None,
            convert: None,
            lut: Some(&lut),
            crisp_from: f32::INFINITY,
            look: None,
            traced: false,
        }),
    );
    let px = read(&gpu, &target, 10, 10);
    let [r, g, b, _] = pixel(&px, 10, 5, 5);
    // (1, 0.25, 0) becomes (1 - 0, 1 - 1, 1 - 0.25)
    assert!(r >= 254 && g <= 1 && b.abs_diff(191) <= 2, "{r} {g} {b}");
}

/// The canvas's display is checked once before it is first shown, with the pipeline the screen
/// draws it with (discord: a moto g56's PowerVR B-Series showed nothing of the canvas, the
/// surround and its grid alone, build after build): here it draws, on each target format, zoomed
/// in or out to each of the display's averages, and through a colour table; and a display made to
/// draw nothing is found blank, which sends a Vulkan run to OpenGL ES (the core's frame loop).
#[test]
fn the_canvas_s_display_is_checked_before_it_is_first_shown() {
    use procraft_gpu::DisplayCheck;
    let Some(gpu) = gpu() else { return };
    let _check = NoErrors(&gpu);
    let side = 64u32;
    let formats = [
        wgpu::TextureFormat::Rgba8Unorm,
        wgpu::TextureFormat::Bgra8Unorm,
        wgpu::TextureFormat::Rgba8UnormSrgb,
        wgpu::TextureFormat::Bgra8UnormSrgb,
    ];
    // the canvas 6400 pixels on a side down to 16, each zoom a pipeline of its own; a table
    let canvases = [16u32, 64, 100, 160, 224, 259, 400];
    let mut checked = 0;
    for format in formats {
        for (k, canvas_side) in canvases.into_iter().enumerate() {
            let table = k == 2;
            let mut doc = Document::new(canvas_side, canvas_side);
            doc.background = [0.9, 0.3, 0.1];
            let mut canvas = Canvas::new(&gpu, &doc).unwrap();
            let lut = table.then(|| {
                let values = (0..8).flat_map(|i| [(i >> 2) & 1, (i >> 1) & 1, i & 1].map(|c| c as f32)).collect();
                canvas.display_lut(&gpu, &procraft_engine::cms::Lut { grid: 2, outputs: 3, values })
            });
            let target = gpu.device.create_texture(&wgpu::TextureDescriptor {
                label: None,
                size: wgpu::Extent3d { width: side, height: side, depth_or_array_layers: 1 },
                mip_level_count: 1,
                sample_count: 1,
                dimension: wgpu::TextureDimension::D2,
                format,
                usage: wgpu::TextureUsages::RENDER_ATTACHMENT | wgpu::TextureUsages::COPY_SRC,
                view_formats: &[],
            });
            let view = target.create_view(&Default::default());
            assert_eq!(canvas.display_check(), None, "checked before it was shown");
            let shown = |canvas: &mut Canvas, doc: &mut Document| {
                canvas.render(
                    &gpu,
                    doc,
                    Some(Target {
                        view: &view,
                        format,
                        size: (side, side),
                        to_screen: View::fit((canvas_side, canvas_side), (side, side)).to_screen(),
                        surround: [0.0; 3],
                        grid: None,
                        selection: None,
                        backdrop: None,
                        convert: None,
                        lut: lut.as_ref(),
                        crisp_from: f32::INFINITY,
                        look: None,
                        traced: false,
                    }),
                );
            };
            shown(&mut canvas, &mut doc);
            assert_eq!(
                canvas.display_check(),
                Some(DisplayCheck::Shows),
                "{format:?}, a canvas {canvas_side} pixels on a side, table {table}"
            );
            assert!(!canvas.display_blank());
            checked += 1;
            // made to draw nothing, as the phone's did: found blank at the next check
            canvas.emulate_blank_display(true);
            assert_eq!(canvas.display_check(), None);
            shown(&mut canvas, &mut doc);
            assert_eq!(canvas.display_check(), Some(DisplayCheck::Blank), "{format:?}, {canvas_side}");
            assert!(canvas.display_blank());
            // and checked once: the frames after it make no other
            canvas.emulate_blank_display(false);
            shown(&mut canvas, &mut doc);
            assert_eq!(canvas.display_check(), Some(DisplayCheck::Shows));
            shown(&mut canvas, &mut doc);
            assert_eq!(canvas.display_check(), Some(DisplayCheck::Shows));
        }
    }
    eprintln!("the display checked on {checked} formats and zooms, on {:?}", gpu.backend());
}

fn read(gpu: &Gpu, texture: &wgpu::Texture, width: u32, height: u32) -> Vec<u8> {
    let padded = (width * 4).div_ceil(256) * 256;
    let buffer = gpu.device.create_buffer(&wgpu::BufferDescriptor {
        label: None,
        size: u64::from(padded * height),
        usage: wgpu::BufferUsages::MAP_READ | wgpu::BufferUsages::COPY_DST,
        mapped_at_creation: false,
    });
    let mut encoder = gpu.device.create_command_encoder(&Default::default());
    encoder.copy_texture_to_buffer(
        texture.as_image_copy(),
        wgpu::TexelCopyBufferInfo {
            buffer: &buffer,
            layout: wgpu::TexelCopyBufferLayout {
                offset: 0,
                bytes_per_row: Some(padded),
                rows_per_image: Some(height),
            },
        },
        wgpu::Extent3d { width, height, depth_or_array_layers: 1 },
    );
    gpu.queue.submit([encoder.finish()]);
    buffer.slice(..).map_async(wgpu::MapMode::Read, |_| {});
    gpu.device.poll(wgpu::PollType::wait_indefinitely()).unwrap();
    let mapped = buffer.slice(..).get_mapped_range().unwrap();
    mapped.chunks(padded as usize).flat_map(|row| row[..(width * 4) as usize].to_vec()).collect()
}

#[test]
fn the_predicted_tail_shows_but_never_paints() {
    let Some(gpu) = gpu() else { return };
    let _check = NoErrors(&gpu);
    let mut doc = Document::new(100, 100);
    let mut canvas = Canvas::new(&gpu, &doc).unwrap();
    let format = wgpu::TextureFormat::Rgba8Unorm;
    let target = gpu.device.create_texture(&wgpu::TextureDescriptor {
        label: None,
        size: wgpu::Extent3d { width: 100, height: 100, depth_or_array_layers: 1 },
        mip_level_count: 1,
        sample_count: 1,
        dimension: wgpu::TextureDimension::D2,
        format,
        usage: wgpu::TextureUsages::RENDER_ATTACHMENT | wgpu::TextureUsages::COPY_SRC,
        view_formats: &[],
    });
    let view = target.create_view(&Default::default());
    let to_screen = View::fit((100, 100), (100, 100)).to_screen();
    let frame = |canvas: &mut Canvas, doc: &mut Document| {
        canvas.render(
            &gpu,
            doc,
            Some(Target {
                view: &view,
                format,
                size: (100, 100),
                to_screen,
                surround: [0.0; 3],
                grid: None,
                selection: None,
                backdrop: None,
                convert: None,
                lut: None,
                crisp_from: f32::INFINITY,
                look: None,
                traced: false,
            }),
        );
        read(&gpu, &target, 100, 100)
    };
    canvas.begin_stroke(doc.current(), style(StrokeTool::Paint, 1.0));
    canvas.add_stamps(&[dot(Vec2::new(20.0, 50.0), 5.0)]);
    canvas.set_prediction(&[dot(Vec2::new(80.0, 50.0), 5.0)]);
    let px = frame(&mut canvas, &mut doc);
    assert_eq!(pixel(&px, 100, 20, 50), [0, 0, 0, 255], "the stroke");
    assert_eq!(pixel(&px, 100, 80, 50), [0, 0, 0, 255], "the predicted tail");
    assert_eq!(pixel(&canvas.read_composite(&gpu).unwrap(), 100, 80, 50), [255, 255, 255, 255], "not in the canvas");
    canvas.end_stroke();
    let px = frame(&mut canvas, &mut doc);
    assert_eq!(pixel(&px, 100, 80, 50), [255, 255, 255, 255], "gone when the stroke ends");
    assert_eq!(pixel(&px, 100, 20, 50), [0, 0, 0, 255]);
}

#[test]
fn a_predicted_tail_shows_a_tiny_stamp_as_strong_as_the_stamp_that_replaces_it() {
    let Some(gpu) = gpu() else { return };
    let _check = NoErrors(&gpu);
    let format = wgpu::TextureFormat::Rgba8Unorm;
    let target = gpu.device.create_texture(&wgpu::TextureDescriptor {
        label: None,
        size: wgpu::Extent3d { width: 100, height: 100, depth_or_array_layers: 1 },
        mip_level_count: 1,
        sample_count: 1,
        dimension: wgpu::TextureDimension::D2,
        format,
        usage: wgpu::TextureUsages::RENDER_ATTACHMENT | wgpu::TextureUsages::COPY_SRC,
        view_formats: &[],
    });
    let view = target.create_view(&Default::default());
    let to_screen = View::fit((100, 100), (100, 100)).to_screen();
    // the round tip and a shape, the same stamp laid at one place and predicted at another, thinned
    // by a taper so that the round tip's rim doesn't take it past a pixel
    for shape in [None, Some(0)] {
        for radius in [0.3, 0.6, 3.0] {
            let thin = |x: f32| Stamp { taper: 0.0, ..dot(Vec2::new(x, 50.5), radius) };
            let mut doc = Document::new(100, 100);
            let mut canvas = Canvas::new(&gpu, &doc).unwrap();
            canvas.begin_stroke(doc.current(), StrokeStyle { shape, ..style(StrokeTool::Paint, 1.0) });
            canvas.add_stamps(&[thin(20.5)]);
            canvas.set_prediction(&[thin(80.5)]);
            canvas.render(
                &gpu,
                &mut doc,
                Some(Target {
                    view: &view,
                    format,
                    size: (100, 100),
                    to_screen,
                    surround: [0.0; 3],
                    grid: None,
                    selection: None,
                    backdrop: None,
                    convert: None,
                    lut: None,
                    crisp_from: f32::INFINITY,
                    look: None,
                    traced: false,
                }),
            );
            let px = read(&gpu, &target, 100, 100);
            let (laid, predicted) = (pixel(&px, 100, 20, 50)[0], pixel(&px, 100, 80, 50)[0]);
            assert!(laid < 250 && laid.abs_diff(predicted) < 8, "{shape:?} {radius}: {laid} {predicted}");
            canvas.end_stroke();
        }
    }
}

#[test]
fn a_round_tip_under_a_pixel_across_lays_only_its_area_of_one() {
    let Some(gpu) = gpu() else { return };
    let _check = NoErrors(&gpu);
    // a taper's thinnest tip fades out, where over a pixel across the tip keeps its strength
    let middle = |radius: f32| {
        let mut doc = Document::new(16, 16);
        let mut canvas = Canvas::new(&gpu, &doc).unwrap();
        canvas.begin_stroke(doc.current(), style(StrokeTool::Paint, 1.0));
        canvas.add_stamps(&[Stamp { taper: 0.0, ..dot(Vec2::new(8.5, 8.5), radius) }]);
        canvas.end_stroke();
        canvas.render(&gpu, &mut doc, None);
        let layer = canvas.read_layer(&gpu, doc.current()).unwrap();
        pixel(&layer, 16, 8, 8)[3]
    };
    let (thinnest, thin, full) = (middle(0.25), middle(0.4), middle(1.0));
    assert!(thinnest < 70 && thin > thinnest + 30 && full > 240, "{thinnest} {thin} {full}");
}

/// A hard round stamp's edge reads as a crisp disc picture's does through its levels, as every tip
/// of the reference's is read: it falls from nine tenths to a tenth over 1.1 to 1.9 px at radii of
/// 6, 20 and 60 (the reference's hard round, its picture read so: 1.30 to 1.57), where the
/// formula's one-pixel rim fell over 0.7 (a stroke of such stamps built its edge up to half a
/// pixel, a stair of whole pixels zoomed in). Read texel by texel (no filtering) it keeps that rim.
#[test]
fn a_round_stamp_s_edge_is_as_soft_as_a_disc_picture_s_read_through_its_levels() {
    let Some(gpu) = gpu() else { return };
    let _check = NoErrors(&gpu);
    let side = 160_u32;
    let ramp = |radius: f32, sharp: bool| {
        let mut doc = Document::new(side, side);
        let mut canvas = Canvas::new(&gpu, &doc).unwrap();
        let mut s = style(StrokeTool::Paint, 1.0);
        s.hardness = 1.0;
        s.shape_sharp = sharp;
        canvas.begin_stroke(doc.current(), s);
        let c = Vec2::new(80.3, 80.6);
        canvas.add_stamps(&[dot(c, radius)]);
        canvas.end_stroke();
        canvas.render(&gpu, &mut doc, None);
        let layer = canvas.read_layer(&gpu, doc.current()).unwrap();
        // the coverage by distance from the middle: the median of each tenth of a pixel
        let mut bins = vec![Vec::new(); 1000];
        for y in 0..side {
            for x in 0..side {
                let d = ((x as f32 + 0.5 - c.x).powi(2) + (y as f32 + 0.5 - c.y).powi(2)).sqrt();
                if let Some(bin) = bins.get_mut((d * 10.0) as usize) {
                    bin.push(f32::from(pixel(&layer, side, x, y)[3]) / 255.0);
                }
            }
        }
        let profile: Vec<(f32, f32)> = bins
            .iter_mut()
            .enumerate()
            .filter(|(_, b)| !b.is_empty())
            .map(|(k, b)| {
                b.sort_by(f32::total_cmp);
                (k as f32 / 10.0 + 0.05, b[b.len() / 2])
            })
            .collect();
        let falls_below = |t: f32| {
            let k = profile.iter().position(|p| p.1 < t).unwrap();
            let (inner, outer) = (profile[k - 1], profile[k]);
            inner.0 + (inner.1 - t) / (inner.1 - outer.1).max(1e-6) * (outer.0 - inner.0)
        };
        falls_below(0.1) - falls_below(0.9)
    };
    for radius in [6.0, 20.0, 60.0] {
        let (soft, sharp) = (ramp(radius, false), ramp(radius, true));
        eprintln!("radius {radius}: edge {soft:.2} px read through its levels, {sharp:.2} texel by texel");
        assert!(soft > 1.1 && soft < 1.9, "radius {radius}: {soft}");
        assert!(sharp < 1.0, "radius {radius}: {sharp}");
    }
}

#[test]
fn a_leaning_pen_shades_a_stamp_down_its_shape_cubed() {
    let Some(gpu) = gpu() else { return };
    let _check = NoErrors(&gpu);
    // a stamp 24 pixels in radius, whole and fully shaded by the lean: read down and across its
    // middle
    let laid = |gradation: f32| {
        let mut doc = Document::new(64, 64);
        let mut canvas = Canvas::new(&gpu, &doc).unwrap();
        canvas.begin_stroke(doc.current(), style(StrokeTool::Paint, 1.0));
        canvas.add_stamps(&[Stamp { gradation, ..dot(Vec2::new(32.5, 32.5), 24.0) }]);
        canvas.end_stroke();
        canvas.render(&gpu, &mut doc, None);
        let layer = canvas.read_layer(&gpu, doc.current()).unwrap();
        [(32, 22), (32, 32), (32, 42), (22, 32), (42, 32)].map(|(x, y)| f32::from(pixel(&layer, 64, x, y)[3]))
    };
    let (whole, shaded) = (laid(0.0), laid(1.0));
    // the shading runs from none at the shape's top to all of it at its bottom, cubed: the
    // shape spans its quad less the quad's reach past it
    let fill = 24.0 / (24.0 + std::f32::consts::FRAC_1_SQRT_2);
    for (k, dy) in [(0, -10.0f32), (1, 0.0), (2, 10.0)] {
        let down = 0.5 + 0.5 * dy / 24.0 * fill;
        let wanted = whole[k] * down.powi(3);
        assert!((shaded[k] - wanted).abs() <= 3.0, "{dy}: {} against {wanted} ({whole:?} {shaded:?})", shaded[k]);
    }
    // the same across it
    assert!((shaded[3] - shaded[4]).abs() <= 1.0 && (shaded[3] - shaded[1]).abs() <= 1.0, "{shaded:?}");
}

#[test]
fn paint_laid_in_place_shows_no_predicted_tail_over_the_canvas() {
    let Some(gpu) = gpu() else { return };
    let _check = NoErrors(&gpu);
    let mut doc = Document::new(100, 100);
    let mut canvas = Canvas::new(&gpu, &doc).unwrap();
    let style = StrokeStyle {
        rendering: Rendering::Gradual,
        laid_in_place: true,
        ..StrokeStyle::new(StrokeTool::Paint, [0.0, 0.0, 0.0], 1.0)
    };
    canvas.begin_stroke(doc.current(), style);
    assert!(!canvas.shows_tip());
    canvas.add_stamps(&[dot(Vec2::new(20.0, 50.0), 5.0)]);
    canvas.set_prediction(&[dot(Vec2::new(80.0, 50.0), 5.0)]);
    canvas.render(&gpu, &mut doc, None);
    assert_eq!(pixel(&canvas.read_composite(&gpu).unwrap(), 100, 80, 50), [255, 255, 255, 255]);
    canvas.end_stroke();
}

#[test]
fn a_dual_brush_shows_no_tip_its_second_hasnt_reached() {
    let Some(gpu) = gpu() else { return };
    let doc = Document::new(100, 100);
    let mut canvas = Canvas::new(&gpu, &doc).unwrap();
    let paint = style(StrokeTool::Paint, 1.0);
    canvas.begin_dual_stroke(
        doc.current(),
        paint,
        procraft_gpu::SecondStroke { style: paint, mode: 0, threshold: -1.0, classic: false },
    );
    assert!(!canvas.shows_tip());
    canvas.end_stroke();
}

#[test]
fn a_stroke_tip_shows_until_the_next_one_replaces_it() {
    let Some(gpu) = gpu() else { return };
    let _check = NoErrors(&gpu);
    let mut doc = Document::new(100, 100);
    let mut canvas = Canvas::new(&gpu, &doc).unwrap();
    let at = |canvas: &mut Canvas, doc: &mut Document, x: u32| {
        canvas.render(&gpu, doc, None);
        pixel(&canvas.read_composite(&gpu).unwrap(), 100, x, 50)
    };
    let (black, white) = ([0, 0, 0, 255], [255, 255, 255, 255]);
    canvas.begin_stroke(doc.current(), style(StrokeTool::Paint, 1.0));
    assert!(canvas.shows_tip());
    canvas.add_stamps(&[dot(Vec2::new(20.0, 50.0), 5.0)]);
    canvas.set_tip(&[dot(Vec2::new(40.0, 50.0), 5.0)]);
    assert_eq!(at(&mut canvas, &mut doc, 40), black, "the tip");
    // the next tip takes the last one's place; stamps kept stay
    canvas.set_tip(&[dot(Vec2::new(60.0, 50.0), 5.0)]);
    assert_eq!(at(&mut canvas, &mut doc, 40), white, "the old tip gone");
    assert_eq!(at(&mut canvas, &mut doc, 60), black);
    canvas.add_stamps(&[dot(Vec2::new(80.0, 50.0), 5.0)]);
    assert_eq!(at(&mut canvas, &mut doc, 60), white, "stamps drawn for good take the tip off");
    assert_eq!(at(&mut canvas, &mut doc, 80), black);
    // a tip still showing as the stroke ends is not kept
    canvas.set_tip(&[dot(Vec2::new(60.0, 50.0), 5.0)]);
    canvas.end_stroke();
    assert_eq!(at(&mut canvas, &mut doc, 60), white);
    assert_eq!(at(&mut canvas, &mut doc, 20), black);
    canvas.undo();
    assert_eq!(at(&mut canvas, &mut doc, 20), white);
}

#[test]
fn paced_stamps_appear_as_soon_as_they_are_rendered() {
    let Some(gpu) = gpu() else { return };
    let _check = NoErrors(&gpu);
    let size = (620, 320);
    let format = wgpu::TextureFormat::Rgba8Unorm;
    let (_screen, view) = window_target(&gpu, size, format);
    let target = || shown_on(&view, format, size, procraft_engine::geom::Affine::IDENTITY, None);
    let mut doc = Document::new(size.0, size.1);
    let mut canvas = Canvas::new(&gpu, &doc).unwrap();
    canvas.set_dry_paced(true, Some(1.0));
    canvas.render(&gpu, &mut doc, Some(target()));

    let mut paint = style(StrokeTool::Paint, 1.0);
    paint.rendering = Rendering::Strongest;
    canvas.begin_stroke(doc.current(), paint);
    let at = |canvas: &Canvas, x, y| canvas.read_composite_pixel(&gpu, x, y).unwrap();
    let (black, white) = ([0, 0, 0, 255], [255, 255, 255, 255]);
    canvas.set_tip(&[dot(Vec2::new(550.0, 260.0), 8.0)]);
    canvas.render(&gpu, &mut doc, Some(target()));
    assert_eq!(at(&canvas, 550, 260), black);

    // The large stamps fill the first frame's budget. The connecting stamps must wait.
    let mut stamps = vec![dot(Vec2::new(170.0, 160.0), 135.0); 185];
    stamps.extend((300..=530).step_by(10).map(|x| dot(Vec2::new(x as f32, 160.0), 24.0)));
    canvas.add_stamps(&stamps);
    canvas.set_tip(&[dot(Vec2::new(570.0, 160.0), 25.0)]);

    canvas.render(&gpu, &mut doc, Some(target()));
    assert!(canvas.catching_up());
    assert_eq!(at(&canvas, 170, 160), black);
    assert_eq!(at(&canvas, 525, 160), white, "still queued");
    assert_eq!(at(&canvas, 550, 260), white, "old tip removed");

    canvas.render(&gpu, &mut doc, Some(target()));
    assert!(!canvas.catching_up());
    assert_eq!(at(&canvas, 525, 160), black, "the deferred stamps show while the stroke is open");
    assert_eq!(at(&canvas, 570, 160), black, "the deferred tip is visible");

    canvas.end_stroke();
    canvas.render_finished(&gpu, &mut doc);
    assert_eq!(at(&canvas, 525, 160), black, "the same stamps are committed on lift");
    assert_eq!(at(&canvas, 570, 160), white, "the temporary tip was removed");
}

/// A read beside the frames (a time-lapse frame, the autosave) waits for what they lay a share at
/// a time only as far as the stroke still open: an ended stroke's queued end counts, the open
/// stroke's own stamps don't (a read that counted them waited until that stroke ended).
#[test]
fn work_laid_over_frames_counts_an_ended_strokes_not_the_open_ones() {
    let Some(gpu) = gpu() else { return };
    let _check = NoErrors(&gpu);
    let mut doc = Document::new(100, 100);
    let mut canvas = Canvas::new(&gpu, &doc).unwrap();
    canvas.render(&gpu, &mut doc, None);
    canvas.begin_stroke(doc.current(), style(StrokeTool::Paint, 1.0));
    canvas.add_stamps(&[dot(Vec2::new(20.0, 50.0), 5.0)]);
    assert!(!canvas.lays_over_frames(), "an open stroke's own stamps");
    canvas.end_stroke();
    assert!(canvas.lays_over_frames(), "its end queued");
    canvas.begin_stroke(doc.current(), style(StrokeTool::Paint, 1.0));
    canvas.add_stamps(&[dot(Vec2::new(60.0, 50.0), 5.0)]);
    assert!(canvas.lays_over_frames(), "the ended stroke's end, queued before the open one's stamps");
    canvas.render(&gpu, &mut doc, None);
    canvas.add_stamps(&[dot(Vec2::new(70.0, 50.0), 5.0)]);
    assert!(!canvas.lays_over_frames(), "only the open stroke's stamps left");
    canvas.end_stroke();
    assert!(canvas.lays_over_frames());
    canvas.render(&gpu, &mut doc, None);
    assert!(!canvas.lays_over_frames());
}

#[test]
fn a_transform_moves_the_layer_and_undoes_as_one_step() {
    let Some(gpu) = gpu() else { return };
    let _check = NoErrors(&gpu);
    let mut doc = Document::new(64, 64);
    let mut canvas = Canvas::new(&gpu, &doc).unwrap();
    let layer = doc.current();
    canvas.begin_stroke(layer, style(StrokeTool::Paint, 1.0));
    canvas.add_stamps(&[dot(Vec2::new(16.0, 16.0), 4.0)]);
    canvas.end_stroke();
    canvas.render(&gpu, &mut doc, None);

    let at = |x: f32, y: f32| {
        [Vec2::new(x, y), Vec2::new(x + 64.0, y), Vec2::new(x + 64.0, y + 64.0), Vec2::new(x, y + 64.0)]
    };
    // moved 20 right and 10 down: each layer pixel comes from 20 left and 10 up
    let to_source = Homography::quad_to_quad(at(20.0, 10.0), at(0.0, 0.0)).unwrap().to_f32();
    canvas.begin_transform(layer);
    assert!(canvas.is_transforming());
    canvas.set_transform(to_source, Resample::Nearest);
    canvas.render(&gpu, &mut doc, None);
    let px = canvas.read_layer(&gpu, layer).unwrap();
    assert_eq!(pixel(&px, 64, 36, 26), [0, 0, 0, 255]);
    assert_eq!(pixel(&px, 64, 16, 16)[3], 0);
    // redrawn from the copy each time, so moving it again does not lose what left the canvas
    canvas.set_transform(Homography::quad_to_quad(at(60.0, 0.0), at(0.0, 0.0)).unwrap().to_f32(), Resample::Bilinear);
    canvas.set_transform(to_source, Resample::Bicubic);
    canvas.end_transform(true);
    canvas.render(&gpu, &mut doc, None);
    assert!(!canvas.is_transforming());
    let px = canvas.read_layer(&gpu, layer).unwrap();
    assert_eq!(pixel(&px, 64, 36, 26), [0, 0, 0, 255]);
    assert_eq!(pixel(&px, 64, 16, 16)[3], 0);

    canvas.undo();
    canvas.render(&gpu, &mut doc, None);
    let px = canvas.read_layer(&gpu, layer).unwrap();
    assert_eq!(pixel(&px, 64, 16, 16), [0, 0, 0, 255]);
    assert_eq!(pixel(&px, 64, 36, 26)[3], 0);
    canvas.redo();
    canvas.render(&gpu, &mut doc, None);
    assert_eq!(pixel(&canvas.read_layer(&gpu, layer).unwrap(), 64, 36, 26), [0, 0, 0, 255]);

    // cancelled: put back, with no new step
    canvas.undo();
    canvas.begin_transform(layer);
    canvas.set_transform(to_source, Resample::Nearest);
    canvas.end_transform(false);
    canvas.render(&gpu, &mut doc, None);
    let px = canvas.read_layer(&gpu, layer).unwrap();
    assert_eq!(pixel(&px, 64, 16, 16), [0, 0, 0, 255]);
    assert_eq!(pixel(&px, 64, 36, 26)[3], 0);
    canvas.undo();
    canvas.render(&gpu, &mut doc, None);
    assert_eq!(pixel(&canvas.read_layer(&gpu, layer).unwrap(), 64, 16, 16)[3], 0);
}

#[test]
fn a_warp_mesh_redraws_the_layer_from_its_copy() {
    let Some(gpu) = gpu() else { return };
    let _check = NoErrors(&gpu);
    let mut doc = Document::new(64, 64);
    let mut canvas = Canvas::new(&gpu, &doc).unwrap();
    let layer = doc.current();
    canvas.begin_stroke(layer, style(StrokeTool::Paint, 1.0));
    canvas.add_stamps(&[dot(Vec2::new(16.0, 16.0), 4.0)]);
    canvas.end_stroke();
    canvas.begin_transform(layer);
    // the copy's top-left 32 × 32 drawn 20 right and 10 down, as two triangles
    let corner = |x: f32, y: f32| [x + 20.0, y + 10.0, x, y];
    let mesh = [
        corner(0.0, 0.0),
        corner(32.0, 0.0),
        corner(32.0, 32.0),
        corner(0.0, 0.0),
        corner(32.0, 32.0),
        corner(0.0, 32.0),
    ];
    canvas.set_transform_mesh(&mesh, Resample::Nearest);
    canvas.render(&gpu, &mut doc, None);
    let px = canvas.read_layer(&gpu, layer).unwrap();
    assert_eq!(pixel(&px, 64, 36, 26), [0, 0, 0, 255]);
    assert_eq!(pixel(&px, 64, 16, 16)[3], 0);
    canvas.end_transform(true);
    canvas.undo();
    canvas.render(&gpu, &mut doc, None);
    assert_eq!(pixel(&canvas.read_layer(&gpu, layer).unwrap(), 64, 16, 16), [0, 0, 0, 255]);
}

#[test]
fn a_selection_keeps_paint_inside_and_stripes_the_rest() {
    let Some(gpu) = gpu() else { return };
    let _check = NoErrors(&gpu);
    let mut doc = Document::new(64, 64);
    let mut canvas = Canvas::new(&gpu, &doc).unwrap();
    // the left half selected
    let coverage: Vec<u8> = (0..64 * 64).map(|i| if i % 64 < 32 { 255 } else { 0 }).collect();
    canvas.set_selection(&gpu, Some(&coverage));
    assert!(canvas.has_selection());
    canvas.begin_stroke(doc.current(), style(StrokeTool::Paint, 1.0));
    canvas.add_stamps(&[dot(Vec2::new(32.0, 32.0), 12.0)]);
    canvas.end_stroke();
    canvas.render(&gpu, &mut doc, None);
    let px = canvas.read_layer(&gpu, doc.current()).unwrap();
    assert_eq!(pixel(&px, 64, 26, 32), [0, 0, 0, 255]);
    assert_eq!(pixel(&px, 64, 38, 32)[3], 0);

    // white canvas shown 1:1: bands of grey over the right half only
    let format = wgpu::TextureFormat::Rgba8Unorm;
    let texture = gpu.device.create_texture(&wgpu::TextureDescriptor {
        label: None,
        size: wgpu::Extent3d { width: 64, height: 64, depth_or_array_layers: 1 },
        mip_level_count: 1,
        sample_count: 1,
        dimension: wgpu::TextureDimension::D2,
        format,
        usage: wgpu::TextureUsages::RENDER_ATTACHMENT | wgpu::TextureUsages::COPY_SRC,
        view_formats: &[],
    });
    let view = texture.create_view(&Default::default());
    let stripes = procraft_gpu::Stripes { period: 8.0, drift: 0.0, coverage: 0.5 };
    let to_screen = procraft_engine::geom::Affine::IDENTITY;
    canvas.render(
        &gpu,
        &mut doc,
        Some(Target {
            view: &view,
            format,
            size: (64, 64),
            to_screen,
            surround: [0.0; 3],
            grid: None,
            selection: Some(procraft_gpu::SelectionLook::Stripes(stripes)),
            backdrop: None,
            convert: None,
            lut: None,
            crisp_from: f32::INFINITY,
            look: None,
            traced: false,
        }),
    );
    let shown = read(&gpu, &texture, 64, 64);
    let row: Vec<u8> = (32..48).map(|x| pixel(&shown, 64, x, 50)[0]).collect();
    // over white the dark bands show at half coverage, the light ones not at all
    assert!(row.contains(&255) && row.iter().any(|&v| (120..=135).contains(&v)), "{row:?}");
    assert!((0..16).all(|x| pixel(&shown, 64, x, 50)[0] == 255));
    canvas.set_selection(&gpu, None);
    assert!(!canvas.has_selection());
}

/// A feathered selection's edge, while its feathering is dragged: a dark line where it fades out
/// to a tenth selected, over the bands or alone (with no look, as Color Fill's fill shows it),
/// one canvas pixel wide on each row; none once let go.
#[test]
fn a_feathered_selection_shows_a_line_where_it_fades_to_a_tenth() {
    let Some(gpu) = gpu() else { return };
    let _check = NoErrors(&gpu);
    let mut doc = Document::new(64, 64);
    let mut canvas = Canvas::new(&gpu, &doc).unwrap();
    // fully selected up to x 20, fading out to nothing at x 40 (a tenth at x 38)
    let fade = |x: usize| (255.0 * (1.0 - (x as f32 - 20.0) / 20.0).clamp(0.0, 1.0)).round() as u8;
    let coverage: Vec<u8> = (0..64 * 64).map(|i| fade(i % 64)).collect();
    canvas.set_selection(&gpu, Some(&coverage));
    let format = wgpu::TextureFormat::Rgba8Unorm;
    let texture = gpu.device.create_texture(&wgpu::TextureDescriptor {
        label: None,
        size: wgpu::Extent3d { width: 64, height: 64, depth_or_array_layers: 1 },
        mip_level_count: 1,
        sample_count: 1,
        dimension: wgpu::TextureDimension::D2,
        format,
        usage: wgpu::TextureUsages::RENDER_ATTACHMENT | wgpu::TextureUsages::COPY_SRC,
        view_formats: &[],
    });
    let view = texture.create_view(&Default::default());
    let shown = |canvas: &mut Canvas, doc: &mut Document, look: Option<procraft_gpu::SelectionLook>| {
        canvas.render(
            &gpu,
            doc,
            Some(Target {
                view: &view,
                format,
                size: (64, 64),
                to_screen: procraft_engine::geom::Affine::IDENTITY,
                surround: [0.0; 3],
                grid: None,
                selection: look,
                backdrop: None,
                convert: None,
                lut: None,
                crisp_from: f32::INFINITY,
                look: None,
                traced: false,
            }),
        );
        let px = read(&gpu, &texture, 64, 64);
        (0..64).map(|x| pixel(&px, 64, x, 30)[0]).collect::<Vec<u8>>()
    };
    let tenth = (0..64).find(|&x| fade(x) < 26).unwrap();
    // with no look and no line, the white canvas alone
    assert!(shown(&mut canvas, &mut doc, None).iter().all(|&v| v == 255));
    // the line alone: the first pixel under a tenth, dark; the rest white
    canvas.set_selection_edge(true);
    let row = shown(&mut canvas, &mut doc, None);
    let dark: Vec<usize> = (0..64).filter(|&x| row[x] < 100).collect();
    assert_eq!(dark, vec![tenth], "{row:?}");
    // over the bands, there too
    let stripes = procraft_gpu::Stripes { period: 8.0, drift: 0.0, coverage: 0.5 };
    let row = shown(&mut canvas, &mut doc, Some(procraft_gpu::SelectionLook::Stripes(stripes)));
    assert!(row[tenth] < 40, "{row:?}");
    // let go: gone
    canvas.set_selection_edge(false);
    assert!(shown(&mut canvas, &mut doc, None).iter().all(|&v| v == 255));
}

#[test]
fn adjustments_redraw_the_layer_and_keep_to_the_selection() {
    let Some(gpu) = gpu() else { return };
    let _check = NoErrors(&gpu);
    let mut doc = Document::new(64, 64);
    let mut canvas = Canvas::new(&gpu, &doc).unwrap();
    let layer = doc.current();
    // a red square across the middle
    let mut red = StrokeStyle::new(StrokeTool::Paint, [1.0, 0.0, 0.0], 1.0);
    red.hardness = 1.0;
    canvas.begin_stroke(layer, red);
    canvas.add_stamps(&[dot(Vec2::new(32.0, 32.0), 20.0)]);
    canvas.end_stroke();
    canvas.render(&gpu, &mut doc, None);

    // no chroma left: the grey of red's luma
    canvas.begin_transform(layer);
    canvas.set_filter(procraft_gpu::Filter::Hsb { hue: 0.0, saturation: 0.0, brightness: 0.0 });
    canvas.render(&gpu, &mut doc, None);
    let [r, g, b, a] = pixel(&canvas.read_layer(&gpu, layer).unwrap(), 64, 32, 32);
    assert!(r.abs_diff(g) <= 1 && g.abs_diff(b) <= 1 && r.abs_diff(76) <= 2 && a == 255, "{r} {g} {b}");
    // half a turn: the opposite of red
    canvas.set_filter(procraft_gpu::Filter::Hsb { hue: std::f32::consts::PI, saturation: 1.0, brightness: 0.0 });
    canvas.render(&gpu, &mut doc, None);
    let [r, g, b, _] = pixel(&canvas.read_layer(&gpu, layer).unwrap(), 64, 32, 32);
    assert!(g > r && b > r, "{r} {g} {b}");
    // put back
    canvas.end_transform(false);
    canvas.render(&gpu, &mut doc, None);
    assert_eq!(pixel(&canvas.read_layer(&gpu, layer).unwrap(), 64, 32, 32), [255, 0, 0, 255]);

    // blurred, with the left half selected: only the left half softens
    let coverage: Vec<u8> = (0..64 * 64).map(|i| if i % 64 < 32 { 255 } else { 0 }).collect();
    canvas.set_selection(&gpu, Some(&coverage));
    canvas.begin_transform(layer);
    canvas.set_filter(procraft_gpu::Filter::Blur { sigma: 6.0 });
    canvas.render(&gpu, &mut doc, None);
    let px = canvas.read_layer(&gpu, layer).unwrap();
    // the left edge of the disc spreads outwards, the right edge stays sharp (full a pixel inside
    // its edge's softening, nothing past it)
    assert!(pixel(&px, 64, 9, 32)[3] > 10, "{:?}", pixel(&px, 64, 9, 32));
    assert_eq!(pixel(&px, 64, 53, 32)[3], 0);
    assert_eq!(pixel(&px, 64, 49, 32), [255, 0, 0, 255]);
    canvas.end_transform(true);
    canvas.render(&gpu, &mut doc, None);
    assert!(canvas.can_undo());
    canvas.undo();
    canvas.render(&gpu, &mut doc, None);
    assert_eq!(pixel(&canvas.read_layer(&gpu, layer).unwrap(), 64, 9, 32)[3], 0);
    // a wide blur runs at a smaller size
    canvas.begin_transform(layer);
    canvas.set_filter(procraft_gpu::Filter::Blur { sigma: 60.0 });
    canvas.end_transform(true);
    canvas.render(&gpu, &mut doc, None);
}

#[test]
fn a_narrow_blur_is_a_gaussian_of_every_pixel_either_side() {
    let Some(gpu) = gpu() else { return };
    let _check = NoErrors(&gpu);
    let (w, h) = (48u32, 40u32);
    let mut doc = Document::new(w, h);
    let mut canvas = Canvas::new(&gpu, &doc).unwrap();
    let layer = doc.current();
    // noise, premultiplied: every pixel unlike its neighbours
    let mut seed = 7u32;
    let mut next = || {
        seed = seed.wrapping_mul(1_664_525).wrapping_add(1_013_904_223);
        (seed >> 24) as u8
    };
    let picture: Vec<u8> = (0..w * h)
        .flat_map(|_| {
            let a = next();
            let c = [next(), next(), next()].map(|v| (u16::from(v) * u16::from(a) / 255) as u8);
            [c[0], c[1], c[2], a]
        })
        .collect();
    canvas.upload_layer(&gpu, layer, &picture).unwrap();
    // each pass a Gaussian out to three sigmas either side, the edges held, kept to 8 bits between
    let pass = |src: &[u8], across: bool, sigma: f32| -> Vec<u8> {
        let reach = (sigma * 3.0).ceil().min(64.0) as i32;
        let weights: Vec<f32> = (-reach..=reach).map(|k| (-((k * k) as f32) / (2.0 * sigma * sigma)).exp()).collect();
        let total: f32 = weights.iter().sum();
        let mut out = vec![0u8; src.len()];
        for y in 0..h as i32 {
            for x in 0..w as i32 {
                for c in 0..4 {
                    let mut sum = 0.0;
                    for (k, wt) in (-reach..=reach).zip(&weights) {
                        let (sx, sy) = if across {
                            ((x + k).clamp(0, w as i32 - 1), y)
                        } else {
                            (x, (y + k).clamp(0, h as i32 - 1))
                        };
                        sum += f32::from(src[((sy * w as i32 + sx) * 4 + c) as usize]) * wt;
                    }
                    out[((y * w as i32 + x) * 4 + c) as usize] = (sum / total).round() as u8;
                }
            }
        }
        out
    };
    for sigma in [0.7, 2.5, 6.0, 7.9] {
        canvas.begin_transform(layer);
        canvas.set_filter(procraft_gpu::Filter::Blur { sigma });
        canvas.render(&gpu, &mut doc, None);
        let blurred = canvas.read_layer(&gpu, layer).unwrap();
        let expected = pass(&pass(&picture, true, sigma), false, sigma);
        let most = blurred.iter().zip(&expected).map(|(a, b)| a.abs_diff(*b)).max().unwrap_or(0);
        assert!(most <= 2, "sigma {sigma}: off by {most}");
        canvas.end_transform(false);
        canvas.render(&gpu, &mut doc, None);
    }
}

/// The Gaussian blur painted on, worked out on the CPU along one row of a picture whose rows are
/// all alike (each pass kept to 8 bits as the GPU keeps them): the row halved for each level as
/// mip levels are, each level blurred by `3 + 2k` taps, read back between texels at the canvas's
/// pixels, between two levels by `amount`, and the least mixed into the row as it was.
fn pyramid_row(row: &[f32], amount: f32) -> Vec<f32> {
    let w = row.len();
    let levels = procraft_gpu::pyramid_levels(w as u32, 1) as usize;
    let blur = |src: &[f32], k: usize| -> Vec<f32> {
        let taps = (3 + 2 * k) as f32;
        let (sigma, reach) = (taps / 3.0, taps as i32 - 1);
        let weights: Vec<f32> = (-reach..=reach).map(|j| (-((j * j) as f32) / (2.0 * sigma * sigma)).exp()).collect();
        let total: f32 = weights.iter().sum();
        let n = src.len() as i32;
        (0..n)
            .map(|x| {
                let sum: f32 =
                    (-reach..=reach).zip(&weights).map(|(j, wt)| src[(x + j).clamp(0, n - 1) as usize] * wt).sum();
                (sum / total).round()
            })
            .collect()
    };
    let mut unblurred = row.to_vec();
    let mut pyramid = Vec::new();
    for k in 0..levels {
        if k > 0 {
            let lw = (w >> k).max(1);
            unblurred = (0..lw)
                .map(|i| ((unblurred[2 * i] + unblurred[(2 * i + 1).min(unblurred.len() - 1)]) / 2.0).round())
                .collect();
        }
        pyramid.push(blur(&unblurred, k));
    }
    let read = |level: &[f32], x: usize| -> f32 {
        let p = (x as f32 + 0.5) / w as f32 * level.len() as f32 - 0.5;
        let i = p.floor();
        let f = p - i;
        let at = |j: f32| level[(j.max(0.0) as usize).min(level.len() - 1)];
        at(i) * (1.0 - f) + at(i + 1.0) * f
    };
    let up = (levels as f32 + 1.0) * amount;
    let level = (up - 1.0).max(0.0);
    let low = level.floor().min(levels as f32 - 1.0) as usize;
    let high = (low + 1).min(levels - 1);
    let between = (level - level.floor()).clamp(0.0, 1.0);
    (0..w)
        .map(|x| {
            let blurred = read(&pyramid[low], x) * (1.0 - between) + read(&pyramid[high], x) * between;
            (row[x] + (blurred - row[x]) * up.min(1.0)).round()
        })
        .collect()
}

/// The standard deviation of the drops along `row` (an edge blurred: its blur's own spread).
fn spread(row: &[f32]) -> f32 {
    let drops: Vec<f32> = row.windows(2).map(|w| w[0] - w[1]).collect();
    let total: f32 = drops.iter().sum();
    let mean = drops.iter().enumerate().map(|(i, d)| i as f32 * d).sum::<f32>() / total;
    (drops.iter().enumerate().map(|(i, d)| (i as f32 - mean).powi(2) * d).sum::<f32>() / total).sqrt()
}

/// Painted on, the Gaussian blur reads each pixel from a pyramid of six ever wider blurs by its
/// amount: as worked out on the CPU, within a few levels of 8 bits; nothing at none, and at its
/// most only a quarter as wide as the plain blur at that amount was (the 60% it starts at: a
/// ninth).
#[test]
fn a_gaussian_blur_painted_on_reads_its_pyramid_as_worked_out() {
    let Some(gpu) = gpu() else { return };
    let _check = NoErrors(&gpu);
    assert_eq!([1, 2, 3, 32, 33, 64, 1024, 4096].map(|s| procraft_gpu::pyramid_levels(s, 1)), [1, 1, 2, 5, 6, 6, 6, 6]);
    let (w, h) = (1024u32, 4u32);
    let mut doc = Document::new(w, h);
    let mut canvas = Canvas::new(&gpu, &doc).unwrap();
    let layer = doc.current();
    // a hard edge: opaque black on the left half, clear on the right
    let picture: Vec<u8> = (0..w * h).flat_map(|i| if i % w < w / 2 { [0, 0, 0, 255] } else { [0; 4] }).collect();
    canvas.upload_layer(&gpu, layer, &picture).unwrap();
    let row: Vec<f32> = (0..w).map(|x| if x < w / 2 { 255.0 } else { 0.0 }).collect();
    println!("amount  spread (pyramid)  worked out  plain blur's sigma before");
    for amount in [0.0, 0.05, 0.1, 0.2, 0.35, 0.5, 0.6, 0.8, 1.0] {
        canvas.begin_transform(layer);
        canvas.set_filter(procraft_gpu::Filter::PyramidBlur { amount });
        canvas.render(&gpu, &mut doc, None);
        let px = canvas.read_layer(&gpu, layer).unwrap();
        canvas.end_transform(false);
        canvas.render(&gpu, &mut doc, None);
        let expected = pyramid_row(&row, amount);
        for y in 0..h {
            let got: Vec<f32> = (0..w).map(|x| f32::from(pixel(&px, w, x, y)[3])).collect();
            let most = got.iter().zip(&expected).map(|(a, b)| (a - b).abs()).fold(0.0, f32::max);
            assert!(most <= 3.0, "{amount}: row {y} off by {most}");
        }
        let got: Vec<f32> = (0..w).map(|x| f32::from(pixel(&px, w, x, 0)[3])).collect();
        let before = procraft_engine::selection::feather_radius(amount);
        println!("{amount:6.2} {:14.2} {:11.2} {before:12.2}", spread(&got), spread(&expected));
        if amount == 0.0 {
            assert!(got == row, "nothing at none");
        }
        if amount == 1.0 {
            assert!(spread(&got) * 4.0 < before, "{} against {before}", spread(&got));
        }
        if amount == 0.6 {
            assert!(spread(&got) * 9.0 < before, "{} against {before}", spread(&got));
        }
    }
}

#[test]
fn every_adjustment_draws_and_changes_the_layer() {
    use procraft_gpu::Filter;
    let Some(gpu) = gpu() else { return };
    let _check = NoErrors(&gpu);
    let mut doc = Document::new(64, 64);
    let mut canvas = Canvas::new(&gpu, &doc).unwrap();
    let layer = doc.current();
    let mut grey = StrokeStyle::new(StrokeTool::Paint, [0.5, 0.5, 0.5], 1.0);
    grey.hardness = 1.0;
    canvas.begin_stroke(layer, grey);
    canvas.add_stamps(&[dot(Vec2::new(32.0, 32.0), 14.0)]);
    canvas.end_stroke();
    canvas.render(&gpu, &mut doc, None);
    let original = canvas.read_layer(&gpu, layer).unwrap();
    let filters = [
        Filter::Sharpen { amount: 1.0 },
        Filter::Noise { amount: 1.0, frequency: 0.45, octaves: 3, turbulence: 0.2, kind: 0, multi: false, added: true },
        Filter::Noise { amount: 1.0, frequency: 0.2, octaves: 2, turbulence: 0.2, kind: 1, multi: true, added: false },
        Filter::Noise { amount: 1.0, frequency: 0.2, octaves: 1, turbulence: 0.2, kind: 2, multi: false, added: true },
        Filter::Motion { along: [20.0, 0.0] },
        Filter::Zoom { centre: [0.0, 0.0], amount: 0.3, toward: [0.0, 0.0] },
        Filter::Zoom { centre: [32.0, 64.0], amount: 0.3, toward: [0.0, -1.0] },
        Filter::Chromatic {
            centre: [0.0, 0.0],
            amount: 0.2,
            displace: false,
            offset: [0.0; 2],
            blur: 0.5,
            falloff: 0.2,
            transparency: 0.0,
        },
        Filter::Chromatic {
            centre: [0.0, 0.0],
            amount: 0.0,
            displace: true,
            offset: [6.0, 2.0],
            blur: 0.3,
            falloff: 0.0,
            transparency: 0.5,
        },
        Filter::Halftone { pitch: 8.0, kind: 0 },
        Filter::Halftone { pitch: 8.0, kind: 1 },
        Filter::Halftone { pitch: 8.0, kind: 2 },
        Filter::Bloom { sigma: 6.0, amount: 1.0, threshold: 0.0, transition: 1.0, burn: 0.15 },
        Filter::Glitch { kind: 0, amount: 1.0, values: [1.0, 0.3, 0.0], zoom: 1.0, seed: 0.5 },
        Filter::Glitch { kind: 1, amount: 1.0, values: [1.0, 0.5, 0.0], zoom: 0.2, seed: 0.5 },
        Filter::Glitch { kind: 2, amount: 1.0, values: [1.0, 0.3, 0.0], zoom: 1.0, seed: 0.5 },
        Filter::Glitch { kind: 3, amount: 1.0, values: [1.0, -0.5, 0.8], zoom: 0.5, seed: 0.5 },
    ];
    for f in filters {
        canvas.begin_transform(layer);
        canvas.set_filter(f);
        canvas.render(&gpu, &mut doc, None);
        let px = canvas.read_layer(&gpu, layer).unwrap();
        assert_ne!(px, original, "{f:?} changed nothing");
        canvas.end_transform(false);
        canvas.render(&gpu, &mut doc, None);
        assert_eq!(canvas.read_layer(&gpu, layer).unwrap(), original, "{f:?} was not put back");
    }
}

/// Noise's sliders as the adjustment gives them to the canvas (see the core's `adjust::noise`):
/// `amount`, `scale`, `octaves` and `turbulence` 0..1, added to the layer.
fn noise_filter(kind: u32, amount: f32, scale: f32, octaves: f32, turbulence: f32) -> procraft_gpu::Filter {
    procraft_gpu::Filter::Noise {
        amount: amount * 3.0,
        frequency: 0.0000517 + 0.4564 * (scale - 1.0).powi(4),
        octaves: (octaves * 4.0) as u32 + 1,
        turbulence: turbulence * 0.32,
        kind,
        multi: false,
        added: true,
    }
}

/// A grey layer `side` square through `filter`: its red channel.
fn noise_picture(gpu: &Gpu, side: u32, filter: procraft_gpu::Filter) -> Vec<f32> {
    let mut doc = Document::new(side, side);
    let mut canvas = Canvas::new(gpu, &doc).unwrap();
    let layer = doc.current();
    canvas.fill_layer(layer, [128, 128, 128]);
    canvas.render(gpu, &mut doc, None);
    canvas.begin_transform(layer);
    canvas.set_filter(filter);
    canvas.render(gpu, &mut doc, None);
    let px = canvas.read_layer(gpu, layer).unwrap();
    canvas.end_transform(false);
    px.as_chunks::<4>().0.iter().map(|p| f32::from(p[0])).collect()
}

/// Noise's turbulence swirls the noise, in every kind and at one octave as at many: where each
/// pixel's noise is read from moves, by about as much at the slider's least step as a pixel's worth
/// of the noise's change, by more at its full; how strong the noise is and the layer's grey stay as
/// they were. Nothing changes with no noise to swirl. Printed: the mean change of a pixel (0..255)
/// from none to this turbulence, and the noise's spread with none and with it.
#[test]
fn noise_turbulence_swirls_every_kind_without_changing_how_strong_it_is() {
    let Some(gpu) = gpu() else { return };
    let _check = NoErrors(&gpu);
    let mean = |v: &[f32]| v.iter().sum::<f32>() / v.len() as f32;
    let spread = |v: &[f32]| {
        let m = mean(v);
        (v.iter().map(|x| (x - m) * (x - m)).sum::<f32>() / v.len() as f32).sqrt()
    };
    let apart = |a: &[f32], b: &[f32]| a.iter().zip(b).map(|(x, y)| (x - y).abs()).sum::<f32>() / a.len() as f32;
    let mut wrong = Vec::new();
    println!("kind  scale  octaves  turbulence  mean |change|  spread (none -> this)");
    // scale 40%, about 17 pixels a lump, the noise's statistics over many lumps; and the tester's
    // 71%, about 300 pixels a lump, over a few
    for (side, scale, many) in [(256, 0.4, true), (512, 0.71, false)] {
        for kind in 0..3 {
            for octaves in [0.0, 0.85] {
                let still = noise_picture(&gpu, side, noise_filter(kind, 0.5, scale, octaves, 0.0));
                for turbulence in [0.2, 1.0] {
                    let swirled = noise_picture(&gpu, side, noise_filter(kind, 0.5, scale, octaves, turbulence));
                    let change = apart(&still, &swirled);
                    let (was, now) = (spread(&still), spread(&swirled));
                    println!("{kind} {scale:6.2} {octaves:8.2} {turbulence:11.1} {change:14.2} {was:10.2} -> {now:.2}");
                    let least = if turbulence < 0.5 { 1.0 } else { 4.0 };
                    if change <= least {
                        wrong.push(format!(
                            "kind {kind} scale {scale} octaves {octaves} turbulence {turbulence}: {change}"
                        ));
                    }
                    if many && (now / was - 1.0).abs() >= 0.25 {
                        wrong.push(format!(
                            "kind {kind} octaves {octaves} turbulence {turbulence}: spread {was} -> {now}"
                        ));
                    }
                    if many && (mean(&swirled) - mean(&still)).abs() >= 0.25 * was {
                        wrong.push(format!("kind {kind} octaves {octaves} turbulence {turbulence}: grey moved"));
                    }
                }
            }
            let none = noise_picture(&gpu, side, noise_filter(kind, 0.0, scale, 0.85, 0.0));
            let swirled = noise_picture(&gpu, side, noise_filter(kind, 0.0, scale, 0.85, 1.0));
            assert_eq!(none, swirled);
            assert!(none.iter().all(|&g| g == 128.0));
        }
    }
    assert!(wrong.is_empty(), "{wrong:#?}");
}

#[test]
fn a_zoom_blur_with_an_arrow_streaks_only_what_lies_ahead_of_its_centre() {
    use procraft_gpu::Filter;
    let Some(gpu) = gpu() else { return };
    let _check = NoErrors(&gpu);
    let mut doc = Document::new(128, 128);
    let mut canvas = Canvas::new(&gpu, &doc).unwrap();
    let layer = doc.current();
    let mut ink = StrokeStyle::new(StrokeTool::Paint, [0.0; 3], 1.0);
    ink.hardness = 1.0;
    canvas.begin_stroke(layer, ink);
    // a dot ahead of the centre (64, 64) as the arrow points (up), one behind it, one to the side
    let (ahead, behind, side) = (Vec2::new(64.0, 24.0), Vec2::new(64.0, 104.0), Vec2::new(104.0, 62.0));
    canvas.add_stamps(&[dot(ahead, 5.0), dot(behind, 5.0), dot(side, 5.0)]);
    canvas.end_stroke();
    canvas.render(&gpu, &mut doc, None);
    let original = canvas.read_layer(&gpu, layer).unwrap();
    let alpha = |px: &[u8], x: u32, y: u32| pixel(px, 128, x, y)[3];
    let mut blurred = |toward: [f32; 2]| {
        canvas.begin_transform(layer);
        canvas.set_filter(Filter::Zoom { centre: [64.0, 64.0], amount: 0.5, toward });
        canvas.render(&gpu, &mut doc, None);
        let px = canvas.read_layer(&gpu, layer).unwrap();
        canvas.end_transform(false);
        canvas.render(&gpu, &mut doc, None);
        px
    };
    let one_way = blurred([0.0, -1.0]);
    // behind the centre and square to the arrow nothing moves
    let half = (64 * 128 * 4) as usize;
    assert_eq!(one_way[half..], original[half..], "behind the centre changed");
    assert!(alpha(&one_way, 104, 62).abs_diff(alpha(&original, 104, 62)) <= 16, "the side dot moved");
    // ahead, the dot is drawn out along its ray: thinner where it was, out beyond it
    assert_eq!(alpha(&original, 64, 10), 0);
    assert!(alpha(&one_way, 64, 10) > 40, "nothing streaked ahead: {}", alpha(&one_way, 64, 10));
    assert!(alpha(&one_way, 64, 24) < 200, "the dot ahead stayed: {}", alpha(&one_way, 64, 24));
    // all round, the dot behind streaks too
    let all_round = blurred([0.0, 0.0]);
    assert_eq!(alpha(&original, 64, 118), 0);
    assert!(alpha(&all_round, 64, 118) > 40, "nothing streaked all round: {}", alpha(&all_round, 64, 118));
}

#[test]
fn curves_gradient_maps_and_colour_balance_draw() {
    use procraft_gpu::Filter;
    let Some(gpu) = gpu() else { return };
    let _check = NoErrors(&gpu);
    let mut doc = Document::new(32, 32);
    let mut canvas = Canvas::new(&gpu, &doc).unwrap();
    let layer = doc.current();
    let mut grey = StrokeStyle::new(StrokeTool::Paint, [0.5, 0.5, 0.5], 1.0);
    grey.hardness = 1.0;
    canvas.begin_stroke(layer, grey);
    canvas.add_stamps(&[dot(Vec2::new(16.0, 16.0), 12.0)]);
    canvas.end_stroke();
    canvas.render(&gpu, &mut doc, None);
    // every channel to full: white
    let table: Vec<u8> = (0..256).flat_map(|_| [255u8, 255, 255, 255]).collect();
    canvas.set_table(&gpu, &table);
    canvas.begin_transform(layer);
    canvas.set_filter(Filter::Curves);
    canvas.render(&gpu, &mut doc, None);
    assert_eq!(pixel(&canvas.read_layer(&gpu, layer).unwrap(), 32, 16, 16), [255, 255, 255, 255]);
    // a red gradient, all the way
    let red: Vec<u8> = (0..256).flat_map(|_| [255u8, 0, 0, 255]).collect();
    canvas.set_table(&gpu, &red);
    canvas.set_filter(Filter::GradientMap { amount: 1.0 });
    canvas.render(&gpu, &mut doc, None);
    assert_eq!(pixel(&canvas.read_layer(&gpu, layer).unwrap(), 32, 16, 16), [255, 0, 0, 255]);
    // more red in the midtones: redder, as bright
    canvas.set_filter(Filter::ColorBalance { shadows: [0.0; 3], midtones: [1.0, 0.0, 0.0], highlights: [0.0; 3] });
    canvas.render(&gpu, &mut doc, None);
    let [r, g, _, _] = pixel(&canvas.read_layer(&gpu, layer).unwrap(), 32, 16, 16);
    assert!(r > g + 40, "{r} {g}");
    canvas.end_transform(false);
    canvas.render(&gpu, &mut doc, None);
}

/// A stamp of a liquify brush at (`x`, `y`), going right.
fn liquify_stamp(
    mode: procraft_gpu::LiquifyMode,
    [x, y]: [f32; 2],
    radius: f32,
    amount: f32,
) -> procraft_gpu::LiquifyStamp {
    procraft_gpu::LiquifyStamp { centre: [x, y], way: [1.0, 0.0], radius, amount, mode }
}

/// Where the paint in row `y` of `px` (`width` across) lies: the middle of each run of it.
fn runs_of_paint(px: &[u8], width: u32, y: u32) -> Vec<f32> {
    let row: Vec<f32> = (0..width).map(|x| f32::from(pixel(px, width, x, y)[3])).collect();
    let mut runs = Vec::new();
    let mut x = 0;
    while x < row.len() {
        if row[x] > 30.0 {
            let start = x;
            while x < row.len() && row[x] > 30.0 {
                x += 1;
            }
            let weight: f32 = row[start..x].iter().sum();
            runs.push(row[start..x].iter().enumerate().map(|(i, v)| (start + i) as f32 * v).sum::<f32>() / weight);
        }
        x += 1;
    }
    runs
}

#[test]
fn liquify_carries_the_picture_along_with_the_brush_as_measured() {
    use procraft_gpu::{Filter, LiquifyMode};
    let Some(gpu) = gpu() else { return };
    let _check = NoErrors(&gpu);
    let mut doc = Document::new(2048, 256);
    let mut canvas = Canvas::new(&gpu, &doc).unwrap();
    let layer = doc.current();
    canvas.begin_stroke(layer, style(StrokeTool::Paint, 1.0));
    let lines = [1284.0, 1339.0, 1404.0, 1459.0, 1524.0, 1579.0, 1637.0, 1695.0, 1756.0];
    for x in lines {
        canvas.add_stamps(&(0..256).step_by(2).map(|y| dot(Vec2::new(x, y as f32), 3.0)).collect::<Vec<_>>());
    }
    canvas.end_stroke();
    canvas.render(&gpu, &mut doc, None);
    canvas.begin_transform(layer);
    canvas.begin_liquify();
    // a brush of 351 from 600 to 1400 at full pressure, along the row looked at
    for k in 0..200 {
        let x = 600.0 + 4.0 * (k + 1) as f32;
        canvas.liquify_stamps(&[liquify_stamp(LiquifyMode::Push, [x, 128.0], 351.0, 4.0)]);
    }
    canvas.set_filter(Filter::Liquify { amount: 1.0 });
    canvas.render(&gpu, &mut doc, None);
    let px = canvas.read_layer(&gpu, layer).unwrap();
    let runs = runs_of_paint(&px, 2048, 128);
    let measured = [1465.0, 1482.0, 1506.0, 1529.0, 1562.0, 1597.0, 1642.0, 1696.0, 1756.0];
    assert_eq!(runs.len(), measured.len(), "{runs:?}");
    for (run, wanted) in runs.iter().zip(measured) {
        assert!((run - wanted).abs() < 4.0, "{run} for {wanted}: {runs:?}");
    }
    canvas.end_transform(false);
    canvas.render(&gpu, &mut doc, None);
}

#[test]
fn liquify_twirls_as_long_as_it_works_and_rebuilds_as_fast_as_measured() {
    use procraft_gpu::{Filter, LiquifyMode};
    let Some(gpu) = gpu() else { return };
    let _check = NoErrors(&gpu);
    let mut doc = Document::new(256, 256);
    let mut canvas = Canvas::new(&gpu, &doc).unwrap();
    let layer = doc.current();
    canvas.begin_stroke(layer, style(StrokeTool::Paint, 1.0));
    canvas.add_stamps(&[dot(Vec2::new(158.0, 128.0), 4.0)]);
    canvas.end_stroke();
    canvas.render(&gpu, &mut doc, None);
    canvas.begin_transform(layer);
    canvas.begin_liquify();
    // 30 from the centre of a brush of 100: right turns clockwise on the screen, by 4 radians a
    // second at the centre and 0.82 of that there, so a quarter of a second takes it 0.82 round
    for _ in 0..25 {
        canvas.liquify_stamps(&[liquify_stamp(LiquifyMode::TwirlRight, [128.0, 128.0], 100.0, 0.01)]);
    }
    canvas.set_filter(Filter::Liquify { amount: 1.0 });
    canvas.render(&gpu, &mut doc, None);
    let px = canvas.read_layer(&gpu, layer).unwrap();
    let (x, y) = (128.0 + 30.0 * 0.82f32.cos(), 128.0 + 30.0 * 0.82f32.sin());
    assert!(pixel(&px, 256, x as u32, y as u32)[3] > 100, "not at ({x}, {y})");
    assert!(pixel(&px, 256, 158, 128)[3] < 30, "still where it was");
    // half a second of rebuilding at the centre leaves 3% of it
    for _ in 0..50 {
        canvas.liquify_stamps(&[liquify_stamp(LiquifyMode::Reconstruct, [128.0, 128.0], 400.0, 0.01)]);
    }
    canvas.set_filter(Filter::Liquify { amount: 1.0 });
    canvas.render(&gpu, &mut doc, None);
    let px = canvas.read_layer(&gpu, layer).unwrap();
    assert!(pixel(&px, 256, 158, 128)[3] > 100, "not back");
    canvas.end_transform(false);
    canvas.render(&gpu, &mut doc, None);
}

#[test]
fn liquify_held_long_goes_on_growing_and_doesnt_fold() {
    use procraft_gpu::{Filter, LiquifyMode};
    let Some(gpu) = gpu() else { return };
    let _check = NoErrors(&gpu);
    let mut doc = Document::new(64, 64);
    let mut canvas = Canvas::new(&gpu, &doc).unwrap();
    let layer = doc.current();
    canvas.begin_stroke(layer, style(StrokeTool::Paint, 1.0));
    canvas.add_stamps(&[dot(Vec2::new(32.0, 32.0), 6.0)]);
    canvas.end_stroke();
    canvas.render(&gpu, &mut doc, None);
    canvas.begin_transform(layer);
    canvas.begin_liquify();
    for _ in 0..60 {
        canvas.liquify_stamps(&[liquify_stamp(LiquifyMode::Expand, [32.0, 32.0], 24.0, 0.05)]);
    }
    canvas.set_filter(Filter::Liquify { amount: 1.0 });
    canvas.render(&gpu, &mut doc, None);
    let px = canvas.read_layer(&gpu, layer).unwrap();
    // all of it from the dot's middle: none from past the dot, as steps overshooting it would be
    for x in [32, 36, 40, 44] {
        assert!(pixel(&px, 64, x, 32)[3] > 200, "{x}: {:?}", pixel(&px, 64, x, 32));
    }
    canvas.liquify_clear();
    canvas.end_transform(true);
    canvas.render(&gpu, &mut doc, None);
}

#[test]
fn liquify_kept_at_part_of_itself_looks_as_it_did_shown_at_that_part() {
    use procraft_gpu::{Filter, LiquifyMode};
    let Some(gpu) = gpu() else { return };
    let _check = NoErrors(&gpu);
    let mut doc = Document::new(128, 128);
    let mut canvas = Canvas::new(&gpu, &doc).unwrap();
    let layer = doc.current();
    canvas.begin_stroke(layer, style(StrokeTool::Paint, 1.0));
    canvas.add_stamps(&[dot(Vec2::new(50.0, 64.0), 8.0)]);
    canvas.end_stroke();
    canvas.render(&gpu, &mut doc, None);
    canvas.begin_transform(layer);
    canvas.begin_liquify();
    for k in 0..30 {
        let x = 50.0 + k as f32;
        canvas.liquify_stamps(&[liquify_stamp(LiquifyMode::Push, [x, 64.0], 40.0, 1.0)]);
    }
    canvas.set_filter(Filter::Liquify { amount: 0.4 });
    canvas.render(&gpu, &mut doc, None);
    let shown = canvas.read_layer(&gpu, layer).unwrap();
    canvas.liquify_scale(0.4);
    canvas.set_filter(Filter::Liquify { amount: 1.0 });
    canvas.render(&gpu, &mut doc, None);
    let kept = canvas.read_layer(&gpu, layer).unwrap();
    let most = shown.iter().zip(&kept).map(|(a, b)| a.abs_diff(*b)).max();
    assert!(most.is_some_and(|d| d <= 2), "{most:?}");
    canvas.end_transform(false);
    canvas.render(&gpu, &mut doc, None);
}

#[test]
fn liquify_steps_undo_and_redo_one_at_a_time_and_survive_the_edit_ending() {
    use procraft_gpu::{Filter, LiquifyMode};
    let Some(gpu) = gpu() else { return };
    let _check = NoErrors(&gpu);
    let mut doc = Document::new(128, 128);
    let mut canvas = Canvas::new(&gpu, &doc).unwrap();
    let layer = doc.current();
    canvas.begin_stroke(layer, style(StrokeTool::Paint, 1.0));
    canvas.add_stamps(&[dot(Vec2::new(30.0, 40.0), 6.0), dot(Vec2::new(30.0, 90.0), 6.0)]);
    canvas.end_stroke();
    canvas.render(&gpu, &mut doc, None);
    let untouched = canvas.read_layer(&gpu, layer).unwrap();
    canvas.begin_transform(layer);
    canvas.begin_liquify();
    let push = |canvas: &mut Canvas, y: f32| {
        for k in 0..30 {
            canvas.liquify_stamps(&[liquify_stamp(LiquifyMode::Push, [30.0 + k as f32, y], 30.0, 1.0)]);
        }
    };
    let shown = |canvas: &mut Canvas, doc: &mut Document| {
        canvas.set_filter(Filter::Liquify { amount: 1.0 });
        canvas.render(&gpu, doc, None);
        canvas.read_layer(&gpu, layer).unwrap()
    };
    // two strokes, each its own step; a step that changed nothing is one too
    push(&mut canvas, 40.0);
    canvas.liquify_mark();
    let first = shown(&mut canvas, &mut doc);
    push(&mut canvas, 90.0);
    canvas.liquify_mark();
    let both = shown(&mut canvas, &mut doc);
    canvas.liquify_mark();
    canvas.render(&gpu, &mut doc, None);
    assert_eq!(canvas.liquify_steps(), (3, 0));
    assert!(first != untouched && both != first);
    // back a step at a time, and forward again
    canvas.liquify_undo();
    assert!(shown(&mut canvas, &mut doc) == both, "the empty step undone changed the field");
    canvas.liquify_undo();
    assert!(shown(&mut canvas, &mut doc) == first, "the second stroke not undone alone");
    canvas.liquify_undo();
    assert!(shown(&mut canvas, &mut doc) == untouched, "the first stroke not undone");
    assert_eq!(canvas.liquify_steps(), (0, 3));
    canvas.liquify_redo();
    assert!(shown(&mut canvas, &mut doc) == first);
    canvas.liquify_redo();
    assert!(shown(&mut canvas, &mut doc) == both);
    // a new stroke after an undo leaves nothing to redo
    canvas.liquify_undo();
    push(&mut canvas, 40.0);
    canvas.liquify_mark();
    let again = shown(&mut canvas, &mut doc);
    assert_eq!(canvas.liquify_steps(), (2, 0));
    // set aside as the edit ends (kept), and taken up by the next: as it was, its steps with it
    canvas.keep_liquify();
    canvas.end_transform(true);
    canvas.render(&gpu, &mut doc, None);
    assert!(canvas.keeps_liquify());
    assert!(canvas.read_layer(&gpu, layer).unwrap() == again);
    canvas.undo();
    canvas.render(&gpu, &mut doc, None);
    assert!(canvas.read_layer(&gpu, layer).unwrap() == untouched);
    canvas.begin_transform(layer);
    canvas.resume_liquify();
    assert!(shown(&mut canvas, &mut doc) == again, "the field set aside didn't come back");
    assert!(!canvas.keeps_liquify());
    assert_eq!(canvas.liquify_steps(), (2, 0));
    canvas.liquify_undo();
    assert!(shown(&mut canvas, &mut doc) == first);
    canvas.keep_liquify();
    canvas.end_transform(false);
    canvas.forget_liquify();
    canvas.render(&gpu, &mut doc, None);
    assert!(!canvas.keeps_liquify());
    assert!(canvas.read_layer(&gpu, layer).unwrap() == untouched);
}

#[test]
fn an_adjustment_painted_on_shows_only_where_painted_and_clone_copies() {
    use procraft_gpu::Filter;
    let Some(gpu) = gpu() else { return };
    let _check = NoErrors(&gpu);
    let mut doc = Document::new(64, 64);
    let mut canvas = Canvas::new(&gpu, &doc).unwrap();
    let layer = doc.current();
    let mut red = StrokeStyle::new(StrokeTool::Paint, [1.0, 0.0, 0.0], 1.0);
    red.hardness = 1.0;
    canvas.begin_stroke(layer, red);
    canvas.add_stamps(&[dot(Vec2::new(16.0, 32.0), 10.0)]);
    canvas.end_stroke();
    canvas.render(&gpu, &mut doc, None);

    // brightness down everywhere, but painted on only at the left
    canvas.begin_transform(layer);
    canvas.begin_pencil();
    assert!(canvas.is_pencil());
    let mut white = StrokeStyle::new(StrokeTool::Paint, [1.0, 1.0, 1.0], 1.0);
    white.hardness = 1.0;
    canvas.begin_pencil_stroke(layer, white);
    canvas.add_stamps(&[dot(Vec2::new(10.0, 32.0), 4.0)]);
    canvas.end_stroke();
    canvas.set_filter(Filter::Hsb { hue: 0.0, saturation: 1.0, brightness: -1.0 });
    canvas.render(&gpu, &mut doc, None);
    let px = canvas.read_layer(&gpu, layer).unwrap();
    assert_eq!(pixel(&px, 64, 10, 32), [0, 0, 0, 255]);
    assert_eq!(pixel(&px, 64, 22, 32), [255, 0, 0, 255]);
    // clone: the red copied from 30 to the left onto where it is painted
    canvas.set_filter(Filter::Clone { offset: [6.0, 0.0] });
    canvas.begin_pencil_stroke(layer, white);
    canvas.add_stamps(&[dot(Vec2::new(10.0, 32.0), 4.0)]);
    canvas.end_stroke();
    canvas.set_filter(Filter::Clone { offset: [6.0, 0.0] });
    canvas.render(&gpu, &mut doc, None);
    canvas.end_transform(true);
    canvas.render(&gpu, &mut doc, None);
    assert!(!canvas.is_pencil());
    assert!(canvas.can_undo());
}

/// Strokes painting an adjustment on go into one mask, so the adjustment set after them reaches
/// every one; each is a step of the mask's, not the canvas's, undone and redone on its own, and one
/// taken back as it goes leaves the mask as it was. The edit's end keeps it all as one step.
#[test]
fn strokes_painting_an_adjustment_on_share_one_mask_and_step_one_at_a_time() {
    use procraft_gpu::Filter;
    let Some(gpu) = gpu() else { return };
    let _check = NoErrors(&gpu);
    let mut doc = Document::new(64, 64);
    let mut canvas = Canvas::new(&gpu, &doc).unwrap();
    let layer = doc.current();
    let mut paint = StrokeStyle::new(StrokeTool::Paint, [1.0, 0.0, 0.0], 1.0);
    paint.hardness = 1.0;
    canvas.begin_stroke(layer, paint);
    canvas.add_stamps(&[dot(Vec2::new(16.0, 32.0), 10.0), dot(Vec2::new(48.0, 32.0), 10.0)]);
    canvas.end_stroke();
    canvas.render(&gpu, &mut doc, None);
    let steps = canvas.undo_steps();
    let darker = |brightness| Filter::Hsb { hue: 0.0, saturation: 1.0, brightness };
    let mut white = StrokeStyle::new(StrokeTool::Paint, [1.0, 1.0, 1.0], 1.0);
    white.hardness = 1.0;
    let both = |canvas: &mut Canvas, doc: &mut Document, brightness| {
        canvas.set_filter(darker(brightness));
        canvas.render(&gpu, doc, None);
        let px = canvas.read_layer(&gpu, layer).unwrap();
        (pixel(&px, 64, 16, 32), pixel(&px, 64, 48, 32))
    };
    let (red, black) = ([255, 0, 0, 255], [0, 0, 0, 255]);
    canvas.begin_transform(layer);
    canvas.begin_pencil();
    // the left painted on at half the brightness, the right with it all the way down: both dark
    canvas.set_filter(darker(-0.5));
    canvas.begin_pencil_stroke(layer, white);
    canvas.add_stamps(&[dot(Vec2::new(16.0, 32.0), 4.0)]);
    canvas.end_stroke();
    let (half, _) = both(&mut canvas, &mut doc, -0.5);
    assert!(half != red && half != black, "{half:?}");
    canvas.begin_pencil_stroke(layer, white);
    canvas.add_stamps(&[dot(Vec2::new(48.0, 32.0), 4.0)]);
    canvas.end_stroke();
    assert_eq!(both(&mut canvas, &mut doc, -1.0), (black, black), "the left kept the brightness it was painted at");
    assert_eq!(canvas.pencil_steps(), (2, 0));
    assert_eq!(canvas.undo_steps(), steps, "a stroke painting it on made a step of the canvas's");
    assert!(canvas.pencil_step_name(true).is_none());
    // the right undone alone, and redone
    canvas.pencil_undo();
    assert_eq!(both(&mut canvas, &mut doc, -1.0), (black, red));
    assert_eq!(canvas.pencil_steps(), (1, 1));
    canvas.pencil_redo();
    assert_eq!(both(&mut canvas, &mut doc, -1.0), (black, black));
    assert_eq!(canvas.pencil_steps(), (2, 0));
    // taken back as it goes: as it was
    canvas.pencil_undo();
    canvas.begin_pencil_stroke(layer, white);
    canvas.add_stamps(&[dot(Vec2::new(48.0, 32.0), 4.0)]);
    canvas.cancel_stroke();
    assert_eq!(both(&mut canvas, &mut doc, -1.0), (black, red));
    assert_eq!(canvas.pencil_steps(), (1, 1));
    assert!(!canvas.pencil_bare());
    // undone to nothing: bare, its steps to redo
    canvas.pencil_undo();
    assert_eq!(both(&mut canvas, &mut doc, -1.0), (red, red));
    assert!(canvas.pencil_bare());
    canvas.pencil_redo();
    canvas.pencil_redo();
    assert_eq!(both(&mut canvas, &mut doc, -0.5).0, half);
    // kept: one step
    canvas.end_transform(true);
    canvas.render(&gpu, &mut doc, None);
    assert_eq!(canvas.undo_steps(), steps + 1);
    assert_eq!(canvas.pencil_steps(), (0, 0));
    let px = canvas.read_layer(&gpu, layer).unwrap();
    assert_eq!((pixel(&px, 64, 16, 32), pixel(&px, 64, 48, 32)), (half, half));
    canvas.undo();
    canvas.render(&gpu, &mut doc, None);
    let px = canvas.read_layer(&gpu, layer).unwrap();
    assert_eq!((pixel(&px, 64, 16, 32), pixel(&px, 64, 48, 32)), (red, red));
}

#[test]
fn a_stamps_colour_shift_turns_its_hue() {
    let Some(gpu) = gpu() else { return };
    let _check = NoErrors(&gpu);
    let mut doc = Document::new(64, 64);
    let mut canvas = Canvas::new(&gpu, &doc).unwrap();
    canvas.begin_stroke(doc.current(), StrokeStyle::new(StrokeTool::Paint, [1.0, 0.0, 0.0], 1.0));
    let mut turned = dot(Vec2::new(20.0, 32.0), 6.0);
    turned.tint = Tint { hue: 0.5, ..Tint::NONE };
    let mut drained = dot(Vec2::new(44.0, 32.0), 6.0);
    drained.tint = Tint { saturation: [0.0, 0.0], ..Tint::NONE };
    canvas.add_stamps(&[turned, drained]);
    canvas.end_stroke();
    canvas.render(&gpu, &mut doc, None);
    let px = canvas.read_composite(&gpu).unwrap();
    // half a turn from red is cyan; drained of its colour, white
    assert_eq!(pixel(&px, 64, 20, 32), [0, 255, 255, 255]);
    assert_eq!(pixel(&px, 64, 44, 32), [255, 255, 255, 255]);
}

#[test]
fn wet_edges_pool_on_the_canvas_and_a_threshold_hardens() {
    let Some(gpu) = gpu() else { return };
    let _check = NoErrors(&gpu);
    let draw = |style: StrokeStyle| {
        let mut doc = Document::new(64, 64);
        let mut canvas = Canvas::new(&gpu, &doc).unwrap();
        canvas.begin_stroke(doc.current(), style);
        let mut soft = dot(Vec2::new(32.0, 32.0), 20.0);
        soft.alpha = 1.0;
        canvas.add_stamps(&[soft]);
        canvas.end_stroke();
        canvas.render(&gpu, &mut doc, None);
        canvas.read_composite(&gpu).unwrap()
    };
    let plain = StrokeStyle { hardness: 0.3, ..style(StrokeTool::Paint, 1.0) };
    let base = draw(plain);
    // on the canvas the full middle settles back to about 0.78 and a full ring forms where the
    // dot fades through about 0.7
    let wet = draw(StrokeStyle { wet_edges: 1.0, ..plain });
    let middle = pixel(&wet, 64, 32, 32)[0];
    assert!((45..=65).contains(&middle), "{middle}");
    let ring = (12..32).map(|x| pixel(&wet, 64, x, 32)[0]).min().unwrap();
    assert!(ring <= 3, "{ring}");
    // a preview leaves the middle as it was and makes the edge at most a little stronger (darker)
    let preview = draw(StrokeStyle { wet_edges: 1.0, preview: true, ..plain });
    assert!(pixel(&preview, 64, 32, 32)[0].abs_diff(pixel(&base, 64, 32, 32)[0]) <= 2);
    for x in 12..32 {
        let (w, b) = (pixel(&preview, 64, x, 32)[0], pixel(&base, 64, x, 32)[0]);
        assert!(w <= b && b - w <= 25, "{x}: {w} {b}");
    }
    // a threshold turns the soft edge either fully on or off
    let hard = draw(StrokeStyle { alpha_threshold: 0.5, ..plain });
    for x in 12..52 {
        let v = pixel(&hard, 64, x, 32)[0];
        assert!(!(2..=253).contains(&v), "{x}: {v}");
    }
}

#[test]
fn a_capped_stroke_builds_up_to_its_transfer() {
    let Some(gpu) = gpu() else { return };
    let _check = NoErrors(&gpu);
    let mut doc = Document::new(64, 64);
    let mut canvas = Canvas::new(&gpu, &doc).unwrap();
    canvas.begin_stroke(doc.current(), StrokeStyle { rendering: Rendering::Capped, ..style(StrokeTool::Paint, 1.0) });
    // forty full stamps letting half through: black over white stops at half
    let stamps: Vec<Stamp> = (0..40).map(|_| Stamp { transfer: 0.5, ..dot(Vec2::new(32.0, 32.0), 10.0) }).collect();
    canvas.add_stamps(&stamps);
    canvas.end_stroke();
    canvas.render(&gpu, &mut doc, None);
    let middle = pixel(&canvas.read_composite(&gpu).unwrap(), 64, 32, 32)[0];
    assert!((120..=135).contains(&middle), "{middle}");
}

#[test]
fn a_gradual_stroke_builds_up_each_pixel_by_its_own_cover() {
    let Some(gpu) = gpu() else { return };
    let _check = NoErrors(&gpu);
    let lay = |stamps: &[Stamp], rendering: Rendering| {
        let mut doc = Document::new(64, 64);
        let mut canvas = Canvas::new(&gpu, &doc).unwrap();
        canvas.begin_stroke(doc.current(), StrokeStyle { rendering, hardness: 0.0, ..style(StrokeTool::Paint, 1.0) });
        canvas.add_stamps(stamps);
        canvas.end_stroke();
        canvas.render(&gpu, &mut doc, None);
        canvas.read_layer(&gpu, doc.current()).unwrap()
    };
    let at = Vec2::new(32.0, 32.0);
    // how much a soft dot covers each pixel out from its middle
    let once = lay(&[dot(at, 24.0)], Rendering::BuildUp);
    // forty stamps of 0.3 over it, building up gradually
    let n = 40;
    let stamps: Vec<Stamp> = (0..n).map(|_| Stamp { overlap: n as f32, ..Stamp::round(at, 24.0, 0.3) }).collect();
    let built = lay(&stamps, Rendering::Gradual);
    for x in [32, 40, 46, 50, 53] {
        let cover = f32::from(pixel(&once, 64, x, 32)[3]) / 255.0;
        // the rule pixel by pixel: each stamp adds its share of what is left, squared, its share
        // as far as it covers the pixel (a faint edge builds up nearly as far as the middle)
        let mut rule = 0.0f32;
        for _ in 0..n {
            rule += 0.3 * cover * (1.0 - rule) * (1.0 - rule);
        }
        let got = f32::from(pixel(&built, 64, x, 32)[3]) / 255.0;
        assert!((got - rule).abs() < 0.02, "{x}: {got} for {rule} (cover {cover})");
    }
}

#[test]
fn each_rendering_builds_up_pixel_by_pixel_by_its_rule() {
    let Some(gpu) = gpu() else { return };
    let _check = NoErrors(&gpu);
    // wide enough that the stroke crosses from one part of the canvas laid at a time to the next
    let (w, h) = (1100u32, 48u32);
    let lay = |stamps: &[Stamp], rendering: Rendering| {
        let mut doc = Document::new(w, h);
        let mut canvas = Canvas::new(&gpu, &doc).unwrap();
        canvas.begin_stroke(doc.current(), StrokeStyle { rendering, hardness: 0.0, ..style(StrokeTool::Paint, 1.0) });
        canvas.add_stamps(stamps);
        canvas.end_stroke();
        canvas.render(&gpu, &mut doc, None);
        canvas.read_layer(&gpu, doc.current()).unwrap()
    };
    let (r, from) = (10.0, 980);
    // how much a soft dot covers each pixel around its middle
    let once = lay(&[dot(Vec2::new(from as f32, 24.0), r)], Rendering::BuildUp);
    let cover = |x: i32, y: u32, middle: i32| {
        let sx = x - middle + from;
        if (0..w as i32).contains(&sx) { f32::from(pixel(&once, w, sx as u32, y)[3]) / 255.0 } else { 0.0 }
    };
    // a pixel a stamp along, faint and strong by turns; the transfer high, low, then high again
    let n = 90;
    let stamps: Vec<Stamp> = (0..n)
        .map(|i| Stamp {
            transfer: [0.8, 0.3, 0.9][i / 30],
            ..Stamp::round(Vec2::new((from + i as i32) as f32, 24.0), r, [0.15, 0.7][i % 2])
        })
        .collect();
    for rendering in [Rendering::BuildUp, Rendering::Strongest, Rendering::Gradual, Rendering::Capped] {
        let got = lay(&stamps, rendering);
        for y in [24, 28, 31] {
            for x in (from - 12..from + n as i32 + 12).step_by(3) {
                // the rule, stamp by stamp, by how much each covers the pixel (a stroke other
                // than a capped one has its transfer in its stamps' alpha already)
                let mut a = 0.0f32;
                for (i, s) in stamps.iter().enumerate() {
                    let c = cover(x, y, from + i as i32) * s.alpha;
                    a = match rendering {
                        // "over": its cover of what is left
                        Rendering::BuildUp => a + c * (1.0 - a),
                        // the strongest stamp
                        Rendering::Strongest => a.max(c),
                        // its cover of what is left, squared
                        Rendering::Gradual => a + c * (1.0 - a) * (1.0 - a),
                        // towards the transfer by its cover, never back from what is there
                        Rendering::Capped => a.max(a + (s.transfer - a) * c),
                    };
                }
                let g = f32::from(pixel(&got, w, x as u32, y)[3]) / 255.0;
                assert!((g - a).abs() < 0.012, "{rendering:?} at {x}, {y}: {g} for {a}");
            }
        }
    }
}

#[test]
fn burnt_edges_burn_only_the_paint_under_a_thin_stroke() {
    let Some(gpu) = gpu() else { return };
    let _check = NoErrors(&gpu);
    let orange = StrokeStyle::new(StrokeTool::Paint, [0.86, 0.6, 0.42], 1.0);
    // burnt edges as given, or (negative) as much in a preview
    let draw = |burnt_edges: f32| {
        let mut doc = Document::new(64, 64);
        let mut canvas = Canvas::new(&gpu, &doc).unwrap();
        // an orange band down the middle
        canvas.begin_stroke(doc.current(), orange);
        canvas.add_stamps(&(0..64).map(|y| dot(Vec2::new(32.0, y as f32), 8.0)).collect::<Vec<_>>());
        canvas.end_stroke();
        // a soft orange dot across it and off it
        let preview = burnt_edges < 0.0;
        canvas.begin_stroke(
            doc.current(),
            StrokeStyle { hardness: 0.3, burnt_edges: burnt_edges.abs(), preview, ..orange },
        );
        canvas.add_stamps(&[dot(Vec2::new(32.0, 32.0), 20.0)]);
        canvas.end_stroke();
        canvas.render(&gpu, &mut doc, None);
        canvas.read_layer(&gpu, doc.current()).unwrap()
    };
    let (base, burnt) = (draw(0.0), draw(1.0));
    // over the band, where the dot is thin, its paint is burnt darker
    let (b, p) = (pixel(&burnt, 64, 32, 47), pixel(&base, 64, 32, 47));
    assert!(b[1] + 10 < p[1], "{b:?} {p:?}");
    // off the band nothing burns, and the band away from the dot is as it was
    for (x, y) in [(47, 32), (50, 40), (32, 4)] {
        let (b, p) = (pixel(&burnt, 64, x, y), pixel(&base, 64, x, y));
        assert!(b.iter().zip(p).all(|(b, p)| b.abs_diff(p) <= 1), "{x},{y}: {b:?} {p:?}");
    }
    // a preview burns nothing
    let preview = draw(-1.0);
    assert_eq!(pixel(&preview, 64, 32, 47), pixel(&base, 64, 32, 47));
}

#[test]
fn a_dual_brush_s_burnt_edges_burn_where_its_second_took_paint_away() {
    let Some(gpu) = gpu() else { return };
    let _check = NoErrors(&gpu);
    let orange = StrokeStyle::new(StrokeTool::Paint, [0.86, 0.6, 0.42], 1.0);
    // a soft dot over an orange band, burnt edges on, as a dual brush whose second (by Normal)
    // went elsewhere: the second took nothing away there, so its soft rim isn't burnt
    let draw = |burnt_edges: f32| {
        let mut doc = Document::new(64, 64);
        let mut canvas = Canvas::new(&gpu, &doc).unwrap();
        canvas.begin_stroke(doc.current(), orange);
        canvas.add_stamps(&(0..64).map(|y| dot(Vec2::new(32.0, y as f32), 8.0)).collect::<Vec<_>>());
        canvas.end_stroke();
        let second = procraft_gpu::SecondStroke { style: orange, mode: 0, threshold: -1.0, classic: false };
        canvas.begin_dual_stroke(doc.current(), StrokeStyle { hardness: 0.3, burnt_edges, ..orange }, second);
        canvas.add_stamps(&[dot(Vec2::new(32.0, 32.0), 20.0)]);
        canvas.add_second_stamps(&[dot(Vec2::new(4.0, 4.0), 2.0)]);
        canvas.end_stroke();
        canvas.render(&gpu, &mut doc, None);
        canvas.read_layer(&gpu, doc.current()).unwrap()
    };
    let (base, burnt) = (draw(0.0), draw(1.0));
    let (b, p) = (pixel(&burnt, 64, 32, 47), pixel(&base, 64, 32, 47));
    assert!(b.iter().zip(p).all(|(b, p)| b.abs_diff(p) <= 1), "{b:?} {p:?}");
}

/// A dual brush whose paint mixes as it goes (Intense Blending), both parts cut at an alpha
/// threshold of nothing: an outline brush. On the clear layer the stroke is cut hard and its second
/// rings it in its own colour; over paint the layer already holds, the first's soft edge blends into
/// that paint and the second's rim doesn't show, so the stroke joins what it crosses. It comes out as
/// it showed while drawn.
#[test]
fn an_outline_brush_rings_only_the_clear_layer_and_blends_into_paint_already_there() {
    let Some(gpu) = gpu() else { return };
    let _check = NoErrors(&gpu);
    let mut doc = Document::new(64, 64);
    let mut canvas = Canvas::new(&gpu, &doc).unwrap();
    // a grey band down the middle, x 26 to 38
    canvas.begin_stroke(doc.current(), StrokeStyle::new(StrokeTool::Paint, [0.5; 3], 1.0));
    canvas.add_stamps(&(0..64).map(|y| dot(Vec2::new(32.0, y as f32), 6.0)).collect::<Vec<_>>());
    canvas.end_stroke();
    // white across it at y 32, soft, and a black second reaching further
    let white = StrokeStyle {
        hardness: 0.3,
        mixes: true,
        alpha_threshold: 0.0,
        ..StrokeStyle::new(StrokeTool::Paint, [1.0; 3], 1.0)
    };
    let black = StrokeStyle { alpha_threshold: 0.0, ..StrokeStyle::new(StrokeTool::Paint, [0.0; 3], 1.0) };
    assert!(white.cut_as_mixed() && !black.cut_as_mixed());
    canvas.begin_dual_stroke(
        doc.current(),
        white,
        procraft_gpu::SecondStroke { style: black, mode: 0, threshold: 0.0, classic: false },
    );
    canvas.add_stamps(&(4..=60).map(|x| dot(Vec2::new(x as f32, 32.0), 7.0)).collect::<Vec<_>>());
    canvas.add_second_stamps(&(4..=60).map(|x| dot(Vec2::new(x as f32, 32.0), 12.0)).collect::<Vec<_>>());
    canvas.render(&gpu, &mut doc, None);
    let shown = canvas.read_composite(&gpu).unwrap();
    canvas.end_stroke();
    canvas.render(&gpu, &mut doc, None);
    let layer = canvas.read_layer(&gpu, doc.current()).unwrap();
    // the rim on the clear layer, all black; over the band, the band as it was
    assert_eq!(pixel(&layer, 64, 10, 42), [0, 0, 0, 255]);
    let band = pixel(&layer, 64, 32, 42);
    assert!(band[3] == 255 && band[..3].iter().all(|&c| c.abs_diff(128) <= 2), "the rim over the band: {band:?}");
    // the first's soft edge: cut hard on the clear layer, white through to where the rim begins;
    // over the band, blended into the grey
    for y in 32..=44 {
        let p = pixel(&layer, 64, 10, y);
        assert!(p == [255; 4] || p == [0, 0, 0, 255], "on the clear layer at 10,{y}: {p:?}");
    }
    let blended = (33..=40).map(|y| pixel(&layer, 64, 32, y)).filter(|p| p[0] > 140 && p[0] < 240).count();
    assert!(blended >= 2, "the edge over the band blends over {blended} pixels");
    // as it showed while drawn
    canvas.render(&gpu, &mut doc, None);
    let done = canvas.read_composite(&gpu).unwrap();
    let most = shown.iter().zip(&done).map(|(a, b)| a.abs_diff(*b)).max().unwrap();
    assert!(most <= 2, "drawn and committed differ by {most}");
}

#[test]
fn wet_paint_mixes_with_what_is_under_it() {
    let Some(gpu) = gpu() else { return };
    let _check = NoErrors(&gpu);
    let mut doc = Document::new(64, 64);
    let mut canvas = Canvas::new(&gpu, &doc).unwrap();
    // a grey band down the middle
    canvas.begin_stroke(doc.current(), StrokeStyle::new(StrokeTool::Paint, [0.5, 0.5, 0.5], 1.0));
    canvas.add_stamps(&(0..64).map(|y| dot(Vec2::new(32.0, y as f32), 8.0)).collect::<Vec<_>>());
    canvas.end_stroke();
    // white across it, wet (half water, a little charge) with a strong pull, half a pixel a
    // millisecond (laid a display frame at a time): over the grey it mixes, and past it the grey
    // it picked up goes on with it
    let wet = StrokeStyle {
        wet_pull: Some(0.85),
        dilution: 0.5,
        load: 0.1,
        ..StrokeStyle::new(StrokeTool::Paint, [1.0, 1.0, 1.0], 1.0)
    };
    canvas.begin_stroke(doc.current(), wet);
    canvas.add_stamps(
        &(0..120)
            .map(|i| Stamp {
                time_ms: f64::from(i),
                distance: i as f32 * 0.5,
                ..Stamp::round(Vec2::new(4.0 + i as f32 * 0.5, 32.0), 4.0, 0.5)
            })
            .collect::<Vec<_>>(),
    );
    canvas.end_stroke();
    canvas.render(&gpu, &mut doc, None);
    let layer = canvas.read_layer(&gpu, doc.current()).unwrap();
    let over = pixel(&layer, 64, 32, 32);
    assert!(over[0] > 135 && over[0] < 250, "mixed over the band: {over:?}");
    // past it, the grey it carries as light as over it, within a few levels (225 over and 226 past
    // with the round tip's one-pixel rim, 224 and 222 read as a picture is)
    let past = pixel(&layer, 64, 50, 32);
    assert!(past[3] > 128 && past[0] < 250 && past[0] + 3 >= over[0], "past the band: {past:?}, over it {over:?}");
    // as one undo step
    canvas.undo();
    canvas.render(&gpu, &mut doc, None);
    let back = pixel(&canvas.read_layer(&gpu, doc.current()).unwrap(), 64, 32, 32);
    assert!((126..=130).contains(&back[0]), "{back:?}");
}

#[test]
fn paint_laid_in_place_comes_out_alike_cut_as_on_opengl_or_not() {
    let Some(gpu) = gpu() else { return };
    let _check = NoErrors(&gpu);
    // long strokes of paint laid in place (dry in Uniform Blending, and wet), laid in one render:
    // paced as on OpenGL, they go to the GPU in the same pieces as elsewhere and come out bit for
    // bit as not paced so (cut finer, an Adreno's OpenGL ES laid them otherwise: the dry one 8,858
    // pixels apart, the wet one even cut only where a pass of it began)
    let dry = StrokeStyle {
        rendering: Rendering::Gradual,
        laid_in_place: true,
        ..StrokeStyle::new(StrokeTool::Paint, [0.2, 0.4, 0.8], 0.6)
    };
    let wet = StrokeStyle {
        wet_pull: Some(0.96),
        dilution: 0.85,
        load: 0.46,
        ..StrokeStyle::new(StrokeTool::Paint, [0.1, 0.1, 0.1], 1.0)
    };
    for (name, style) in [("dry", dry), ("wet", wet)] {
        let laid = |as_on_gl: bool| {
            let mut doc = Document::new(400, 64);
            let mut canvas = Canvas::new(&gpu, &doc).unwrap();
            canvas.pace_as_on_gl(as_on_gl);
            canvas.begin_stroke(doc.current(), style);
            canvas.add_stamps(
                &(0..600)
                    .map(|i| {
                        let t = i as f32;
                        Stamp {
                            time_ms: f64::from(i) * 2.0,
                            distance: t * 0.6,
                            ..Stamp::round(
                                Vec2::new(8.0 + t * 0.6, 32.0 + 12.0 * (t * 0.05).sin()),
                                9.0,
                                0.3 + 0.5 * (t * 0.07).sin().abs(),
                            )
                        }
                    })
                    .collect::<Vec<_>>(),
            );
            canvas.end_stroke();
            canvas.render(&gpu, &mut doc, None);
            canvas.read_layer(&gpu, doc.current()).unwrap()
        };
        let (cut, whole) = (laid(true), laid(false));
        assert!(whole.chunks(4).filter(|p| p[3] > 0).count() > 4000, "{name}: laid");
        let apart = cut.chunks(4).zip(whole.chunks(4)).filter(|(a, b)| a != b).count();
        assert_eq!(apart, 0, "{name}: {apart} pixels apart");
    }
}

#[test]
fn a_slower_wet_stroke_runs_out_sooner() {
    let Some(gpu) = gpu() else { return };
    let _check = NoErrors(&gpu);
    // the same oily stroke drawn quickly and four times as slowly: laid a display frame at a
    // time, the slower one lays over what was under each frame's first stamp more often, so
    // once its charge has gone it thins sooner
    let laid = |ms_a_stamp: f64| {
        let mut doc = Document::new(400, 32);
        let mut canvas = Canvas::new(&gpu, &doc).unwrap();
        let oily = StrokeStyle {
            wet_pull: Some(0.96),
            dilution: 0.85,
            load: 0.46,
            ..StrokeStyle::new(StrokeTool::Paint, [0.0, 0.0, 0.0], 1.0)
        };
        canvas.begin_stroke(doc.current(), oily);
        canvas.add_stamps(
            &(0..720)
                .map(|i| Stamp {
                    time_ms: f64::from(i) * ms_a_stamp,
                    distance: i as f32 * 0.5,
                    ..Stamp::round(Vec2::new(4.0 + i as f32 * 0.5, 16.0), 6.0, 1.0)
                })
                .collect::<Vec<_>>(),
        );
        canvas.end_stroke();
        canvas.render(&gpu, &mut doc, None);
        let layer = canvas.read_layer(&gpu, doc.current()).unwrap();
        (pixel(&layer, 400, 60, 16)[3], pixel(&layer, 400, 340, 16)[3])
    };
    let (quick, slow) = (laid(0.5), laid(2.0));
    // both loaded early on; long after the charge has gone, the slow one has less left
    assert!(quick.0 > 150 && slow.0 > 150, "{quick:?} {slow:?}");
    assert!(slow.1 + 20 < quick.1, "{quick:?} {slow:?}");
}

#[test]
fn a_stamps_bleed_lays_its_strong_parts_whole_and_its_faint_ones_not_at_all() {
    let Some(gpu) = gpu() else { return };
    let _check = NoErrors(&gpu);
    // one soft dry stamp, without and with the pressure's bleed at its most
    let laid = |bleed: f32| {
        let mut doc = Document::new(64, 64);
        let mut canvas = Canvas::new(&gpu, &doc).unwrap();
        canvas.begin_stroke(
            doc.current(),
            StrokeStyle { hardness: 0.0, ..StrokeStyle::new(StrokeTool::Paint, [0.0; 3], 1.0) },
        );
        canvas.add_stamps(&[Stamp { grain_bleed: bleed, ..dot(Vec2::new(32.0, 32.0), 24.0) }]);
        canvas.end_stroke();
        canvas.render(&gpu, &mut doc, None);
        let layer = canvas.read_layer(&gpu, doc.current()).unwrap();
        (pixel(&layer, 64, 33, 32)[3], pixel(&layer, 64, 50, 32)[3])
    };
    let (plain, bled) = (laid(0.0), laid(1.0));
    assert!(plain.0 > 240 && bled.0 > 240, "{plain:?} {bled:?}");
    assert!(plain.1 > 20 && bled.1 == 0, "{plain:?} {bled:?}");
}

#[test]
fn a_little_pressure_bleed_lays_even_a_stamp_s_whole_middle_short_of_full() {
    let Some(gpu) = gpu() else { return };
    let _check = NoErrors(&gpu);
    // the bleed's contrast is (1 + b) a - b / sqrt(b p), b eight times the bleed and p its
    // pressure: a little bleed cuts more than it lifts, so even a whole part lays 1 + b - sqrt(b)
    // at full pressure (0.815 for a bleed of 0.0075), less at a lighter one; a bleed of 1/8 or
    // more lays it whole
    let laid = |bleed: f32, press: f32| {
        let mut doc = Document::new(64, 64);
        let mut canvas = Canvas::new(&gpu, &doc).unwrap();
        canvas.begin_stroke(doc.current(), StrokeStyle::new(StrokeTool::Paint, [0.0; 3], 1.0));
        canvas.add_stamps(&[Stamp { grain_bleed: bleed, grain_press: press, ..dot(Vec2::new(32.0, 32.0), 24.0) }]);
        canvas.end_stroke();
        canvas.render(&gpu, &mut doc, None);
        let layer = canvas.read_layer(&gpu, doc.current()).unwrap();
        i32::from(pixel(&layer, 64, 32, 32)[3])
    };
    let contrast = |bleed: f32, press: f32| {
        let b = 8.0 * bleed;
        (((1.0 + b) - b / (b * press).sqrt()).clamp(0.0, 1.0) * 255.0).round() as i32
    };
    assert!(laid(0.0, 1.0) > 250, "{}", laid(0.0, 1.0));
    for (bleed, press) in [(0.0075, 1.0), (0.0075, 0.5), (0.125, 1.0)] {
        let (got, formula) = (laid(bleed, press), contrast(bleed, press));
        assert!((got - formula).abs() <= 3, "bleed {bleed} at {press}: {got}, formula {formula}");
    }
    assert!(contrast(0.0075, 1.0) < 210 && contrast(0.125, 1.0) == 255);
}

#[test]
fn a_wet_stamps_bleed_lays_its_strong_parts_whole_and_its_faint_ones_not_at_all() {
    let Some(gpu) = gpu() else { return };
    let _check = NoErrors(&gpu);
    // one soft wet stamp, fully charged, without and with the pressure's bleed at its most
    let laid = |bleed: f32| {
        let mut doc = Document::new(64, 64);
        let mut canvas = Canvas::new(&gpu, &doc).unwrap();
        let wet = StrokeStyle {
            wet_pull: Some(0.5),
            dilution: 0.5,
            load: 1.0,
            hardness: 0.0,
            ..StrokeStyle::new(StrokeTool::Paint, [0.0; 3], 1.0)
        };
        canvas.begin_stroke(doc.current(), wet);
        canvas.add_stamps(&[Stamp { grain_bleed: bleed, ..Stamp::round(Vec2::new(32.0, 32.0), 24.0, 1.0) }]);
        canvas.end_stroke();
        canvas.render(&gpu, &mut doc, None);
        let layer = canvas.read_layer(&gpu, doc.current()).unwrap();
        (pixel(&layer, 64, 33, 32)[3], pixel(&layer, 64, 50, 32)[3])
    };
    let (plain, bled) = (laid(0.0), laid(1.0));
    // the middle laid whole either way; the faint rim only without the bleed
    assert!(plain.0 > 240 && bled.0 > 240, "{plain:?} {bled:?}");
    assert!(plain.1 > 20 && bled.1 == 0, "{plain:?} {bled:?}");
}

#[test]
fn dry_paint_laid_in_place_builds_up_by_what_is_left() {
    let Some(gpu) = gpu() else { return };
    let _check = NoErrors(&gpu);
    // twenty stamps a quarter strong on one spot, each in a frame of its own: laid in place, each
    // adds a quarter of what is left, squared, as the rule says (drawn over, they would reach
    // 1 - 0.75^20)
    let mut doc = Document::new(32, 32);
    let mut canvas = Canvas::new(&gpu, &doc).unwrap();
    let style = StrokeStyle {
        rendering: Rendering::Gradual,
        laid_in_place: true,
        ..StrokeStyle::new(StrokeTool::Paint, [0.0, 0.0, 0.0], 1.0)
    };
    canvas.begin_stroke(doc.current(), style);
    canvas.add_stamps(
        &(0..20)
            .map(|i| Stamp { time_ms: f64::from(i) * 20.0, ..Stamp::round(Vec2::new(16.0, 16.0), 8.0, 0.25) })
            .collect::<Vec<_>>(),
    );
    canvas.end_stroke();
    canvas.render(&gpu, &mut doc, None);
    let laid = f32::from(pixel(&canvas.read_layer(&gpu, doc.current()).unwrap(), 32, 16, 16)[3]) / 255.0;
    let mut built = 0.0f32;
    for _ in 0..20 {
        built += 0.25 * (1.0 - built) * (1.0 - built);
    }
    assert!((laid - built).abs() < 0.03, "{laid} for {built}");
    assert!(laid < 0.95);
}

#[test]
fn a_grain_s_levels_reach_paint_laid_in_place() {
    let Some(gpu) = gpu() else { return };
    let _check = NoErrors(&gpu);
    // a dot laid in place through a moving grain: its brightness takes the grain to nothing or to
    // all, as a stamp drawn over would have it
    let cover = |grain_brightness: f32| {
        let mut doc = Document::new(64, 64);
        let mut canvas = Canvas::new(&gpu, &doc).unwrap();
        let style = StrokeStyle {
            grain: Some(0),
            grain_mode: procraft_engine::brush::GrainMode::Moving,
            grain_depth: 1.0,
            grain_scale: 64.0,
            grain_blend: 1,
            grain_brightness,
            rendering: Rendering::Gradual,
            laid_in_place: true,
            ..StrokeStyle::new(StrokeTool::Paint, [0.0, 0.0, 0.0], 1.0)
        };
        canvas.begin_stroke(doc.current(), style);
        canvas.add_stamps(&[Stamp::round(Vec2::new(32.0, 32.0), 20.0, 1.0)]);
        canvas.end_stroke();
        canvas.render(&gpu, &mut doc, None);
        let layer = canvas.read_layer(&gpu, doc.current()).unwrap();
        (24..40).map(|x| u32::from(pixel(&layer, 64, x, 32)[3])).sum::<u32>()
    };
    let (dark, plain, light) = (cover(-1.0), cover(0.0), cover(1.0));
    assert_eq!(dark, 0, "the grain taken to nothing lets nothing through");
    assert!(plain > 0 && light > plain + 16 * 20, "plain {plain}, light {light}");
}

#[test]
fn a_dual_brush_s_paint_laid_in_place_is_cut_by_its_second() {
    let Some(gpu) = gpu() else { return };
    let _check = NoErrors(&gpu);
    // a dry brush laid in place on the right, its second on the left: by Multiply the paint shows
    // only where both went; by Normal the second shows on its own too, also when its stamps come
    // first; and undo takes it all back
    let laid = |mode: u32, second_first: bool| {
        let mut doc = Document::new(64, 32);
        let mut canvas = Canvas::new(&gpu, &doc).unwrap();
        let first = StrokeStyle {
            rendering: Rendering::Gradual,
            laid_in_place: true,
            ..StrokeStyle::new(StrokeTool::Paint, [0.0, 0.0, 0.0], 1.0)
        };
        let second = procraft_gpu::SecondStroke {
            style: StrokeStyle::new(StrokeTool::Paint, [0.0, 0.0, 0.0], 1.0),
            mode,
            threshold: -1.0,
            classic: false,
        };
        canvas.begin_dual_stroke(doc.current(), first, second);
        if second_first {
            canvas.add_second_stamps(&[Stamp::round(Vec2::new(24.0, 16.0), 12.0, 1.0)]);
            canvas.render(&gpu, &mut doc, None);
        }
        canvas.add_stamps(&[Stamp::round(Vec2::new(40.0, 16.0), 12.0, 1.0)]);
        if !second_first {
            canvas.add_second_stamps(&[Stamp::round(Vec2::new(24.0, 16.0), 12.0, 1.0)]);
        }
        canvas.end_stroke();
        canvas.render(&gpu, &mut doc, None);
        let layer = canvas.read_layer(&gpu, doc.current()).unwrap();
        let shown = [16, 32, 48].map(|x| pixel(&layer, 64, x, 16)[3]);
        canvas.undo();
        canvas.render(&gpu, &mut doc, None);
        let undone = canvas.read_layer(&gpu, doc.current()).unwrap();
        (shown, [16, 32, 48].map(|x| pixel(&undone, 64, x, 16)[3]))
    };
    let (multiply, undone) = laid(1, false);
    assert!(multiply[0] == 0 && multiply[1] > 240 && multiply[2] == 0, "{multiply:?}");
    assert_eq!(undone, [0, 0, 0]);
    for second_first in [false, true] {
        let (normal, _) = laid(0, second_first);
        assert!(normal.iter().all(|&a| a > 240), "{normal:?} {second_first}");
    }
}

/// A grain fixed to the canvas, `tile` wide, in `style`: 512 square, its left half white and the
/// rest black, so that multiplied paint shows only on the left of each tile.
fn half_grain(canvas: &mut Canvas, gpu: &Gpu, style: &mut StrokeStyle, tile: f32) {
    style.grain_mode = procraft_engine::brush::GrainMode::Texturized;
    style.grain_depth = 1.0;
    style.grain_scale = tile;
    style.grain_blend = 1;
    let pixels: Vec<u8> = (0..512 * 512).map(|i| if i % 512 < 256 { 255 } else { 0 }).collect();
    canvas.use_full_grain(gpu, style, 7, 512, &pixels);
}

#[test]
fn a_stroke_reads_a_brush_file_s_grain_at_its_own_size() {
    let Some(gpu) = gpu() else { return };
    let _check = NoErrors(&gpu);
    // wet, dry laid in place and stamped: each reads the image it was given, not the brush images
    for (wet_pull, laid_in_place) in [(Some(0.5), false), (None, true), (None, false)] {
        let mut doc = Document::new(128, 64);
        let mut canvas = Canvas::new(&gpu, &doc).unwrap();
        let mut style = StrokeStyle {
            wet_pull,
            laid_in_place,
            rendering: Rendering::Gradual,
            ..StrokeStyle::new(StrokeTool::Paint, [0.0, 0.0, 0.0], 1.0)
        };
        half_grain(&mut canvas, &gpu, &mut style, 128.0);
        canvas.begin_stroke(doc.current(), style);
        canvas.add_stamps(&[Stamp::round(Vec2::new(64.0, 32.0), 60.0, 1.0)]);
        canvas.end_stroke();
        canvas.render(&gpu, &mut doc, None);
        let layer = canvas.read_layer(&gpu, doc.current()).unwrap();
        let (left, right) = (pixel(&layer, 128, 32, 32)[3], pixel(&layer, 128, 96, 32)[3]);
        assert!(left > 200 && right < 40, "{wet_pull:?} {laid_in_place}: {left} {right}");
    }
    // a moving grain too, read as far from the stamp's middle as the pixel is: the stamp's right
    // falls on the tile's white half, its left on the black
    for (wet_pull, laid_in_place) in [(Some(0.5), false), (None, true), (None, false)] {
        let mut doc = Document::new(128, 64);
        let mut canvas = Canvas::new(&gpu, &doc).unwrap();
        let mut style = StrokeStyle {
            wet_pull,
            laid_in_place,
            rendering: Rendering::Gradual,
            ..StrokeStyle::new(StrokeTool::Paint, [0.0, 0.0, 0.0], 1.0)
        };
        half_grain(&mut canvas, &gpu, &mut style, 128.0);
        style.grain_mode = procraft_engine::brush::GrainMode::Moving;
        canvas.begin_stroke(doc.current(), style);
        canvas.add_stamps(&[Stamp::round(Vec2::new(64.0, 32.0), 60.0, 1.0)]);
        canvas.end_stroke();
        canvas.render(&gpu, &mut doc, None);
        let layer = canvas.read_layer(&gpu, doc.current()).unwrap();
        let (left, right) = (pixel(&layer, 128, 32, 32)[3], pixel(&layer, 128, 96, 32)[3]);
        assert!(right > 200 && left < 40, "moving {wet_pull:?} {laid_in_place}: {left} {right}");
    }
    // a smudge too: paint dragged down off a black band goes only where the grain lets it
    let mut doc = Document::new(128, 64);
    let mut canvas = Canvas::new(&gpu, &doc).unwrap();
    canvas.begin_stroke(doc.current(), StrokeStyle::new(StrokeTool::Paint, [0.0; 3], 1.0));
    canvas.add_stamps(&(0..128).map(|x| dot(Vec2::new(x as f32, -8.0), 32.0)).collect::<Vec<_>>());
    canvas.end_stroke();
    for x in [32.0, 96.0] {
        let mut style = StrokeStyle::new(StrokeTool::Smudge, [0.0; 3], 1.0);
        half_grain(&mut canvas, &gpu, &mut style, 128.0);
        canvas.begin_stroke(doc.current(), style);
        canvas.add_stamps(&(0..30).map(|i| dot(Vec2::new(x, 12.0 + i as f32), 10.0)).collect::<Vec<_>>());
        canvas.end_stroke();
    }
    canvas.render(&gpu, &mut doc, None);
    let layer = canvas.read_layer(&gpu, doc.current()).unwrap();
    let (left, right) = (pixel(&layer, 128, 32, 32)[3], pixel(&layer, 128, 96, 32)[3]);
    assert!(left > 60 && right < 10, "smudge: {left} {right}");
}

#[test]
fn a_moving_grain_at_its_own_size_is_read_at_the_level_its_tile_calls_for() {
    let Some(gpu) = gpu() else { return };
    let _check = NoErrors(&gpu);
    // stripes a texel wide, four texels to a canvas pixel: the right level averages them to grey,
    // where the finest would land on one stripe or the other. Sharp, the stripes of that level
    let pixels: Vec<u8> = (0..1024 * 1024).map(|i| if i % 2 == 0 { 255 } else { 0 }).collect();
    let middle = |grain_sharp: bool| {
        let mut doc = Document::new(64, 64);
        let mut canvas = Canvas::new(&gpu, &doc).unwrap();
        let mut style = StrokeStyle {
            grain_mode: procraft_engine::brush::GrainMode::Moving,
            grain_depth: 1.0,
            grain_scale: 256.0,
            grain_blend: 1,
            grain_sharp,
            ..StrokeStyle::new(StrokeTool::Paint, [0.0, 0.0, 0.0], 1.0)
        };
        canvas.use_full_grain(&gpu, &mut style, 8, 1024, &pixels);
        canvas.begin_stroke(doc.current(), style);
        canvas.add_stamps(&[Stamp::round(Vec2::new(32.125, 32.0), 24.0, 1.0)]);
        canvas.end_stroke();
        canvas.render(&gpu, &mut doc, None);
        let layer = canvas.read_layer(&gpu, doc.current()).unwrap();
        (24..40).map(|x| pixel(&layer, 64, x, 32)[3]).collect::<Vec<u8>>()
    };
    let (filtered, sharp) = (middle(false), middle(true));
    assert!(filtered.iter().all(|a| a.abs_diff(127) < 16), "{filtered:?}");
    assert!(sharp.iter().all(|a| a.abs_diff(127) < 16), "{sharp:?}");
}

#[test]
fn a_stroke_going_on_to_its_layer_keeps_its_grain_as_the_next_begins() {
    let Some(gpu) = gpu() else { return };
    let _check = NoErrors(&gpu);
    // both queued for one render: the first is put together with its own image, the next with none
    let mut doc = Document::new(128, 64);
    let mut canvas = Canvas::new(&gpu, &doc).unwrap();
    let mut first = StrokeStyle::new(StrokeTool::Paint, [0.0, 0.0, 0.0], 1.0);
    half_grain(&mut canvas, &gpu, &mut first, 128.0);
    canvas.begin_stroke(doc.current(), first);
    canvas.add_stamps(&[Stamp::round(Vec2::new(64.0, 16.0), 12.0, 1.0)]);
    canvas.add_stamps(&[Stamp::round(Vec2::new(32.0, 16.0), 12.0, 1.0)]);
    canvas.add_stamps(&[Stamp::round(Vec2::new(96.0, 16.0), 12.0, 1.0)]);
    canvas.end_stroke();
    canvas.begin_stroke(doc.current(), StrokeStyle::new(StrokeTool::Paint, [0.0, 0.0, 0.0], 1.0));
    canvas.add_stamps(&[Stamp::round(Vec2::new(96.0, 48.0), 12.0, 1.0)]);
    canvas.end_stroke();
    canvas.render(&gpu, &mut doc, None);
    let layer = canvas.read_layer(&gpu, doc.current()).unwrap();
    let (left, right, next) =
        (pixel(&layer, 128, 32, 16)[3], pixel(&layer, 128, 96, 16)[3], pixel(&layer, 128, 96, 48)[3]);
    assert!(left > 200 && right < 40 && next > 200, "{left} {right} {next}");
}

#[test]
fn a_texturized_grain_on_paint_laid_in_place_goes_by_its_blend_mode() {
    let Some(gpu) = gpu() else { return };
    let _check = NoErrors(&gpu);
    // a dot through a grain fixed to the canvas: multiplied it is thinned, and a grain taken as a
    // height, which the full dot stands well above, leaves it whole; wet or dry
    let cover = |grain_blend: u32, wet_pull: Option<f32>| {
        let mut doc = Document::new(64, 64);
        let mut canvas = Canvas::new(&gpu, &doc).unwrap();
        let style = StrokeStyle {
            wet_pull,
            laid_in_place: wet_pull.is_none(),
            rendering: Rendering::Gradual,
            grain: Some(0),
            grain_mode: procraft_engine::brush::GrainMode::Texturized,
            grain_depth: 1.0,
            grain_scale: 64.0,
            grain_blend,
            ..StrokeStyle::new(StrokeTool::Paint, [0.0, 0.0, 0.0], 1.0)
        };
        canvas.begin_stroke(doc.current(), style);
        canvas.add_stamps(&[Stamp::round(Vec2::new(32.0, 32.0), 20.0, 1.0)]);
        canvas.end_stroke();
        canvas.render(&gpu, &mut doc, None);
        let layer = canvas.read_layer(&gpu, doc.current()).unwrap();
        let shown = (24..40).map(|x| u32::from(pixel(&layer, 64, x, 32)[3])).sum::<u32>();
        canvas.undo();
        canvas.render(&gpu, &mut doc, None);
        let undone = canvas.read_layer(&gpu, doc.current()).unwrap();
        assert_eq!(pixel(&undone, 64, 32, 32)[3], 0);
        shown
    };
    for wet_pull in [Some(0.5), None] {
        let (multiply, height) = (cover(1, wet_pull), cover(27, wet_pull));
        assert!(height > 16 * 240 && multiply + 16 * 20 < height, "{wet_pull:?}: {multiply} {height}");
    }
}

#[test]
fn paint_laid_in_place_takes_each_stamp_s_own_colour() {
    let Some(gpu) = gpu() else { return };
    let _check = NoErrors(&gpu);
    // red paint: a stamp turned a third of the way round the hues is green, and one all of the
    // secondary colour is blue, wet or dry, and laid apart (for its wet edges) or not
    let shown = |wet_pull: Option<f32>, wet_edges: f32, stamp: Stamp| {
        let mut doc = Document::new(64, 64);
        let mut canvas = Canvas::new(&gpu, &doc).unwrap();
        let style = StrokeStyle {
            wet_pull,
            laid_in_place: wet_pull.is_none(),
            rendering: Rendering::Gradual,
            secondary: [0.0, 0.0, 1.0],
            wet_edges,
            ..StrokeStyle::new(StrokeTool::Paint, [1.0, 0.0, 0.0], 1.0)
        };
        canvas.begin_stroke(doc.current(), style);
        canvas.add_stamps(&[stamp]);
        canvas.end_stroke();
        canvas.render(&gpu, &mut doc, None);
        let layer = canvas.read_layer(&gpu, doc.current()).unwrap();
        pixel(&layer, 64, 32, 32)
    };
    // as strong as the paint shows there, and none of the other two
    let near = |a: [u8; 4], channel: usize| {
        a[3] > 190 && (0..3).all(|c| a[c].abs_diff(if c == channel { a[3] } else { 0 }) < 8)
    };
    let plain = Stamp::round(Vec2::new(32.0, 32.0), 20.0, 1.0);
    let turned = Stamp { tint: Tint { hue: 1.0 / 3.0, ..Tint::NONE }, ..plain };
    let second = Stamp { secondary: 1.0, ..plain };
    for wet_pull in [Some(0.5), None] {
        for wet_edges in [0.0, 0.5] {
            let [red, green, blue] = [plain, turned, second].map(|s| shown(wet_pull, wet_edges, s));
            assert!(
                near(red, 0) && near(green, 1) && near(blue, 2),
                "{wet_pull:?} {wet_edges}: {red:?} {green:?} {blue:?}"
            );
        }
    }
}

#[test]
fn wet_paint_with_luminance_blending_mixes_squared() {
    let Some(gpu) = gpu() else { return };
    let _check = NoErrors(&gpu);
    // white taking a quarter of the way over black: a quarter by plain mixing, a half squared
    let shown = |luminance: bool| {
        let mut doc = Document::new(64, 64);
        let mut canvas = Canvas::new(&gpu, &doc).unwrap();
        canvas.begin_stroke(doc.current(), StrokeStyle::new(StrokeTool::Paint, [0.0, 0.0, 0.0], 1.0));
        canvas.add_stamps(&[Stamp::round(Vec2::new(32.0, 32.0), 24.0, 1.0)]);
        canvas.end_stroke();
        canvas.render(&gpu, &mut doc, None);
        let style = StrokeStyle {
            wet_pull: Some(0.0),
            attack: 0.25,
            dilution: 1.0,
            rendering: Rendering::Gradual,
            luminance,
            ..StrokeStyle::new(StrokeTool::Paint, [1.0, 1.0, 1.0], 1.0)
        };
        canvas.begin_stroke(doc.current(), style);
        canvas.add_stamps(&[Stamp::round(Vec2::new(32.0, 32.0), 20.0, 1.0)]);
        canvas.end_stroke();
        canvas.render(&gpu, &mut doc, None);
        let layer = canvas.read_layer(&gpu, doc.current()).unwrap();
        pixel(&layer, 64, 32, 32)
    };
    let (plain, squared) = (shown(false), shown(true));
    assert!(plain[0].abs_diff(64) < 6 && plain[3] > 250, "{plain:?}");
    assert!(squared[0].abs_diff(128) < 6 && squared[3] > 250, "{squared:?}");
}

#[test]
fn wet_paint_lays_as_far_as_its_wetness() {
    let Some(gpu) = gpu() else { return };
    let _check = NoErrors(&gpu);
    let shown = |wetness: f32| {
        let mut doc = Document::new(64, 64);
        let mut canvas = Canvas::new(&gpu, &doc).unwrap();
        let style =
            StrokeStyle { wet_pull: Some(0.5), wetness, ..StrokeStyle::new(StrokeTool::Paint, [0.0, 0.0, 0.0], 1.0) };
        canvas.begin_stroke(doc.current(), style);
        canvas.add_stamps(&[Stamp::round(Vec2::new(32.0, 32.0), 20.0, 1.0)]);
        canvas.end_stroke();
        canvas.render(&gpu, &mut doc, None);
        let layer = canvas.read_layer(&gpu, doc.current()).unwrap();
        pixel(&layer, 64, 32, 32)[3]
    };
    let (full, half) = (shown(1.0), shown(0.5));
    assert!(full > 250 && half.abs_diff(128) < 6, "{full} {half}");
    assert_eq!(StrokeStyle::wetness_at(1.0), 1.0);
    assert_eq!(StrokeStyle::wetness_at(0.0), 0.0);
    assert!((StrokeStyle::wetness_at(0.5) - (1.0 - 0.5f32.powf(2.2))).abs() < 1e-6);
}

#[test]
fn wet_paint_goes_over_the_layer_squared_only_when_it_mixes_with_the_layer_as_it_was() {
    let Some(gpu) = gpu() else { return };
    let _check = NoErrors(&gpu);
    // white over black, shown 0.78 of the way by its wet edges: plainly, or as its colours mix
    let shown = |wet_from_before: bool| {
        let mut doc = Document::new(64, 64);
        let mut canvas = Canvas::new(&gpu, &doc).unwrap();
        canvas.begin_stroke(doc.current(), StrokeStyle::new(StrokeTool::Paint, [0.0, 0.0, 0.0], 1.0));
        canvas.add_stamps(&[Stamp::round(Vec2::new(32.0, 32.0), 24.0, 1.0)]);
        canvas.end_stroke();
        canvas.render(&gpu, &mut doc, None);
        let style = StrokeStyle {
            wet_pull: Some(0.5),
            wet_from_before,
            wet_edges: 1.0,
            rendering: Rendering::Gradual,
            luminance: true,
            ..StrokeStyle::new(StrokeTool::Paint, [1.0, 1.0, 1.0], 1.0)
        };
        canvas.begin_stroke(doc.current(), style);
        canvas.add_stamps(&[Stamp::round(Vec2::new(32.0, 32.0), 20.0, 1.0)]);
        canvas.end_stroke();
        canvas.render(&gpu, &mut doc, None);
        let layer = canvas.read_layer(&gpu, doc.current()).unwrap();
        pixel(&layer, 64, 32, 32)[0]
    };
    let (recursive, from_before) = (shown(false), shown(true));
    assert!(recursive.abs_diff(200) < 8 && from_before.abs_diff(226) < 8, "{recursive} {from_before}");
}

#[test]
fn burnt_edges_keep_the_squared_mix_of_a_glaze_with_luminance_blending() {
    let Some(gpu) = gpu() else { return };
    let _check = NoErrors(&gpu);
    // white over black, 0.78 of the way by its wet edges, mixing squared: burnt by a plain blend
    // the paint is what it was, so nothing shows, and the mix stays squared
    let shown = |burnt_edges: f32| {
        let mut doc = Document::new(64, 64);
        let mut canvas = Canvas::new(&gpu, &doc).unwrap();
        canvas.begin_stroke(doc.current(), StrokeStyle::new(StrokeTool::Paint, [0.0, 0.0, 0.0], 1.0));
        canvas.add_stamps(&[Stamp::round(Vec2::new(32.0, 32.0), 24.0, 1.0)]);
        canvas.end_stroke();
        canvas.render(&gpu, &mut doc, None);
        let style = StrokeStyle {
            wet_pull: Some(0.5),
            wet_from_before: true,
            wet_edges: 1.0,
            rendering: Rendering::Gradual,
            luminance: true,
            burnt_edges,
            burnt_blend: 0,
            ..StrokeStyle::new(StrokeTool::Paint, [1.0, 1.0, 1.0], 1.0)
        };
        canvas.begin_stroke(doc.current(), style);
        canvas.add_stamps(&[Stamp::round(Vec2::new(32.0, 32.0), 20.0, 1.0)]);
        canvas.end_stroke();
        canvas.render(&gpu, &mut doc, None);
        let layer = canvas.read_layer(&gpu, doc.current()).unwrap();
        pixel(&layer, 64, 32, 32)[0]
    };
    let (plain, burnt) = (shown(0.0), shown(1.0));
    assert!(plain.abs_diff(226) < 8 && burnt.abs_diff(plain) < 4, "{plain} {burnt}");
}

#[test]
fn a_stamp_under_a_pixel_across_lays_as_much_on_the_pixels_it_reaches() {
    let Some(gpu) = gpu() else { return };
    let _check = NoErrors(&gpu);
    // its quad reaches half a pixel past it, so a tiny stamp thins by that, not by its area as well:
    // the middle of one under a pixel across is as strong as the middle of one over
    let middle = |radius: f32| {
        let mut doc = Document::new(16, 16);
        let mut canvas = Canvas::new(&gpu, &doc).unwrap();
        let style = StrokeStyle { shape: Some(0), ..StrokeStyle::new(StrokeTool::Paint, [0.0, 0.0, 0.0], 1.0) };
        canvas.begin_stroke(doc.current(), style);
        canvas.add_stamps(&[Stamp::round(Vec2::new(8.5, 8.5), radius, 1.0)]);
        canvas.end_stroke();
        canvas.render(&gpu, &mut doc, None);
        let layer = canvas.read_layer(&gpu, doc.current()).unwrap();
        pixel(&layer, 16, 8, 8)[3]
    };
    let (under, over) = (middle(0.3), middle(0.6));
    assert!(over > 100 && u32::from(under) * 10 > u32::from(over) * 8, "{under} {over}");
}

#[test]
fn burnt_edges_burn_the_paint_wet_paint_goes_over_and_nothing_else() {
    let Some(gpu) = gpu() else { return };
    let _check = NoErrors(&gpu);
    // blue pooled to 0.78 over red, or over nothing: burnt by multiply, it goes darker where it is
    // thin over the red, and the same over nothing
    let shown = |burnt_edges: f32, over_red: bool| {
        let mut doc = Document::new(64, 64);
        let mut canvas = Canvas::new(&gpu, &doc).unwrap();
        if over_red {
            canvas.begin_stroke(doc.current(), StrokeStyle::new(StrokeTool::Paint, [1.0, 0.0, 0.0], 1.0));
            canvas.add_stamps(&[Stamp::round(Vec2::new(32.0, 32.0), 24.0, 1.0)]);
            canvas.end_stroke();
            canvas.render(&gpu, &mut doc, None);
        }
        let style = StrokeStyle {
            wet_pull: Some(0.5),
            rendering: Rendering::Gradual,
            wet_edges: 1.0,
            burnt_edges,
            ..StrokeStyle::new(StrokeTool::Paint, [0.0, 0.0, 1.0], 1.0)
        };
        canvas.begin_stroke(doc.current(), style);
        canvas.add_stamps(&[Stamp::round(Vec2::new(32.0, 32.0), 20.0, 1.0)]);
        canvas.end_stroke();
        canvas.render(&gpu, &mut doc, None);
        let layer = canvas.read_layer(&gpu, doc.current()).unwrap();
        pixel(&layer, 64, 32, 32)
    };
    let (plain, burnt) = (shown(0.0, true), shown(1.0, true));
    assert!(plain[2].abs_diff(200) < 8 && burnt[2].abs_diff(156) < 8, "{plain:?} {burnt:?}");
    assert!(plain[0].abs_diff(burnt[0]) < 4, "{plain:?} {burnt:?}");
    let (bare, bare_burnt) = (shown(0.0, false), shown(1.0, false));
    assert!(bare.iter().zip(bare_burnt).all(|(a, b)| a.abs_diff(b) < 3), "{bare:?} {bare_burnt:?}");
}

#[test]
fn paint_laid_in_place_turns_a_mirrored_stamp_s_shape() {
    let Some(gpu) = gpu() else { return };
    let _check = NoErrors(&gpu);
    // a shape with its ink on the left half only: mirrored, the ink is on the right, wet or dry
    for wet_pull in [Some(0.5), None] {
        let shown = |flip: [bool; 2]| {
            let mut doc = Document::new(64, 64);
            let mut canvas = Canvas::new(&gpu, &doc).unwrap();
            let pixels: Vec<u8> = (0..TEXTURE_SIZE * TEXTURE_SIZE)
                .map(|i| if i % TEXTURE_SIZE < TEXTURE_SIZE / 2 { 255 } else { 0 })
                .collect();
            let brush = Brush {
                shape: procraft_engine::brush::Shape {
                    source: procraft_engine::brush::Source::new(pixels),
                    ..Brush::round_pen().shape
                },
                ..Brush::round_pen()
            };
            let mut style = StrokeStyle {
                wet_pull,
                laid_in_place: wet_pull.is_none(),
                rendering: Rendering::Gradual,
                ..StrokeStyle::new(StrokeTool::Paint, [0.0, 0.0, 0.0], 1.0)
            };
            canvas.use_sources(&gpu, &mut style, &brush);
            canvas.begin_stroke(doc.current(), style);
            canvas.add_stamps(&[Stamp { flip, ..Stamp::round(Vec2::new(32.0, 32.0), 20.0, 1.0) }]);
            canvas.end_stroke();
            canvas.render(&gpu, &mut doc, None);
            let layer = canvas.read_layer(&gpu, doc.current()).unwrap();
            (pixel(&layer, 64, 22, 32)[3], pixel(&layer, 64, 42, 32)[3])
        };
        let (plain, mirrored) = (shown([false, false]), shown([true, false]));
        assert!(plain.0 > 200 && plain.1 < 40, "{wet_pull:?}: {plain:?}");
        assert!(mirrored.1 > 200 && mirrored.0 < 40, "{wet_pull:?}: {mirrored:?}");
    }
}

#[test]
fn a_shape_lies_upright_and_its_angle_turns_it_clockwise_on_the_canvas() {
    let Some(gpu) = gpu() else { return };
    let _check = NoErrors(&gpu);
    // a shape with its ink in its top left quarter only, stamped turned by each quarter turn of a
    // brush file's shape orientation (1 upright, 3 a quarter turn, 2 a half, 4 three quarters):
    // which quarter of the stamp on the canvas holds the ink, wet, laid in place and drawn
    let n = TEXTURE_SIZE;
    let pixels: Vec<u8> = (0..n * n).map(|i| if i % n < n / 2 && i / n < n / 2 { 255 } else { 0 }).collect();
    let brush = Brush {
        shape: procraft_engine::brush::Shape {
            source: procraft_engine::brush::Source::new(pixels),
            ..Brush::round_pen().shape
        },
        ..Brush::round_pen()
    };
    for (wet_pull, laid_in_place) in [(None, false), (None, true), (Some(0.5), false)] {
        let inked = |angle: f32| {
            let mut doc = Document::new(64, 64);
            let mut canvas = Canvas::new(&gpu, &doc).unwrap();
            let mut style = StrokeStyle {
                wet_pull,
                laid_in_place,
                rendering: if laid_in_place || wet_pull.is_some() { Rendering::Gradual } else { Rendering::BuildUp },
                ..StrokeStyle::new(StrokeTool::Paint, [0.0, 0.0, 0.0], 1.0)
            };
            canvas.use_sources(&gpu, &mut style, &brush);
            canvas.begin_stroke(doc.current(), style);
            canvas.add_stamps(&[Stamp { angle, ..Stamp::round(Vec2::new(32.0, 32.0), 20.0, 1.0) }]);
            canvas.end_stroke();
            canvas.render(&gpu, &mut doc, None);
            let layer = canvas.read_layer(&gpu, doc.current()).unwrap();
            // the stamp's quarters on the canvas: top left, top right, bottom right, bottom left
            [(22, 22), (42, 22), (42, 42), (22, 42)].map(|(x, y)| pixel(&layer, 64, x, y)[3])
        };
        let quarter = std::f32::consts::FRAC_PI_2;
        for (turns, angle) in [(0, 0.0), (1, quarter), (2, 2.0 * quarter), (3, -quarter)] {
            let shown = inked(angle);
            for (k, &a) in shown.iter().enumerate() {
                if k == turns {
                    assert!(a > 200, "{wet_pull:?} {laid_in_place}: turned {turns}, {shown:?}");
                } else {
                    assert!(a < 40, "{wet_pull:?} {laid_in_place}: turned {turns}, {shown:?}");
                }
            }
        }
    }
}

#[test]
fn wet_edges_pool_wet_paint_by_how_far_its_stamps_built_up() {
    let Some(gpu) = gpu() else { return };
    let _check = NoErrors(&gpu);
    // light stamps of watery paint (as a light press lays) show only part of their paint, though
    // after a few the paper is touched all over: the wet edges pool by how far the stamps built
    // up there, whatever the water did to the paint (pooled by how thin it is, thin paint over most
    // of a stroke would go darker, a rim round each stroke)
    let shown = |load: f32, wet_edges: f32| {
        let mut doc = Document::new(64, 64);
        let mut canvas = Canvas::new(&gpu, &doc).unwrap();
        let style = StrokeStyle {
            wet_pull: Some(0.5),
            dilution: 1.0,
            load,
            attack: 0.0,
            rendering: Rendering::Gradual,
            wet_edges,
            ..StrokeStyle::new(StrokeTool::Paint, [0.0, 0.0, 0.0], 1.0)
        };
        canvas.begin_stroke(doc.current(), style);
        let stamps: Vec<Stamp> = (0..40)
            .map(|i| Stamp {
                time_ms: f64::from(i),
                distance: i as f32 * 0.5,
                ..Stamp::round(Vec2::new(28.0 + i as f32 * 0.2, 32.0), 20.0, 0.1)
            })
            .collect();
        canvas.add_stamps(&stamps);
        canvas.end_stroke();
        canvas.render(&gpu, &mut doc, None);
        let layer = canvas.read_layer(&gpu, doc.current()).unwrap();
        f32::from(pixel(&layer, 64, 32, 32)[3]) / 255.0
    };
    // less paint on the brush (its charge), thinner paint
    let (thin, thick) = (shown(0.2, 0.0), shown(1.0, 0.0));
    assert!(thin > 0.2 && thin + 0.1 < thick, "less paint shows less: {thin} against {thick}");
    // the same stamps built up as far: both pooled alike, the thin paint no darker for being thin
    let (thin_pooled, thick_pooled) = (shown(0.2, 1.0) / thin, shown(1.0, 1.0) / thick);
    assert!((thick_pooled - 1.0).abs() > 0.03, "the wet edges pool: {thick_pooled}");
    assert!((thin_pooled - thick_pooled).abs() < 0.03, "thin paint pooled to {thin_pooled}, thick {thick_pooled}");
}

/// A wet stroke whose stamps of a render go in more than one smudge window (three display frames'
/// passes laid at once) comes out as it does laid a pass a render, whether the windows go in one
/// submission or each after the first in one of its own (as on OpenGL: an Adreno 750's OpenGL ES
/// laid the second window as if the first's hadn't been copied back, and the stroke kept a pixel
/// in sixteen of its paint).
#[test]
fn a_wet_stroke_laid_in_several_windows_at_once_comes_out_as_laid_a_pass_a_render() {
    let Some(gpu) = gpu() else { return };
    let _check = NoErrors(&gpu);
    let laid = |renders: &[usize], apart: Option<bool>| {
        let mut doc = Document::new(64, 64);
        let mut canvas = Canvas::new(&gpu, &doc).unwrap();
        if let Some(apart) = apart {
            canvas.set_windows_apart(apart);
        }
        let style = StrokeStyle {
            wet_pull: Some(0.5),
            dilution: 1.0,
            load: 1.0,
            attack: 0.0,
            rendering: Rendering::Gradual,
            ..StrokeStyle::new(StrokeTool::Paint, [0.0, 0.0, 0.0], 1.0)
        };
        canvas.begin_stroke(doc.current(), style);
        let stamps: Vec<Stamp> = (0..40)
            .map(|i| Stamp {
                time_ms: f64::from(i),
                distance: i as f32 * 0.5,
                ..Stamp::round(Vec2::new(28.0 + i as f32 * 0.2, 32.0), 20.0, 0.1)
            })
            .collect();
        let mut from = 0;
        for &to in renders {
            canvas.add_stamps(&stamps[from..to]);
            if to < stamps.len() {
                canvas.render(&gpu, &mut doc, None);
            }
            from = to;
        }
        canvas.end_stroke();
        canvas.render(&gpu, &mut doc, None);
        let windows = (canvas.smudge_windows(), canvas.windows_sent_apart());
        (canvas.read_layer(&gpu, doc.current()).unwrap(), windows)
    };
    // a display frame's input a render (its passes of 17, 17 and 6 stamps), a window each
    let (a_pass_a_render, _) = laid(&[17, 34, 40], None);
    let inked = a_pass_a_render.chunks(4).filter(|p| p[3] > 0).count();
    assert!(inked > 1500, "laid a pass a render: {inked} pixels inked");
    for apart in [None, Some(true)] {
        let (at_once, (windows, sent_apart)) = laid(&[40], apart);
        let off = at_once.chunks(4).zip(a_pass_a_render.chunks(4)).filter(|(a, b)| a != b).count();
        let inked_at_once = at_once.chunks(4).filter(|p| p[3] > 0).count();
        println!(
            "apart {apart:?}: {windows} windows, {sent_apart} sent apart; {inked_at_once} pixels inked, {off} unlike \
             laid a pass a render ({inked} inked)"
        );
        assert!(windows >= 2, "the render laid {windows} windows");
        if apart == Some(true) {
            assert!(sent_apart >= 1, "no window went in a submission of its own");
        }
        assert_eq!(off, 0, "apart {apart:?}: {off} pixels unlike the stroke laid a pass a render");
    }
}

/// Smudge windows drawn back into their textures (as on OpenGL, where a copy from a buffer a
/// compute pass has just written held the CPU until the GPU got through the pass) come out bit for
/// bit as copied back: wet paint laid apart (its tiles' colour and coverage drawn back too), paint
/// laid in place dry, and a smudge, over a painted layer, a render a few stamps at a time.
#[test]
fn smudge_windows_drawn_back_come_out_as_copied_back() {
    let Some(gpu) = gpu() else { return };
    let _check = NoErrors(&gpu);
    let wet = StrokeStyle {
        wet_pull: Some(0.6),
        dilution: 0.4,
        load: 0.5,
        rendering: Rendering::Gradual,
        wet_edges: 0.5,
        ..StrokeStyle::new(StrokeTool::Paint, [0.1, 0.3, 0.8], 1.0)
    };
    let dry = StrokeStyle {
        laid_in_place: true,
        rendering: Rendering::Gradual,
        ..StrokeStyle::new(StrokeTool::Paint, [0.7, 0.2, 0.1], 0.8)
    };
    let smudge = StrokeStyle::new(StrokeTool::Smudge, [0.0; 3], 1.0);
    for (name, stroke) in [("wet", wet), ("dry in place", dry), ("smudge", smudge)] {
        let laid = |drawn: bool| {
            let mut doc = Document::new(160, 96);
            let mut canvas = Canvas::new(&gpu, &doc).unwrap();
            canvas.set_windows_drawn_back(drawn);
            // (in windows on any GPU: where wet paint can keep its paint in textures, it does)
            canvas.set_wet_textures(false);
            let layer = doc.current();
            canvas.fill_layer(layer, [164, 92, 72]);
            canvas.begin_stroke(layer, style(StrokeTool::Paint, 1.0));
            canvas.add_stamps(&[dot(Vec2::new(60.0, 40.0), 18.0)]);
            canvas.end_stroke();
            canvas.render(&gpu, &mut doc, None);
            canvas.begin_stroke(layer, stroke);
            let stamps: Vec<Stamp> = (0..36)
                .map(|i| Stamp {
                    time_ms: f64::from(i) * 9.0,
                    distance: i as f32 * 3.0,
                    ..Stamp::round(Vec2::new(24.0 + i as f32 * 3.0, 48.0 + (i as f32 * 0.4).sin() * 14.0), 14.0, 0.7)
                })
                .collect();
            for lot in stamps.chunks(5) {
                canvas.add_stamps(lot);
                canvas.render(&gpu, &mut doc, None);
            }
            canvas.end_stroke();
            canvas.render(&gpu, &mut doc, None);
            (canvas.read_layer(&gpu, layer).unwrap(), canvas.windows_drawn_back())
        };
        let ((copied, none), (drawn, parts)) = (laid(false), laid(true));
        let off = copied.chunks(4).zip(drawn.chunks(4)).filter(|(a, b)| a != b).count();
        println!("{name}: {parts} parts drawn back, {off} pixels unlike copied back");
        assert_eq!(none, 0, "{name}: drawn back though told not to");
        assert!(parts > 0, "{name}: nothing drawn back");
        assert_eq!(off, 0, "{name}: {off} pixels unlike copied back");
    }
}

/// A wet stroke's window parts copied back from offsets not placed go through a buffer the window
/// keeps (see the gpu crate's `placed.rs`), let go with the window as the stroke ends. Kept by the
/// device instead, the one made as a library drew its brushes' sample strokes stayed after all
/// else they made was let go, holding on to a block of 64 MB of the GPU's memory (the core's
/// `hundreds_of_brushes_...` test). Where the backend tells what wgpu's allocator holds (Direct3D
/// 12): one such buffer while the stroke is open, none once it has ended, nor with the canvas gone.
#[test]
fn a_wet_strokes_placed_copies_go_through_a_buffer_let_go_with_the_stroke() {
    let Some(gpu) = gpu() else { return };
    let _check = NoErrors(&gpu);
    let placed = |gpu: &Gpu| {
        let report = gpu.device.generate_allocator_report()?;
        Some(report.allocations.iter().filter(|a| a.name == "placed copy").count())
    };
    let Some(before) = placed(&gpu) else {
        return eprintln!("skipped: the backend tells nothing of what its allocator holds");
    };
    let wet = StrokeStyle {
        wet_pull: Some(0.6),
        dilution: 0.4,
        load: 0.5,
        rendering: Rendering::Gradual,
        wet_edges: 0.5,
        ..StrokeStyle::new(StrokeTool::Paint, [0.1, 0.3, 0.8], 1.0)
    };
    let mut doc = Document::new(160, 96);
    let mut canvas = Canvas::new(&gpu, &doc).unwrap();
    // (parts copied back, not drawn; in windows on any GPU)
    canvas.set_windows_drawn_back(false);
    canvas.set_wet_textures(false);
    let layer = doc.current();
    canvas.fill_layer(layer, [164, 92, 72]);
    canvas.begin_stroke(layer, wet);
    let stamps: Vec<Stamp> = (0..36)
        .map(|i| Stamp {
            time_ms: f64::from(i) * 9.0,
            distance: i as f32 * 3.0,
            ..Stamp::round(Vec2::new(24.0 + i as f32 * 3.0, 48.0 + (i as f32 * 0.4).sin() * 14.0), 14.0, 0.7)
        })
        .collect();
    for lot in stamps.chunks(5) {
        canvas.add_stamps(lot);
        canvas.render(&gpu, &mut doc, None);
    }
    let _ = gpu.wait();
    let open = placed(&gpu).unwrap_or(0);
    canvas.end_stroke();
    canvas.render(&gpu, &mut doc, None);
    let _ = gpu.wait();
    let ended = placed(&gpu).unwrap_or(0);
    drop(canvas);
    let _ = gpu.wait();
    let gone = placed(&gpu).unwrap_or(0);
    println!(
        "buffers placed copies go through: {before} before the stroke, {open} with it open, {ended} once it \
         ended, {gone} with the canvas gone"
    );
    assert_eq!(open, before + 1, "the stroke's parts went through {} buffers", open - before.min(open));
    assert_eq!((ended, gone), (before, before), "buffers placed copies went through kept after the stroke");
}

#[test]
fn wet_edges_pool_paint_laid_in_place() {
    let Some(gpu) = gpu() else { return };
    let _check = NoErrors(&gpu);
    // full paint settles back to about 0.78 as it pools, wet or dry, and undo takes it all back
    let shown = |wet_edges: f32, wet_pull: Option<f32>| {
        let mut doc = Document::new(64, 64);
        let mut canvas = Canvas::new(&gpu, &doc).unwrap();
        let style = StrokeStyle {
            wet_pull,
            laid_in_place: wet_pull.is_none(),
            rendering: Rendering::Gradual,
            wet_edges,
            ..StrokeStyle::new(StrokeTool::Paint, [0.0, 0.0, 0.0], 1.0)
        };
        canvas.begin_stroke(doc.current(), style);
        canvas.add_stamps(&[Stamp::round(Vec2::new(32.0, 32.0), 20.0, 1.0)]);
        canvas.end_stroke();
        canvas.render(&gpu, &mut doc, None);
        let layer = canvas.read_layer(&gpu, doc.current()).unwrap();
        let middle = pixel(&layer, 64, 32, 32)[3];
        canvas.undo();
        canvas.render(&gpu, &mut doc, None);
        let undone = canvas.read_layer(&gpu, doc.current()).unwrap();
        assert_eq!(pixel(&undone, 64, 32, 32)[3], 0);
        middle
    };
    for wet_pull in [Some(0.5), None] {
        let (plain, pooled) = (shown(0.0, wet_pull), shown(1.0, wet_pull));
        assert!(plain > 250 && (190..=210).contains(&pooled), "{wet_pull:?}: {plain} {pooled}");
    }
}

#[test]
fn a_dual_brush_s_wet_paint_is_cut_by_its_second() {
    let Some(gpu) = gpu() else { return };
    let _check = NoErrors(&gpu);
    // wet paint on the right, its second on the left: by Multiply the paint shows only where both
    // went, and undo takes it all back
    let mut doc = Document::new(64, 32);
    let mut canvas = Canvas::new(&gpu, &doc).unwrap();
    let first = StrokeStyle { wet_pull: Some(0.5), ..StrokeStyle::new(StrokeTool::Paint, [0.0, 0.0, 0.0], 1.0) };
    assert!(first.takes_second());
    let second = procraft_gpu::SecondStroke {
        style: StrokeStyle::new(StrokeTool::Paint, [0.0, 0.0, 0.0], 1.0),
        mode: 1,
        threshold: -1.0,
        classic: false,
    };
    canvas.begin_dual_stroke(doc.current(), first, second);
    canvas.add_stamps(&[Stamp::round(Vec2::new(40.0, 16.0), 12.0, 1.0)]);
    canvas.add_second_stamps(&[Stamp::round(Vec2::new(24.0, 16.0), 12.0, 1.0)]);
    canvas.end_stroke();
    canvas.render(&gpu, &mut doc, None);
    let layer = canvas.read_layer(&gpu, doc.current()).unwrap();
    let shown = [16, 32, 48].map(|x| pixel(&layer, 64, x, 16)[3]);
    assert!(shown[0] == 0 && shown[1] > 240 && shown[2] == 0, "{shown:?}");
    canvas.undo();
    canvas.render(&gpu, &mut doc, None);
    let undone = canvas.read_layer(&gpu, doc.current()).unwrap();
    assert_eq!([16, 32, 48].map(|x| pixel(&undone, 64, x, 16)[3]), [0, 0, 0]);
}

#[test]
fn a_dual_brush_in_a_height_mode_leaves_no_clear_pixel_where_both_painted() {
    let Some(gpu) = gpu() else { return };
    let _check = NoErrors(&gpu);
    // dots of 64 strengths, wet edged, through a deep grain taken as a height (which takes most of
    // them to full), all under a second that is full everywhere, by Height and by Linear Height:
    // each dot shows whole (a coverage a rounding past full once gave a clear pixel)
    for mode in [27, 28] {
        let mut doc = Document::new(128, 64);
        let mut canvas = Canvas::new(&gpu, &doc).unwrap();
        let first = StrokeStyle {
            wet_edges: 1.0,
            grain: Some(0),
            grain_mode: procraft_engine::brush::GrainMode::Texturized,
            grain_depth: 1.0,
            grain_scale: 64.0,
            grain_blend: 27,
            ..StrokeStyle::new(StrokeTool::Paint, [0.0, 0.0, 0.0], 1.0)
        };
        let second = procraft_gpu::SecondStroke {
            style: StrokeStyle::new(StrokeTool::Paint, [0.0, 0.0, 0.0], 1.0),
            mode,
            threshold: -1.0,
            classic: false,
        };
        let at = |i: u32| (4 + (i % 16) * 8, 4 + (i / 16) * 8 + 16);
        canvas.begin_dual_stroke(doc.current(), first, second);
        let dots: Vec<Stamp> = (0..64)
            .map(|i| {
                let (x, y) = at(i);
                Stamp::round(Vec2::new(x as f32 + 0.5, y as f32 + 0.5), 3.0, (i + 1) as f32 / 64.0)
            })
            .collect();
        canvas.add_stamps(&dots);
        canvas.add_second_stamps(&[Stamp::round(Vec2::new(64.0, 32.0), 100.0, 1.0)]);
        canvas.end_stroke();
        canvas.render(&gpu, &mut doc, None);
        let layer = canvas.read_layer(&gpu, doc.current()).unwrap();
        let clear: Vec<(u32, u32)> = (12..64)
            .flat_map(|i| {
                let (x, y) = at(i);
                [(x, y), (x + 1, y), (x, y + 1), (x - 1, y), (x, y - 1)]
            })
            .filter(|&(x, y)| pixel(&layer, 128, x, y)[3] == 0)
            .collect();
        assert!(clear.is_empty(), "mode {mode}: clear at {clear:?}");
    }
}

#[test]
fn a_dual_brush_s_second_adds_nothing_where_the_first_is_not() {
    let Some(gpu) = gpu() else { return };
    let _check = NoErrors(&gpu);
    // the first on the right, its second on the left, by Hard Mix, which fills what the two add up
    // to one: where only the second went nothing shows, by Normal it does
    let shown = |mode: u32| {
        let mut doc = Document::new(64, 32);
        let mut canvas = Canvas::new(&gpu, &doc).unwrap();
        let second = procraft_gpu::SecondStroke {
            style: StrokeStyle::new(StrokeTool::Paint, [0.0, 0.0, 0.0], 1.0),
            mode,
            threshold: -1.0,
            classic: false,
        };
        let first = StrokeStyle::new(StrokeTool::Paint, [0.0, 0.0, 0.0], 1.0);
        canvas.begin_dual_stroke(doc.current(), first, second);
        canvas.add_stamps(&[Stamp::round(Vec2::new(40.0, 16.0), 12.0, 1.0)]);
        canvas.add_second_stamps(&[Stamp::round(Vec2::new(24.0, 16.0), 12.0, 1.0)]);
        canvas.end_stroke();
        canvas.render(&gpu, &mut doc, None);
        let layer = canvas.read_layer(&gpu, doc.current()).unwrap();
        [16, 32, 48].map(|x| pixel(&layer, 64, x, 16)[3])
    };
    let hard_mix = shown(17);
    assert!(hard_mix[0] == 0 && hard_mix[1] > 240 && hard_mix[2] > 240, "{hard_mix:?}");
    let normal = shown(0);
    assert!(normal.iter().all(|&a| a > 240), "{normal:?}");
}

#[test]
fn a_dual_brush_s_first_fades_into_its_second_s_colour() {
    let Some(gpu) = gpu() else { return };
    let _check = NoErrors(&gpu);
    // a soft red first inside a wide blue second, by Normal: where the first fades out its colour
    // gives way to the second's as far as the second shows past it, not all at once at its edge
    let laid = |dual: bool| {
        let mut doc = Document::new(64, 32);
        let mut canvas = Canvas::new(&gpu, &doc).unwrap();
        let first = StrokeStyle { hardness: 0.1, ..StrokeStyle::new(StrokeTool::Paint, [1.0, 0.0, 0.0], 1.0) };
        if dual {
            let second = procraft_gpu::SecondStroke {
                style: StrokeStyle::new(StrokeTool::Paint, [0.0, 0.0, 1.0], 1.0),
                mode: 0,
                threshold: -1.0,
                classic: false,
            };
            canvas.begin_dual_stroke(doc.current(), first, second);
            canvas.add_second_stamps(&[Stamp::round(Vec2::new(32.0, 16.0), 30.0, 1.0)]);
        } else {
            canvas.begin_stroke(doc.current(), first);
        }
        canvas.add_stamps(&[Stamp::round(Vec2::new(32.0, 16.0), 12.0, 1.0)]);
        canvas.end_stroke();
        canvas.render(&gpu, &mut doc, None);
        canvas.read_layer(&gpu, doc.current()).unwrap()
    };
    let (alone, both) = (laid(false), laid(true));
    // where the first alone is about half there
    let x = (32..64).find(|&x| pixel(&alone, 64, x, 16)[3] < 140).unwrap();
    let [r, _, b, a] = pixel(&both, 64, x, 16);
    assert!(a > 250, "{a}");
    assert!(r > 60 && b > 60, "red {r} blue {b} at {x}");
    // the first's own colour in its middle, the second's past it (inside the second's edge,
    // which a read of its levels softens a texel and a half each way)
    assert_eq!(pixel(&both, 64, 32, 16), [255, 0, 0, 255]);
    assert_eq!(pixel(&both, 64, 59, 16), [0, 0, 255, 255]);
}

#[test]
fn a_wet_dual_brush_s_first_fades_into_its_second_s_colour() {
    let Some(gpu) = gpu() else { return };
    let _check = NoErrors(&gpu);
    // over red, a soft wet first that lays the red it picks up (no paint of its own), the stroke
    // blue, inside a wide second by Normal: where the first fades out its colour gives way to the
    // second's (the stroke's own) as far as the second shows past it
    let mut doc = Document::new(64, 32);
    let mut canvas = Canvas::new(&gpu, &doc).unwrap();
    canvas.begin_stroke(doc.current(), StrokeStyle::new(StrokeTool::Paint, [1.0, 0.0, 0.0], 1.0));
    canvas.add_stamps(&(0..32).map(|y| dot(Vec2::new(32.0, y as f32), 48.0)).collect::<Vec<_>>());
    canvas.end_stroke();
    canvas.render(&gpu, &mut doc, None);
    let first = StrokeStyle {
        hardness: 0.1,
        wet_pull: Some(0.5),
        dilution: 1.0,
        ..StrokeStyle::new(StrokeTool::Paint, [0.0, 0.0, 1.0], 1.0)
    };
    let second = procraft_gpu::SecondStroke {
        style: StrokeStyle::new(StrokeTool::Paint, [0.0, 0.0, 1.0], 1.0),
        mode: 0,
        threshold: -1.0,
        classic: false,
    };
    canvas.begin_dual_stroke(doc.current(), first, second);
    canvas.add_second_stamps(&[Stamp::round(Vec2::new(32.0, 16.0), 30.0, 1.0)]);
    canvas.add_stamps(&[Stamp::round(Vec2::new(32.0, 16.0), 12.0, 1.0)]);
    canvas.end_stroke();
    canvas.render(&gpu, &mut doc, None);
    let layer = canvas.read_layer(&gpu, doc.current()).unwrap();
    // the first's own (picked up) colour in its middle, the second's past it, and both between
    let [r, _, b, _] = pixel(&layer, 64, 32, 16);
    assert!(r > 200 && b < 60, "middle: red {r} blue {b}");
    assert_eq!(pixel(&layer, 64, 58, 16), [0, 0, 255, 255]);
    // (6 px out the first lays about 0.6: there the colour is about half the way to blue)
    let [r, _, b, a] = pixel(&layer, 64, 38, 16);
    assert!(a > 250 && r > 60 && b > 60, "red {r} blue {b} alpha {a}");
}

/// How a dual brush's first stroke's coverage `a` and its second's `b` combine by dual mode `mode`,
/// worked out here apart from the shaders: the blend modes' own rules on the one channel, the first
/// the backdrop and the second the source, but soft light from a quarter of the way in and hard
/// mix full where vivid light comes to half; the modes that only carry colour leave the first as
/// it is; the two heights cut the first by the second.
fn dual_combined(a: f32, b: f32, mode: u32) -> f32 {
    let burn =
        |a: f32, b: f32| if b <= 0.0 { if a >= 1.0 { 1.0 } else { 0.0 } } else { 1.0 - ((1.0 - a) / b).min(1.0) };
    let dodge = |a: f32, b: f32| if b >= 1.0 { if a > 0.0 { 1.0 } else { 0.0 } } else { (a / (1.0 - b)).min(1.0) };
    let vivid = |a: f32, b: f32| if b < 0.5 { burn(a, 2.0 * b) } else { dodge(a, 2.0 * b - 1.0) };
    let r = match mode {
        0 => a + (1.0 - a) * b,
        1 => a * b,
        2 => a.min(b),
        3 => burn(a, b),
        4 => a + b - 1.0,
        6 => a.max(b),
        7 => a + b - a * b,
        8 => dodge(a, b),
        9 => a + b,
        11 => {
            if a < 0.5 {
                2.0 * a * b
            } else {
                1.0 - 2.0 * (1.0 - a) * (1.0 - b)
            }
        }
        12 => {
            let k = 0.5 * a + 0.25;
            if b < 0.5 { 2.0 * b * k } else { 1.0 - 2.0 * (1.0 - b) * (1.0 - k) }
        }
        13 => {
            if b < 0.5 {
                2.0 * a * b
            } else {
                1.0 - 2.0 * (1.0 - a) * (1.0 - b)
            }
        }
        14 => vivid(a, b),
        15 => a + 2.0 * b - 1.0,
        16 => {
            if b < 0.5 {
                a.min(2.0 * b)
            } else {
                a.max(2.0 * b - 1.0)
            }
        }
        17 => {
            if vivid(a, b) >= 0.5 {
                1.0
            } else {
                0.0
            }
        }
        18 => (a - b).abs(),
        19 => a + b - 2.0 * a * b,
        20 => a - b,
        21 => {
            if b <= 0.0 {
                if a > 0.0 { 1.0 } else { 0.0 }
            } else {
                (a / b).min(1.0)
            }
        }
        27 | 28 => {
            let mid = 2.0 * (0.5 - (a - 0.5).abs());
            let rise = 40.0 * (0.2 - b).max(0.0) * (a.powi(6) + mid.powi(6));
            (rise + 0.5 * a).max((rise - a) * b + 2.0 * a)
        }
        _ => a,
    };
    r.clamp(0.0, 1.0)
}

/// A dual brush's two strokes combine by each dual mode's own rule, dry or wet
/// (paint laid in place): sixteen strengths of the first under a second of a quarter, a half and
/// three quarters, each read where it is laid alone and together.
#[test]
fn a_dual_brush_s_two_strokes_combine_by_each_mode_s_own_rule() {
    let Some(gpu) = gpu() else { return };
    let _check = NoErrors(&gpu);
    let at = |i: u32| Vec2::new(8.0 * i as f32 + 4.5, 16.5);
    let firsts: Vec<Stamp> = (0..16).map(|i| Stamp::round(at(i), 3.0, (i + 1) as f32 / 16.0)).collect();
    let read = |canvas: &mut Canvas, doc: &mut Document| {
        canvas.render(&gpu, doc, None);
        let layer = canvas.read_layer(&gpu, doc.current()).unwrap();
        let alphas: Vec<f32> = (0..16).map(|i| f32::from(pixel(&layer, 128, 8 * i + 4, 16)[3]) / 255.0).collect();
        canvas.undo();
        alphas
    };
    let mut worst = (0.0f32, 0u32, 0.0f32, false);
    for wet in [false, true] {
        let first = StrokeStyle {
            wet_pull: wet.then_some(0.5),
            hardness: 1.0,
            ..StrokeStyle::new(StrokeTool::Paint, [0.0, 0.0, 0.0], 1.0)
        };
        let plain = StrokeStyle { hardness: 1.0, ..StrokeStyle::new(StrokeTool::Paint, [0.0, 0.0, 0.0], 1.0) };
        let mut doc = Document::new(128, 32);
        let mut canvas = Canvas::new(&gpu, &doc).unwrap();
        canvas.begin_stroke(doc.current(), first);
        canvas.add_stamps(&firsts);
        canvas.end_stroke();
        let alone = read(&mut canvas, &mut doc);
        for b in [0.25f32, 0.5, 0.75] {
            let whole = [Stamp::round(Vec2::new(64.0, 16.0), 200.0, b)];
            canvas.begin_stroke(doc.current(), plain);
            canvas.add_stamps(&whole);
            canvas.end_stroke();
            let second_alone = read(&mut canvas, &mut doc)[0];
            for mode in (0..=21).chain([27, 28]) {
                let second = procraft_gpu::SecondStroke { style: plain, mode, threshold: -1.0, classic: false };
                canvas.begin_dual_stroke(doc.current(), first, second);
                canvas.add_second_stamps(&whole);
                canvas.add_stamps(&firsts);
                canvas.end_stroke();
                let both = read(&mut canvas, &mut doc);
                for (i, (&a, &got)) in alone.iter().zip(&both).enumerate() {
                    let want = dual_combined(a, second_alone, mode);
                    // (where a step of a level in either moves the answer by much, it is no test:
                    // the steep dodges and burns, hard mix at its edge)
                    let steep = [-1.0f32, 1.0].iter().any(|d| {
                        let off = 1.0 / 255.0 * d;
                        (dual_combined(a + off, second_alone, mode) - want).abs() > 2.0 / 255.0
                            || (dual_combined(a, second_alone + off, mode) - want).abs() > 2.0 / 255.0
                    });
                    let off = (got - want).abs();
                    if !steep && off > worst.0 {
                        worst = (off, mode, a, wet);
                    }
                    assert!(
                        steep || off <= 3.0 / 255.0,
                        "mode {mode}, wet {wet}: first {a} second {second_alone}: {got} against {want} (stamp {i})"
                    );
                }
            }
        }
    }
    eprintln!("worst off by {:.4} (mode {}, first {}, wet {})", worst.0, worst.1, worst.2, worst.3);
}

/// A wet dual brush's second, wherever it raises how much of the first shows, shows more of the
/// paint the first laid there (the layer goes towards the stroke's mixed colour by the amount the
/// two make together): never the stroke's plain colour, which the first's thin rim once took past
/// four times what it laid, a dark ring of specks round a pale wash.
#[test]
fn a_wet_dual_brush_s_second_shows_more_of_its_wash_never_plain_paint() {
    let Some(gpu) = gpu() else { return };
    let _check = NoErrors(&gpu);
    // the stroke in black: a soft wet first along the middle, inside a wide solid second
    let stroke = |canvas: &mut Canvas, doc: &Document, dilution: f32, mode: u32| {
        let first = StrokeStyle {
            hardness: 0.1,
            wet_pull: Some(0.5),
            dilution,
            ..StrokeStyle::new(StrokeTool::Paint, [0.0, 0.0, 0.0], 1.0)
        };
        let second = procraft_gpu::SecondStroke {
            style: StrokeStyle::new(StrokeTool::Paint, [0.0, 0.0, 0.0], 1.0),
            mode,
            threshold: -1.0,
            classic: false,
        };
        canvas.begin_dual_stroke(doc.current(), first, second);
        canvas.add_second_stamps(&[Stamp::round(Vec2::new(48.0, 24.0), 60.0, 1.0)]);
        canvas.add_stamps(&(0..9).map(|k| dot(Vec2::new(16.0 + k as f32 * 8.0, 24.0), 14.0)).collect::<Vec<_>>());
        canvas.end_stroke();
    };
    // every mode a second can raise the first by: Lighten, Screen, Colour Dodge, Add, Overlay, Soft
    // Light, Hard Light, Vivid Light, Linear Light, Pin Light, Hard Mix, Divide, the two heights
    let raising = [6, 7, 8, 9, 11, 12, 13, 14, 15, 16, 17, 21, 27, 28];
    for mode in raising {
        // water alone (all its paint is what it picks up) over white: the layer stays white
        let mut doc = Document::new(96, 48);
        let mut canvas = Canvas::new(&gpu, &doc).unwrap();
        canvas.begin_stroke(doc.current(), StrokeStyle::new(StrokeTool::Paint, [1.0, 1.0, 1.0], 1.0));
        canvas.add_stamps(&(0..48).map(|y| dot(Vec2::new(48.0, y as f32), 80.0)).collect::<Vec<_>>());
        canvas.end_stroke();
        canvas.render(&gpu, &mut doc, None);
        stroke(&mut canvas, &doc, 1.0, mode);
        canvas.render(&gpu, &mut doc, None);
        let layer = canvas.read_layer(&gpu, doc.current()).unwrap();
        let darkest = layer.chunks(4).map(|p| p[0].min(p[1]).min(p[2])).min().unwrap();
        assert!(darkest >= 250, "mode {mode}: water over white went down to {darkest}");
        // a thin wash over nothing: its rim, raised to full by the second, no stronger than its
        // middle raised to full (its own colour, about a fifth of the paint)
        let mut doc = Document::new(96, 48);
        let mut canvas = Canvas::new(&gpu, &doc).unwrap();
        stroke(&mut canvas, &doc, 0.5, mode);
        canvas.render(&gpu, &mut doc, None);
        let layer = canvas.read_layer(&gpu, doc.current()).unwrap();
        let middle = pixel(&layer, 96, 48, 24)[3];
        let strongest = layer.chunks(4).map(|p| p[3]).max().unwrap();
        eprintln!("mode {mode}: wash middle {middle}, strongest {strongest}");
        assert!(middle > 0 && u32::from(strongest) <= u32::from(middle) + 24, "mode {mode}: {strongest} over {middle}");
    }
}

/// A wet dual brush's first, however thin, shows the colour it mixed at full strength as far as its
/// second raises it, pixel by pixel: a stamp that took a pixel `p` of the way and a second taking
/// it to `c` show the colour a full stamp lays, `c` of the way over the layer; that rise held to
/// `p + min(1, 63.75 p) (c - p)`, so none where nothing was laid and all of it from 4/255 up.
/// Before, past four times what it laid, it showed the wash as laid round about, whose change to
/// the layer, kept to 8 bits, was mostly rounding: specks a dozen levels off.
#[test]
fn a_wet_dual_brush_s_thin_first_raised_by_its_second_shows_its_own_colour_at_full_strength() {
    let backends: Vec<(&str, Gpu)> = [("compute", Gpu::headless()), ("fragments", Gpu::headless_old())]
        .into_iter()
        .filter_map(|(name, gpu)| Some((name, gpu.ok()?)))
        .collect();
    if backends.is_empty() {
        eprintln!("skipped: no GPU");
        return;
    }
    const SIDE: u32 = 64;
    const RADIUS: f32 = 24.0;
    let first = StrokeStyle {
        hardness: 1.0,
        wet_pull: Some(0.5),
        dilution: 0.3,
        ..StrokeStyle::new(StrokeTool::Paint, [0.1, 0.2, 1.0], 1.0)
    };
    let middle = Vec2::new(SIDE as f32 / 2.0, SIDE as f32 / 2.0);
    // the pixels well inside the stamp
    let inside: Vec<(u32, u32)> = (0..SIDE)
        .flat_map(|y| (0..SIDE).map(move |x| (x, y)))
        .filter(|&(x, y)| Vec2::new(x as f32 + 0.5, y as f32 + 0.5).distance(middle) < RADIUS - 3.0)
        .collect();
    for (name, gpu) in &backends {
        let _check = NoErrors(gpu);
        // over white
        let white = |canvas: &mut Canvas, doc: &mut Document| {
            canvas.begin_stroke(doc.current(), StrokeStyle::new(StrokeTool::Paint, [1.0, 1.0, 1.0], 1.0));
            canvas.add_stamps(&[dot(middle, 80.0)]);
            canvas.end_stroke();
            canvas.render(gpu, doc, None);
        };
        // the colour a full stamp lays
        let mut doc = Document::new(SIDE, SIDE);
        let mut canvas = Canvas::new(gpu, &doc).unwrap();
        white(&mut canvas, &mut doc);
        canvas.begin_stroke(doc.current(), first);
        canvas.add_stamps(&[dot(middle, RADIUS)]);
        canvas.end_stroke();
        canvas.render(gpu, &mut doc, None);
        let full = canvas.read_layer(gpu, doc.current()).unwrap();
        let colour = pixel(&full, SIDE, SIDE / 2, SIDE / 2);
        assert!(colour[0] < 230 && colour[2] > 250, "{name}: the full stamp's colour {colour:?}");
        let mut worst = 0u8;
        for p in [2.0f32 / 255.0, 3.0 / 255.0, 0.03, 0.2] {
            // Lighten with a whole second: `c` is 1
            let rise = p + (63.75 * p).min(1.0) * (1.0 - p);
            let second = procraft_gpu::SecondStroke {
                style: StrokeStyle::new(StrokeTool::Paint, [0.0, 0.0, 0.0], 1.0),
                mode: 6,
                threshold: -1.0,
                classic: false,
            };
            let mut doc = Document::new(SIDE, SIDE);
            let mut canvas = Canvas::new(gpu, &doc).unwrap();
            white(&mut canvas, &mut doc);
            canvas.begin_dual_stroke(doc.current(), first, second);
            canvas.add_second_stamps(&[Stamp::round(middle, 60.0, 1.0)]);
            canvas.add_stamps(&[Stamp::round(middle, RADIUS, p)]);
            canvas.end_stroke();
            canvas.render(gpu, &mut doc, None);
            let raised = canvas.read_layer(gpu, doc.current()).unwrap();
            let mut off = 0u8;
            for &(x, y) in &inside {
                let (got, own) = (pixel(&raised, SIDE, x, y), pixel(&full, SIDE, x, y));
                for k in 0..3 {
                    let want = 255.0 + (f32::from(own[k]) - 255.0) * rise;
                    off = off.max((f32::from(got[k]) - want).abs().round() as u8);
                }
            }
            eprintln!("{name}: laid {p:.4}, raised to {rise:.3}: off by at most {off} levels");
            assert!(off <= 3, "{name}: laid {p}, raised to {rise}: off by {off} levels");
            worst = worst.max(off);
        }
        eprintln!("{name}: worst {worst} levels over {} pixels", inside.len());
    }
}

/// A dry first laid in place, raised by its second well past what it laid at its soft rim, shows its
/// own plain colour there whatever the layer under it: over stripes of red and blue a column wide
/// (where an average of what the paint changed, near and far, would bring the stripes in).
#[test]
fn a_dual_brush_s_dry_paint_raised_past_what_it_laid_is_its_own_colour_over_any_layer() {
    let Some(gpu) = gpu() else { return };
    let _check = NoErrors(&gpu);
    let mut doc = Document::new(48, 48);
    let mut canvas = Canvas::new(&gpu, &doc).unwrap();
    for (x, colour) in (0..48).map(|x| (x, if x % 2 == 0 { [1.0, 0.0, 0.0] } else { [0.0, 0.0, 1.0] })) {
        canvas.begin_stroke(doc.current(), StrokeStyle::new(StrokeTool::Paint, colour, 1.0));
        canvas.add_stamps(&(0..48).map(|y| dot(Vec2::new(x as f32 + 0.5, y as f32 + 0.5), 0.5)).collect::<Vec<_>>());
        canvas.end_stroke();
    }
    canvas.render(&gpu, &mut doc, None);
    let first = StrokeStyle {
        rendering: Rendering::Gradual,
        laid_in_place: true,
        hardness: 0.1,
        ..StrokeStyle::new(StrokeTool::Paint, [0.0, 1.0, 0.0], 1.0)
    };
    // Lighten by a full second: the first shows whole wherever it laid enough to be raised whole
    let second = procraft_gpu::SecondStroke {
        style: StrokeStyle::new(StrokeTool::Paint, [0.0, 1.0, 0.0], 1.0),
        mode: 6,
        threshold: -1.0,
        classic: false,
    };
    canvas.begin_dual_stroke(doc.current(), first, second);
    canvas.add_second_stamps(&[Stamp::round(Vec2::new(24.0, 24.0), 40.0, 1.0)]);
    canvas.add_stamps(&[Stamp::round(Vec2::new(24.0, 24.0), 12.0, 1.0)]);
    canvas.end_stroke();
    canvas.render(&gpu, &mut doc, None);
    let layer = canvas.read_layer(&gpu, doc.current()).unwrap();
    // the rim 9.5 to 10.5 out, where the soft first laid about a tenth (raised tenfold)
    let mut worst = [0u8, 255, 0];
    for y in 0..48u32 {
        for x in 0..48u32 {
            let d = (x as f32 + 0.5 - 24.0).hypot(y as f32 + 0.5 - 24.0);
            if (9.5..=10.5).contains(&d) {
                let [r, g, b, _] = pixel(&layer, 48, x, y);
                worst = [worst[0].max(r), worst[1].min(g), worst[2].max(b)];
            }
        }
    }
    assert!(worst[0] <= 6 && worst[1] >= 249 && worst[2] <= 6, "the rim strayed from green to {worst:?}");
}

/// A dual brush's second shows past its first's stamps as the stroke is drawn, and stays there as
/// it is kept: ended with only the rest, or laid whole again (its first changed at the end), paint
/// built up in the stroke or laid in place wet. Where only the second reaches, what is kept is what
/// showed.
#[test]
fn a_dual_brush_s_second_past_its_first_is_kept_as_it_showed() {
    let Some(gpu) = gpu() else { return };
    let _check = NoErrors(&gpu);
    let built = StrokeStyle { hardness: 0.1, ..StrokeStyle::new(StrokeTool::Paint, [1.0, 0.0, 0.0], 1.0) };
    let wet = StrokeStyle { wet_pull: Some(0.5), dilution: 0.3, ..built };
    let firsts: Vec<Stamp> = (0..6).map(|i| Stamp::round(Vec2::new(20.0 + i as f32 * 4.0, 16.0), 8.0, 0.8)).collect();
    let seconds: Vec<Stamp> = (0..6).map(|i| Stamp::round(Vec2::new(20.0 + i as f32 * 4.0, 16.0), 26.0, 1.0)).collect();
    for (name, first) in [("built up", built), ("wet", wet)] {
        for laid_again in [false, true] {
            let mut doc = Document::new(96, 32);
            let mut canvas = Canvas::new(&gpu, &doc).unwrap();
            let second = procraft_gpu::SecondStroke {
                style: StrokeStyle::new(StrokeTool::Paint, [0.0, 0.0, 1.0], 1.0),
                mode: 0,
                threshold: -1.0,
                classic: false,
            };
            canvas.begin_dual_stroke(doc.current(), first, second);
            for k in 0..firsts.len() {
                canvas.add_second_stamps(&seconds[k..=k]);
                canvas.add_stamps(&firsts[k..=k]);
            }
            canvas.render(&gpu, &mut doc, None);
            let shown = canvas.read_composite(&gpu).unwrap();
            // ended as a stroke ends: its final form given whole (the first's last stamp fainter,
            // when laid again)
            let mut last = firsts.clone();
            if laid_again && let Some(s) = last.first_mut() {
                s.alpha = 0.5;
            }
            canvas.replace_second_stamps(&seconds);
            canvas.replace_stamps(&last);
            canvas.end_stroke();
            canvas.render(&gpu, &mut doc, None);
            let kept = canvas.read_composite(&gpu).unwrap();
            // past the first's stamps (they reach x 48), within the second's (to x 66)
            for x in [54, 58, 62] {
                let (a, b) = (pixel(&shown, 96, x, 16), pixel(&kept, 96, x, 16));
                assert!(a != [255, 255, 255, 255], "{name}: the second shows at x {x} as drawn: {a:?}");
                assert_eq!(a, b, "{name} (laid again {laid_again}): kept at x {x} as it showed");
            }
        }
    }
}

#[test]
fn a_classic_normal_combine_keeps_the_first_s_colour_whole_beside_the_second_s_share() {
    let Some(gpu) = gpu() else { return };
    let _check = NoErrors(&gpu);
    // a soft red first inside a wide blue second, by Normal, plain or as the classic combine has
    // it: where the first fades out, the classic one adds the second's share of blue to all of
    // the red, where the plain one gives up as much red for it
    let laid = |classic: bool| {
        let mut doc = Document::new(64, 32);
        let mut canvas = Canvas::new(&gpu, &doc).unwrap();
        let first = StrokeStyle { hardness: 0.1, ..StrokeStyle::new(StrokeTool::Paint, [1.0, 0.0, 0.0], 1.0) };
        let second = procraft_gpu::SecondStroke {
            style: StrokeStyle::new(StrokeTool::Paint, [0.0, 0.0, 1.0], 1.0),
            mode: 0,
            threshold: -1.0,
            classic,
        };
        canvas.begin_dual_stroke(doc.current(), first, second);
        canvas.add_second_stamps(&[Stamp::round(Vec2::new(32.0, 16.0), 30.0, 1.0)]);
        canvas.add_stamps(&[Stamp::round(Vec2::new(32.0, 16.0), 12.0, 1.0)]);
        canvas.end_stroke();
        canvas.render(&gpu, &mut doc, None);
        canvas.read_layer(&gpu, doc.current()).unwrap()
    };
    let (plain, classic) = (laid(false), laid(true));
    // 6 px out the first lays about half: there the plain combine is about half red, half blue,
    // the classic one two parts red to one blue
    let ([r, _, b, a], [cr, _, cb, ca]) = (pixel(&plain, 64, 38, 16), pixel(&classic, 64, 38, 16));
    assert!(a > 250 && ca > 250, "{a} {ca}");
    assert!(cr > r + 20 && cb + 20 < b, "plain {r}/{b}, classic {cr}/{cb}");
    // its middle and past it, the same
    for x in [32, 60] {
        assert_eq!(pixel(&classic, 64, x, 16), pixel(&plain, 64, x, 16), "at {x}");
    }
}

#[test]
fn a_wet_classic_normal_combine_adds_the_paint_as_laid_and_the_second_s_share() {
    let Some(gpu) = gpu() else { return };
    let _check = NoErrors(&gpu);
    // over red, a soft wet first that lays the red it picks up, the stroke blue, inside a wide
    // second by Normal, plain or as the classic combine has it: the classic one adds up the paint
    // as laid, by how much was, and the blue, by the second's share; where the second is whole
    // that is the plain one's mix, where it is partial the blue counts for more
    let laid = |classic: bool, second_alpha: f32| {
        let mut doc = Document::new(64, 32);
        let mut canvas = Canvas::new(&gpu, &doc).unwrap();
        canvas.begin_stroke(doc.current(), StrokeStyle::new(StrokeTool::Paint, [1.0, 0.0, 0.0], 1.0));
        canvas.add_stamps(&(0..32).map(|y| dot(Vec2::new(32.0, y as f32), 48.0)).collect::<Vec<_>>());
        canvas.end_stroke();
        canvas.render(&gpu, &mut doc, None);
        let first = StrokeStyle {
            hardness: 0.1,
            wet_pull: Some(0.5),
            dilution: 1.0,
            ..StrokeStyle::new(StrokeTool::Paint, [0.0, 0.0, 1.0], 1.0)
        };
        let second = procraft_gpu::SecondStroke {
            style: StrokeStyle::new(StrokeTool::Paint, [0.0, 0.0, 1.0], 1.0),
            mode: 0,
            threshold: -1.0,
            classic,
        };
        canvas.begin_dual_stroke(doc.current(), first, second);
        canvas.add_second_stamps(&[Stamp::round(Vec2::new(32.0, 16.0), 30.0, second_alpha)]);
        canvas.add_stamps(&[Stamp::round(Vec2::new(32.0, 16.0), 12.0, 1.0)]);
        canvas.end_stroke();
        canvas.render(&gpu, &mut doc, None);
        let layer = canvas.read_layer(&gpu, doc.current()).unwrap();
        pixel(&layer, 64, 38, 16)
    };
    let (plain, classic) = (laid(false, 1.0), laid(true, 1.0));
    assert!(plain.iter().zip(classic).all(|(p, c)| p.abs_diff(c) <= 1), "{plain:?} {classic:?}");
    let (plain, classic) = (laid(false, 0.5), laid(true, 0.5));
    assert!(classic[2] > plain[2] + 4 && classic[0] + 4 < plain[0], "{plain:?} {classic:?}");
}

#[test]
fn a_glaze_shows_its_wet_paint_only_as_far_as_its_own_build_up() {
    let Some(gpu) = gpu() else { return };
    let _check = NoErrors(&gpu);
    // twenty half-strong wet stamps over one spot, a frame apart, each laying fresh black paint:
    // built up, the spot goes all but solid; the Light Glaze shows no more than its strongest
    // stamp, the Uniform Glaze no more than its transfer
    let spot = |rendering: Rendering, alpha: f32, transfer: f32| {
        let mut doc = Document::new(64, 32);
        let mut canvas = Canvas::new(&gpu, &doc).unwrap();
        let wet = StrokeStyle {
            wet_pull: Some(0.0),
            load: 1.0,
            grade: 1.0,
            rendering,
            ..StrokeStyle::new(StrokeTool::Paint, [0.0, 0.0, 0.0], 1.0)
        };
        canvas.begin_stroke(doc.current(), wet);
        canvas.add_stamps(
            &(0..20)
                .map(|i| Stamp {
                    time_ms: f64::from(i) * 20.0,
                    transfer,
                    ..Stamp::round(Vec2::new(32.0, 16.0), 10.0, alpha)
                })
                .collect::<Vec<_>>(),
        );
        canvas.end_stroke();
        canvas.render(&gpu, &mut doc, None);
        let layer = canvas.read_layer(&gpu, doc.current()).unwrap();
        pixel(&layer, 64, 32, 16)[3]
    };
    let built = spot(Rendering::BuildUp, 0.5, 1.0);
    assert!(built > 245, "{built}");
    let strongest = spot(Rendering::Strongest, 0.5, 1.0);
    assert!((120..=136).contains(&strongest), "{strongest}");
    let capped = spot(Rendering::Capped, 1.0, 0.4);
    assert!((94..=110).contains(&capped), "{capped}");
}

#[test]
fn modulated_wet_paint_lays_a_pixel_once() {
    let Some(gpu) = gpu() else { return };
    let _check = NoErrors(&gpu);
    // a long wet stroke whose charge runs out: building up, its later stamps keep laying the
    // paint they drag along over pixels already painted; building up by what is left (the
    // modulated mode), a pixel takes paint only from the first stamps to reach it, so the stroke
    // falls away towards its fresh paint
    let late = |rendering: Rendering| {
        let mut doc = Document::new(400, 32);
        let mut canvas = Canvas::new(&gpu, &doc).unwrap();
        let wet = StrokeStyle {
            wet_pull: Some(0.8),
            dilution: 0.8,
            load: 0.45,
            grade: 1.0,
            rendering,
            ..StrokeStyle::new(StrokeTool::Paint, [0.0, 0.0, 0.0], 1.0)
        };
        canvas.begin_stroke(doc.current(), wet);
        canvas.add_stamps(
            &(0..760)
                .map(|i| Stamp {
                    time_ms: f64::from(i),
                    distance: i as f32 * 0.5,
                    ..Stamp::round(Vec2::new(10.0 + i as f32 * 0.5, 16.0), 10.0, 1.0)
                })
                .collect::<Vec<_>>(),
        );
        canvas.end_stroke();
        canvas.render(&gpu, &mut doc, None);
        let layer = canvas.read_layer(&gpu, doc.current()).unwrap();
        (pixel(&layer, 400, 20, 16)[3], pixel(&layer, 400, 350, 16)[3])
    };
    let (built, kept) = (late(Rendering::BuildUp), late(Rendering::Gradual));
    assert!(built.0 > 100 && kept.0 > 100, "{built:?} {kept:?}");
    assert!(u16::from(kept.1) + 20 < u16::from(built.1), "{built:?} {kept:?}");
}

#[test]
fn the_wet_mix_blur_softens_what_a_smudge_lays_down() {
    let Some(gpu) = gpu() else { return };
    let _check = NoErrors(&gpu);
    // black on the left of x = 32, clear on the right; one smudge stamp over the edge lays back
    // what it picked up: the edge as sharp as it was, or blurred as far as the blur says
    let smudged = |blur: f32| {
        let mut doc = Document::new(64, 64);
        let mut canvas = Canvas::new(&gpu, &doc).unwrap();
        canvas.begin_stroke(doc.current(), StrokeStyle::new(StrokeTool::Paint, [0.0; 3], 1.0));
        canvas.add_stamps(&(0..64).map(|y| dot(Vec2::new(-8.0, y as f32), 40.0)).collect::<Vec<_>>());
        canvas.end_stroke();
        let smudge = StrokeStyle { blur, ..StrokeStyle::new(StrokeTool::Smudge, [0.0; 3], 1.0) };
        canvas.begin_stroke(doc.current(), smudge);
        canvas.add_stamps(&[dot(Vec2::new(32.0, 32.0), 16.0)]);
        canvas.end_stroke();
        canvas.render(&gpu, &mut doc, None);
        let layer = canvas.read_layer(&gpu, doc.current()).unwrap();
        (pixel(&layer, 64, 28, 32)[3], pixel(&layer, 64, 36, 32)[3])
    };
    let (inside, outside) = smudged(0.0);
    assert!(inside >= 250 && outside <= 5, "unblurred: {inside} {outside}");
    // a little blur is under a pixel's sigma: still sharp
    let (inside, outside) = smudged(0.1);
    assert!(inside >= 245 && outside <= 10, "a little: {inside} {outside}");
    // the whole blur spreads the edge across the stamp
    let (inside, outside) = smudged(1.0);
    assert!(inside < 230 && outside > 25, "blurred: {inside} {outside}");
}

#[test]
fn a_stamp_picking_up_behind_it_moves_what_lay_under_the_last() {
    let Some(gpu) = gpu() else { return };
    let _check = NoErrors(&gpu);
    // red on the left of x = 32, clear on the right; a smudge whose first stamp (laying nothing)
    // lies at one place and whose next lies at another, each picking up behind it
    let moved_from = |pick: PickUp, from: f32, to: f32| {
        let mut doc = Document::new(96, 64);
        let mut canvas = Canvas::new(&gpu, &doc).unwrap();
        canvas.begin_stroke(doc.current(), StrokeStyle::new(StrokeTool::Paint, [1.0, 0.0, 0.0], 1.0));
        canvas.add_stamps(&(0..64).map(|y| dot(Vec2::new(-8.0, y as f32), 40.0)).collect::<Vec<_>>());
        canvas.end_stroke();
        canvas.begin_stroke(doc.current(), StrokeStyle::new(StrokeTool::Smudge, [0.0, 0.0, 1.0], 1.0));
        let first = Stamp { alpha: 0.0, pick_up: Some(pick), ..dot(Vec2::new(from, 32.0), 8.0) };
        let next = Stamp { pick_up: Some(pick), ..dot(Vec2::new(to, 32.0), 8.0) };
        canvas.add_stamps(&[first, next]);
        canvas.end_stroke();
        canvas.render(&gpu, &mut doc, None);
        let layer = canvas.read_layer(&gpu, doc.current()).unwrap();
        (pixel(&layer, 96, to as u32, 32), pixel(&layer, 96, from as u32, 32))
    };
    // from the red into the clear
    let moved = |pick: PickUp| moved_from(pick, 16.0, 60.0);
    let clear = PickUp::default();
    // smeared: the red laid where it was clear, and where the first lay left as it was
    let (smeared, first) = moved(PickUp { over: false, ..clear });
    assert!(smeared[0] > 240 && smeared[2] < 16 && smeared[3] > 240, "{smeared:?}");
    assert!(first[0] > 240 && first[3] > 240, "{first:?}");
    // half the stroke's colour (blue) mixed in
    let (mixed, _) = moved(PickUp { paint_share: 0.5, ..clear });
    assert!(mixed[0].abs_diff(128) <= 12 && mixed[2].abs_diff(128) <= 12 && mixed[3] > 240, "{mixed:?}");
    // clear paint (an erasing brush's) mixed in: half the red taken away
    let (thinned, _) = moved(PickUp { paint_share: 0.5, clear: true, ..clear });
    assert!(thinned[3].abs_diff(128) <= 12 && thinned[2] < 16 && thinned[0] > 100, "{thinned:?}");
    // its own colour (green) a quarter opaque, laid in place over the red: the red thinned to a
    // quarter, green
    let own = PickUp { paint_share: 1.0, paint: Some([0.0, 1.0, 0.0]), thin: 0.75, here: true, ..clear };
    let (thin, _) = moved_from(own, 60.0, 16.0);
    assert!(thin[3].abs_diff(64) <= 12 && thin[1].abs_diff(thin[3]) <= 4 && thin[0] < 16, "{thin:?}");
    // the clear smeared into the red: in its place it clears it, laid over it the red stays
    let (cleared, _) = moved_from(clear, 60.0, 16.0);
    assert!(cleared[3] < 16, "{cleared:?}");
    let (kept, _) = moved_from(PickUp { over: true, ..clear }, 60.0, 16.0);
    assert!(kept[0] > 240 && kept[3] > 240, "{kept:?}");
    // dulled to one colour, then a quarter of its own colour (green) mixed in
    let (dulled, _) =
        moved(PickUp { paint_share: 0.25, paint: Some([0.0, 1.0, 0.0]), dull: Some((1.0, true)), ..clear });
    assert!(dulled[0].abs_diff(191) <= 12 && dulled[1].abs_diff(64) <= 12 && dulled[3] > 240, "{dulled:?}");
    // picking up where it lies: made one colour, the colour under its middle, wherever the last lay
    let here = PickUp { dull: Some((0.0, false)), here: true, ..clear };
    let (red, _) = moved_from(here, 60.0, 20.0);
    assert!(red[0] > 240 && red[3] > 240, "{red:?}");
    let (none, _) = moved_from(here, 20.0, 60.0);
    assert!(none[3] < 16, "{none:?}");
}

#[test]
fn a_stamp_picks_up_from_elsewhere_through_a_warp_or_blurred() {
    let Some(gpu) = gpu() else { return };
    let _check = NoErrors(&gpu);
    // red on the left of x = 32, clear on the right; one stamp picking up its own way
    let laid = |pick: PickUp, at: f32| {
        let mut doc = Document::new(96, 64);
        let mut canvas = Canvas::new(&gpu, &doc).unwrap();
        canvas.begin_stroke(doc.current(), StrokeStyle::new(StrokeTool::Paint, [1.0, 0.0, 0.0], 1.0));
        canvas.add_stamps(&(0..64).map(|y| dot(Vec2::new(-8.0, y as f32), 40.0)).collect::<Vec<_>>());
        canvas.end_stroke();
        canvas.begin_stroke(doc.current(), StrokeStyle::new(StrokeTool::Smudge, [0.0, 0.0, 1.0], 1.0));
        canvas.add_stamps(&[Stamp { pick_up: Some(pick), ..dot(Vec2::new(at, 32.0), 8.0) }]);
        canvas.end_stroke();
        canvas.render(&gpu, &mut doc, None);
        canvas.read_layer(&gpu, doc.current()).unwrap()
    };
    // a clone: the red 44 pixels to its left laid where it lies, over what is there
    let clone = PickUp { from: Some([-44.0, 0.0]), over: true, before: true, ..PickUp::default() };
    let cloned = pixel(&laid(clone, 60.0), 96, 60, 32);
    assert!(cloned[0] > 240 && cloned[2] < 16 && cloned[3] > 240, "{cloned:?}");
    // where the red's edge is along the middle row
    let edge = |layer: &[u8]| (20..48).find(|&x| pixel(layer, 96, x, 32)[3] < 128).unwrap_or(0);
    let here = PickUp { here: true, ..PickUp::default() };
    let plain = edge(&laid(here, 32.0));
    assert!((31..=33).contains(&plain), "{plain}");
    // shifted: what lies to the left taken at the middle, the edge moved right
    let shift = Warp { kind: WarpKind::Shift, amount: 1.0, shift: [6.0, 0.0], nearest: false };
    let moved = edge(&laid(PickUp { warp: Some(shift), ..here }, 32.0));
    assert!(moved >= plain + 2, "{plain} {moved}");
    // grown: the middle drawn from nearer it, the edge pushed out from the middle at 36
    let grow = Warp { kind: WarpKind::Scale, amount: 2.0, shift: [0.0; 2], nearest: false };
    let grown = edge(&laid(PickUp { warp: Some(grow), ..here }, 36.0));
    assert!(grown < plain, "{plain} {grown}");
    // blurred: the edge under it softened
    let blurred = laid(PickUp { blur: 0.5, ..here }, 32.0);
    let (inside, outside) = (pixel(&blurred, 96, 29, 32)[3], pixel(&blurred, 96, 35, 32)[3]);
    assert!(inside < 245 && outside > 10, "{inside} {outside}");
}

#[test]
fn a_smudge_from_the_image_picks_up_the_layers_under_its_own() {
    let Some(gpu) = gpu() else { return };
    let _check = NoErrors(&gpu);
    // red on the left of the layer below; a smudge on an empty layer over it, its first stamp in
    // the red, its next in the clear, picking up behind it
    let laid = |from_image: bool| {
        let mut doc = Document::new(96, 64);
        let mut canvas = Canvas::new(&gpu, &doc).unwrap();
        let below = doc.current();
        canvas.begin_stroke(below, StrokeStyle::new(StrokeTool::Paint, [1.0, 0.0, 0.0], 1.0));
        canvas.add_stamps(&(0..64).map(|y| dot(Vec2::new(-8.0, y as f32), 40.0)).collect::<Vec<_>>());
        canvas.end_stroke();
        let top = doc.add_layer();
        canvas.render(&gpu, &mut doc, None);
        let pick = PickUp::default();
        let mut style = StrokeStyle::new(StrokeTool::Smudge, [0.0, 0.0, 1.0], 1.0);
        style.from_image = from_image;
        canvas.begin_stroke(top, style);
        let first = Stamp { alpha: 0.0, pick_up: Some(pick), ..dot(Vec2::new(16.0, 32.0), 8.0) };
        let next = Stamp { pick_up: Some(pick), ..dot(Vec2::new(60.0, 32.0), 8.0) };
        canvas.add_stamps(&[first, next]);
        canvas.end_stroke();
        canvas.render(&gpu, &mut doc, None);
        pixel(&canvas.read_layer(&gpu, top).unwrap(), 96, 60, 32)
    };
    // from its own layer: nothing there to move
    let own = laid(false);
    assert!(own[3] < 16, "{own:?}");
    // from the image: the red below moved onto its layer
    let image = laid(true);
    assert!(image[0] > 240 && image[2] < 16 && image[3] > 240, "{image:?}");
}

#[test]
fn a_smudge_carries_fine_detail_without_blurring_it() {
    let Some(gpu) = gpu() else { return };
    let _check = NoErrors(&gpu);
    // a thin line down the middle; what a smudge carries is a pixel a cell, moving a whole pixel
    // at a time, so nothing it picks up and lays back down is resampled on the way
    let mut doc = Document::new(128, 128);
    let mut canvas = Canvas::new(&gpu, &doc).unwrap();
    canvas.begin_stroke(doc.current(), StrokeStyle::new(StrokeTool::Paint, [0.0; 3], 1.0));
    canvas.add_stamps(&(0..128).map(|y| dot(Vec2::new(64.0, y as f32), 1.0)).collect::<Vec<_>>());
    canvas.end_stroke();
    canvas.render(&gpu, &mut doc, None);
    let id = doc.current();
    let line = |canvas: &Canvas| {
        let layer = canvas.read_layer(&gpu, id).unwrap();
        (60..68).map(|x| pixel(&layer, 128, x, 64)[3]).collect::<Vec<_>>()
    };
    let lost = |a: &[u8], b: &[u8]| a.iter().zip(b).map(|(a, b)| a.abs_diff(*b)).max().unwrap_or(0);
    let before = line(&canvas);
    // a big stamp held over it, twice (the second lays back what the first picked up)
    canvas.begin_stroke(id, StrokeStyle::new(StrokeTool::Smudge, [0.0; 3], 1.0));
    canvas.add_stamps(&[dot(Vec2::new(64.0, 64.0), 48.0), dot(Vec2::new(64.0, 64.0), 48.0)]);
    canvas.end_stroke();
    canvas.render(&gpu, &mut doc, None);
    let held = line(&canvas);
    assert!(lost(&before, &held) <= 2, "{before:?} {held:?}");
    canvas.undo();
    // a stroke along the line, its stamps anywhere between pixels: the line stays as sharp
    canvas.begin_stroke(id, StrokeStyle::new(StrokeTool::Smudge, [0.0; 3], 1.0));
    canvas.add_stamps(&(0..120).map(|i| dot(Vec2::new(64.3, 20.0 + i as f32 * 0.73), 12.0)).collect::<Vec<_>>());
    canvas.end_stroke();
    canvas.render(&gpu, &mut doc, None);
    let along = line(&canvas);
    assert!(lost(&before, &along) <= 4, "{before:?} {along:?}");
}

#[test]
fn a_smudge_wider_than_what_it_carries_still_drags_colour() {
    let Some(gpu) = gpu() else { return };
    let _check = NoErrors(&gpu);
    // red on the left, blue on the right; a stamp wider than the carried grid (more than a pixel
    // a cell) dragged from the red into the blue takes red along
    let mut doc = Document::new(512, 128);
    let mut canvas = Canvas::new(&gpu, &doc).unwrap();
    for (rgb, x) in [([1.0, 0.0, 0.0], 128.0), ([0.0, 0.0, 1.0], 384.0)] {
        canvas.begin_stroke(doc.current(), StrokeStyle::new(StrokeTool::Paint, rgb, 1.0));
        canvas.add_stamps(&(0..128).map(|y| dot(Vec2::new(x, y as f32), 128.0)).collect::<Vec<_>>());
        canvas.end_stroke();
    }
    canvas.begin_stroke(doc.current(), StrokeStyle::new(StrokeTool::Smudge, [0.0; 3], 1.0));
    canvas.add_stamps(&(0..40).map(|i| dot(Vec2::new(200.0 + i as f32 * 2.0, 64.0), 150.0)).collect::<Vec<_>>());
    canvas.end_stroke();
    canvas.render(&gpu, &mut doc, None);
    let layer = canvas.read_layer(&gpu, doc.current()).unwrap();
    let dragged = pixel(&layer, 512, 290, 64);
    assert!(dragged[0] > 60, "red carried into the blue: {dragged:?}");
}

/// The smudge's diameter in the tests of how far it drags colour.
const SMUDGE_D: f32 = 32.0;

/// A hard round smudge `SMUDGE_D` pixels across, stamped every 2.5% of it at `speed` diameters a
/// second with smudge pull `pull`, from a diameter inside an orange band out across its edge to
/// eight diameters past it, the stamps given `at_once` at a time (a render after each). Returns the
/// layer before and after, and the edge's row (alpha only) from the edge on.
fn smudged_out_of_a_band(gpu: &Gpu, pull: f32, speed: f32, at_once: usize) -> (Vec<u8>, Vec<u8>, Vec<u8>) {
    let d = SMUDGE_D;
    let edge = 2.0 * d;
    let (width, height) = ((edge + 10.0 * d) as u32, (3.0 * d) as u32);
    let mut doc = Document::new(width, height);
    let mut canvas = Canvas::new(gpu, &doc).unwrap();
    canvas.begin_stroke(doc.current(), StrokeStyle::new(StrokeTool::Paint, [1.0, 0.54, 0.28], 1.0));
    canvas.add_stamps(&(0..height).map(|y| dot(Vec2::new(edge - 2.0 * d, y as f32), 2.0 * d)).collect::<Vec<_>>());
    canvas.end_stroke();
    canvas.render(gpu, &mut doc, None);
    let before = canvas.read_layer(gpu, doc.current()).unwrap();
    canvas.begin_stroke(doc.current(), StrokeStyle { pull, ..StrokeStyle::new(StrokeTool::Smudge, [0.0; 3], 1.0) });
    let step = 0.025 * d;
    let y = height as f32 / 2.0;
    let stamps: Vec<Stamp> = (0..=(9.0 * d / step) as usize)
        .map(|i| {
            let along = i as f32 * step;
            Stamp {
                time_ms: f64::from(along / (speed * d)) * 1000.0,
                distance: along,
                ..dot(Vec2::new(edge - d + along, y), d / 2.0)
            }
        })
        .collect();
    for some in stamps.chunks(at_once) {
        canvas.add_stamps(some);
        canvas.render(gpu, &mut doc, None);
    }
    canvas.end_stroke();
    canvas.render(gpu, &mut doc, None);
    let after = canvas.read_layer(gpu, doc.current()).unwrap();
    let row = (edge as u32..width).map(|x| pixel(&after, width, x, y as u32)[3]).collect();
    (before, after, row)
}

/// How far along `row` (pixels from the edge) the colour first falls under `share`, in diameters.
fn reach(row: &[u8], share: f32) -> f32 {
    row.iter().position(|&a| f32::from(a) < share * 255.0).unwrap_or(row.len()) as f32 / SMUDGE_D
}

#[test]
fn the_smudge_pull_sets_how_far_a_smudge_drags_colour() {
    let Some(gpu) = gpu() else { return };
    let _check = NoErrors(&gpu);
    // no pull: each stamp picks up what is under it and lays it back where it was
    let (before, after, _) = smudged_out_of_a_band(&gpu, 0.0, 15.0, usize::MAX);
    let moved = before.iter().zip(&after).map(|(a, b)| a.abs_diff(*b)).max().unwrap_or(0);
    assert!(moved <= 1, "no pull moved paint by {moved}");
    // more pull, farther
    let reaches: Vec<(f32, f32)> = [0.25, 0.5, 0.75, 1.0]
        .iter()
        .map(|&pull| {
            let (_, _, row) = smudged_out_of_a_band(&gpu, pull, 15.0, usize::MAX);
            (reach(&row, 0.9), reach(&row, 0.5))
        })
        .collect();
    assert!(reaches.windows(2).all(|w| w[0].1 < w[1].1), "{reaches:?}");
    // a new brush's pull (its default) keeps the colour whole for two to three diameters past
    // the edge, and half of it for four and a half to almost six
    let (whole, half) = reaches[2];
    assert!((2.0..3.0).contains(&whole) && (4.5..5.75).contains(&half), "{whole} {half}");
    // all the pull: the colour goes all the way to the stroke's end
    assert!(reaches[3].0 > 8.0, "{reaches:?}");
}

#[test]
fn a_slower_smudge_drags_colour_farther() {
    let Some(gpu) = gpu() else { return };
    let _check = NoErrors(&gpu);
    // the stamps of a display frame pick up from the layer as the frame before left it: the
    // fewer of them a frame (the slower the stroke), the more of what the brush just laid each
    // picks up again
    let whole = |speed: f32| reach(&smudged_out_of_a_band(&gpu, 0.75, speed, usize::MAX).2, 0.9);
    let (slow, fast) = (whole(5.0), whole(15.0));
    assert!(slow > fast + 2.0, "{slow} {fast}");
}

#[test]
fn a_smudge_laid_a_render_at_a_time_is_the_smudge_laid_whole() {
    let Some(gpu) = gpu() else { return };
    let _check = NoErrors(&gpu);
    // a display frame's stamps coming over several renders still pick up from the layer as the
    // frame before left it
    let (_, whole, _) = smudged_out_of_a_band(&gpu, 0.75, 15.0, usize::MAX);
    let (_, piece_by_piece, _) = smudged_out_of_a_band(&gpu, 0.75, 15.0, 3);
    assert!(whole == piece_by_piece, "the smudge came out differently laid a render at a time");
}

#[test]
fn a_wet_stroke_redrawn_whole_is_laid_once() {
    let Some(gpu) = gpu() else { return };
    let _check = NoErrors(&gpu);
    // faint stamps along a line, drawn live and then redrawn whole (as a stroke's end does), or
    // only drawn whole: the same paint either way, the faint stamps adding up as they should
    let stamps: Vec<Stamp> = (0..200).map(|i| Stamp::round(Vec2::new(4.0 + i as f32 * 0.3, 32.0), 6.0, 0.01)).collect();
    let paint = |live: bool| {
        let mut doc = Document::new(64, 64);
        let mut canvas = Canvas::new(&gpu, &doc).unwrap();
        let wet = StrokeStyle { wet_pull: Some(0.0), ..StrokeStyle::new(StrokeTool::Paint, [1.0, 1.0, 1.0], 1.0) };
        canvas.begin_stroke(doc.current(), wet);
        if live {
            canvas.add_stamps(&stamps);
        }
        canvas.replace_stamps(&stamps);
        canvas.end_stroke();
        canvas.render(&gpu, &mut doc, None);
        pixel(&canvas.read_layer(&gpu, doc.current()).unwrap(), 64, 32, 32)[3]
    };
    let (once, redrawn) = (paint(false), paint(true));
    assert!(once.abs_diff(redrawn) <= 2, "{once} {redrawn}");
    // about 40 stamps over the middle at 1% each
    let expected = 255.0 * (1.0 - 0.99f32.powf(12.0 * 1.0 / 0.3));
    assert!((f32::from(once) - expected).abs() < 8.0, "{once} {expected}");
}

/// A stroke redrawn from scratch more than once before a render (a shape dragged about faster
/// than frames come) is laid as its last drawing alone: the pixels that drawn once makes, and
/// none of the work of those before it.
#[test]
fn a_stroke_redrawn_twice_before_a_render_lays_only_the_last() {
    let Some(gpu) = gpu() else { return };
    let _check = NoErrors(&gpu);
    let line = |y: f32| -> Vec<Stamp> {
        (0..40)
            .map(|i| Stamp {
                time_ms: f64::from(i) * 4.0,
                distance: i as f32,
                ..Stamp::round(Vec2::new(12.0 + i as f32, y), 5.0, 0.5)
            })
            .collect()
    };
    let (first, last) = (line(20.0), line(44.0));
    let blue = StrokeStyle::new(StrokeTool::Paint, [0.2, 0.4, 0.8], 1.0);
    // built up in the stroke texture, and wet paint laid in place
    for style in [blue, StrokeStyle { wet_pull: Some(0.85), dilution: 0.5, load: 0.1, ..blue }] {
        let laid = |drawings: &[&[Stamp]]| {
            let mut doc = Document::new(64, 64);
            let mut canvas = Canvas::new(&gpu, &doc).unwrap();
            canvas.render(&gpu, &mut doc, None);
            // a piece sent for each stamp: the pieces count the stamps laid
            canvas.set_work_at_once(1);
            canvas.begin_stroke(doc.current(), style);
            for stamps in drawings {
                canvas.replace_stamps(stamps);
            }
            let sent = canvas.pieces_sent();
            canvas.render(&gpu, &mut doc, None);
            let pieces = canvas.pieces_sent() - sent;
            canvas.end_stroke();
            canvas.render(&gpu, &mut doc, None);
            (canvas.read_layer(&gpu, doc.current()).unwrap(), pieces)
        };
        let (once, once_pieces) = laid(&[&last]);
        let (twice, twice_pieces) = laid(&[&first, &last]);
        let wet = style.in_place();
        assert!(once == twice, "wet {wet}: laid twice, it came out differently");
        assert_eq!(twice_pieces, once_pieces, "wet {wet}: the first drawing was laid too");
    }
}

#[test]
fn a_wet_dual_shape_drops_obsolete_redraws_and_preserves_the_final_paint() {
    let Some(gpu) = gpu() else { return };
    let _check = NoErrors(&gpu);
    let paint = StrokeStyle::new(StrokeTool::Paint, [0.2, 0.4, 0.8], 1.0);
    let wet = StrokeStyle { wet_pull: Some(0.85), wet_from_before: true, dilution: 0.5, load: 0.1, ..paint };
    let second = procraft_gpu::SecondStroke { style: paint, mode: 0, threshold: -1.0, classic: false };
    let line = |y: f32, radius: f32| -> Vec<Stamp> {
        (0..40)
            .map(|i| Stamp {
                time_ms: f64::from(i) * 4.0,
                distance: i as f32,
                ..Stamp::round(Vec2::new(12.0 + i as f32, y), radius, 0.5)
            })
            .collect()
    };
    let coverage: Vec<u8> = (0..64 * 64).map(|i| if i % 64 < 24 { 0 } else { 190 }).collect();
    for selection in [None, Some(coverage.as_slice())] {
        let draw = |moves: &[(f32, bool)], redraw: bool| {
            let mut doc = Document::new(64, 64);
            let mut canvas = Canvas::new(&gpu, &doc).unwrap();
            canvas.fill_layer(doc.current(), [164, 92, 72]);
            canvas.render_finished(&gpu, &mut doc);
            canvas.set_selection(&gpu, selection);
            canvas.set_work_at_once(1);
            canvas.set_rewinds(false, None);
            canvas.begin_dual_stroke(doc.current(), wet, second);
            for &(y, show) in moves {
                let first = line(y, 8.0);
                let second = line(y + 2.0, 5.0);
                if redraw {
                    canvas.replace_shape_stamps(&first, Some(&second));
                } else {
                    canvas.add_second_stamps(&second);
                    canvas.add_stamps(&first);
                }
                if show {
                    canvas.render_finished(&gpu, &mut doc);
                }
            }
            let sent = canvas.pieces_sent();
            canvas.render_finished(&gpu, &mut doc);
            let pieces = canvas.pieces_sent() - sent;
            canvas.end_stroke();
            canvas.render_finished(&gpu, &mut doc);
            (canvas.read_layer(&gpu, doc.current()).unwrap(), pieces)
        };
        let (pixels, pieces) = draw(&[(44.0, false)], true);
        let (ordinary, _) = draw(&[(44.0, false)], false);
        assert!(ordinary == pixels, "batching layer synthesis during a redraw should produce the same pixels");
        let (queued, queued_pieces) = draw(&[(14.0, false), (39.0, false), (44.0, false)], true);
        assert!(queued == pixels);
        assert_eq!(queued_pieces, pieces, "only the final outline should reach the GPU");
        let (restored, _) = draw(&[(39.0, true), (14.0, false), (44.0, false)], true);
        assert!(restored == pixels, "redrawing over reused tiles should produce the same pixels");
    }
}

#[test]
fn a_wet_dual_tip_crossing_a_tile_edge_leaves_the_original_stroke_intact() {
    let Some(gpu) = gpu() else { return };
    let _check = NoErrors(&gpu);
    let paint = StrokeStyle::new(StrokeTool::Paint, [0.2, 0.4, 0.8], 1.0);
    let wet = StrokeStyle { wet_pull: Some(0.75), dilution: 0.5, ..paint };
    let second = procraft_gpu::SecondStroke { style: paint, mode: 0, threshold: -1.0, classic: false };
    let draw = |preview: bool| {
        let mut doc = Document::new(536, 100);
        let mut canvas = Canvas::new(&gpu, &doc).unwrap();
        canvas.fill_layer(doc.current(), [176, 92, 57]);
        canvas.render_finished(&gpu, &mut doc);
        canvas.set_smudge_tiles(Some(256));
        canvas.begin_dual_stroke(doc.current(), wet, second);
        let stamp = |x, time_ms| Stamp { time_ms, ..Stamp::round(Vec2::new(x, 50.0), 18.0, 0.7) };
        let start = [stamp(215.0, 0.0), stamp(229.0, 20.0), stamp(248.0, 40.0)];
        canvas.add_second_stamps(&start);
        canvas.add_stamps(&start);
        canvas.render_finished(&gpu, &mut doc);
        if preview && canvas.shows_in_place_tip() {
            let before = canvas.read_layer(&gpu, doc.current()).unwrap();
            canvas.set_in_place_tip(&[stamp(260.0, 45.0)], &[stamp(292.0, 47.0)]);
            canvas.render_finished(&gpu, &mut doc);
            assert!(canvas.read_layer(&gpu, doc.current()).unwrap() != before, "the live tip should be visible");
        }
        let last = [stamp(247.0, 60.0), stamp(255.0, 80.0)];
        canvas.add_second_stamps(&last);
        canvas.add_stamps(&last);
        canvas.end_stroke();
        canvas.render_finished(&gpu, &mut doc);
        canvas.read_layer(&gpu, doc.current()).unwrap()
    };
    assert!(draw(true) == draw(false), "removing the live tip changed the committed stroke");
}

#[test]
fn resident_wet_paint_matches_windows_through_a_tip_redraw_and_undo() {
    let Some(gpu) = gpu() else { return };
    if !gpu.device.features().contains(wgpu::Features::TEXTURE_ADAPTER_SPECIFIC_FORMAT_FEATURES)
        || gpu.device.limits().max_storage_textures_per_shader_stage < 4
    {
        return;
    }
    let _check = NoErrors(&gpu);
    let size = (536, 160);
    let paint = StrokeStyle::new(StrokeTool::Paint, [0.15, 0.36, 0.8], 0.85);
    let wet = StrokeStyle { wet_pull: Some(0.72), dilution: 0.54, load: 0.13, ..paint };
    let second = procraft_gpu::SecondStroke { style: paint, mode: 0, threshold: -1.0, classic: false };
    let stamps = |x: f32, y: f32, start: f64| -> Vec<Stamp> {
        (0..21)
            .map(|i| Stamp {
                time_ms: start + f64::from(i) * 4.0,
                distance: i as f32 * 4.0,
                ..Stamp::round(Vec2::new(x + i as f32 * 4.0, y), 29.0, 0.57)
            })
            .collect()
    };
    let selection: Vec<_> = (0..size.0 * size.1)
        .map(|i| {
            if i % size.0 > 264 {
                172
            } else if i / size.0 > 86 {
                0
            } else {
                255
            }
        })
        .collect();
    let draw = |textures: bool, masked: bool| {
        let mut doc = Document::new(size.0, size.1);
        let mut canvas = Canvas::new(&gpu, &doc).unwrap();
        let layer = doc.current();
        canvas.set_wet_textures(textures);
        canvas.set_smudge_tiles(Some(256));
        canvas.set_work_at_once(1 << 19);
        canvas.fill_layer(layer, [156, 92, 54]);
        canvas.render_finished(&gpu, &mut doc);
        canvas.begin_stroke(layer, style(StrokeTool::Paint, 0.7));
        canvas.add_stamps(&[dot(Vec2::new(262.0, 56.0), 30.0)]);
        canvas.end_stroke();
        canvas.render_finished(&gpu, &mut doc);
        canvas.set_selection(&gpu, masked.then_some(selection.as_slice()));

        canvas.begin_dual_stroke(layer, wet, second);
        let first = stamps(197.0, 50.0, 0.0);
        canvas.add_second_stamps(&first);
        canvas.add_stamps(&first);
        canvas.render_finished(&gpu, &mut doc);
        assert_eq!(canvas.uses_wet_textures(), textures);
        let mut captures = vec![canvas.read_layer(&gpu, layer).unwrap()];

        let tip = stamps(265.0, 77.0, 84.0);
        canvas.set_in_place_tip(&tip, &tip);
        canvas.render_finished(&gpu, &mut doc);
        captures.push(canvas.read_layer(&gpu, layer).unwrap());

        for y in [75.0, 41.0] {
            canvas.replace_shape_stamps(&stamps(218.0, y, 0.0), Some(&stamps(225.0, y + 5.0, 0.0)));
            canvas.render_finished(&gpu, &mut doc);
            captures.push(canvas.read_layer(&gpu, layer).unwrap());
        }
        canvas.end_stroke();
        canvas.render_finished(&gpu, &mut doc);
        captures.push(canvas.read_layer(&gpu, layer).unwrap());
        canvas.undo();
        canvas.render_finished(&gpu, &mut doc);
        captures.push(canvas.read_layer(&gpu, layer).unwrap());
        canvas.redo();
        canvas.render_finished(&gpu, &mut doc);
        captures.push(canvas.read_layer(&gpu, layer).unwrap());
        captures
    };
    for masked in [false, true] {
        for (frame, (resident, window)) in draw(true, masked).into_iter().zip(draw(false, masked)).enumerate() {
            assert!(resident == window, "paint differed at frame {frame}, selection {masked}");
        }
    }
}

#[test]
fn wet_paint_region_grows_on_a_large_canvas_and_can_return_to_windows() {
    let Some(gpu) = gpu() else { return };
    if !gpu.device.features().contains(wgpu::Features::TEXTURE_ADAPTER_SPECIFIC_FORMAT_FEATURES)
        || gpu.device.limits().max_storage_textures_per_shader_stage < 4
    {
        return;
    }
    let _check = NoErrors(&gpu);
    let draw = |resident| {
        let mut doc = Document::new(4704, 1264);
        let layer = doc.current();
        let mut canvas = Canvas::new(&gpu, &doc).unwrap();
        canvas.set_wet_textures(resident);
        canvas.set_smudge_tiles(Some(256));
        canvas.fill_layer(layer, [126, 91, 56]);
        canvas.render_finished(&gpu, &mut doc);
        let paint = StrokeStyle::new(StrokeTool::Paint, [0.12, 0.4, 0.8], 0.7);
        let wet = StrokeStyle { wet_pull: Some(0.72), dilution: 0.54, load: 0.13, ..paint };
        let tip = procraft_gpu::SecondStroke { style: paint, mode: 0, threshold: -1.0, classic: false };
        canvas.begin_dual_stroke(layer, wet, tip);
        for (phase, (x, y)) in [(4590.0, 1150.0), (2550.0, 860.0), (60.0, 70.0)].into_iter().enumerate() {
            let stamps: Vec<_> = (0..9)
                .map(|i| Stamp {
                    time_ms: phase as f64 * 64.0 + f64::from(i) * 5.0,
                    distance: i as f32 * 4.0,
                    ..Stamp::round(Vec2::new(x + i as f32 * 4.0, y), 21.0, 0.68)
                })
                .collect();
            canvas.add_second_stamps(&stamps);
            canvas.add_stamps(&stamps);
            canvas.render_finished(&gpu, &mut doc);
            assert_eq!(canvas.uses_wet_textures(), resident && phase < 2, "phase {phase}");
        }
        canvas.end_stroke();
        canvas.render_finished(&gpu, &mut doc);
        let image = canvas.read_layer(&gpu, layer).unwrap();
        canvas.undo();
        canvas.render_finished(&gpu, &mut doc);
        assert!(canvas.read_layer(&gpu, layer).unwrap().as_chunks::<4>().0.iter().all(|p| *p == [126, 91, 56, 255]));
        image
    };
    assert!(draw(true) == draw(false), "moving into and out of the resident region changed the painted layer");
}

/// A stroke redrawn whole as it ends, its stamps laid so far still at its start, lays only those
/// after them (a long stroke of wet paint took a tenth of a second at the lift), and comes out as
/// laid whole; with one of them changed (an end taper reaching back), it is laid whole again.
#[test]
fn a_stroke_ended_as_it_was_laid_lays_only_its_end() {
    let Some(gpu) = gpu() else { return };
    let _check = NoErrors(&gpu);
    let stamps = |n: usize| -> Vec<Stamp> {
        (0..n)
            .map(|i| Stamp {
                time_ms: i as f64 * 3.0,
                ..Stamp::round(Vec2::new(20.0 + i as f32 * 0.6, 40.0 + (i as f32 * 0.2).sin() * 20.0), 9.0, 0.4)
            })
            .collect()
    };
    let wet = StrokeStyle {
        wet_pull: Some(0.85),
        dilution: 0.5,
        load: 0.1,
        ..StrokeStyle::new(StrokeTool::Paint, [0.9, 0.2, 0.1], 1.0)
    };
    let styles = [("paint", StrokeStyle::new(StrokeTool::Paint, [0.1, 0.4, 0.9], 0.7)), ("wet paint", wet)];
    for (name, stroke) in styles {
        // drawn as it comes over a few renders, then ended with `last`; or laid whole at once
        let laid = |last: Option<&[Stamp]>| {
            let mut doc = Document::new(128, 96);
            let mut canvas = Canvas::new(&gpu, &doc).unwrap();
            canvas.set_work_at_once(1);
            canvas.begin_stroke(doc.current(), StrokeStyle::new(StrokeTool::Paint, [0.5, 0.6, 0.2], 1.0));
            canvas.add_stamps(&(0..96).map(|y| dot(Vec2::new(64.0, y as f32), 18.0)).collect::<Vec<_>>());
            canvas.end_stroke();
            canvas.render(&gpu, &mut doc, None);
            canvas.begin_stroke(doc.current(), stroke);
            let all = stamps(140);
            match last {
                Some(last) => {
                    for piece in all.get(..100).unwrap_or_default().chunks(25) {
                        canvas.add_stamps(piece);
                        canvas.render(&gpu, &mut doc, None);
                    }
                    let before = canvas.pieces_sent();
                    canvas.replace_stamps(last);
                    canvas.end_stroke();
                    canvas.render(&gpu, &mut doc, None);
                    (canvas.read_layer(&gpu, doc.current()).unwrap(), canvas.pieces_sent() - before)
                }
                None => {
                    canvas.add_stamps(&all);
                    canvas.end_stroke();
                    canvas.render(&gpu, &mut doc, None);
                    (canvas.read_layer(&gpu, doc.current()).unwrap(), 0)
                }
            }
        };
        let (whole, _) = laid(None);
        let (ended, sent) = laid(Some(&stamps(140)));
        assert!(ended == whole, "{name}: ended differently from laid whole");
        assert!(sent < 100, "{name}: {sent} pieces for the 40 stamps at the end");
        // the first stamp fainter at the end: all of it again, and as it ends
        let mut changed = stamps(140);
        if let Some(first) = changed.first_mut() {
            first.alpha = 0.1;
        }
        let (ended, sent) = laid(Some(&changed));
        assert!(sent > 100, "{name}: {sent} pieces, not the whole stroke again");
        let (before, _) = laid(None);
        assert!(ended != before, "{name}: the changed stamp shows");
    }
}

#[test]
fn wet_paint_thins_as_its_charge_runs_out() {
    let Some(gpu) = gpu() else { return };
    let _check = NoErrors(&gpu);
    // all water, loaded at a half: along an empty layer the paint goes on thinner as it goes
    let mut doc = Document::new(64, 64);
    let mut canvas = Canvas::new(&gpu, &doc).unwrap();
    let wet = StrokeStyle {
        wet_pull: Some(0.75),
        dilution: 1.0,
        load: 0.5,
        ..StrokeStyle::new(StrokeTool::Paint, [1.0, 1.0, 1.0], 1.0)
    };
    canvas.begin_stroke(doc.current(), wet);
    canvas.add_stamps(
        &(0..140).map(|i| Stamp::round(Vec2::new(4.0 + i as f32 * 0.4, 32.0), 4.0, 0.1)).collect::<Vec<_>>(),
    );
    canvas.end_stroke();
    canvas.render(&gpu, &mut doc, None);
    let layer = canvas.read_layer(&gpu, doc.current()).unwrap();
    let (start, end) = (pixel(&layer, 64, 10, 32), pixel(&layer, 64, 54, 32));
    assert!(end[3] > 0 && end[3] + 20 < start[3], "{start:?} {end:?}");
}

#[test]
fn wet_attack_puts_more_paint_over_what_is_there() {
    let Some(gpu) = gpu() else { return };
    let _check = NoErrors(&gpu);
    let glaze = |attack: f32| {
        let mut doc = Document::new(64, 64);
        let mut canvas = Canvas::new(&gpu, &doc).unwrap();
        canvas.begin_stroke(doc.current(), StrokeStyle::new(StrokeTool::Paint, [0.5, 0.5, 0.5], 1.0));
        canvas.add_stamps(&(0..64).map(|y| dot(Vec2::new(32.0, y as f32), 8.0)).collect::<Vec<_>>());
        canvas.end_stroke();
        // all water, so the paint goes on only as far as the attack puts it
        let wet = StrokeStyle {
            wet_pull: Some(0.85),
            dilution: 1.0,
            attack,
            ..StrokeStyle::new(StrokeTool::Paint, [1.0, 1.0, 1.0], 1.0)
        };
        canvas.begin_stroke(doc.current(), wet);
        canvas.add_stamps(
            &(0..60).map(|i| Stamp::round(Vec2::new(10.0 + i as f32 * 0.7, 32.0), 4.0, 0.5)).collect::<Vec<_>>(),
        );
        canvas.end_stroke();
        canvas.render(&gpu, &mut doc, None);
        pixel(&canvas.read_layer(&gpu, doc.current()).unwrap(), 64, 32, 32)[0]
    };
    let soft = glaze(0.0);
    let hard = glaze(1.0);
    // nearly the paint, a little of the grey under it picked up on the way
    assert!(hard > soft, "attack {hard} vs none {soft}");
    assert!(hard >= 235, "attack {hard} vs none {soft}");
}

#[test]
fn wet_paint_runs_out_with_the_path_not_with_how_far_jitter_threw_its_stamps() {
    let Some(gpu) = gpu() else { return };
    let _check = NoErrors(&gpu);
    // the same path, its stamps kept on it or thrown from side to side
    let far_end = |thrown: f32| {
        let mut doc = Document::new(256, 64);
        let mut canvas = Canvas::new(&gpu, &doc).unwrap();
        let wet = StrokeStyle {
            wet_pull: Some(0.9),
            dilution: 0.8,
            load: 0.5,
            ..StrokeStyle::new(StrokeTool::Paint, [0.0, 0.0, 0.0], 1.0)
        };
        canvas.begin_stroke(doc.current(), wet);
        let stamps: Vec<Stamp> = (0..400)
            .map(|i| {
                let y = 32.0 + if i % 2 == 0 { thrown } else { -thrown };
                Stamp {
                    time_ms: f64::from(i),
                    distance: i as f32 * 0.5,
                    ..Stamp::round(Vec2::new(20.0 + i as f32 * 0.5, y), 16.0, 1.0)
                }
            })
            .collect();
        canvas.add_stamps(&stamps);
        canvas.end_stroke();
        canvas.render(&gpu, &mut doc, None);
        let layer = canvas.read_layer(&gpu, doc.current()).unwrap();
        pixel(&layer, 256, 210, 32)[3]
    };
    let (kept, thrown) = (far_end(0.0), far_end(8.0));
    assert!(kept.abs_diff(thrown) < 10, "{kept} {thrown}");
}

/// Stripes four texels wide over an image 1024 a side, and a brush with the same at the size of
/// the brush images, where four pixels are one texel.
fn striped_shape() -> (Vec<u8>, Brush) {
    let side = 1024usize;
    let stripes = (0..side * side).map(|i| if (i % side / 4).is_multiple_of(2) { 255 } else { 0 }).collect();
    let small = (0..TEXTURE_SIZE * TEXTURE_SIZE).map(|i| if i.is_multiple_of(2) { 255 } else { 0 }).collect();
    let shape = Shape { source: Source::new(small), ..Shape::default() };
    (stripes, Brush { shape, ..Brush::round_pen() })
}

/// How many of a row's pixels are neither paint nor bare: a magnified shape's blur.
fn in_between(values: impl Iterator<Item = u8>) -> usize {
    values.filter(|a| (40..215).contains(a)).count()
}

#[test]
fn a_shape_at_its_own_size_stays_sharp_where_the_brush_images_would_be_magnified() {
    let Some(gpu) = gpu() else { return };
    let _check = NoErrors(&gpu);
    let (stripes, brush) = striped_shape();
    let row = |wet_pull: Option<f32>, own: bool| {
        let mut doc = Document::new(1100, 64);
        let mut canvas = Canvas::new(&gpu, &doc).unwrap();
        let mut style = StrokeStyle { wet_pull, ..style(StrokeTool::Paint, 1.0) };
        canvas.use_sources(&gpu, &mut style, &brush);
        if own {
            canvas.use_full_shape(&gpu, &mut style, 7, 1024, &stripes);
        }
        canvas.begin_stroke(doc.current(), style);
        canvas.add_stamps(&[Stamp::round(Vec2::new(550.0, 32.0), 512.0, 1.0)]);
        canvas.end_stroke();
        canvas.render(&gpu, &mut doc, None);
        let layer = canvas.read_layer(&gpu, doc.current()).unwrap();
        in_between((200..900).map(|x| pixel(&layer, 1100, x, 32)[3]))
    };
    // laid by the stamp pipeline, and wet
    for wet_pull in [None, Some(0.5)] {
        let (sharp, magnified) = (row(wet_pull, true), row(wet_pull, false));
        assert!(magnified > 300 && sharp * 3 < magnified, "{wet_pull:?}: {sharp} {magnified}");
    }
}

/// Strands of fur over an image `SIDE` square: lines `STRAND_WIDTH` texels wide, `STRAND_GAP` apart
/// across, leaning `STRAND_LEAN` across for each texel down (a little off upright).
const SIDE: usize = 1024;
const STRAND_WIDTH: f32 = 3.0;
const STRAND_GAP: f32 = 64.0;
const STRAND_LEAN: f32 = 0.36;

fn fur_strands() -> Vec<u8> {
    (0..SIDE * SIDE)
        .map(|i| {
            let (x, y) = ((i % SIDE) as f32 + 0.5, (i / SIDE) as f32 + 0.5);
            if (x - y * STRAND_LEAN).rem_euclid(STRAND_GAP) < STRAND_WIDTH { 255 } else { 0 }
        })
        .collect()
}

/// One stamp of [`fur_strands`] at `center`, `radius` across and squashed to `roundness`, turned
/// `angle`, laid by the stamp pipeline or as wet paint: the layer's coverage, 0..255.
fn fur_stamp(gpu: &Gpu, side: u32, stamp: Stamp, wet: bool, filtering: u32) -> Vec<u8> {
    let mut doc = Document::new(side, side);
    let mut canvas = Canvas::new(gpu, &doc).unwrap();
    let (stamp_sharp, cap) = match filtering {
        0 => (true, 5.0),
        1 => (false, 4.0),
        _ => (false, 5.0),
    };
    let mut style = StrokeStyle {
        shape_sharp: stamp_sharp,
        shape_lod_cap: cap,
        wet_pull: wet.then_some(0.5),
        dilution: 0.0,
        load: 1.0,
        ..style(StrokeTool::Paint, 1.0)
    };
    canvas.use_full_shape(gpu, &mut style, 7, SIDE as u32, &fur_strands());
    canvas.begin_stroke(doc.current(), style);
    canvas.add_stamps(&[stamp]);
    canvas.end_stroke();
    canvas.render(gpu, &mut doc, None);
    canvas.read_layer(gpu, doc.current()).unwrap().as_chunks::<4>().0.iter().map(|p| p[3]).collect()
}

/// What a strand of a [`fur_stamp`] shows along it, at the pixels it passes through (half a pixel's
/// steps, the stamp's edges left out): how many dashes it breaks into (runs of pixels with more than
/// a quarter of the strand's mean paint), how blotchy it is (the paint's spread over its mean) and
/// its mean paint (0..255).
#[derive(Clone, Copy, Default)]
struct Along {
    dashes: f32,
    blotchy: f32,
    paint: f32,
}

/// [`Along`] for the GPU's `coverage` of a [`fur_stamp`] (canvas `side` square), and for the stamp
/// worked out exactly (each pixel's share of strands, 16 × 16 points a pixel), each the strands'
/// mean; and how many strands, those wholly inside the stamp.
fn strands_along(coverage: &[u8], side: u32, stamp: &Stamp) -> (Along, Along, usize) {
    const QUAD_REACH: f32 = std::f32::consts::FRAC_1_SQRT_2;
    let half = Vec2::new(stamp.radius + QUAD_REACH, stamp.radius * stamp.roundness + QUAD_REACH);
    let (c, s) = (stamp.angle.cos(), stamp.angle.sin());
    let n = SIDE as f32;
    // a texel place (across, down) of the image to the canvas point it is drawn at, and back
    let to_canvas = |u: f32, v: f32| {
        let local = Vec2::new((u / n - 0.5) * 2.0 * half.x, (v / n - 0.5) * 2.0 * half.y);
        stamp.center + Vec2::new(local.x * c - local.y * s, local.x * s + local.y * c)
    };
    let to_image = |p: Vec2| {
        let d = p - stamp.center;
        let local = Vec2::new(d.x * c + d.y * s, -d.x * s + d.y * c);
        ((local.x / (2.0 * half.x) + 0.5) * n, (local.y / (2.0 * half.y) + 0.5) * n)
    };
    let exact = |x: i64, y: i64| -> f32 {
        let mut on = 0;
        for k in 0..256 {
            let p = Vec2::new(
                x as f32 + (k % 16) as f32 / 16.0 + 1.0 / 32.0,
                y as f32 + (k / 16) as f32 / 16.0 + 1.0 / 32.0,
            );
            let (u, v) = to_image(p);
            if (0.0..n).contains(&u)
                && (0.0..n).contains(&v)
                && (u - v * STRAND_LEAN).rem_euclid(STRAND_GAP) < STRAND_WIDTH
            {
                on += 1;
            }
        }
        on as f32 / 256.0 * 255.0
    };
    let along = |values: &[f32]| {
        let mean = values.iter().sum::<f32>() / values.len().max(1) as f32;
        let spread = (values.iter().map(|a| (a - mean) * (a - mean)).sum::<f32>() / values.len().max(1) as f32).sqrt();
        let (mut runs, mut on) = (0, false);
        for &a in values {
            if a > 0.25 * mean && !on {
                runs += 1;
            }
            on = a > 0.25 * mean;
        }
        Along { dashes: runs as f32, blotchy: spread / mean.max(1e-3), paint: mean }
    };
    // the image's steps down a strand that move half a pixel along it on the canvas
    let step = 0.5 / (STRAND_LEAN * 2.0 * half.x / n).hypot(2.0 * half.y / n);
    let (mut gpu, mut truth, mut strands) = (Along::default(), Along::default(), 0usize);
    let mut first = STRAND_WIDTH * 0.5;
    while first < n {
        // (wholly inside the image from its top to its bottom)
        if first + n * STRAND_LEAN < n {
            let (mut got, mut want) = (Vec::new(), Vec::new());
            let mut v = 0.05 * n;
            while v < 0.95 * n {
                let p = to_canvas(first + v * STRAND_LEAN, v);
                let (x, y) = (p.x.floor() as i64, p.y.floor() as i64);
                if (0..i64::from(side)).contains(&x) && (0..i64::from(side)).contains(&y) {
                    got.push(f32::from(coverage[(y * i64::from(side) + x) as usize]));
                    want.push(exact(x, y));
                }
                v += step;
            }
            for (sum, one) in [(&mut gpu, along(&got)), (&mut truth, along(&want))] {
                sum.dashes += one.dashes;
                sum.blotchy += one.blotchy;
                sum.paint += one.paint;
            }
            strands += 1;
        }
        first += STRAND_GAP;
    }
    let mean = |a: Along| {
        let k = strands.max(1) as f32;
        Along { dashes: a.dashes / k, blotchy: a.blotchy / k, paint: a.paint / k }
    };
    (mean(gpu), mean(truth), strands)
}

/// A brush's shape squashed by its roundness is read from the mip level its squeezed height needs,
/// not the one its width needs: its thin strands stay whole lines (fainter, as thin as they are)
/// rather than breaking into dashes and dots, dry or wet, however the stamp is turned, and no
/// blotchier along them than the stamp worked out exactly. Read unfiltered they break up, as they
/// should. The strands keep their paint: as much ink as the image's share of strands over the
/// stamp's square. (Read at its width's level, a stamp squashed to a twentieth, as a fur brush's,
/// broke each strand into 28 dashes, blotchy 1.45 against exactly 0.24; to an eighth, into 20; to
/// a fifth, into 11.)
#[test]
fn a_squashed_shape_s_thin_strands_stay_whole_lines() {
    let Some(gpu) = gpu() else { return };
    let _check = NoErrors(&gpu);
    let side = 320u32;
    let mut wrong = Vec::new();
    println!("roundness angle   wet filtering | dashes blotchy paint | exact: dashes blotchy paint | ink / image's");
    for (roundness, angle) in [(0.05, 0.2), (0.12, 0.0), (0.2, 0.6), (0.35, -1.2), (1.0, 0.3)] {
        let stamp =
            Stamp { angle, roundness, ..Stamp::round(Vec2::new(side as f32 * 0.5, side as f32 * 0.5), 120.0, 1.0) };
        for wet in [false, true] {
            for filtering in [2, 1, 0] {
                let coverage = fur_stamp(&gpu, side, stamp, wet, filtering);
                let (got, exact, strands) = strands_along(&coverage, side, &stamp);
                let ink: f64 = coverage.iter().map(|&a| f64::from(a) / 255.0).sum();
                let reach = std::f64::consts::FRAC_1_SQRT_2;
                let quad = 4.0 * (120.0 + reach) * (120.0 * f64::from(roundness) + reach);
                let share = ink / (quad * f64::from(STRAND_WIDTH / STRAND_GAP));
                println!(
                    "{roundness:9.2} {angle:5.1} {wet:5} {filtering:9} | {:6.2} {:7.2} {:5.1} | {:13.2} {:7.2} {:5.1} | {share:5.2}",
                    got.dashes, got.blotchy, got.paint, exact.dashes, exact.blotchy, exact.paint
                );
                assert!(strands >= 8, "{strands} strands followed");
                if filtering > 0 && (got.dashes > 1.2 || got.blotchy > exact.blotchy * 1.25) {
                    wrong.push(format!(
                        "roundness {roundness} angle {angle} wet {wet} filtering {filtering}: {} dashes a strand, blotchy {} (exactly {})",
                        got.dashes, got.blotchy, exact.blotchy
                    ));
                }
                // (wet paint lays less than all of its load)
                let least = if wet { 0.5 } else { 0.85 };
                if filtering > 0 && !(least..1.15).contains(&share) {
                    wrong.push(format!("roundness {roundness} angle {angle} wet {wet}: ink {share}"));
                }
            }
        }
    }
    assert!(wrong.is_empty(), "{wrong:#?}");
}

/// Work a render holds back (no more of a stroke's stamps than it takes at once) is laid by renders
/// after it one after another: hundreds of a stroke's lots laid at once by a render that shows
/// nothing, on a thread of a small stack, come out as laid a render a lot, and the stack holds.
/// Each was laid within the one before, and the stack overflowed.
#[test]
fn hundreds_of_lots_held_back_are_laid_one_render_after_another() {
    let Some(gpu) = gpu() else { return };
    let _check = NoErrors(&gpu);
    let lots = 400;
    let laid = |at_once: bool| {
        let gpu = gpu.clone();
        std::thread::Builder::new()
            .stack_size(1 << 20)
            .spawn(move || {
                let mut doc = Document::new(256, 64);
                let mut canvas = Canvas::new(&gpu, &doc).unwrap();
                canvas.set_stamps_at_once(1);
                canvas.begin_stroke(doc.current(), style(StrokeTool::Paint, 0.2));
                for k in 0..lots {
                    let x = 8.0 + 240.0 * k as f32 / lots as f32;
                    canvas.add_stamps(&[Stamp::round(Vec2::new(x, 32.0), 6.0, 1.0)]);
                    if !at_once {
                        canvas.render(&gpu, &mut doc, None);
                    }
                }
                canvas.end_stroke();
                canvas.render(&gpu, &mut doc, None);
                canvas.read_layer(&gpu, doc.current()).unwrap()
            })
            .unwrap()
            .join()
            .expect("the render overflowed its thread's stack")
    };
    let (at_once, a_lot_a_render) = (laid(true), laid(false));
    assert!(at_once.iter().skip(3).step_by(4).filter(|&&a| a > 0).count() > 1000, "little laid");
    assert!(at_once == a_lot_a_render, "laid otherwise at once");
}

/// A stroke's own images given just before the render that lays it (a picture of the user's own
/// for its shape, a brush file's shape at its own size: put on the GPU by that render) lay it as
/// images put there by a render before it do: wet paint and dry, in runs and a stamp a dispatch (as
/// an Adreno's OpenGL lays wet paint), three times each. Printed: how many rows came out otherwise.
#[test]
fn images_given_just_before_the_render_lay_as_images_put_up_by_a_render_before() {
    let Some(gpu) = gpu() else { return };
    let _check = NoErrors(&gpu);
    let n = TEXTURE_SIZE;
    let small: Vec<u8> = (0..n * n).map(|i| if (i % n / 8 + i / n / 8).is_multiple_of(2) { 255 } else { 40 }).collect();
    let side = n * 4;
    let big: Vec<u8> = (0..side * side).map(|i| small[(i / side / 4) * n + i % side / 4]).collect();
    let brush = Brush { shape: Shape { source: Source::new(small), ..Shape::default() }, ..Brush::round_pen() };
    let row = |wet_pull: Option<f32>, by_stamp: bool, early: bool| {
        let mut doc = Document::new(256, 256);
        let mut canvas = Canvas::new(&gpu, &doc).unwrap();
        canvas.lay_stamp_by_stamp(by_stamp);
        let mut style = StrokeStyle { wet_pull, shape_lod_cap: 4.0, ..style(StrokeTool::Paint, 1.0) };
        canvas.use_sources(&gpu, &mut style, &brush);
        canvas.use_full_shape(&gpu, &mut style, 7, side as u32, &big);
        if early {
            canvas.render(&gpu, &mut doc, None);
        }
        canvas.begin_stroke(doc.current(), style);
        canvas.add_stamps(&[Stamp::round(Vec2::new(128.0, 128.0), 100.0, 1.0)]);
        canvas.add_stamps(&[Stamp::round(Vec2::new(150.0, 120.0), 40.0, 1.0)]);
        canvas.end_stroke();
        canvas.render(&gpu, &mut doc, None);
        canvas.read_layer(&gpu, doc.current()).unwrap()
    };
    let mut off = Vec::new();
    for wet_pull in [None, Some(0.5)] {
        for by_stamp in [false, true] {
            for _ in 0..3 {
                let (given, put) = (row(wet_pull, by_stamp, false), row(wet_pull, by_stamp, true));
                assert!(put.iter().skip(3).step_by(4).any(|&a| a > 0), "nothing laid");
                let most = given.iter().zip(&put).map(|(a, b)| a.abs_diff(*b)).max().unwrap_or(0);
                if most > 0 {
                    off.push((wet_pull, by_stamp, most));
                }
            }
        }
    }
    println!("{} of 12 rows laid otherwise with their images given just before: {off:?}", off.len());
    assert!(off.is_empty(), "laid otherwise with the images given just before the render: {off:?}");
}

/// A wet stroke read through a brush image comes out the same each time it is laid, the edges of
/// the stamp laid last included: its own image or one in the brush images' spare layer, one stamp
/// or two over each other, a stamp a dispatch (as an Adreno's OpenGL ES lays wet paint) and in
/// runs. A checkerboard, as an image clear at the quad's edges (or white to them) hides what this
/// looks for: an Adreno 750's OpenGL ES copied a window back without some of its last dispatch's
/// writes (see `smudge.rs`), and the columns at that stamp's edge came out otherwise from one time
/// to the next. Printed: the pixels each way lays.
#[test]
fn a_wet_stroke_through_a_brush_image_comes_out_the_same_each_time_it_is_laid() {
    let Some(gpu) = gpu() else { return };
    let _check = NoErrors(&gpu);
    let n = TEXTURE_SIZE;
    let side = n * 4;
    let checker: Vec<u8> =
        (0..n * n).map(|i| if (i % n / 8 + i / n / 8).is_multiple_of(2) { 255 } else { 40 }).collect();
    let big: Vec<u8> = (0..side * side).map(|i| checker[(i / side / 4) * n + i % side / 4]).collect();
    let brush =
        Brush { shape: Shape { source: Source::new(checker.clone()), ..Shape::default() }, ..Brush::round_pen() };
    // its own image (else the spare layer's), two stamps (else one), a stamp a dispatch
    let row = |own: bool, two: bool, one_by_one: bool| {
        let mut doc = Document::new(256, 256);
        let mut canvas = Canvas::new(&gpu, &doc).unwrap();
        canvas.lay_stamp_by_stamp(one_by_one);
        let mut style = StrokeStyle { wet_pull: Some(0.5), shape_lod_cap: 4.0, ..style(StrokeTool::Paint, 1.0) };
        canvas.use_sources(&gpu, &mut style, &brush);
        if own {
            canvas.use_full_shape(&gpu, &mut style, 7, side as u32, &big);
        }
        canvas.begin_stroke(doc.current(), style);
        canvas.add_stamps(&[Stamp::round(Vec2::new(128.0, 128.0), 100.0, 1.0)]);
        if two {
            canvas.add_stamps(&[Stamp::round(Vec2::new(150.0, 120.0), 40.0, 1.0)]);
        }
        canvas.end_stroke();
        canvas.render(&gpu, &mut doc, None);
        canvas.read_layer(&gpu, doc.current()).unwrap()
    };
    let ways = [
        ("its own image, two stamps, a stamp a dispatch", true, true, true),
        ("its own image, one stamp", true, false, true),
        ("its own image, two stamps in a run", true, true, false),
        ("the spare layer's image, two stamps, a stamp a dispatch", false, true, true),
    ];
    for (name, own, two, one_by_one) in ways {
        let first = row(own, two, one_by_one);
        let laid = first.chunks(4).filter(|p| p[3] > 0).count();
        println!("{name}: {laid} pixels laid");
        assert!(laid > 30_000, "{name}: {laid} pixels laid");
        for time in 1..5 {
            let again = row(own, two, one_by_one);
            let apart: Vec<usize> =
                (0..256 * 256).filter(|&i| first.get(i * 4..i * 4 + 4) != again.get(i * 4..i * 4 + 4)).collect();
            let places: Vec<(usize, usize)> = apart.iter().take(8).map(|&i| (i % 256, i / 256)).collect();
            assert!(apart.is_empty(), "{name}, time {time}: {} pixels came out otherwise, at {places:?}", apart.len());
        }
    }
}

/// A stroke laid by its rule (the gradual and capped renderings: a compute pass a part of the
/// canvas, its buffer then copied into the stroke) through a brush image comes out the same each time,
/// as the wet one above: an Adreno's OpenGL ES copied a smudge window's buffer back without some
/// of its last dispatch's writes, and these passes copy theirs the same way. Ignored: for a GPU
/// that might (run it there); printed, the pixels that came out otherwise.
#[test]
#[ignore]
fn a_stroke_laid_by_its_rule_through_a_brush_image_comes_out_the_same_each_time() {
    let Some(gpu) = gpu() else { return };
    let _check = NoErrors(&gpu);
    let info = gpu.adapter.get_info();
    println!("on {:?} {}", info.backend, info.name);
    let n = TEXTURE_SIZE;
    let side = n * 4;
    let checker: Vec<u8> =
        (0..n * n).map(|i| if (i % n / 8 + i / n / 8).is_multiple_of(2) { 255 } else { 40 }).collect();
    let big: Vec<u8> = (0..side * side).map(|i| checker[(i / side / 4) * n + i % side / 4]).collect();
    let brush =
        Brush { shape: Shape { source: Source::new(checker.clone()), ..Shape::default() }, ..Brush::round_pen() };
    let stamps: Vec<Stamp> = (0..60)
        .map(|i| {
            let a = i as f32 * 0.1;
            Stamp::round(Vec2::new(256.0 + 150.0 * a.cos(), 256.0 + 150.0 * a.sin()), 40.0, 0.6)
        })
        .collect();
    let lay = |rendering: Rendering| {
        let mut doc = Document::new(512, 512);
        let mut canvas = Canvas::new(&gpu, &doc).unwrap();
        let mut style = StrokeStyle { rendering, shape_lod_cap: 4.0, ..style(StrokeTool::Paint, 1.0) };
        canvas.use_sources(&gpu, &mut style, &brush);
        canvas.use_full_shape(&gpu, &mut style, 7, side as u32, &big);
        canvas.begin_stroke(doc.current(), style);
        canvas.add_stamps(&stamps);
        canvas.end_stroke();
        canvas.render(&gpu, &mut doc, None);
        canvas.read_layer(&gpu, doc.current()).unwrap()
    };
    let mut otherwise = Vec::new();
    for rendering in [Rendering::Gradual, Rendering::Capped] {
        let first = lay(rendering);
        let laid = first.chunks(4).filter(|p| p[3] > 0).count();
        let mut found = Vec::new();
        for _ in 1..5 {
            let again = lay(rendering);
            let apart: Vec<usize> =
                (0..512 * 512).filter(|&i| first.get(i * 4..i * 4 + 4) != again.get(i * 4..i * 4 + 4)).collect();
            if let Some(&i) = apart.first() {
                let places: Vec<(usize, usize)> = apart.iter().take(8).map(|&i| (i % 512, i / 512)).collect();
                println!("  {rendering:?}: {} pixels apart, first at {places:?}", apart.len());
                otherwise.push((rendering, i));
            }
            found.push(apart.len());
        }
        println!("{rendering:?}: {laid} pixels laid; again {found:?} pixels apart");
        assert!(laid > 10_000, "{rendering:?}: {laid} pixels laid");
    }
    assert!(otherwise.is_empty(), "came out otherwise: {otherwise:?}");
}

/// What the dispatch over no pixels that ends each window costs (see `smudge.rs`): a heavy wet
/// stroke through a brush image laid with it and without, a stamp a dispatch, the same either way
/// on a GPU whose copies need no help. Printed: each way's time, the windows and so the dispatches
/// it adds. Within half as much again (and 10 ms), though a dispatch of one workgroup is far less:
/// alone the two came out within a millisecond (11-14 ms on the PC), beside other tests' GPU work
/// up to 15 ms apart, either way round.
#[test]
fn a_dispatch_over_no_pixels_after_a_wet_windows_last_costs_little() {
    let Some(gpu) = gpu() else { return };
    let _check = NoErrors(&gpu);
    let n = TEXTURE_SIZE;
    let checker: Vec<u8> =
        (0..n * n).map(|i| if (i % n / 8 + i / n / 8).is_multiple_of(2) { 255 } else { 40 }).collect();
    let brush = Brush { shape: Shape { source: Source::new(checker), ..Shape::default() }, ..Brush::round_pen() };
    let stamps: Vec<Stamp> = (0..400)
        .map(|i| {
            let a = i as f32 * 0.05;
            Stamp::round(Vec2::new(512.0 + 300.0 * a.cos(), 512.0 + 300.0 * a.sin()), 24.0, 1.0)
        })
        .collect();
    let lay = |settle: bool| {
        let mut doc = Document::new(1024, 1024);
        let mut canvas = Canvas::new(&gpu, &doc).unwrap();
        canvas.lay_stamp_by_stamp(true);
        canvas.set_wet_settle(settle);
        let mut style = StrokeStyle { wet_pull: Some(0.5), ..style(StrokeTool::Paint, 1.0) };
        canvas.use_sources(&gpu, &mut style, &brush);
        canvas.render(&gpu, &mut doc, None);
        gpu.flush();
        let windows = canvas.smudge_windows();
        let started = std::time::Instant::now();
        canvas.begin_stroke(doc.current(), style);
        canvas.add_stamps(&stamps);
        canvas.end_stroke();
        canvas.render(&gpu, &mut doc, None);
        gpu.flush();
        let took = started.elapsed();
        (took, canvas.smudge_windows() - windows, canvas.read_layer(&gpu, doc.current()).unwrap())
    };
    // (each way's quickest of five, the two in turns, which goes first changing each time)
    let mut times = [std::time::Duration::MAX; 2];
    let mut windows = 0;
    let mut pictures: [Vec<u8>; 2] = [Vec::new(), Vec::new()];
    for round in 0..5 {
        for settle in if round % 2 == 0 { [false, true] } else { [true, false] } {
            let k = usize::from(settle);
            let (took, laid, picture) = lay(settle);
            times[k] = times[k].min(took);
            windows = laid;
            pictures[k] = picture;
        }
    }
    let ms = |d: std::time::Duration| d.as_secs_f64() * 1000.0;
    println!(
        "a heavy wet stroke a stamp a dispatch, {windows} windows: {:.1} ms as it was, {:.1} ms with a dispatch over \
         no pixels ending each",
        ms(times[0]),
        ms(times[1])
    );
    assert!(windows > 0, "no windows laid");
    assert!(pictures[0] == pictures[1], "laid otherwise with the dispatch after each window");
    assert!(
        times[1] <= times[0] * 3 / 2 + std::time::Duration::from_millis(10),
        "{:?} against {:?}",
        times[1],
        times[0]
    );
}

/// The history reads as it will be once the queued work is laid: what undo and redo can do and
/// the names of the steps they would take, with strokes, undos and redos still queued; and whether
/// the step either would take is a stroke still queued (an undo of it can wait behind it while
/// the frames lay it). Laid, it is as it read.
#[test]
fn the_history_reads_as_it_will_be_once_the_queued_work_is_laid() {
    let Some(gpu) = gpu() else { return };
    let _check = NoErrors(&gpu);
    let mut doc = Document::new(64, 64);
    let mut canvas = Canvas::new(&gpu, &doc).unwrap();
    let layer = doc.current();
    let stroke = |canvas: &mut Canvas, name: &str, x: f32| {
        canvas.name_next_step(name);
        canvas.begin_stroke(layer, style(StrokeTool::Paint, 1.0));
        canvas.add_stamps(&[Stamp::round(Vec2::new(x, 32.0), 8.0, 1.0)]);
        canvas.end_stroke();
    };
    type Read = (bool, bool, Option<String>, Option<String>, bool, bool);
    let read = |c: &Canvas| -> Read {
        (
            c.can_undo(),
            c.can_redo(),
            c.undo_name_ahead(),
            c.redo_name_ahead(),
            c.steps_a_queued_stroke(true),
            c.steps_a_queued_stroke(false),
        )
    };
    let named = |n: &str| Some(n.to_owned());
    // a stroke queued, then laid
    stroke(&mut canvas, "one", 16.0);
    assert_eq!(read(&canvas), (true, false, named("one"), None, true, false));
    canvas.render(&gpu, &mut doc, None);
    assert_eq!(read(&canvas), (true, false, named("one"), None, false, false));
    // another queued and undone behind it; redone; both undone
    stroke(&mut canvas, "two", 48.0);
    canvas.undo();
    assert_eq!(read(&canvas), (true, true, named("one"), named("two"), false, true));
    canvas.redo();
    assert_eq!(read(&canvas), (true, false, named("two"), None, true, false));
    canvas.undo();
    canvas.undo();
    let queued = read(&canvas);
    assert_eq!(queued, (false, true, None, named("one"), false, false));
    canvas.render(&gpu, &mut doc, None);
    assert_eq!(read(&canvas), queued, "laid otherwise than it read");
    assert_eq!((canvas.undo_name(), canvas.redo_name()), (None, named("one")));
    // nothing painted: both undone
    let pixels = canvas.read_layer(&gpu, layer).unwrap();
    assert!(pixels.iter().skip(3).step_by(4).all(|&a| a == 0), "a stroke left painted");
}

/// A stroke's own brush images (a picture of the user's own for its shape and grain, a brush
/// file's shape at its own size, a big picture's levels) are sent to the GPU by the render that
/// lays the stroke, not as it begins (which may be on the app's own thread, which is to send the
/// GPU nothing: a phone's Vulkan driver crashed on such work there); and the stroke is laid as
/// ever, on a canvas that holds the brush images and one that goes without them until then (its
/// spare layers counted as the render makes them). Printed: what the stroke's beginning sent.
#[test]
fn a_strokes_own_brush_images_are_sent_by_the_render_that_lays_it() {
    let Some(gpu) = gpu() else { return };
    let _check = NoErrors(&gpu);
    assert_eq!(procraft_engine::textures::shapes().len(), procraft_engine::textures::SHAPE_COUNT as usize);
    assert_eq!(procraft_engine::textures::grains().len(), procraft_engine::textures::GRAIN_COUNT as usize);
    let (stripes, mut brush) = striped_shape();
    let n = TEXTURE_SIZE;
    let tooth: Vec<u8> = (0..n * n).map(|i| if (i % n / 3 + i / n / 5).is_multiple_of(2) { 255 } else { 90 }).collect();
    brush.grain = procraft_engine::brush::Grain { source: Source::new(tooth), ..Brush::round_pen().grain };
    let levels = procraft_gpu::grey_levels(&stripes, 1024).unwrap();
    let shared = procraft_gpu::SharedStroke::new(&gpu, 600, 64);
    let row = |own: bool, made: bool| {
        let mut doc = Document::new(600, 64);
        let mut canvas =
            if made { Canvas::new(&gpu, &doc) } else { Canvas::for_drawn_strokes(&gpu, &doc, &shared) }.unwrap();
        assert_eq!(canvas.has_brush_images(), made);
        let mut style = StrokeStyle { grain: Some(0), ..style(StrokeTool::Paint, 1.0) };
        let before = procraft_gpu::work_sent_here();
        canvas.use_sources(&gpu, &mut style, &brush);
        if own {
            canvas.use_full_shape(&gpu, &mut style, 7, 1024, &stripes);
            canvas.use_full_grain_levels(&gpu, &mut style, 8, 1024, &levels);
        }
        canvas.begin_stroke(doc.current(), style);
        canvas.add_stamps(&[Stamp::round(Vec2::new(150.0, 32.0), 120.0, 1.0)]);
        canvas.add_stamps(&[Stamp::round(Vec2::new(450.0, 32.0), 120.0, 1.0)]);
        canvas.end_stroke();
        let sent = procraft_gpu::work_sent_here() - before;
        assert_eq!(canvas.full_images_held(), (0, 0), "held before the render");
        canvas.render(&gpu, &mut doc, None);
        assert!(canvas.has_brush_images());
        assert_eq!(canvas.full_images_held(), if own { (1, 1) } else { (0, 0) });
        let layer = canvas.read_layer(&gpu, doc.current()).unwrap();
        (sent, (0..600).map(|x| pixel(&layer, 600, x, 32)[3]).collect::<Vec<u8>>())
    };
    for own in [false, true] {
        let (sent_made, made) = row(own, true);
        let (sent_later, later) = row(own, false);
        println!(
            "{}: the stroke's beginning sent {sent_made} and {sent_later}",
            if own { "own size" } else { "sources" }
        );
        assert_eq!((sent_made, sent_later), (0, 0), "sent as the stroke began");
        assert!(made.iter().filter(|&&a| a > 0).count() > 200, "nothing laid");
        assert_eq!(made, later, "laid otherwise without the brush images made first");
    }
}

#[test]
fn a_shape_at_its_own_size_lays_as_the_brush_images_do_where_they_hold_enough() {
    let Some(gpu) = gpu() else { return };
    let _check = NoErrors(&gpu);
    // the same picture at both sizes, each texel of the small one four of the big one's a side:
    // squares that a stamp of any size here reads through its mip levels and its coarsest
    let n = TEXTURE_SIZE;
    let small: Vec<u8> = (0..n * n).map(|i| if (i % n / 8 + i / n / 8).is_multiple_of(2) { 255 } else { 40 }).collect();
    let side = n * 4;
    let big: Vec<u8> = (0..side * side).map(|i| small[(i / side / 4) * n + i % side / 4]).collect();
    let brush = Brush { shape: Shape { source: Source::new(small), ..Shape::default() }, ..Brush::round_pen() };
    let row = |wet_pull: Option<f32>, radius: f32, cap: f32, own: bool| {
        let mut doc = Document::new(256, 256);
        let mut canvas = Canvas::new(&gpu, &doc).unwrap();
        let mut style = StrokeStyle { wet_pull, shape_lod_cap: cap, ..style(StrokeTool::Paint, 1.0) };
        canvas.use_sources(&gpu, &mut style, &brush);
        if own {
            canvas.use_full_shape(&gpu, &mut style, 7, side as u32, &big);
        }
        canvas.begin_stroke(doc.current(), style);
        canvas.add_stamps(&[Stamp::round(Vec2::new(128.0, 128.0), radius, 1.0)]);
        canvas.end_stroke();
        canvas.render(&gpu, &mut doc, None);
        let layer = canvas.read_layer(&gpu, doc.current()).unwrap();
        (0..256).map(|x| pixel(&layer, 256, x, 128)[3]).collect::<Vec<u8>>()
    };
    // (both coarsest levels, and from stamps the cap holds to ones read near the images' full size)
    for wet_pull in [None, Some(0.5)] {
        for cap in [4.0, 5.0] {
            for radius in [3.0, 10.0, 40.0, 100.0] {
                let (own, shipped) = (row(wet_pull, radius, cap, true), row(wet_pull, radius, cap, false));
                let most = own.iter().zip(&shipped).map(|(a, b)| a.abs_diff(*b)).max().unwrap();
                assert!(shipped.iter().any(|&a| a > 0) && most <= 6, "{wet_pull:?} {cap} {radius}: {most}");
            }
        }
    }
    // and as a predicted tail, which reads it for itself
    let (w, h) = (256u32, 256u32);
    let format = wgpu::TextureFormat::Rgba8Unorm;
    let target = gpu.device.create_texture(&wgpu::TextureDescriptor {
        label: None,
        size: wgpu::Extent3d { width: w, height: h, depth_or_array_layers: 1 },
        mip_level_count: 1,
        sample_count: 1,
        dimension: wgpu::TextureDimension::D2,
        format,
        usage: wgpu::TextureUsages::RENDER_ATTACHMENT | wgpu::TextureUsages::COPY_SRC,
        view_formats: &[],
    });
    let view = target.create_view(&Default::default());
    let predicted = |radius: f32, own: bool| {
        let mut doc = Document::new(w, h);
        let mut canvas = Canvas::new(&gpu, &doc).unwrap();
        let mut style = style(StrokeTool::Paint, 1.0);
        canvas.use_sources(&gpu, &mut style, &brush);
        if own {
            canvas.use_full_shape(&gpu, &mut style, 7, side as u32, &big);
        }
        canvas.begin_stroke(doc.current(), style);
        canvas.set_prediction(&[Stamp::round(Vec2::new(128.0, 128.0), radius, 1.0)]);
        canvas.render(
            &gpu,
            &mut doc,
            Some(Target {
                view: &view,
                format,
                size: (w, h),
                to_screen: View::fit((w, h), (w, h)).to_screen(),
                surround: [0.0; 3],
                grid: None,
                selection: None,
                backdrop: None,
                convert: None,
                lut: None,
                crisp_from: f32::INFINITY,
                look: None,
                traced: false,
            }),
        );
        let px = read(&gpu, &target, w, h);
        canvas.end_stroke();
        (0..w).map(|x| pixel(&px, w, x, 128)[0]).collect::<Vec<u8>>()
    };
    for radius in [10.0, 40.0, 100.0] {
        let (own, shipped) = (predicted(radius, true), predicted(radius, false));
        let most = own.iter().zip(&shipped).map(|(a, b)| a.abs_diff(*b)).max().unwrap();
        assert!(most <= 6, "predicted {radius}: {most}");
    }
}

#[test]
fn a_smudge_goes_by_a_shape_at_its_own_size() {
    let Some(gpu) = gpu() else { return };
    let _check = NoErrors(&gpu);
    let (stripes, brush) = striped_shape();
    let row = |own: bool| {
        let mut doc = Document::new(1100, 64);
        let mut canvas = Canvas::new(&gpu, &doc).unwrap();
        // paint to the left of the middle, none to the right, and the first stamp carries it over
        canvas.begin_stroke(doc.current(), style(StrokeTool::Paint, 1.0));
        let along = (0..55).map(|i| Stamp::round(Vec2::new(i as f32 * 10.0, 32.0), 40.0, 1.0)).collect::<Vec<_>>();
        canvas.add_stamps(&along);
        canvas.end_stroke();
        let mut smudge = style(StrokeTool::Smudge, 1.0);
        smudge.pull = 1.0;
        canvas.use_sources(&gpu, &mut smudge, &brush);
        if own {
            canvas.use_full_shape(&gpu, &mut smudge, 7, 1024, &stripes);
        }
        canvas.begin_stroke(doc.current(), smudge);
        canvas.add_stamps(&[
            Stamp::round(Vec2::new(300.0, 32.0), 512.0, 1.0),
            Stamp::round(Vec2::new(800.0, 32.0), 512.0, 1.0),
        ]);
        canvas.end_stroke();
        canvas.render(&gpu, &mut doc, None);
        let layer = canvas.read_layer(&gpu, doc.current()).unwrap();
        (600..1000).map(|x| pixel(&layer, 1100, x, 32)[3]).collect::<Vec<u8>>()
    };
    let (sharp, magnified) = (row(true), row(false));
    // the paint carried over shows through the shape, stripes and all
    assert!(sharp.iter().any(|&a| a > 200) && sharp.iter().any(|&a| a < 40), "{sharp:?}");
    let (a, b) = (in_between(sharp.iter().copied()), in_between(magnified.iter().copied()));
    assert!(a * 2 < b, "{a} {b}");
}

#[test]
fn a_predicted_tail_shows_a_shape_at_its_own_size() {
    let Some(gpu) = gpu() else { return };
    let _check = NoErrors(&gpu);
    let (stripes, brush) = striped_shape();
    let (w, h) = (1100u32, 64u32);
    let format = wgpu::TextureFormat::Rgba8Unorm;
    let target = gpu.device.create_texture(&wgpu::TextureDescriptor {
        label: None,
        size: wgpu::Extent3d { width: w, height: h, depth_or_array_layers: 1 },
        mip_level_count: 1,
        sample_count: 1,
        dimension: wgpu::TextureDimension::D2,
        format,
        usage: wgpu::TextureUsages::RENDER_ATTACHMENT | wgpu::TextureUsages::COPY_SRC,
        view_formats: &[],
    });
    let view = target.create_view(&Default::default());
    let mut doc = Document::new(w, h);
    let mut canvas = Canvas::new(&gpu, &doc).unwrap();
    let mut style = style(StrokeTool::Paint, 1.0);
    canvas.use_sources(&gpu, &mut style, &brush);
    canvas.use_full_shape(&gpu, &mut style, 7, 1024, &stripes);
    canvas.begin_stroke(doc.current(), style);
    canvas.set_prediction(&[Stamp::round(Vec2::new(550.0, 32.0), 512.0, 1.0)]);
    canvas.render(
        &gpu,
        &mut doc,
        Some(Target {
            view: &view,
            format,
            size: (w, h),
            to_screen: View::fit((w, h), (w, h)).to_screen(),
            surround: [0.0; 3],
            grid: None,
            selection: None,
            backdrop: None,
            convert: None,
            lut: None,
            crisp_from: f32::INFINITY,
            look: None,
            traced: false,
        }),
    );
    let px = read(&gpu, &target, w, h);
    let row: Vec<u8> = (200..900).map(|x| pixel(&px, w, x, 32)[0]).collect();
    // on white, black paint in stripes: both, as the shape has them, and not the first brush image
    let (paint, bare) = (row.iter().filter(|&&v| v < 40).count(), row.iter().filter(|&&v| v > 215).count());
    assert!(paint > 200 && bare > 200, "{paint} {bare}");
    canvas.end_stroke();
}

#[test]
fn wet_paint_keeps_a_stroke_of_stamps_a_display_frame_apart() {
    let Some(gpu) = gpu() else { return };
    let _check = NoErrors(&gpu);
    // far apart, each stamp is a pass of its own, and with wet edges each lot of them is put
    // together as it comes: more slots a stamp than a closely spaced stroke takes
    let mut doc = Document::new(640, 64);
    let mut canvas = Canvas::new(&gpu, &doc).unwrap();
    let wet = StrokeStyle {
        wet_pull: Some(0.9),
        wet_edges: 0.5,
        grade: 1.0,
        rendering: Rendering::Gradual,
        ..StrokeStyle::new(StrokeTool::Paint, [0.0, 0.0, 0.0], 1.0)
    };
    canvas.begin_stroke(doc.current(), wet);
    let stamps: Vec<Stamp> = (0..60)
        .map(|i| Stamp {
            time_ms: f64::from(i) * 20.0,
            distance: i as f32 * 10.0,
            ..Stamp::round(Vec2::new(20.0 + i as f32 * 10.0, 32.0), 8.0, 1.0)
        })
        .collect();
    for stamp in &stamps {
        canvas.add_stamps(std::slice::from_ref(stamp));
    }
    // and its end redraws it whole, all in the one render when frames have fallen behind
    canvas.replace_stamps(&stamps);
    canvas.end_stroke();
    canvas.render(&gpu, &mut doc, None);
    let layer = canvas.read_layer(&gpu, doc.current()).unwrap();
    assert!(pixel(&layer, 640, 300, 32)[3] > 100, "{:?}", pixel(&layer, 640, 300, 32));
}

#[test]
fn wet_paint_thins_over_bare_paper_as_far_as_its_pull_lets_it() {
    let Some(gpu) = gpu() else { return };
    let _check = NoErrors(&gpu);
    // a wet stroke across bare paper: how covered it is near its start and at its far end
    let stroke = |pull: f32| {
        let mut doc = Document::new(128, 64);
        let mut canvas = Canvas::new(&gpu, &doc).unwrap();
        let wet = StrokeStyle {
            wet_pull: Some(pull),
            dilution: 0.84,
            load: 0.46,
            ..StrokeStyle::new(StrokeTool::Paint, [1.0, 1.0, 1.0], 1.0)
        };
        canvas.begin_stroke(doc.current(), wet);
        canvas.add_stamps(
            &(0..140)
                .map(|i| Stamp {
                    distance: i as f32 * 0.7,
                    ..Stamp::round(Vec2::new(10.0 + i as f32 * 0.7, 32.0), 4.0, 0.5)
                })
                .collect::<Vec<_>>(),
        );
        canvas.end_stroke();
        canvas.render(&gpu, &mut doc, None);
        let layer = canvas.read_layer(&gpu, doc.current()).unwrap();
        (pixel(&layer, 128, 14, 32)[3], pixel(&layer, 128, 100, 32)[3])
    };
    let (dry_start, dry_end) = stroke(0.0);
    let (kept_start, kept_end) = stroke(0.96);
    // loaded at the start either way; without pull the brush gives its paint up to the paper
    assert!(dry_start > 150 && kept_start > 150, "starts: {dry_start} and {kept_start}");
    assert!(dry_end + 20 < kept_end, "ends: no pull {dry_end}, pull {kept_end}");
    assert!(dry_end < dry_start, "no pull thins: {dry_start} to {dry_end}");
}

#[test]
fn a_stroke_blends_into_its_layer_by_its_mode() {
    let Some(gpu) = gpu() else { return };
    let _check = NoErrors(&gpu);
    let mut doc = Document::new(64, 64);
    let mut canvas = Canvas::new(&gpu, &doc).unwrap();
    // a blue band down the middle, a mid grey one across the top
    canvas.begin_stroke(doc.current(), StrokeStyle::new(StrokeTool::Paint, [0.0, 0.0, 1.0], 1.0));
    canvas.add_stamps(&(0..64).map(|y| dot(Vec2::new(32.0, y as f32), 8.0)).collect::<Vec<_>>());
    canvas.end_stroke();
    canvas.begin_stroke(doc.current(), StrokeStyle::new(StrokeTool::Paint, [0.5, 0.5, 0.5], 1.0));
    canvas.add_stamps(&(0..64).map(|x| dot(Vec2::new(x as f32, 6.0), 4.0)).collect::<Vec<_>>());
    canvas.end_stroke();
    // red multiplied across the blue: black over it, red off it
    let multiply = StrokeStyle { blend: 1, ..StrokeStyle::new(StrokeTool::Paint, [1.0, 0.0, 0.0], 1.0) };
    canvas.begin_stroke(doc.current(), multiply);
    canvas.add_stamps(&(0..64).map(|x| dot(Vec2::new(x as f32, 40.0), 4.0)).collect::<Vec<_>>());
    canvas.end_stroke();
    // grey added to the grey: white
    let add = StrokeStyle { blend: 9, ..StrokeStyle::new(StrokeTool::Paint, [0.5, 0.5, 0.5], 1.0) };
    canvas.begin_stroke(doc.current(), add);
    canvas.add_stamps(&(0..20).map(|x| dot(Vec2::new(x as f32, 6.0), 4.0)).collect::<Vec<_>>());
    canvas.end_stroke();
    canvas.render(&gpu, &mut doc, None);
    let layer = canvas.read_layer(&gpu, doc.current()).unwrap();
    let over = pixel(&layer, 64, 32, 40);
    assert!(over[0] < 8 && over[2] < 8 && over[3] == 255, "multiplied: {over:?}");
    let off = pixel(&layer, 64, 10, 40);
    assert!(off[0] > 248 && off[2] < 8, "red where nothing was: {off:?}");
    let added = pixel(&layer, 64, 10, 6);
    assert!(added[0] > 248 && added[1] > 248, "added: {added:?}");
    let plain = pixel(&layer, 64, 40, 6);
    assert!((120..=136).contains(&plain[0]), "grey not reached: {plain:?}");
}

#[test]
fn a_stroke_behind_goes_under_the_paint() {
    let Some(gpu) = gpu() else { return };
    let _check = NoErrors(&gpu);
    let mut doc = Document::new(64, 64);
    let mut canvas = Canvas::new(&gpu, &doc).unwrap();
    // a blue band down the middle, then red laid behind it across
    canvas.begin_stroke(doc.current(), StrokeStyle::new(StrokeTool::Paint, [0.0, 0.0, 1.0], 1.0));
    canvas.add_stamps(&(0..64).map(|y| dot(Vec2::new(32.0, y as f32), 8.0)).collect::<Vec<_>>());
    canvas.end_stroke();
    let behind = StrokeStyle {
        blend: procraft_engine::brush::BRUSH_BEHIND,
        ..StrokeStyle::new(StrokeTool::Paint, [1.0, 0.0, 0.0], 1.0)
    };
    canvas.begin_stroke(doc.current(), behind);
    canvas.add_stamps(&(0..64).map(|x| dot(Vec2::new(x as f32, 40.0), 4.0)).collect::<Vec<_>>());
    canvas.end_stroke();
    canvas.render(&gpu, &mut doc, None);
    let layer = canvas.read_layer(&gpu, doc.current()).unwrap();
    assert_eq!(pixel(&layer, 64, 32, 40), [0, 0, 255, 255], "the band stays over it");
    let off = pixel(&layer, 64, 10, 40);
    assert!(off[0] > 248 && off[2] < 8 && off[3] > 248, "red where nothing was: {off:?}");
}

#[test]
fn stamps_mix_in_the_secondary_colour() {
    let Some(gpu) = gpu() else { return };
    let _check = NoErrors(&gpu);
    let mut doc = Document::new(64, 64);
    let mut canvas = Canvas::new(&gpu, &doc).unwrap();
    let style = StrokeStyle { secondary: [0.0, 0.0, 1.0], ..StrokeStyle::new(StrokeTool::Paint, [1.0, 0.0, 0.0], 1.0) };
    canvas.begin_stroke(doc.current(), style);
    canvas.add_stamps(&[dot(Vec2::new(16.0, 32.0), 6.0), Stamp { secondary: 1.0, ..dot(Vec2::new(48.0, 32.0), 6.0) }]);
    canvas.end_stroke();
    canvas.render(&gpu, &mut doc, None);
    let layer = canvas.read_layer(&gpu, doc.current()).unwrap();
    assert_eq!(pixel(&layer, 64, 16, 32), [255, 0, 0, 255]);
    assert_eq!(pixel(&layer, 64, 48, 32), [0, 0, 255, 255]);
}

#[test]
fn a_grain_combined_by_a_colour_only_mode_leaves_the_coverage_alone() {
    let Some(gpu) = gpu() else { return };
    let _check = NoErrors(&gpu);
    // a half-strong dot over the paper grain: hue, saturation, colour, luminosity, darker and
    // lighter colour have nothing to say about how much paint there is, so it is as without grain
    let cover = |grain_blend: u32, grain_depth: f32| {
        let mut doc = Document::new(64, 64);
        let mut canvas = Canvas::new(&gpu, &doc).unwrap();
        let style = StrokeStyle {
            grain: Some(0),
            grain_depth,
            grain_scale: 64.0,
            grain_blend,
            ..StrokeStyle::new(StrokeTool::Paint, [1.0, 1.0, 1.0], 1.0)
        };
        canvas.begin_stroke(doc.current(), style);
        canvas.add_stamps(&[Stamp::round(Vec2::new(32.0, 32.0), 20.0, 0.5)]);
        canvas.end_stroke();
        canvas.render(&gpu, &mut doc, None);
        let layer = canvas.read_layer(&gpu, doc.current()).unwrap();
        (24..40).map(|x| pixel(&layer, 64, x, 32)[3]).collect::<Vec<_>>()
    };
    let bare = cover(1, 0.0);
    for mode in [5, 10, 22, 23, 24, 25] {
        assert_eq!(cover(mode, 1.0), bare, "mode {mode}");
    }
    // a mode that does combine amounts changes it
    assert_ne!(cover(1, 1.0), bare);
}

#[test]
fn the_grain_combines_with_the_stroke_by_its_blend_mode() {
    let Some(gpu) = gpu() else { return };
    let _check = NoErrors(&gpu);
    // a half-strong dot over the paper grain, the grain multiplied or screened
    let cover = |grain_blend: u32| {
        let mut doc = Document::new(64, 64);
        let mut canvas = Canvas::new(&gpu, &doc).unwrap();
        let style = StrokeStyle {
            grain: Some(0),
            grain_depth: 1.0,
            grain_scale: 64.0,
            grain_blend,
            ..StrokeStyle::new(StrokeTool::Paint, [1.0, 1.0, 1.0], 1.0)
        };
        canvas.begin_stroke(doc.current(), style);
        canvas.add_stamps(&[Stamp::round(Vec2::new(32.0, 32.0), 20.0, 0.5)]);
        canvas.end_stroke();
        canvas.render(&gpu, &mut doc, None);
        let layer = canvas.read_layer(&gpu, doc.current()).unwrap();
        (24..40).map(|x| u32::from(pixel(&layer, 64, x, 32)[3])).sum::<u32>()
    };
    let (multiplied, screened) = (cover(1), cover(7));
    assert!(screened > multiplied + 16 * 40, "multiply {multiplied}, screen {screened}");
}

#[test]
fn a_grain_raises_faint_paint_only_in_part() {
    let Some(gpu) = gpu() else { return };
    let _check = NoErrors(&gpu);
    // a faint dot and a light one laid normally over the paper grain: the grain lifts the light
    // one to about its own level, the faint one (a quarter of the way to full rise) far less
    let cover = |alpha: f32| {
        let mut doc = Document::new(64, 64);
        let mut canvas = Canvas::new(&gpu, &doc).unwrap();
        let style = StrokeStyle {
            grain: Some(0),
            grain_depth: 1.0,
            grain_scale: 64.0,
            grain_blend: 0,
            ..StrokeStyle::new(StrokeTool::Paint, [1.0, 1.0, 1.0], 1.0)
        };
        canvas.begin_stroke(doc.current(), style);
        canvas.add_stamps(&[Stamp::round(Vec2::new(32.0, 32.0), 20.0, alpha)]);
        canvas.end_stroke();
        canvas.render(&gpu, &mut doc, None);
        let layer = canvas.read_layer(&gpu, doc.current()).unwrap();
        (24..40).map(|x| u32::from(pixel(&layer, 64, x, 32)[3])).sum::<u32>()
    };
    let (faint, light) = (cover(0.004), cover(0.06));
    assert!(faint > 0 && faint * 2 < light, "faint {faint}, light {light}");
}

#[test]
fn a_moving_grain_raises_a_soft_stamp_s_faint_rim_whole_and_lays_nothing_past_it() {
    let Some(gpu) = gpu() else { return };
    let _check = NoErrors(&gpu);
    // a soft stamp laid over a flat grain of a half by Normal: its rim, faint as it is (well under
    // a sixty-fourth), takes the grain whole, so shows about a half; past the stamp, nothing
    let mut doc = Document::new(64, 64);
    let mut canvas = Canvas::new(&gpu, &doc).unwrap();
    let mut style = StrokeStyle {
        grain_mode: procraft_engine::brush::GrainMode::Moving,
        grain_depth: 1.0,
        grain_scale: 256.0,
        grain_blend: 0,
        hardness: 0.0,
        ..StrokeStyle::new(StrokeTool::Paint, [0.0, 0.0, 0.0], 1.0)
    };
    canvas.use_full_grain(&gpu, &mut style, 9, 512, &vec![128u8; 512 * 512]);
    canvas.begin_stroke(doc.current(), style);
    canvas.add_stamps(&[Stamp::round(Vec2::new(32.0, 32.0), 20.0, 1.0)]);
    canvas.end_stroke();
    canvas.render(&gpu, &mut doc, None);
    let layer = canvas.read_layer(&gpu, doc.current()).unwrap();
    // 19.5 px out (the soft falloff under a hundredth there), 30 px out (past the stamp)
    let (rim, outside) = (pixel(&layer, 64, 51, 32)[3], pixel(&layer, 64, 62, 32)[3]);
    assert!(rim.abs_diff(129) <= 8, "rim {rim}");
    assert_eq!(outside, 0);
}

#[test]
fn a_wet_edged_stroke_s_grain_rise_is_held_to_what_its_stamps_laid_not_to_its_pooled_rim() {
    let Some(gpu) = gpu() else { return };
    let _check = NoErrors(&gpu);
    // a dot laid at 0.02 (over a sixty-fourth), its wet edges pooling it to near nothing, over a
    // flat grain of a half fixed to the canvas, by Normal: the grain's rise is taken whole, as
    // the dot laid more than a sixty-fourth, however little the pooling left
    let cover = |wet_edges: f32| {
        let mut doc = Document::new(64, 64);
        let mut canvas = Canvas::new(&gpu, &doc).unwrap();
        let mut style = StrokeStyle {
            grain_mode: procraft_engine::brush::GrainMode::Texturized,
            grain_depth: 1.0,
            grain_scale: 64.0,
            grain_blend: 0,
            wet_edges,
            ..StrokeStyle::new(StrokeTool::Paint, [0.0, 0.0, 0.0], 1.0)
        };
        canvas.use_full_grain(&gpu, &mut style, 10, 512, &vec![128u8; 512 * 512]);
        canvas.begin_stroke(doc.current(), style);
        canvas.add_stamps(&[Stamp::round(Vec2::new(32.0, 32.0), 20.0, 0.02)]);
        canvas.end_stroke();
        canvas.render(&gpu, &mut doc, None);
        let layer = canvas.read_layer(&gpu, doc.current()).unwrap();
        pixel(&layer, 64, 32, 32)[3]
    };
    let (dry, wet) = (cover(0.0), cover(1.0));
    assert!(dry >= 120 && wet >= 120, "dry {dry}, wet {wet}");
}

#[test]
fn the_library_s_sample_stroke_pools_wet_edges_as_the_canvas_does_and_the_pad_keeps_its_middle() {
    let Some(gpu) = gpu() else { return };
    let _check = NoErrors(&gpu);
    // the middle of a wide dot laid fully with wet edges at full: pooled to about 0.78 on the
    // canvas and in the library's sample stroke, kept whole on the studio's pad
    let middle = |preview: bool, sample: bool| {
        let mut doc = Document::new(64, 64);
        let mut canvas = Canvas::new(&gpu, &doc).unwrap();
        let style = StrokeStyle {
            wet_edges: 1.0,
            preview,
            sample,
            ..StrokeStyle::new(StrokeTool::Paint, [0.0, 0.0, 0.0], 1.0)
        };
        canvas.begin_stroke(doc.current(), style);
        canvas.add_stamps(&[Stamp::round(Vec2::new(32.0, 32.0), 20.0, 1.0)]);
        canvas.end_stroke();
        canvas.render(&gpu, &mut doc, None);
        pixel(&canvas.read_layer(&gpu, doc.current()).unwrap(), 64, 32, 32)[3]
    };
    let (on_canvas, pad, sample) = (middle(false, false), middle(true, false), middle(true, true));
    assert!(on_canvas.abs_diff(200) <= 4, "{on_canvas}");
    assert_eq!(sample, on_canvas);
    assert_eq!(pad, 255);
}

#[test]
fn a_tapered_round_tip_thins_its_rim_too() {
    let Some(gpu) = gpu() else { return };
    let _check = NoErrors(&gpu);
    // the same small stamp, as drawn and as a taper thinned a bigger one to: the tapered one
    // drawn as the whole stamp scaled down, reaching less far past its size (the ink across its
    // middle, in pixels of full paint: as its edge is softened, a count of the pixels past half
    // goes by whole pixels and can't tell them apart)
    let width = |taper: f32| {
        let mut doc = Document::new(64, 64);
        let mut canvas = Canvas::new(&gpu, &doc).unwrap();
        let mut s = style(StrokeTool::Paint, 1.0);
        s.hardness = 0.95;
        canvas.begin_stroke(doc.current(), s);
        canvas.add_stamps(&[Stamp { taper, ..dot(Vec2::new(32.0, 32.0), 2.0) }]);
        canvas.end_stroke();
        canvas.render(&gpu, &mut doc, None);
        let px = canvas.read_composite(&gpu).unwrap();
        (0..64).map(|x| f32::from(255 - pixel(&px, 64, x, 32)[0]) / 255.0).sum::<f32>()
    };
    let (whole, tapered) = (width(1.0), width(0.2));
    assert!(tapered + 0.2 < whole, "{tapered} {whole}");
}

#[test]
fn a_stamp_taller_than_wide_draws_in_full() {
    let Some(gpu) = gpu() else { return };
    let _check = NoErrors(&gpu);
    let mut doc = Document::new(64, 64);
    let mut canvas = Canvas::new(&gpu, &doc).unwrap();
    canvas.begin_stroke(doc.current(), style(StrokeTool::Paint, 1.0));
    // 8 px wide, 24 px tall
    canvas.add_stamps(&[Stamp { roundness: 3.0, ..dot(Vec2::new(32.0, 32.0), 4.0) }]);
    canvas.end_stroke();
    canvas.render(&gpu, &mut doc, None);
    let px = canvas.read_composite(&gpu).unwrap();
    let painted = |x: u32, y: u32| pixel(&px, 64, x, y)[0] < 128;
    assert!(painted(32, 32 + 9) && painted(32, 32 - 9), "its height");
    assert!(!painted(32 + 7, 32), "its width");
}

#[test]
fn canvases_take_turns_with_a_shared_stroke_and_make_brush_images_when_wanted() {
    let Some(gpu) = gpu() else { return };
    let _check = NoErrors(&gpu);
    let shared = procraft_gpu::SharedStroke::new(&gpu, 64, 64);
    let mut docs = [Document::new(64, 64), Document::new(64, 64)];
    let mut a = Canvas::for_drawn_strokes(&gpu, &docs[0], &shared).unwrap();
    let mut b = Canvas::for_drawn_strokes(&gpu, &docs[1], &shared).unwrap();
    assert!(!a.has_brush_images() && !b.has_brush_images());
    assert!(a.textures().contains(shared.texture()) && b.textures().contains(shared.texture()));
    // a stroke on each in turn, through the one texture: each keeps only its own
    let [da, db] = &mut docs;
    a.begin_stroke(da.current(), style(StrokeTool::Paint, 1.0));
    a.add_stamps(&[dot(Vec2::new(16.0, 16.0), 6.0)]);
    a.end_stroke();
    a.render(&gpu, da, None);
    // stamps want the brush images: made then
    assert!(a.has_brush_images());
    b.begin_stroke(db.current(), style(StrokeTool::Paint, 1.0));
    b.add_stamps(&[dot(Vec2::new(48.0, 48.0), 6.0)]);
    b.end_stroke();
    b.render(&gpu, db, None);
    let (la, lb) = (a.read_layer(&gpu, da.current()).unwrap(), b.read_layer(&gpu, db.current()).unwrap());
    assert_eq!(pixel(&la, 64, 16, 16)[3], 255);
    assert_eq!(pixel(&la, 64, 48, 48)[3], 0);
    assert_eq!(pixel(&lb, 64, 48, 48)[3], 255);
    assert_eq!(pixel(&lb, 64, 16, 16)[3], 0);
    // let go, and an ordinary canvas made to draw in the shared texture
    a.let_go_of_brush_images(&gpu);
    assert!(!a.has_brush_images());
    let mut c = Canvas::new(&gpu, da).unwrap();
    assert!(c.draw_strokes_in(&gpu, &shared));
    assert!(c.textures().contains(shared.texture()));
}

#[test]
fn a_turned_grain_rolling_along_a_stroke_smears_along_it() {
    let Some(gpu) = gpu() else { return };
    let _check = NoErrors(&gpu);
    // how much the coverage changes from pixel to pixel along the middle of a straight stroke
    let roughness = |rotation: f32| {
        let mut doc = Document::new(400, 96);
        let mut canvas = Canvas::new(&gpu, &doc).unwrap();
        let style = StrokeStyle {
            grain: Some(3),
            grain_mode: procraft_engine::brush::GrainMode::Moving,
            grain_depth: 1.0,
            grain_scale: 128.0,
            ..style(StrokeTool::Paint, 1.0)
        };
        canvas.begin_stroke(doc.current(), style);
        let stamps: Vec<Stamp> = (0..360)
            .map(|x| {
                let center = Vec2::new(20.0 + x as f32, 48.0);
                Stamp { grain_offset: center, grain_turn: rotation, ..Stamp::round(center, 30.0, 0.02) }
            })
            .collect();
        canvas.add_stamps(&stamps);
        canvas.end_stroke();
        canvas.render(&gpu, &mut doc, None);
        let layer = canvas.read_layer(&gpu, doc.current()).unwrap();
        (120..280)
            .map(|x| i32::from(pixel(&layer, 400, x, 48)[3]).abs_diff(i32::from(pixel(&layer, 400, x + 1, 48)[3])))
            .sum::<u32>()
    };
    // unturned the grain stays put on the canvas, crisp under every stamp; turned half way round
    // each stamp reads it running the other way, so it blurs out along the stroke
    let (still, turned) = (roughness(0.0), roughness(std::f32::consts::PI));
    assert!(turned * 3 < still, "{turned} against {still}");
}

#[test]
fn a_drawn_stroke_takes_its_grain_from_a_picture_of_its_own() {
    use wgpu::util::DeviceExt;
    let Some(gpu) = gpu() else { return };
    let _check = NoErrors(&gpu);
    let mut doc = Document::new(32, 32);
    let mut canvas = Canvas::new(&gpu, &doc).unwrap();
    // the grain: black on the left half, white on the right (in as many layers as an array
    // needs to be read on this backend, as the app's are)
    let layers = gpu.array_layers_least();
    let pixels: Vec<u8> = (0..32 * 32 * layers).map(|i| if i % 32 < 16 { 0 } else { 255 }).collect();
    let picture = gpu.device.create_texture_with_data(
        &gpu.queue,
        &wgpu::TextureDescriptor {
            label: Some("stroke grain"),
            size: wgpu::Extent3d { width: 32, height: 32, depth_or_array_layers: layers },
            mip_level_count: 1,
            sample_count: 1,
            dimension: wgpu::TextureDimension::D2,
            format: wgpu::TextureFormat::R8Unorm,
            usage: wgpu::TextureUsages::TEXTURE_BINDING,
            view_formats: &[],
        },
        wgpu::util::TextureDataOrder::LayerMajor,
        &pixels,
    );
    let grain = picture.create_view(&wgpu::TextureViewDescriptor {
        dimension: Some(wgpu::TextureViewDimension::D2Array),
        ..Default::default()
    });
    // a stroke with a grain fixed to the canvas, all of it deep, drawn into from elsewhere: a
    // band across the middle
    let grained = StrokeStyle {
        grain: Some(3),
        grain_depth: 1.0,
        grain_scale: 7.0,
        grain_rotation: 0.4,
        ..StrokeStyle::new(StrokeTool::Paint, [0.0; 3], 1.0)
    };
    canvas.begin_drawn_stroke(doc.current(), grained);
    canvas.set_stroke_grain(&gpu.device, &grain);
    // stamped into the stroke here (as a projection would draw it)
    canvas.add_stamps(&(0..32).map(|x| dot(Vec2::new(x as f32, 16.0), 5.0)).collect::<Vec<_>>());
    canvas.end_stroke();
    canvas.render(&gpu, &mut doc, None);
    let layer = canvas.read_layer(&gpu, doc.current()).unwrap();
    // painted where the picture is white, not where it is black, whatever the brush's own grain
    assert_eq!(pixel(&layer, 32, 24, 16)[3], 255);
    assert_eq!(pixel(&layer, 32, 8, 16)[3], 0);
    // the picture goes with the stroke: the next one reads the brush's grains again
    canvas.begin_stroke(doc.current(), style(StrokeTool::Paint, 1.0));
    canvas.add_stamps(&[dot(Vec2::new(8.0, 8.0), 3.0)]);
    canvas.end_stroke();
    canvas.render(&gpu, &mut doc, None);
    assert_eq!(pixel(&canvas.read_layer(&gpu, doc.current()).unwrap(), 32, 8, 8)[3], 255);
}

#[test]
fn the_grey_view_shows_each_colour_as_the_grey_of_its_luminance() {
    let Some(gpu) = gpu() else { return };
    let _check = NoErrors(&gpu);
    let format = wgpu::TextureFormat::Rgba8Unorm;
    // a background of each sRGB primary, shown in colour and in greys
    for (colour, grey) in [([1.0, 0.0, 0.0], 0.2126f32), ([0.0, 1.0, 0.0], 0.7152), ([0.0, 0.0, 1.0], 0.0722)] {
        let mut doc = Document::new(10, 10);
        doc.background = colour;
        let mut canvas = Canvas::new(&gpu, &doc).unwrap();
        let target = gpu.device.create_texture(&wgpu::TextureDescriptor {
            label: None,
            size: wgpu::Extent3d { width: 10, height: 10, depth_or_array_layers: 1 },
            mip_level_count: 1,
            sample_count: 1,
            dimension: wgpu::TextureDimension::D2,
            format,
            usage: wgpu::TextureUsages::RENDER_ATTACHMENT | wgpu::TextureUsages::COPY_SRC,
            view_formats: &[],
        });
        let view = target.create_view(&Default::default());
        let to_screen = View::fit((10, 10), (10, 10)).to_screen();
        let shown = |canvas: &mut Canvas, doc: &mut Document, grey: bool| {
            canvas.render(
                &gpu,
                doc,
                Some(Target {
                    view: &view,
                    format,
                    size: (10, 10),
                    to_screen,
                    surround: [0.0; 3],
                    grid: None,
                    selection: None,
                    backdrop: None,
                    convert: None,
                    lut: None,
                    crisp_from: f32::INFINITY,
                    look: grey.then_some(procraft_gpu::GREY_LOOK),
                    traced: false,
                }),
            );
            pixel(&read(&gpu, &target, 10, 10), 10, 5, 5)
        };
        let byte = |c: f32| (c * 255.0).round() as u8;
        assert_eq!(shown(&mut canvas, &mut doc, false), [byte(colour[0]), byte(colour[1]), byte(colour[2]), 255]);
        // the grey of the same luminance, through sRGB's tone curve
        let encoded = if grey <= 0.003_130_8 { grey * 12.92 } else { 1.055 * grey.powf(1.0 / 2.4) - 0.055 };
        let [r, g, b, a] = shown(&mut canvas, &mut doc, true);
        assert!(r == g && g == b && a == 255, "{colour:?} shown {r} {g} {b}");
        assert!(i32::from(r).abs_diff(i32::from(byte(encoded))) <= 1, "{colour:?}: {r}, not {}", byte(encoded));
        // the composite itself (what's read and recorded) keeps its colour
        assert_eq!(
            pixel(&canvas.read_composite(&gpu).unwrap(), 10, 5, 5)[..3],
            [byte(colour[0]), byte(colour[1]), byte(colour[2])]
        );
    }
}

#[test]
fn a_look_shows_the_canvas_through_its_matrix_on_the_screen_alone() {
    let Some(gpu) = gpu() else { return };
    let _check = NoErrors(&gpu);
    let format = wgpu::TextureFormat::Rgba8Unorm;
    let mut doc = Document::new(10, 10);
    doc.background = [1.0, 0.0, 0.0];
    let mut canvas = Canvas::new(&gpu, &doc).unwrap();
    let target = gpu.device.create_texture(&wgpu::TextureDescriptor {
        label: None,
        size: wgpu::Extent3d { width: 10, height: 10, depth_or_array_layers: 1 },
        mip_level_count: 1,
        sample_count: 1,
        dimension: wgpu::TextureDimension::D2,
        format,
        usage: wgpu::TextureUsages::RENDER_ATTACHMENT | wgpu::TextureUsages::COPY_SRC,
        view_formats: &[],
    });
    let view = target.create_view(&Default::default());
    let to_screen = View::fit((10, 10), (10, 10)).to_screen();
    let mut shown = |look: Option<procraft_gpu::ViewLook>| {
        canvas.render(
            &gpu,
            &mut doc,
            Some(Target {
                view: &view,
                format,
                size: (10, 10),
                to_screen,
                surround: [0.0; 3],
                grid: None,
                selection: None,
                backdrop: None,
                convert: None,
                lut: None,
                crisp_from: f32::INFINITY,
                look,
                traced: false,
            }),
        );
        pixel(&read(&gpu, &target, 10, 10), 10, 5, 5)
    };
    // each colour taken from 1: red shows as cyan
    let invert = [[-1.0, 0.0, 0.0, 1.0], [0.0, -1.0, 0.0, 1.0], [0.0, 0.0, -1.0, 1.0]];
    assert_eq!(shown(Some(invert)), [0, 255, 255, 255]);
    // red and green swapped: red shows as green
    let swap = [[0.0, 1.0, 0.0, 0.0], [1.0, 0.0, 0.0, 0.0], [0.0, 0.0, 1.0, 0.0]];
    assert_eq!(shown(Some(swap)), [0, 255, 0, 255]);
    // more than all of a colour is clipped; what is added is linear light (0.3185 is sRGB's 0.6)
    let brighter = [[4.0, 0.0, 0.0, 0.318_547], [0.0, 4.0, 0.0, 0.318_547], [0.0, 0.0, 4.0, 0.318_547]];
    let [r, g, b, a] = shown(Some(brighter));
    assert!(r == 255 && g.abs_diff(153) <= 1 && g == b && a == 255, "{r} {g} {b}");
    assert_eq!(shown(None), [255, 0, 0, 255]);
    // the composite itself (what's read, saved and picked from) keeps its colour
    assert_eq!(pixel(&canvas.read_composite(&gpu).unwrap(), 10, 5, 5)[..3], [255, 0, 0]);
}

#[test]
fn a_small_stamp_s_thin_shape_keeps_its_strength() {
    let Some(gpu) = gpu() else { return };
    let _check = NoErrors(&gpu);
    // a shape that is an upright line, a sixteenth of its width across
    let n = procraft_engine::textures::TEXTURE_SIZE;
    let pixels: Vec<u8> = (0..n * n).map(|i| if (i % n).abs_diff(n / 2) < n / 32 { 255 } else { 0 }).collect();
    let laid = |filtering: f32| {
        let mut doc = Document::new(64, 64);
        let mut canvas = Canvas::new(&gpu, &doc).unwrap();
        let mut brush = Brush::round_pen();
        brush.shape.source = procraft_engine::brush::Source::new(pixels.clone());
        brush.set_setting("shape_filtering", filtering);
        let mut s = StrokeStyle {
            rendering: Rendering::Strongest,
            ..StrokeStyle::for_brush(&brush, StrokeTool::Paint, [0.0, 0.0, 0.0], 1.0, false)
        };
        canvas.use_sources(&gpu, &mut s, &brush);
        canvas.begin_stroke(doc.current(), s);
        // stamps 2 px across, a fifth of a pixel apart: each lays its line where it passes
        let stamps: Vec<Stamp> = (0..100).map(|k| dot(Vec2::new(22.0 + k as f32 * 0.2, 32.0), 1.0)).collect();
        canvas.add_stamps(&stamps);
        canvas.end_stroke();
        canvas.render(&gpu, &mut doc, None);
        let layer = canvas.read_layer(&gpu, doc.current()).unwrap();
        (26..38).map(|x| pixel(&layer, 64, x, 32)[3]).min().unwrap()
    };
    // at the level the size alone would pick the line is averaged to almost nothing, which the
    // strongest stamp can't build past: no coarser than 8 texels a side a quarter of it stays, and
    // no coarser than 16 with classic filtering half
    let (improved, classic) = (laid(2.0), laid(1.0));
    assert!(improved.abs_diff(63) < 12 && classic.abs_diff(127) < 24, "{improved} {classic}");
}

#[test]
fn a_shape_fills_the_quad_that_reaches_past_its_stamp() {
    let Some(gpu) = gpu() else { return };
    let _check = NoErrors(&gpu);
    // a full shape on a stamp 2 px across, in the middle of a pixel: the quad reaches 0.71 px past
    // it each way, so pixels 1.5 px off are laid and pixels 2 px off aren't; squashed to a sliver
    // the quad still reaches as far across it, and a shape's stamp too small to see still lays
    let n = procraft_engine::textures::TEXTURE_SIZE;
    let laid = |stamp: Stamp| {
        let mut doc = Document::new(16, 16);
        let mut canvas = Canvas::new(&gpu, &doc).unwrap();
        let mut brush = Brush::round_pen();
        brush.shape.source = procraft_engine::brush::Source::new(vec![255; n * n]);
        let mut s = style(StrokeTool::Paint, 1.0);
        canvas.use_sources(&gpu, &mut s, &brush);
        canvas.begin_stroke(doc.current(), s);
        canvas.add_stamps(&[stamp]);
        canvas.end_stroke();
        canvas.render(&gpu, &mut doc, None);
        let layer = canvas.read_layer(&gpu, doc.current()).unwrap();
        (
            pixel(&layer, 16, 9, 8)[3],
            pixel(&layer, 16, 10, 8)[3],
            pixel(&layer, 16, 8, 9)[3],
            pixel(&layer, 16, 8, 8)[3],
        )
    };
    let whole = laid(dot(Vec2::new(8.5, 8.5), 1.0));
    assert!(whole.0 > 240 && whole.2 > 240, "{whole:?}");
    let far = laid(dot(Vec2::new(7.9, 8.5), 1.0));
    assert!(far.1 == 0 && far.0 > 240, "{far:?}");
    let sliver = laid(Stamp { roundness: 0.05, ..dot(Vec2::new(8.5, 8.5), 4.0) });
    assert!(sliver.2 < 5 && sliver.3 > 240, "{sliver:?}");
    let sliver = laid(Stamp { roundness: 0.05, ..dot(Vec2::new(8.5, 9.0), 4.0) });
    assert!(sliver.2 > 240, "{sliver:?}");
    let tiny = laid(dot(Vec2::new(8.6, 8.5), 0.02));
    assert!(tiny.3 > 240 && tiny.0 == 0, "{tiny:?}");
}

/// A driver stops work that runs too long, and the device with it. A long stroke goes to the GPU
/// in pieces, its redrawing at the end too, each of them laid as it would have been in one.
#[test]
fn a_stroke_sent_in_pieces_lays_what_it_would_in_one() {
    let Some(gpu) = gpu() else { return };
    let _check = NoErrors(&gpu);
    let stamps = |n: usize| -> Vec<Stamp> {
        (0..n)
            .map(|i| Stamp {
                time_ms: i as f64 * 3.0,
                ..Stamp::round(Vec2::new(20.0 + i as f32 * 0.6, 40.0 + (i as f32 * 0.2).sin() * 20.0), 9.0, 0.4)
            })
            .collect()
    };
    let wet = StrokeStyle {
        wet_pull: Some(0.85),
        dilution: 0.5,
        load: 0.1,
        ..StrokeStyle::new(StrokeTool::Paint, [0.9, 0.2, 0.1], 1.0)
    };
    let styles = [
        ("paint", StrokeStyle::new(StrokeTool::Paint, [0.1, 0.4, 0.9], 0.7)),
        ("erase", style(StrokeTool::Erase, 0.8)),
        ("smudge", StrokeStyle::new(StrokeTool::Smudge, [0.0; 3], 1.0)),
        ("wet paint", wet),
    ];
    for (name, stroke) in styles {
        let laid = |work: Option<u64>| {
            let mut doc = Document::new(128, 96);
            let mut canvas = Canvas::new(&gpu, &doc).unwrap();
            if let Some(work) = work {
                canvas.set_work_at_once(work);
            }
            // something to erase, smudge and mix with
            canvas.begin_stroke(doc.current(), StrokeStyle::new(StrokeTool::Paint, [0.5, 0.6, 0.2], 1.0));
            canvas.add_stamps(&(0..96).map(|y| dot(Vec2::new(64.0, y as f32), 18.0)).collect::<Vec<_>>());
            canvas.end_stroke();
            canvas.render(&gpu, &mut doc, None);
            let before = canvas.pieces_sent();
            // drawn as it comes, then again whole as a stroke's end does
            canvas.begin_stroke(doc.current(), stroke);
            canvas.add_stamps(&stamps(100));
            canvas.render(&gpu, &mut doc, None);
            canvas.replace_stamps(&stamps(140));
            canvas.end_stroke();
            canvas.render(&gpu, &mut doc, None);
            (canvas.read_layer(&gpu, doc.current()).unwrap(), canvas.pieces_sent() - before)
        };
        let (whole, sent) = laid(None);
        assert_eq!(sent, 0, "{name}: this little goes as one piece");
        let (cut, sent) = laid(Some(1));
        assert!(sent > 100, "{name}: {sent} pieces");
        assert!(whole == cut, "{name}: laid differently in pieces");
    }
}

/// A long stroke's end redraws all of it in one render: no more stamps go up at once than a
/// buffer holds (here 50), the rest in renders after it, and the stroke comes out the same, the
/// strokes after it too.
#[test]
fn a_stroke_of_more_stamps_than_one_upload_takes_is_laid_whole() {
    let Some(gpu) = gpu() else { return };
    let _check = NoErrors(&gpu);
    let stamps = |n: usize, y: f32| -> Vec<Stamp> {
        (0..n)
            .map(|i| Stamp {
                time_ms: i as f64 * 3.0,
                ..Stamp::round(Vec2::new(10.0 + i as f32 * 0.5, y + (i as f32 * 0.1).sin() * 12.0), 7.0, 0.35)
            })
            .collect()
    };
    let styles = [
        ("paint", StrokeStyle::new(StrokeTool::Paint, [0.1, 0.4, 0.9], 0.7)),
        ("smudge", StrokeStyle::new(StrokeTool::Smudge, [0.0; 3], 1.0)),
    ];
    for (name, stroke) in styles {
        let laid = |most: Option<u64>| {
            let mut doc = Document::new(128, 96);
            let mut canvas = Canvas::new(&gpu, &doc).unwrap();
            if let Some(most) = most {
                canvas.set_stamps_at_once(most);
            }
            canvas.begin_stroke(doc.current(), StrokeStyle::new(StrokeTool::Paint, [0.5, 0.6, 0.2], 1.0));
            canvas.add_stamps(&(0..96).map(|y| dot(Vec2::new(64.0, y as f32), 18.0)).collect::<Vec<_>>());
            canvas.end_stroke();
            canvas.render(&gpu, &mut doc, None);
            // drawn as it comes, then again whole as a stroke's end does: 220 stamps at once
            canvas.begin_stroke(doc.current(), stroke);
            canvas.add_stamps(&stamps(120, 30.0));
            canvas.render(&gpu, &mut doc, None);
            canvas.replace_stamps(&stamps(220, 30.0));
            canvas.end_stroke();
            canvas.render(&gpu, &mut doc, None);
            // and one after it
            canvas.begin_stroke(doc.current(), StrokeStyle::new(StrokeTool::Paint, [0.9, 0.1, 0.3], 1.0));
            canvas.add_stamps(&stamps(80, 70.0));
            canvas.end_stroke();
            canvas.render(&gpu, &mut doc, None);
            canvas.read_layer(&gpu, doc.current()).unwrap()
        };
        let whole = laid(None);
        assert!(whole.chunks(4).any(|p| p[3] > 0), "{name}: something laid");
        assert!(whole == laid(Some(50)), "{name}: laid differently 50 stamps at a time");
    }
}

/// Behind with a fast stroke, a frame finds a tip for each input event since the last: only the
/// last is ever seen, so the others are left out, and the stroke comes out the same.
#[test]
fn a_tip_taken_off_before_it_shows_is_not_drawn() {
    let Some(gpu) = gpu() else { return };
    let _check = NoErrors(&gpu);
    let laid = |frames: usize| {
        let mut doc = Document::new(128, 128);
        let mut canvas = Canvas::new(&gpu, &doc).unwrap();
        canvas.set_work_at_once(1);
        canvas.begin_stroke(doc.current(), style(StrokeTool::Paint, 0.6));
        for i in 0..60 {
            let at = Vec2::new(20.0 + i as f32, 40.0);
            canvas.add_stamps(&[dot(at, 6.0)]);
            canvas.set_tip(&[dot(at + Vec2::new(6.0, 12.0), 14.0), dot(at + Vec2::new(12.0, 16.0), 14.0)]);
            if i % frames == 0 {
                canvas.render(&gpu, &mut doc, None);
            }
        }
        canvas.render(&gpu, &mut doc, None);
        let sent = canvas.pieces_sent();
        canvas.end_stroke();
        canvas.render(&gpu, &mut doc, None);
        (canvas.read_layer(&gpu, doc.current()).unwrap(), sent)
    };
    // each event its own frame, then a frame every twenty
    let (each, sent_each) = laid(1);
    let (behind, sent_behind) = laid(20);
    assert!(each == behind, "the stroke came out differently");
    // in one frame, sixty stamps and at most the last tip's two: none of the others were sent
    assert!(sent_behind < sent_each / 2 + 8, "{sent_behind} pieces of {sent_each}");
}

/// A stroke redrawn at its end goes to the GPU as many pieces however it was drawn, and a stamp
/// reaching past the canvas counts only for what it covers on it.
#[test]
fn a_long_stroke_of_large_stamps_is_more_than_one_piece() {
    let Some(gpu) = gpu() else { return };
    let _check = NoErrors(&gpu);
    let mut doc = Document::new(1024, 1024);
    let mut canvas = Canvas::new(&gpu, &doc).unwrap();
    let across =
        |n: usize| -> Vec<Stamp> { (0..n).map(|i| dot(Vec2::new(512.0, 300.0 + (i % 400) as f32), 300.0)).collect() };
    canvas.begin_stroke(doc.current(), style(StrokeTool::Paint, 0.5));
    canvas.replace_stamps(&across(4000));
    canvas.end_stroke();
    canvas.render(&gpu, &mut doc, None);
    assert!(canvas.pieces_sent() >= 16, "{} pieces", canvas.pieces_sent());
    assert!(pixel(&canvas.read_layer(&gpu, doc.current()).unwrap(), 1024, 512, 512)[3] > 100);
    // the same stamps all off the canvas are next to nothing
    let sent = canvas.pieces_sent();
    canvas.begin_stroke(doc.current(), style(StrokeTool::Paint, 0.5));
    canvas.replace_stamps(&(0..4000).map(|_| dot(Vec2::new(-400.0, -400.0), 300.0)).collect::<Vec<_>>());
    canvas.end_stroke();
    canvas.render(&gpu, &mut doc, None);
    assert_eq!(canvas.pieces_sent(), sent);
}

#[test]
fn a_hard_round_tip_s_thinnest_line_keeps_close_to_its_size() {
    let Some(gpu) = gpu() else { return };
    let _check = NoErrors(&gpu);
    // the ink across a line of hard round stamps (pixels of full paint, wherever the line falls
    // on the pixels), laid as a stroke spaces them
    let ink = |radius: f32, gap: f32| {
        let offsets = [0.0, 0.25, 0.5, 0.75];
        let total: f32 = offsets
            .iter()
            .map(|&off| {
                let mut doc = Document::new(64, 64);
                let mut canvas = Canvas::new(&gpu, &doc).unwrap();
                let mut s = style(StrokeTool::Paint, 1.0);
                s.hardness = 0.98;
                canvas.begin_stroke(doc.current(), s);
                let stamps: Vec<Stamp> = (0..)
                    .map(|i| 8.0 + i as f32 * gap)
                    .take_while(|&x| x < 56.0)
                    .map(|x| dot(Vec2::new(x, 32.0 + off), radius))
                    .collect();
                canvas.add_stamps(&stamps);
                canvas.end_stroke();
                canvas.render(&gpu, &mut doc, None);
                let px = canvas.read_composite(&gpu).unwrap();
                (16..48).map(|y| f32::from(255 - pixel(&px, 64, 32, y)[0]) / 255.0).sum::<f32>()
            })
            .sum();
        total / offsets.len() as f32
    };
    // the least tip (half a pixel across) lays a line about one and a half pixels of paint, not
    // the two and a quarter a tip reaching as far as a big one's would
    let least = ink(0.25, 0.6);
    assert!(least > 1.2 && least < 1.8, "{least}");
    // from about 6 px across a line is as wide as before: d + 1.5 or so
    let wide = ink(4.0, 1.35);
    assert!((wide - 9.5).abs() < 0.3, "{wide}");
}

#[test]
fn each_stamp_draws_with_its_own_tip_from_the_stroke_s_set() {
    let Some(gpu) = gpu() else { return };
    let _check = NoErrors(&gpu);
    let mut doc = Document::new(128, 64);
    let mut canvas = Canvas::new(&gpu, &doc).unwrap();
    // two tips: a whole square, and its left half only
    let side = 32_usize;
    let whole = vec![255_u8; side * side];
    let half: Vec<u8> = (0..side * side).map(|i| if i % side < side / 2 { 255 } else { 0 }).collect();
    for rule in [None, Some(Rendering::Capped)] {
        let mut style = style(StrokeTool::Paint, 1.0);
        if let Some(r) = rule {
            style.rendering = r;
        }
        canvas.use_tip_set(&gpu, &mut style, 0x5e7, side as u32, &[&whole, &half], TipKind::Mask);
        assert_eq!(style.full_shape, Some(0x5e7));
        let layer = doc.add_layer();
        canvas.render(&gpu, &mut doc, None);
        canvas.begin_stroke(layer, style);
        let first = Stamp { tip: 0, ..Stamp::round(Vec2::new(32.0, 32.0), 16.0, 1.0) };
        let second = Stamp { tip: 1, ..Stamp::round(Vec2::new(96.0, 32.0), 16.0, 1.0) };
        canvas.add_stamps(&[first, second]);
        canvas.end_stroke();
        canvas.render(&gpu, &mut doc, None);
        let px = canvas.read_layer(&gpu, layer).unwrap();
        let a = |x: u32| pixel(&px, 128, x, 32)[3];
        // the first whole, the second its left half (a tip past the set's last is its last)
        assert!(a(24) > 240 && a(40) > 240, "{rule:?}: {} {}", a(24), a(40));
        assert!(a(88) > 240 && a(104) < 16, "{rule:?}: {} {}", a(88), a(104));
    }
}

#[test]
fn a_tip_s_kind_colours_its_stamps_and_a_threshold_makes_them_hard() {
    let Some(gpu) = gpu() else { return };
    let _check = NoErrors(&gpu);
    let mut doc = Document::new(64, 64);
    let mut canvas = Canvas::new(&gpu, &doc).unwrap();
    let side = 32_usize;
    // one picture of a colour all over, opaque; drawn with a blue brush and a white secondary
    let tip = |rgba: [u8; 4]| rgba.repeat(side * side);
    let mut laid = |kind: TipKind, picture: &[u8], stamp: Stamp| {
        let mut s = style(StrokeTool::Paint, 1.0);
        s.color = [0.0, 0.0, 1.0];
        s.secondary = [1.0, 1.0, 1.0];
        canvas.use_tip_set(&gpu, &mut s, 0x7a0 + kind as u64 + u64::from(picture[0]), side as u32, &[picture], kind);
        assert_eq!(s.tip_kind, kind);
        let layer = doc.add_layer();
        canvas.render(&gpu, &mut doc, None);
        canvas.begin_stroke(layer, s);
        canvas.add_stamps(&[stamp]);
        canvas.end_stroke();
        canvas.render(&gpu, &mut doc, None);
        pixel(&canvas.read_layer(&gpu, layer).unwrap(), 64, 32, 32)
    };
    let stamp = Stamp::round(Vec2::new(32.0, 32.0), 20.0, 1.0);
    // a picture in its own colour: red, whatever the brush's
    let red = laid(TipKind::Picture, &tip([255, 0, 0, 255]), stamp);
    assert!(red[0] > 240 && red[2] < 16 && red[3] > 240, "{red:?}");
    // a lightness map: a middle grey keeps the brush's blue; white makes it white; at no strength
    // white keeps it too
    let mid = laid(TipKind::Lightness, &tip([128, 128, 128, 255]), stamp);
    assert!(mid[2] > 240 && mid[0] < 16, "{mid:?}");
    let white = laid(TipKind::Lightness, &tip([255, 255, 255, 255]), stamp);
    assert!(white[0] > 240 && white[1] > 240 && white[2] > 240, "{white:?}");
    let weak = laid(TipKind::Lightness, &tip([254, 254, 254, 255]), Stamp { lightness: 0.0, ..stamp });
    assert!(weak[2] > 240 && weak[0] < 16, "{weak:?}");
    // a gradient map: black the colour, white the secondary, between them between
    let gradient = laid(TipKind::Gradient, &tip([128, 128, 128, 255]), stamp);
    assert!(gradient[0].abs_diff(128) <= 8 && gradient[2] > 240, "{gradient:?}");
    // a texture's grey as the colour's lightness: a middle grey keeps it, white whitens it
    let textured = |grey: u8, rule: u32| {
        let mut doc = Document::new(64, 64);
        let mut canvas = Canvas::new(&gpu, &doc).unwrap();
        let mut s = style(StrokeTool::Paint, 1.0);
        s.color = [0.0, 0.0, 1.0];
        s.secondary = [1.0, 1.0, 1.0];
        canvas.use_full_grain(
            &gpu,
            &mut s,
            0x9e0 + u64::from(grey) + u64::from(rule),
            side as u32,
            &vec![grey; side * side],
        );
        s.grain_mode = procraft_engine::brush::GrainMode::Moving;
        s.grain_scale = 32.0;
        s.grain_depth = 1.0;
        s.grain_blend = rule;
        let layer = doc.add_layer();
        canvas.render(&gpu, &mut doc, None);
        canvas.begin_stroke(layer, s);
        canvas.add_stamps(&[Stamp {
            grain_offset: Vec2::new(32.0, 32.0),
            ..Stamp::round(Vec2::new(32.0, 32.0), 20.0, 1.0)
        }]);
        canvas.end_stroke();
        canvas.render(&gpu, &mut doc, None);
        pixel(&canvas.read_layer(&gpu, layer).unwrap(), 64, 32, 32)
    };
    let kept = textured(128, 46);
    assert!(kept[2] > 240 && kept[0] < 16 && kept[3] > 240, "{kept:?}");
    let whitened = textured(255, 46);
    assert!(whitened[0] > 240 && whitened[1] > 240, "{whitened:?}");
    // its grey a colour between the colour and the secondary
    let between = textured(128, 47);
    assert!(between[0].abs_diff(128) <= 10 && between[2] > 240 && between[3] > 240, "{between:?}");
    // a soft mask a third there: as it is, then hard under a threshold below it, and gone under
    // one above it (none of it within its soft share)
    let third = vec![85_u8; side * side];
    let soft = laid(TipKind::Mask, &third, stamp);
    assert!(soft[3].abs_diff(85) <= 4, "{soft:?}");
    let hard = laid(TipKind::Mask, &third, Stamp { threshold: [0.8, 0.0], ..stamp });
    assert!(hard[3] > 250, "{hard:?}");
    let gone = laid(TipKind::Mask, &third, Stamp { threshold: [0.5, 0.0], ..stamp });
    assert!(gone[3] < 4, "{gone:?}");
    let kept = laid(TipKind::Mask, &third, Stamp { threshold: [0.5, 0.8], ..stamp });
    assert!(kept[3].abs_diff(85) <= 4, "{kept:?}");
}

#[test]
fn a_texture_rule_takes_a_dab_s_paint_by_its_strength() {
    let Some(gpu) = gpu() else { return };
    let _check = NoErrors(&gpu);
    let mut doc = Document::new(64, 64);
    let mut canvas = Canvas::new(&gpu, &doc).unwrap();
    // a texture half there, laid over the whole stamp: multiplied by strength (32), subtracted (33)
    let side = 64_usize;
    let grey = vec![128_u8; side * side];
    let laid = |canvas: &mut Canvas, doc: &mut Document, rule: u32, strength: f32| {
        let mut s = style(StrokeTool::Paint, 1.0);
        canvas.use_full_grain(&gpu, &mut s, 0x7e7 + u64::from(rule), side as u32, &grey);
        s.grain_mode = procraft_engine::brush::GrainMode::Moving;
        s.grain_scale = 64.0;
        s.grain_depth = 1.0;
        s.grain_blend = rule;
        let layer = doc.add_layer();
        canvas.render(&gpu, doc, None);
        canvas.begin_stroke(layer, s);
        let stamp = Stamp { grain_depth: strength, ..Stamp::round(Vec2::new(32.0, 32.0), 20.0, 1.0) };
        canvas.add_stamps(&[Stamp { grain_offset: stamp.center, ..stamp }]);
        canvas.end_stroke();
        canvas.render(&gpu, doc, None);
        pixel(&canvas.read_layer(&gpu, layer).unwrap(), 64, 32, 32)[3]
    };
    // a half: multiplied at full strength, half the paint; at half strength a quarter
    assert!(laid(&mut canvas, &mut doc, 32, 1.0).abs_diff(128) <= 4);
    assert!(laid(&mut canvas, &mut doc, 32, 0.5).abs_diff(64) <= 4);
    // subtracted at full strength: half left; at half strength, the strength's shortfall too
    assert!(laid(&mut canvas, &mut doc, 33, 1.0).abs_diff(127) <= 4);
    assert!(laid(&mut canvas, &mut doc, 33, 0.5) <= 4);
    // softly, half strength takes half the texture: all but a quarter left
    assert!(laid(&mut canvas, &mut doc, 33 + 16, 0.5).abs_diff(191) <= 4);
}

#[test]
fn a_paper_takes_paint_in_its_hollows_shows_in_the_background_and_changes_nothing_when_none() {
    let Some(gpu) = gpu() else { return };
    let _check = NoErrors(&gpu);
    // a tile whose left half is a hollow and right half a peak: across a canvas pixel a tile
    // pixel wide, its columns 0 to 127 hollow and 128 to 255 peak
    let n = TEXTURE_SIZE;
    let tile: Vec<u8> = (0..n * n).map(|i| if i % n < n / 2 { 0 } else { 255 }).collect();
    let paper = |strength: f32, depth: f32, colour: Option<[f32; 3]>| procraft_gpu::CanvasPaper {
        tile: tile.clone(),
        strength,
        scale: 1.0,
        depth,
        tooth: 0.0,
        colour,
    };
    // a stroke across the canvas (painted, or erased from black), what it laid and the canvas
    let laid = |paper: Option<&procraft_gpu::CanvasPaper>, tool: StrokeTool| {
        let mut doc = Document::new(256, 16);
        let mut canvas = Canvas::new(&gpu, &doc).unwrap();
        if tool == StrokeTool::Erase {
            canvas.begin_stroke(doc.current(), style(StrokeTool::Paint, 1.0));
            canvas.add_stamps(&(0..33).map(|k| dot(Vec2::new(k as f32 * 8.0, 8.0), 12.0)).collect::<Vec<_>>());
            canvas.end_stroke();
            canvas.render(&gpu, &mut doc, None);
        }
        canvas.set_paper(&gpu, paper);
        canvas.begin_stroke(doc.current(), style(tool, 1.0));
        canvas.add_stamps(&(0..33).map(|k| dot(Vec2::new(k as f32 * 8.0, 8.0), 6.0)).collect::<Vec<_>>());
        canvas.end_stroke();
        canvas.render(&gpu, &mut doc, None);
        (canvas.read_layer(&gpu, doc.current()).unwrap(), canvas.read_composite(&gpu).unwrap())
    };
    for tool in [StrokeTool::Paint, StrokeTool::Erase] {
        let (plain, plain_canvas) = laid(None, tool);
        // a paper that takes nothing (strength 0, flat background) changes not a pixel
        let (flat, flat_canvas) = laid(Some(&paper(0.0, 0.0, None)), tool);
        assert!(plain == flat && plain_canvas == flat_canvas, "{tool:?}");
        // a strong one: the hollows take three quarters of the paint, the peaks none
        let (taken, _) = laid(Some(&paper(0.75, 0.0, None)), tool);
        let (hollow, peak) = (pixel(&taken, 256, 60, 8), pixel(&taken, 256, 190, 8));
        assert_eq!(peak, pixel(&plain, 256, 190, 8), "{tool:?}");
        let before = f32::from(pixel(&plain, 256, 60, 8)[3]);
        let expected = match tool {
            // a quarter of what the eraser took is taken
            StrokeTool::Erase => 255.0 - (255.0 - before) * 0.25,
            _ => before * 0.25,
        };
        assert!((f32::from(hollow[3]) - expected).abs() <= 3.0, "{tool:?}: {hollow:?}, not {expected}");
        assert!(before > 200.0 || tool == StrokeTool::Erase, "{before}");
    }
    // shown under the art: its colour, its hollows darker as deep as it says; hidden with the
    // background
    let mut doc = Document::new(256, 16);
    let mut canvas = Canvas::new(&gpu, &doc).unwrap();
    canvas.set_paper(&gpu, Some(&paper(0.0, 0.5, Some([1.0, 0.0, 0.0]))));
    canvas.render(&gpu, &mut doc, None);
    let shown = canvas.read_composite(&gpu).unwrap();
    assert_eq!(pixel(&shown, 256, 190, 8), [255, 0, 0, 255]);
    let hollow = pixel(&shown, 256, 60, 8);
    assert!(hollow[0].abs_diff(128) <= 1 && hollow[1] == 0 && hollow[3] == 255, "{hollow:?}");
    canvas.set_paper(&gpu, None);
    canvas.render(&gpu, &mut doc, None);
    assert_eq!(pixel(&canvas.read_composite(&gpu).unwrap(), 256, 60, 8), [255, 255, 255, 255]);
}

#[test]
fn wet_paint_takes_the_paper_as_dry_paint_does_and_a_smudge_moves_paint_as_it_did() {
    let Some(gpu) = gpu() else { return };
    let _check = NoErrors(&gpu);
    // a tile whose left half is a hollow and right half a peak, a canvas pixel a tile pixel: its
    // columns 0 to 127 hollow and 128 to 255 peak
    let n = TEXTURE_SIZE;
    let tile: Vec<u8> = (0..n * n).map(|i| if i % n < n / 2 { 0 } else { 255 }).collect();
    let paper = |strength: f32, tooth: f32| procraft_gpu::CanvasPaper {
        tile: tile.clone(),
        strength,
        scale: 1.0,
        depth: 0.0,
        tooth,
        colour: None,
    };
    // a wet stamp over the hollow (60, 32) and one over the peak (190, 32), as wet as `wetness`:
    // what each laid there
    let laid = |paper: Option<&procraft_gpu::CanvasPaper>, wetness: f32| {
        let mut doc = Document::new(256, 64);
        let mut canvas = Canvas::new(&gpu, &doc).unwrap();
        canvas.set_paper(&gpu, paper);
        let style =
            StrokeStyle { wet_pull: Some(0.5), wetness, ..StrokeStyle::new(StrokeTool::Paint, [0.0, 0.0, 0.0], 1.0) };
        canvas.begin_stroke(doc.current(), style);
        canvas.add_stamps(&[
            Stamp::round(Vec2::new(60.0, 32.0), 20.0, 1.0),
            Stamp::round(Vec2::new(190.0, 32.0), 20.0, 1.0),
        ]);
        canvas.end_stroke();
        canvas.render(&gpu, &mut doc, None);
        let layer = canvas.read_layer(&gpu, doc.current()).unwrap();
        (pixel(&layer, 256, 60, 32)[3], pixel(&layer, 256, 190, 32)[3])
    };
    let (hollow, peak) = laid(None, 1.0);
    assert!(hollow > 250 && peak > 250, "{hollow} {peak}");
    // a paper that takes nothing changes not a pixel
    assert_eq!(laid(Some(&paper(0.0, 0.0)), 1.0), (hollow, peak));
    // a strong one: the hollow takes three quarters of the paint, the peak none, as a dry stroke's
    let (taken, kept) = laid(Some(&paper(0.75, 0.0)), 1.0);
    assert!(taken.abs_diff(64) <= 4 && kept == peak, "{taken} {kept}");
    // half as wet: a quarter of its half
    let (half, _) = laid(None, 0.5);
    let (taken, _) = laid(Some(&paper(0.75, 0.0)), 0.5);
    assert!(half.abs_diff(128) < 6 && taken.abs_diff(32) <= 4, "{half} {taken}");
    // with all its tooth, only where the paper stands above its strength: none in the hollow
    let (taken, kept) = laid(Some(&paper(0.5, 1.0)), 1.0);
    assert!(taken <= 2 && kept == peak, "{taken} {kept}");
    // a smudge moves what is there as it did, paper or not
    let smudged = |paper: Option<&procraft_gpu::CanvasPaper>| {
        let mut doc = Document::new(256, 64);
        let mut canvas = Canvas::new(&gpu, &doc).unwrap();
        canvas.begin_stroke(doc.current(), style(StrokeTool::Paint, 1.0));
        canvas.add_stamps(&[dot(Vec2::new(60.0, 32.0), 16.0)]);
        canvas.end_stroke();
        canvas.render(&gpu, &mut doc, None);
        canvas.set_paper(&gpu, paper);
        canvas.begin_stroke(doc.current(), style(StrokeTool::Smudge, 1.0));
        canvas.add_stamps(&(0..12).map(|k| dot(Vec2::new(60.0 + k as f32 * 4.0, 32.0), 12.0)).collect::<Vec<_>>());
        canvas.end_stroke();
        canvas.render(&gpu, &mut doc, None);
        canvas.read_layer(&gpu, doc.current()).unwrap()
    };
    assert!(smudged(None) == smudged(Some(&paper(0.75, 0.0))), "the smudge tool takes no paper");
}

#[test]
fn a_paper_s_tooth_takes_paint_only_above_its_strength_and_none_leaves_it_as_it_was() {
    let Some(gpu) = gpu() else { return };
    let _check = NoErrors(&gpu);
    // a tile whose left half stands at .3 and right half at .7
    let n = TEXTURE_SIZE;
    let tile: Vec<u8> = (0..n * n).map(|i| if i % n < n / 2 { 77 } else { 179 }).collect();
    let paper = |tooth: f32| procraft_gpu::CanvasPaper {
        tile: tile.clone(),
        strength: 0.5,
        scale: 1.0,
        depth: 0.0,
        tooth,
        colour: None,
    };
    // a stroke across the canvas: what it laid, and its alpha over the low half and the high half
    let laid = |paper: Option<&procraft_gpu::CanvasPaper>| {
        let mut doc = Document::new(256, 16);
        let mut canvas = Canvas::new(&gpu, &doc).unwrap();
        canvas.set_paper(&gpu, paper);
        canvas.begin_stroke(doc.current(), style(StrokeTool::Paint, 1.0));
        canvas.add_stamps(&(0..33).map(|k| dot(Vec2::new(k as f32 * 8.0, 8.0), 6.0)).collect::<Vec<_>>());
        canvas.end_stroke();
        canvas.render(&gpu, &mut doc, None);
        let layer = canvas.read_layer(&gpu, doc.current()).unwrap();
        let (low, high) = (f32::from(pixel(&layer, 256, 60, 8)[3]), f32::from(pixel(&layer, 256, 190, 8)[3]));
        (layer, low, high)
    };
    let (_, plain_low, plain_high) = laid(None);
    assert!(plain_low > 200.0 && plain_high > 200.0, "{plain_low} {plain_high}");
    // `got` within 3 levels of `share` of what was laid with no paper
    let near = |got: f32, plain: f32, share: f32| (got - plain * share).abs() <= 3.0;
    // no tooth: a share by height, 1 - .5 × (1 - h): .65 low, .85 high
    let (soft, low, high) = laid(Some(&paper(0.0)));
    println!("tooth 0: {low} low, {high} high, of {plain_low} and {plain_high}");
    assert!(near(low, plain_low, 0.651) && near(high, plain_high, 0.851), "{low} {high}");
    // all tooth: none below the strength, all above
    let (_, low, high) = laid(Some(&paper(1.0)));
    println!("tooth 1: {low} low, {high} high");
    assert!(low == 0.0 && high == plain_high, "{low} {high}");
    // half: halfway between
    let (_, low, high) = laid(Some(&paper(0.5)));
    assert!(near(low, plain_low, 0.3255) && near(high, plain_high, 0.9255), "{low} {high}");
    // a tooth that isn't a number is none
    assert!(laid(Some(&paper(f32::NAN))).0 == soft);
}

/// A fill's grain fixed to the canvas starts where its style says, a share of a tile each way: a
/// quarter of a tile across, a grunge grain comes out as from no start moved a quarter of a tile (to
/// within two levels); a whole tile, as from none.
#[test]
fn a_fill_s_grain_starts_where_its_stroke_says() {
    use procraft_engine::geom::IRect;
    let Some(gpu) = gpu() else { return };
    let _check = NoErrors(&gpu);
    let side = 64u32;
    let laid = |start: [f32; 2]| {
        let mut doc = Document::new(side, side);
        let mut canvas = Canvas::new(&gpu, &doc).unwrap();
        let style = StrokeStyle {
            grain: Some(procraft_engine::textures::grain::GRUNGE),
            grain_mode: procraft_engine::brush::GrainMode::Texturized,
            grain_scale: 64.0,
            grain_depth: 1.0,
            grain_start: start,
            ..style(StrokeTool::Paint, 1.0)
        };
        canvas.begin_stroke(doc.current(), style.as_fill());
        canvas.fill_stroke(IRect::new(0, 0, side as i32, side as i32), vec![255; (side * side) as usize]);
        canvas.end_stroke();
        canvas.render(&gpu, &mut doc, None);
        canvas.read_layer(&gpu, doc.current()).unwrap()
    };
    let alpha = |px: &[u8], x: u32, y: u32| pixel(px, side, x, y)[3];
    let none = laid([0.0, 0.0]);
    let (least, most) =
        (0..side * side).map(|i| alpha(&none, i % side, i / side)).fold((255, 0), |(l, m), a| (l.min(a), m.max(a)));
    assert!(most - least > 30, "the grain shows: {least} to {most}");
    // a quarter of a tile, 16 pixels across: each pixel as none's 16 to its right
    let half = laid([0.25, 0.0]);
    let off = (0..side)
        .flat_map(|y| (0..side - 16).map(move |x| (x, y)))
        .filter(|&(x, y)| alpha(&half, x, y).abs_diff(alpha(&none, x + 16, y)) > 2)
        .count();
    assert_eq!(off, 0, "a quarter of a tile across");
    assert!(half != none);
    // a whole tile is none
    assert!(laid([1.0, 0.0]) == none);
}

#[test]
fn a_fill_stroke_lays_its_region_in_place_of_its_stamps_as_its_paint_one_step_and_takes_the_paper() {
    use procraft_engine::geom::IRect;
    let Some(gpu) = gpu() else { return };
    let _check = NoErrors(&gpu);
    let mut doc = Document::new(64, 64);
    let mut canvas = Canvas::new(&gpu, &doc).unwrap();
    // stamps drawn first (a fill shown plainly), then its region, grown once: only the region,
    // as last given, is laid, at the stroke's opacity, its edge as covered
    canvas.begin_stroke(doc.current(), style(StrokeTool::Paint, 0.5).as_fill());
    canvas.add_stamps(&[dot(Vec2::new(8.0, 8.0), 6.0)]);
    canvas.fill_stroke(IRect::new(30, 30, 34, 34), vec![255; 16]);
    let mut coverage = vec![255_u8; 400];
    coverage[0] = 128;
    canvas.fill_stroke(IRect::new(20, 20, 40, 40), coverage);
    // a region of the wrong size is left out: the last one stands
    canvas.fill_stroke(IRect::new(0, 0, 10, 10), vec![255; 7]);
    canvas.end_stroke();
    canvas.render(&gpu, &mut doc, None);
    let layer = canvas.read_layer(&gpu, doc.current()).unwrap();
    assert_eq!(pixel(&layer, 64, 8, 8)[3], 0, "the stamps went");
    assert!(pixel(&layer, 64, 30, 30)[3].abs_diff(128) <= 1, "{:?}", pixel(&layer, 64, 30, 30));
    assert!(pixel(&layer, 64, 20, 20)[3].abs_diff(64) <= 1, "{:?}", pixel(&layer, 64, 20, 20));
    assert_eq!((pixel(&layer, 64, 19, 30)[3], pixel(&layer, 64, 40, 30)[3]), (0, 0));
    // one step takes it back
    canvas.undo();
    canvas.render(&gpu, &mut doc, None);
    assert!(canvas.read_layer(&gpu, doc.current()).unwrap().iter().all(|&v| v == 0));
    // part of it off the canvas: the canvas's part laid
    canvas.begin_stroke(doc.current(), style(StrokeTool::Paint, 1.0).as_fill());
    canvas.fill_stroke(IRect::new(-10, 60, 10, 70), vec![255; 200]);
    canvas.end_stroke();
    canvas.render(&gpu, &mut doc, None);
    let layer = canvas.read_layer(&gpu, doc.current()).unwrap();
    assert_eq!((pixel(&layer, 64, 0, 63)[3], pixel(&layer, 64, 9, 60)[3], pixel(&layer, 64, 10, 60)[3]), (255, 255, 0));
    // with a paper whose left half is a hollow: three quarters taken there, as from a stroke
    let n = TEXTURE_SIZE;
    let tile: Vec<u8> = (0..n * n).map(|i| if i % n < n / 2 { 0 } else { 255 }).collect();
    let mut doc = Document::new(256, 16);
    let mut canvas = Canvas::new(&gpu, &doc).unwrap();
    let paper = procraft_gpu::CanvasPaper { tile, strength: 0.75, scale: 1.0, depth: 0.0, tooth: 0.0, colour: None };
    canvas.set_paper(&gpu, Some(&paper));
    canvas.begin_stroke(doc.current(), style(StrokeTool::Paint, 1.0).as_fill());
    canvas.fill_stroke(IRect::new(0, 0, 256, 16), vec![255; 256 * 16]);
    canvas.end_stroke();
    canvas.render(&gpu, &mut doc, None);
    let layer = canvas.read_layer(&gpu, doc.current()).unwrap();
    assert!(pixel(&layer, 256, 60, 8)[3].abs_diff(64) <= 2, "{:?}", pixel(&layer, 256, 60, 8));
    assert_eq!(pixel(&layer, 256, 190, 8)[3], 255);
}

/// #411: a growing fill's region laid again only in parts (rectangles, odd sizes, several at once,
/// one over the canvas's edge left out) keeps the rest as it was laid, and is laid as one step as
/// if laid whole; the same where copies are placed as Direct3D 12 places them.
#[test]
fn a_fill_stroke_s_parts_lay_again_only_where_they_are_the_rest_kept() {
    use procraft_engine::geom::IRect;
    let Some(gpu) = gpu() else { return };
    let _check = NoErrors(&gpu);
    for placed in [false, true] {
        gpu.emulate_placed_copies(placed);
        let mut doc = Document::new(96, 80);
        let mut canvas = Canvas::new(&gpu, &doc).unwrap();
        canvas.begin_stroke(doc.current(), style(StrokeTool::Paint, 1.0).as_fill());
        // all of it half covered, then shown a frame
        canvas.fill_stroke(IRect::new(0, 0, 96, 80), vec![128; 96 * 80]);
        canvas.render(&gpu, &mut doc, None);
        // then three parts covered fully, one a single pixel, one nothing; one off the canvas
        let parts = vec![
            (IRect::new(5, 3, 42, 33), vec![255; 37 * 30]),
            (IRect::new(60, 50, 61, 51), vec![255; 1]),
            (IRect::new(70, 10, 93, 41), vec![0; 23 * 31]),
            (IRect::new(90, 70, 100, 80), vec![255; 100]),
        ];
        canvas.fill_stroke_parts(parts);
        canvas.end_stroke();
        canvas.render(&gpu, &mut doc, None);
        let layer = canvas.read_layer(&gpu, doc.current()).unwrap();
        let a = |x: u32, y: u32| pixel(&layer, 96, x, y)[3];
        assert_eq!((a(5, 3), a(41, 32), a(20, 20)), (255, 255, 255), "placed {placed}");
        assert_eq!(a(60, 50), 255, "placed {placed}");
        assert_eq!((a(70, 10), a(92, 40)), (0, 0), "placed {placed}");
        // the rest as laid before, and the part off the canvas left out
        for (x, y) in [(4, 3), (42, 20), (20, 33), (61, 50), (60, 51), (69, 10), (93, 40), (95, 79), (0, 79)] {
            assert!(a(x, y).abs_diff(128) <= 1, "({x}, {y}) {} placed {placed}", a(x, y));
        }
        // one step takes it all back
        canvas.undo();
        canvas.render(&gpu, &mut doc, None);
        assert!(canvas.read_layer(&gpu, doc.current()).unwrap().iter().all(|&v| v == 0), "placed {placed}");
        gpu.emulate_placed_copies(false);
    }
}

/// A target `size` pixels of `format` to show a canvas on, as the window does, and its view.
fn window_target(gpu: &Gpu, size: (u32, u32), format: wgpu::TextureFormat) -> (wgpu::Texture, wgpu::TextureView) {
    let texture = gpu.device.create_texture(&wgpu::TextureDescriptor {
        label: Some("window"),
        size: wgpu::Extent3d { width: size.0, height: size.1, depth_or_array_layers: 1 },
        mip_level_count: 1,
        sample_count: 1,
        dimension: wgpu::TextureDimension::D2,
        format,
        usage: wgpu::TextureUsages::RENDER_ATTACHMENT | wgpu::TextureUsages::COPY_SRC,
        view_formats: &[],
    });
    let view = texture.create_view(&Default::default());
    (texture, view)
}

/// The canvas shown on `view` as the window shows it, through `look`.
fn shown_on<'a>(
    view: &'a wgpu::TextureView,
    format: wgpu::TextureFormat,
    size: (u32, u32),
    to_screen: procraft_engine::geom::Affine,
    look: Option<procraft_gpu::ViewLook>,
) -> Target<'a> {
    Target {
        view,
        format,
        size,
        to_screen,
        surround: [0.15; 3],
        grid: None,
        selection: None,
        backdrop: None,
        convert: None,
        lut: None,
        crisp_from: f32::INFINITY,
        look,
        traced: true,
    }
}

/// The quickest of `each` (milliseconds), its first few (warming up) left out: other work on the
/// machine only adds to a frame, now and then many times what it costs.
fn quickest_ms(mut each: Vec<f64>) -> f64 {
    each.drain(..each.len().min(5));
    each.into_iter().reduce(f64::min).unwrap_or(0.0)
}

/// What a paper costs a frame against none, on a canvas of a tablet's size shown in its window,
/// waiting for the GPU each time: a stroke drawn across it (its live part composited each frame),
/// and the whole canvas composited again (as after a change to every layer). The three canvases (no
/// paper, one that takes nothing, a paper) take turns frame by frame, so a busy machine slows each
/// alike, and each is timed by its quickest frame. A paper that takes nothing is, pixel for pixel,
/// none. The times are printed; a frame with a paper may take at most half again as long, and a
/// little.
#[test]
fn a_paper_costs_a_frame_little_more_than_none_and_changes_no_pixel_when_off() {
    let Some(gpu) = gpu() else { return };
    let _check = NoErrors(&gpu);
    let (size, format) = ((1280u32, 800u32), wgpu::TextureFormat::Rgba8Unorm);
    let (texture, view) = window_target(&gpu, size, format);
    let n = TEXTURE_SIZE;
    let tile: Vec<u8> = (0..n * n).map(|i| ((i * 37 + i / n * 11) % 256) as u8).collect();
    let paper = |strength: f32, depth: f32, colour: Option<[f32; 3]>| procraft_gpu::CanvasPaper {
        tile: tile.clone(),
        strength,
        scale: 1.5,
        depth,
        tooth: 0.0,
        colour,
    };
    let (w, h) = (2048, 1536);
    let to_screen = View::fit((w, h), size).to_screen();
    let papers = [None, Some(paper(0.0, 0.0, None)), Some(paper(0.6, 0.3, Some([0.96, 0.93, 0.85])))];
    let mut canvases: Vec<(Document, Canvas)> = papers
        .iter()
        .map(|p| {
            let mut doc = Document::new(w, h);
            let mut canvas = Canvas::new(&gpu, &doc).unwrap();
            canvas.set_paper(&gpu, p.as_ref());
            canvas.render(&gpu, &mut doc, Some(shown_on(&view, format, size, to_screen, None)));
            gpu.flush();
            canvas.begin_stroke(doc.current(), style(StrokeTool::Paint, 1.0));
            (doc, canvas)
        })
        .collect();
    let mut drawing = [Vec::new(), Vec::new(), Vec::new()];
    let mut whole = [Vec::new(), Vec::new(), Vec::new()];
    let mut shown = Vec::new();
    for k in 0..45 {
        let stamps: Vec<Stamp> =
            (0..4).map(|j| dot(Vec2::new(150.0 + (k * 4 + j) as f32 * 9.0, 760.0), 40.0)).collect();
        for ((doc, canvas), times) in canvases.iter_mut().zip(drawing.iter_mut()) {
            canvas.add_stamps(&stamps);
            let t = std::time::Instant::now();
            canvas.render(&gpu, doc, Some(shown_on(&view, format, size, to_screen, None)));
            gpu.flush();
            times.push(t.elapsed().as_secs_f64() * 1000.0);
        }
    }
    for (doc, canvas) in &mut canvases {
        canvas.end_stroke();
        canvas.render(&gpu, doc, Some(shown_on(&view, format, size, to_screen, None)));
        shown.push((read(&gpu, &texture, size.0, size.1), canvas.read_layer(&gpu, doc.current()).unwrap()));
    }
    for _ in 0..45 {
        for ((doc, canvas), times) in canvases.iter_mut().zip(whole.iter_mut()) {
            canvas.invalidate();
            let t = std::time::Instant::now();
            canvas.render(&gpu, doc, Some(shown_on(&view, format, size, to_screen, None)));
            gpu.flush();
            times.push(t.elapsed().as_secs_f64() * 1000.0);
        }
    }
    assert!(shown[0] == shown[1], "a paper that takes nothing changes no pixel");
    assert!(shown[2].0 != shown[0].0 && shown[2].1 != shown[0].1, "a paper shows");
    let [none_drawing, off_drawing, on_drawing] = drawing.map(quickest_ms);
    let [none_whole, off_whole, on_whole] = whole.map(quickest_ms);
    println!(
        "a frame drawing: no paper {none_drawing:.3} ms, off {off_drawing:.3} ms, paper {on_drawing:.3} ms; \
         the whole canvas again: no paper {none_whole:.3} ms, off {off_whole:.3} ms, paper {on_whole:.3} ms"
    );
    assert!(
        on_drawing <= none_drawing * 1.5 + 2.0,
        "drawing: {on_drawing:.3} ms with a paper, {none_drawing:.3} without"
    );
    assert!(on_whole <= none_whole * 1.5 + 2.0, "whole: {on_whole:.3} ms with a paper, {none_whole:.3} without");
}

/// What a look on the screen costs a frame against none, on a canvas of a tablet's size in its
/// window, waiting for the GPU each time, the two taking turns frame by frame and each timed by its
/// quickest; printed, and at most half again as long (and a little).
#[test]
fn a_view_look_costs_a_frame_little_more_than_none() {
    let Some(gpu) = gpu() else { return };
    let _check = NoErrors(&gpu);
    let (size, format) = ((1280u32, 800u32), wgpu::TextureFormat::Rgba8Unorm);
    let (_texture, view) = window_target(&gpu, size, format);
    let mut doc = Document::new(2048, 1536);
    doc.background = [0.8, 0.5, 0.2];
    let mut canvas = Canvas::new(&gpu, &doc).unwrap();
    let to_screen = View::fit((2048, 1536), size).to_screen();
    let looks = [None, Some(procraft_gpu::GREY_LOOK)];
    let mut times = [Vec::new(), Vec::new()];
    for _ in 0..60 {
        for (look, each) in looks.iter().zip(times.iter_mut()) {
            let t = std::time::Instant::now();
            canvas.render(&gpu, &mut doc, Some(shown_on(&view, format, size, to_screen, *look)));
            gpu.flush();
            each.push(t.elapsed().as_secs_f64() * 1000.0);
        }
    }
    let [none, grey] = times.map(quickest_ms);
    println!("a frame: no look {none:.3} ms, values {grey:.3} ms");
    assert!(grey <= none * 1.5 + 1.0, "{grey:.3} ms with a look, {none:.3} without");
}

/// Whether each channel of `a` is within `by` of `b`'s.
fn within(a: [u8; 4], b: [u8; 4], by: u8) -> bool {
    a.iter().zip(b).all(|(a, b)| a.abs_diff(b) <= by)
}

/// Traced, the screen shows the layers but the current one faded toward the background by the
/// dim, and the current one as it is: what is read from the canvas stays as it is, and with no dim
/// the screen is again, byte for byte, as it was. Only while traced does the canvas hold a texture
/// more.
#[test]
fn traced_the_layers_but_the_current_one_show_dimmed_on_the_screen_alone() {
    let Some(gpu) = gpu() else { return };
    let _check = NoErrors(&gpu);
    let (side, format) = (32u32, wgpu::TextureFormat::Rgba8Unorm);
    let (target, view) = window_target(&gpu, (side, side), format);
    let to_screen = View::fit((side, side), (side, side)).to_screen();
    let mut doc = Document::new(side, side);
    doc.background = [1.0; 3];
    let mut canvas = Canvas::new(&gpu, &doc).unwrap();
    let under = doc.current();
    let over = doc.add_layer();
    // a red dot on the layer below, a blue one beside it on the layer above, which is current
    for (layer, colour, x) in [(under, [1.0, 0.0, 0.0], 8.0), (over, [0.0, 0.0, 1.0], 24.0)] {
        canvas.begin_stroke(layer, StrokeStyle::new(StrokeTool::Paint, colour, 1.0));
        canvas.add_stamps(&[dot(Vec2::new(x, 16.0), 6.0)]);
        canvas.end_stroke();
    }
    assert!(doc.set_current(over));
    let shown = |canvas: &mut Canvas, doc: &mut Document| {
        canvas.render(&gpu, doc, Some(shown_on(&view, format, (side, side), to_screen, None)));
        read(&gpu, &target, side, side)
    };
    let at = |px: &[u8], x: u32, y: u32| pixel(px, side, x, y);
    let plain = shown(&mut canvas, &mut doc);
    let textures = canvas.textures().len();
    assert_eq!((at(&plain, 8, 16), at(&plain, 24, 16)), ([255, 0, 0, 255], [0, 0, 255, 255]));
    assert!(!canvas.traced());

    // half dimmed: the red halfway to white, the blue as it is, the white as it is
    canvas.set_dim_others(0.5);
    let traced = shown(&mut canvas, &mut doc);
    assert!(within(at(&traced, 8, 16), [255, 128, 128, 255], 2), "{:?}", at(&traced, 8, 16));
    assert_eq!(at(&traced, 24, 16), [0, 0, 255, 255]);
    assert_eq!(at(&traced, 2, 2), [255, 255, 255, 255]);
    assert!(canvas.traced());
    // a target that isn't the window's own view (a loupe, a second display) shows it as it is
    let plain_target = Target { traced: false, ..shown_on(&view, format, (side, side), to_screen, None) };
    canvas.render(&gpu, &mut doc, Some(plain_target));
    assert!(read(&gpu, &target, side, side) == plain);
    assert_eq!(canvas.textures().len(), textures + 1);
    // what is read is the canvas as it is
    let composite = canvas.read_composite(&gpu).unwrap();
    assert_eq!((pixel(&composite, side, 8, 16), pixel(&composite, side, 24, 16)), ([255, 0, 0, 255], [0, 0, 255, 255]));
    // the other layer current: the red as it is, the blue halfway to white
    assert!(doc.set_current(under));
    let other = shown(&mut canvas, &mut doc);
    assert_eq!(at(&other, 8, 16), [255, 0, 0, 255]);
    assert!(within(at(&other, 24, 16), [128, 128, 255, 255], 2), "{:?}", at(&other, 24, 16));
    // dimmed all the way, the others show not at all
    canvas.set_dim_others(1.0);
    let alone = shown(&mut canvas, &mut doc);
    assert_eq!((at(&alone, 8, 16), at(&alone, 24, 16)), ([255, 0, 0, 255], [255, 255, 255, 255]));

    // no dim: as it was, byte for byte, and the texture let go
    assert!(doc.set_current(over));
    canvas.set_dim_others(0.0);
    assert!(shown(&mut canvas, &mut doc) == plain);
    assert!(!canvas.traced());
    assert_eq!(canvas.textures().len(), textures);
    // nor is a dim that isn't a number one
    canvas.set_dim_others(f32::NAN);
    assert!(shown(&mut canvas, &mut doc) == plain);

    // a stroke being drawn on the current layer shows as it is too
    canvas.set_dim_others(0.5);
    canvas.begin_stroke(over, StrokeStyle::new(StrokeTool::Paint, [0.0, 1.0, 0.0], 1.0));
    canvas.add_stamps(&[dot(Vec2::new(16.0, 4.0), 3.0)]);
    let drawing = shown(&mut canvas, &mut doc);
    assert_eq!(at(&drawing, 16, 4), [0, 255, 0, 255]);
    canvas.end_stroke();
    // the current layer hidden: it shows nowhere
    assert!(doc.set_visible(over, false));
    canvas.invalidate();
    let hidden = shown(&mut canvas, &mut doc);
    assert_eq!((at(&hidden, 24, 16), at(&hidden, 16, 4)), ([255, 255, 255, 255], [255, 255, 255, 255]));
    assert!(within(at(&hidden, 8, 16), [255, 128, 128, 255], 2), "{:?}", at(&hidden, 8, 16));
}

/// Traced, the current layer shows over the layers above it too: a blue dot under a red layer
/// covering everything shows blue, the red round it dimmed, while the canvas read is all red.
#[test]
fn traced_the_current_layer_shows_over_the_layers_above_it() {
    let Some(gpu) = gpu() else { return };
    let _check = NoErrors(&gpu);
    let (side, format) = (16u32, wgpu::TextureFormat::Rgba8Unorm);
    let (target, view) = window_target(&gpu, (side, side), format);
    let to_screen = View::fit((side, side), (side, side)).to_screen();
    let mut doc = Document::new(side, side);
    doc.background = [1.0; 3];
    let mut canvas = Canvas::new(&gpu, &doc).unwrap();
    let under = doc.current();
    let over = doc.add_layer();
    for (layer, colour, radius) in [(under, [0.0, 0.0, 1.0], 4.0), (over, [1.0, 0.0, 0.0], 600.0)] {
        canvas.begin_stroke(layer, StrokeStyle::new(StrokeTool::Paint, colour, 1.0));
        canvas.add_stamps(&[dot(Vec2::new(8.0, 8.0), radius)]);
        canvas.end_stroke();
    }
    assert!(doc.set_current(under));
    canvas.set_dim_others(0.6);
    canvas.render(&gpu, &mut doc, Some(shown_on(&view, format, (side, side), to_screen, None)));
    let shown = read(&gpu, &target, side, side);
    assert_eq!(pixel(&shown, side, 8, 8), [0, 0, 255, 255]);
    // 40% of the red over white
    assert!(within(pixel(&shown, side, 1, 1), [255, 153, 153, 255], 2), "{:?}", pixel(&shown, side, 1, 1));
    let composite = canvas.read_composite(&gpu).unwrap();
    assert_eq!((pixel(&composite, side, 8, 8), pixel(&composite, side, 1, 1)), ([255, 0, 0, 255], [255, 0, 0, 255]));
}

/// What tracing costs a frame against none, on a canvas of a tablet's size in its window, waiting
/// for the GPU each time: a stroke drawn across it on the current layer (its live part composited,
/// and traced, each frame), and the whole canvas again (as when another layer becomes current).
/// The two canvases take turns frame by frame, each timed by its quickest; printed, and a traced
/// frame at most half again as long (and a little).
#[test]
fn a_traced_frame_costs_little_more_than_a_plain_one() {
    let Some(gpu) = gpu() else { return };
    let _check = NoErrors(&gpu);
    let (size, format) = ((1280u32, 800u32), wgpu::TextureFormat::Rgba8Unorm);
    let (_texture, view) = window_target(&gpu, size, format);
    let (w, h) = (2048, 1536);
    let to_screen = View::fit((w, h), size).to_screen();
    let mut canvases: Vec<(Document, Canvas)> = [0.0, 0.7]
        .into_iter()
        .map(|dim| {
            let mut doc = Document::new(w, h);
            let mut canvas = Canvas::new(&gpu, &doc).unwrap();
            let under = doc.current();
            canvas.begin_stroke(under, StrokeStyle::new(StrokeTool::Paint, [0.8, 0.3, 0.1], 1.0));
            canvas.add_stamps(&[dot(Vec2::new(1024.0, 768.0), 500.0)]);
            canvas.end_stroke();
            doc.add_layer();
            canvas.set_dim_others(dim);
            canvas.render(&gpu, &mut doc, Some(shown_on(&view, format, size, to_screen, None)));
            gpu.flush();
            canvas.begin_stroke(doc.current(), style(StrokeTool::Paint, 1.0));
            (doc, canvas)
        })
        .collect();
    let mut drawing = [Vec::new(), Vec::new()];
    let mut whole = [Vec::new(), Vec::new()];
    for k in 0..45 {
        let stamps: Vec<Stamp> =
            (0..4).map(|j| dot(Vec2::new(150.0 + (k * 4 + j) as f32 * 9.0, 760.0), 40.0)).collect();
        for ((doc, canvas), times) in canvases.iter_mut().zip(drawing.iter_mut()) {
            canvas.add_stamps(&stamps);
            let t = std::time::Instant::now();
            canvas.render(&gpu, doc, Some(shown_on(&view, format, size, to_screen, None)));
            gpu.flush();
            times.push(t.elapsed().as_secs_f64() * 1000.0);
        }
    }
    for (doc, canvas) in &mut canvases {
        canvas.end_stroke();
        canvas.render(&gpu, doc, Some(shown_on(&view, format, size, to_screen, None)));
    }
    assert!(canvases[1].1.traced() && !canvases[0].1.traced());
    for _ in 0..45 {
        for ((doc, canvas), times) in canvases.iter_mut().zip(whole.iter_mut()) {
            canvas.invalidate();
            let t = std::time::Instant::now();
            canvas.render(&gpu, doc, Some(shown_on(&view, format, size, to_screen, None)));
            gpu.flush();
            times.push(t.elapsed().as_secs_f64() * 1000.0);
        }
    }
    let [plain_drawing, traced_drawing] = drawing.map(quickest_ms);
    let [plain_whole, traced_whole] = whole.map(quickest_ms);
    println!(
        "a frame drawing: plain {plain_drawing:.3} ms, traced {traced_drawing:.3} ms; the whole canvas again: \
         plain {plain_whole:.3} ms, traced {traced_whole:.3} ms"
    );
    assert!(
        traced_drawing <= plain_drawing * 1.5 + 2.0,
        "drawing: {traced_drawing:.3} ms traced, {plain_drawing:.3} plain"
    );
    assert!(traced_whole <= plain_whole * 1.5 + 2.0, "whole: {traced_whole:.3} ms traced, {plain_whole:.3} plain");
}

/// How much of canvas point `p` a veil covers when every pixel is tested against its hole
/// (`hole`, canvas pixels), the hole's edge smoothed over `across` canvas pixels: as the veil's
/// shader works it out in a cell the edge passes near.
fn veil_cover(p: [f32; 2], hole: &[[f32; 2]], across: f32) -> f32 {
    let n = hole.len();
    let mut inside = false;
    let mut near = f32::MAX;
    for k in 0..n {
        let (a, b) = (hole[k], hole[(k + 1) % n]);
        if (a[1] > p[1]) != (b[1] > p[1]) {
            let x = a[0] + (p[1] - a[1]) / (b[1] - a[1]) * (b[0] - a[0]);
            if p[0] < x {
                inside = !inside;
            }
        }
        let ab = [b[0] - a[0], b[1] - a[1]];
        let t = (((p[0] - a[0]) * ab[0] + (p[1] - a[1]) * ab[1]) / (ab[0] * ab[0] + ab[1] * ab[1]).max(1e-12))
            .clamp(0.0, 1.0);
        let d = [p[0] - a[0] - ab[0] * t, p[1] - a[1] - ab[1] * t];
        near = near.min((d[0] * d[0] + d[1] * d[1]).sqrt());
    }
    ((if inside { -near } else { near }) / across + 0.5).clamp(0.0, 1.0)
}

/// A wavy hole of 60 points round (`cx`, `cy`), `r` across give or take a third.
fn wavy_hole(cx: f32, cy: f32, r: f32) -> Vec<[f32; 2]> {
    (0..60)
        .map(|i| {
            let a = i as f32 / 60.0 * std::f32::consts::TAU;
            let k = r * (1.0 + 0.3 * (3.0 * a).sin() + 0.1 * (7.0 * a).cos());
            [cx + k * a.cos(), cy + k * 0.8 * a.sin()]
        })
        .collect()
}

#[test]
fn a_veil_drawn_a_cell_at_a_time_shows_its_hole_as_testing_every_pixel_does() {
    use procraft_engine::geom::IRect;
    use procraft_gpu::{VeilCell, VeilCells};
    let Some(gpu) = gpu() else { return };
    let _check = NoErrors(&gpu);
    let side = 256;
    let mut doc = Document::new(side, side);
    let mut canvas = Canvas::new(&gpu, &doc).unwrap();
    // black all over, kept as the veil; then rubbed out, so white shows through the hole
    canvas.begin_stroke(doc.current(), style(StrokeTool::Paint, 1.0));
    canvas.add_stamps(&[dot(Vec2::new(128.0, 128.0), 600.0)]);
    canvas.end_stroke();
    canvas.render(&gpu, &mut doc, None);
    let all = IRect::new(0, 0, side as i32, side as i32);
    canvas.veil_begin(&gpu, all, 1.0);
    canvas.begin_stroke(doc.current(), style(StrokeTool::Erase, 1.0));
    canvas.add_stamps(&[dot(Vec2::new(128.0, 128.0), 600.0)]);
    canvas.end_stroke();
    let format = wgpu::TextureFormat::Rgba8Unorm;
    // a hole well inside, and one running off the veil's side; shown pixel for pixel, and zoomed
    // in twice (the edge smoothed over half a canvas pixel)
    for (hole, zoom) in
        [(wavy_hole(120.0, 130.0, 70.0), 1), (wavy_hole(40.0, 200.0, 90.0), 1), (wavy_hole(120.0, 130.0, 70.0), 2)]
    {
        let cells = VeilCells::of(all, &hole, 1.0 / zoom as f32);
        let edge = cells.share(VeilCell::Edge);
        assert!(edge < 0.3 && cells.share(VeilCell::Open) > 0.05, "{edge}");
        canvas.veil_hole(&hole);
        let size = side * zoom;
        let target = gpu.device.create_texture(&wgpu::TextureDescriptor {
            label: None,
            size: wgpu::Extent3d { width: size, height: size, depth_or_array_layers: 1 },
            mip_level_count: 1,
            sample_count: 1,
            dimension: wgpu::TextureDimension::D2,
            format,
            usage: wgpu::TextureUsages::RENDER_ATTACHMENT | wgpu::TextureUsages::COPY_SRC,
            view_formats: &[],
        });
        let view = target.create_view(&Default::default());
        canvas.render(
            &gpu,
            &mut doc,
            Some(Target {
                view: &view,
                format,
                size: (size, size),
                to_screen: View::fit((side, side), (size, size)).to_screen(),
                surround: [0.2, 0.2, 0.2],
                grid: None,
                selection: None,
                backdrop: None,
                convert: None,
                lut: None,
                crisp_from: f32::INFINITY,
                look: None,
                traced: false,
            }),
        );
        let px = read(&gpu, &target, size, size);
        let mut worst = 0;
        for y in 0..size {
            for x in 0..size {
                let p = [(x as f32 + 0.5) / zoom as f32, (y as f32 + 0.5) / zoom as f32];
                let expected = (255.0 * (1.0 - veil_cover(p, &hole, 1.0 / zoom as f32))).round() as u8;
                worst = worst.max(pixel(&px, size, x, y)[0].abs_diff(expected));
            }
        }
        assert!(worst <= 3, "zoom {zoom}: a pixel {worst} levels from testing every pixel");
    }
}

/// A GPU whose shader compiler lays the carried rule pass wrong (emulated here: its half floats a
/// quarter of the paint, as the Adreno 750's came out next to nothing of a dual brush cut by its
/// second) is found out by a check made before its first dual stroke that would carry a part (not
/// as a canvas is made, nor for another stroke), and lays such strokes by the plain rule pass: the
/// same pixels as a device made to lay them so, where carried as it is the stroke came out
/// thousands of pixels apart and fainter. This GPU, laying it right, keeps the carry. A check that
/// can't be made turns the carry off as well.
#[test]
fn a_gpu_laying_the_carried_rule_pass_wrong_lays_dual_brushes_by_the_plain_pass() {
    use procraft_gpu::{CarryFault, SecondStroke};
    let side = 128u32;
    // a wavy stroke of stamps of all sizes, turns, squashes, alphas and transfers
    let stamps = |n: usize, second: bool| -> Vec<Stamp> {
        (0..n)
            .map(|i| {
                let t = i as f32 + if second { 0.5 } else { 0.0 };
                let x = 12.0 + (t * 0.35) % 104.0;
                let y = 64.0 + (t * 0.05).sin() * 40.0 + if second { (t * 0.31).cos() * 8.0 } else { 0.0 };
                let radius = 3.0 + 14.0 * (t * 0.023).sin().abs() + if second { 3.0 } else { 0.0 };
                Stamp {
                    angle: t * 0.37,
                    roundness: 0.35 + 0.65 * (t * 0.11).sin().abs(),
                    transfer: 0.3 + 0.7 * (t * 0.07).cos().abs(),
                    grain_offset: Vec2::new(t * 1.7, t * 0.9),
                    time_ms: f64::from(t) * 4.0,
                    ..Stamp::round(Vec2::new(x, y), radius, 0.15 + 0.8 * (t * 0.061).cos().abs())
                }
            })
            .collect()
    };
    let first = StrokeStyle {
        rendering: Rendering::Gradual,
        shape: Some(0),
        grain: Some(0),
        grain_mode: procraft_engine::brush::GrainMode::Moving,
        grain_depth: 0.8,
        grain_scale: 40.0,
        ..StrokeStyle::new(StrokeTool::Paint, [0.7, 0.25, 0.1], 1.0)
    };
    let second = StrokeStyle {
        rendering: Rendering::Capped,
        hardness: 0.6,
        ..StrokeStyle::new(StrokeTool::Paint, [0.1, 0.3, 0.8], 1.0)
    };
    // on a device of its own made as `make` says: the layer once the stroke, drawn a few stamps a
    // frame, ends; what the check found; and how long it took, where it was made before the stroke
    let laid = |make: &dyn Fn(&Gpu), timed: bool| -> Option<(Vec<u8>, Option<bool>, Option<f64>)> {
        let gpu = gpu()?;
        let _check = NoErrors(&gpu);
        make(&gpu);
        let mut doc = Document::new(side, side);
        let mut canvas = Canvas::new(&gpu, &doc).unwrap();
        // (neither a canvas made nor a stroke of one part asks for the check)
        canvas.begin_stroke(doc.current(), first);
        canvas.add_stamps(&stamps(20, false));
        canvas.render(&gpu, &mut doc, None);
        canvas.cancel_stroke();
        canvas.render(&gpu, &mut doc, None);
        let settled = gpu.carry_checked();
        let mut ms = None;
        if timed {
            assert_eq!(settled, None, "checked before a dual stroke");
            let started = std::time::Instant::now();
            gpu.check_carry();
            ms = Some(started.elapsed().as_secs_f64() * 1e3);
        }
        canvas.begin_dual_stroke(
            doc.current(),
            first,
            SecondStroke { style: second, mode: 1, threshold: -1.0, classic: false },
        );
        for (f, s) in stamps(300, false).chunks(6).zip(stamps(300, true).chunks(6)) {
            canvas.add_second_stamps(s);
            canvas.add_stamps(f);
            canvas.render(&gpu, &mut doc, None);
        }
        canvas.end_stroke();
        canvas.render(&gpu, &mut doc, None);
        Some((canvas.read_layer(&gpu, doc.current()).unwrap(), gpu.carry_checked(), ms))
    };
    let Some((plain, found, _)) = laid(&|g| g.settle_carry(false), false) else { return };
    assert_eq!(found, Some(false));
    let apart = |a: &[u8], b: &[u8]| a.chunks(4).zip(b.chunks(4)).filter(|(x, y)| x != y).count();
    let most = |a: &[u8], b: &[u8]| a.iter().zip(b).map(|(x, y)| x.abs_diff(*y)).max().unwrap_or(0);
    let ink = |a: &[u8]| a.iter().skip(3).step_by(4).map(|&v| u64::from(v)).sum::<u64>();
    assert!(plain.chunks(4).filter(|p| p[3] > 0).count() > 3000, "little laid");
    let (carried, found, _) = laid(&|g| g.settle_carry(true), false).unwrap();
    assert_eq!(found, Some(true));
    let (wrong, found, _) = laid(
        &|g| {
            g.emulate_carry_fault(CarryFault::Miscompiled);
            g.settle_carry(true);
        },
        false,
    )
    .unwrap();
    assert_eq!(found, Some(true));
    let (checked, found_here, ms_here) = laid(&|_| {}, true).unwrap();
    let (wrong_checked, found_wrong, ms_wrong) =
        laid(&|g| g.emulate_carry_fault(CarryFault::Miscompiled), true).unwrap();
    let (unchecked, found_failing, _) = laid(&|g| g.emulate_carry_fault(CarryFault::CheckFails), true).unwrap();
    println!(
        "plain pass: ink {}; carried here: {} px apart (by {} at most); carried as the miscompiled GPU lays it: {} px apart, ink {}; \
         checked here: {found_here:?} in {ms_here:.1?} ms, {} px apart; checked on the miscompiled GPU: \
         {found_wrong:?} in {ms_wrong:.1?} ms, {} px apart; check failing: {found_failing:?}, {} px apart",
        ink(&plain),
        apart(&carried, &plain),
        most(&carried, &plain),
        apart(&wrong, &plain),
        ink(&wrong),
        apart(&checked, &plain),
        apart(&wrong_checked, &plain),
        apart(&unchecked, &plain),
    );
    // carried as it is, the miscompiled pass lays the stroke wrong (what the check keeps from happening)
    assert!(apart(&wrong, &plain) > 1000 && ink(&wrong) * 10 < ink(&plain) * 9, "the emulated fault shows");
    // this GPU lays the carried pass as the plain pass does, and keeps the carry: the stroke as it
    // was carried (within the level here and there that a stroke laid whole again as it ends
    // comes to, its lots' sums rounded where its frames cut them)
    assert!(most(&carried, &plain) <= 1, "carried unlike the plain pass here");
    assert_eq!((found_here, apart(&checked, &carried)), (Some(true), 0));
    // the miscompiled GPU, and one that can't be checked, lay it by the plain pass
    assert_eq!((found_wrong, apart(&wrong_checked, &plain)), (Some(false), 0));
    assert_eq!((found_failing, apart(&unchecked, &plain)), (Some(false), 0));
    // made once on each device, before its first such stroke: 45 to 115 ms on an RTX 5060 left to
    // itself (up to 580 ms beside other builds and tests), 83 to 112 ms on the Adreno 750
    assert!(ms_here.unwrap() < 1500.0 && ms_wrong.unwrap() < 1500.0, "the check took {ms_here:?} and {ms_wrong:?} ms");
}

/// On a device of little memory (a canvas given the layers' budget a 4 GB phone gets) a dual brush
/// laid by its rule isn't carried: neither part's full floats are made (four layers' worth each,
/// made at the stroke's start: a 4 GB phone's Mali lost its device a few seconds into every such
/// stroke), nor is the carry checked, and the stroke comes out as the plain rule pass lays it,
/// pixel for pixel. Without a budget (a tablet of more memory, the desktop) it is carried as before.
#[test]
fn a_device_of_little_memory_lays_dual_brushes_without_carrying_them() {
    use procraft_gpu::SecondStroke;
    let side = 256u32;
    let stamps = |n: usize, second: bool| -> Vec<Stamp> {
        (0..n)
            .map(|i| {
                let t = i as f32 + if second { 0.5 } else { 0.0 };
                let x = 20.0 + (t * 0.7) % 216.0;
                let y = 128.0 + (t * 0.04).sin() * 80.0 + if second { (t * 0.31).cos() * 10.0 } else { 0.0 };
                let radius = 6.0 + 20.0 * (t * 0.023).sin().abs() + if second { 4.0 } else { 0.0 };
                Stamp {
                    transfer: 0.3 + 0.7 * (t * 0.07).cos().abs(),
                    time_ms: f64::from(t) * 4.0,
                    ..Stamp::round(Vec2::new(x, y), radius, 0.15 + 0.8 * (t * 0.061).cos().abs())
                }
            })
            .collect()
    };
    let first =
        StrokeStyle { rendering: Rendering::Gradual, ..StrokeStyle::new(StrokeTool::Paint, [0.7, 0.25, 0.1], 1.0) };
    let second = StrokeStyle {
        rendering: Rendering::Capped,
        hardness: 0.6,
        ..StrokeStyle::new(StrokeTool::Paint, [0.1, 0.3, 0.8], 1.0)
    };
    // the layer once the stroke, drawn a few stamps a frame, ends; the most the canvas's textures
    // took while it was drawn over what they took before; how many of them held full floats then;
    // and what the carry's check found
    let laid = |budget: u64, carry: Option<bool>| -> Option<(Vec<u8>, u64, usize, Option<bool>)> {
        let gpu = gpu()?;
        let _check = NoErrors(&gpu);
        if let Some(carry) = carry {
            gpu.settle_carry(carry);
        }
        let mut doc = Document::new(side, side);
        let mut canvas = Canvas::new(&gpu, &doc).unwrap();
        canvas.set_resident_budget(budget);
        canvas.render(&gpu, &mut doc, None);
        let before = canvas.texture_bytes();
        canvas.begin_dual_stroke(
            doc.current(),
            first,
            SecondStroke { style: second, mode: 1, threshold: -1.0, classic: false },
        );
        let (mut most, mut full) = (before, 0);
        for (f, s) in stamps(240, false).chunks(8).zip(stamps(240, true).chunks(8)) {
            canvas.add_second_stamps(s);
            canvas.add_stamps(f);
            canvas.render(&gpu, &mut doc, None);
            most = most.max(canvas.texture_bytes());
            full = full.max(canvas.textures().iter().filter(|t| t.format() == wgpu::TextureFormat::Rgba32Uint).count());
        }
        canvas.end_stroke();
        canvas.render(&gpu, &mut doc, None);
        Some((canvas.read_layer(&gpu, doc.current()).unwrap(), most - before, full, gpu.carry_checked()))
    };
    // a 4 GB phone's: a quarter of its memory, less what the canvas holds besides its layers
    let phone = 900u64 << 20;
    let Some((plain, plain_more, plain_full, _)) = laid(0, Some(false)) else { return };
    let (carried, carried_more, carried_full, carried_check) = laid(0, None).unwrap();
    let (low, low_more, low_full, low_check) = laid(phone, None).unwrap();
    let layer = u64::from(side * side) * 4;
    let apart = |a: &[u8], b: &[u8]| a.chunks(4).zip(b.chunks(4)).filter(|(x, y)| x != y).count();
    let most = |a: &[u8], b: &[u8]| a.iter().zip(b).map(|(x, y)| x.abs_diff(*y)).max().unwrap_or(0);
    println!(
        "while the stroke is drawn, in layers' worth: plain pass +{:.1}, carried +{:.1} ({carried_full} \
         full-float textures), little memory +{:.1} ({low_full}); little memory {} px apart from the plain pass",
        plain_more as f64 / layer as f64,
        carried_more as f64 / layer as f64,
        low_more as f64 / layer as f64,
        apart(&low, &plain)
    );
    assert!(plain.chunks(4).filter(|p| p[3] > 0).count() > 5000, "little laid");
    assert_eq!(plain_full, 0, "the plain pass holds no full floats");
    // carried as before where memory isn't short: both parts' full floats, four layers' worth each
    assert_eq!((carried_check, carried_full), (Some(true), 2));
    assert!(carried_more >= plain_more + 8 * layer, "carried: +{carried_more} bytes, plain +{plain_more}");
    // (within the level here and there a stroke laid whole again as it ends comes to)
    assert!(most(&carried, &plain) <= 1, "carried unlike the plain pass");
    // short of memory: no full floats, no check, the plain pass's pixels
    assert_eq!((low_check, low_full), (None, 0));
    assert!(low_more + 8 * layer <= carried_more, "little memory: +{low_more} bytes, carried +{carried_more}");
    assert_eq!(apart(&low, &plain), 0, "little memory lays the stroke as the plain pass does");
}

/// A ring of `count` round stamps of `size` about (128, 128), `r` out.
fn ring(r: f32, size: f32, count: usize) -> Vec<Stamp> {
    (0..count)
        .map(|i| {
            let a = i as f32 / count as f32 * std::f32::consts::TAU;
            let mut s = Stamp::round(Vec2::new(128.0 + r * a.cos(), 128.0 + r * a.sin()), size, 0.8);
            s.time_ms = f64::from(i as u32) * 4.0;
            s
        })
        .collect()
}

/// Wet paint laid in place, and a second, for a dual brush's stroke.
fn wet_dual() -> (StrokeStyle, procraft_gpu::SecondStroke) {
    let first = StrokeStyle {
        hardness: 0.3,
        wet_pull: Some(0.5),
        dilution: 0.3,
        ..StrokeStyle::new(StrokeTool::Paint, [0.8, 0.1, 0.1], 1.0)
    };
    let second = procraft_gpu::SecondStroke {
        style: StrokeStyle::new(StrokeTool::Paint, [0.0, 0.0, 1.0], 1.0),
        mode: 0,
        threshold: -1.0,
        classic: false,
    };
    (first, second)
}

/// A dual brush's stroke drawn again from scratch over and over before a render (a shape dragged
/// about faster than the frames lay it) keeps only its last drawing of each part queued: the second
/// is drawn again first, so the first's stamps never came last and neither was let go, and every
/// move was laid whole one after another long after the drag (28 moves of a big brush's shape a
/// minute and a half on a tablet). Laid, it comes out as its last drawing alone does.
#[test]
fn a_dual_stroke_drawn_again_from_scratch_over_and_over_queues_only_its_last() {
    let Some(gpu) = gpu() else { return };
    let _check = NoErrors(&gpu);
    let (first, second) = wet_dual();
    let laid = |moves: &[f32]| -> (Vec<u8>, (usize, usize)) {
        let mut doc = Document::new(256, 256);
        let mut canvas = Canvas::new(&gpu, &doc).unwrap();
        canvas.begin_dual_stroke(doc.current(), first, second);
        canvas.add_second_stamps(&ring(40.0, 20.0, 40));
        canvas.add_stamps(&ring(40.0, 8.0, 40));
        canvas.render(&gpu, &mut doc, None);
        for &r in moves {
            canvas.replace_second_stamps(&ring(r, 20.0, 40));
            canvas.replace_stamps(&ring(r, 8.0, 40));
        }
        let queued = canvas.queued_stamps();
        canvas.end_stroke();
        canvas.render(&gpu, &mut doc, None);
        (canvas.read_layer(&gpu, doc.current()).unwrap(), queued)
    };
    let moves: Vec<f32> = (0..30).map(|k| 42.0 + k as f32 * 2.0).collect();
    let (dragged, queued) = laid(&moves);
    println!("30 moves queued {queued:?} stamps (first, second)");
    assert_eq!(queued, (40, 40), "every move queued");
    let (last, _) = laid(&moves[moves.len() - 1..]);
    let differ = dragged.iter().zip(&last).filter(|(a, b)| a != b).count();
    assert_eq!(differ, 0, "laid otherwise than its last drawing alone");
}

/// A render that shows the canvas, laying a long stroke a share at a time (a slow GPU's, set),
/// uploads only about that share of its stamps: it took them all (up to a million), uploading and
/// sizing for all of them each frame and putting them back after, however little it laid, a big
/// shape's queued moves keeping a tablet's frames at a minute's work. However short a while it is
/// given to record them in, a render lays some, and the stroke comes out as laid at once.
#[test]
fn a_render_that_shows_the_canvas_takes_only_its_share_of_a_long_stroke() {
    let Some(gpu) = gpu() else { return };
    let _check = NoErrors(&gpu);
    let size = (512, 512);
    let format = wgpu::TextureFormat::Rgba8Unorm;
    let (_screen, view) = window_target(&gpu, size, format);
    let target = || shown_on(&view, format, size, procraft_engine::geom::Affine::IDENTITY, None);
    // a long stroke of big stamps kept strongest (cut anywhere, it comes out the same)
    let stamps: Vec<Stamp> = (0..20_000)
        .map(|i| {
            let t = i as f32 * 0.01;
            dot(Vec2::new(256.0 + 200.0 * t.cos(), 256.0 + 200.0 * (1.3 * t).sin()), 30.0)
        })
        .collect();
    // (`slow`: a slow GPU's pace, set; `record`: how long a render records stamps for)
    let laid = |slow: bool, record: std::time::Duration| -> (Vec<u8>, u64, usize) {
        let mut doc = Document::new(size.0, size.1);
        let mut canvas = Canvas::new(&gpu, &doc).unwrap();
        canvas.set_dry_paced(slow, slow.then_some(1.0));
        canvas.set_record_most(record);
        canvas.render(&gpu, &mut doc, Some(target()));
        let mut paint = style(StrokeTool::Paint, 1.0);
        paint.rendering = Rendering::Strongest;
        canvas.begin_stroke(doc.current(), paint);
        canvas.add_stamps(&stamps);
        canvas.render(&gpu, &mut doc, Some(target()));
        let (_, uploaded) = canvas.paced_spent();
        let mut renders = 1;
        while canvas.catching_up() && renders < 1000 {
            canvas.render(&gpu, &mut doc, Some(target()));
            renders += 1;
        }
        canvas.end_stroke();
        canvas.render_finished(&gpu, &mut doc);
        (canvas.read_layer(&gpu, doc.current()).unwrap(), uploaded, renders)
    };
    let long = std::time::Duration::from_secs(3600);
    let (at_once, all, _) = laid(false, long);
    let (slow, uploaded, renders) = laid(true, long);
    let (quick, _, quick_renders) = laid(false, std::time::Duration::ZERO);
    println!(
        "20000 stamps: {all} uploaded at once; paced, {uploaded} uploaded by the first render, laid in {renders}; \
         recorded for no while, laid in {quick_renders}"
    );
    assert_eq!(all, 20_000);
    assert!(renders > 2, "paced, laid in {renders} renders");
    assert!(uploaded * 4 <= all, "a paced render uploaded {uploaded} of {all} stamps");
    assert!(quick_renders > 1, "recorded for no while, laid in {quick_renders} renders");
    assert_eq!(at_once, slow, "laid a share at a time otherwise than at once");
    assert_eq!(at_once, quick, "laid a lot a render otherwise than at once");
}

/// A dual brush's stroke laid again from scratch is shown as it was until all of it is laid: also
/// while the part laid again first is laid and the other hasn't begun (its second laid again, its
/// paint still as it was), which showed the one with the other as it was, a frame at a time.
#[test]
fn a_dual_stroke_laid_again_holds_its_picture_until_both_parts_are_laid() {
    let Some(gpu) = gpu() else { return };
    let _check = NoErrors(&gpu);
    let size = (256, 256);
    let format = wgpu::TextureFormat::Rgba8Unorm;
    let (_screen, view) = window_target(&gpu, size, format);
    let target = || shown_on(&view, format, size, procraft_engine::geom::Affine::IDENTITY, None);
    let (first, second) = wet_dual();
    let mut doc = Document::new(size.0, size.1);
    let mut canvas = Canvas::new(&gpu, &doc).unwrap();
    canvas.begin_dual_stroke(doc.current(), first, second);
    canvas.add_second_stamps(&ring(40.0, 20.0, 40));
    canvas.add_stamps(&ring(40.0, 8.0, 40));
    canvas.render(&gpu, &mut doc, Some(target()));
    let before = canvas.read_composite(&gpu).unwrap();
    // each render records the stamps of one lot alone
    canvas.set_record_most(std::time::Duration::ZERO);
    canvas.replace_second_stamps(&ring(80.0, 20.0, 40));
    canvas.replace_stamps(&ring(80.0, 8.0, 40));
    canvas.render(&gpu, &mut doc, Some(target()));
    assert!(canvas.relaying(), "the picture let go with the second laid again alone");
    assert_eq!(canvas.read_composite(&gpu).unwrap(), before, "shown half laid again");
    let mut renders = 1;
    while (canvas.relaying() || canvas.catching_up()) && renders < 100 {
        canvas.render(&gpu, &mut doc, Some(target()));
        renders += 1;
    }
    assert!(renders < 100);
    assert_ne!(canvas.read_composite(&gpu).unwrap(), before, "never shown laid again");
}

/// A dual brush's stroke replaced by the QuickShape it snapped to shows as far as the shape is laid,
/// the stroke as drawn gone once both parts have begun again (see
/// `Canvas::replace_drawn_with_shape`): here the first render lays its second's start alone, which
/// holds the picture, and none after it shows the stroke as drawn. Laid over several renders, the
/// picture held as it was showed the stroke as drawn beside the shape until all of it was laid:
/// seconds on a tablet (Discord, v0.0.8). The shape moved about after holds its picture until laid,
/// as before.
#[test]
fn a_stroke_replaced_by_its_shape_shows_as_laid_never_as_drawn() {
    let Some(gpu) = gpu() else { return };
    let _check = NoErrors(&gpu);
    let size = (256, 256);
    let format = wgpu::TextureFormat::Rgba8Unorm;
    let (_screen, view) = window_target(&gpu, size, format);
    let target = || shown_on(&view, format, size, procraft_engine::geom::Affine::IDENTITY, None);
    let (first, second) = wet_dual();
    let mut doc = Document::new(size.0, size.1);
    let mut canvas = Canvas::new(&gpu, &doc).unwrap();
    canvas.begin_dual_stroke(doc.current(), first, second);
    canvas.add_second_stamps(&ring(40.0, 20.0, 40));
    canvas.add_stamps(&ring(40.0, 8.0, 40));
    canvas.render(&gpu, &mut doc, Some(target()));
    // the stroke as drawn shows at the ring's left, (88, 128); its middle is bare
    let drawn = |px: &[u8]| pixel(px, size.0, 88, 128) != pixel(px, size.0, 128, 128);
    assert!(drawn(&canvas.read_composite(&gpu).unwrap()), "the stroke never showed");
    // each render records the stamps of one lot alone, and lays no more paint than its least (as
    // a slow GPU does)
    canvas.set_record_most(std::time::Duration::ZERO);
    canvas.set_in_place_rate(Some(1000.0));
    canvas.replace_drawn_with_shape(&ring(80.0, 8.0, 1200), Some(&ring(80.0, 20.0, 1200)));
    let (mut renders, mut shown_drawn) = (0, 0);
    loop {
        canvas.render(&gpu, &mut doc, Some(target()));
        renders += 1;
        shown_drawn += usize::from(drawn(&canvas.read_composite(&gpu).unwrap()));
        if !(canvas.relaying() || canvas.catching_up()) || renders >= 100 {
            break;
        }
    }
    println!("laid in {renders} renders, {shown_drawn} of them showing the stroke as drawn");
    assert!(renders > 3 && renders < 100, "laid in {renders} renders");
    assert!(shown_drawn <= 1, "{shown_drawn} of {renders} renders showed the stroke as drawn");
    let laid = canvas.read_composite(&gpu).unwrap();
    // moved about: the shape as it was shows until the moved one is laid
    canvas.replace_shape_stamps(&ring(60.0, 8.0, 1200), Some(&ring(60.0, 20.0, 1200)));
    canvas.render(&gpu, &mut doc, Some(target()));
    assert!(canvas.relaying(), "the picture let go with the moved shape half laid");
    assert_eq!(canvas.read_composite(&gpu).unwrap(), laid, "the moved shape shown half laid");
}

/// A dual brush's second laid again from scratch twice, the second time before the first's going
/// back to a mark was laid (left to a later render, its stroke's own stamps before it taking that
/// render's share), comes out as laid whole. The second going back was worked out from the marks
/// and stamps as they were before the first was gone back to: it chose a later mark, which the first
/// had let go by then, so it went back to none ("a second's mark at 90 went before it was gone back
/// to") and laid its stamps from that mark over the second as the first left it, ten of them never
/// laid.
#[test]
fn a_seconds_second_relay_queued_behind_the_first_ends_as_laid_whole() {
    let Some(gpu) = gpu() else { return };
    let _check = NoErrors(&gpu);
    let paint = StrokeStyle::new(StrokeTool::Paint, [0.2, 0.3, 0.7], 1.0);
    let second = procraft_gpu::SecondStroke { style: paint, mode: 0, threshold: -1.0, classic: false };
    let stamp = |k: usize, radius: f32| Stamp {
        time_ms: k as f64 * 4.0,
        distance: k as f32 * 3.0,
        ..Stamp::round(Vec2::new(20.0 + k as f32 * 3.0, 64.0), radius, 0.4)
    };
    // the second's 110 stamps, those from `from` on smaller (an end taper reaching back)
    let tapered =
        |from: usize| -> Vec<Stamp> { (0..110).map(|k| stamp(k, if k < from { 10.0 } else { 7.0 })).collect() };
    let draw = |marks: bool| {
        let mut doc = Document::new(512, 128);
        let mut canvas = Canvas::new(&gpu, &doc).unwrap();
        canvas.set_rewinds(marks, None);
        canvas.begin_dual_stroke(doc.current(), paint, second);
        // laid a display frame at a time, ten stamps (40 ms) each: a mark before each
        let whole = tapered(110);
        for chunk in whole.chunks(10) {
            canvas.add_stamps(chunk);
            canvas.add_second_stamps(chunk);
            canvas.render_finished(&gpu, &mut doc);
        }
        // more of its own stamps and its second laid again from the 85th, four stamps a render
        // shown: the going back to the mark at 80 waits behind the stamps for the next
        canvas.set_stamps_at_once(4);
        canvas.add_stamps(&(110..118).map(|k| stamp(k, 10.0)).collect::<Vec<_>>());
        canvas.replace_second_stamps(&tapered(85));
        let (_window, view) = window_target(&gpu, (512, 128), wgpu::TextureFormat::Rgba8Unorm);
        let identity = procraft_engine::geom::Affine::IDENTITY;
        canvas.render(
            &gpu,
            &mut doc,
            Some(shown_on(&view, wgpu::TextureFormat::Rgba8Unorm, (512, 128), identity, None)),
        );
        // and again from the 95th before that is laid
        canvas.replace_second_stamps(&tapered(95));
        canvas.set_stamps_at_once(1 << 20);
        canvas.end_stroke();
        canvas.render_finished(&gpu, &mut doc);
        (canvas.read_layer(&gpu, doc.current()).unwrap(), canvas.second_rewinds())
    };
    let (marked, (made, rewound, _)) = draw(true);
    let (whole, _) = draw(false);
    let differ = marked.chunks(4).zip(whole.chunks(4)).filter(|(a, b)| a != b).count();
    println!("{made} marks, gone back to {rewound} times; {differ} pixels unlike the second laid whole");
    assert_eq!(differ, 0, "{differ} pixels unlike the second laid whole");
    // (both times: once to the mark at 80, then to it again, the later one let go by then)
    assert_eq!(rewound, 2, "went back {rewound} times");
}

/// What [`wet_dual_frames`] measured: each freehand frame's and each shape move's time (ms, its
/// GPU work waited for), and the layer as the stroke left it.
struct WetDualFrames {
    freehand: Vec<f64>,
    moves: Vec<f64>,
    layer: Vec<u8>,
}

/// The middle and the ninth tenth of `ms`.
fn median_and_p90(ms: &[f64]) -> (f64, f64) {
    let mut sorted = ms.to_vec();
    sorted.sort_by(f64::total_cmp);
    let at = |share: f64| sorted.get(((sorted.len() as f64 - 1.0) * share).round() as usize).copied().unwrap_or(0.0);
    (at(0.5), at(0.9))
}

/// A big wet dual brush on a 4096 square canvas, its wet paint kept on the GPU between passes
/// (`resident`) or copied in and out of window buffers for each: a freehand stroke drawn a display
/// frame's stamps at a time (eight at 240 Hz), then the same stroke redrawn as an ellipse moved
/// about 24 times, as a QuickShape drag lays it, each frame drawn and its GPU work waited for.
fn wet_dual_frames(gpu: &Gpu, resident: bool) -> WetDualFrames {
    use std::time::Instant;
    const SIDE: u32 = 4096;
    let mut doc = Document::new(SIDE, SIDE);
    let mut canvas = Canvas::new(gpu, &doc).unwrap();
    let layer = doc.current();
    canvas.set_wet_textures(resident);
    canvas.fill_layer(layer, [164, 92, 72]);
    canvas.render_finished(gpu, &mut doc);
    gpu.wait().unwrap();
    let paint = StrokeStyle::new(StrokeTool::Paint, [0.2, 0.4, 0.8], 1.0);
    let wet = StrokeStyle { wet_pull: Some(0.85), wet_from_before: true, dilution: 0.5, load: 0.1, ..paint };
    let second = procraft_gpu::SecondStroke { style: paint, mode: 0, threshold: -1.0, classic: false };
    let stamp = |at: Vec2, radius: f32, k: usize| Stamp {
        time_ms: k as f64 * 1000.0 / 240.0,
        distance: k as f32 * 12.0,
        ..Stamp::round(at, radius, 0.5)
    };
    let timed = |canvas: &mut Canvas, doc: &mut Document| {
        let started = Instant::now();
        canvas.render_finished(gpu, doc);
        gpu.wait().unwrap();
        started.elapsed().as_secs_f64() * 1e3
    };
    // freehand: 480 stamps 120 pixels round along a wave 2000 pixels long (within what the wet
    // paint kept on the GPU may take: a longer stroke goes on in windows)
    canvas.begin_dual_stroke(layer, wet, second);
    let path = |k: usize| {
        let t = k as f32 / 480.0;
        Vec2::new(800.0 + 2000.0 * t, 2048.0 + 500.0 * (t * std::f32::consts::TAU).sin())
    };
    let firsts: Vec<Stamp> = (0..480).map(|k| stamp(path(k), 120.0, k)).collect();
    let seconds: Vec<Stamp> = (0..480).map(|k| stamp(path(k) + Vec2::new(4.0, 6.0), 90.0, k)).collect();
    let mut freehand = Vec::new();
    for (first, second) in firsts.chunks(8).zip(seconds.chunks(8)) {
        canvas.add_second_stamps(second);
        canvas.add_stamps(first);
        freehand.push(timed(&mut canvas, &mut doc));
    }
    assert_eq!(canvas.uses_wet_textures(), resident, "freehand");
    canvas.end_stroke();
    canvas.render_finished(gpu, &mut doc);
    // the same brush made a shape and dragged: 360 stamps round an ellipse, moved 24 times (a
    // bigger one, past what the wet paint kept on the GPU may take, goes on in windows)
    canvas.begin_dual_stroke(layer, wet, second);
    let ellipse = |dx: f32, k: usize, radius: f32| {
        let a = k as f32 / 360.0 * std::f32::consts::TAU;
        stamp(Vec2::new(1800.0 + dx + 700.0 * a.cos(), 2048.0 + 450.0 * a.sin()), radius, k)
    };
    let mut moves = Vec::new();
    for m in 0..=24 {
        let dx = m as f32 * 12.0;
        let first: Vec<Stamp> = (0..360).map(|k| ellipse(dx, k, 120.0)).collect();
        let second: Vec<Stamp> = (0..360).map(|k| ellipse(dx + 4.0, k, 90.0)).collect();
        canvas.replace_shape_stamps(&first, Some(&second));
        let ms = timed(&mut canvas, &mut doc);
        // (the first lays it whole: the moves after are what a drag costs)
        if m > 0 {
            moves.push(ms);
        }
    }
    assert_eq!(canvas.uses_wet_textures(), resident, "dragged");
    canvas.end_stroke();
    canvas.render_finished(gpu, &mut doc);
    let layer = canvas.read_layer(gpu, layer).unwrap();
    WetDualFrames { freehand, moves, layer }
}

/// A big wet dual brush on a 4096 square canvas (a stroke within what the wet paint kept on the GPU
/// may take) costs the GPU less a frame with its wet paint kept
/// on the GPU than copied in and out of window buffers, freehand and as a QuickShape is dragged, and
/// comes out the same bit for bit. Prints each way's frames (median and ninth tenth), and with
/// `WET_BENCH_DUMP` set leaves the layer in the temporary folder to compare with another build.
/// Bounds, each round's medians against the windows' of that round, the middle round of six: the
/// freehand frame no slower, the shape move at most nine tenths of the windows'.
/// `cargo test -p procraft-gpu --release --test canvas wet_dual_brush_frames -- --ignored --nocapture`
#[test]
#[ignore = "a bench: run alone, in release"]
fn wet_dual_brush_frames() {
    let Some(gpu) = gpu() else { return };
    if !gpu.device.features().contains(wgpu::Features::TEXTURE_ADAPTER_SPECIFIC_FORMAT_FEATURES)
        || gpu.device.limits().max_storage_textures_per_shader_stage < 4
    {
        eprintln!("skipped: no resident wet paint on this GPU");
        return;
    }
    let _check = NoErrors(&gpu);
    // (each way once to warm up its pipelines, then six rounds of each in turn: the PC's GPU is
    // shared, and a run's medians moved by half from one to the next, so each round's resident
    // medians are taken against the windows' of the same round)
    let _ = (wet_dual_frames(&gpu, false), wet_dual_frames(&gpu, true));
    let (mut windows, mut resident) = (wet_dual_frames(&gpu, false), wet_dual_frames(&gpu, true));
    let ratio = |w: &WetDualFrames, r: &WetDualFrames, part: fn(&WetDualFrames) -> &Vec<f64>| {
        median_and_p90(part(r)).0 / median_and_p90(part(w)).0.max(1e-9)
    };
    let mut ratios = vec![(ratio(&windows, &resident, |f| &f.freehand), ratio(&windows, &resident, |f| &f.moves))];
    for _ in 1..6 {
        let (w, r) = (wet_dual_frames(&gpu, false), wet_dual_frames(&gpu, true));
        assert!(w.layer == windows.layer && r.layer == resident.layer, "laid otherwise the next time");
        ratios.push((ratio(&w, &r, |f| &f.freehand), ratio(&w, &r, |f| &f.moves)));
        windows.freehand.extend(w.freehand);
        windows.moves.extend(w.moves);
        resident.freehand.extend(r.freehand);
        resident.moves.extend(r.moves);
    }
    println!("on {:?}", gpu.backend());
    for (name, f) in [("windows", &windows), ("resident", &resident)] {
        let (free, free90) = median_and_p90(&f.freehand);
        let (moved, moved90) = median_and_p90(&f.moves);
        println!(
            "{name}: freehand frame {free:.2} ms (p90 {free90:.2}), {} frames; shape move {moved:.2} ms (p90 {moved90:.2}), {} moves",
            f.freehand.len(),
            f.moves.len()
        );
        if std::env::var_os("WET_BENCH_DUMP").is_some() {
            let path = std::env::temp_dir().join(format!("procraft-wet-bench-{name}.rgba"));
            std::fs::write(&path, &f.layer).unwrap();
            println!("{name}: layer left in {}", path.display());
        }
    }
    let free: Vec<f64> = ratios.iter().map(|r| r.0).collect();
    let moved: Vec<f64> = ratios.iter().map(|r| r.1).collect();
    let (free, moved) = (median_and_p90(&free).0, median_and_p90(&moved).0);
    println!("resident against windows, the middle round: freehand {free:.2}, shape moves {moved:.2} ({ratios:.2?})");
    let differ = windows.layer.iter().zip(&resident.layer).filter(|(a, b)| a != b).count();
    assert_eq!(differ, 0, "resident wet paint came out otherwise than windowed");
    assert!(free <= 1.0, "freehand frames resident took {free:.2} of the windows' time");
    assert!(moved <= 0.9, "shape moves resident took {moved:.2} of the windows' time");
}

/// A long wet stroke's `n` small stamps, zigzagging down a canvas `width` × `height` a little apart,
/// eight a display frame (as a pen drawing quickly lays them).
fn long_wet_stroke(n: usize, width: u32, height: u32) -> Vec<Stamp> {
    let (w, h) = (width as f32 - 20.0, height as f32 - 20.0);
    (0..n)
        .map(|i| {
            let across = (i as f32 / 160.0).fract();
            let x = 10.0 + w * (1.0 - (2.0 * across - 1.0).abs());
            let y = 10.0 + h * i as f32 / n as f32;
            Stamp { time_ms: i as f64 * 2.0, distance: i as f32 * 3.0, ..Stamp::round(Vec2::new(x, y), 4.0, 0.8) }
        })
        .collect()
}

/// Wet paint with wet edges (put together with what it is laid on as it goes).
fn long_wet_style() -> StrokeStyle {
    StrokeStyle {
        wet_pull: Some(0.9),
        wet_edges: 0.5,
        grade: 1.0,
        dilution: 0.4,
        load: 0.3,
        rendering: Rendering::Gradual,
        ..StrokeStyle::new(StrokeTool::Paint, [0.1, 0.3, 0.8], 1.0)
    }
}

/// Stripes of red, yellow and white down a picture `width` × `height`, 24 pixels wide.
fn stripes(width: u32, height: u32) -> Vec<u8> {
    (0..width * height)
        .flat_map(|i| match (i % width / 24) % 3 {
            0 => [230, 60, 40, 255],
            1 => [250, 220, 80, 255],
            _ => [255, 255, 255, 255],
        })
        .collect()
}

/// `stamps` of `style` laid as one stroke on a canvas `width` × `height` over stripes of colour,
/// all in the one render that lays them (frames fallen behind, or work run without a frame), or
/// (`each`) a render for each lot of 40 as they come, the buffers of the render's painting held to
/// `most` bytes each where given: the layer, and the canvas's buffers of uniforms, smudge stamps
/// and wet passes as it left them (see `Canvas::paint_buffers`).
fn wet_laid(
    gpu: &Gpu,
    (width, height): (u32, u32),
    style: StrokeStyle,
    stamps: &[Stamp],
    (most, each): (Option<u64>, bool),
) -> (Vec<u8>, ([u64; 3], u64)) {
    let mut doc = Document::new(width, height);
    let mut canvas = Canvas::new(gpu, &doc).unwrap();
    canvas.set_buffer_most(most);
    canvas.upload_layer(gpu, doc.current(), &stripes(width, height)).unwrap();
    canvas.begin_stroke(doc.current(), style);
    for lot in stamps.chunks(40) {
        canvas.add_stamps(lot);
        if each {
            canvas.render(gpu, &mut doc, None);
        }
    }
    canvas.end_stroke();
    canvas.render(gpu, &mut doc, None);
    (canvas.read_layer(gpu, doc.current()).unwrap(), canvas.paint_buffers())
}

/// The canvas flickering as wet brushes painted, on an AMD laptop's Direct3D 12 (discord): a render
/// that laid a long wet stroke at once made its buffer of wet passes for all of the stroke's stamps, a
/// pass of 8 KB each, though each piece of the render's work sent writes its own from the buffer's
/// start. Past 2^18 stamps that came to 4 GB, more than the GPU makes (2 GB): the buffer and every
/// bind group of it were invalid from then on, and each render laying wet paint after it failed
/// whole. Here the same on a GPU held to buffers of 32 MB, where 4097 stamps at once were past
/// it: 5000 of them lay with no GPU error, as on the GPU as it is and as the same stroke laid a lot
/// a render; and neither GPU keeps more than a piece's passes (512 of them, 4 MB), where they kept
/// 8192 (64 MB). (Wet paint needs buffers of 17 MB to carry its plots.)
#[test]
fn a_long_wet_stroke_laid_at_once_keeps_its_passes_to_a_buffer_the_gpu_makes() {
    let Some(full) = gpu() else { return };
    let limits = wgpu::Limits {
        max_buffer_size: 32 << 20,
        max_storage_buffer_binding_size: full.device.limits().max_storage_buffer_binding_size.min(32 << 20),
        ..full.device.limits()
    };
    let Ok(held) = Gpu::headless_limited(limits) else { return };
    assert_eq!(held.device.limits().max_buffer_size, 32 << 20);
    let (_check, _held_check) = (NoErrors(&full), NoErrors(&held));
    let stamps = long_wet_stroke(5000, 512, 256);
    let (on_full, (full_buffers, _)) = wet_laid(&full, (512, 256), long_wet_style(), &stamps, (None, false));
    let (at_once, (held_buffers, made)) = wet_laid(&held, (512, 256), long_wet_style(), &stamps, (None, false));
    let (in_lots, _) = wet_laid(&held, (512, 256), long_wet_style(), &stamps, (None, true));
    eprintln!(
        "uniforms', smudge stamps', wet passes' buffers: {:?} KB, held to 32 MB {:?} KB ({made} more)",
        full_buffers.map(|b| b >> 10),
        held_buffers.map(|b| b >> 10)
    );
    assert_eq!(held.errors(), 0, "GPU errors held to 32 MB buffers");
    for buffers in [full_buffers, held_buffers] {
        assert!(buffers.iter().all(|&b| b <= 32 << 20), "{buffers:?}");
        assert!(buffers[2] <= 4 << 20, "wet passes for more than a piece of the work: {} KB", buffers[2] >> 10);
    }
    // it laid paint, as laid a lot a render and on the GPU as it is
    let under = stripes(512, 256);
    let painted = at_once.as_chunks::<4>().0.iter().zip(under.as_chunks::<4>().0).filter(|(p, u)| p != u).count();
    let differ = |other: &[u8]| at_once.iter().zip(other).filter(|(a, b)| a != b).count();
    let (from_lots, from_full) = (differ(&in_lots), differ(&on_full));
    eprintln!(
        "{painted} of {} pixels painted; channels otherwise: {from_lots} a lot a render, {from_full} unheld",
        512 * 256
    );
    assert!(painted > 20_000, "{painted} pixels painted");
    assert_eq!(from_lots, 0, "laid at once, {from_lots} channels came out otherwise than a lot a render");
    assert_eq!(from_full, 0, "held to 32 MB buffers, {from_full} channels came out otherwise");
}

/// Wet paint whose passes laid together come to more than a buffer of them holds (held here to 8
/// passes a buffer, and the uniforms to 256) lays them a buffer at a time, with no GPU error and
/// the same picture as laid with room for them, its buffers within what they were held to. With
/// wet edges and without.
#[test]
fn wet_paint_past_what_a_buffer_of_its_passes_holds_lays_a_buffer_at_a_time() {
    let Some(gpu) = gpu() else { return };
    let _check = NoErrors(&gpu);
    let stamps = long_wet_stroke(1200, 384, 192);
    for style in [long_wet_style(), StrokeStyle { wet_edges: 0.0, ..long_wet_style() }] {
        let (roomy, _) = wet_laid(&gpu, (384, 192), style, &stamps, (None, false));
        let (held, (buffers, made)) = wet_laid(&gpu, (384, 192), style, &stamps, (Some(64 << 10), false));
        let differ = roomy.iter().zip(&held).filter(|(a, b)| a != b).count();
        let most = roomy.iter().zip(&held).map(|(a, b)| a.abs_diff(*b)).max().unwrap_or(0);
        eprintln!(
            "wet edges {}: {made} buffers of wet passes made past the first, buffers {:?} KB; {differ} channels \
             differ, by {most} at most",
            style.wet_edges,
            buffers.map(|b| b >> 10)
        );
        assert!(made > 10, "the passes never came past a buffer: {made}");
        assert!(buffers.iter().all(|&b| b <= 64 << 10), "{buffers:?}");
        assert_eq!(differ, 0, "laid a buffer at a time, {differ} channels came out otherwise (by {most})");
    }
}

/// A render whose work comes to more uniforms than a buffer holds (held here to 256 slots, a stroke
/// of 400 lots of stamps taking two each) lays as many as fit and leaves the rest to the renders
/// after it, with no GPU error and the same picture as laid in one.
#[test]
fn work_past_what_a_buffer_of_uniforms_holds_waits_for_the_next_render() {
    let Some(gpu) = gpu() else { return };
    let _check = NoErrors(&gpu);
    let stamps: Vec<Stamp> =
        (0..400).map(|i| dot(Vec2::new(8.0 + i as f32 * 0.6, 32.0 + (i % 7) as f32), 6.0)).collect();
    let lay = |most: Option<u64>| {
        let mut doc = Document::new(256, 64);
        let mut canvas = Canvas::new(&gpu, &doc).unwrap();
        canvas.set_buffer_most(most);
        canvas.begin_stroke(doc.current(), style(StrokeTool::Paint, 0.5));
        for stamp in &stamps {
            canvas.add_stamps(std::slice::from_ref(stamp));
        }
        canvas.end_stroke();
        canvas.render(&gpu, &mut doc, None);
        (canvas.read_layer(&gpu, doc.current()).unwrap(), canvas.paint_buffers().0)
    };
    let (roomy, _) = lay(None);
    let (held, buffers) = lay(Some(64 << 10));
    eprintln!("held to 64 KB: buffers {:?} KB", buffers.map(|b| b >> 10));
    assert!(buffers.iter().all(|&b| b <= 64 << 10), "{buffers:?}");
    assert!(roomy.as_chunks::<4>().0.iter().filter(|p| p[3] > 0).count() > 3000);
    assert_eq!(roomy, held, "laid over more renders, it came out otherwise");
}

/// A grain one value all over is read as it is, even read sharp: a stand-in's texels, stirred for
/// fine detail, would give it detail it hasn't. A white one multiplied leaves a soft stamp's
/// coverage as it is, a grey one at 200 takes the same share of it everywhere; a grain with
/// detail is still stirred, read sharp.
#[test]
fn a_plain_grain_is_read_as_it_is_even_sharp() {
    let Some(gpu) = gpu() else { return };
    let _check = NoErrors(&gpu);
    let n = TEXTURE_SIZE;
    // a soft stamp's coverage along its middle row, its grain `grain` (none: no grain) multiplied
    // in, read sharp; and whether it was read sharp
    let laid = |grain: Option<Vec<u8>>| {
        let mut doc = Document::new(64, 64);
        let mut canvas = Canvas::new(&gpu, &doc).unwrap();
        let mut brush = Brush::round_pen();
        brush.grain.source = grain.and_then(Source::new);
        let mut s = StrokeStyle {
            grain_mode: procraft_engine::brush::GrainMode::Moving,
            grain_depth: 1.0,
            grain_scale: 40.0,
            grain_blend: 1,
            grain_sharp: true,
            hardness: 0.0,
            ..StrokeStyle::new(StrokeTool::Paint, [0.0, 0.0, 0.0], 1.0)
        };
        canvas.use_sources(&gpu, &mut s, &brush);
        let sharp = s.grain_sharp;
        canvas.begin_stroke(doc.current(), s);
        canvas.add_stamps(&[Stamp::round(Vec2::new(32.0, 32.0), 24.0, 1.0)]);
        canvas.end_stroke();
        canvas.render(&gpu, &mut doc, None);
        let layer = canvas.read_layer(&gpu, doc.current()).unwrap();
        ((8..56).map(|x| pixel(&layer, 64, x, 32)[3]).collect::<Vec<u8>>(), sharp)
    };
    let (bare, _) = laid(None);
    assert!(bare.iter().any(|&a| a > 0 && a < 200), "a soft stamp: {bare:?}");
    let (white, sharp) = laid(Some(vec![255; n * n]));
    assert!(!sharp);
    let most = bare.iter().zip(&white).map(|(a, b)| a.abs_diff(*b)).max().unwrap();
    assert!(most <= 1, "{most} apart on white: {bare:?} {white:?}");
    let (grey, _) = laid(Some(vec![200; n * n]));
    for (a, g) in bare.iter().zip(&grey) {
        let want = f32::from(*a) * 200.0 / 255.0;
        assert!((f32::from(*g) - want).abs() <= 1.5, "{g} for {want} on grey: {bare:?} {grey:?}");
    }
    let (_, sharp) = laid(Some((0..n * n).map(|i| if i % 2 == 0 { 255 } else { 128 }).collect()));
    assert!(sharp, "a grain with detail is still read sharp");
}

#[test]
#[ignore = "timing comparison on the same GPU"]
fn painting_and_transform_frame_times() {
    use std::time::Instant;

    let gpu = gpu().unwrap();
    let _check = NoErrors(&gpu);
    let adapter = gpu.adapter.get_info();
    let mut doc = Document::new(4096, 4096);
    let mut canvas = Canvas::new(&gpu, &doc).unwrap();
    let layer = doc.current();
    let mut draw = |canvas: &mut Canvas| {
        canvas.render_finished(&gpu, &mut doc);
        gpu.device.poll(wgpu::PollType::wait_indefinitely()).unwrap();
    };
    let report = |name, mut times: Vec<f64>| {
        times.sort_by(f64::total_cmp);
        eprintln!(
            "{name}: p50 {:.3} ms, p95 {:.3} ms ({} frames)",
            times[times.len() / 2],
            times[times.len() * 95 / 100],
            times.len()
        );
    };
    eprintln!("{} ({:?})", adapter.name, adapter.backend);
    canvas.begin_stroke(layer, style(StrokeTool::Paint, 1.0));
    let mut times = Vec::new();
    for frame in 0..112 {
        let stamps: Vec<_> =
            (0..24).map(|n| dot(Vec2::new(120.0 + frame as f32 * 25.0 + n as f32, 800.0), 52.0)).collect();
        let start = Instant::now();
        canvas.add_stamps(&stamps);
        draw(&mut canvas);
        if frame >= 16 {
            times.push(start.elapsed().as_secs_f64() * 1000.0);
        }
    }
    report("painting", times);
    canvas.end_stroke();
    draw(&mut canvas);

    canvas.begin_transform(layer);
    draw(&mut canvas);
    let mut times = Vec::new();
    for frame in 0..112 {
        let start = Instant::now();
        canvas.set_transform([1.0, 0.0, -(frame as f32), 0.0, 1.0, 0.0, 0.0, 0.0, 1.0], Resample::Bilinear);
        draw(&mut canvas);
        if frame >= 16 {
            times.push(start.elapsed().as_secs_f64() * 1000.0);
        }
    }
    canvas.end_transform(true);
    draw(&mut canvas);
    report("transform", times);
}

/// On a GPU seen to be slow, a stroke's stamps go in pieces of no more than it gets through in a
/// short while (a desktop's built-in GPU lost its device to 640 ms pieces of a heavy wet dual
/// brush's work): cut so, paint laid in place (dry and wet), stamps in a stroke's textures and
/// smudges come out bit for bit as sent whole, in many more pieces. (On OpenGL they go as ever.)
#[test]
fn a_slow_gpus_stamps_are_cut_into_short_pieces_and_come_out_alike() {
    let Some(gpu) = gpu() else { return };
    if gpu.is_gl() {
        return;
    }
    let _check = NoErrors(&gpu);
    let stamps = |n: usize| -> Vec<Stamp> {
        (0..n)
            .map(|i| {
                let t = i as f32;
                Stamp {
                    time_ms: i as f64 * 2.0,
                    distance: t * 1.6,
                    ..Stamp::round(Vec2::new(60.0 + t * 1.6, 120.0 + 40.0 * (t * 0.05).sin()), 120.0, 0.5)
                }
            })
            .collect()
    };
    let wet = StrokeStyle {
        wet_pull: Some(0.9),
        dilution: 0.6,
        load: 0.3,
        ..StrokeStyle::new(StrokeTool::Paint, [0.8, 0.3, 0.1], 1.0)
    };
    let in_place = StrokeStyle {
        rendering: Rendering::Gradual,
        laid_in_place: true,
        ..StrokeStyle::new(StrokeTool::Paint, [0.2, 0.4, 0.8], 0.6)
    };
    let styles = [
        ("paint", StrokeStyle::new(StrokeTool::Paint, [0.1, 0.4, 0.9], 0.7)),
        ("paint laid in place", in_place),
        ("smudge", StrokeStyle::new(StrokeTool::Smudge, [0.0; 3], 1.0)),
        ("wet paint", wet),
    ];
    for (name, stroke) in styles {
        // (`rate`: the GPU taken to get through this much work a ms, of each kind)
        let laid = |rate: Option<f64>| {
            let mut doc = Document::new(800, 240);
            let mut canvas = Canvas::new(&gpu, &doc).unwrap();
            canvas.begin_stroke(doc.current(), StrokeStyle::new(StrokeTool::Paint, [0.5, 0.6, 0.2], 1.0));
            canvas.add_stamps(
                &(0..40).map(|i| Stamp::round(Vec2::new(i as f32 * 20.0, 120.0), 80.0, 1.0)).collect::<Vec<_>>(),
            );
            canvas.end_stroke();
            canvas.render(&gpu, &mut doc, None);
            canvas.set_in_place_rate(rate);
            canvas.set_dry_paced(true, rate);
            let before = canvas.pieces_sent();
            canvas.begin_stroke(doc.current(), stroke);
            canvas.add_stamps(&stamps(300));
            canvas.render(&gpu, &mut doc, None);
            canvas.replace_stamps(&stamps(420));
            canvas.end_stroke();
            canvas.render(&gpu, &mut doc, None);
            (canvas.read_layer(&gpu, doc.current()).unwrap(), canvas.pieces_sent() - before)
        };
        let (whole, sent_whole) = laid(None);
        // (a millionth of the work a ms: every piece the least one)
        let (cut, sent_cut) = laid(Some(1.0));
        assert!(sent_cut >= sent_whole + 4, "{name}: {sent_cut} pieces, {sent_whole} sent whole");
        assert!(whole.chunks(4).filter(|p| p[3] > 0).count() > 4000, "{name}: laid");
        assert!(whole == cut, "{name}: laid differently in short pieces");
    }
}

/// What the brush cursor's outline is checked over: a column of 10 target pixels each (sRGB),
/// black to white through the greys measured under the phone's, and a colour.
const UNDER_OUTLINE: [[u8; 3]; 8] =
    [[0, 0, 0], [3, 3, 5], [0x3d; 3], [0x78; 3], [0x80; 3], [0xb8; 3], [255; 3], [40, 120, 200]];

/// A canvas 80 x 20 in columns of [`UNDER_OUTLINE`] shown 1:1 at (0, 10) on a target of `format`
/// 80 x 40, the surround (a dark grey) above and below it, `traced` (the window's own view or
/// not), after the brush cursor's outlines `outlines` (loops and width, target pixels) were set
/// one after another (none: never set). The target's pixels.
fn outlined(gpu: &Gpu, format: wgpu::TextureFormat, traced: bool, outlines: &[(&[Vec<[f32; 2]>], f32)]) -> Vec<u8> {
    let (width, height) = (80, 20);
    let mut doc = Document::new(width, height);
    let mut canvas = Canvas::new(gpu, &doc).unwrap();
    let mut layer = Vec::with_capacity((width * height * 4) as usize);
    for _ in 0..height {
        for x in 0..width {
            let [r, g, b] = UNDER_OUTLINE[(x / 10) as usize];
            layer.extend_from_slice(&[r, g, b, 255]);
        }
    }
    canvas.upload_layer(gpu, doc.current(), &layer).unwrap();
    for &(loops, line) in outlines {
        canvas.set_cursor_outline(gpu, loops, line);
    }
    let target = gpu.device.create_texture(&wgpu::TextureDescriptor {
        label: Some("outlined"),
        size: wgpu::Extent3d { width: 80, height: 40, depth_or_array_layers: 1 },
        mip_level_count: 1,
        sample_count: 1,
        dimension: wgpu::TextureDimension::D2,
        format,
        usage: wgpu::TextureUsages::RENDER_ATTACHMENT | wgpu::TextureUsages::COPY_SRC,
        view_formats: &[],
    });
    let view = target.create_view(&Default::default());
    let to_screen = procraft_engine::geom::Affine { a: 1.0, b: 0.0, c: 0.0, d: 1.0, e: 0.0, f: 10.0 };
    canvas.render(
        gpu,
        &mut doc,
        Some(Target {
            view: &view,
            format,
            size: (80, 40),
            to_screen,
            surround: [0.2, 0.2, 0.2],
            grid: None,
            selection: None,
            backdrop: None,
            convert: None,
            lut: None,
            crisp_from: f32::INFINITY,
            look: None,
            traced,
        }),
    );
    read(gpu, &target, 80, 40)
}

/// Across the canvas's middle (rows 19 to 21, as 1 pt is 3 pixels on a 3x phone) and the
/// surround above it (rows 3 to 5), each a straight loop of two points.
fn outline_rows() -> Vec<Vec<[f32; 2]>> {
    vec![vec![[0.0, 20.5], [80.0, 20.5]], vec![[0.0, 4.5], [80.0, 4.5]]]
}

/// Each of the outline's pixels in `on` is `ink` of the same pixel without it (`off`), each channel
/// as stored (0..1 sRGB-encoded) within 2 levels, in the middle of each column of the canvas and
/// over the surround; the rows either side of the line are as they were.
fn check_outline(on: &[u8], off: &[u8], ink: fn(f32) -> f32, format: wgpu::TextureFormat) {
    let mut worst = 0;
    for y in [3, 4, 5, 19, 20, 21] {
        for x in (0..8).map(|c| c * 10 + 5) {
            let (got, under) = (pixel(on, 80, x, y), pixel(off, 80, x, y));
            for k in 0..3 {
                let want = (ink(f32::from(under[k]) / 255.0) * 255.0).round() as u8;
                let miss = got[k].abs_diff(want);
                worst = worst.max(miss);
                assert!(miss <= 2, "{format:?} at ({x}, {y}): {got:?} over {under:?}, channel {k} wants {want}");
            }
        }
    }
    for y in [1, 7, 17, 23] {
        for x in 0..80 {
            assert_eq!(pixel(on, 80, x, y), pixel(off, 80, x, y), "{format:?} at ({x}, {y}): beside the line");
        }
    }
    println!("{format:?}: the outline within {worst} levels of 1 - v² over every grey and the surround");
}

/// The phone's brush cursor: a 1-pt line each of whose pixels is 1 - v² of the value v shown
/// under it, each channel as the screen holds it (sRGB-encoded): white over black (#FEFEFE over
/// #030305), #F0 over #3D, #C6 over #78, #7A over #B8, near-black over white. The same maths on a
/// target that encodes sRGB itself, and over the surround as over the canvas.
#[test]
fn the_brush_cursor_s_outline_is_one_less_the_square_of_what_it_crosses() {
    let Some(gpu) = gpu() else { return };
    let _check = NoErrors(&gpu);
    let rows = outline_rows();
    for format in [wgpu::TextureFormat::Rgba8Unorm, wgpu::TextureFormat::Rgba8UnormSrgb] {
        let off = outlined(&gpu, format, true, &[]);
        let on = outlined(&gpu, format, true, &[(&rows, 3.0)]);
        check_outline(&on, &off, |v| 1.0 - v * v, format);
        // the measured ones, as read on the phone (±2 levels of what the maths give)
        let at = |column: u32| pixel(&on, 80, column * 10 + 5, 20);
        assert!(at(1).iter().take(3).all(|&c| c >= 0xFC), "{format:?} over #030305: {:?}", at(1));
        assert!(at(3).iter().take(3).all(|&c| c.abs_diff(0xC6) <= 2), "{format:?} over #78: {:?}", at(3));
        assert!(at(5).iter().take(3).all(|&c| c.abs_diff(0x7A) <= 2), "{format:?} over #B8: {:?}", at(5));
        assert!(at(6).iter().take(3).all(|&c| c <= 2), "{format:?} over white: {:?}", at(6));
    }
}

/// The check above tells the screen's values from light's: the same outline held to 1 - L² of
/// the linear light L under it fails over the greys on a target that encodes sRGB itself.
#[test]
#[should_panic(expected = "wants")]
fn the_brush_cursor_s_outline_is_not_worked_out_in_linear_light() {
    let Some(gpu) = gpu() else { panic!("no GPU: wants one") };
    let format = wgpu::TextureFormat::Rgba8UnormSrgb;
    let rows = outline_rows();
    let off = outlined(&gpu, format, true, &[]);
    let on = outlined(&gpu, format, true, &[(&rows, 3.0)]);
    check_outline(
        &on,
        &off,
        |v| {
            let l = if v <= 0.04045 { v / 12.92 } else { ((v + 0.055) / 1.055).powf(2.4) };
            let l = 1.0 - l * l;
            if l <= 0.003_130_8 { l * 12.92 } else { 1.055 * l.powf(1.0 / 2.4) - 0.055 }
        },
        format,
    );
}

/// With no outline set, or one set and taken away again, or one on a target that isn't the
/// window's own view (a second display, a picture read back), the frames are byte for byte as
/// they were before the outline was made.
#[test]
fn without_the_brush_cursor_s_outline_the_frames_are_as_they_were() {
    let Some(gpu) = gpu() else { return };
    let _check = NoErrors(&gpu);
    let rows = outline_rows();
    for format in [wgpu::TextureFormat::Rgba8Unorm, wgpu::TextureFormat::Rgba8UnormSrgb] {
        let never = outlined(&gpu, format, true, &[]);
        assert_eq!(outlined(&gpu, format, true, &[(&rows, 3.0), (&[], 3.0)]), never, "{format:?}: taken away");
        assert_eq!(outlined(&gpu, format, true, &[(&rows, 0.0)]), never, "{format:?}: no width");
        let bad = vec![vec![[f32::NAN, 1.0], [3.0, 4.0]]];
        assert_eq!(outlined(&gpu, format, true, &[(&bad, 3.0)]), never, "{format:?}: a point not finite");
        assert_eq!(outlined(&gpu, format, false, &[(&rows, 3.0)]), never, "{format:?}: not the window's view");
        assert_ne!(outlined(&gpu, format, true, &[(&rows, 3.0)]), never, "{format:?}: shown");
    }
}
