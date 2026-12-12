//! Drawing a stroke dab by dab, as the app hands over its samples.
//!
//! - Dabs are spaced along the path at the brush's spacing times their thickness (counted as at
//!   most 30 px, or at least 3 px, when the brush's switches say so).
//! - A stroke's ends are timed, not measured in length: from its first sample the start eases from
//!   its start thickness and opacity to the brush's over [`START_RAMP_MS`] times its start duration,
//!   and the end over [`END_RAMP_MS`] times its end duration before the pen lifts (thickness eased
//!   out squared, opacity evenly); past 100 % each grows on towards [`MOST_RAMP_MS`]
//!   at 500 %. A value above 100 % swells the end. So the last part of a stroke is held until the pen
//!   lifts, when its end is known.
//! - Pressure sets thickness and opacity (through their curves, smooth through their points, when
//!   switched on), speed (on the screen, smoothed, its change per second capped) sets thickness,
//!   opacity and blur (a setting above 0 thins a slow stroke and fills out a fast one, below 0
//!   thins a fast one); jitter moves, sizes, fades, spaces, turns
//!   and colours each dab; blur picks a softer round tip.
//! - With anti-aliasing off, the size is whole pixels (at least one), each dab sits on the pixel
//!   grid (on a pixel's middle at an odd size, between four at an even one, unless the brush has
//!   dots), and its round tip says it is hard (the dab's threshold word): the pixels it covers more
//!   than half of paint fully and the rest not at all, so its edges step by whole pixels. A blurred
//!   dab stays soft, and no dab is under a pixel across.
//! - Scatter lays particles (density of them a dab, their size a share of the thickness) within
//!   the dab's round. Double lays an outline in the current colour and its body over it in the
//!   brush's own colour; Watercolor lays a mix of its colour and the colour it picked up, carried
//!   along the stroke and diluted by its wetness.

use std::rc::Rc;

use crate::brush::{Brush, PATTERN_TIP, SOFT_TIPS};
use crate::format::{Kind, switch};

/// How long a ramp is at a duration of 100 %, ms: the start reaches 90 % of the way in about 68 ms
/// and the end in about 34 ms, at any speed.
pub const START_RAMP_MS: f32 = 100.0;
pub const END_RAMP_MS: f32 = 50.0;
/// How long a ramp is at a duration of 500 %, ms: past 100 % both grow evenly up to it.
pub const MOST_RAMP_MS: f32 = 500.0;
/// Speed is measured on the screen: canvas pixels times the view's zoom, in dp. A plugin isn't
/// told the zoom, so this is the view the captures were drawn in (a 2048 px canvas fit to a 640 dp
/// wide screen): dp a canvas pixel.
pub const VIEW_SCALE: f32 = 0.3125;
/// The screen speed (dp a second) where speed starts to tell, and where it tells fully.
pub const SPEED_FROM: f32 = 500.0;
pub const SPEED_FULL: f32 = 2500.0;
/// The most a point's speed changes from the point before's, dp a second per second.
pub const SPEED_ACCELERATION: f32 = 24_000.0;
/// How strongly a Watercolor dab lays what it carries with no colour mix (the rest is mix).
const WATER_STRENGTH: f32 = 0.3;
/// The widest and narrowest a dab counts for its spacing when the brush's switches say so, px.
pub const SPACING_MOST: f32 = 30.0;
pub const SPACING_LEAST: f32 = 3.0;
/// The least spacing, canvas pixels.
const LEAST_STEP: f32 = 0.5;
/// A brush with anti-aliasing off: each pixel its round tip covers more than half of paints fully,
/// the rest not at all, and a dab is never under a pixel across (turning anti-aliasing off raises the
/// least thickness to 1 px).
pub const HARD_THRESHOLD: f32 = 0.5;
pub const HARD_LEAST: f32 = 1.0;

/// What a stroke starts with: the colour, the size the slider asks for (canvas pixels) and a seed.
#[derive(Clone, Copy, Debug)]
pub struct Begin {
    pub colour: [f32; 3],
    pub diameter: f32,
    pub seed: u32,
}

/// A sample as the app hands it: where, its pressure, and its time since the stroke's first.
#[derive(Clone, Copy, Debug)]
pub struct Sample {
    pub x: f32,
    pub y: f32,
    pub pressure: f32,
    pub ms: f64,
}

/// A point of the path: where, when (ms), its pressure and speed (dp a second on the screen).
#[derive(Clone, Copy, Debug)]
struct Point {
    x: f32,
    y: f32,
    t: f32,
    p: f32,
    v: f32,
}

/// A dab, as the app takes it (see the app's guide): 24 numbers.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct Dab {
    pub x: f32,
    pub y: f32,
    pub diameter: f32,
    pub angle: f32,
    pub ratio: f32,
    pub opacity: f32,
    pub flow: f32,
    pub tip: u32,
    pub flags: u32,
    pub colour: [f32; 3],
    /// With [`MOVES_PAINT`], the share of what it lays that is its colour.
    pub paint_share: f32,
    /// With [`SOLID`], its colour's opacity.
    pub alpha: f32,
    /// How strongly the brush's texture shows in it (0..1).
    pub texture: f32,
    /// A threshold that makes its tip hard (0 none): each pixel it covers past it paints fully,
    /// the rest not at all, as a brush with anti-aliasing off draws.
    pub threshold: f32,
}

pub const OWN_COLOUR: u32 = 4;
pub const MOVES_PAINT: u32 = 16;
pub const PICKS_HERE: u32 = 512;
pub const ASKS: u32 = 16384;
pub const SOLID: u32 = 32768;

impl Dab {
    pub fn write(&self, out: &mut Vec<u8>) {
        let f = |v: f32| v.to_bits();
        let words: [u32; 24] = [
            f(self.x),
            f(self.y),
            f(self.diameter),
            f(self.angle),
            f(self.ratio.clamp(0.05, 1.0)),
            f(self.opacity),
            f(self.flow),
            self.tip,
            self.flags,
            f(self.colour[0]),
            f(self.colour[1]),
            f(self.colour[2]),
            f(self.texture),
            0,
            0,
            0,
            f(self.threshold),
            // none under the threshold paints
            0,
            f(self.paint_share),
            0,
            0,
            0,
            f(self.alpha),
            0,
        ];
        for w in words {
            out.extend_from_slice(&w.to_le_bytes());
        }
    }
}

/// The colours of the layer under where a stroke starts: a square's left and top (canvas pixels),
/// its side and its pixels (RGBA8, straight).
pub struct Under {
    x0: i32,
    y0: i32,
    side: u32,
    pixels: Vec<u8>,
}

impl Under {
    pub fn read(bytes: &[u8]) -> Option<Under> {
        let word = |i: usize| bytes.get(i * 4..i * 4 + 4).and_then(|b| b.try_into().ok()).map(u32::from_le_bytes);
        let (x0, y0, side) = (word(0)? as i32, word(1)? as i32, word(2)?);
        let pixels = bytes.get(12..)?.to_vec();
        (pixels.len() as u64 == u64::from(side) * u64::from(side) * 4).then_some(Under { x0, y0, side, pixels })
    }

    /// The mean colour (premultiplied) within `radius` of (x, y).
    fn mean(&self, x: f32, y: f32, radius: f32) -> [f32; 4] {
        let (mut sum, mut n) = ([0.0_f32; 4], 0.0);
        for j in 0..self.side as i32 {
            for i in 0..self.side as i32 {
                let (px, py) = ((self.x0 + i) as f32 + 0.5, (self.y0 + j) as f32 + 0.5);
                if (px - x).powi(2) + (py - y).powi(2) > radius.max(1.0).powi(2) {
                    continue;
                }
                let at = ((j as u32 * self.side + i as u32) * 4) as usize;
                let a = f32::from(self.pixels[at + 3]) / 255.0;
                for (k, s) in sum.iter_mut().enumerate().take(3) {
                    *s += f32::from(self.pixels[at + k]) / 255.0 * a;
                }
                sum[3] += a;
                n += 1.0;
            }
        }
        if n > 0.0 { sum.map(|s| s / n) } else { [0.0; 4] }
    }
}

/// A little random number maker (xorshift), seeded per stroke.
struct Random(u32);

impl Random {
    /// 0..1.
    fn next(&mut self) -> f32 {
        let mut x = self.0;
        x ^= x << 13;
        x ^= x >> 17;
        x ^= x << 5;
        self.0 = x;
        (x >> 8) as f32 / (1 << 24) as f32
    }
}

/// `u` (0..1 of a ramp) eased out squared; past its end (or a ramp of no length), 1.
fn ease(u: f32) -> f32 {
    if !u.is_finite() || u >= 1.0 { 1.0 } else { 1.0 - (1.0 - u.max(0.0)).powi(2) }
}

/// `u` (0..1 of a ramp) as it is; past its end (or a ramp of no length), 1.
fn linear(u: f32) -> f32 {
    if !u.is_finite() || u >= 1.0 { 1.0 } else { u.max(0.0) }
}

/// How far speed tells at `v` dp a second, 0..1.
pub fn speed_share(v: f32) -> f32 {
    ((v - SPEED_FROM) / (SPEED_FULL - SPEED_FROM)).clamp(0.0, 1.0)
}

/// What a speed setting `k` (-2..2) multiplies by at `v` dp a second: 1 + k times how
/// far speed tells. Below 0 that is [`speed_share`]; above 0 it starts at -1/(k + 1) at rest (so a
/// slow stroke is thinner or fainter) and grows with speed, up to 1. `capped`: speed counts only up
/// to [`SPEED_FULL`] (thickness), else on past it (opacity).
pub fn speed_factor(k: f32, v: f32, capped: bool) -> f32 {
    let raw = ((v - SPEED_FROM) / (SPEED_FULL - SPEED_FROM)).max(0.0);
    let raw = if capped { raw.min(1.0) } else { raw };
    let share = if k > 0.0 { raw - 1.0 / (k + 1.0) } else { raw };
    (1.0 + k * share.clamp(-1.0, 1.0)).max(0.0)
}

/// How wide a dab `across` canvas pixels counts for its spacing: at most 30 px with max spacing
/// for 30 px on, at least 3 px with spacing for less than 3 px on.
pub fn spaced_as(across: f32, switches: u32) -> f32 {
    let across = if switches & switch::SPACING_UPPER_LIMIT != 0 { across.min(SPACING_MOST) } else { across };
    if switches & switch::THIN_SPACING != 0 && across < SPACING_LEAST { SPACING_LEAST } else { across }
}

/// How long a ramp of `duration` (a share, 1 = 100 %) lasts whose 100 % lasts `base` ms: in step up
/// to 100 %, then on evenly to [`MOST_RAMP_MS`] at 500 %.
pub fn ramp_ms(base: f32, duration: f32) -> f32 {
    base * duration.min(1.0) + (MOST_RAMP_MS - base) * (duration - 1.0).max(0.0) / 4.0
}

/// Where a dab of a brush with anti-aliasing off sits, its size `size` whole pixels: on the middle
/// of the pixel under it at an odd size, on the pixel corner nearest it at an even one.
pub fn on_grid(x: f32, y: f32, size: f32) -> (f32, f32) {
    if (size as i64) % 2 == 0 { (x.round(), y.round()) } else { (x.floor() + 0.5, y.floor() + 0.5) }
}

/// A curve's value at `x`: smooth through its points (monotone cubic), flat past its ends.
pub fn curve_at(points: &[(f32, f32)], x: f32) -> f32 {
    let n = points.len();
    match n {
        0 => return x,
        1 => return points[0].1,
        _ => {}
    }
    if x <= points[0].0 {
        return points[0].1;
    }
    if x >= points[n - 1].0 {
        return points[n - 1].1;
    }
    let slope = |i: usize| {
        let (a, b) = (points[i], points[i + 1]);
        if b.0 > a.0 { (b.1 - a.1) / (b.0 - a.0) } else { 0.0 }
    };
    // tangents: the mean of the slopes either side, none where they turn
    let tangent = |i: usize| {
        if i == 0 {
            slope(0)
        } else if i == n - 1 {
            slope(n - 2)
        } else {
            let (s0, s1) = (slope(i - 1), slope(i));
            if s0 * s1 <= 0.0 { 0.0 } else { 2.0 / (1.0 / s0 + 1.0 / s1) }
        }
    };
    let i = (0..n - 1).find(|&i| x < points[i + 1].0).unwrap_or(n - 2);
    let (a, b) = (points[i], points[i + 1]);
    let h = b.0 - a.0;
    if h <= 0.0 {
        return b.1;
    }
    let u = (x - a.0) / h;
    let (u2, u3) = (u * u, u * u * u);
    (2.0 * u3 - 3.0 * u2 + 1.0) * a.1
        + (u3 - 2.0 * u2 + u) * h * tangent(i)
        + (-2.0 * u3 + 3.0 * u2) * b.1
        + (u3 - u2) * h * tangent(i + 1)
}

/// A colour (sRGB 0..1) with its hue, saturation and brightness jittered by `amount` (hue and
/// saturation 0..1, brightness -1..1: lighter above 0, darker below), `r` three random numbers.
fn jittered(c: [f32; 3], amount: [f32; 3], r: [f32; 3]) -> [f32; 3] {
    let max = c[0].max(c[1]).max(c[2]);
    let min = c[0].min(c[1]).min(c[2]);
    let d = max - min;
    let mut h = if d <= 0.0 {
        0.0
    } else if max == c[0] {
        ((c[1] - c[2]) / d).rem_euclid(6.0)
    } else if max == c[1] {
        (c[2] - c[0]) / d + 2.0
    } else {
        (c[0] - c[1]) / d + 4.0
    } / 6.0;
    let mut s = if max > 0.0 { d / max } else { 0.0 };
    let mut v = max;
    h = (h + amount[0] * (r[0] - 0.5)).rem_euclid(1.0);
    s *= 1.0 - amount[1] * r[1];
    v = if amount[2] >= 0.0 { v + (1.0 - v) * amount[2] * r[2] } else { v * (1.0 + amount[2] * r[2]) };
    let f = |n: f32| {
        let k = (n + h * 6.0).rem_euclid(6.0);
        v - v * s * k.min(4.0 - k).clamp(0.0, 1.0)
    };
    [f(5.0), f(3.0), f(1.0)]
}

/// A stroke being drawn.
pub struct Stroke {
    brush: Rc<Brush>,
    begin: Begin,
    random: Random,
    points: Vec<Point>,
    /// Where the walk along the path stands: its segment, how far along it, how far to the next dab
    /// (none before the first), and the path walked.
    seg: usize,
    along: f32,
    gap: Option<f32>,
    length: f32,
    /// How far along the path the last dab was laid.
    laid_at: f32,
    /// When the pen lifted, ms.
    end_ms: Option<f32>,
    /// A Double brush's bodies, held until the outlines after them can't reach them, by the length
    /// of path they wait for.
    held: Vec<(f32, Dab)>,
    /// What a Watercolor brush carries (premultiplied), and whether it has been told any.
    carried: [f32; 4],
    /// The colour jittered once for the stroke.
    stroke_colour: Option<[f32; 3]>,
    pub under: Option<Under>,
    pub out: Vec<Dab>,
}

impl Stroke {
    pub fn new(brush: Rc<Brush>, begin: Begin) -> Stroke {
        Stroke {
            brush,
            random: Random(begin.seed.max(1)),
            begin,
            points: Vec::new(),
            seg: 0,
            along: 0.0,
            gap: None,
            length: 0.0,
            laid_at: 0.0,
            end_ms: None,
            held: Vec::new(),
            carried: [0.0; 4],
            stroke_colour: None,
            under: None,
            out: Vec::new(),
        }
    }

    /// The screen speed of the segment into point `k` (from 1) and its time, s; none when no time
    /// passed.
    fn segment(&self, k: usize) -> Option<(f32, f32)> {
        let (a, b) = (self.points[k - 1], self.points[k]);
        let dt = (b.t - a.t) / 1000.0;
        (dt > 0.0).then(|| (VIEW_SCALE * ((b.x - a.x).powi(2) + (b.y - a.y).powi(2)).sqrt() / dt, dt))
    }

    /// Speeds once a point came in: the first point takes its segment's speed; the one before the
    /// newest heads for the mean of the segments either side of it over their mean time, the newest
    /// for its own segment over half its time, each changing from the point before it by at most
    /// [`SPEED_ACCELERATION`].
    fn settle_speed(&mut self) {
        let k = self.points.len() - 1;
        if k == 0 {
            return;
        }
        let Some((into, dt)) = self.segment(k) else {
            self.points[k].v = self.points[k - 1].v;
            return;
        };
        let toward =
            |from: f32, to: f32, dt: f32| from + (to - from).clamp(-SPEED_ACCELERATION * dt, SPEED_ACCELERATION * dt);
        if k == 1 {
            self.points[0].v = into;
        } else if let Some((before, dt0)) = self.segment(k - 1) {
            self.points[k - 1].v = toward(self.points[k - 2].v, (before + into) / 2.0, (dt0 + dt) / 2.0);
        }
        self.points[k].v = toward(self.points[k - 1].v, into, dt / 2.0);
    }

    fn end_ramp(&self) -> f32 {
        ramp_ms(END_RAMP_MS, self.brush.ibis.get("end_duration"))
    }

    /// The brush's size, canvas pixels: as the slider asks, or whole pixels (at least one) with
    /// anti-aliasing off.
    fn size(&self) -> f32 {
        if self.brush.ibis.switches() & switch::ANTI_ALIASING == 0 {
            self.begin.diameter.round().max(HARD_LEAST)
        } else {
            self.begin.diameter
        }
    }

    pub fn add(&mut self, samples: &[Sample]) {
        for s in samples {
            let (x, y, t) = (s.x, s.y, s.ms as f32);
            if !(x.is_finite() && y.is_finite() && t.is_finite()) {
                continue;
            }
            let p = if s.pressure.is_finite() { s.pressure.clamp(0.0, 1.0) } else { 1.0 };
            if self.points.is_empty() {
                // a Watercolor brush starts carrying what lies where it starts
                if let Some(u) = &self.under {
                    self.carried = u.mean(x, y, self.begin.diameter / 2.0);
                }
            }
            self.points.push(Point { x, y, t, p, v: 0.0 });
            self.settle_speed();
        }
        let horizon = self.points.last().map_or(f32::MIN, |q| q.t) - self.end_ramp();
        self.walk(horizon);
    }

    /// The pen lifted: the rest of the stroke, its end known.
    pub fn finish(&mut self) {
        self.end_ms = self.points.last().map(|q| q.t);
        self.walk(f32::MAX);
        // where the pen lifted gets a dab of its own: a stroke ends there, at its end's thickness
        let n = self.points.len();
        if n >= 2 && self.gap.is_some() && self.length - self.laid_at > LEAST_STEP {
            let (a, b) = (self.points[n - 2], self.points[n - 1]);
            let span = ((b.x - a.x).powi(2) + (b.y - a.y).powi(2)).sqrt();
            let dir = if span > 0.0 { ((b.x - a.x) / span, (b.y - a.y) / span) } else { (1.0, 0.0) };
            self.laid_at = self.length;
            self.lay(b, dir);
        }
        let held = std::mem::take(&mut self.held);
        self.out.extend(held.into_iter().map(|(_, d)| d));
    }

    /// The colours under the dabs it asked about (premultiplied, in order): each taken into what a
    /// Watercolor brush carries, as far as it doesn't drag what it had.
    pub fn told(&mut self, told: &[[f32; 4]]) {
        let drag = self.brush.ibis.get("dragging").clamp(0.0, 1.0);
        for c in told {
            for (k, v) in self.carried.iter_mut().enumerate() {
                *v = c[k] + (*v - c[k]) * drag;
            }
        }
    }

    /// Lays the dabs along the path as far as time `horizon`.
    fn walk(&mut self, horizon: f32) {
        let Some(&first) = self.points.first() else { return };
        if self.gap.is_none() {
            if first.t > horizon {
                return;
            }
            self.lay(first, (1.0, 0.0));
            self.gap = Some(self.step(first));
        }
        while self.seg + 1 < self.points.len() {
            let (a, b) = (self.points[self.seg], self.points[self.seg + 1]);
            let span = ((b.x - a.x).powi(2) + (b.y - a.y).powi(2)).sqrt();
            let gap = self.gap.unwrap_or(LEAST_STEP);
            if span - self.along >= gap && span > 0.0 {
                let u = (self.along + gap) / span;
                let here = Point {
                    x: a.x + (b.x - a.x) * u,
                    y: a.y + (b.y - a.y) * u,
                    t: a.t + (b.t - a.t) * u,
                    p: a.p + (b.p - a.p) * u,
                    v: a.v + (b.v - a.v) * u,
                };
                if here.t > horizon {
                    return;
                }
                self.along += gap;
                self.length += gap;
                self.laid_at = self.length;
                self.lay(here, ((b.x - a.x) / span, (b.y - a.y) / span));
                self.gap = Some(self.step(here));
            } else {
                self.gap = Some(gap - (span - self.along).max(0.0));
                self.length += (span - self.along).max(0.0);
                self.seg += 1;
                self.along = 0.0;
            }
        }
    }

    /// The thickness and opacity (shares of the brush's) and blur (0..1) at `q`.
    fn dynamics(&self, q: Point) -> (f32, f32, f32) {
        let i = &self.brush.ibis;
        let es = ease(q.t / ramp_ms(START_RAMP_MS, i.get("start_duration")));
        let ee = self.end_ms.map_or(1.0, |e| ease((e - q.t) / self.end_ramp()));
        let ramp = |start: f32, end: f32, es: f32, ee: f32| (start + (1.0 - start) * es) * (end + (1.0 - end) * ee);
        let mut thick = ramp(i.get("start_thickness"), i.get("end_thickness"), es, ee);
        // opacity eases in and out evenly over the same times
        let ls = linear(q.t / ramp_ms(START_RAMP_MS, i.get("start_duration")));
        let le = self.end_ms.map_or(1.0, |e| linear((e - q.t) / self.end_ramp()));
        let mut opacity = ramp(i.get("start_opacity"), i.get("end_opacity"), ls, le);
        if i.switches() & switch::CONSTANT_OPACITY != 0 {
            opacity = opacity.min(1.0);
        }
        // pressure, through its curves when they are on
        let by = |k: f32, c: f32| (1.0 + k * (c - 1.0)).max(0.0);
        let ct = i.curve(0).map_or(q.p, |c| curve_at(c, q.p));
        let co = i.curve(1).map_or(q.p, |c| curve_at(c, q.p));
        thick *= by(i.get("pressure_thickness"), ct);
        opacity *= by(i.get("pressure_opacity"), co);
        // speed
        let g = speed_share(q.v);
        thick *= speed_factor(i.get("speed_thickness"), q.v, true);
        opacity *= speed_factor(i.get("speed_opacity"), q.v, false);
        let mut blur = i.get("start_blur") + (i.get("middle_blur") - i.get("start_blur")) * es;
        blur = i.get("end_blur") + (blur - i.get("end_blur")) * ee;
        blur += i.get("speed_blur") * g + i.get("pressure_blur") * (1.0 - q.p);
        (thick, opacity.min(1.0), blur.clamp(0.0, 1.0))
    }

    /// How far to the next dab from `q`.
    fn step(&mut self, q: Point) -> f32 {
        let i = &self.brush.ibis;
        let (thick, _, _) = self.dynamics(q);
        let jitter = i.get("jitter_spacing") * (2.0 * self.random.next() - 1.0);
        (spaced_as(self.size() * thick, i.switches()) * i.get("spacing") * (1.0 + jitter)).max(LEAST_STEP)
    }

    /// The dabs at `q`, heading `dir`.
    fn lay(&mut self, q: Point, dir: (f32, f32)) {
        let brush = Rc::clone(&self.brush);
        let i = &brush.ibis;
        let (thick, opacity, blur) = self.dynamics(q);
        let r = [0; 6].map(|_| self.random.next());
        let diameter = self.size() * thick * (1.0 - i.get("jitter_thickness") * r[0]);
        let opacity = opacity * (1.0 - i.get("jitter_opacity") * r[1]);
        if diameter < 0.05 || opacity <= 0.0 {
            return;
        }
        // anti-aliasing off: hard pixels, never thinner than one
        let hard = i.switches() & switch::ANTI_ALIASING == 0;
        let diameter = if hard { diameter.max(HARD_LEAST) } else { diameter };
        // where: jittered within its round, or across the stroke only
        let (mut x, mut y) = (q.x, q.y);
        let spread = i.get("jitter_position") * diameter;
        if spread > 0.0 {
            if i.switches_b() & switch::POSITION_VERTICAL != 0 {
                let across = spread * (2.0 * r[2] - 1.0);
                (x, y) = (x - dir.1 * across, y + dir.0 * across);
            } else {
                let (a, d) = (r[2] * std::f32::consts::TAU, spread * r[3]);
                (x, y) = (x + a.cos() * d, y + a.sin() * d);
            }
        }
        // hard: on the pixel grid, as the brush's size falls (not with dots)
        if hard && i.get("dot") == 0.0 {
            (x, y) = on_grid(x, y, self.size());
        }
        let mut angle = i.get("angle").to_radians()
            + i.get("jitter_angle") * std::f32::consts::PI * (2.0 * r[4] - 1.0)
            + if i.switches() & switch::FOLLOWING_ROTATION != 0 { dir.1.atan2(dir.0) } else { 0.0 };
        let aspect = i.get("aspect");
        if aspect < 0.0 {
            angle += std::f32::consts::FRAC_PI_2;
        }
        let tip =
            if brush.pictures[0].is_some() { PATTERN_TIP } else { (blur * (SOFT_TIPS - 1) as f32).round() as u32 };
        let dab = Dab {
            x,
            y,
            diameter,
            angle,
            ratio: 1.0 - aspect.abs() * 0.95,
            opacity,
            flow: i.get("pattern_opacity"),
            tip,
            texture: if brush.pictures[1].is_some() { i.get("texture_opacity").clamp(0.0, 1.0) } else { 0.0 },
            // only the hard round (or the attached pattern) is made hard: a blurred dab stays soft
            threshold: if hard && (tip == 0 || tip == PATTERN_TIP) { HARD_THRESHOLD } else { 0.0 },
            ..Dab::default()
        };
        match i.kind() {
            Kind::Water => self.water(dab),
            Kind::Double => self.double(dab),
            _ if i.switches() & switch::SCATTER != 0 => self.particles(dab, r[5]),
            _ => {
                let dab = self.coloured(dab);
                self.out.push(dab);
            }
        }
    }

    /// `dab` in the colour jittered as the brush says (per stroke, or per dab); as it is without.
    fn coloured(&mut self, mut dab: Dab) -> Dab {
        let i = &self.brush.ibis;
        let amount = [i.get("jitter_hue"), i.get("jitter_saturation"), i.get("jitter_brightness")];
        if amount == [0.0; 3] {
            return dab;
        }
        let per_stroke = i.switches() & (switch::JITTER_COLOUR_PER_STROKE | switch::JITTER_COLOUR_PER_ENDPOINT) != 0;
        let r = [0; 3].map(|_| self.random.next());
        let colour = match self.stroke_colour {
            Some(c) if per_stroke => c,
            _ => jittered(self.begin.colour, amount, r),
        };
        if per_stroke {
            self.stroke_colour = Some(colour);
        }
        dab.colour = colour;
        dab.flags |= OWN_COLOUR;
        dab
    }

    /// Particles within `dab`'s round, instead of it.
    fn particles(&mut self, dab: Dab, _r: f32) {
        let i = &self.brush.ibis;
        let n = i.get("particle_density").round().clamp(1.0, 100.0) as usize;
        let absolute = i.switches() & switch::ABSOLUTE_PARTICLE != 0;
        let size = i.get("particle_size") * if absolute { 1.0 } else { dab.diameter };
        let lean = i.get("particle_deviation").clamp(-1.0, 1.0);
        let per_particle = i.switches_b() & switch::THICKNESS_PER_PARTICLE != 0;
        let jitter_thickness = i.get("jitter_thickness");
        let colour_each = i.switches() & switch::COLOUR_PER_PARTICLE != 0;
        let base = self.coloured(dab);
        for _ in 0..n {
            let (a, u, s) = (self.random.next() * std::f32::consts::TAU, self.random.next(), self.random.next());
            // spread evenly over the round at no deviation, out towards its rim above 0, in below
            let d = dab.diameter / 2.0 * u.powf(0.5 * (1.0 - lean)).min(1.0);
            let mut p = if colour_each { self.coloured(dab) } else { base };
            p.x = dab.x + a.cos() * d;
            p.y = dab.y + a.sin() * d;
            p.diameter = size * if per_particle { 1.0 - jitter_thickness * s } else { 1.0 };
            if p.threshold > 0.0 && p.diameter >= 0.05 {
                p.diameter = p.diameter.max(HARD_LEAST);
            }
            if p.diameter >= 0.05 {
                self.out.push(p);
            }
        }
    }

    /// A Double brush's outline now, its body once no outline after it can reach it.
    fn double(&mut self, dab: Dab) {
        let i = &self.brush.ibis;
        let absolute = i.switches() & switch::ABSOLUTE_SHADOW != 0;
        let shadow = i.get("shadow_size");
        let outline = if absolute { dab.diameter + 2.0 * shadow } else { dab.diameter * (1.0 + 2.0 * shadow) };
        let distance = i.get("shadow_distance") * if absolute { 1.0 } else { dab.diameter };
        let turn = i.get("shadow_angle").to_radians();
        let [r, g, b, a] = i.colour().map(|c| f32::from(c) / 255.0);
        let current = self.begin.colour;
        let fill = i.switches_b() & switch::FILL_WITH_CURRENT != 0;
        let chosen = fill || i.switches() & switch::SELECT_SHADOW_COLOUR != 0;
        // by default the body is the brush's own colour and the outline the current one; with the
        // shadow's colour chosen (or the body filled with the current colour), the other way round
        let (body_colour, outline_colour) = if chosen { (current, [r, g, b]) } else { ([r, g, b], current) };
        let shadow_dab = Dab {
            x: dab.x + turn.cos() * distance,
            y: dab.y + turn.sin() * distance,
            diameter: outline,
            colour: outline_colour,
            flags: OWN_COLOUR,
            opacity: dab.opacity * if fill { a } else { 1.0 },
            flow: 1.0,
            ..dab
        };
        let body = Dab { colour: body_colour, flags: OWN_COLOUR, flow: 1.0, ..dab };
        self.out.push(shadow_dab);
        self.held.push((self.length + (outline + dab.diameter) / 2.0 + distance, body));
        let length = self.length;
        let (ready, wait): (Vec<_>, Vec<_>) = self.held.drain(..).partition(|(at, _)| *at <= length);
        self.held = wait;
        self.out.extend(ready.into_iter().map(|(_, d)| d));
    }

    /// A Watercolor dab: it asks what lies under it, and lays in place a mix of its colour and what
    /// it carries, as opaque as its wetness leaves it (or what it carries is, mixed in).
    fn water(&mut self, dab: Dab) {
        let i = &self.brush.ibis;
        let (mix, wet) = (i.get("colour_mix").clamp(0.0, 1.0), i.get("wetness").clamp(0.0, 1.0));
        let c = self.carried;
        let (own, picked) = (1.0 - mix, mix * c[3]);
        let paint = self.coloured(dab).colour;
        let colour = if c[3] > 0.0 && own + picked > 0.0 {
            [0, 1, 2].map(|k| (paint[k] * own + c[k] / c[3] * picked) / (own + picked))
        } else {
            paint
        };
        let alpha = (1.0 - wet.powi(3)).max(picked);
        self.out.push(Dab { flags: ASKS, tip: 0, ..dab });
        self.out.push(Dab {
            flags: OWN_COLOUR | MOVES_PAINT | PICKS_HERE | SOLID,
            colour,
            alpha,
            paint_share: 1.0,
            opacity: dab.opacity * (mix + (1.0 - mix) * WATER_STRENGTH),
            ..dab
        });
    }
}
