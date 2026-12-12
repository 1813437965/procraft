//! Whether a GPU's smudge windows hold what a smudge puts through them (see `smudge.rs`): checked
//! on OpenGL (ES), as the canvases' pipelines are made, once on each GPU and driver.
//!
//! A moto g56's PowerVR B-Series BXM-8-256 on OpenGL ES smudged nothing: every stroke of the
//! smudge tool left its layer as it was, with no error from the driver and frames cheaper than
//! paint's, while paint laid by fragment passes came out right. The same strokes move paint on
//! every GPU here, with texture copies drawn and windows drawn back and sent apart as there, so
//! the driver loses the work in one of a window's steps. They are tried in small first, as a
//! smudge takes them:
//!
//! 1. a layer just drawn into is copied into the window's buffer;
//! 2. compute passes work in the buffer: one picks paint up into what the brush carries, the next
//!    lays it where a selection texture lets it, each read and write held to its buffer's length,
//!    and a last one lays nothing (as a window's passes end on OpenGL);
//! 3. the buffer's changed box is drawn back into the layer, by the canvases' own pipeline
//!    ([`WindowBack`]);
//!
//! twice over, each window in a submission of its own, the second starting from what the first put
//! back. The buffer and the layer are then read, in one wait: each should hold the layer's paint
//! moved two steps. Where they do, windows go as before.
//!
//! It is made on the way to the first canvas, so it is kept small, and mostly out of the way: its
//! run is sent to the GPU before the canvases' pipelines are made, and read after (the pipelines
//! made for compute passes, and those let go for the fragment passes where it found the windows
//! wrong). The layer's picture is drawn by the canvases' pipeline for drawing windows back, which
//! the check makes for them (they take it: see [`WindowsBegun::window_back`]), and both compute
//! passes are one pipeline's, the only one the check makes of its own where nothing comes out
//! wrong.
//!
//! Where something does, the picture is drawn by a pass of the check's own, and the two windows
//! tried again (a draw back gone wrong would have taken the picture with it). Then a window is
//! tried alone, its
//! buffer read before anything goes back: a buffer that is wrong (the copy in or the passes) leaves
//! the device without compute passes, its canvases' pipelines made as an old GPU's are, so that
//! smudges, wet paint and strokes laid by their rule go through the fragment passes
//! (`fragments.rs`). A buffer that is right has its windows tried copied back in place of drawn:
//! right so, they are copied back on this device; wrong so as well, it goes without compute passes
//! too. The log says what was found, and names the step.
//!
//! What it found is kept between runs, in the app's own folder beside the canvases' kept pipelines
//! (see `kept.rs`), for the GPU and driver it was found on, in the app's build (on Android, when it
//! was installed or updated, and the system's build) and with these passes ([`kept_key`]): a later
//! start takes it without checking again, so the check is made once on each GPU and driver (on
//! OpenGL each creation, submission and wait takes the driver's context, and the check costs 11 to
//! 17 ms even with its run sent before the pipelines are made). A driver, app or system updated has
//! it checked again. A check that couldn't be made isn't kept: that may pass.
//!
//! Elsewhere (Vulkan, Direct3D, Metal) nothing is checked: a copy and a pass there do what the API
//! says, or the canvas wouldn't be made at all.

use std::num::NonZeroU64;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicU8, Ordering};
use std::sync::{Mutex, OnceLock};
use std::time::Instant;

use procraft_engine::geom::IRect;

use super::smudge::{WindowBack, in_buffer, in_window, row_bytes, window_buffer};
use super::{LAYER_FORMAT, UniformData, copy_at, extent, render_pass, smudge_params};
use crate::{Gpu, GpuError};

/// How a device's smudge windows go, as its check found (see the module's note).
#[doc(hidden)]
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Windows {
    /// As the backend has them: the check found nothing wrong, or there was nothing to check
    /// (off OpenGL, or on a GPU without compute passes).
    Sound,
    /// Their buffers hold what the passes wrote, but drawn back into the layer they come out
    /// wrong, and copied back right: they are copied back.
    CopiedBack,
    /// Their buffers come out wrong, or go back wrong either way, or the check couldn't be made:
    /// the device goes without compute passes.
    Unsound,
}

/// The step of a window the check found wrong (see the module's note).
#[doc(hidden)]
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum WindowStep {
    /// None of them.
    None,
    /// The copy of the layer into the buffer gave nothing.
    CopyInEmpty,
    /// The copy in read the layer as it was before the last draw into it.
    CopyInStale,
    /// The compute passes changed nothing in the buffer.
    ComputeIdle,
    /// The buffer holds something else than the passes should have left.
    BufferOther,
    /// The draw back left the layer as it was.
    BackIdle,
    /// The draw back left something else in the layer.
    BackOther,
    /// The check couldn't be made (as the log says).
    Unmade,
}

impl WindowStep {
    /// The step, worded for the log.
    fn said(self) -> &'static str {
        match self {
            WindowStep::None => "nothing wrong",
            WindowStep::CopyInEmpty => "the copy of the layer into the window's buffer gave nothing",
            WindowStep::CopyInStale => {
                "the copy into the window's buffer read the layer as it was before the last draw"
            }
            WindowStep::ComputeIdle => "the compute passes changed nothing in the window's buffer",
            WindowStep::BufferOther => "the window's buffer came out of its compute passes holding something else",
            WindowStep::BackIdle => "the window drawn back into the layer left it as it was",
            WindowStep::BackOther => "the window drawn back into the layer left something else there",
            WindowStep::Unmade => "the check couldn't be made",
        }
    }
}

/// How a test makes a step of the check go wrong on a device (see [`Gpu::emulate_window_fault`]).
#[doc(hidden)]
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum WindowFault {
    /// As this GPU does it.
    None,
    /// The copy in reads the layer as it was before the last draw into it (as PowerVR's copies
    /// between textures do: see `stale.rs`).
    CopyStale,
    /// The copy in gives nothing.
    CopyNothing,
    /// The compute passes' work lands nowhere.
    ComputeIdle,
    /// The draw back draws nothing; a copy back is right.
    BackIdle,
    /// The draw back reads nothing from the buffer, and so clears its box; a copy back is right.
    BackClear,
    /// Neither a draw back nor a copy back puts anything into the layer.
    BacksIdle,
    /// The check can't be made (as on a GPU that fails a readback).
    CheckFails,
}

impl WindowFault {
    fn from_u8(v: u8) -> WindowFault {
        match v {
            1 => WindowFault::CopyStale,
            2 => WindowFault::CopyNothing,
            3 => WindowFault::ComputeIdle,
            4 => WindowFault::BackIdle,
            5 => WindowFault::BackClear,
            6 => WindowFault::BacksIdle,
            7 => WindowFault::CheckFails,
            _ => WindowFault::None,
        }
    }

    fn as_u8(self) -> u8 {
        match self {
            WindowFault::None => 0,
            WindowFault::CopyStale => 1,
            WindowFault::CopyNothing => 2,
            WindowFault::ComputeIdle => 3,
            WindowFault::BackIdle => 4,
            WindowFault::BackClear => 5,
            WindowFault::BacksIdle => 6,
            WindowFault::CheckFails => 7,
        }
    }
}

/// A device's check (see the module's note), shared with its clones.
#[derive(Default)]
pub(crate) struct WindowCheck {
    /// What the check found, once made (or settled).
    found: OnceLock<Windows>,
    /// A test's fault (see [`WindowFault`]).
    fault: AtomicU8,
    /// The canvases' pipeline for drawing windows back, as the device's check made it (none where
    /// it couldn't be made), left for the canvases' pipelines to take (see
    /// [`Gpu::window_back_made`]): made once, not twice.
    back: Mutex<Option<Option<WindowBack>>>,
    /// The folder its finding is kept in between runs and the app's build, where a test gave one
    /// (see [`Gpu::keep_windows_in`]); else the app's own (see `kept.rs`).
    kept_in: Mutex<Option<(PathBuf, String)>>,
}

/// The file in the app's own folder that devices' findings are kept in between runs (see the
/// module's note): a line each, `<finding>\t<key>` ([`kept_key`]).
const KEPT_FILE: &str = "smudge_windows.txt";

/// How many findings the file keeps, the latest first: the GPUs a machine draws with, and the
/// drivers it had lately (an older one's finding goes).
const KEPT_MOST: usize = 8;

impl Gpu {
    /// How this device's smudge windows go (see the module's note): checked the first time it is
    /// asked (as the canvases' pipelines are made) on OpenGL (ES) with compute passes, once on each
    /// GPU and driver where the app keeps its pipelines (else once a run; 16 to 17 ms in a release
    /// build on an RTX 5060, 11 made again); taken as sound elsewhere, unless a test has made a
    /// fault there.
    pub(crate) fn windows(&self) -> Windows {
        if let Some(found) = self.windows.found.get() {
            return *found;
        }
        let found = match self.begin_window_check() {
            // (the pipeline it made for drawing windows back left for the canvases' pipelines)
            Some(begun) => self.found_kept(ended(self, begun, true)),
            // (or what an earlier run found, taken by beginning it)
            None => Windows::Sound,
        };
        *self.windows.found.get_or_init(|| found)
    }

    /// Begins this device's check, where one is made and it hasn't come to anything yet: its first
    /// run sent to the GPU, to be read once the canvases' pipelines are made (see
    /// [`Gpu::end_window_check`]), so that the GPU works through it meanwhile and the wait for it
    /// is not on the way to the first canvas. What an earlier run found on this GPU and driver is
    /// taken in its place (see the module's note), before the pipelines are made: none begun.
    pub(crate) fn begin_window_check(&self) -> Option<WindowsBegun> {
        let checks = self.computes() && (self.is_gl() || self.window_fault() != WindowFault::None);
        if !checks || self.windows.found.get().is_some() {
            return None;
        }
        if let Some((file, key)) = self.kept_at()
            && let Some(kept) = kept_finding(&file, &key)
        {
            log::info!(
                "smudge windows taken as an earlier run found them on this GPU and driver: {} (not checked again)",
                kept_word(kept)
            );
            let _ = self.windows.found.set(kept);
            return None;
        }
        Some(begun(self))
    }

    /// Ends this device's check begun by [`Gpu::begin_window_check`], its canvases' pipelines
    /// made meanwhile (they took the pipeline it made for drawing windows back: see
    /// [`WindowsBegun::window_back`]): what it found, kept (for later runs as well) and said in the
    /// log.
    pub(crate) fn end_window_check(&self, begun: WindowsBegun) -> Windows {
        let found = self.found_kept(ended(self, begun, false));
        *self.windows.found.get_or_init(|| found)
    }

    /// What this device's own check found (with the step it found wrong), kept for later runs on
    /// its GPU and driver where they are kept (see [`Gpu::kept_at`]); not where it couldn't be
    /// made, which may pass.
    fn found_kept(&self, (found, step): (Windows, WindowStep)) -> Windows {
        if step != WindowStep::Unmade
            && let Some((file, key)) = self.kept_at()
            && let Err(e) = keep_finding(&file, &key, found)
        {
            log::warn!("what the smudge windows' check found couldn't be kept for later runs: {e}");
        }
        found
    }

    /// The file this device's finding is kept in between runs, and the key it is kept under (see
    /// [`kept_key`]): none where the app keeps nothing, or a test has made a fault.
    fn kept_at(&self) -> Option<(PathBuf, String)> {
        if self.window_fault() != WindowFault::None {
            return None;
        }
        let given = self.windows.kept_in.lock().ok().and_then(|given| given.clone());
        let (dir, build) = given.or_else(crate::kept::folder)?;
        Some((dir.join(KEPT_FILE), kept_key(&self.adapter.get_info(), &build)))
    }

    /// Keeps this device's finding between runs in `dir`, for the app's build `build`, in place of
    /// the app's own folder: before its canvases' pipelines are made. For tests.
    #[doc(hidden)]
    pub fn keep_windows_in(&self, dir: PathBuf, build: &str) {
        if let Ok(mut given) = self.windows.kept_in.lock() {
            *given = Some((dir, build.to_owned()));
        }
    }

    /// Whether smudge windows go back into their textures drawn on this device, unless a canvas
    /// is set otherwise (see [`WindowBack`]): on OpenGL (ES), where its check found them sound.
    pub(crate) fn draws_windows_back(&self) -> bool {
        self.is_gl() && self.windows() == Windows::Sound
    }

    /// Checks this device's smudge windows now, on any backend, without keeping what it finds:
    /// that, and the step found wrong. For tests.
    #[doc(hidden)]
    pub fn check_windows(&self) -> (Windows, WindowStep) {
        ended(self, begun(self), false)
    }

    /// The pipeline drawing smudge windows back that the device's check made (`Some(None)` where
    /// it couldn't be made), taken for its canvases' pipelines: none where no check made one.
    pub(crate) fn window_back_made(&self) -> Option<Option<WindowBack>> {
        self.windows.back.lock().ok().and_then(|mut left| left.take())
    }

    /// What the check found on this device, if it has been made (or settled). For tests.
    #[doc(hidden)]
    pub fn windows_found(&self) -> Option<Windows> {
        self.windows.found.get().copied()
    }

    /// Takes the check as come to `found` without making it, unless it has been made: before the
    /// device's canvases' pipelines are made (the first canvas makes them), for a test on any GPU
    /// of one whose windows come out wrong.
    #[doc(hidden)]
    pub fn settle_windows(&self, found: Windows) {
        let _ = self.windows.found.set(found);
    }

    /// Makes a step of the check go wrong on this device as `fault` says, and has the check made
    /// on any backend: before its canvases' pipelines are made. For tests on GPUs that do it right.
    #[doc(hidden)]
    pub fn emulate_window_fault(&self, fault: WindowFault) {
        self.windows.fault.store(fault.as_u8(), Ordering::Relaxed);
    }

    /// The fault a test has made (see [`Gpu::emulate_window_fault`]).
    fn window_fault(&self) -> WindowFault {
        WindowFault::from_u8(self.windows.fault.load(Ordering::Relaxed))
    }
}

/// What a finding is kept under between runs (see the module's note): the check (its passes and
/// the crate's version) made on the GPU and driver `info` tells of, in the app's build `build`
/// (empty where none is told). One line.
fn kept_key(info: &wgpu::AdapterInfo, build: &str) -> String {
    let passes =
        CHECK.bytes().fold(0xcbf2_9ce4_8422_2325_u64, |hash, b| (hash ^ u64::from(b)).wrapping_mul(0x0100_0000_01b3));
    format!(
        "{} {passes:016x} {} {:?} {} {:04x}:{:04x} {} {}",
        env!("CARGO_PKG_VERSION"),
        build.trim(),
        info.backend,
        info.name,
        info.vendor,
        info.device,
        info.driver,
        info.driver_info
    )
    .replace(['\n', '\r', '\t'], " ")
}

/// How a finding is written in the file (see [`KEPT_FILE`]).
fn kept_word(windows: Windows) -> &'static str {
    match windows {
        Windows::Sound => "sound",
        Windows::CopiedBack => "copied-back",
        Windows::Unsound => "unsound",
    }
}

/// The finding written `word` in the file, if it is one.
fn kept_word_read(word: &str) -> Option<Windows> {
    [Windows::Sound, Windows::CopiedBack, Windows::Unsound].into_iter().find(|w| kept_word(*w) == word)
}

/// The finding kept in `file` under `key`, if there is one: lines that don't read as one are
/// passed over (a file damaged or cut short costs only a check made again).
fn kept_finding(file: &Path, key: &str) -> Option<Windows> {
    let text = std::fs::read_to_string(file).ok()?;
    text.lines()
        .find_map(|line| line.split_once('\t').filter(|(_, of)| *of == key).and_then(|(w, _)| kept_word_read(w)))
}

/// Keeps `found` in `file` under `key`, first, the others' findings after it (to [`KEPT_MOST`] in
/// all; lines that don't read as one go): written whole, into a file beside it then put in its
/// place.
fn keep_finding(file: &Path, key: &str, found: Windows) -> std::io::Result<()> {
    let was = std::fs::read_to_string(file).unwrap_or_default();
    let others = was.lines().filter(|line| {
        line.split_once('\t').is_some_and(|(w, of)| of != key && !of.is_empty() && kept_word_read(w).is_some())
    });
    let lines: Vec<String> = std::iter::once(format!("{}\t{key}", kept_word(found)))
        .chain(others.map(str::to_owned))
        .take(KEPT_MOST)
        .collect();
    if let Some(dir) = file.parent() {
        std::fs::create_dir_all(dir)?;
    }
    let mut name = file.as_os_str().to_owned();
    name.push(".new");
    let beside = PathBuf::from(name);
    std::fs::write(&beside, lines.join("\n") + "\n").and_then(|()| std::fs::rename(&beside, file)).inspect_err(|_| {
        let _ = std::fs::remove_file(&beside);
    })
}

/// The check's layer, its width and height.
const LAYER: (u32, u32) = (48, 32);
/// The window over it: narrower than its rows in the buffer (see `row_bytes`), as most are.
const REACH: IRect = IRect::new(4, 3, 44, 27);
/// The box its passes move paint in, and that goes back into the layer: more than a workgroup
/// each way, and not a whole number of them.
const BOX: IRect = IRect::new(14, 9, 26, 19);
/// What the layer is cleared to before it is drawn into: what a stale copy would read.
const GROUND: [u8; 4] = [9, 99, 199, 255];
/// How far a channel may be from what it should be and still count as it: a step each way of the
/// passes' unpacking and packing.
const NEAR: u8 = 2;

/// The check's passes. `fs_first` draws the layer, each pixel a colour of its own (see [`first`]),
/// where the canvases' own pass for drawing windows back doesn't draw it (see [`Picture`]);
/// `cs_step` moves the paint in the window's box a pixel to the right, in two passes as a smudge's
/// do: the first (`lays` 0) takes into what the brush carries, for each pixel of the box, the pixel
/// on its left, and the next lays that where the selection lets it (all of it, here), each read
/// and write held to its buffer's length as the smudge's are. One pipeline does both, so that the
/// check makes no more than one of its own where it finds nothing wrong.
pub(crate) const CHECK: &str = r"
struct Step {
    // the window's first pixel in the layer, and its words a row
    origin: vec2<i32>,
    stride: u32,
    // whether the pass lays what the last one took (else it takes it)
    lays: u32,
    // the box the passes move paint in: its first pixel, and the one past its last
    bbox: vec4<i32>,
}

@group(0) @binding(0) var<uniform> st: Step;
@group(0) @binding(1) var<storage, read_write> work: array<u32>;
@group(0) @binding(2) var<storage, read_write> carry: array<vec4<f32>>;
@group(0) @binding(3) var selected: texture_2d<f32>;

fn window_index(p: vec2<i32>) -> u32 {
    return u32(p.y - st.origin.y) * st.stride + u32(p.x - st.origin.x);
}

fn work_at(p: vec2<i32>) -> vec4<f32> {
    let i = window_index(p);
    if (i >= arrayLength(&work)) {
        return vec4<f32>(0.0);
    }
    return unpack4x8unorm(work[i]);
}

fn selected_at(p: vec2<i32>) -> f32 {
    let last = vec2<i32>(textureDimensions(selected)) - vec2<i32>(1);
    return textureLoad(selected, clamp(p, vec2<i32>(0), last), 0).r;
}

@compute @workgroup_size(8, 8)
fn cs_step(@builtin(global_invocation_id) id: vec3<u32>) {
    let side = vec2<u32>(max(st.bbox.zw - st.bbox.xy, vec2<i32>(0)));
    if (id.x >= side.x || id.y >= side.y) {
        return;
    }
    let p = st.bbox.xy + vec2<i32>(id.xy);
    let k = id.y * side.x + id.x;
    if (k >= arrayLength(&carry)) {
        return;
    }
    if (st.lays == 0u) {
        carry[k] = work_at(p - vec2<i32>(1, 0));
        return;
    }
    let i = window_index(p);
    if (i >= arrayLength(&work) || selected_at(p) < 0.5) {
        return;
    }
    work[i] = pack4x8unorm(carry[k]);
}

@vertex
fn vs(@builtin(vertex_index) i: u32) -> @builtin(position) vec4<f32> {
    let p = array(vec2(-1.0, -3.0), vec2(-1.0, 1.0), vec2(3.0, 1.0));
    return vec4(p[i], 0.0, 1.0);
}

@fragment
fn fs_first(@builtin(position) pos: vec4<f32>) -> @location(0) vec4<f32> {
    let q = vec2<u32>(pos.xy);
    return vec4<f32>(f32(q.x * 5u + 10u), f32(q.y * 7u + 20u), f32((q.x + q.y) * 3u + 5u), 255.0) / 255.0;
}
";

/// What the compute passes are told (see [`CHECK`]).
#[repr(C)]
#[derive(Clone, Copy, bytemuck::Pod, bytemuck::Zeroable)]
struct StepUniform {
    origin: [i32; 2],
    stride: u32,
    lays: u32,
    bbox: [i32; 4],
}

const STEP_UNIFORM_SIZE: u64 = std::mem::size_of::<StepUniform>() as u64;

/// The layer as `fs_first` draws it, pixel by pixel: no two alike, none the ground's.
fn first() -> Vec<[u8; 4]> {
    let (width, height) = LAYER;
    (0..width * height)
        .map(|i| {
            let (x, y) = (i % width, i / width);
            [(x * 5 + 10) as u8, (y * 7 + 20) as u8, ((x + y) * 3 + 5) as u8, 255]
        })
        .collect()
}

/// `layer` after a window's passes: each pixel of the box holds the one that was on its left.
fn stepped(layer: &[[u8; 4]]) -> Vec<[u8; 4]> {
    let width = LAYER.0 as usize;
    let mut out = layer.to_vec();
    for y in BOX.y0..BOX.y1 {
        for x in BOX.x0..BOX.x1 {
            let at = y as usize * width + x as usize;
            if let (Some(into), Some(from)) = (out.get_mut(at), at.checked_sub(1).and_then(|left| layer.get(left))) {
                *into = *from;
            }
        }
    }
    out
}

fn near(a: [u8; 4], b: [u8; 4]) -> bool {
    a.iter().zip(b).all(|(x, y)| x.abs_diff(y) <= NEAR)
}

/// How many of the window's pixels in `words` (its buffer, read back) are those of `layer`.
fn window_like(words: &[u32], layer: &[[u8; 4]]) -> usize {
    let stride = (row_bytes(REACH.width()) / 4) as usize;
    let width = LAYER.0 as usize;
    let mut like = 0;
    for (row, y) in (REACH.y0..REACH.y1).enumerate() {
        for (column, x) in (REACH.x0..REACH.x1).enumerate() {
            let word = words.get(row * stride + column).copied().unwrap_or(0);
            let pixel = layer.get(y as usize * width + x as usize).copied().unwrap_or_default();
            like += usize::from(near(word.to_le_bytes(), pixel));
        }
    }
    like
}

/// How many of `pixels` (the layer, read back) are those of `layer`.
fn layer_like(pixels: &[[u8; 4]], layer: &[[u8; 4]]) -> usize {
    pixels.iter().zip(layer).filter(|(a, b)| near(**a, **b)).count()
}

const WINDOW_PIXELS: usize = (REACH.x1 - REACH.x0) as usize * (REACH.y1 - REACH.y0) as usize;
const LAYER_PIXELS: usize = LAYER.0 as usize * LAYER.1 as usize;

/// How a window goes back into the layer in a run of the check.
#[derive(Clone, Copy, PartialEq, Eq)]
enum Back {
    Drawn,
    Copied,
    /// Not at all: the buffer is read as the passes left it.
    Left,
}

/// How a run of the check draws its layer's picture before its windows (see [`first`]).
#[derive(Clone, Copy)]
enum Picture<'a> {
    /// By the canvases' own pass that draws windows back, from a buffer holding it: no pipeline of
    /// the check's own.
    Back(&'a WindowBack),
    /// By a pass of the check's own (`fs_first`): where windows can't be drawn back, and once
    /// something has come out wrong, so that a draw back gone wrong doesn't take the picture with it.
    First(&'a wgpu::RenderPipeline),
}

/// What a run of the check read back: the window's buffer, and the layer.
struct Read {
    words: Vec<u32>,
    layer: Vec<[u8; 4]>,
}

/// What the check's runs are made with: its module, its passes' pipeline and what it is given,
/// and the canvases' own for drawing a window back (none where the GPU can't make it: its canvases
/// copy windows back then), left for the canvases' pipelines after (see [`Gpu::window_back_made`]).
struct Made {
    module: wgpu::ShaderModule,
    layout: wgpu::BindGroupLayout,
    step: wgpu::ComputePipeline,
    back: Option<WindowBack>,
    /// How long that took to make, ms: not the check's own cost, as the canvases would make it.
    back_ms: f64,
}

/// A device's check begun (see [`Gpu::begin_window_check`]): its first run sent, or why it
/// couldn't be.
pub(crate) struct WindowsBegun {
    sent: Result<(Made, Sent), String>,
    /// How long beginning it took, ms.
    ms: f64,
}

impl WindowsBegun {
    /// The pipeline the check made for drawing windows back, for the canvases' pipelines (`Some(None)`
    /// where it couldn't be made): none where the check made nothing.
    pub(crate) fn window_back(&self) -> Option<Option<WindowBack>> {
        self.sent.as_ref().ok().map(|(made, _)| made.back.clone())
    }
}

/// The check begun on `gpu`, on any backend: made, and its first run sent (see [`tried`]).
fn begun(gpu: &Gpu) -> WindowsBegun {
    let started = Instant::now();
    let sent = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| {
        if gpu.window_fault() == WindowFault::CheckFails {
            return Err(GpuError::Failed("a test's fault".to_owned()));
        }
        let made = made(gpu)?;
        let sent = sent_first(gpu, &made)?;
        Ok((made, sent))
    }));
    let sent = match sent {
        Ok(Ok(sent)) => Ok(sent),
        Ok(Err(e)) => Err(e.to_string()),
        Err(panic) => Err(format!("it panicked: {}", crate::panic_message(panic.as_ref()))),
    };
    WindowsBegun { sent, ms: started.elapsed().as_secs_f64() * 1e3 }
}

/// What the check begun on `gpu` found, and the step it found wrong, said in the log with what it
/// took (beginning and ending it, not what was done between); a check that can't be made leaves
/// the device without compute passes. Where `keep`, the pipeline it made for drawing windows back
/// is left for the device's canvases' pipelines.
fn ended(gpu: &Gpu, begun: WindowsBegun, keep: bool) -> (Windows, WindowStep) {
    let started = Instant::now();
    let mut back_ms = 0.0;
    let found = begun.sent.and_then(|(made, sent)| {
        back_ms = made.back_ms;
        let found = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| {
            sent.read(gpu).and_then(|first| tried(gpu, &made, first))
        }));
        if keep && let Ok(mut left) = gpu.windows.back.lock() {
            *left = Some(made.back);
        }
        match found {
            Ok(Ok(found)) => Ok(found),
            Ok(Err(e)) => Err(e.to_string()),
            Err(panic) => Err(format!("it panicked: {}", crate::panic_message(panic.as_ref()))),
        }
    });
    let ms = begun.ms + started.elapsed().as_secs_f64() * 1e3;
    let unmade = |why: &str| {
        log::warn!(
            "smudge windows couldn't be checked on this GPU: {why}: strokes, smudges and wet paint are laid in \
             fragment passes (in {ms:.1} ms)"
        );
        (Windows::Unsound, WindowStep::Unmade)
    };
    match found {
        Ok(Found { windows: Windows::Sound, drawn, .. }) => {
            let back = if drawn { "drawn back" } else { "copied back" };
            log::info!(
                "smudge windows hold on this GPU, copied in, worked on by compute passes and {back} (checked in {ms:.1} ms, \
                 {back_ms:.1} of them making the canvases' pipeline that draws them back)"
            );
            (Windows::Sound, WindowStep::None)
        }
        Ok(Found { windows, step, counts, .. }) => {
            let then = match windows {
                Windows::CopiedBack => "copied back they come out right, so smudge windows are copied back",
                _ => "strokes, smudges and wet paint are laid in fragment passes",
            };
            log::warn!(
                "smudge windows come out wrong on this GPU: {}: {then} ({counts}; checked in {ms:.1} ms)",
                step.said()
            );
            (windows, step)
        }
        Err(why) => unmade(&why),
    }
}

/// What the check came to: how the windows go, the step found wrong, whether the windows it tried
/// first were drawn back, and what it counted, for the log.
struct Found {
    windows: Windows,
    step: WindowStep,
    drawn: bool,
    counts: String,
}

/// The check's first run, sent: two windows, one after the other, as the canvases put them back,
/// the layer's picture drawn by their own pass where there is one (no pipeline made for it).
fn sent_first(gpu: &Gpu, made: &Made) -> Result<Sent, GpuError> {
    let fault = gpu.window_fault();
    match &made.back {
        Some(back) => sent(gpu, made, Picture::Back(back), 2, Back::Drawn, fault),
        None => {
            let own = first_pass(gpu, &made.module)?;
            sent(gpu, made, Picture::First(&own), 2, Back::Copied, fault)
        }
    }
}

/// The check (see the module's note), from what its first run read back (see [`sent_first`]).
fn tried(gpu: &Gpu, made: &Made, first_run: Read) -> Result<Found, GpuError> {
    let fault = gpu.window_fault();
    let (start, once, twice) = (first(), stepped(&first()), stepped(&stepped(&first())));
    let right = |read: &Read| (window_like(&read.words, &twice), layer_like(&read.layer, &twice));
    let drawn = made.back.is_some();
    let back = if drawn { Back::Drawn } else { Back::Copied };
    let (buffer_right, layer_right) = right(&first_run);
    if buffer_right == WINDOW_PIXELS && layer_right == LAYER_PIXELS {
        return Ok(Found { windows: Windows::Sound, step: WindowStep::None, drawn, counts: String::new() });
    }
    // something came out wrong: from here on the picture is drawn by the check's own pass, and the
    // two windows tried again so
    let own = first_pass(gpu, &made.module)?;
    let picture = Picture::First(&own);
    let both = if drawn { run(gpu, made, picture, 2, back, fault)? } else { first_run };
    let (buffer_right, layer_right) = right(&both);
    let counts = format!(
        "after two windows {buffer_right} of {WINDOW_PIXELS} pixels right in the buffer, {layer_right} of \
         {LAYER_PIXELS} in the layer"
    );
    // one window alone, its buffer as the passes left it
    let alone = run(gpu, made, picture, 1, Back::Left, fault)?;
    let right = window_like(&alone.words, &once);
    let counts = format!("{counts}; after one, {right} of {WINDOW_PIXELS} in the buffer");
    if right != WINDOW_PIXELS {
        let ground = vec![GROUND; LAYER_PIXELS];
        let step = if alone.words.iter().all(|w| *w == 0) {
            WindowStep::CopyInEmpty
        } else if window_like(&alone.words, &ground) == WINDOW_PIXELS {
            WindowStep::CopyInStale
        } else if window_like(&alone.words, &start) == WINDOW_PIXELS {
            WindowStep::ComputeIdle
        } else {
            WindowStep::BufferOther
        };
        return Ok(Found { windows: Windows::Unsound, step, drawn, counts });
    }
    // the buffer is right: what went wrong was on the way back, or from one window to the next
    let step = if window_like(&both.words, &once) == WINDOW_PIXELS && layer_like(&both.layer, &once) == LAYER_PIXELS {
        WindowStep::CopyInStale
    } else if layer_like(&both.layer, &start) == LAYER_PIXELS {
        WindowStep::BackIdle
    } else {
        WindowStep::BackOther
    };
    if !drawn {
        return Ok(Found { windows: Windows::Unsound, step, drawn, counts });
    }
    let copied = run(gpu, made, picture, 2, Back::Copied, fault)?;
    let (buffer_right, layer_right) = (window_like(&copied.words, &twice), layer_like(&copied.layer, &twice));
    let counts = format!("{counts}; copied back, {buffer_right} in the buffer and {layer_right} in the layer");
    let windows = if buffer_right == WINDOW_PIXELS && layer_right == LAYER_PIXELS {
        Windows::CopiedBack
    } else {
        Windows::Unsound
    };
    Ok(Found { windows, step, drawn, counts })
}

/// What the check's runs are made with (see [`Made`]); an error where the device finds the passes'
/// pipeline wrong or its driver can't make it.
fn made(gpu: &Gpu) -> Result<Made, GpuError> {
    let device = &gpu.device;
    let invalid = device.push_error_scope(wgpu::ErrorFilter::Validation);
    let internal = device.push_error_scope(wgpu::ErrorFilter::Internal);
    let module = device.create_shader_module(wgpu::ShaderModuleDescriptor {
        label: Some("smudge window check"),
        source: wgpu::ShaderSource::Wgsl(CHECK.into()),
    });
    let storage = |binding| wgpu::BindGroupLayoutEntry {
        binding,
        visibility: wgpu::ShaderStages::COMPUTE,
        ty: wgpu::BindingType::Buffer {
            ty: wgpu::BufferBindingType::Storage { read_only: false },
            has_dynamic_offset: false,
            min_binding_size: None,
        },
        count: None,
    };
    let layout = device.create_bind_group_layout(&wgpu::BindGroupLayoutDescriptor {
        label: Some("smudge window check"),
        entries: &[
            wgpu::BindGroupLayoutEntry {
                binding: 0,
                visibility: wgpu::ShaderStages::COMPUTE,
                ty: wgpu::BindingType::Buffer {
                    ty: wgpu::BufferBindingType::Uniform,
                    has_dynamic_offset: true,
                    min_binding_size: NonZeroU64::new(STEP_UNIFORM_SIZE),
                },
                count: None,
            },
            storage(1),
            storage(2),
            wgpu::BindGroupLayoutEntry {
                binding: 3,
                visibility: wgpu::ShaderStages::COMPUTE,
                ty: wgpu::BindingType::Texture {
                    sample_type: wgpu::TextureSampleType::Float { filterable: false },
                    view_dimension: wgpu::TextureViewDimension::D2,
                    multisampled: false,
                },
                count: None,
            },
        ],
    });
    let passes = device.create_pipeline_layout(&wgpu::PipelineLayoutDescriptor {
        label: Some("smudge window check"),
        bind_group_layouts: &[Some(&layout)],
        immediate_size: 0,
    });
    let step = crate::compute_pipeline(
        device,
        &wgpu::ComputePipelineDescriptor {
            label: Some("smudge window check"),
            layout: Some(&passes),
            module: &module,
            entry_point: Some("cs_step"),
            compilation_options: Default::default(),
            cache: None,
        },
    );
    let internal = pollster::block_on(internal.pop());
    let invalid = pollster::block_on(invalid.pop());
    if let Some(e) = internal.or(invalid) {
        return Err(GpuError::Failed(e.to_string()));
    }
    // (in its own error scope: none where it can't be made, as the canvases find it; made as theirs
    // is, from what an earlier run kept, as they take it after)
    let kept = gpu.kept.get().and_then(Option::as_ref).map(|k| k.cache.clone());
    let started = Instant::now();
    let back = WindowBack::new(device, kept.as_ref());
    let back_ms = started.elapsed().as_secs_f64() * 1e3;
    Ok(Made { module, layout, step, back, back_ms })
}

/// The check's own pass drawing the layer's picture (see [`Picture::First`]).
fn first_pass(gpu: &Gpu, module: &wgpu::ShaderModule) -> Result<wgpu::RenderPipeline, GpuError> {
    let device = &gpu.device;
    let invalid = device.push_error_scope(wgpu::ErrorFilter::Validation);
    let internal = device.push_error_scope(wgpu::ErrorFilter::Internal);
    let plain = device.create_pipeline_layout(&wgpu::PipelineLayoutDescriptor {
        label: Some("smudge window check"),
        bind_group_layouts: &[],
        immediate_size: 0,
    });
    let first = crate::render_pipeline(
        device,
        &wgpu::RenderPipelineDescriptor {
            label: Some("smudge window check"),
            layout: Some(&plain),
            vertex: wgpu::VertexState {
                module,
                entry_point: Some("vs"),
                compilation_options: Default::default(),
                buffers: &[],
            },
            fragment: Some(wgpu::FragmentState {
                module,
                entry_point: Some("fs_first"),
                compilation_options: Default::default(),
                targets: &[Some(wgpu::ColorTargetState {
                    format: LAYER_FORMAT,
                    blend: None,
                    write_mask: wgpu::ColorWrites::ALL,
                })],
            }),
            primitive: wgpu::PrimitiveState::default(),
            depth_stencil: None,
            multisample: wgpu::MultisampleState::default(),
            multiview_mask: None,
            cache: None,
        },
    );
    let internal = pollster::block_on(internal.pop());
    let invalid = pollster::block_on(invalid.pop());
    match internal.or(invalid) {
        Some(e) => Err(GpuError::Failed(e.to_string())),
        None => Ok(first),
    }
}

/// A texture as the canvas makes a layer's (see `texture` in canvas.rs).
fn layer_texture(gpu: &Gpu, label: &str) -> wgpu::Texture {
    let stores = gpu.device.features().contains(wgpu::Features::TEXTURE_ADAPTER_SPECIFIC_FORMAT_FEATURES);
    gpu.texture(&wgpu::TextureDescriptor {
        label: Some(label),
        size: extent(LAYER.0, LAYER.1),
        mip_level_count: 1,
        sample_count: 1,
        dimension: wgpu::TextureDimension::D2,
        format: LAYER_FORMAT,
        usage: wgpu::TextureUsages::TEXTURE_BINDING
            | wgpu::TextureUsages::RENDER_ATTACHMENT
            | wgpu::TextureUsages::COPY_SRC
            | wgpu::TextureUsages::COPY_DST
            | if stores { wgpu::TextureUsages::STORAGE_BINDING } else { wgpu::TextureUsages::empty() },
        view_formats: &[],
    })
}

/// A run of the check (see [`sent`]), read back.
fn run(
    gpu: &Gpu,
    made: &Made,
    picture: Picture<'_>,
    windows: u32,
    back: Back,
    fault: WindowFault,
) -> Result<Read, GpuError> {
    sent(gpu, made, picture, windows, back, fault)?.read(gpu)
}

/// A run of the check sent, its readback on its way.
struct Sent {
    read: wgpu::Buffer,
    mapped: std::sync::mpsc::Receiver<Result<(), wgpu::BufferAsyncError>>,
    /// The window's bytes, at the start; and where the layer's rows start, and their bytes apart.
    bytes: u64,
    layer_at: u64,
    layer_row: u64,
}

impl Sent {
    /// What the run read back, waited for.
    fn read(self, gpu: &Gpu) -> Result<Read, GpuError> {
        let Sent { read, mapped, bytes, layer_at, layer_row } = self;
        crate::poll(&gpu.device, wgpu::PollType::wait_indefinitely())?;
        match mapped.try_recv() {
            Ok(Ok(())) => {}
            Ok(Err(e)) => return Err(GpuError::Readback(e.to_string())),
            Err(e) => return Err(GpuError::Readback(e.to_string())),
        }
        let (words, pixels) = {
            let mapped = read.slice(..).get_mapped_range().map_err(|e| GpuError::Readback(e.to_string()))?;
            let (buffer, layer) = mapped.split_at(usize::try_from(layer_at).unwrap_or(0).min(mapped.len()));
            let words = buffer.get(..usize::try_from(bytes).unwrap_or(0)).unwrap_or_default();
            let words = words.as_chunks::<4>().0.iter().map(|b| u32::from_le_bytes(*b)).collect();
            let pixels = layer
                .chunks(usize::try_from(layer_row).unwrap_or(1).max(1))
                .flat_map(|r| r.get(..LAYER.0 as usize * 4).unwrap_or_default().as_chunks::<4>().0.to_vec())
                .collect();
            (words, pixels)
        };
        read.unmap();
        Ok(Read { words, layer: pixels })
    }
}

/// A run of the check: a layer drawn (by `picture`), then `windows` windows over it one after the
/// other, each copied in, worked on and put back as `back` says, in a submission of its own (the
/// first with the layer's drawing); then the window's buffer and the layer copied out, at once,
/// for [`Sent::read`]. `fault` makes a step go wrong, as a test asks.
fn sent(
    gpu: &Gpu,
    made: &Made,
    picture: Picture<'_>,
    windows: u32,
    back: Back,
    fault: WindowFault,
) -> Result<Sent, GpuError> {
    let device = &gpu.device;
    let invalid = device.push_error_scope(wgpu::ErrorFilter::Validation);
    let internal = device.push_error_scope(wgpu::ErrorFilter::Internal);
    let layer = layer_texture(gpu, "smudge window check");
    let view = layer.create_view(&wgpu::TextureViewDescriptor::default());
    // (a test's stale copy reads this: the layer as it was before the last draw into it)
    let stale = (fault == WindowFault::CopyStale).then(|| layer_texture(gpu, "smudge window check, before"));
    let (width, height) = (REACH.width(), REACH.height());
    let row = row_bytes(width);
    let bytes = u64::from(row) * u64::from(height);
    let work = window_buffer(device, "smudge window check", bytes);
    // (what a test's draw back reads in place of the window: nothing)
    let empty = window_buffer(device, "smudge window check, empty", bytes);
    let cells = u64::from(BOX.width()) * u64::from(BOX.height());
    let carry = device.create_buffer(&wgpu::BufferDescriptor {
        label: Some("smudge window check carry"),
        size: cells * 16,
        usage: wgpu::BufferUsages::STORAGE | wgpu::BufferUsages::COPY_SRC | wgpu::BufferUsages::COPY_DST,
        mapped_at_creation: false,
    });
    let selected = gpu.texture_with_data(
        &wgpu::TextureDescriptor {
            label: Some("smudge window check selection"),
            size: extent(1, 1),
            mip_level_count: 1,
            sample_count: 1,
            dimension: wgpu::TextureDimension::D2,
            format: wgpu::TextureFormat::R8Unorm,
            usage: wgpu::TextureUsages::TEXTURE_BINDING | wgpu::TextureUsages::COPY_DST,
            view_formats: &[],
        },
        &[255],
    );
    let selected = selected.create_view(&wgpu::TextureViewDescriptor::default());
    // a slot for the picture's draw, and for each window's passes, its last pass and its draw back
    let uniforms = smudge_params(device, 1 + u64::from(windows) * 4);
    let bind = device.create_bind_group(&wgpu::BindGroupDescriptor {
        label: Some("smudge window check"),
        layout: &made.layout,
        entries: &[
            wgpu::BindGroupEntry {
                binding: 0,
                resource: wgpu::BindingResource::Buffer(wgpu::BufferBinding {
                    buffer: &uniforms,
                    offset: 0,
                    size: NonZeroU64::new(STEP_UNIFORM_SIZE),
                }),
            },
            wgpu::BindGroupEntry { binding: 1, resource: work.as_entire_binding() },
            wgpu::BindGroupEntry { binding: 2, resource: carry.as_entire_binding() },
            wgpu::BindGroupEntry { binding: 3, resource: wgpu::BindingResource::TextureView(&selected) },
        ],
    });
    let ground = {
        let [r, g, b, a] = GROUND.map(|c| f64::from(c) / 255.0);
        wgpu::Color { r, g, b, a }
    };
    let encoder =
        || device.create_command_encoder(&wgpu::CommandEncoderDescriptor { label: Some("smudge window check") });
    // the layer as it was before the last draw into it, kept for a test's stale copy
    let keep = |encoder: &mut wgpu::CommandEncoder| {
        if let Some(stale) = &stale {
            gpu.copy_texture_to_texture(encoder, copy_at(&layer, 0, 0), copy_at(stale, 0, 0), extent(LAYER.0, LAYER.1));
        }
    };
    // the layer holding something, as one long there
    let mut setup = encoder();
    drop(render_pass(&mut setup, "smudge window check", &view, wgpu::LoadOp::Clear(ground)));
    gpu.queue.submit([setup.finish()]);
    let mut encoder_now = encoder();
    let mut params = UniformData::default();
    keep(&mut encoder_now);
    match picture {
        Picture::First(first) => {
            let mut pass = render_pass(&mut encoder_now, "smudge window check", &view, wgpu::LoadOp::Load);
            pass.set_pipeline(first);
            pass.draw(0..3, 0..1);
        }
        Picture::Back(drawn) => {
            let words: Vec<u8> = first().into_iter().flatten().collect();
            let usage = wgpu::BufferUsages::STORAGE | wgpu::BufferUsages::COPY_DST;
            let picture = super::buffer_init(device, "smudge window check picture", &words, usage);
            let whole = (&picture, 0, LAYER.0 * 4);
            if !drawn.draw(gpu, &mut encoder_now, &mut params, &uniforms, whole, &layer, [0, 0], LAYER) {
                return Err(GpuError::Failed("the layer can't be drawn into".to_owned()));
            }
        }
    }
    let step =
        StepUniform { origin: [REACH.x0, REACH.y0], stride: row / 4, lays: 0, bbox: [BOX.x0, BOX.y0, BOX.x1, BOX.y1] };
    let groups = (BOX.width().div_ceil(8), BOX.height().div_ceil(8));
    for _ in 0..windows {
        // 1. the layer into the window's buffer
        match (fault, &stale) {
            (WindowFault::CopyNothing, _) => encoder_now.clear_buffer(&work, 0, None),
            (_, from) => gpu.copy_texture_to_buffer(
                &mut encoder_now,
                copy_at(from.as_ref().unwrap_or(&layer), REACH.x0, REACH.y0),
                in_buffer(&work, 0, row, height),
                extent(width, height),
            ),
        }
        // 2. the passes, the last laying nothing
        let picks = params.push(&step);
        let lays = params.push(&StepUniform { lays: 1, ..step });
        let nothing = params.push(&StepUniform { bbox: [0; 4], ..step });
        {
            let mut pass = encoder_now.begin_compute_pass(&wgpu::ComputePassDescriptor {
                label: Some("smudge window check"),
                timestamp_writes: None,
            });
            if fault != WindowFault::ComputeIdle {
                pass.set_pipeline(&made.step);
                pass.set_bind_group(0, &bind, &[picks]);
                pass.dispatch_workgroups(groups.0, groups.1, 1);
                pass.set_bind_group(0, &bind, &[lays]);
                pass.dispatch_workgroups(groups.0, groups.1, 1);
                pass.set_bind_group(0, &bind, &[nothing]);
                pass.dispatch_workgroups(1, 1, 1);
            }
        }
        // 3. its box back into the layer
        keep(&mut encoder_now);
        let start = in_window(REACH, BOX);
        let size = (BOX.width(), BOX.height());
        match (back, made.back.as_ref()) {
            (Back::Drawn, Some(drawn)) => {
                let from = if fault == WindowFault::BackClear { &empty } else { &work };
                let idle = matches!(fault, WindowFault::BackIdle | WindowFault::BacksIdle);
                let size = if idle { (0, 0) } else { size };
                let at = [BOX.x0, BOX.y0];
                if !drawn.draw(gpu, &mut encoder_now, &mut params, &uniforms, (from, start, row), &layer, at, size) {
                    return Err(GpuError::Failed("the layer can't be drawn into".to_owned()));
                }
            }
            (Back::Left, _) => {}
            _ if fault == WindowFault::BacksIdle => {}
            _ => gpu.copy_buffer_to_texture_through(
                &mut encoder_now,
                in_buffer(&work, start, row, size.1),
                copy_at(&layer, BOX.x0, BOX.y0),
                extent(size.0, size.1),
                None,
            ),
        }
        // each window in a submission of its own (see `Canvas::send_window_apart`)
        gpu.queue.write_buffer(&uniforms, 0, &params.data);
        let done = std::mem::replace(&mut encoder_now, encoder());
        gpu.queue.submit([done.finish()]);
    }
    // the buffer and the layer, read at once through one the CPU can map
    let layer_row = u64::from(LAYER.0 * 4).next_multiple_of(u64::from(wgpu::COPY_BYTES_PER_ROW_ALIGNMENT));
    let layer_at = bytes.next_multiple_of(u64::from(wgpu::COPY_BYTES_PER_ROW_ALIGNMENT));
    let read = device.create_buffer(&wgpu::BufferDescriptor {
        label: Some("smudge window check read"),
        size: layer_at + layer_row * u64::from(LAYER.1),
        usage: wgpu::BufferUsages::MAP_READ | wgpu::BufferUsages::COPY_DST,
        mapped_at_creation: false,
    });
    encoder_now.copy_buffer_to_buffer(&work, 0, &read, 0, bytes);
    gpu.copy_texture_to_buffer(
        &mut encoder_now,
        copy_at(&layer, 0, 0),
        wgpu::TexelCopyBufferInfo {
            buffer: &read,
            layout: wgpu::TexelCopyBufferLayout {
                offset: layer_at,
                bytes_per_row: u32::try_from(layer_row).ok(),
                rows_per_image: Some(LAYER.1),
            },
        },
        extent(LAYER.0, LAYER.1),
    );
    gpu.queue.submit([encoder_now.finish()]);
    let internal = pollster::block_on(internal.pop());
    let invalid = pollster::block_on(invalid.pop());
    if let Some(e) = internal.or(invalid) {
        return Err(GpuError::Failed(e.to_string()));
    }
    let (tx, mapped) = std::sync::mpsc::channel();
    read.slice(..).map_async(wgpu::MapMode::Read, move |r| {
        let _ = tx.send(r);
    });
    Ok(Sent { read, mapped, bytes, layer_at, layer_row })
}
#[cfg(test)]
mod tests {
    use super::*;

    /// This GPU's smudge windows hold, the check finds, on every backend the PC has (Vulkan,
    /// Direct3D 12, OpenGL with `WGPU_BACKEND=gl`), time after time, each within two seconds with
    /// other tests running beside it; and it is made unasked only on OpenGL.
    #[test]
    fn the_check_finds_this_gpu_s_windows_sound() {
        let Ok(gpu) = Gpu::headless() else { return eprintln!("skipped: no GPU") };
        if !gpu.computes() {
            return eprintln!("skipped: no compute passes");
        }
        let backend = gpu.adapter.get_info().backend;
        let mut took = Vec::new();
        for _ in 0..12 {
            let started = Instant::now();
            assert_eq!(gpu.check_windows(), (Windows::Sound, WindowStep::None), "on {backend:?}");
            took.push(started.elapsed().as_secs_f64() * 1e3);
        }
        let first = took.first().copied().unwrap_or(0.0);
        let rest = took.iter().skip(1).copied().fold(0.0, f64::max);
        eprintln!("checked in {first:.1} ms the first time, {rest:.1} ms at most after, on {backend:?}");
        assert!(first < 2000.0 && rest < 2000.0, "{took:?}");
        assert_eq!(gpu.errors(), 0);
        // (not kept by a check a test asks for; the device's own is made on OpenGL alone)
        assert_eq!(gpu.windows_found(), None);
        assert!(gpu.windows.back.lock().is_ok_and(|left| left.is_none()));
        assert_eq!(gpu.windows(), Windows::Sound);
        assert_eq!(gpu.draws_windows_back(), gpu.is_gl());
        // the pipeline the device's check made for drawing windows back is the canvases' own:
        // taken by their pipelines, not made again
        let left = gpu.windows.back.lock().is_ok_and(|left| matches!(*left, Some(Some(_))));
        assert_eq!(left, gpu.is_gl());
        let pipelines = gpu.canvas_pipelines();
        assert!(gpu.window_back_made().is_none());
        assert!(pipelines.compute.as_ref().is_some_and(|c| c.window_back.is_some()));
        assert_eq!(gpu.errors(), 0);
    }

    /// What the check adds to the way to the first canvas, in a release build (a measurement, made
    /// alone: `cargo test --release -p procraft-gpu --lib the_check_costs -- --ignored --nocapture`):
    /// beginning it and ending it, the canvases' pipelines made between (the first time; a wait as
    /// long after), less making the pipeline that draws windows back (the canvases' own, made for
    /// them). Measured on an RTX 5060: OpenGL 16.1 to 16.9 ms the first time, 11 to 18 made again
    /// (median); Vulkan 7.0 to 9.5 and 2.8 to 3.0; Direct3D 12 40 to 54 (its compute pipeline's
    /// compile) and 6.7 to 7.0. The check was 16.7 to 17.5 and 12 to 13 on OpenGL made whole before
    /// the pipelines, with three pipelines of its own and two waits. An aim of 10 ms and 5 isn't met
    /// on OpenGL, where each creation, submission and wait takes the driver's context: what it
    /// finds is kept between runs instead (see the module's note), so a GPU and driver pay it once.
    /// Held to 30 ms the first time (100 on Direct3D 12, where the app never makes it) and 20 ms
    /// made again: about twice what it takes, so that a step added to it, or a wait, shows. (The
    /// first run after the check's shaders change pays the driver's cold shader cache, 90 to 230
    /// ms: run it again.)
    #[test]
    #[ignore = "a measurement, made in release"]
    fn the_check_costs_a_few_milliseconds_in_release() {
        if cfg!(debug_assertions) {
            return eprintln!("skipped: a debug build");
        }
        let Ok(gpu) = Gpu::headless() else { return eprintln!("skipped: no GPU") };
        if !gpu.computes() {
            return eprintln!("skipped: no compute passes");
        }
        // (the pipelines made between check nothing themselves)
        gpu.settle_windows(Windows::Sound);
        let backend = gpu.adapter.get_info().backend;
        let ms = |t: Instant| t.elapsed().as_secs_f64() * 1e3;
        let (mut added, mut whole, mut between) = (Vec::new(), Vec::new(), 0.0);
        for i in 0..11 {
            let t = Instant::now();
            let begun = begun(&gpu);
            let begin_ms = ms(t);
            let back_ms = begun.sent.as_ref().map_or(0.0, |(made, _)| made.back_ms);
            let t = Instant::now();
            if i == 0 {
                drop(gpu.canvas_pipelines());
                between = ms(t);
            } else {
                std::thread::sleep(std::time::Duration::from_millis(30));
            }
            let t = Instant::now();
            assert_eq!(ended(&gpu, begun, false), (Windows::Sound, WindowStep::None), "on {backend:?}");
            whole.push(begin_ms + ms(t));
            added.push(begin_ms + ms(t) - back_ms);
        }
        // and made whole at once, its wait in it
        let t = Instant::now();
        assert_eq!(gpu.check_windows(), (Windows::Sound, WindowStep::None));
        let at_once = ms(t);
        let first = added.first().copied().unwrap_or(0.0);
        let mut again = added.split_off(1);
        again.sort_by(f64::total_cmp);
        let median = again.get(again.len() / 2).copied().unwrap_or(0.0);
        eprintln!(
            "COST on {backend:?}: {first:.2} ms added the first time ({:.2} with the window back; the pipelines \
             between {between:.0} ms), {median:.2} made again (median of {}; {:.2} to {:.2}); {at_once:.2} made \
             at once",
            whole.first().copied().unwrap_or(0.0),
            again.len(),
            again.first().copied().unwrap_or(0.0),
            again.last().copied().unwrap_or(0.0)
        );
        let first_most = if backend == wgpu::Backend::Dx12 { 100.0 } else { 30.0 };
        assert!(first < first_most && median < 20.0, "{first} ms the first time, {median} ms made again");
        assert_eq!(gpu.errors(), 0);
    }

    /// Each step made to go wrong is the step the check names, and takes its way out: a buffer
    /// that is wrong (the copy in stale or empty, the passes idle) and windows that go back wrong
    /// both ways leave the device without compute passes; a draw back that draws nothing, or
    /// clears its box, has windows copied back. A check that can't be made leaves it without
    /// compute passes too.
    #[test]
    fn each_step_gone_wrong_is_named_and_takes_its_way_out() {
        let cases = [
            (WindowFault::CopyStale, Windows::Unsound, WindowStep::CopyInStale),
            (WindowFault::CopyNothing, Windows::Unsound, WindowStep::CopyInEmpty),
            (WindowFault::ComputeIdle, Windows::Unsound, WindowStep::ComputeIdle),
            (WindowFault::BackIdle, Windows::CopiedBack, WindowStep::BackIdle),
            (WindowFault::BackClear, Windows::CopiedBack, WindowStep::BackOther),
            (WindowFault::BacksIdle, Windows::Unsound, WindowStep::BackIdle),
            (WindowFault::CheckFails, Windows::Unsound, WindowStep::Unmade),
        ];
        for (fault, windows, step) in cases {
            let Ok(gpu) = Gpu::headless() else { return eprintln!("skipped: no GPU") };
            if !gpu.computes() {
                return eprintln!("skipped: no compute passes");
            }
            gpu.emulate_window_fault(fault);
            let started = Instant::now();
            assert_eq!(gpu.check_windows(), (windows, step), "{fault:?}");
            eprintln!("{fault:?}: {windows:?}, {step:?} in {:.1} ms", started.elapsed().as_secs_f64() * 1e3);
            // (with a fault made, the device's own check is made on any backend, and kept)
            assert_eq!(gpu.windows(), windows, "{fault:?}");
            assert_eq!(gpu.windows_found(), Some(windows));
            assert!(!gpu.draws_windows_back(), "{fault:?}");
            assert_eq!(gpu.errors(), 0, "{fault:?}");
        }
    }

    /// The file keeps a finding a line each under its key, the latest first: one kept again
    /// replaces its line, the oldest goes past [`KEPT_MOST`], and lines that don't read as one (a
    /// file damaged or cut short) are passed over, and go at the next write.
    #[test]
    fn findings_are_kept_a_line_each_the_latest_first_and_read_leniently() {
        let dir = std::env::temp_dir().join(format!("procraft-windows-kept-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        let file = dir.join("app").join(KEPT_FILE);
        let read = || std::fs::read_to_string(&file).unwrap();
        assert_eq!(kept_finding(&file, "a"), None, "none kept yet");
        keep_finding(&file, "a", Windows::CopiedBack).unwrap();
        keep_finding(&file, "b", Windows::Unsound).unwrap();
        assert_eq!(kept_finding(&file, "a"), Some(Windows::CopiedBack));
        assert_eq!(kept_finding(&file, "b"), Some(Windows::Unsound));
        assert_eq!(kept_finding(&file, "c"), None);
        keep_finding(&file, "a", Windows::Sound).unwrap();
        assert_eq!(read(), "sound\ta\nunsound\tb\n");
        // damaged
        std::fs::write(&file, "sound\nwet\tc\n\tsound\nunsound\tb\nsou").unwrap();
        assert_eq!(kept_finding(&file, "c"), None);
        assert_eq!(kept_finding(&file, "sound"), None);
        assert_eq!(kept_finding(&file, "b"), Some(Windows::Unsound));
        keep_finding(&file, "d", Windows::Sound).unwrap();
        assert_eq!(read(), "sound\td\nunsound\tb\n");
        // past the most kept, the oldest go
        for i in 0..KEPT_MOST {
            keep_finding(&file, &format!("gpu {i}"), Windows::Sound).unwrap();
        }
        assert_eq!(read().lines().count(), KEPT_MOST);
        assert!(read().starts_with(&format!("sound\tgpu {}\n", KEPT_MOST - 1)), "{}", read());
        assert_eq!(kept_finding(&file, "b"), None, "the oldest went");
        assert!(!dir.join("app").join(format!("{KEPT_FILE}.new")).exists());
        let _ = std::fs::remove_dir_all(&dir);
    }

    /// A device's finding is kept between runs for its GPU and driver in the app's build, and the
    /// next run's device takes it without checking, in under 5 ms: one this GPU's own check never
    /// comes to (copied back) is taken as kept, and an unsound one has the canvases' pipelines made
    /// without compute passes. A driver or build that differs has it checked again; a device with
    /// a test's fault neither takes nor keeps one, and a check that couldn't be made isn't kept.
    /// The runs on OpenGL alone, where the check is made (`WGPU_BACKEND=gl`).
    #[test]
    fn a_finding_is_kept_for_its_gpu_and_driver_and_taken_by_the_next_run() {
        const BUILD: &str = "1795631556978 vendor/device:14/UP1A.231005.007:user/release-keys";
        const UPDATED: &str = "1795700000000 vendor/device:14/UP1A.231005.007:user/release-keys";
        let Ok(gpu) = Gpu::headless() else { return eprintln!("skipped: no GPU") };
        if !gpu.computes() {
            return eprintln!("skipped: no compute passes");
        }
        let dir = std::env::temp_dir().join(format!("procraft-windows-runs-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        let file = dir.join(KEPT_FILE);
        let info = gpu.adapter.get_info();
        let key = kept_key(&info, BUILD);
        assert!(!key.contains(['\n', '\r', '\t']) && key.contains(BUILD), "{key}");
        let mut updated = info.clone();
        updated.driver_info.push_str(" (updated)");
        assert_ne!(kept_key(&updated, BUILD), key, "a driver updated");
        assert_ne!(kept_key(&info, UPDATED), key, "the app or the system updated");
        // a check that couldn't be made isn't kept; one made is
        gpu.keep_windows_in(dir.clone(), BUILD);
        assert_eq!(gpu.found_kept((Windows::Unsound, WindowStep::Unmade)), Windows::Unsound);
        assert!(!file.exists());
        assert_eq!(gpu.found_kept((Windows::CopiedBack, WindowStep::BackIdle)), Windows::CopiedBack);
        assert_eq!(kept_finding(&file, &key), Some(Windows::CopiedBack));
        assert_eq!(gpu.errors(), 0);
        if !gpu.is_gl() {
            let _ = std::fs::remove_dir_all(&dir);
            return eprintln!("the runs skipped: the check is made on OpenGL alone");
        }
        let run = |build: &str| {
            let gpu = Gpu::headless().expect("a GPU again");
            gpu.keep_windows_in(dir.clone(), build);
            gpu
        };
        let checked = |gpu: &Gpu| gpu.windows.back.lock().is_ok_and(|left| matches!(*left, Some(Some(_))));
        // the first run checks, and keeps what it found
        std::fs::remove_file(&file).unwrap();
        let first = run(BUILD);
        assert_eq!(first.windows(), Windows::Sound);
        assert!(checked(&first));
        assert_eq!(kept_finding(&file, &key), Some(Windows::Sound));
        // the next takes what was kept, unchecked
        keep_finding(&file, &key, Windows::CopiedBack).unwrap();
        let next = run(BUILD);
        let started = Instant::now();
        assert_eq!(next.windows(), Windows::CopiedBack);
        let took = started.elapsed().as_secs_f64() * 1e3;
        assert!(!checked(&next) && !next.draws_windows_back());
        let pipelines = next.canvas_pipelines();
        assert!(pipelines.compute.as_ref().is_some_and(|c| c.window_back.is_some()), "made by the pipelines");
        // an unsound one: no compute passes, from the first canvas's pipelines
        keep_finding(&file, &key, Windows::Unsound).unwrap();
        let unsound = run(BUILD);
        assert!(unsound.canvas_pipelines().compute.is_none());
        assert_eq!(unsound.windows_found(), Some(Windows::Unsound));
        assert!(!checked(&unsound));
        // the app or the system updated: checked again, and kept beside
        let later = run(UPDATED);
        assert_eq!(later.windows(), Windows::Sound);
        assert!(checked(&later));
        assert_eq!(kept_finding(&file, &kept_key(&info, UPDATED)), Some(Windows::Sound));
        assert_eq!(kept_finding(&file, &key), Some(Windows::Unsound));
        // a test's fault: checked, nothing kept
        let faulty = run(BUILD);
        faulty.emulate_window_fault(WindowFault::BackIdle);
        assert_eq!(faulty.windows(), Windows::CopiedBack);
        assert_eq!(kept_finding(&file, &key), Some(Windows::Unsound));
        eprintln!("a kept finding taken in {took:.2} ms");
        assert!(took < 5.0, "{took} ms");
        for gpu in [&first, &next, &unsound, &later, &faulty] {
            assert_eq!(gpu.errors(), 0);
        }
        let _ = std::fs::remove_dir_all(&dir);
    }

    /// What the check expects is what its passes are written to do: the layer's pixels are all
    /// different and none the ground's, and a step moves the box's paint one pixel to the right,
    /// its first column taking the pixel outside the box.
    #[test]
    fn the_check_s_picture_tells_every_outcome_apart() {
        let start = first();
        assert_eq!(start.len(), LAYER_PIXELS);
        let mut seen = std::collections::HashSet::new();
        assert!(start.iter().all(|p| seen.insert(*p) && !near(*p, GROUND) && !near(*p, [0; 4])));
        let (once, twice) = (stepped(&start), stepped(&stepped(&start)));
        let width = LAYER.0 as usize;
        let at = |x: i32, y: i32| y as usize * width + x as usize;
        assert_eq!(once[at(BOX.x0, BOX.y0)], start[at(BOX.x0 - 1, BOX.y0)]);
        assert_eq!(twice[at(BOX.x0 + 1, BOX.y0)], start[at(BOX.x0 - 1, BOX.y0)]);
        assert_eq!(twice[at(BOX.x1 - 1, BOX.y1 - 1)], start[at(BOX.x1 - 3, BOX.y1 - 1)]);
        let moved = |a: &[[u8; 4]], b: &[[u8; 4]]| a.iter().zip(b).filter(|(p, q)| !near(**p, **q)).count();
        let cells = (BOX.width() * BOX.height()) as usize;
        assert_eq!(moved(&start, &once), cells);
        assert_eq!(moved(&once, &twice), cells - BOX.height() as usize);
        assert!(REACH.intersect(BOX) == BOX && BOX.x0 > REACH.x0, "the box and its left in the window");
        assert!(!BOX.width().is_multiple_of(8) && !BOX.height().is_multiple_of(8));
        assert!(row_bytes(REACH.width()) > REACH.width() * 4, "rows wider than the window");
    }
}
