//! Whether a GPU's smudge windows hold what a smudge puts through them (see `smudge.rs`): checked
//! once on each OpenGL (ES) device, before the canvases' pipelines are made.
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
//! back. The buffer and the layer are then read: each should hold the layer's paint moved two
//! steps. Where they do, windows go as before. Where they don't, a window is tried alone, its
//! buffer read before anything goes back: a buffer that is wrong (the copy in or the passes) leaves
//! the device without compute passes, its canvases' pipelines made as an old GPU's are, so that
//! smudges, wet paint and strokes laid by their rule go through the fragment passes
//! (`fragments.rs`). A buffer that is right has its windows tried copied back in place of drawn:
//! right so, they are copied back on this device; wrong so as well, it goes without compute passes
//! too. The log says what was found, and names the step.
//!
//! Elsewhere (Vulkan, Direct3D, Metal) nothing is checked: a copy and a pass there do what the API
//! says, or the canvas wouldn't be made at all.

use std::num::NonZeroU64;
use std::sync::OnceLock;
use std::sync::atomic::{AtomicU8, Ordering};
use std::time::Instant;

use procraft_engine::geom::IRect;

use super::smudge::{WindowBack, in_buffer, in_window, row_bytes, window_buffer};
use super::{LAYER_FORMAT, UniformData, copy_at, extent, read_texture, render_pass, smudge_params};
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
}

impl Gpu {
    /// How this device's smudge windows go (see the module's note): checked the first time it is
    /// asked (as the canvases' pipelines are made), once a run, on OpenGL (ES) with compute passes
    /// (109 ms on an RTX 5060's OpenGL in a debug build, 59 ms made again); taken as sound
    /// elsewhere, unless a test has made a fault there.
    pub(crate) fn windows(&self) -> Windows {
        *self.windows.found.get_or_init(|| {
            let checks = self.computes() && (self.is_gl() || self.window_fault() != WindowFault::None);
            if checks { checked(self).0 } else { Windows::Sound }
        })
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
        checked(self)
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

/// The check's passes. `fs_first` draws the layer, each pixel a colour of its own (see [`first`]);
/// the compute passes move the paint in the window's box a pixel to the right, as a smudge's do:
/// `cs_pick` takes into what the brush carries, for each pixel of the box, the pixel on its left,
/// and `cs_lay` lays that where the selection lets it (all of it, here), each read and write held
/// to its buffer's length as the smudge's are.
pub(crate) const CHECK: &str = r"
struct Step {
    // the window's first pixel in the layer, its words a row, and its rows
    origin: vec2<i32>,
    stride: u32,
    rows: u32,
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

fn box_side() -> vec2<u32> {
    return vec2<u32>(max(st.bbox.zw - st.bbox.xy, vec2<i32>(0)));
}

@compute @workgroup_size(8, 8)
fn cs_pick(@builtin(global_invocation_id) id: vec3<u32>) {
    let side = box_side();
    if (id.x >= side.x || id.y >= side.y) {
        return;
    }
    let k = id.y * side.x + id.x;
    if (k >= arrayLength(&carry)) {
        return;
    }
    carry[k] = work_at(st.bbox.xy + vec2<i32>(id.xy) - vec2<i32>(1, 0));
}

@compute @workgroup_size(8, 8)
fn cs_lay(@builtin(global_invocation_id) id: vec3<u32>) {
    let side = box_side();
    if (id.x >= side.x || id.y >= side.y) {
        return;
    }
    let p = st.bbox.xy + vec2<i32>(id.xy);
    let k = id.y * side.x + id.x;
    let i = window_index(p);
    if (k >= arrayLength(&carry) || i >= arrayLength(&work) || selected_at(p) < 0.5) {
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
    rows: u32,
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

/// What a run of the check read back: the window's buffer, and the layer.
struct Read {
    words: Vec<u32>,
    layer: Vec<[u8; 4]>,
}

/// What the check's runs are made with: its passes' pipelines, and the canvases' own for drawing
/// a window back (none where the GPU can't make it: its canvases copy windows back then).
struct Made {
    first: wgpu::RenderPipeline,
    layout: wgpu::BindGroupLayout,
    pick: wgpu::ComputePipeline,
    lay: wgpu::ComputePipeline,
    back: Option<WindowBack>,
}

/// What the check found on this GPU, and the step it found wrong, said in the log with what it
/// took; a check that can't be made leaves the device without compute passes.
fn checked(gpu: &Gpu) -> (Windows, WindowStep) {
    let started = Instant::now();
    let found = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| tried(gpu)));
    let ms = started.elapsed().as_secs_f64() * 1e3;
    let unmade = |why: &str| {
        log::warn!(
            "smudge windows couldn't be checked on this GPU: {why}: strokes, smudges and wet paint are laid in \
             fragment passes (in {ms:.1} ms)"
        );
        (Windows::Unsound, WindowStep::Unmade)
    };
    match found {
        Ok(Ok(Found { windows: Windows::Sound, drawn, .. })) => {
            let back = if drawn { "drawn back" } else { "copied back" };
            log::info!(
                "smudge windows hold on this GPU, copied in, worked on by compute passes and {back} (checked in {ms:.1} ms)"
            );
            (Windows::Sound, WindowStep::None)
        }
        Ok(Ok(Found { windows, step, counts, .. })) => {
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
        Ok(Err(e)) => unmade(&e.to_string()),
        Err(panic) => unmade(&format!("it panicked: {}", crate::panic_message(panic.as_ref()))),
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

/// The check (see the module's note).
fn tried(gpu: &Gpu) -> Result<Found, GpuError> {
    let fault = gpu.window_fault();
    if fault == WindowFault::CheckFails {
        return Err(GpuError::Failed("a test's fault".to_owned()));
    }
    let made = made(gpu)?;
    let (start, once, twice) = (first(), stepped(&first()), stepped(&stepped(&first())));
    // two windows, one after the other, as the canvases put them back
    let drawn = made.back.is_some();
    let both = run(gpu, &made, 2, if drawn { Back::Drawn } else { Back::Copied }, fault)?;
    let (buffer_right, layer_right) = (window_like(&both.words, &twice), layer_like(&both.layer, &twice));
    let counts = format!(
        "after two windows {buffer_right} of {WINDOW_PIXELS} pixels right in the buffer, {layer_right} of \
         {LAYER_PIXELS} in the layer"
    );
    if buffer_right == WINDOW_PIXELS && layer_right == LAYER_PIXELS {
        return Ok(Found { windows: Windows::Sound, step: WindowStep::None, drawn, counts });
    }
    // one window alone, its buffer as the passes left it
    let alone = run(gpu, &made, 1, Back::Left, fault)?;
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
    let copied = run(gpu, &made, 2, Back::Copied, fault)?;
    let (buffer_right, layer_right) = (window_like(&copied.words, &twice), layer_like(&copied.layer, &twice));
    let counts = format!("{counts}; copied back, {buffer_right} in the buffer and {layer_right} in the layer");
    let windows = if buffer_right == WINDOW_PIXELS && layer_right == LAYER_PIXELS {
        Windows::CopiedBack
    } else {
        Windows::Unsound
    };
    Ok(Found { windows, step, drawn, counts })
}

/// The check's pipelines (see [`Made`]); an error where the device finds one wrong or its driver
/// can't make it.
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
    let pass = |entry| {
        crate::compute_pipeline(
            device,
            &wgpu::ComputePipelineDescriptor {
                label: Some("smudge window check"),
                layout: Some(&passes),
                module: &module,
                entry_point: Some(entry),
                compilation_options: Default::default(),
                cache: None,
            },
        )
    };
    let (pick, lay) = (pass("cs_pick"), pass("cs_lay"));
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
                module: &module,
                entry_point: Some("vs"),
                compilation_options: Default::default(),
                buffers: &[],
            },
            fragment: Some(wgpu::FragmentState {
                module: &module,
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
    if let Some(e) = internal.or(invalid) {
        return Err(GpuError::Failed(e.to_string()));
    }
    // (in its own error scope: none where it can't be made, as the canvases find it)
    let back = WindowBack::new(device, None);
    Ok(Made { first, layout, pick, lay, back })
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

/// A run of the check: a layer drawn, then `windows` windows over it one after the other, each
/// copied in, worked on and put back as `back` says, in a submission of its own (the first with
/// the layer's drawing); then the window's buffer and the layer read back. `fault` makes a step go
/// wrong, as a test asks.
fn run(gpu: &Gpu, made: &Made, windows: u32, back: Back, fault: WindowFault) -> Result<Read, GpuError> {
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
    // a slot for each window's passes, its last pass and its draw back
    let uniforms = smudge_params(device, u64::from(windows) * 3);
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
    keep(&mut encoder_now);
    {
        let mut pass = render_pass(&mut encoder_now, "smudge window check", &view, wgpu::LoadOp::Load);
        pass.set_pipeline(&made.first);
        pass.draw(0..3, 0..1);
    }
    let step = StepUniform {
        origin: [REACH.x0, REACH.y0],
        stride: row / 4,
        rows: height,
        bbox: [BOX.x0, BOX.y0, BOX.x1, BOX.y1],
    };
    let groups = (BOX.width().div_ceil(8), BOX.height().div_ceil(8));
    let mut params = UniformData::default();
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
        let moves = params.push(&step);
        let nothing = params.push(&StepUniform { bbox: [0; 4], ..step });
        {
            let mut pass = encoder_now.begin_compute_pass(&wgpu::ComputePassDescriptor {
                label: Some("smudge window check"),
                timestamp_writes: None,
            });
            if fault != WindowFault::ComputeIdle {
                pass.set_bind_group(0, &bind, &[moves]);
                pass.set_pipeline(&made.pick);
                pass.dispatch_workgroups(groups.0, groups.1, 1);
                pass.set_pipeline(&made.lay);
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
    // the buffer, read through one the CPU can map
    let read = device.create_buffer(&wgpu::BufferDescriptor {
        label: Some("smudge window check read"),
        size: bytes,
        usage: wgpu::BufferUsages::MAP_READ | wgpu::BufferUsages::COPY_DST,
        mapped_at_creation: false,
    });
    encoder_now.copy_buffer_to_buffer(&work, 0, &read, 0, bytes);
    gpu.queue.submit([encoder_now.finish()]);
    let internal = pollster::block_on(internal.pop());
    let invalid = pollster::block_on(invalid.pop());
    if let Some(e) = internal.or(invalid) {
        return Err(GpuError::Failed(e.to_string()));
    }
    let (tx, rx) = std::sync::mpsc::channel();
    read.slice(..).map_async(wgpu::MapMode::Read, move |r| {
        let _ = tx.send(r);
    });
    crate::poll(device, wgpu::PollType::wait_indefinitely())?;
    match rx.try_recv() {
        Ok(Ok(())) => {}
        Ok(Err(e)) => return Err(GpuError::Readback(e.to_string())),
        Err(e) => return Err(GpuError::Readback(e.to_string())),
    }
    let words = {
        let mapped = read.slice(..).get_mapped_range().map_err(|e| GpuError::Readback(e.to_string()))?;
        mapped.as_chunks::<4>().0.iter().map(|b| u32::from_le_bytes(*b)).collect()
    };
    read.unmap();
    let pixels = read_texture(gpu, &layer, LAYER.0, LAYER.1)?;
    Ok(Read { words, layer: pixels.as_chunks::<4>().0.to_vec() })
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
        assert_eq!(gpu.windows(), Windows::Sound);
        assert_eq!(gpu.draws_windows_back(), gpu.is_gl());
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
