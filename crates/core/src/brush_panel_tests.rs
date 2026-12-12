//! The brush library's panel and the brush studio on a slow GPU (#448, #438, #435): the library
//! opened over a tablet-sized canvas, its sample strokes drawn one at a time as its rows ask, a
//! brush chosen and the panel closed, then a stroke; and the studio's sliders dragged with strokes
//! on its drawing pad. What the app's own thread waits for, how soon the panel's glass goes once it
//! closes, and what the GPU holds.

use std::sync::Arc;
use std::sync::atomic::{AtomicBool, Ordering};
use std::time::{Duration, Instant};

use procraft_gpu::Gpu;

use crate::tests::{READY, run_loop, sample};
use crate::{CanvasSession, PenSample, PointerKind};

/// The core's warnings and errors said on stderr, the first hundred (for the probes, run alone).
fn said_on_stderr() {
    struct Stderr(std::sync::atomic::AtomicUsize);
    impl log::Log for Stderr {
        fn enabled(&self, metadata: &log::Metadata) -> bool {
            metadata.level() <= log::Level::Warn
        }
        fn log(&self, record: &log::Record) {
            if self.enabled(record.metadata()) && self.0.fetch_add(1, Ordering::Relaxed) < 100 {
                eprintln!("[{} {}] {}", record.level(), record.target(), record.args());
            }
        }
        fn flush(&self) {}
    }
    if log::set_logger(Box::leak(Box::new(Stderr(std::sync::atomic::AtomicUsize::new(0))))).is_ok() {
        log::set_max_level(log::LevelFilter::Warn);
    }
}

fn ms(d: Duration) -> f64 {
    d.as_secs_f64() * 1000.0
}

/// The app's own thread as it goes on while the panel is open: every 16 ms it reads what the
/// interface reads of the canvas. The longest any of its calls took, and when.
struct AppThread {
    stop: Arc<AtomicBool>,
    thread: Option<std::thread::JoinHandle<(Duration, f64)>>,
}

impl AppThread {
    fn start(s: &Arc<CanvasSession>, began: Instant) -> AppThread {
        let stop = Arc::new(AtomicBool::new(false));
        let thread = {
            let (s, stop) = (Arc::clone(s), Arc::clone(&stop));
            std::thread::spawn(move || {
                let (mut most, mut at) = (Duration::ZERO, 0.0);
                while !stop.load(Ordering::Relaxed) {
                    let t = Instant::now();
                    let _ = s.info();
                    let _ = s.view_moving();
                    if t.elapsed() > most {
                        (most, at) = (t.elapsed(), ms(t - began));
                    }
                    std::thread::sleep(Duration::from_millis(16));
                }
                (most, at)
            })
        };
        AppThread { stop, thread: Some(thread) }
    }

    fn stop(mut self) -> (Duration, f64) {
        self.stop.store(true, Ordering::Relaxed);
        self.thread.take().map(|t| t.join().unwrap()).unwrap_or_default()
    }
}

/// The glass of the bars (the top bar across, the side bar at the left) on a window `w` wide at
/// `pt` pixels a point, and with the brush library's panel at the right shown `shown` (0..1, its
/// scale and alpha as it opens).
fn glass(w: f32, pt: f32, shown: Option<f32>) -> Vec<f32> {
    let mut regions =
        vec![0.0, 0.0, w, 32.0 * pt, 0.0, 1.0, 8.0 * pt, 150.0 * pt, 52.0 * pt, 480.0 * pt, 14.0 * pt, 1.0];
    if let Some(k) = shown {
        let (x0, y0, x1, y1) = (w - 16.0 * pt - 420.0 * pt, 52.0 * pt, w - 16.0 * pt, 52.0 * pt + 640.0 * pt);
        let (px, py) = (x1, y0);
        let scale = 0.85 + 0.15 * k;
        regions.extend([
            px + (x0 - px) * scale,
            py + (y0 - py) * scale,
            px + (x1 - px) * scale,
            py + (y1 - py) * scale,
        ]);
        regions.extend([12.0 * pt * scale, k]);
    }
    regions
}

/// #448 probe: the brush library opened on a canvas the size of an old tablet's screen (2048 ×
/// 1536 at 2 pixels a point), on a slow GPU (the system's software one, held to an old GPU's
/// limits; `PANEL_GPU=hw` for the PC's own), the render loop drawing frames as the app's does; its
/// rows' sample strokes drawn one at a time, a brush tapped now and then, then the panel closed
/// and a stroke drawn with the brush chosen. Printed: each stroke's time, each call of the app's
/// thread, how long the panel's glass stayed after it closed, and the GPU's memory.
#[test]
#[ignore]
fn brush_panel_probe() {
    let env = |name: &str, default: &str| std::env::var(name).unwrap_or_else(|_| default.to_owned());
    let gpu = if env("PANEL_GPU", "software") == "hw" { Gpu::headless_old() } else { Gpu::headless_software_old() };
    let Ok(gpu) = gpu else { return eprintln!("skipped: no such GPU") };
    said_on_stderr();
    // the canvases' pipelines made first, as the app makes them as it starts
    gpu.prepare_canvases();
    let rows: usize = env("PANEL_ROWS", "12").parse().unwrap_or(12);
    let (w, h, pt) = (2048u32, 1536u32, 2.0f32);
    let dir = std::env::temp_dir().join(format!("procraft-panel-probe-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    let s = CanvasSession::new(w, h);
    s.open_brushes(dir.to_string_lossy().into_owned());
    s.use_gpu(gpu.clone());
    s.show_in(w, h);
    s.set_display_scale(pt);
    s.set_refresh_rate(60.0);
    s.set_glass(glass(w as f32, pt, None), Vec::new());
    // something painted
    for k in 0..3 {
        let y = 300.0 + 300.0 * k as f32;
        s.stroke_begin(PointerKind::Stylus, vec![sample(200.0, y, 0.0)]);
        for i in 1..40 {
            s.stroke_add(vec![sample(200.0 + i as f32 * 40.0, y + (i as f32 * 0.3).sin() * 80.0, f64::from(i) * 8.0)]);
        }
        s.stroke_end(vec![]);
    }
    let began = Instant::now();
    let running = run_loop(&s, READY);
    crate::tests::settled(&s);
    let info = gpu.adapter.get_info();
    println!("{} ({:?})", info.name, info.backend);
    let main_bytes = |s: &CanvasSession| {
        let st = s.shared.lock();
        st.canvas.as_ref().map_or(0, |c| c.texture_bytes() + c.work_buffer_bytes())
    };
    println!("the canvas holds {} MB", main_bytes(&s) >> 20);
    let app = AppThread::start(&s, began);
    // the panel opens over 0.3 s, a glass told each frame (the app's thread, timed)
    let mut calls: Vec<(String, Duration)> = Vec::new();
    let mut timed = |name: &str, f: &mut dyn FnMut()| {
        let t = Instant::now();
        f();
        calls.push((name.to_owned(), t.elapsed()));
    };
    for k in 0..=18 {
        timed("set_glass (opening)", &mut || s.set_glass(glass(w as f32, pt, Some(k as f32 / 18.0)), Vec::new()));
        std::thread::sleep(Duration::from_millis(16));
    }
    // the set the current brush is in, and the one after: their rows' strokes, one at a time
    let library = s.brush_library();
    let current = s.current_brush();
    let places: Vec<(u32, u32, String)> = library
        .iter()
        .skip(current.set as usize)
        .flat_map(|set| set.brushes.iter().map(|b| (b.set, b.index, b.name.clone())))
        .take(rows)
        .collect();
    let drawn: Arc<std::sync::Mutex<Vec<(String, f64, bool)>>> = Arc::default();
    let worker = {
        let (s, drawn, places) = (Arc::clone(&s), Arc::clone(&drawn), places.clone());
        std::thread::spawn(move || {
            for (set, index, name) in places {
                let t = Instant::now();
                let ok = s.brush_preview(set, index, 530, 162).is_some();
                drawn.lock().unwrap().push((name, ms(t.elapsed()), ok));
            }
        })
    };
    // a brush tapped every second while they come (choosing it), the last the one painted with
    let mut preview_bytes = 0u64;
    let taps: Vec<&(u32, u32, String)> = places.iter().step_by(3).collect();
    for (set, index, _) in &taps {
        std::thread::sleep(Duration::from_millis(1000));
        timed("select_brush", &mut || _ = s.select_brush(*set, *index));
        timed("current_brush", &mut || _ = s.current_brush());
        preview_bytes = preview_bytes.max(s.preview_canvas_bytes().map_or(0, |b| b.iter().sum()));
    }
    let chosen = s.current_brush();
    // the panel closes over 0.3 s, then the library lets go of what drew its strokes
    let close_from = s.activity().frames;
    let closing = Instant::now();
    for k in (0..=18).rev() {
        let shown = (k > 0).then_some(k as f32 / 18.0);
        timed("set_glass (closing)", &mut || s.set_glass(glass(w as f32, pt, shown), Vec::new()));
        std::thread::sleep(Duration::from_millis(16));
    }
    let closed = Instant::now();
    {
        let s = Arc::clone(&s);
        std::thread::spawn(move || {
            s.library_closed(crate::LibraryScroll {
                shown_set: 0,
                sets_first: 0,
                sets_offset: 0.0,
                brushes_first: 0,
                brushes_offset: 0.0,
            });
            s.let_go_of_previews();
        });
    }
    // how soon a frame shows the canvas without the panel's glass
    let bars = glass(w as f32, pt, None);
    let glass_gone = loop {
        let gone = !s.shared.glass_waiting() && {
            let st = s.shared.lock();
            st.backdrops.iter().flatten().copied().collect::<Vec<f32>>() == bars
        };
        if gone && s.activity().frames > close_from {
            break closed.elapsed();
        }
        if closed.elapsed() > Duration::from_secs(60) {
            break Duration::MAX;
        }
        std::thread::sleep(Duration::from_millis(1));
    };
    // a stroke with the brush chosen, at 240 samples a second, each call timed
    let stroke = Instant::now();
    let mut stroke_most = Duration::ZERO;
    let at = |k: usize| PenSample { pressure: 0.6, ..sample(300.0 + k as f32 * 6.0, 900.0, k as f64 * 4.17) };
    let t = Instant::now();
    s.stroke_begin(PointerKind::Stylus, vec![at(0)]);
    stroke_most = stroke_most.max(t.elapsed());
    for k in 1..240 {
        let t = Instant::now();
        s.stroke_add(vec![at(k)]);
        stroke_most = stroke_most.max(t.elapsed());
        let due = stroke + Duration::from_secs_f64(k as f64 / 240.0);
        std::thread::sleep(due.saturating_duration_since(Instant::now()));
    }
    let t = Instant::now();
    s.stroke_end(vec![]);
    stroke_most = stroke_most.max(t.elapsed());
    worker.join().unwrap();
    crate::tests::settled(&s);
    let (app_most, app_at) = app.stop();
    drop(running);
    for (name, took, ok) in drawn.lock().unwrap().iter() {
        println!("  stroke {name}: {took:.0} ms{}", if *ok { "" } else { " (none)" });
    }
    let mut longest: Vec<&(String, Duration)> = calls.iter().collect();
    longest.sort_by_key(|(_, d)| std::cmp::Reverse(*d));
    for (name, d) in longest.iter().take(6) {
        println!("  app call {name}: {:.1} ms", ms(*d));
    }
    println!(
        "chosen {}; the app's reads waited {:.0} ms at most ({:.0} ms in); the panel's glass gone {:.0} ms after it \
         closed (its 0.3 s closing took {:.0} ms); the stroke's calls {:.1} ms at most; the canvas {} MB, the strokes' \
         canvas {} MB at most, {} MB after",
        chosen.name,
        ms(app_most),
        app_at,
        ms(glass_gone),
        ms(closed - closing),
        ms(stroke_most),
        main_bytes(&s) >> 20,
        preview_bytes >> 20,
        s.preview_canvas_bytes().map_or(0, |b| b.iter().sum::<u64>()) >> 20,
    );
    assert_eq!(gpu.errors(), 0);
    drop(s);
    let _ = std::fs::remove_dir_all(&dir);
}

/// The library's brush named `name`, by its set and place.
fn named(s: &CanvasSession, name: &str) -> Option<(u32, u32)> {
    s.brush_library().iter().flat_map(|set| set.brushes.iter()).find(|b| b.name == name).map(|b| (b.set, b.index))
}

/// A stroke across `pad` (`w` × `h`) a band down at `y` (0..1), at 240 samples a second for half
/// a second, each call timed: the longest.
fn pad_stroke(pad: &CanvasSession, w: f32, h: f32, y: f32) -> Duration {
    let at = |k: usize| PenSample {
        pressure: 0.3 + 0.6 * (k as f32 * 0.07).sin().abs(),
        ..sample(w * (0.1 + 0.8 * k as f32 / 120.0), h * (y + 0.04 * (k as f32 * 0.1).sin()), k as f64 * 4.17)
    };
    let began = Instant::now();
    let mut most = Duration::ZERO;
    let mut timed = |f: &mut dyn FnMut()| {
        let t = Instant::now();
        f();
        most = most.max(t.elapsed());
    };
    timed(&mut || pad.begin_own_stroke());
    timed(&mut || pad.stroke_begin(PointerKind::Stylus, vec![at(0)]));
    for k in 1..=120 {
        timed(&mut || pad.stroke_add(vec![at(k)]));
        let due = began + Duration::from_secs_f64(k as f64 / 240.0);
        std::thread::sleep(due.saturating_duration_since(Instant::now()));
    }
    timed(&mut || pad.stroke_end(vec![]));
    most
}

/// #438, #435 probe: the brush studio open on a brush (`STUDIO_BRUSH`, Shorewalker: wet paint with
/// a second) over a tablet-sized canvas, its drawing pad (1000 × 1100) painted with
/// `STUDIO_STROKES` (8) strokes, then a slider (`STUDIO_KEY`, spacing) dragged for two seconds as
/// the app drags it: each step set, the pad drawn again with it, the studio's sample stroke drawn
/// once the slider rests 60 ms; a stroke drawn on the pad meanwhile. On a slow GPU (the system's
/// software one; `PANEL_GPU=hw` for the PC's own), each render loop drawing as the app's. Printed:
/// what the app's thread waited for, how many strokes the pad laid again, how long after the last
/// step it showed the brush as it is, and the GPU's memory.
#[test]
#[ignore]
fn brush_studio_probe() {
    let env = |name: &str, default: &str| std::env::var(name).unwrap_or_else(|_| default.to_owned());
    let gpu = if env("PANEL_GPU", "software") == "hw" { Gpu::headless_old() } else { Gpu::headless_software_old() };
    let Ok(gpu) = gpu else { return eprintln!("skipped: no such GPU") };
    said_on_stderr();
    // the canvases' pipelines made first, as the app makes them as it starts
    gpu.prepare_canvases();
    let name = env("STUDIO_BRUSH", "Shorewalker");
    let key = env("STUDIO_KEY", "spacing");
    let strokes: usize = env("STUDIO_STROKES", "8").parse().unwrap_or(8);
    let (w, h, pt) = (2048u32, 1536u32, 2.0f32);
    let (pw, ph) = (1000u32, 1100u32);
    let dir = std::env::temp_dir().join(format!("procraft-studio-probe-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    let s = CanvasSession::new(w, h);
    s.open_brushes(dir.to_string_lossy().into_owned());
    s.use_gpu(gpu.clone());
    s.show_in(w, h);
    s.set_display_scale(pt);
    s.set_refresh_rate(60.0);
    let Some((set, index)) = named(&s, &name) else { return eprintln!("no brush {name}") };
    assert!(s.select_brush(set, index));
    s.studio_begin();
    let pad = CanvasSession::new(pw, ph);
    pad.use_gpu(gpu.clone());
    pad.show_in(pw, ph);
    pad.set_display_scale(pt);
    pad.set_refresh_rate(60.0);
    pad.keep_strokes();
    Arc::clone(&pad).sync_pad(Arc::clone(&s), 1.0, 1.0, 1.0);
    while pad.pad_syncing() {
        std::thread::sleep(Duration::from_millis(5));
    }
    let main_loop = run_loop(&s, READY);
    let pad_loop = run_loop(&pad, READY);
    pad.draw_sample_scribble();
    crate::tests::settled(&pad);
    let info = gpu.adapter.get_info();
    println!("{} ({:?}), {name}, {key}, {strokes} strokes on the pad", info.name, info.backend);
    let mut drawing_most = Duration::ZERO;
    let painted = Instant::now();
    for k in 0..strokes {
        drawing_most = drawing_most.max(pad_stroke(&pad, pw as f32, ph as f32, 0.1 + 0.8 * k as f32 / strokes as f32));
    }
    crate::tests::settled(&pad);
    println!(
        "{strokes} strokes drawn in {:.0} ms, their calls {:.1} ms at most",
        ms(painted.elapsed()),
        ms(drawing_most)
    );
    let bytes = |s: &CanvasSession| {
        let st = s.shared.lock();
        st.canvas.as_ref().map_or(0, |c| c.texture_bytes() + c.work_buffer_bytes()) >> 20
    };
    let laid = |pad: &CanvasSession| pad.shared.lock().strokes;
    let laid_before = laid(&pad);
    let began = Instant::now();
    let app = AppThread::start(&pad, began);
    // the studio's sample stroke, drawn 60 ms after the last change, as the app's job does
    let asked = Arc::new(std::sync::atomic::AtomicU64::new(0));
    let stop = Arc::new(AtomicBool::new(false));
    let previews = {
        let (s, asked, stop) = (Arc::clone(&s), Arc::clone(&asked), Arc::clone(&stop));
        std::thread::spawn(move || {
            let (mut seen, mut drawn, mut longest) = (0, 0, Duration::ZERO);
            while !stop.load(Ordering::Relaxed) {
                let now = asked.load(Ordering::SeqCst);
                if now == seen {
                    std::thread::sleep(Duration::from_millis(5));
                    continue;
                }
                seen = now;
                std::thread::sleep(Duration::from_millis(60));
                if asked.load(Ordering::SeqCst) != seen {
                    continue;
                }
                let t = Instant::now();
                drawn += usize::from(s.studio_preview(1060, 324).is_some());
                longest = longest.max(t.elapsed());
            }
            (drawn, longest)
        })
    };
    let start = s.studio_settings(vec![key.clone()])[0];
    let mut steps = Vec::new();
    let mut step = |v: f32| {
        let t = Instant::now();
        s.set_studio_setting(key.clone(), v);
        Arc::clone(&pad).sync_pad(Arc::clone(&s), 1.0, 1.0, 1.0);
        asked.fetch_add(1, Ordering::SeqCst);
        steps.push(t.elapsed());
    };
    let dragged = Instant::now();
    for k in 0..120 {
        step((start + 0.4 * (k as f32 / 30.0).sin()).clamp(0.0, 1.0));
        std::thread::sleep(Duration::from_millis(16));
    }
    // a stroke drawn on the pad between drags (the user trying the brush), then another drag
    let tried = pad_stroke(&pad, pw as f32, ph as f32, 0.5);
    for k in 0..60 {
        step((start + 0.3 * (k as f32 / 20.0).cos()).clamp(0.0, 1.0));
        std::thread::sleep(Duration::from_millis(16));
    }
    let last_step = Instant::now();
    let frames_then = pad.activity().frames;
    while pad.pad_syncing() && last_step.elapsed() < Duration::from_secs(120) {
        std::thread::sleep(Duration::from_millis(2));
    }
    let synced = last_step.elapsed();
    crate::tests::settled(&pad);
    let shown = last_step.elapsed();
    stop.store(true, Ordering::Relaxed);
    let (drawn, preview_longest) = previews.join().unwrap();
    let (app_most, app_at) = app.stop();
    let laid_again = laid(&pad) - laid_before;
    steps.sort();
    let pad_frames = pad.activity().frames - frames_then;
    let pad_history = pad.shared.lock().canvas.as_ref().map_or(0, |c| c.history_bytes()) >> 20;
    if let Some(c) = pad.shared.lock().canvas.as_ref() {
        println!(
            "the pad's canvas: textures {} MB, work buffers {} MB, {} undo steps",
            c.texture_bytes() >> 20,
            c.work_buffer_bytes() >> 20,
            c.undo_steps()
        );
    }
    drop(pad_loop);
    drop(main_loop);
    println!(
        "{} steps over {:.0} ms: each call {:.1} ms at most (median {:.1}); a stroke on the pad meanwhile {:.1} ms at most; \
         the pad laid {laid_again} strokes again ({:.1} a step); done {:.0} ms after the last step, settled {:.0} ms after \
         ({pad_frames} frames); the app's reads of the pad waited {:.0} ms at most ({:.0} ms in); the studio's stroke drawn \
         {drawn} times, {:.0} ms at most; the canvas {} MB, the pad {} MB ({pad_history} MB of it its undo history), \
         the strokes' canvas {} MB",
        steps.len(),
        ms(dragged.elapsed()),
        ms(*steps.last().unwrap()),
        ms(steps[steps.len() / 2]),
        ms(tried),
        laid_again as f64 / steps.len() as f64,
        ms(synced),
        ms(shown),
        ms(app_most),
        app_at,
        ms(preview_longest),
        bytes(&s),
        bytes(&pad),
        s.preview_canvas_bytes().map_or(0, |b| b.iter().sum::<u64>()) >> 20,
    );
    s.studio_end(true);
    assert_eq!(gpu.errors(), 0);
    drop(pad);
    drop(s);
    let _ = std::fs::remove_dir_all(&dir);
}

/// The longest the app's own thread may wait on the canvas while the brush library's panel is open,
/// its strokes drawn, a brush chosen and the panel closed (see
/// `the_brush_panel_s_glass_goes_as_it_closes_and_the_app_never_waits_long`): a frame's hold is a
/// millisecond or so, run alone, and a tenth of a second beside the other tests on the same GPU.
const APP_WAIT_MOST: Duration = Duration::from_millis(250);

/// How soon after the brush library's panel closes a frame takes the canvas without its glass.
const GLASS_GONE_MOST: Duration = Duration::from_millis(250);

/// #448: the brush library's panel opened over a canvas, its rows' sample strokes drawn one at a
/// time as the app draws them, a brush chosen now and then, then the panel closed, the render loop
/// drawing frames as the app's does: the app's own thread never waits more than [`APP_WAIT_MOST`]
/// (its reads each frame, the brushes chosen, the glass told as the panel opens and closes); the
/// panel's glass is gone from the canvas within [`GLASS_GONE_MOST`] of its closing, strokes still
/// being drawn; and the canvas the strokes were drawn on is let go once the library has closed and
/// the last is drawn (within the time it is kept, two seconds, and a second more). Printed: the
/// times.
#[test]
fn the_brush_panel_s_glass_goes_as_it_closes_and_the_app_never_waits_long() {
    let Ok(gpu) = Gpu::headless() else { return eprintln!("skipped: no GPU") };
    let (w, h, pt) = (1600u32, 1200u32, 2.0f32);
    let dir = std::env::temp_dir().join(format!("procraft-panel-glass-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    let s = CanvasSession::new(w, h);
    s.open_brushes(dir.to_string_lossy().into_owned());
    s.use_gpu(gpu.clone());
    s.show_in(w, h);
    s.set_display_scale(pt);
    s.set_refresh_rate(60.0);
    s.set_glass(glass(w as f32, pt, None), Vec::new());
    let running = run_loop(&s, READY);
    crate::tests::settled(&s);
    let began = Instant::now();
    let app = AppThread::start(&s, began);
    let mut most = Duration::ZERO;
    let mut timed = |f: &mut dyn FnMut()| {
        let t = Instant::now();
        f();
        most = most.max(t.elapsed());
    };
    for k in 0..=12 {
        timed(&mut || s.set_glass(glass(w as f32, pt, Some(k as f32 / 12.0)), Vec::new()));
        std::thread::sleep(Duration::from_millis(16));
    }
    // the rows of the set the brush in use is in, one at a time, as they are asked for
    let current = s.current_brush();
    let places: Vec<(u32, u32)> = s
        .brush_library()
        .iter()
        .skip(current.set as usize)
        .flat_map(|set| set.brushes.iter().map(|b| (b.set, b.index)))
        .take(8)
        .collect();
    let worker = {
        let (s, places) = (Arc::clone(&s), places.clone());
        std::thread::spawn(move || places.iter().all(|&(set, index)| s.brush_preview(set, index, 530, 162).is_some()))
    };
    for &(set, index) in places.iter().step_by(3) {
        std::thread::sleep(Duration::from_millis(150));
        timed(&mut || assert!(s.select_brush(set, index)));
    }
    // the panel closes (the glass told each frame as it goes), and the library lets go of its strokes
    for k in (1..=12).rev() {
        timed(&mut || s.set_glass(glass(w as f32, pt, Some(k as f32 / 12.0)), Vec::new()));
        std::thread::sleep(Duration::from_millis(16));
    }
    let shown = s.activity().frames;
    let closed = Instant::now();
    timed(&mut || s.set_glass(glass(w as f32, pt, None), Vec::new()));
    {
        let s = Arc::clone(&s);
        std::thread::spawn(move || s.let_go_of_previews());
    }
    let bars = glass(w as f32, pt, None);
    let gone = loop {
        let taken = !s.shared.glass_waiting() && {
            let st = s.shared.lock();
            st.backdrops.iter().flatten().copied().eq(bars.iter().copied())
        };
        if taken && s.activity().frames > shown {
            break closed.elapsed();
        }
        assert!(closed.elapsed() < Duration::from_secs(10), "the panel's glass never went");
        std::thread::sleep(Duration::from_millis(1));
    };
    assert!(worker.join().unwrap(), "every stroke drawn");
    let last = Instant::now();
    while s.preview_canvas_bytes().is_some() && last.elapsed() < Duration::from_secs(10) {
        std::thread::sleep(Duration::from_millis(20));
    }
    let let_go = last.elapsed();
    let (app_most, _) = app.stop();
    drop(running);
    println!(
        "the app's calls took {:.1} ms at most, its reads {:.1} ms; the panel's glass gone {:.0} ms after it closed; \
         the strokes' canvas let go {:.0} ms after the last",
        ms(most),
        ms(app_most),
        ms(gone),
        ms(let_go)
    );
    assert!(most <= APP_WAIT_MOST && app_most <= APP_WAIT_MOST, "the app waited {most:?}, {app_most:?}");
    assert!(gone <= GLASS_GONE_MOST, "the panel's glass stayed {gone:?}");
    assert!(s.preview_canvas_bytes().is_none(), "the strokes' canvas kept {let_go:?} after the last");
    assert_eq!(gpu.errors(), 0);
    drop(s);
    let _ = std::fs::remove_dir_all(&dir);
}

/// The longest a read of the studio's drawing pad (as the app's thread makes each frame) or a
/// stroke drawn on it may wait while it is drawn again as a slider moves (tens of milliseconds,
/// beside the other tests on the same GPU).
const PAD_WAIT_MOST: Duration = Duration::from_millis(200);

/// How soon after a slider's last step the drawing pad has been drawn again with the brush as it is.
const PAD_DONE_MOST: Duration = Duration::from_secs(5);

/// #438, #435: a studio slider dragged with strokes of a wet dual brush on the drawing pad, each
/// step drawing the pad again as the app asks, the pad's render loop drawing as the app's, a
/// stroke drawn on the pad between drags: the pad is never held long (the app's reads of it and
/// the stroke's calls wait at most [`PAD_WAIT_MOST`]: each redraw waited a quarter of a second for
/// frames it held, then laid the redraw before it at once under the pad's lock, half a second on
/// this PC's GPU and seconds on a tablet's), it keeps one undo step however often it is drawn again
/// (a hundred of its strokes' steps held their pixels on the GPU), and it shows the brush as it is
/// within [`PAD_DONE_MOST`] of the last step. Printed: the times and what the pad holds.
#[test]
fn a_studio_slider_dragged_never_holds_the_pad_long_nor_keeps_its_strokes_steps() {
    let Ok(gpu) = Gpu::headless() else { return eprintln!("skipped: no GPU") };
    let s = CanvasSession::new(256, 256);
    s.use_gpu(gpu.clone());
    s.show_in(256, 256);
    let Some((set, index)) = named(&s, "Shorewalker") else { return eprintln!("skipped: the stock brushes changed") };
    assert!(s.select_brush(set, index));
    s.studio_begin();
    let (pw, ph) = (600u32, 660u32);
    let pad = CanvasSession::new(pw, ph);
    pad.use_gpu(gpu.clone());
    pad.show_in(pw, ph);
    pad.set_refresh_rate(60.0);
    pad.keep_strokes();
    Arc::clone(&pad).sync_pad(Arc::clone(&s), 1.0, 1.0, 1.0);
    while pad.pad_syncing() {
        std::thread::sleep(Duration::from_millis(5));
    }
    let running = run_loop(&pad, READY);
    pad.draw_sample_scribble();
    crate::tests::settled(&pad);
    for k in 0..4 {
        pad_stroke(&pad, pw as f32, ph as f32, 0.15 + 0.2 * k as f32);
    }
    crate::tests::settled(&pad);
    let app = AppThread::start(&pad, Instant::now());
    let start = s.studio_settings(vec!["spacing".to_owned()])[0];
    let step = |k: usize| {
        s.set_studio_setting("spacing".to_owned(), (start + 0.3 * (k as f32 / 10.0).sin()).clamp(0.0, 1.0));
        Arc::clone(&pad).sync_pad(Arc::clone(&s), 1.0, 1.0, 1.0);
        std::thread::sleep(Duration::from_millis(16));
    };
    (0..40).for_each(step);
    let tried = pad_stroke(&pad, pw as f32, ph as f32, 0.5);
    (40..80).for_each(step);
    let last_step = Instant::now();
    while pad.pad_syncing() && last_step.elapsed() < Duration::from_secs(60) {
        std::thread::sleep(Duration::from_millis(2));
    }
    crate::tests::settled(&pad);
    let done = last_step.elapsed();
    let (app_most, _) = app.stop();
    drop(running);
    let (steps, history, textures) = {
        let st = pad.shared.lock();
        let c = st.canvas.as_ref().unwrap();
        (c.undo_steps(), c.history_bytes(), c.texture_bytes())
    };
    println!(
        "the app's reads of the pad waited {:.0} ms at most, a stroke's calls {:.0} ms; drawn again {:.0} ms after the \
         last step; {steps} undo steps of {} KB, its textures {} MB",
        ms(app_most),
        ms(tried),
        ms(done),
        history >> 10,
        textures >> 20
    );
    assert!(app_most <= PAD_WAIT_MOST, "the app's reads waited {app_most:?}");
    assert!(tried <= PAD_WAIT_MOST, "a stroke on the pad waited {tried:?}");
    assert!(done <= PAD_DONE_MOST, "drawn again {done:?} after the last step");
    assert!(steps <= 1 && history <= u64::from(pw * ph * 4), "{steps} steps of {history} bytes");
    assert_eq!(gpu.errors(), 0);
    s.studio_end(false);
}

/// The longest a frame of the window may wait for the GPU behind the drawing pad being drawn again
/// as a studio slider is dragged (the frame that shows the slider's knob and value where the finger
/// moved them): two refreshes.
const PAD_FRAME_WAIT_MOST: Duration = Duration::from_millis(33);

/// How many times shorter than with the pad's second picture laid unpaced (as it was) the longest
/// such wait is at least.
const PAD_FRAME_WAIT_LESS: f64 = 2.0;

/// The window's frames as the app's render thread sends them while `work` runs: every 16 ms a
/// submission of its own to `gpu`, waited for, which the GPU gets to only once it is through what
/// was sent before it. The longest any waited, and how many were sent.
fn frames_beside(gpu: &Gpu, work: impl FnOnce()) -> (Duration, usize) {
    use procraft_gpu::wgpu;
    let stop = AtomicBool::new(false);
    std::thread::scope(|scope| {
        let frames = scope.spawn(|| {
            let (mut longest, mut count) = (Duration::ZERO, 0);
            while !stop.load(Ordering::Acquire) {
                let t = Instant::now();
                let sent = gpu.queue.submit(std::iter::empty());
                let wait =
                    wgpu::PollType::Wait { submission_index: Some(sent), timeout: Some(Duration::from_secs(30)) };
                procraft_gpu::poll(&gpu.device, wait).unwrap();
                longest = longest.max(t.elapsed());
                count += 1;
                std::thread::sleep(Duration::from_millis(16));
            }
            (longest, count)
        });
        work();
        stop.store(true, Ordering::Release);
        frames.join().unwrap()
    })
}

/// A nightly's tester: the studio's sliders answered late, and their screen recording stood still
/// 80 to 170 ms at a time, again and again, as a slider was dragged with strokes on the drawing
/// pad (an empty pad, smoothly). The pad drawn again at each step laid its second picture as a
/// frame lays a stroke, up to 150 ms of the GPU's time at once, and the window's frames waited
/// behind it. Here: strokes of a wet dual brush on a tablet-sized pad, its render loop drawing as
/// the app's, the Stylus page's Opacity slider dragged for two seconds as the app drags it (each
/// step set, the pad asked to draw again), and the window's frames sent beside it on the same GPU:
/// none waits past [`PAD_FRAME_WAIT_MOST`] for the GPU, and the pad shows the brush as it is within
/// [`PAD_DONE_MOST`] of the last step. The same drag with the second picture laid unpaced, as it
/// was, kept a frame waiting at least [`PAD_FRAME_WAIT_LESS`] times as long (on this PC's GPU 14
/// ms against 3.8; a tablet's takes ten times as long over the same work): else the test would not
/// see the fault. Printed: the longest wait each way, at rest beside, and how soon the pad was
/// drawn again (paced, later: 1.8 s against 0.4 here).
#[test]
fn a_studio_slider_dragged_with_strokes_on_the_pad_never_keeps_the_window_s_frames_waiting() {
    let Ok(gpu) = Gpu::headless() else { return eprintln!("skipped: no GPU") };
    let s = CanvasSession::new(256, 256);
    s.use_gpu(gpu.clone());
    s.show_in(256, 256);
    let Some((set, index)) = named(&s, "Shorewalker") else { return eprintln!("skipped: the stock brushes changed") };
    assert!(s.select_brush(set, index));
    s.studio_begin();
    let (pw, ph) = (1000u32, 1100u32);
    let pad = CanvasSession::new(pw, ph);
    pad.use_gpu(gpu.clone());
    pad.show_in(pw, ph);
    pad.set_refresh_rate(60.0);
    pad.keep_strokes();
    let sync = || Arc::clone(&pad).sync_pad(Arc::clone(&s), 1.0, 1.0, 1.0);
    let running = run_loop(&pad, READY);
    sync();
    pad_await_drawn(&pad, "as it opens");
    for y in PAD_BANDS {
        pad_stroke(&pad, pw as f32, ph as f32, y);
    }
    pad_await_drawn(&pad, "after its strokes");
    // drawn again once first, so that it has a second picture (made as the first redraw begins)
    sync();
    pad_await_drawn(&pad, "on its second picture");
    let (rest, _) = frames_beside(&gpu, || std::thread::sleep(Duration::from_millis(500)));
    let key = "pressure_flow".to_owned();
    let start = s.studio_settings(vec![key.clone()])[0];
    let drag = |unpaced: bool| {
        pad.shared.pad_sync.lock().unwrap().unpaced = unpaced;
        let mut last_step = Instant::now();
        let (longest, frames) = frames_beside(&gpu, || {
            for k in 0..120 {
                let at = (start + 0.4 * (k as f32 / 12.0).sin()).clamp(0.0, 1.0);
                s.set_studio_setting(key.clone(), at);
                sync();
                std::thread::sleep(Duration::from_millis(16));
            }
            last_step = Instant::now();
            pad_await_drawn(&pad, "after the drag");
        });
        (longest, frames, last_step.elapsed())
    };
    let (was, was_frames, was_done) = drag(true);
    let (now, now_frames, now_done) = drag(false);
    drop(running);
    println!(
        "the window's frames waited for the GPU {:.1} ms at most at rest; a slider dragged with the pad's second \
         picture unpaced (as it was): {:.1} ms at most of {was_frames} frames, the pad drawn again {:.0} ms after the \
         last step; paced: {:.1} ms at most of {now_frames} frames, drawn again {:.0} ms after",
        ms(rest),
        ms(was),
        ms(was_done),
        ms(now),
        ms(now_done)
    );
    assert!(
        now.as_secs_f64() * PAD_FRAME_WAIT_LESS <= was.as_secs_f64(),
        "paced, a frame waited {now:?}, unpaced (as it was) {was:?}: no shorter"
    );
    assert!(now <= PAD_FRAME_WAIT_MOST, "a frame waited {now:?} for the GPU behind the pad");
    assert!(now_done <= PAD_DONE_MOST, "drawn again {now_done:?} after the last step");
    assert_eq!(gpu.errors(), 0);
    s.studio_end(false);
}

/// Where down the drawing pad (0..1) the strokes of the test of its redraws are drawn, a band each.
const PAD_BANDS: [f32; 5] = [0.10, 0.28, 0.46, 0.64, 0.82];

/// The least of the ink a stroke on the drawing pad showed before a setting changed that it shows
/// while the pad is drawn again (drawn again in place it showed none: the pad empty, then its
/// strokes as far as the frames had laid them).
const PAD_SHOWN_LEAST: f64 = 0.5;

/// How much later than a stroke begun on the pad at rest a stroke begun while the pad is drawn
/// again may show its first ink: this many frames of the pad's screen ([`PAD_FRAME`] each), by the
/// clock. Drawn again in place on a tablet, it waited for all that was queued before it. On its
/// second picture the redraw still shares the GPU: on the PC (OpenGL) the first ink came 11 to
/// 56 ms later than at rest (50 to 101 ms), while the redraw took 3.7 to 4.8 s, so this still fails
/// a stroke left to wait for the redraw (329 ms against 49 at rest with each of the pad's frames
/// held 40 ms while it was drawn again). Not counted in the frames the pad's loop drew meanwhile,
/// as it was: no screen paces them here, so they come back to back while the canvas has work to
/// lay (2 ms apart at times) and a screen's frame apart otherwise, 5 to 9 of them in the same 82 to
/// 118 ms from run to run against 2 to 4 at rest, and the count failed a pad that drew more of
/// them in the same time.
const PAD_INK_FRAMES: u32 = 5;

/// A frame of the pad's screen, at the 60 Hz the test below gives it.
const PAD_FRAME: Duration = Duration::from_nanos(1_000_000_000 / 60);

/// How fast the pad's GPU is first taken to lay work (work a millisecond, as the canvas counts
/// it), and how many frames the pad drawn again is then made to take: the rate is set from how
/// many it took at the first, so that the pad half drawn and a stroke waiting show for a while,
/// as on a tablet.
const PAD_RATE_FIRST: f64 = 5000.0;
const PAD_FRAMES: f64 = 40.0;

/// How many pixels of the picture `pad` shows are inked (not as its corner is) in each of
/// [`PAD_BANDS`]; none while it has no picture. What its last frame showed: nothing is laid here.
fn pad_ink(pad: &CanvasSession) -> Option<[usize; 5]> {
    let (pixels, w, h) = {
        let st = pad.shared.lock();
        (st.canvas.as_ref()?.read_composite(st.gpu.as_ref()?).ok()?, st.doc.width() as usize, st.doc.height() as f32)
    };
    let paper: [u8; 4] = pixels.get(..4)?.try_into().ok()?;
    let mut ink = [0; 5];
    for (row, line) in pixels.chunks_exact(w * 4).enumerate() {
        let at = row as f32 / h;
        let Some(band) = PAD_BANDS.iter().position(|c| (at - c).abs() < 0.08) else { continue };
        ink[band] +=
            line.as_chunks::<4>().0.iter().filter(|p| p.iter().zip(paper).any(|(a, b)| a.abs_diff(b) > 16)).count();
    }
    Some(ink)
}

/// Both of `pad`'s canvases (its own, and its second picture's if it has one) pace their work as
/// on a tablet's GPU on OpenGL ES that lays `rate` work a millisecond.
fn pad_paced(pad: &CanvasSession, rate: f64) {
    fn pace(canvas: &mut procraft_gpu::Canvas, rate: f64) {
        canvas.pace_as_on_gl(true);
        canvas.set_in_place_rate(Some(rate));
        canvas.set_dry_paced(true, Some(rate));
    }
    if let Some(canvas) = pad.shared.lock().canvas.as_mut() {
        pace(canvas, rate);
    }
    if let Some(twin) = pad.shared.pad_sync.lock().unwrap().twin.as_mut().and_then(|kept| kept.twin_mut()) {
        pace(&mut twin.canvas, rate);
    }
}

/// Whether `pad` has been drawn again: no redraw under way, and nothing left for its frames to lay.
fn pad_drawn(pad: &CanvasSession) -> bool {
    if pad.pad_syncing() {
        return false;
    }
    let st = pad.shared.lock();
    !st.needs_frame && st.canvas.as_ref().is_none_or(|c| !c.lays_over_frames() && !c.busy())
}

/// Waits until `pad` has been drawn again and its frames have stopped (its render loop running).
fn pad_await_drawn(pad: &CanvasSession, what: &str) {
    let since = Instant::now();
    while !pad_drawn(pad) {
        if since.elapsed() >= Duration::from_secs(120) {
            let syncing = pad.pad_syncing();
            let st = pad.shared.lock();
            let laying = st.canvas.as_ref().map(|c| (c.lays_over_frames(), c.busy()));
            panic!(
                "the pad is never drawn again {what}: still being drawn again {syncing}, a frame owed {}, its canvas \
                 laying over frames and busy {laying:?}",
                st.needs_frame
            );
        }
        std::thread::sleep(Duration::from_millis(5));
    }
    crate::tests::settled(pad);
}

/// A stroke across `pad` (`w` × `h`) in the band `band` of [`PAD_BANDS`], watched: the longest
/// any of its calls waited, and how many frames and how long after it began its first ink showed.
fn pad_stroke_watched(pad: &CanvasSession, w: f32, h: f32, band: usize) -> (Duration, u64, Duration) {
    let base = pad_ink(pad).map_or(0, |ink| ink[band]);
    let (began, frames) = (Instant::now(), pad.activity().frames);
    std::thread::scope(|scope| {
        let watcher = scope.spawn(move || {
            while began.elapsed() < Duration::from_secs(60) {
                if pad_ink(pad).is_some_and(|ink| ink[band] > base + 20) {
                    break;
                }
                std::thread::sleep(Duration::from_millis(1));
            }
            (pad.activity().frames - frames, began.elapsed())
        });
        let tried = pad_stroke(pad, w, h, PAD_BANDS[band]);
        let (frames, after) = watcher.join().unwrap();
        (tried, frames, after)
    })
}

/// What the drawing pad showed as settings changed (see the test below).
struct PadSeen {
    /// The least share of the ink it showed before that a kept stroke showed while the pad was
    /// drawn again, over this many looks at it; and the longest it took to be drawn again.
    least: f64,
    looks: u32,
    slowest: Duration,
    /// A stroke begun 50 ms after a change: whether the pad was still being drawn again then,
    /// the longest any of its calls waited, how many frames and how long after it began its first
    /// ink showed, how many strokes the pad kept and how many points of the last, and how many
    /// pixels of it show in the end.
    under_way: bool,
    tried: Duration,
    ink_frames: u64,
    ink_after: Duration,
    kept: Option<(usize, usize)>,
    shows: usize,
}

impl PadSeen {
    fn told(&self) -> String {
        format!(
            "a stroke showed {:.0}% of its ink at least while the pad was drawn again ({} looks, drawn again within \
             {:.0} ms); a stroke begun 50 ms after a change (the pad still being drawn again: {}) waited {:.0} ms at \
             most, its first ink shown after {} frames ({:.0} ms), kept {:?}, {} pixels of it shown",
            self.least * 100.0,
            self.looks,
            ms(self.slowest),
            self.under_way,
            ms(self.tried),
            self.ink_frames,
            ms(self.ink_after),
            self.kept,
            self.shows
        )
    }
}

/// #530: strokes of a wet dual brush on the studio's drawing pad, its work paced as on a tablet's
/// GPU (so that the pad drawn again takes [`PAD_FRAMES`] frames or so), its render loop drawing
/// as the app's. A setting changed, the pad drawn again as the app asks: no frame shows any of
/// its strokes with less than [`PAD_SHOWN_LEAST`] of the ink it showed before (the pad showed
/// empty, then its strokes as far as each frame had laid them, for as long as that took). And a
/// stroke begun while it is drawn again shows its first ink no later than [`PAD_INK_FRAMES`] of
/// the screen's frames after one begun on the pad at rest does (it waited for all the strokes
/// queued before it), no
/// call of it waits past [`PAD_WAIT_MOST`], every point of it is kept, and it shows once the pad
/// is drawn again. The pad then shows what its strokes drawn again in place make, to the pixel
/// but for a few. All of it is first seen to go wrong with the pad drawn again in place, as it
/// was: else the test would not see the fault. Printed: what each way showed.
#[test]
fn a_studio_setting_changed_never_shows_the_pad_half_drawn_and_a_stroke_begun_then_is_laid_at_once() {
    let Ok(gpu) = Gpu::headless() else { return eprintln!("skipped: no GPU") };
    let s = CanvasSession::new(256, 256);
    s.use_gpu(gpu.clone());
    s.show_in(256, 256);
    let Some((set, index)) = named(&s, "Shorewalker") else { return eprintln!("skipped: the stock brushes changed") };
    assert!(s.select_brush(set, index));
    s.studio_begin();
    let (pw, ph) = (600u32, 660u32);
    let (w, h) = (pw as f32, ph as f32);
    let pad = CanvasSession::new(pw, ph);
    pad.use_gpu(gpu.clone());
    pad.show_in(pw, ph);
    pad.set_refresh_rate(60.0);
    pad.keep_strokes();
    let sync = || Arc::clone(&pad).sync_pad(Arc::clone(&s), 0.0, 0.0, 0.0);
    let in_place = |on: bool| pad.shared.pad_sync.lock().unwrap().in_place = on;
    let nudge = |key: &str| {
        let was = s.studio_settings(vec![key.to_owned()])[0];
        s.set_studio_setting(key.to_owned(), if was > 0.5 { was - 0.03 } else { was + 0.03 });
    };
    // drawn from the first as the app's pad is (until a frame is, it owes one)
    let running = run_loop(&pad, READY);
    sync();
    pad_await_drawn(&pad, "as it opens");
    for y in &PAD_BANDS[..2] {
        pad_stroke(&pad, w, h, *y);
    }
    pad_await_drawn(&pad, "after its first strokes");
    // drawn again once on its second picture, so that it has one to pace
    sync();
    pad_await_drawn(&pad, "on its second picture");
    assert!(pad.shared.pad_sync.lock().unwrap().twin.is_some(), "the pad has a second picture");
    // how many frames it takes drawn again in place at the first rate, and the rate from that
    pad_paced(&pad, PAD_RATE_FIRST);
    in_place(true);
    nudge("spacing");
    let frames = pad.activity().frames;
    sync();
    pad_await_drawn(&pad, "at the first rate");
    let took = (pad.activity().frames - frames).max(1);
    let rate = PAD_RATE_FIRST * took as f64 / PAD_FRAMES;
    pad_paced(&pad, rate);
    // a stroke on the pad at rest
    let (_, idle_frames, idle_after) = pad_stroke_watched(&pad, w, h, 2);
    pad_await_drawn(&pad, "after a stroke at rest");
    let seen = |beside: bool, band: usize| {
        in_place(!beside);
        if beside {
            // (its second picture is made again once the pad was drawn again in place: paced too)
            sync();
            pad_await_drawn(&pad, "on a second picture made again");
            pad_paced(&pad, rate);
        }
        let (mut least, mut looks, mut slowest) = (f64::MAX, 0u32, Duration::ZERO);
        for key in ["spacing", "grain_scale"] {
            let before = pad_ink(&pad).expect("the pad's picture");
            assert!(
                before[..band].iter().all(|&ink| ink > 500),
                "the pad's strokes show before {key} changes: {before:?}"
            );
            nudge(key);
            let changed = Instant::now();
            sync();
            while !pad_drawn(&pad) {
                assert!(changed.elapsed() < Duration::from_secs(120), "the pad is never drawn again after {key}");
                let ink = pad_ink(&pad).expect("the pad's picture");
                for (now, was) in ink.iter().zip(before).take(band) {
                    least = least.min(*now as f64 / was as f64);
                }
                looks += 1;
                std::thread::sleep(Duration::from_millis(2));
            }
            slowest = slowest.max(changed.elapsed());
            crate::tests::settled(&pad);
        }
        // a stroke begun while the pad is drawn again
        nudge("spacing");
        sync();
        std::thread::sleep(Duration::from_millis(50));
        let under_way = !pad_drawn(&pad);
        let (tried, ink_frames, ink_after) = pad_stroke_watched(&pad, w, h, band);
        pad_await_drawn(&pad, "after a stroke begun meanwhile");
        let kept =
            pad.shared.lock().pad_strokes.as_ref().map(|kept| (kept.len(), kept.last().map_or(0, |k| k.1.len())));
        let shows = pad_ink(&pad).map_or(0, |ink| ink[band]);
        PadSeen { least, looks, slowest, under_way, tried, ink_frames, ink_after, kept, shows }
    };
    let (was, now) = (seen(false, 3), seen(true, 4));
    // what the pad ends on, its strokes' chances as they fall the same both times
    let picture = || {
        let st = pad.shared.lock();
        st.canvas.as_ref().and_then(|c| c.read_composite(st.gpu.as_ref()?).ok()).expect("the pad's picture")
    };
    pad.shared.lock().strokes = 7000;
    sync();
    pad_await_drawn(&pad, "on its second picture at the end");
    let beside = picture();
    pad.shared.lock().strokes = 7000;
    pad.replay_strokes();
    pad_await_drawn(&pad, "in place at the end");
    let again = picture();
    drop(running);
    let differ = beside
        .as_chunks::<4>()
        .0
        .iter()
        .zip(again.as_chunks::<4>().0)
        .filter(|(a, b)| a.iter().zip(b.iter()).any(|(x, y)| x.abs_diff(*y) > 16))
        .count();
    println!(
        "the pad drawn again in place took {took} frames at the first rate (then paced at {rate:.0}); a stroke on it at \
         rest showed its first ink after {idle_frames} frames ({:.0} ms)\n in place: {}\n on its second picture: {}\n \
         {differ} of {} pixels differ between the two at the end",
        ms(idle_after),
        was.told(),
        now.told(),
        beside.len() / 4
    );
    // the fault shows where the pad is drawn again in place
    assert!(was.under_way && now.under_way, "the pad was still being drawn again as each stroke began");
    assert!(
        was.least < PAD_SHOWN_LEAST,
        "in place the pad showed {:.0}% of a stroke's ink at least",
        was.least * 100.0
    );
    // a stroke begun meanwhile waits behind the redraw on a tablet's GPU (22-162 ms in place against about 2 ms on its
    // second picture, measured on an Adreno 750), but this machine's pacing doesn't queue it: told above, not held to
    // and not on its second picture
    assert!(now.looks >= 12, "the pad was looked at while drawn again: {} looks", now.looks);
    assert!(
        now.least >= PAD_SHOWN_LEAST,
        "the pad showed {:.0}% of a stroke's ink while drawn again",
        now.least * 100.0
    );
    assert!(
        now.ink_after <= idle_after + PAD_FRAME * PAD_INK_FRAMES,
        "the stroke's first ink took {:.0} ms ({:.0} ms on the pad at rest)",
        ms(now.ink_after),
        ms(idle_after)
    );
    assert!(now.tried <= PAD_WAIT_MOST, "a stroke on the pad waited {:?}", now.tried);
    assert_eq!(now.kept, Some((5, 121)), "every stroke and every point of the last kept");
    assert!(now.shows > 200, "the stroke shows: {} pixels", now.shows);
    assert!(differ * 200 <= beside.len() / 4, "{differ} pixels differ from the pad drawn again in place");
    assert_eq!(gpu.errors(), 0);
    s.studio_end(false);
}
