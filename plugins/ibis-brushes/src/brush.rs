//! Bringing brushes in and reading them to draw.
//!
//! - Importing: a picture (PNG or JPEG) is decoded, its QR codes read ([`crate::qr`]), and each code
//!   that is a brush becomes one, named as its code names it (or "Untitled Brush", as the app
//!   names one that keeps its base brush's name). Its data is a record: the version that wrote it
//!   (field 1, u32) and its unpacked chunk (field 2); pictures the person attached to it later in
//!   the studio follow (fields 3 to 5: its pattern, texture and blur shape, each a width, a height
//!   and a byte of coverage a pixel, the MD5 of the picture's own pixels, and how many of them a
//!   pixel of it stands for).
//! - Loading: the data read again, and how the brush looks to the app: its tips (a round one at a
//!   few softnesses for its blur, the hardest all or nothing with anti-aliasing off, spread by its attached blur shape if it has one, and its attached
//!   pattern), its attached texture, how its dabs build up, its blend mode, and for a Watercolor
//!   brush that it moves paint.

use crate::format::{Ibis, Kind, switch};
use crate::rec::{Record, fields, u32_of};

/// What a brush is called that keeps its base brush's name (which isn't in its code).
pub const UNNAMED: &str = "Untitled Brush";
/// How many round tips there are, from hard to fully soft, and how many pixels across.
pub const SOFT_TIPS: u32 = 6;
const TIP_SIDE: u32 = 64;
/// The tip of a brush's own pattern, when the person attached one.
pub const PATTERN_TIP: u32 = SOFT_TIPS;
/// The square of colours a Watercolor stroke wants under where it starts, pixels a side.
pub const UNDER_SIDE: u32 = 16;

/// A picture as a mask: a width, a height and a byte of coverage a pixel; for a picture the person
/// attached, the MD5 of its own pixels (as a code names its pictures) and how many of its pixels
/// across a pixel of the mask stands for.
#[derive(Clone, Debug, PartialEq)]
pub struct Mask {
    pub width: u32,
    pub height: u32,
    pub pixels: Vec<u8>,
    pub digest: Option<[u8; 16]>,
    pub shrunk: u32,
    /// Whether the person inverted it (its pixels are kept inverted).
    pub inverted: bool,
}

impl Mask {
    pub fn plain(width: u32, height: u32, pixels: Vec<u8>) -> Mask {
        Mask { width, height, pixels, digest: None, shrunk: 1, inverted: false }
    }

    /// Paint where it laid none, and none where it laid all.
    pub fn invert(&mut self) {
        self.pixels.iter_mut().for_each(|v| *v = 255 - *v);
        self.inverted = !self.inverted;
    }

    /// The mask as a tip's record (fields 1 to 3), and its digest and shrinking after.
    pub fn record(&self) -> Vec<u8> {
        let mut r = Record::new();
        r.word(1, self.width).word(2, self.height).field(3, &self.pixels);
        if let Some(d) = &self.digest {
            r.field(4, d);
        }
        if self.shrunk > 1 {
            r.word(5, self.shrunk);
        }
        if self.inverted {
            r.byte(6, 1);
        }
        r.bytes()
    }

    pub fn read(bytes: &[u8]) -> Option<Mask> {
        let mut m = Mask::plain(0, 0, Vec::new());
        for (id, v) in fields(bytes) {
            match id {
                1 => m.width = u32_of(v)?,
                2 => m.height = u32_of(v)?,
                3 => m.pixels = v.to_vec(),
                4 => m.digest = v.try_into().ok(),
                5 => m.shrunk = u32_of(v)?.max(1),
                6 => m.inverted = v.first() == Some(&1),
                _ => {}
            }
        }
        (m.width > 0 && m.height > 0 && m.pixels.len() as u64 == u64::from(m.width) * u64::from(m.height)).then_some(m)
    }

    /// Its coverage at (u, v), 0..1 across it, the nearest pixel's.
    fn at(&self, u: f32, v: f32) -> u8 {
        let x = ((u * self.width as f32) as u32).min(self.width - 1);
        let y = ((v * self.height as f32) as u32).min(self.height - 1);
        self.pixels[(y * self.width + x) as usize]
    }
}

/// A brush read to draw.
#[derive(Clone, Debug)]
pub struct Brush {
    pub ibis: Ibis,
    /// The pictures attached for its pattern, texture and blur shape.
    pub pictures: [Option<Mask>; 3],
}

/// The brush data of a code's brush.
pub fn data_of(ibis: &Ibis, pictures: &[Option<Mask>; 3]) -> Vec<u8> {
    let mut r = Record::new();
    r.word(1, ibis.version).field(2, &ibis.data);
    for (k, p) in pictures.iter().enumerate() {
        if let Some(m) = p {
            r.field(3 + k as u16, &m.record());
        }
    }
    r.bytes()
}

/// A brush from its data; none if it isn't one.
pub fn load(data: &[u8]) -> Option<Brush> {
    let (mut version, mut chunk, mut pictures) = (None, None, [None, None, None]);
    for (id, v) in fields(data) {
        match id {
            1 => version = u32_of(v),
            2 => chunk = Some(v.to_vec()),
            3..=5 => pictures[usize::from(id - 3)] = Mask::read(v),
            _ => {}
        }
    }
    Some(Brush { ibis: Ibis::read(version?, chunk?)?, pictures })
}

/// The brushes in a picture file (named `_name`): a record of a field 1 for each, its name (field 1)
/// and data (field 2).
pub fn import(_name: &str, bytes: &[u8]) -> Vec<u8> {
    let mut out = Record::new();
    for b in brushes_in(bytes) {
        let name = if b.name.trim().is_empty() { UNNAMED.to_owned() } else { b.name.trim().to_owned() };
        let mut r = Record::new();
        r.field(1, name.as_bytes()).field(2, &data_of(&b, &[None, None, None]));
        out.field(1, &r.bytes());
    }
    out.bytes()
}

/// The brushes of the codes in a picture file, in the order they are read.
pub fn brushes_in(bytes: &[u8]) -> Vec<Ibis> {
    let Some((w, h, rgba)) = decode(bytes) else { return Vec::new() };
    let grey: Vec<u8> = rgba.as_chunks::<4>().0.iter().map(lightness_on_white).collect();
    crate::qr::codes(w, h, &grey).iter().filter_map(|c| Ibis::read_code(c)).collect()
}

/// A picture's width, height and RGBA pixels: the app's utilities in the app, PNG only elsewhere.
pub fn decode(bytes: &[u8]) -> Option<(usize, usize, Vec<u8>)> {
    #[cfg(target_arch = "wasm32")]
    return crate::utilities::decode_image(bytes);
    #[cfg(not(target_arch = "wasm32"))]
    {
        let mut decoder = png::Decoder::new(std::io::Cursor::new(bytes));
        decoder.set_transformations(png::Transformations::EXPAND | png::Transformations::STRIP_16);
        let mut reader = decoder.read_info().ok()?;
        let mut buf = vec![0; reader.output_buffer_size()?];
        let info = reader.next_frame(&mut buf).ok()?;
        let (w, h) = (info.width as usize, info.height as usize);
        let px = &buf[..info.buffer_size()];
        let rgba: Vec<u8> = match info.color_type {
            png::ColorType::Grayscale => px.iter().flat_map(|&v| [v, v, v, 255]).collect(),
            png::ColorType::GrayscaleAlpha => {
                px.as_chunks::<2>().0.iter().flat_map(|p| [p[0], p[0], p[0], p[1]]).collect()
            }
            png::ColorType::Rgb => px.as_chunks::<3>().0.iter().flat_map(|p| [p[0], p[1], p[2], 255]).collect(),
            png::ColorType::Rgba => px.to_vec(),
            png::ColorType::Indexed => return None,
        };
        Some((w, h, rgba))
    }
}

/// A pixel's lightness (0 black, 255 white), shown on white as a picture's clear parts are.
fn lightness_on_white(px: &[u8; 4]) -> u8 {
    let [r, g, b, a] = px.map(u32::from);
    let v = (299 * r + 587 * g + 114 * b + 500) / 1000;
    ((v * a + 255 * (255 - a) + 127) / 255) as u8
}

/// A picture the person attaches as a mask: its alpha where it has clear parts, else its darkness.
pub fn mask_of(w: usize, h: usize, rgba: &[u8]) -> Mask {
    let px = rgba.as_chunks::<4>().0;
    let clear = px.iter().any(|p| p[3] < 255);
    let pixels = px.iter().map(|p| if clear { p[3] } else { 255 - lightness_on_white(p) }).collect();
    Mask::plain(w as u32, h as u32, pixels)
}

/// A picture file the person attaches: a mask of it (no larger than a tip is kept), with the MD5 of
/// its pixels to match against the digest its brush's code names; none if it isn't a picture.
pub fn attached(bytes: &[u8]) -> Option<Mask> {
    let (w, h, rgba) = decode(bytes)?;
    if w == 0 || h == 0 || rgba.len() != w * h * 4 {
        return None;
    }
    let mut m = fitted(&mask_of(w, h, &rgba));
    m.digest = Some(digest(&rgba));
    Some(m)
}

/// The longest side a tip of a picture is kept at.
const MOST_TIP_SIDE: u32 = 256;

/// A mask no larger than [`MOST_TIP_SIDE`] a side: a larger one's pixels averaged down.
pub fn fitted(m: &Mask) -> Mask {
    let scale = m.width.max(m.height).div_ceil(MOST_TIP_SIDE).max(1);
    if scale == 1 {
        return m.clone();
    }
    let (w, h) = (m.width.div_ceil(scale), m.height.div_ceil(scale));
    let mut pixels = Vec::with_capacity((w * h) as usize);
    for y in 0..h {
        for x in 0..w {
            let (mut sum, mut n) = (0_u32, 0_u32);
            for sy in y * scale..((y + 1) * scale).min(m.height) {
                for sx in x * scale..((x + 1) * scale).min(m.width) {
                    sum += u32::from(m.pixels[(sy * m.width + sx) as usize]);
                    n += 1;
                }
            }
            pixels.push((sum / n.max(1)) as u8);
        }
    }
    Mask { digest: m.digest, shrunk: m.shrunk * scale, ..Mask::plain(w, h, pixels) }
}

/// The MD5 of a picture's pixels, as the brushes name their pictures by.
pub fn digest(rgba: &[u8]) -> [u8; 16] {
    md5::compute(rgba).0
}

/// The hard round tip of a brush with anti-aliasing off: each pixel whose middle is within the
/// round paints fully, the rest not at all (no rim smoothed).
fn aliased_tip() -> Mask {
    let half = TIP_SIDE as f32 / 2.0;
    let pixels = (0..TIP_SIDE * TIP_SIDE)
        .map(|i| {
            let (x, y) = ((i % TIP_SIDE) as f32 + 0.5 - half, (i / TIP_SIDE) as f32 + 0.5 - half);
            if x * x + y * y <= half * half { 255 } else { 0 }
        })
        .collect();
    Mask::plain(TIP_SIDE, TIP_SIDE, pixels)
}

/// A round tip `k` of [`SOFT_TIPS`]: 0 hard (its rim smoothed over a pixel), the last soft from its
/// middle out.
fn round_tip(k: u32) -> Mask {
    let soft = (k as f32 / (SOFT_TIPS - 1) as f32).max(1.5 / TIP_SIDE as f32);
    let half = TIP_SIDE as f32 / 2.0;
    let pixels = (0..TIP_SIDE * TIP_SIDE)
        .map(|i| {
            let (x, y) = ((i % TIP_SIDE) as f32 + 0.5 - half, (i / TIP_SIDE) as f32 + 0.5 - half);
            let r = (x * x + y * y).sqrt() / half;
            let u = ((1.0 - r) / soft).clamp(0.0, 1.0);
            (255.0 * u * u * (3.0 - 2.0 * u)).round() as u8
        })
        .collect();
    Mask::plain(TIP_SIDE, TIP_SIDE, pixels)
}

/// How many pixels a side a tip spread by a blur shape is made at.
const SHAPED_SIDE: u32 = 32;

/// Round tip `k` of [`SOFT_TIPS`] blurred by the shape the person attached: a hard round as much
/// smaller as its blur takes, spread by the shape (as wide across as the round lost), so that the
/// softest is the shape itself.
fn shaped_tip(k: u32, shape: &Mask) -> Mask {
    let soft = k as f32 / (SOFT_TIPS - 1) as f32;
    let half = SHAPED_SIDE as f32 / 2.0;
    let side = ((soft * SHAPED_SIDE as f32).round() as u32).max(1);
    let kernel: Vec<(f32, f32, f32)> = (0..side * side)
        .filter_map(|i| {
            let (u, v) = (((i % side) as f32 + 0.5) / side as f32, ((i / side) as f32 + 0.5) / side as f32);
            let w = f32::from(shape.at(u, v));
            if w > 0.0 { Some(((u - 0.5) * side as f32, (v - 0.5) * side as f32, w)) } else { None }
        })
        .collect();
    if kernel.is_empty() {
        return round_tip(k);
    }
    let r = (half * (1.0 - soft)).max(0.5);
    let mut sums = vec![0.0_f32; (SHAPED_SIDE * SHAPED_SIDE) as usize];
    for (i, s) in sums.iter_mut().enumerate() {
        let (x, y) = ((i as u32 % SHAPED_SIDE) as f32 + 0.5 - half, (i as u32 / SHAPED_SIDE) as f32 + 0.5 - half);
        *s = kernel.iter().filter(|(dx, dy, _)| (x - dx).powi(2) + (y - dy).powi(2) <= r * r).map(|k| k.2).sum();
    }
    let most = sums.iter().copied().fold(0.0, f32::max);
    if most <= 0.0 {
        return round_tip(k);
    }
    Mask::plain(SHAPED_SIDE, SHAPED_SIDE, sums.iter().map(|s| (255.0 * s / most).round() as u8).collect())
}

/// The attached texture as a brush lays it: inverted if the brush says so, and never under its
/// lower limit.
pub fn texture_mask(ibis: &Ibis, texture: &Mask) -> Mask {
    let invert = ibis.switches() & switch::TEXTURE_INVERT != 0;
    let floor = ibis.get("texture_lower_limit").clamp(0.0, 1.0);
    let pixels = texture
        .pixels
        .iter()
        .map(|&v| {
            let v = f32::from(if invert { 255 - v } else { v }) / 255.0;
            (255.0 * (floor + (1.0 - floor) * v)).round() as u8
        })
        .collect();
    Mask { pixels, ..texture.clone() }
}

/// The texture as its look hands it over: [`texture_mask`]; how many canvas pixels a pixel of it
/// takes; multiplying each dab's coverage (by its strength, the dab's texture word); turned by its
/// angle.
fn texture_look(ibis: &Ibis, texture: &Mask) -> Vec<u8> {
    let m = texture_mask(ibis, texture);
    let mut r = Record::new();
    r.word(1, m.width).word(2, m.height).field(3, &m.pixels);
    r.real(4, ibis.get("texture_scale").max(0.01) * texture.shrunk as f32);
    r.word(5, TEXTURE_MULTIPLY);
    r.real(7, ibis.get("texture_angle").to_radians());
    r.bytes()
}

/// How a texture combines with a dab: multiplying its coverage.
const TEXTURE_MULTIPLY: u32 = 32;

/// The app's blend mode number (the Layers panel's order) for a brush's, if it has one.
pub fn app_blend(blend: u16) -> Option<u32> {
    Some(match blend {
        0 | 34 | 38 => 0,
        2 => 1,
        13 => 2,
        14 => 3,
        15 => 4,
        16 => 5,
        17 => 6,
        9 => 7,
        18 => 8,
        1 | 19 => 9,
        20 => 10,
        5 => 11,
        21 => 12,
        22 => 13,
        42 => 14,
        24 => 15,
        25 => 16,
        43 => 17,
        27 => 18,
        28 => 19,
        7 => 20,
        29 => 21,
        39 => 22,
        40 => 23,
        41 => 24,
        37 => 25,
        11 | 35 => 29,
        _ => return None,
    })
}

/// The eraser's number.
const ERASER: u16 = 6;

impl Brush {
    /// How the brush looks to the app (see the guide's "Brush engines of its own").
    pub fn look(&self) -> Vec<u8> {
        let mut look = Record::new();
        let aliased = self.ibis.switches() & switch::ANTI_ALIASING == 0;
        for k in 0..SOFT_TIPS {
            let tip = match &self.pictures[2] {
                Some(shape) if k > 0 => shaped_tip(k, shape),
                _ if k == 0 && aliased => aliased_tip(),
                _ => round_tip(k),
            };
            look.field(1, &tip.record());
        }
        if let Some(p) = &self.pictures[0] {
            look.field(1, &p.record());
        }
        let kind = self.ibis.kind();
        // a Mono brush of constant opacity builds each stroke up to its opacity, never past it
        let wash = kind == Kind::Mono && self.ibis.switches() & switch::CONSTANT_OPACITY != 0;
        look.byte(2, u8::from(wash));
        let blend = self.ibis.blend();
        if let Some(n) = app_blend(blend).filter(|&n| n != 0) {
            look.word(3, n);
        }
        look.byte(4, u8::from(blend == ERASER));
        if let Some(t) = &self.pictures[1] {
            look.field(5, &texture_look(&self.ibis, t));
        }
        if kind == Kind::Water {
            look.byte(9, 1);
            look.word(11, UNDER_SIDE);
        }
        look.bytes()
    }
}

#[cfg(test)]
pub mod tests {
    use super::*;
    use crate::format::tests::{FRESH_A, FRESH_B, chunk};

    /// A PNG of grey `pixels`, `w` × `h`.
    pub fn grey_png(w: usize, h: usize, pixels: &[u8]) -> Vec<u8> {
        let mut out = Vec::new();
        let mut e = png::Encoder::new(&mut out, w as u32, h as u32);
        e.set_color(png::ColorType::Grayscale);
        e.write_header().unwrap().write_image_data(pixels).unwrap();
        out
    }

    /// A picture of codes in a row, black on white, `module` pixels a module.
    pub fn picture_of(codes: &[&[u8]], module: usize) -> (usize, usize, Vec<u8>) {
        let drawn: Vec<qrcode::QrCode> =
            codes.iter().map(|c| qrcode::QrCode::with_error_correction_level(c, qrcode::EcLevel::M).unwrap()).collect();
        let cell = drawn.iter().map(qrcode::QrCode::width).max().unwrap() + 4;
        let (w, h) = ((codes.len() * cell + 4) * module, (cell + 4) * module);
        let mut px = vec![255_u8; w * h];
        for (k, q) in drawn.iter().enumerate() {
            for y in 0..q.width() {
                for x in 0..q.width() {
                    if q[(x, y)] == qrcode::Color::Dark {
                        for dy in 0..module {
                            let row = (4 + y) * module + dy;
                            let left = (4 + k * cell + x) * module;
                            px[row * w + left..row * w + left + module].fill(0);
                        }
                    }
                }
            }
        }
        (w, h, px)
    }

    /// A code's bytes for an unpacked chunk.
    pub fn code_of(data: &[u8]) -> Vec<u8> {
        [&crate::format::MAGIC[..], &140100_u32.to_be_bytes(), &miniz_oxide::deflate::compress_to_vec(data, 6)].concat()
    }

    #[test]
    fn a_picture_of_codes_brings_a_brush_of_each() {
        let a = code_of(&chunk(0, "Pen A", &[], FRESH_A, FRESH_B));
        let b = code_of(&chunk(1, "", &[], FRESH_A, FRESH_B));
        let (w, h, px) = picture_of(&[&a, b"https://example.com/", &b], 3);
        let made = import("brushes.png", &grey_png(w, h, &px));
        let brushes: Vec<(String, Brush)> = fields(&made)
            .map(|(id, v)| {
                assert_eq!(id, 1);
                let f: Vec<(u16, &[u8])> = fields(v).collect();
                (String::from_utf8(f[0].1.to_vec()).unwrap(), load(f[1].1).unwrap())
            })
            .collect();
        assert_eq!(brushes.iter().map(|b| b.0.as_str()).collect::<Vec<_>>(), ["Pen A", UNNAMED]);
        assert_eq!(brushes[1].1.ibis.kind(), Kind::Water);
        // a picture without codes, or no picture, brings none
        assert!(import("white.png", &grey_png(8, 8, &[255; 64])).is_empty());
        assert!(import("x.png", b"not a picture").is_empty());
    }

    /// A PNG of RGBA pixels (`alpha`: with its alpha, else RGB), `w` × `h`.
    fn colour_png(w: usize, h: usize, rgba: &[u8], alpha: bool) -> Vec<u8> {
        let mut out = Vec::new();
        let mut e = png::Encoder::new(&mut out, w as u32, h as u32);
        e.set_color(if alpha { png::ColorType::Rgba } else { png::ColorType::Rgb });
        let px: Vec<u8> = if alpha {
            rgba.to_vec()
        } else {
            rgba.as_chunks::<4>().0.iter().flat_map(|p| [p[0], p[1], p[2]]).collect()
        };
        e.write_header().unwrap().write_image_data(&px).unwrap();
        out
    }

    /// A leaf (an ellipse) `leaf` coloured on `ground`, 40 × 40, RGBA.
    fn leaf(leaf: [u8; 4], ground: [u8; 4]) -> Vec<u8> {
        (0..1600)
            .flat_map(|i| {
                let (x, y) = ((i % 40) as f32 - 19.5, (i / 40) as f32 - 19.5);
                if (x / 16.0).powi(2) + (y / 9.0).powi(2) < 1.0 { leaf } else { ground }
            })
            .collect()
    }

    /// A picture the person attaches stamps its shape however it is drawn: a black leaf on white
    /// (no clear parts: dark is paint), a white leaf on clear and a black leaf on clear (its alpha);
    /// never the square it is drawn on. Its digest is the MD5 of its pixels; inverted, the other
    /// way round.
    #[test]
    fn an_attached_picture_stamps_its_shape_however_it_is_drawn() {
        let cases = [
            ("black on white", leaf([0, 0, 0, 255], [255; 4]), false),
            ("white on clear", leaf([255; 4], [255, 255, 255, 0]), true),
            ("black on clear", leaf([0, 0, 0, 255], [0; 4]), true),
            ("white on black, no alpha", leaf([255; 4], [0, 0, 0, 255]), false),
        ];
        for (what, rgba, alpha) in cases {
            let mut m = attached(&colour_png(40, 40, &rgba, alpha)).unwrap();
            let (middle, corner) = (m.pixels[20 * 40 + 20], m.pixels[0]);
            println!("{what}: middle {middle}, corner {corner}");
            if what.starts_with("white on black") {
                // light on dark without clear parts: dark is paint, so the ground; inverting fixes it
                assert!(middle < 10 && corner > 245, "{what}");
                m.invert();
                assert!(m.inverted && m.pixels[20 * 40 + 20] > 245 && m.pixels[0] < 10);
                assert_eq!(Mask::read(&m.record()), Some(m.clone()));
                continue;
            }
            assert!(middle > 245 && corner < 10, "{what}: the leaf, not a square");
            let decoded = decode(&colour_png(40, 40, &rgba, alpha)).unwrap().2;
            assert_eq!(m.digest, Some(digest(&decoded)), "{what}");
            assert_eq!(Mask::read(&m.record()), Some(m.clone()));
        }
        assert!(attached(b"not a picture").is_none());
    }

    #[test]
    fn its_look_has_its_tips_build_up_and_blend() {
        let b = load(&data_of(&Ibis::read(140100, chunk(0, "", &[], FRESH_A, FRESH_B)).unwrap(), &[None, None, None]))
            .unwrap();
        let look: Vec<(u16, Vec<u8>)> = fields(&b.look()).map(|(i, v)| (i, v.to_vec())).collect();
        assert_eq!(look.iter().filter(|(i, _)| *i == 1).count(), SOFT_TIPS as usize);
        assert!(look.contains(&(2, vec![1])), "constant opacity: built up to its opacity");
        assert!(!look.iter().any(|(i, _)| *i == 9));
        // the hard tip is solid to its rim, the softest fades from its middle
        let hard = round_tip(0);
        let soft = round_tip(SOFT_TIPS - 1);
        let mid = (TIP_SIDE * (TIP_SIDE / 2) + TIP_SIDE / 2) as usize;
        let near_rim = (TIP_SIDE * (TIP_SIDE / 2) + TIP_SIDE - 3) as usize;
        assert!(hard.pixels[mid] == 255 && hard.pixels[near_rim] > 200);
        assert!(soft.pixels[mid] > 240 && soft.pixels[near_rim] < 10);
        // a Watercolor brush moves paint and wants the colours under its start
        let w = load(&data_of(&Ibis::read(140100, chunk(1, "", &[], FRESH_A, FRESH_B)).unwrap(), &[None, None, None]))
            .unwrap();
        let look: Vec<u16> = fields(&w.look()).map(|(i, _)| i).collect();
        assert!(look.contains(&9) && look.contains(&11));
        assert_eq!(app_blend(6), None);
        assert_eq!(app_blend(2), Some(1));
        assert_eq!(app_blend(37), Some(25));
    }

    /// A brush with anti-aliasing off has a hard round tip: every pixel of it paints fully or not
    /// at all, a round (its painted share of its square about π / 4, not a square's whole); with it
    /// on, the tip's rim is smoothed. The softer tips (its blur) stay as they are.
    #[test]
    fn without_anti_aliasing_its_tip_is_a_hard_round() {
        let tip = |a: u32| {
            let b = load(&data_of(&Ibis::read(140100, chunk(0, "", &[], a, FRESH_B)).unwrap(), &[None, None, None]))
                .unwrap();
            let tips: Vec<Mask> =
                fields(&b.look()).filter(|(i, _)| *i == 1).map(|(_, v)| Mask::read(v).unwrap()).collect();
            assert_eq!(tips.len(), SOFT_TIPS as usize);
            assert_eq!(tips[1..], (1..SOFT_TIPS).map(round_tip).collect::<Vec<_>>()[..]);
            tips[0].clone()
        };
        let (hard, smooth) = (tip(FRESH_A & !switch::ANTI_ALIASING), tip(FRESH_A));
        let between = |m: &Mask| m.pixels.iter().filter(|&&v| v != 0 && v != 255).count();
        let share = hard.pixels.iter().filter(|&&v| v == 255).count() as f32 / hard.pixels.len() as f32;
        println!("rim pixels: {} hard, {} smooth; painted share {share:.3}", between(&hard), between(&smooth));
        assert_eq!(between(&hard), 0, "all or nothing");
        assert!(between(&smooth) > 100, "anti-aliased: its rim smoothed");
        assert!((share - std::f32::consts::FRAC_PI_4).abs() < 0.02, "a round, not a square: {share}");
    }
}
