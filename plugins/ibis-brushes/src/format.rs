//! A brush code's bytes: `IPBZ`, the version of the app that wrote it (a big-endian u32, 140100 for
//! 14.1.0) and its settings packed with raw DEFLATE. Unpacked, they are one chunk: a u32 kind, the
//! body's length, the body, and the chunk's length again, negated. The body is big-endian numbers
//! in a fixed order, a name (a u16 byte count and Java's modified UTF-8, a u16 0 after it when it
//! isn't empty) and more numbers after it; later versions add to the end. Pictures are named only
//! by the MD5 of their pixels (one white pixel's for none).
//!
//! A brush is kept as its unpacked chunk, and each setting is read from (and written to) its place
//! in it ([`SETTINGS`]), so a brush edited in the studio is the same bytes with those numbers
//! changed, and can be packed into a code again.

/// What a code starts with.
pub const MAGIC: &[u8; 4] = b"IPBZ";
/// The kind of the chunk a brush is.
const BRUSH_CHUNK: u32 = 0x0100_0202;
/// The most a code unpacks to (a brush is under 1 KB).
pub const MOST_UNPACKED: usize = 64 << 10;
/// The MD5 of one white pixel (`ff ff ff ff`): a picture of none.
pub const NO_PICTURE: [u8; 16] =
    [0xa5, 0x4f, 0x00, 0x41, 0xa9, 0xe1, 0x5b, 0x05, 0x0f, 0x25, 0xc4, 0x63, 0xf1, 0xdb, 0x74, 0x49];
/// The most points a curve may have.
const MOST_POINTS: u32 = 256;
/// Where the name starts in the unpacked chunk.
const NAME_AT: usize = 0xc4;

/// Where a setting is kept: at an offset of the fixed part, a number of bytes after the name ends,
/// or as one of the eight numbers version 14.1 adds at the end.
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum At {
    Fixed(usize),
    AfterName(usize),
    Late(usize),
}

/// A setting a brush has: its key, its place, its range, and what it is when the code is too old
/// to have it.
#[derive(Clone, Copy, Debug)]
pub struct Setting {
    pub key: &'static str,
    pub at: At,
    pub least: f32,
    pub most: f32,
    pub missing: f32,
}

const fn s(key: &'static str, at: At, least: f32, most: f32, missing: f32) -> Setting {
    Setting { key, at, least, most, missing }
}

use At::{AfterName as N, Fixed as F, Late as L};

/// Every number setting, where exports with one control changed at a time put it.
pub const SETTINGS: &[Setting] = &[
    s("thickness", F(0x14), 0.1, 16384.0, 10.0),
    s("max_thickness", F(0x18), 1.0, 16384.0, 1000.0),
    s("start_thickness", F(0x1c), 0.0, 2.0, 1.0),
    s("end_thickness", F(0x20), 0.0, 2.0, 1.0),
    s("start_opacity", F(0x24), 0.01, 2.0, 1.0),
    s("end_opacity", F(0x28), 0.01, 2.0, 1.0),
    s("angle", F(0x2c), 0.0, 360.0, 0.0),
    s("spacing", F(0x30), 0.01, 2.0, 0.1),
    s("pattern_opacity", F(0x34), 0.0, 1.0, 1.0),
    s("pressure_thickness", F(0x3c), -2.0, 2.0, 0.0),
    s("pressure_opacity", F(0x40), -2.0, 2.0, 0.0),
    s("jitter_angle", F(0x44), 0.0, 1.0, 0.0),
    s("jitter_opacity", F(0x48), 0.0, 1.0, 0.0),
    s("jitter_thickness", F(0x4c), 0.0, 1.0, 0.0),
    s("opacity", F(0x54), 0.0, 1.0, 1.0),
    s("jitter_position", F(0x58), 0.0, 20.0, 0.0),
    s("jitter_spacing", F(0x5c), 0.0, 1.0, 0.0),
    s("jitter_hue", F(0x60), 0.0, 1.0, 0.0),
    s("jitter_saturation", F(0x64), 0.0, 1.0, 0.0),
    s("jitter_brightness", F(0x68), -1.0, 1.0, 0.0),
    s("colour_mix", F(0x6c), 0.0, 1.0, 0.0),
    s("wetness", F(0x70), 0.0, 1.0, 0.0),
    s("dragging", F(0x74), 0.0, 1.0, 0.0),
    s("speed_thickness", F(0x78), -2.0, 2.0, 0.0),
    s("speed_opacity", F(0x7c), -2.0, 2.0, 0.0),
    s("speed_blur", F(0x80), -2.0, 2.0, 0.0),
    s("pressure_blur", F(0x84), -2.0, 2.0, 0.0),
    s("texture_scale", F(0x88), 0.01, 10.0, 1.0),
    s("texture_angle", F(0x8c), 0.0, 360.0, 0.0),
    s("texture_opacity", F(0x90), 0.0, 1.0, 0.0),
    s("texture_moving", F(0x94), 0.0, 1.0, 0.0),
    s("min_thickness", F(0x98), 0.0, 16384.0, 0.3),
    s("shadow_size", N(6), 0.0, 100.0, 0.5),
    s("particle_size", N(10), 0.0, 100.0, 0.05),
    s("particle_density", N(14), 1.0, 100.0, 5.0),
    s("particle_deviation", N(18), -1.0, 1.0, 0.0),
    s("start_blur", N(22), 0.0, 1.0, 0.0),
    s("middle_blur", N(26), 0.0, 1.0, 0.0),
    s("end_blur", N(30), 0.0, 1.0, 0.0),
    s("blur_degree", N(54), 0.0, 1.0, 0.0),
    s("jitter_blur", N(58), 0.0, 1.0, 0.0),
    s("shadow_angle", N(62), 0.0, 360.0, 0.0),
    s("shadow_distance", N(66), 0.0, 100.0, 0.0),
    s("aspect", N(70), -1.0, 1.0, 0.0),
    s("dot", N(74), 0.0, 1.0, 0.0),
    s("texture_lower_limit", N(78), 0.0, 0.5, 0.0),
    s("start_duration", L(0), 0.0, 5.0, 1.0),
    s("end_duration", L(1), 0.0, 5.0, 1.0),
    s("fade_start_length", L(5), 0.0, 1.0, 0.4),
    s("fade_end_length", L(6), 0.0, 1.0, 0.4),
];

/// The blend mode's u16 and the colour's u32, after the name.
const BLEND_AT: usize = 0;
const COLOUR_AT: usize = 2;
/// The blur shape's digest and the second word of switches, after the name.
const BLUR_SHAPE_AT: usize = 34;
const SWITCHES_B_AT: usize = 82;
/// Where the curves start, after the name (16 bytes from 13.0 before them).
const CURVES_AT: usize = 102;
/// The version whose brushes end with the eight numbers [`At::Late`] places are among.
const LATE_VERSION: u32 = 140100;

/// Switches A (the u32 at 0x38) and B (after the seven numbers past the blur shape), by bit.
pub mod switch {
    /// Anti-aliasing: off, the brush lays hard, pixel-stepped edges (on in a fresh copy).
    pub const ANTI_ALIASING: u32 = 1 << 0;
    pub const FOLLOWING_ROTATION: u32 = 1 << 1;
    /// Spacing for less than 3 px: a dab thinner than 3 px is spaced as if 3 px across.
    pub const THIN_SPACING: u32 = 1 << 3;
    /// Max spacing for 30 px: a dab thicker than 30 px is spaced as if 30 px across.
    pub const SPACING_UPPER_LIMIT: u32 = 1 << 9;
    pub const JITTER_COLOUR_PER_STROKE: u32 = 1 << 11;
    pub const JITTER_COLOUR_PER_ENDPOINT: u32 = 1 << 10;
    pub const SCATTER: u32 = 1 << 16;
    pub const COLOUR_PER_PARTICLE: u32 = 1 << 18;
    pub const ABSOLUTE_PARTICLE: u32 = 1 << 19;
    pub const ABSOLUTE_SHADOW: u32 = 1 << 24;
    pub const TEXTURE_INVERT: u32 = 1 << 22;
    pub const SELECT_SHADOW_COLOUR: u32 = 1 << 25;
    pub const CONSTANT_OPACITY: u32 = 1 << 27;
    /// B.
    pub const THICKNESS_PER_PARTICLE: u32 = 1 << 2;
    pub const POSITION_VERTICAL: u32 = 1 << 3;
    pub const FILL_WITH_CURRENT: u32 = 1 << 5;
    pub const THICKNESS_CURVE: u32 = 1 << 10;
    pub const OPACITY_CURVE: u32 = 1 << 11;
}

/// A brush type.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Kind {
    Mono,
    Water,
    Double,
    /// A pattern drawn in its own colours.
    Colour,
    Other(u16),
}

/// A brush as its code has it: the version that wrote it and its unpacked chunk, with where its
/// name ends and (from 14.0) where its curves end.
#[derive(Clone, Debug, PartialEq)]
pub struct Ibis {
    pub version: u32,
    pub data: Vec<u8>,
    name_end: usize,
    late_at: Option<usize>,
    pub name: String,
    /// The pressure curves of its thickness and its opacity, each from (0, 0) as they leave them.
    pub curves: Vec<Vec<(f32, f32)>>,
}

fn be16(d: &[u8], at: usize) -> Option<u16> {
    Some(u16::from_be_bytes(*d.get(at..)?.first_chunk::<2>()?))
}

fn be32(d: &[u8], at: usize) -> Option<u32> {
    Some(u32::from_be_bytes(*d.get(at..)?.first_chunk::<4>()?))
}

fn f32_at(d: &[u8], at: usize) -> Option<f32> {
    be32(d, at).map(f32::from_bits).filter(|v| v.is_finite())
}

/// `bytes` unpacked (raw DEFLATE): the app's utilities in the app, the code here elsewhere.
pub fn inflate(bytes: &[u8]) -> Option<Vec<u8>> {
    #[cfg(target_arch = "wasm32")]
    let unpacked = crate::utilities::inflate(bytes);
    #[cfg(not(target_arch = "wasm32"))]
    let unpacked = miniz_oxide::inflate::decompress_to_vec_with_limit(bytes, MOST_UNPACKED).ok();
    unpacked.filter(|d| d.len() <= MOST_UNPACKED)
}

impl Ibis {
    /// The brush in a code's bytes; none if they aren't one.
    pub fn read_code(bytes: &[u8]) -> Option<Ibis> {
        let rest = bytes.strip_prefix(MAGIC)?;
        let (version, packed) = rest.split_first_chunk::<4>()?;
        Ibis::read(u32::from_be_bytes(*version), inflate(packed)?)
    }

    /// A brush from its unpacked chunk; none if it doesn't hold together.
    pub fn read(version: u32, data: Vec<u8>) -> Option<Ibis> {
        if be32(&data, 0)? != BRUSH_CHUNK {
            return None;
        }
        let length = be32(&data, 4)? as usize;
        let end = length.checked_add(8)?;
        let closing = i64::from(be32(&data, end)? as i32);
        if closing != -(length as i64 + 8) || data.len() != end + 4 || end < NAME_AT + 2 {
            return None;
        }
        let count = usize::from(be16(&data, NAME_AT)?);
        let text = data.get(NAME_AT + 2..NAME_AT + 2 + count)?;
        let mut name_end = NAME_AT + 2 + count;
        if count > 0 {
            if be16(&data, name_end)? != 0 {
                return None;
            }
            name_end += 2;
        }
        // the colour at least must be there
        if end < name_end + 6 {
            return None;
        }
        let mut b = Ibis { version, name: modified_utf8(text), data, name_end, late_at: None, curves: Vec::new() };
        // the curves, from 14.0; then a word, then 14.1's eight numbers
        let mut at = name_end + CURVES_AT;
        for _ in 0..2 {
            let Some(n) = be32(&b.data, at).filter(|&n| n > 0 && n <= MOST_POINTS && at + 4 + 8 * n as usize <= end)
            else {
                break;
            };
            let points = (0..n as usize)
                .map(|i| {
                    let x = f32_at(&b.data, at + 4 + 8 * i).unwrap_or(0.0).clamp(0.0, 1.0);
                    let y = f32_at(&b.data, at + 8 + 8 * i).unwrap_or(0.0);
                    (x, (1.0 - y).clamp(0.0, 1.0))
                })
                .collect();
            b.curves.push(points);
            at += 4 + 8 * n as usize;
        }
        if b.curves.len() == 2 && at + 4 + 32 <= end {
            b.late_at = Some(at + 4);
        }
        Some(b)
    }

    /// The chunk's end: where its closing word starts.
    fn end(&self) -> usize {
        self.data.len().saturating_sub(4)
    }

    /// The brush as 14.1 keeps it, for one an older version wrote: its chunk carried on with each
    /// part it ends before as a fresh brush has it (13.0's 16 bytes, 14.0's two straight curves and
    /// the word after them, 14.1's eight numbers at what [`Ibis::get`] reads without them), so it
    /// reads and draws as before and every setting has a place. None when it has them already, or
    /// when it ends where no version's brush ends (before 13.0 they end 86 bytes after the name,
    /// in 13 at the curves, in 14.0 a word after them).
    fn grown(&self) -> Option<Ibis> {
        if self.late_at.is_some() {
            return None;
        }
        let (end, curves_at) = (self.end(), self.name_end + CURVES_AT);
        let curves_end = curves_at + self.curves.iter().map(|c| 4 + 8 * c.len()).sum::<usize>();
        let mut tail = Vec::new();
        if self.curves.is_empty() && (end == curves_at - 16 || end == curves_at) {
            if end < curves_at {
                tail.extend_from_slice(&[0; 16]);
            }
            for _ in 0..2 {
                tail.extend_from_slice(&2_u32.to_be_bytes());
                // (0, 0) to (1, 1), each point's height kept upside down
                for v in [0.0_f32, 1.0, 1.0, 0.0] {
                    tail.extend_from_slice(&v.to_be_bytes());
                }
            }
            tail.extend_from_slice(&[0; 4]);
        } else if self.curves.len() == 2 && end == curves_end {
            tail.extend_from_slice(&[0; 4]);
        } else if !(self.curves.len() == 2 && end == curves_end + 4) {
            return None;
        }
        for i in 0..8 {
            let missing = SETTINGS.iter().find(|s| s.at == At::Late(i)).map_or(0.0, |s| s.missing);
            tail.extend_from_slice(&missing.to_be_bytes());
        }
        let mut d = self.data.get(..end)?.to_vec();
        d.extend_from_slice(&tail);
        let length = i32::try_from(d.len() - 8).ok()?;
        d[4..8].copy_from_slice(&length.to_be_bytes());
        d.extend_from_slice(&(-(length + 8)).to_be_bytes());
        Ibis::read(self.version.max(LATE_VERSION), d).filter(|b| b.late_at.is_some())
    }

    fn place(&self, at: At) -> Option<usize> {
        let place = match at {
            At::Fixed(o) => o,
            At::AfterName(o) => self.name_end + o,
            At::Late(i) => self.late_at? + 4 * i,
        };
        (place + 4 <= self.end()).then_some(place)
    }

    /// Setting `key`'s value (what it is when the code is too old to have it; 0 for no such key).
    pub fn get(&self, key: &str) -> f32 {
        let Some(s) = SETTINGS.iter().find(|s| s.key == key) else { return 0.0 };
        self.place(s.at).and_then(|p| f32_at(&self.data, p)).unwrap_or(s.missing)
    }

    /// Sets setting `key` to `value`, within its range; whether the code has a place for it. One of
    /// 14.1's numbers set on a brush an older version wrote carries the brush on to 14.1's layout
    /// first ([`Ibis::grown`]), as the app keeps an older brush once it is changed.
    pub fn set(&mut self, key: &str, value: f32) -> bool {
        let Some(s) = SETTINGS.iter().find(|s| s.key == key) else { return false };
        if matches!(s.at, At::Late(_))
            && self.late_at.is_none()
            && let Some(grown) = self.grown()
        {
            *self = grown;
        }
        let Some(p) = self.place(s.at) else { return false };
        let v = if value.is_finite() { value.clamp(s.least, s.most) } else { s.missing };
        self.data[p..p + 4].copy_from_slice(&v.to_be_bytes());
        true
    }

    pub fn kind(&self) -> Kind {
        match be16(&self.data, 0x0a).unwrap_or(0) {
            0 => Kind::Mono,
            1 => Kind::Water,
            2 => Kind::Double,
            3 => Kind::Colour,
            n => Kind::Other(n),
        }
    }

    pub fn set_kind(&mut self, kind: u16) {
        self.data[0x0a..0x0c].copy_from_slice(&kind.min(2).to_be_bytes());
    }

    pub fn switches(&self) -> u32 {
        be32(&self.data, 0x38).unwrap_or(0)
    }

    pub fn switches_b(&self) -> u32 {
        let p = self.name_end + SWITCHES_B_AT;
        if p + 4 <= self.end() { be32(&self.data, p).unwrap_or(0) } else { 0 }
    }

    /// Turns bit `bit` of switches A (or B) on or off.
    pub fn set_switch(&mut self, b: bool, bit: u32, on: bool) {
        let p = if b { self.name_end + SWITCHES_B_AT } else { 0x38 };
        if p + 4 > self.end() {
            return;
        }
        let w = be32(&self.data, p).unwrap_or(0);
        let w = if on { w | bit } else { w & !bit };
        self.data[p..p + 4].copy_from_slice(&w.to_be_bytes());
    }

    /// The blend mode, by the app's number (0 normal).
    pub fn blend(&self) -> u16 {
        be16(&self.data, self.name_end + BLEND_AT).unwrap_or(0)
    }

    pub fn set_blend(&mut self, blend: u16) {
        let p = self.name_end + BLEND_AT;
        self.data[p..p + 2].copy_from_slice(&blend.to_be_bytes());
    }

    /// The colour it keeps (red, green, blue, alpha): a Double brush's body.
    pub fn colour(&self) -> [u8; 4] {
        be32(&self.data, self.name_end + COLOUR_AT).unwrap_or(u32::MAX).to_be_bytes()
    }

    /// The pictures it names by digest: its pattern, its texture, its blur shape (none for none).
    pub fn pictures(&self) -> [Option<[u8; 16]>; 3] {
        let digest = |at: usize| {
            (be32(&self.data, at) == Some(16))
                .then(|| self.data.get(at + 4..at + 20)?.try_into().ok())
                .flatten()
                .filter(|d: &[u8; 16]| *d != NO_PICTURE)
        };
        let shape = self.name_end + BLUR_SHAPE_AT;
        [digest(0x9c), digest(0xb0), if shape + 20 <= self.end() { digest(shape) } else { None }]
    }

    /// The brush named `name` (empty: none, as one keeping its base brush's name): the same chunk
    /// with the name's bytes in place of the old; none if the name is too long for one.
    pub fn renamed(&self, name: &str) -> Option<Ibis> {
        let text = to_modified_utf8(name);
        let count = u16::try_from(text.len()).ok()?;
        let mut d = self.data.get(..NAME_AT)?.to_vec();
        d.extend_from_slice(&count.to_be_bytes());
        d.extend_from_slice(&text);
        if !text.is_empty() {
            d.extend_from_slice(&[0, 0]);
        }
        d.extend_from_slice(self.data.get(self.name_end..self.end())?);
        let length = i32::try_from(d.len() - 8).ok()?;
        d[4..8].copy_from_slice(&length.to_be_bytes());
        d.extend_from_slice(&(-(length + 8)).to_be_bytes());
        Ibis::read(self.version, d)
    }

    /// The pressure curve of its thickness (0) or its opacity (1), if it is on.
    pub fn curve(&self, which: usize) -> Option<&[(f32, f32)]> {
        let bit = if which == 0 { switch::THICKNESS_CURVE } else { switch::OPACITY_CURVE };
        (self.switches_b() & bit != 0).then(|| self.curves.get(which).map(Vec::as_slice)).flatten()
    }
}

/// A string as Java's modified UTF-8: each UTF-16 unit on its own (a character past the first
/// 65536 as its two halves, three bytes each), and a nul as two bytes.
fn to_modified_utf8(text: &str) -> Vec<u8> {
    let mut out = Vec::with_capacity(text.len());
    for u in text.encode_utf16() {
        match u {
            1..=0x7f => out.push(u as u8),
            0 | 0x80..=0x7ff => out.extend_from_slice(&[0xc0 | (u >> 6) as u8, 0x80 | (u & 0x3f) as u8]),
            _ => out.extend_from_slice(&[
                0xe0 | (u >> 12) as u8,
                0x80 | ((u >> 6) & 0x3f) as u8,
                0x80 | (u & 0x3f) as u8,
            ]),
        }
    }
    out
}

/// Java's modified UTF-8 as a string: UTF-8 but for a character past the first 65536, written as
/// its two UTF-16 halves of three bytes each. Anything else that isn't UTF-8 comes as U+FFFD.
fn modified_utf8(bytes: &[u8]) -> String {
    let mut units: Vec<u16> = Vec::with_capacity(bytes.len());
    let mut rest = bytes;
    while let Some((&b, tail)) = rest.split_first() {
        let c = |i: usize| tail.get(i).copied().filter(|c| c & 0xc0 == 0x80).map(|c| u16::from(c & 0x3f));
        let (unit, used) = match b {
            0x00..=0x7f => (u16::from(b), 1),
            0xc0..=0xdf => c(0).map_or((0xfffd, 1), |c0| ((u16::from(b & 0x1f) << 6) | c0, 2)),
            0xe0..=0xef => match (c(0), c(1)) {
                (Some(c0), Some(c1)) => ((u16::from(b & 0x0f) << 12) | (c0 << 6) | c1, 3),
                _ => (0xfffd, 1),
            },
            0xf0..=0xf7 => match rest.get(..4).and_then(|f| std::str::from_utf8(f).ok()).and_then(|s| s.chars().next())
            {
                Some(ch) => {
                    let mut pair = [0u16; 2];
                    units.extend_from_slice(ch.encode_utf16(&mut pair));
                    rest = rest.get(4..).unwrap_or_default();
                    continue;
                }
                None => (0xfffd, 1),
            },
            _ => (0xfffd, 1),
        };
        units.push(unit);
        rest = rest.get(used..).unwrap_or_default();
    }
    String::from_utf16_lossy(&units)
}

#[cfg(test)]
pub mod tests {
    use super::*;

    /// The unpacked chunk of a code as version 14.1.0 writes one, as exports with one control
    /// changed at a time showed it: `kind`, `name`, numbers by their place, the rest as a fresh copy
    /// of a hard pen has them (30 px, spacing 0.22, pressure on its thickness).
    pub fn chunk(kind: u16, name: &str, set: &[(At, f32)], switches_a: u32, switches_b: u32) -> Vec<u8> {
        let mut d = vec![0_u8; NAME_AT];
        let put = |d: &mut Vec<u8>, at: usize, b: &[u8]| d[at..at + b.len()].copy_from_slice(b);
        put(&mut d, 0x08, &2_u16.to_be_bytes());
        put(&mut d, 0x0a, &kind.to_be_bytes());
        put(&mut d, 0x0c, &10000_u32.to_be_bytes());
        put(&mut d, 0x10, &1_u32.to_be_bytes());
        put(&mut d, 0x38, &switches_a.to_be_bytes());
        let none = [&16_u32.to_be_bytes()[..], &NO_PICTURE].concat();
        put(&mut d, 0x9c, &none);
        put(&mut d, 0xb0, &none);
        let name = name.as_bytes();
        d.extend_from_slice(&(name.len() as u16).to_be_bytes());
        d.extend_from_slice(name);
        if !name.is_empty() {
            d.extend_from_slice(&[0, 0]);
        }
        // blend 0, white; after the name, its numbers, the blur shape, more numbers, switches B, 13.0's
        // words, the curves, a word, 14.1's numbers
        d.extend_from_slice(&[0, 0, 0xff, 0xff, 0xff, 0xff]);
        d.extend_from_slice(&[0; 28]);
        d.extend_from_slice(&none);
        d.extend_from_slice(&[0; 28]);
        d.extend_from_slice(&switches_b.to_be_bytes());
        d.extend_from_slice(&[0; 16]);
        for _ in 0..2 {
            d.extend_from_slice(&2_u32.to_be_bytes());
            for v in [0.0_f32, 1.0, 1.0, 0.0] {
                d.extend_from_slice(&v.to_be_bytes());
            }
        }
        d.extend_from_slice(&[0; 4 + 32]);
        let length = d.len() as i32 - 8;
        put(&mut d, 0, &BRUSH_CHUNK.to_be_bytes());
        put(&mut d, 4, &length.to_be_bytes());
        d.extend_from_slice(&(-(length + 8)).to_be_bytes());
        let mut b = Ibis::read(140100, d).unwrap();
        for s in SETTINGS {
            b.set(s.key, s.missing);
        }
        for (key, v) in [("thickness", 30.0), ("max_thickness", 30.0), ("spacing", 0.22), ("pressure_thickness", 1.0)] {
            b.set(key, v);
        }
        for &(at, v) in set {
            let key = SETTINGS.iter().find(|s| s.at == at).unwrap().key;
            b.set(key, v);
        }
        b.data
    }

    /// A fresh copy's switches: anti-aliasing and constant opacity among them; B's bit 9.
    pub const FRESH_A: u32 = 0xa820_021d;
    pub const FRESH_B: u32 = 0x200;

    /// Chunk `d` as a version before 14.1 writes it: cut `after_name` bytes after its name, its
    /// lengths made right.
    pub fn older(d: &[u8], after_name: usize) -> Vec<u8> {
        let count = usize::from(be16(d, NAME_AT).unwrap());
        let name_end = NAME_AT + 2 + count + if count > 0 { 2 } else { 0 };
        let mut d = d[..name_end + after_name].to_vec();
        let length = d.len() as i32 - 8;
        d[4..8].copy_from_slice(&length.to_be_bytes());
        d.extend_from_slice(&(-(length + 8)).to_be_bytes());
        d
    }

    /// Where the brushes of versions before 14.1 end after their name, as the codes users shared
    /// do: 86 bytes on (8.0 to 12.1), 102 (13.1), 146 (14.0: the curves and a word).
    pub const OLDER: [(u32, usize); 3] = [(120101, 86), (130109, 102), (140002, 146)];

    /// A brush an older version wrote has no place for 14.1's numbers (its ends' durations, its
    /// fade's lengths): setting one carries it on to 14.1's layout, the very bytes a fresh 14.1
    /// brush has but for the number set, every other setting read as before and its curves off as
    /// they were. Any other setting leaves its layout alone, and so does a chunk that ends where no
    /// version's brush ends.
    #[test]
    fn an_older_brush_takes_fourteen_one_s_numbers_grown_into_its_layout() {
        let fresh = chunk(0, "", &[], FRESH_A, FRESH_B);
        for (version, after_name) in OLDER {
            let old = Ibis::read(version, older(&fresh, after_name)).unwrap();
            assert_eq!((old.late_at, old.get("end_duration")), (None, 1.0), "{version}");
            for (key, i, v) in [("end_duration", 1, 1.43), ("start_duration", 0, 2.5), ("fade_end_length", 6, 0.75)] {
                let mut b = old.clone();
                assert!(b.set(key, v), "{version}: {key}");
                assert_eq!((b.get(key), b.version), (v, 140100), "{version}: {key}");
                assert_eq!(b.data, chunk(0, "", &[(At::Late(i), v)], FRESH_A, FRESH_B), "{version}: {key}");
                for s in SETTINGS.iter().filter(|s| s.key != key) {
                    assert_eq!(b.get(s.key).to_bits(), old.get(s.key).to_bits(), "{version}: {key} moved {}", s.key);
                }
                assert_eq!((b.switches(), b.switches_b()), (old.switches(), old.switches_b()));
                assert_eq!((b.curve(0), b.curve(1)), (None, None), "{version}: its curves off");
                assert_eq!(Ibis::read(b.version, b.data.clone()).as_ref(), Some(&b), "{version}: reads back");
            }
            let mut b = old.clone();
            assert!(b.set("end_blur", 0.5));
            assert_eq!((b.data.len(), b.version), (old.data.len(), version), "{version}: as it was laid out");
        }
        let odd = Ibis::read(130109, older(&fresh, 90)).unwrap();
        let mut b = odd.clone();
        assert!(!b.set("end_duration", 1.43));
        assert_eq!(b, odd);
    }

    #[test]
    fn each_setting_reads_from_where_the_app_puts_it_and_only_there() {
        let fresh = Ibis::read(140100, chunk(0, "", &[], FRESH_A, FRESH_B)).unwrap();
        assert_eq!(fresh.get("opacity"), 1.0);
        assert_eq!(fresh.get("pressure_thickness"), 1.0);
        assert_eq!(fresh.get("pressure_opacity"), 0.0);
        for s in SETTINGS {
            let v = (s.least + s.most) * 0.5 + 0.01;
            let moved = Ibis::read(140100, chunk(0, "", &[(s.at, v)], FRESH_A, FRESH_B)).unwrap();
            assert!((moved.get(s.key) - v).abs() < 1e-4, "{}", s.key);
            for other in SETTINGS.iter().filter(|o| o.key != s.key) {
                assert_eq!(moved.get(other.key), fresh.get(other.key), "{} moved {}", s.key, other.key);
            }
        }
        // the places themselves, as the exports showed them
        let at = |key: &str| SETTINGS.iter().find(|s| s.key == key).unwrap().at;
        assert_eq!(at("opacity"), At::Fixed(0x54));
        assert_eq!(at("pattern_opacity"), At::Fixed(0x34));
        assert_eq!(at("pressure_thickness"), At::Fixed(0x3c));
        assert_eq!(at("pressure_opacity"), At::Fixed(0x40));
        assert_eq!(
            ["jitter_position", "jitter_thickness", "jitter_opacity", "jitter_spacing", "jitter_angle"].map(at),
            [0x58, 0x4c, 0x48, 0x5c, 0x44].map(At::Fixed)
        );
    }

    #[test]
    fn a_name_and_what_comes_after_it_read_whole() {
        let b = Ibis::read(140100, chunk(2, "Slz\u{1f33f}", &[(At::AfterName(6), 0.26)], FRESH_A, FRESH_B)).unwrap();
        assert_eq!(b.name, "Slz\u{1f33f}");
        assert_eq!(b.kind(), Kind::Double);
        assert!((b.get("shadow_size") - 0.26).abs() < 1e-6);
        assert_eq!(b.colour(), [255; 4]);
        assert_eq!(b.pictures(), [None; 3]);
        assert_eq!(b.curves.len(), 2);
        assert_eq!(b.get("start_duration"), 1.0);
        assert_eq!(b.curve(0), None, "off until switched on");
    }

    #[test]
    fn a_brush_renamed_keeps_every_setting_and_reads_its_new_name() {
        let b = Ibis::read(140100, chunk(2, "Old", &[(At::AfterName(6), 0.26), (At::Late(1), 0.45)], FRESH_A, FRESH_B))
            .unwrap();
        for name in ["", "Ink \u{1f33f} pen", "a\0b", "Ünïcode"] {
            let r = b.renamed(name).unwrap();
            assert_eq!(r.name, name);
            for s in SETTINGS {
                assert_eq!(r.get(s.key).to_bits(), b.get(s.key).to_bits(), "{name}: {}", s.key);
            }
            assert_eq!(
                (r.kind(), r.blend(), r.colour(), r.switches_b()),
                (b.kind(), b.blend(), b.colour(), b.switches_b())
            );
            assert_eq!((r.pictures(), &r.curves), (b.pictures(), &b.curves));
            // and back, the same bytes
            assert_eq!(r.renamed("Old").unwrap(), b);
        }
        // an emoji is two halves of three bytes each, as the app writes it
        assert_eq!(to_modified_utf8("\u{1f44c}"), [0xed, 0xa0, 0xbd, 0xed, 0xb1, 0x8c]);
    }

    /// What changed from brush `a` to `b`: each setting, switch and part, and any byte that changed
    /// in none of the places known (`stray@offset`), when their chunks are as long.
    fn changes(a: &Ibis, b: &Ibis) -> Vec<String> {
        let mut out = Vec::new();
        let mut known = vec![false; b.data.len()];
        let mut cover = |at: usize, n: usize| known.iter_mut().skip(at).take(n).for_each(|k| *k = true);
        for s in SETTINGS {
            let (x, y) = (a.get(s.key), b.get(s.key));
            if x.to_bits() != y.to_bits() {
                out.push(format!("{} {x}->{y}", s.key));
            }
            if let Some(p) = b.place(s.at) {
                cover(p, 4);
            }
        }
        for (w, x, y) in [("a", a.switches(), b.switches()), ("b", a.switches_b(), b.switches_b())] {
            for bit in (0..32).filter(|bit| (x ^ y) & (1 << bit) != 0) {
                out.push(format!("{w}{bit} {}", if y & (1 << bit) != 0 { "on" } else { "off" }));
            }
        }
        cover(0x38, 4);
        cover(b.name_end + SWITCHES_B_AT, 4);
        cover(0x0a, 2);
        cover(b.name_end + BLEND_AT, 2);
        cover(b.name_end + COLOUR_AT, 4);
        for at in [0x9c, 0xb0, b.name_end + BLUR_SHAPE_AT] {
            cover(at, 20);
        }
        if let Some(late) = b.late_at {
            cover(late - 4, 4 + 32);
        }
        cover(b.name_end + CURVES_AT, b.late_at.map_or(0, |l| l - 4 - (b.name_end + CURVES_AT)));
        // 14.1's numbers no setting reads (the stabilizer's: the real-time strengths, 3 and 4, are
        // whole numbers), and the word before them
        if let (Some(la), Some(lb)) = (a.late_at, b.late_at) {
            for i in [2, 3, 4, 7] {
                let (x, y) = (be32(&a.data, la + 4 * i), be32(&b.data, lb + 4 * i));
                let shown = |v: Option<u32>| match (i, v) {
                    (3 | 4, Some(n)) => n.to_string(),
                    (_, v) => format!("{:?}", v.map(f32::from_bits)),
                };
                if x != y {
                    out.push(format!("late{i} {}->{}", shown(x), shown(y)));
                }
            }
            if be32(&a.data, la - 4) != be32(&b.data, lb - 4) {
                out.push("word before 14.1's".to_owned());
            }
        }
        if a.kind() != b.kind() {
            out.push(format!("kind {:?}->{:?}", a.kind(), b.kind()));
        }
        if a.blend() != b.blend() {
            out.push(format!("blend {}->{}", a.blend(), b.blend()));
        }
        if a.colour() != b.colour() {
            out.push(format!("colour {:?}->{:?}", a.colour(), b.colour()));
        }
        if a.name != b.name {
            out.push(format!("name {:?}->{:?}", a.name, b.name));
        }
        if a.pictures() != b.pictures() {
            out.push("pictures".to_owned());
        }
        if a.curves != b.curves {
            out.push(format!("curves {:?}->{:?}", a.curves, b.curves));
        }
        if a.data.len() == b.data.len() {
            for (i, (x, y)) in a.data.iter().zip(&b.data).enumerate().skip(8) {
                if x != y && !known[i] && i < b.end() {
                    out.push(format!("stray@{i:#x}"));
                }
            }
        }
        out
    }

    /// With `IBIS_KNOWN=<folder>`, exports kept outside the repository (`log.txt` naming each in the
    /// order they were made, `bin/<name>.bin` its code's bytes): each reads, packs into a code again
    /// and reads back the same, and what changed from the one before it is printed for checking
    /// against the control its name says was changed; a byte changed in no known place fails.
    #[test]
    fn known_exports_read_pack_again_and_change_only_their_control() {
        let Some(dir) = std::env::var_os("IBIS_KNOWN").map(std::path::PathBuf::from) else { return };
        let log = std::fs::read_to_string(dir.join("log.txt")).unwrap();
        let (mut last, mut read, mut stray) = (None::<Ibis>, 0, Vec::new());
        for line in log.lines() {
            let tag = line.split_whitespace().next().unwrap_or_default();
            let Ok(bytes) = std::fs::read(dir.join("bin").join(format!("{tag}.bin"))) else { continue };
            let ibis = Ibis::read_code(&bytes).unwrap_or_else(|| panic!("{tag} doesn't read"));
            let again = Ibis::read_code(&crate::export::code(&ibis)).unwrap();
            assert_eq!(again, ibis, "{tag} packed again");
            assert_eq!(ibis.renamed(&ibis.name).as_ref(), Some(&ibis), "{tag} renamed as it was");
            read += 1;
            if let Some(prev) = &last {
                let changed = changes(prev, &ibis);
                println!("known {tag}: {}", if changed.is_empty() { "-".to_owned() } else { changed.join(", ") });
                stray.extend(changed.iter().filter(|c| c.starts_with("stray")).map(|c| format!("{tag} {c}")));
            }
            last = Some(ibis);
        }
        println!("known: {read} exports read");
        assert!(read >= 100, "{read}");
        assert!(stray.is_empty(), "bytes changed in no known place: {stray:?}");
    }

    #[test]
    fn a_chunk_that_doesnt_hold_together_is_none() {
        let good = chunk(0, "x", &[], FRESH_A, FRESH_B);
        assert!(Ibis::read(140100, good.clone()).is_some());
        for n in 0..good.len() {
            assert!(Ibis::read(140100, good[..n].to_vec()).is_none());
        }
        let mut wrong = good.clone();
        let n = wrong.len();
        wrong[n - 1] ^= 1;
        assert!(Ibis::read(140100, wrong).is_none());
        assert!(Ibis::read_code(b"https://example.com").is_none());
    }
}
