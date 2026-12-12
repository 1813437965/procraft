//! Strokes drawn here, laid on a little canvas of our own, against numbers measured on strokes the
//! other app drew: a 30 px hard pen, black, swiped across at a steady speed with a sample a frame
//! (60 a second), as the captures were made. Widths are ink-weighted (the ink summed down each
//! column), as shares of the stroke's middle; times from the ink's start or to its end.

use std::rc::Rc;

use crate::brush::{Brush, load};
use crate::engine::{ASKS, Begin, Dab, MOVES_PAINT, OWN_COLOUR, Sample, Stroke, VIEW_SCALE, speed_share};
use crate::format::tests::{FRESH_A, FRESH_B, chunk};

fn brush(kind: u16, set: &[(&str, f32)], a: u32, b: u32) -> Rc<Brush> {
    let mut ibis = crate::format::Ibis::read(140100, chunk(kind, "", &[], a, b)).unwrap();
    for &(k, v) in set {
        assert!(ibis.set(k, v), "{k}");
    }
    Rc::new(load(&crate::brush::data_of(&ibis, &[None, None, None])).unwrap())
}

/// A swipe from x 100 to `100 + length` at `speed` canvas pixels a second, a sample every 1/60 s:
/// its dabs, handed over four samples at a time, told what lies under them by `under`.
fn swipe(b: &Rc<Brush>, length: f32, speed: f32, mut under: impl FnMut(&[Dab]) -> Vec<[f32; 4]>) -> Vec<Dab> {
    let mut s = Stroke::new(Rc::clone(b), Begin { colour: [0.0; 3], diameter: 30.0, seed: 7 });
    let ms = length / speed * 1000.0;
    let n = (ms / (1000.0 / 60.0)).ceil() as usize;
    let samples: Vec<Sample> = (0..=n)
        .map(|k| {
            let t = (k as f32 * 1000.0 / 60.0).min(ms);
            Sample { x: 100.0 + speed * t / 1000.0, y: 50.0, pressure: 1.0, ms: f64::from(t) }
        })
        .collect();
    let mut dabs = Vec::new();
    for batch in samples.chunks(4) {
        s.add(batch);
        let laid = std::mem::take(&mut s.out);
        let told = under(&laid);
        s.told(&told);
        dabs.extend(laid);
    }
    s.finish();
    dabs.extend(std::mem::take(&mut s.out));
    dabs
}

/// The ink each column of a canvas 100 high holds under `dabs`, each a hard disc laid towards its
/// opacity (never past the strongest), from x 0 to `width`.
fn columns(dabs: &[Dab], width: usize) -> Vec<f32> {
    let mut ink = vec![0.0_f32; width * 100];
    for d in dabs.iter().filter(|d| d.flags & ASKS == 0) {
        let r = d.diameter / 2.0;
        for y in (d.y - r - 1.0).max(0.0) as usize..((d.y + r + 2.0) as usize).min(100) {
            for x in (d.x - r - 1.0).max(0.0) as usize..((d.x + r + 2.0) as usize).min(width) {
                let dist = ((x as f32 + 0.5 - d.x).powi(2) + (y as f32 + 0.5 - d.y).powi(2)).sqrt();
                let cover = (r - dist + 0.5).clamp(0.0, 1.0) * d.opacity;
                let v = &mut ink[y * width + x];
                *v = v.max(cover);
            }
        }
    }
    (0..width).map(|x| (0..100).map(|y| ink[y * width + x]).sum()).collect()
}

/// A stroke's widths at `times` (ms) after its ink starts and before it ends, as shares of its
/// middle's: (start, end).
fn ramps(dabs: &[Dab], speed: f32, starts: &[f32], ends: &[f32]) -> (Vec<f32>, Vec<f32>, f32) {
    let cols = columns(dabs, 1800);
    let on: Vec<usize> = (0..cols.len()).filter(|&x| cols[x] > 0.3).collect();
    let (x0, x1) = (on[0], *on.last().unwrap());
    let mut mid: Vec<f32> = (x0 + 200..x1 - 200).map(|x| cols[x]).collect();
    mid.sort_by(f32::total_cmp);
    let full = mid[mid.len() / 2];
    let at = |x: f32| cols[(x.round() as usize).clamp(x0, x1)] / full;
    (
        starts.iter().map(|t| at(x0 as f32 + t * speed / 1000.0)).collect(),
        ends.iter().map(|t| at(x1 as f32 - t * speed / 1000.0)).collect(),
        full,
    )
}

fn close(got: &[f32], want: &[f32], tolerance: f32, what: &str) {
    let worst = got.iter().zip(want).map(|(g, w)| (g - w).abs()).fold(0.0, f32::max);
    println!("{what}: got {got:.2?}, captured {want:.2?}, worst {worst:.3}");
    assert!(worst <= tolerance, "{what}: worst {worst:.3} over {tolerance}");
}

/// The captured pen: start and end thickness 0, its spacing 22 %.
fn pen(set: &[(&str, f32)]) -> Rc<Brush> {
    let mut all = vec![("start_thickness", 0.0), ("end_thickness", 0.0)];
    all.extend_from_slice(set);
    brush(0, &all, FRESH_A, FRESH_B)
}

const TIMES: [f32; 9] = [0.0, 12.0, 24.0, 36.0, 48.0, 60.0, 72.0, 84.0, 96.0];
const END_TIMES: [f32; 9] = [0.0, 6.0, 12.0, 18.0, 24.0, 30.0, 36.0, 42.0, 48.0];

#[test]
fn the_ends_thin_over_the_captured_times_at_any_speed() {
    // st01: 853 and 3200 canvas pixels a second, durations 100 %
    let captured = [
        (
            853.0,
            [0.06, 0.27, 0.47, 0.62, 0.76, 0.86, 0.93, 0.98, 1.0],
            [0.09, 0.33, 0.51, 0.67, 0.79, 0.87, 0.92, 0.98, 1.0],
        ),
        (
            3200.0,
            [0.02, 0.25, 0.45, 0.61, 0.75, 0.84, 0.92, 0.97, 1.0],
            [0.03, 0.35, 0.57, 0.75, 0.88, 0.97, 1.0, 1.0, 1.0],
        ),
    ];
    for (speed, start, end) in captured {
        let ends = if speed > 1000.0 { [0.0, 8.0, 16.0, 24.0, 32.0, 40.0, 48.0, 56.0, 64.0] } else { END_TIMES };
        let (s, e, full) = ramps(&swipe(&pen(&[]), 1280.0, speed, |_| Vec::new()), speed, &TIMES, &ends);
        assert!((full - 30.0).abs() < 2.5, "a 30 px pen's middle: {full}");
        close(&s, &start, 0.1, &format!("start at {speed} px/s"));
        close(&e, &end, 0.12, &format!("end at {speed} px/s"));
    }
}

#[test]
fn the_ramps_reach_ninety_percent_when_the_captures_did() {
    // the start at 90 % after about 68 ms, the end about 34 ms before the pen lifts (100 %); a
    // start of 298 % and an end of 45 % in proportion
    for (start, end, want_start, want_end) in [(1.0, 1.0, 68.0, 34.0), (2.98, 0.45, 203.0, 15.0)] {
        let b = pen(&[("start_duration", start), ("end_duration", end)]);
        for speed in [853.0, 3200.0] {
            let dabs = swipe(&b, 1600.0, speed, |_| Vec::new());
            let first = dabs[0].x;
            let last = dabs.last().unwrap().x;
            // the brush's whole thickness (at 3200 px/s a start of 298 % takes most of the stroke)
            let full = dabs.iter().map(|d| d.diameter).fold(0.0, f32::max);
            // where the thickness crosses 90 %, between the two dabs either side of it: the pen steps
            // 6.6 px (8 ms at 853 px/s), so the nearest whole dab can be most of a step off, and where
            // the steps fall shifts with how the thin start was spaced
            let level = 0.9 * full;
            let crossing =
                |w: &[Dab]| w[0].x + (w[1].x - w[0].x) * (level - w[0].diameter) / (w[1].diameter - w[0].diameter);
            let t_start = dabs
                .windows(2)
                .find(|w| w[0].diameter < level && w[1].diameter >= level)
                .map(|w| (crossing(w) - first) / speed * 1000.0);
            let t_end = dabs
                .windows(2)
                .rev()
                .find(|w| w[0].diameter >= level && w[1].diameter < level)
                .map(|w| (last - crossing(w)) / speed * 1000.0);
            let (t_start, t_end) = (t_start.unwrap(), t_end.unwrap());
            println!("durations {start}/{end} at {speed}: 90 % after {t_start:.0} ms, before the end {t_end:.0} ms");
            assert!((t_start - want_start).abs() <= want_start * 0.12 + 4.0, "{t_start}");
            assert!((t_end - want_end).abs() <= want_end * 0.15 + 4.0, "{t_end}");
        }
    }
    // st04's slow stroke, start 298 % and end 45 %
    let b = pen(&[("start_duration", 2.98), ("end_duration", 0.45)]);
    let (s, e, _) =
        ramps(&swipe(&b, 1280.0, 853.0, |_| Vec::new()), 853.0, &[60.0, 120.0], &[6.0, 9.0, 12.0, 15.0, 18.0]);
    close(&s, &[0.39, 0.66], 0.08, "st04 start");
    close(&e, &[0.60, 0.71, 0.81, 0.90, 0.95], 0.15, "st04 end");
}

#[test]
fn above_a_hundred_percent_the_ends_swell() {
    // st02: start and end thickness 200 %: the ends twice the middle, easing to it
    let b = pen(&[("start_thickness", 2.0), ("end_thickness", 2.0)]);
    let dabs = swipe(&b, 1280.0, 853.0, |_| Vec::new());
    let full = dabs[dabs.len() / 2].diameter;
    let (first, last) = (dabs[0].diameter / full, dabs.last().unwrap().diameter / full);
    println!("swollen ends: the first dab {first:.3}, the last {last:.3} of the middle's");
    assert!((first - 2.0).abs() < 0.05 && (last - 2.0).abs() < 0.05);
    let cols = columns(&dabs, 1800);
    let widest = cols.iter().copied().fold(0.0, f32::max);
    println!("swollen ends: widest {:.1} against the middle {:.1}", widest, cols[800]);
    assert!((widest / cols[800] - 2.0).abs() < 0.1);
}

#[test]
fn speed_takes_opacity_away_as_the_captures_show() {
    // st05: speed on opacity -104 %: whole at 1280 and slower, about 87 % at 2133. The app counts
    // speed on the screen from 500 to 2500 dp a second (here 1600 to 8000 canvas px a second): at
    // 5120 1 - 1.04 x 0.55 = 43 % (the capture's swipe, its samples' times noisy, looked gone), at
    // 8000 gone
    let b = pen(&[("start_thickness", 0.99), ("end_thickness", 0.99), ("speed_opacity", -1.04)]);
    for (speed, least, most) in [
        (427.0, 0.99, 1.0),
        (800.0, 0.99, 1.0),
        (1280.0, 0.99, 1.0),
        (2133.0, 0.8, 0.94),
        (5120.0, 0.38, 0.48),
        (8000.0, 0.0, 0.03),
    ] {
        let dabs = swipe(&b, 1280.0, speed, |_| Vec::new());
        let middle: Vec<f32> = dabs.iter().filter(|d| (500.0..900.0).contains(&d.x)).map(|d| d.opacity).collect();
        let mean = if middle.is_empty() { 0.0 } else { middle.iter().sum::<f32>() / middle.len() as f32 };
        println!("{speed} px/s: opacity {mean:.3}");
        assert!((least..=most).contains(&mean), "{speed}: {mean}");
    }
    assert_eq!(speed_share(1280.0 * VIEW_SCALE), 0.0);
    assert_eq!(speed_share(8000.0 * VIEW_SCALE), 1.0);
}

/// A stroke's dabs from `samples` (x, ms) along y 50, a brush `diameter` across.
fn stroke_of(b: &Rc<Brush>, diameter: f32, samples: &[(f32, f32)]) -> Vec<Dab> {
    let mut s = Stroke::new(Rc::clone(b), Begin { colour: [0.0; 3], diameter, seed: 7 });
    let samples: Vec<Sample> =
        samples.iter().map(|&(x, t)| Sample { x, y: 50.0, pressure: 1.0, ms: f64::from(t) }).collect();
    s.add(&samples);
    s.finish();
    std::mem::take(&mut s.out)
}

#[test]
fn speed_changes_by_at_most_24000_dp_a_second_each_second() {
    // 1000 canvas px a second (whole at -104 %), then at once 8000 (gone): the app's speed heads for
    // the new one by at most 24000 dp/s per second, 400 a sample, so the dabs fade over about five
    // samples, not at once: each sample takes 1.04 x 400 / 2000 = 0.208 off (speed tells from 500
    // to 2500 dp/s). Measured over the last 50 ms instead, they fell 0.34, then 0.64, gone in two
    let b = pen(&[("start_thickness", 0.99), ("end_thickness", 0.99), ("speed_opacity", -1.04)]);
    let frame = 1000.0 / 60.0;
    let mut samples: Vec<(f32, f32)> = (0..=20).map(|k| (100.0 + 1000.0 * k as f32 / 60.0, k as f32 * frame)).collect();
    let (x0, t0) = *samples.last().unwrap();
    samples.extend((1..=20).map(|k| (x0 + 8000.0 * k as f32 / 60.0, t0 + k as f32 * frame)));
    let dabs = stroke_of(&b, 30.0, &samples);
    let at = |x: f32| dabs.iter().min_by(|a, b| (a.x - x).abs().total_cmp(&(b.x - x).abs())).unwrap().opacity;
    let fast = 8000.0 / 60.0;
    let into: Vec<f32> = (0..7).map(|k| at(x0 + fast * k as f32)).collect();
    println!("samples into the fast part: opacity {into:.3?}");
    assert!(into[0] > 0.8, "{into:?}");
    for w in into[..5].windows(2) {
        assert!((w[0] - w[1] - 0.208).abs() < 0.015, "a sample's step {} in {into:?}", w[0] - w[1]);
    }
    assert!(into[6] < 0.03, "{into:?}");
}

#[test]
fn opacity_fades_in_evenly_over_the_start() {
    // start opacity 1 %, start duration 100 % (100 ms): half way in, 1 % + 99 % x 0.5
    let b = pen(&[("start_thickness", 1.0), ("end_thickness", 1.0), ("start_opacity", 0.01)]);
    let dabs = swipe(&b, 1280.0, 1280.0, |_| Vec::new());
    let at = |x: f32| dabs.iter().min_by(|a, b| (a.x - x).abs().total_cmp(&(b.x - x).abs())).unwrap();
    let half = at(100.0 + 1280.0 * 0.05);
    let t = (half.x - 100.0) / 1280.0 * 1000.0;
    let want = 0.01 + 0.99 * t / 100.0;
    assert!((half.opacity - want).abs() < 0.03, "at {t} ms: {} not {want}", half.opacity);
    assert!(at(100.0 + 1280.0 * 0.15).opacity > 0.99);
}

#[test]
fn spacing_counts_a_dab_as_at_most_30_px_across() {
    // max spacing for 30 px (on in a fresh copy): a 100 px brush at spacing 22 % steps 6.6 px, not 22
    let set = [("start_thickness", 1.0), ("end_thickness", 1.0), ("spacing", 0.22)];
    let samples: Vec<(f32, f32)> =
        (0..=30).map(|k| (100.0 + 640.0 * k as f32 / 60.0, k as f32 * 1000.0 / 60.0)).collect();
    let steps = |a: u32| {
        let dabs = stroke_of(&brush(0, &set, a, FRESH_B), 100.0, &samples);
        let xs: Vec<f32> = dabs.iter().map(|d| d.x).filter(|x| (200.0..350.0).contains(x)).collect();
        xs.windows(2).map(|w| w[1] - w[0]).collect::<Vec<f32>>()
    };
    let on = steps(FRESH_A);
    assert!(!on.is_empty() && on.iter().all(|s| (s - 6.6).abs() < 0.1), "{on:?}");
    // with the switch off, 22 % of the full 100 px
    let off = steps(FRESH_A & !crate::format::switch::SPACING_UPPER_LIMIT);
    assert!(!off.is_empty() && off.iter().all(|s| (s - 22.0).abs() < 0.1), "{off:?}");
}

#[test]
fn spacing_counts_a_thin_dab_as_at_least_3_px_across() {
    // spacing for less than 3 px (on in a fresh copy): a 1 px brush at spacing 50 % steps 1.5 px
    let set = [("start_thickness", 1.0), ("end_thickness", 1.0), ("spacing", 0.5)];
    let samples: Vec<(f32, f32)> =
        (0..=30).map(|k| (100.0 + 640.0 * k as f32 / 60.0, k as f32 * 1000.0 / 60.0)).collect();
    let dabs = stroke_of(&brush(0, &set, FRESH_A, FRESH_B), 1.0, &samples);
    let xs: Vec<f32> = dabs.iter().map(|d| d.x).filter(|x| (200.0..250.0).contains(x)).collect();
    let steps: Vec<f32> = xs.windows(2).map(|w| w[1] - w[0]).collect();
    assert!(!steps.is_empty() && steps.iter().all(|s| (s - 1.5).abs() < 0.05), "{steps:?}");
}

#[test]
fn a_double_brush_lays_its_body_over_an_outline_twice_as_wide() {
    // st07: the body the brush's colour (white) at the thickness, the outline the current colour
    // (black) half the thickness on each side
    let b = brush(2, &[("start_thickness", 1.0), ("end_thickness", 1.0)], FRESH_A, FRESH_B);
    let dabs = swipe(&b, 1280.0, 1280.0, |_| Vec::new());
    let (outline, body): (Vec<&Dab>, Vec<&Dab>) = dabs.iter().partition(|d| d.colour == [0.0; 3]);
    assert!(!outline.is_empty() && !body.is_empty());
    assert!(body.iter().all(|d| d.colour == [1.0; 3] && d.flags & OWN_COLOUR != 0));
    let (o, d) = (outline[outline.len() / 2].diameter, body[body.len() / 2].diameter);
    assert!((o / d - 2.0).abs() < 1e-3 && (d - 30.0).abs() < 0.5, "{o} {d}");
    // every body is laid after every outline that reaches it: none covered
    for (k, d) in dabs.iter().enumerate().filter(|(_, d)| d.colour == [1.0; 3]) {
        let covered = dabs[k + 1..].iter().any(|o| {
            o.colour == [0.0; 3] && ((o.x - d.x).powi(2) + (o.y - d.y).powi(2)).sqrt() < (o.diameter + d.diameter) / 2.0
        });
        assert!(!covered, "a body at {} covered", d.x);
    }
}

#[test]
fn scattered_particles_stay_within_the_strokes_width() {
    // st06: scatter, particles 5 % of the thickness, 5 a dab
    let b = brush(
        0,
        &[("start_thickness", 1.0), ("end_thickness", 1.0)],
        FRESH_A | crate::format::switch::SCATTER,
        FRESH_B,
    );
    let dabs = swipe(&b, 600.0, 853.0, |_| Vec::new());
    assert!(dabs.iter().all(|d| (d.diameter - 1.5).abs() < 1e-3 && (d.y - 50.0).abs() <= 15.0));
    let places = (600.0 / (30.0 * 0.22_f32)).round() as usize;
    assert!((dabs.len() as f32 / (5 * places) as f32 - 1.0).abs() < 0.1, "{} particles", dabs.len());
}

/// What a canvas of premultiplied colours over white shows at a pixel, 0..255 grey.
fn shown(c: [f32; 4]) -> f32 {
    255.0 * (c[0] + 1.0 - c[3])
}

/// A Watercolor stroke across a column of black (or none), laid as the app lays a dab that lays its
/// colour in place: what is there moved towards the dab's colour at its opacity, by its strength. What
/// it shows over the black and on white.
fn water(mix: f32, wet: f32, drag: f32, black: bool) -> (f32, f32) {
    let b = brush(
        1,
        &[("colour_mix", mix), ("wetness", wet), ("dragging", drag), ("start_thickness", 1.0), ("end_thickness", 1.0)],
        FRESH_A,
        FRESH_B,
    );
    let w = 1400;
    let mut canvas = vec![[0.0_f32; 4]; w * 100];
    if black {
        for y in 0..100 {
            for x in 600..640 {
                canvas[y * w + x] = [0.0, 0.0, 0.0, 1.0];
            }
        }
    }
    let canvas = std::cell::RefCell::new(canvas);
    swipe(&b, 1000.0, 1000.0, |dabs| {
        let mut told = Vec::new();
        let mut c = canvas.borrow_mut();
        for d in dabs {
            let r = d.diameter / 2.0;
            let (mut sum, mut n) = ([0.0_f32; 4], 0.0);
            for y in (d.y - r).max(0.0) as usize..((d.y + r) as usize + 1).min(100) {
                for x in (d.x - r).max(0.0) as usize..((d.x + r) as usize + 1).min(w) {
                    let dist = ((x as f32 + 0.5 - d.x).powi(2) + (y as f32 + 0.5 - d.y).powi(2)).sqrt();
                    if dist > r {
                        continue;
                    }
                    let px = &mut c[y * w + x];
                    if d.flags & ASKS != 0 {
                        let weight = 1.0 - (dist / r).powi(2);
                        (0..4).for_each(|k| sum[k] += px[k] * weight);
                        n += weight;
                    } else if d.flags & MOVES_PAINT != 0 {
                        let to = [d.colour[0] * d.alpha, d.colour[1] * d.alpha, d.colour[2] * d.alpha, d.alpha];
                        (0..4).for_each(|k| px[k] += (to[k] - px[k]) * d.opacity);
                    }
                }
            }
            if d.flags & ASKS != 0 {
                told.push(if n > 0.0 { sum.map(|s| s / n) } else { [0.0; 4] });
            }
        }
        told
    });
    let c = canvas.borrow();
    (shown(c[50 * w + 620]), shown(c[50 * w + 900]))
}

#[test]
fn watercolor_mixes_dilutes_and_drags_as_the_captures_show() {
    // st08: mix, wetness and dragging 50 %: grey about 32 on white
    let (_, white) = water(0.5, 0.5, 0.5, false);
    println!("50/50/50 on white: {white:.0}");
    assert!((white - 32.0).abs() <= 12.0, "{white}");
    // st10: mix 50, wetness 0, dragging 100: black
    let (_, white) = water(0.5, 0.0, 1.0, false);
    println!("50/0/100 on white: {white:.0}");
    assert!(white <= 12.0, "{white}");
    // st09: all 100: nothing on white, and over black a gap (what it carries from the start, clear)
    let (over, white) = water(1.0, 1.0, 1.0, true);
    println!("100/100/100: on white {white:.0}, over black {over:.0}");
    assert!(white >= 250.0 && over >= 230.0, "{white} {over}");
    // st11: mix 0, wetness 100, dragging 0: nothing on white, black washed to about 200
    let (over, white) = water(0.0, 1.0, 0.0, true);
    println!("0/100/0: on white {white:.0}, over black {over:.0}");
    assert!(white >= 250.0 && (150.0..=235.0).contains(&over), "{white} {over}");
}

#[test]
fn pressure_curves_are_smooth_through_their_points() {
    // a curve bent through (0.5, 0.7): at its point, and between, smooth and rising
    let c = [(0.0, 0.0), (0.5, 0.7), (1.0, 1.0)];
    assert!((crate::engine::curve_at(&c, 0.5) - 0.7).abs() < 1e-6);
    let mut last = 0.0;
    for k in 1..=100 {
        let v = crate::engine::curve_at(&c, k as f32 / 100.0);
        assert!(v >= last && v <= 1.0);
        last = v;
    }
    // with the thickness's curve switched on, pressure follows it
    let b = brush(0, &[("start_thickness", 1.0), ("end_thickness", 1.0)], FRESH_A, FRESH_B | (1 << 10));
    assert!(b.ibis.curve(0).is_some() && b.ibis.curve(1).is_none());
}

/// A stroke at `diameter` canvas pixels along `points` (x, y), a sample every 1/60 s at full
/// pressure: its dabs.
fn drawn(b: &Rc<Brush>, diameter: f32, points: &[(f32, f32)]) -> Vec<Dab> {
    let mut s = Stroke::new(Rc::clone(b), Begin { colour: [0.0; 3], diameter, seed: 7 });
    let samples: Vec<Sample> = points
        .iter()
        .enumerate()
        .map(|(k, &(x, y))| Sample { x, y, pressure: 1.0, ms: k as f64 * 1000.0 / 60.0 })
        .collect();
    s.add(&samples);
    s.finish();
    std::mem::take(&mut s.out)
}

/// The pixels `dabs` lay on a `w` × `h` canvas, as the app reads them from their words: each pixel
/// takes the share of it a dab's tip covers (a round across its angle, squashed across it), all or
/// nothing past the dab's threshold (word 16: over 1 - threshold paints fully, the rest, with word
/// 17 at 0, not at all), times its opacity; the strongest dab kept.
fn laid(dabs: &[Dab], w: usize, h: usize) -> Vec<f32> {
    const N: usize = 8;
    let mut px = vec![0.0_f32; w * h];
    for d in dabs.iter().filter(|d| d.flags & ASKS == 0) {
        let mut bytes = Vec::new();
        d.write(&mut bytes);
        let word = |i: usize| f32::from_le_bytes(bytes[i * 4..i * 4 + 4].try_into().unwrap());
        let (x0, y0, r, angle, ratio, opacity, threshold) =
            (word(0), word(1), word(2) / 2.0, word(3), word(4), word(5), word(16));
        let (c, s) = (angle.cos(), angle.sin());
        for y in (y0 - r - 1.0).max(0.0) as usize..((y0 + r + 2.0) as usize).min(h) {
            for x in (x0 - r - 1.0).max(0.0) as usize..((x0 + r + 2.0) as usize).min(w) {
                let mut inside = 0;
                for k in 0..N * N {
                    let dx = x as f32 + ((k % N) as f32 + 0.5) / N as f32 - x0;
                    let dy = y as f32 + ((k / N) as f32 + 0.5) / N as f32 - y0;
                    let (u, v) = ((dx * c + dy * s) / r, (-dx * s + dy * c) / (r * ratio));
                    inside += usize::from(u * u + v * v <= 1.0);
                }
                let mut cover = inside as f32 / (N * N) as f32;
                if threshold > 0.0 {
                    cover = if cover > 1.0 - threshold { 1.0 } else { 0.0 };
                }
                let p = &mut px[y * w + x];
                *p = p.max(cover * opacity);
            }
        }
    }
    px
}

/// Pixels neither clear nor fully painted: a soft edge's.
fn soft_pixels(px: &[f32]) -> usize {
    px.iter().filter(|&&v| v > 0.02 && v < 0.98).count()
}

/// A fresh copy with anti-aliasing off (its other switches as they are), its ends not thinned.
fn aliased(set: &[(&str, f32)]) -> Rc<Brush> {
    let mut all = vec![("start_thickness", 1.0), ("end_thickness", 1.0)];
    all.extend_from_slice(set);
    brush(0, &all, FRESH_A & !crate::format::switch::ANTI_ALIASING, FRESH_B)
}

/// The report's stroke at 45 px: a slow line across, and the ink down its middle column.
fn line_45(b: &Rc<Brush>) -> (Vec<f32>, f32) {
    let points: Vec<(f32, f32)> = (0..=60).map(|k| (40.0 + 5.0 * k as f32, 50.3)).collect();
    let px = laid(&drawn(b, 45.0, &points), 400, 100);
    let middle = (0..100).map(|y| px[y * 400 + 200]).sum();
    (px, middle)
}

/// A brush's thickness is its stroke's width (the slider's px a diameter, not a radius: a 30 px pen
/// measured 28 to 30 px across in the other app), with anti-aliasing on or off; with it off, a
/// stroke under a pixel thin still lays whole pixels, as the app raises the least thickness to 1 px.
#[test]
fn a_stroke_is_as_wide_as_its_thickness_and_never_under_a_pixel_without_anti_aliasing() {
    let smooth = brush(0, &[("start_thickness", 1.0), ("end_thickness", 1.0)], FRESH_A, FRESH_B);
    let (_, on) = line_45(&smooth);
    let (_, off) = line_45(&aliased(&[]));
    println!("45 px: {on:.2} px across with anti-aliasing, {off:.2} without");
    assert!((on - 45.0).abs() <= 1.0, "anti-aliased: {on}");
    assert!((off - 45.0).abs() <= 1.0 && off.fract() == 0.0, "aliased, whole pixels: {off}");
    // 0.4 px thin: nothing at all once made hard, unless it is a pixel at least
    let points: Vec<(f32, f32)> = (0..=40).map(|k| (40.0 + 5.0 * k as f32, 50.3)).collect();
    let px = laid(&drawn(&aliased(&[]), 0.4, &points), 400, 100);
    let painted = px.iter().filter(|&&v| v > 0.5).count();
    println!("0.4 px without anti-aliasing: {painted} pixels painted");
    assert!(painted >= 190, "a pixel-wide line across 200 px: {painted}");
}

/// With anti-aliasing off every pixel a stroke lays is painted fully or not at all (hard,
/// pixel-stepped edges, also on a slant and for a Double brush's outline and body); on, its edges
/// are soft.
#[test]
fn without_anti_aliasing_a_stroke_has_hard_pixel_edges() {
    let slant: Vec<(f32, f32)> = (0..=60).map(|k| (40.0 + 5.0 * k as f32, 20.0 + 1.1 * k as f32)).collect();
    let smooth = brush(0, &[("start_thickness", 1.0), ("end_thickness", 1.0)], FRESH_A, FRESH_B);
    let soft = soft_pixels(&laid(&drawn(&smooth, 21.0, &slant), 400, 100));
    let hard = soft_pixels(&laid(&drawn(&aliased(&[]), 21.0, &slant), 400, 100));
    let double = {
        let mut ibis = aliased(&[]).ibis.clone();
        ibis.set_kind(2);
        Rc::new(load(&crate::brush::data_of(&ibis, &[None, None, None])).unwrap())
    };
    let outlined = soft_pixels(&laid(&drawn(&double, 21.0, &slant), 400, 100));
    println!("soft pixels on a slant: {soft} anti-aliased, {hard} without, {outlined} Double without");
    assert!(soft > 200, "anti-aliased edges are soft: {soft}");
    assert_eq!((hard, outlined), (0, 0), "no soft pixel without anti-aliasing");
}

/// A tap of a brush squashed upright (aspect -60 %) without anti-aliasing lays a dot of whole
/// pixels: as tall as its thickness and as narrow as its aspect makes it, upright.
#[test]
fn a_tap_without_anti_aliasing_lays_a_dot_of_whole_pixels_its_aspect_shapes() {
    let b = aliased(&[("aspect", -0.6)]);
    let px = laid(&drawn(&b, 20.0, &[(50.3, 50.6)]), 100, 100);
    let rows: Vec<usize> = (0..100).filter(|&y| (0..100).any(|x| px[y * 100 + x] > 0.5)).collect();
    let cols: Vec<usize> = (0..100).filter(|&x| (0..100).any(|y| px[y * 100 + x] > 0.5)).collect();
    let (tall, wide) = (rows.len(), cols.len());
    println!("dot: {wide} x {tall} px, {} soft pixels", soft_pixels(&px));
    assert_eq!(soft_pixels(&px), 0, "whole pixels");
    assert!((19..=21).contains(&tall), "as tall as its thickness: {tall}");
    assert!((8..=10).contains(&wide), "as narrow as 1 - 0.95 x 60 % of it: {wide}");
}

/// Without anti-aliasing each dab sits on the pixel grid by its size: an odd one on a pixel's
/// middle, an even one on a pixel corner, its size whole pixels; not with dots or anti-aliasing. So
/// a 1 px line on a slant never drops a pixel (off the grid a 1 px round covers no pixel by half).
#[test]
fn without_anti_aliasing_dabs_sit_on_the_pixel_grid() {
    let slant: Vec<(f32, f32)> = (0..=60).map(|k| (40.3 + 5.0 * k as f32, 20.7 + 1.3 * k as f32)).collect();
    let on = |dabs: &[Dab], at: f32| dabs.iter().all(|d| d.x.fract() == at && d.y.fract() == at);
    for (size, at) in [(1.0, 0.5), (1.4, 0.5), (2.0, 0.0), (2.6, 0.5), (21.0, 0.5), (30.0, 0.0)] {
        let dabs = drawn(&aliased(&[]), size, &slant);
        assert!(dabs.len() > 30 && on(&dabs, at), "{size} px: on {at}");
        assert!(dabs.iter().all(|d| d.diameter.fract() == 0.0), "{size} px: whole pixels");
    }
    let dotted = drawn(&aliased(&[("dot", 0.5)]), 1.0, &slant);
    let smooth = drawn(&brush(0, &[], FRESH_A, FRESH_B), 1.0, &slant);
    assert!(!on(&dotted, 0.5) && !on(&smooth, 0.5), "off the grid with dots or anti-aliasing");
    // a 1 px line across 240 px: a pixel in every column it crosses
    let px = laid(&drawn(&aliased(&[]), 1.0, &slant), 400, 100);
    let gaps = (41..340).filter(|&x| (0..100).all(|y| px[y * 400 + x] < 0.5)).count();
    println!("1 px hard line on a slant: {gaps} columns without a pixel");
    assert_eq!(gaps, 0);
}

/// Without anti-aliasing a blurred dab keeps its blur (only the hard round is made all or nothing).
#[test]
fn without_anti_aliasing_a_blurred_dab_stays_soft() {
    let blurred = aliased(&[("start_blur", 0.6), ("middle_blur", 0.6), ("end_blur", 0.6)]);
    let points: Vec<(f32, f32)> = (0..=20).map(|k| (40.0 + 5.0 * k as f32, 50.0)).collect();
    let dabs = drawn(&blurred, 21.0, &points);
    assert!(dabs.iter().all(|d| d.tip > 0 && d.threshold == 0.0), "blurred: soft");
    let hard = drawn(&aliased(&[]), 21.0, &points);
    assert!(hard.iter().all(|d| d.tip == 0 && d.threshold == 0.5), "unblurred: hard");
}

/// An end longer than 100 % lasts as the app times it: 50 ms at 100 %, growing evenly to 500 ms at
/// 500 % (so 275 ms at 300 %); the start 100 ms a 100 %. The part held back before the pen lifts is
/// the end's length.
#[test]
fn an_end_over_a_hundred_percent_lasts_its_time() {
    for (duration, ms) in [(0.5, 25.0), (1.0, 50.0), (3.0, 275.0), (5.0, 500.0)] {
        let b = pen(&[("end_duration", duration)]);
        let mut s = Stroke::new(Rc::clone(&b), Begin { colour: [0.0; 3], diameter: 30.0, seed: 7 });
        // 1000 px a second (speed doesn't tell), x = 100 + t
        let samples: Vec<Sample> = (0..=60)
            .map(|k| {
                let t = k as f32 * 1000.0 / 60.0;
                Sample { x: 100.0 + t, y: 50.0, pressure: 1.0, ms: f64::from(t) }
            })
            .collect();
        s.add(&samples);
        let last = s.out.iter().map(|d| d.x).fold(0.0, f32::max);
        let held = 1100.0 - last;
        println!("end {duration}: {held:.1} ms held back (want {ms})");
        assert!(held >= ms && held <= ms + 8.0, "end {duration}: {held} ms held, want {ms}");
    }
}

/// A speed setting above 0 thins (or fades) a slow stroke to 1/(k + 1) and fills it out when fast
/// (thickness up to 1 + k²/(k + 1)); below 0 it leaves a slow stroke whole.
#[test]
fn a_positive_speed_setting_thins_slow_strokes_and_fills_fast_ones() {
    let middle = |b: &Rc<Brush>, speed: f32| {
        let dabs = swipe(b, 1280.0, speed, |_| Vec::new());
        let m: Vec<&Dab> = dabs.iter().filter(|d| (500.0..900.0).contains(&d.x)).collect();
        let n = m.len().max(1) as f32;
        (m.iter().map(|d| d.diameter).sum::<f32>() / n, m.iter().map(|d| d.opacity).sum::<f32>() / n)
    };
    let ends = [("start_thickness", 1.0), ("end_thickness", 1.0)];
    let thick = brush(0, &[ends[0], ends[1], ("speed_thickness", 1.0)], FRESH_A, FRESH_B);
    let faint = brush(0, &[ends[0], ends[1], ("speed_opacity", 1.0)], FRESH_A, FRESH_B);
    let (slow, _) = middle(&thick, 427.0);
    let (fast, _) = middle(&thick, 9000.0);
    let (_, slow_opacity) = middle(&faint, 427.0);
    println!("speed +100 %: {slow:.1} px slow, {fast:.1} fast; opacity {slow_opacity:.2} slow");
    assert!((slow - 15.0).abs() < 0.5, "slow: half as thick: {slow}");
    assert!((fast - 45.0).abs() < 0.5, "fast: 1.5 times as thick: {fast}");
    assert!((slow_opacity - 0.5).abs() < 0.02, "slow: half as opaque: {slow_opacity}");
}

#[test]
fn position_jitter_throws_a_dab_a_random_share_of_its_width_any_way() {
    // the app: a random direction, a random share (0..1) of the width times the setting, so the
    // mean throw is half of it (not two thirds, as an even spread over the round would give)
    let b = pen(&[("start_thickness", 1.0), ("end_thickness", 1.0), ("jitter_position", 1.0)]);
    let dabs = swipe(&b, 1280.0, 640.0, |_| Vec::new());
    let throws: Vec<f32> = dabs.iter().filter(|d| (300.0..1200.0).contains(&d.x)).map(|d| (d.y - 50.0).abs()).collect();
    assert!(throws.len() > 100);
    // |y| of a throw r at an even angle: mean r x 2/pi; r even in 0..1 gives 1/pi of the width
    let mean = throws.iter().sum::<f32>() / throws.len() as f32 / 30.0;
    assert!((mean - 1.0 / std::f32::consts::PI).abs() < 0.04, "{mean}");
}
