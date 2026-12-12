//! The device's queue as wgpu's, with what each thread sends on it counted: a submission, a write to
//! a buffer or a texture (each records the GPU's commands, barriers among them, on the thread that
//! makes it), a frame shown. The app's own thread is to send nothing: its touches hand their work to
//! the frames, which the render thread draws (see `touch/mail.rs` in the core). A driver crashed in
//! a barrier recorded as a touch's call laid a heavy stroke whole on that thread.
//!
//! It also keeps the GPU from falling far behind what is sent to it (see [`MOST_IN_FLIGHT`]).

use std::cell::Cell;
use std::collections::VecDeque;
use std::sync::{Arc, Mutex, PoisonError};
use std::time::Duration;

thread_local! {
    /// What this thread has sent to any GPU so far (see [`work_sent_here`]).
    // (already const: clippy 1.99 asks for it again when built for Android)
    #[allow(clippy::missing_const_for_thread_local)]
    static SENT_HERE: Cell<u64> = const { Cell::new(0) };
}

fn sent_here() {
    SENT_HERE.with(|sent| sent.set(sent.get().wrapping_add(1)));
}

/// How many times this thread has sent work to a GPU so far: submissions, writes to buffers and
/// textures, frames shown. Two looks around a call tell whether it sent any (for tests).
pub fn work_sent_here() -> u64 {
    SENT_HERE.with(Cell::get)
}

/// The most submissions the GPU is let fall behind by: one sent past them first waits for all but
/// the newest half of them. wgpu gives each submission a command pool (two with the queue's own
/// writes) and keeps every pool it ever needed at once, for the device's life, and a tablet's
/// Vulkan driver (Adreno 750) keeps in each what the most work recorded in it took (see the
/// canvas's `STROKES_AT_ONCE`). Unbounded, the pools grew with the pieces a burst sent ahead of the
/// GPU: a vector layer of 384 strokes laid again thirty times, four strokes a piece, left 58 pools
/// holding 10,400 of the driver's mappings; held to this, 46 and 8,400, however long the burst.
/// Frames and strokes send a few submissions at a time and never come near it.
const MOST_IN_FLIGHT: usize = 32;

/// The longest a submission waits for those before it (see [`MOST_IN_FLIGHT`]): past that the GPU
/// is let fall further behind (a long piece of work, or a hung driver) rather than hold the app.
const IN_FLIGHT_WAIT_MOST: Duration = Duration::from_secs(2);

/// A device's queue (see the module's notes): wgpu's, each submission and write counted, and the
/// GPU kept within [`MOST_IN_FLIGHT`] submissions of what is sent.
#[derive(Clone, Debug)]
pub struct Queue {
    queue: wgpu::Queue,
    device: wgpu::Device,
    /// The submissions sent and not yet known to be done, oldest first.
    in_flight: Arc<Mutex<VecDeque<wgpu::SubmissionIndex>>>,
}

impl Queue {
    pub(crate) fn new(queue: wgpu::Queue, device: wgpu::Device) -> Queue {
        Queue { queue, device, in_flight: Arc::default() }
    }

    /// [`wgpu::Queue::submit`], counted; past [`MOST_IN_FLIGHT`] submissions not known to be done,
    /// it waits for all but the newest half of them first (the GPU finishes them in order), so
    /// that a burst waits every so often rather than at each.
    pub fn submit<I: IntoIterator<Item = wgpu::CommandBuffer>>(&self, command_buffers: I) -> wgpu::SubmissionIndex {
        sent_here();
        let index = self.queue.submit(command_buffers);
        crate::slow_model::submitted(&self.device, &index);
        self.in_flight.lock().unwrap_or_else(PoisonError::into_inner).push_back(index.clone());
        self.wait_past(MOST_IN_FLIGHT);
        index
    }

    /// Waits for all but the newest half of [`MOST_IN_FLIGHT`] submissions not known to be done,
    /// as a submission past them would: for a caller about to send some while holding what others
    /// wait on (a read, about to take the canvas), so that it waits here, holding nothing, and its
    /// own submissions then have room. A read waited in its hold of the canvas for the GPU's backlog
    /// (a weak GPU's frames), the touches and frames waiting behind it.
    pub fn catch_up(&self) {
        self.wait_past(MOST_IN_FLIGHT / 2);
    }

    /// Past `most` submissions not known to be done, waits for all but the newest half of
    /// [`MOST_IN_FLIGHT`] of them (the GPU finishes them in order).
    fn wait_past(&self, most: usize) {
        let wait_for = {
            let mut in_flight = self.in_flight.lock().unwrap_or_else(PoisonError::into_inner);
            if in_flight.len() > most {
                let older = in_flight.len() - MOST_IN_FLIGHT / 2;
                in_flight.drain(..older).next_back()
            } else {
                None
            }
        };
        if let Some(older) = wait_for {
            // (one that runs out of time, or a device lost, is said by the poll if at all)
            let wait = wgpu::PollType::Wait { submission_index: Some(older), timeout: Some(IN_FLIGHT_WAIT_MOST) };
            let _ = crate::poll(&self.device, wait);
        }
    }

    /// [`wgpu::Queue::write_buffer`], counted.
    pub fn write_buffer(&self, buffer: &wgpu::Buffer, offset: wgpu::BufferAddress, data: &[u8]) {
        sent_here();
        self.queue.write_buffer(buffer, offset, data);
    }

    /// [`wgpu::Queue::write_texture`], counted.
    pub fn write_texture(
        &self,
        texture: wgpu::TexelCopyTextureInfo<'_>,
        data: &[u8],
        data_layout: wgpu::TexelCopyBufferLayout,
        size: wgpu::Extent3d,
    ) {
        sent_here();
        self.queue.write_texture(texture, data, data_layout, size);
    }

    /// [`wgpu::Queue::present`], counted (a frame never drawn to is cleared as it is shown).
    pub fn present(&self, frame: wgpu::SurfaceTexture) {
        sent_here();
        self.queue.present(frame);
    }
}

impl std::ops::Deref for Queue {
    type Target = wgpu::Queue;

    fn deref(&self) -> &wgpu::Queue {
        &self.queue
    }
}

#[cfg(test)]
mod tests {
    use super::{MOST_IN_FLIGHT, work_sent_here};
    use std::time::{Duration, Instant};

    /// Each submission and write is counted on the thread that makes it, and only there.
    #[test]
    fn what_a_thread_sends_is_counted_on_it_alone() {
        let Ok(gpu) = crate::Gpu::headless() else { return eprintln!("skipped: no GPU") };
        let buffer = gpu.device.create_buffer(&wgpu::BufferDescriptor {
            label: Some("counted"),
            size: 256,
            usage: wgpu::BufferUsages::COPY_DST,
            mapped_at_creation: false,
        });
        let before = work_sent_here();
        gpu.queue.write_buffer(&buffer, 0, &[1; 16]);
        let encoder = gpu.device.create_command_encoder(&Default::default());
        gpu.queue.submit([encoder.finish()]);
        assert_eq!(work_sent_here() - before, 2);
        // another thread's work isn't this one's
        let elsewhere = {
            let (queue, buffer) = (gpu.queue.clone(), buffer.clone());
            std::thread::spawn(move || {
                let before = work_sent_here();
                queue.write_buffer(&buffer, 16, &[2; 16]);
                queue.submit(std::iter::empty());
                work_sent_here() - before
            })
            .join()
            .unwrap()
        };
        assert_eq!(elsewhere, 2);
        assert_eq!(work_sent_here() - before, 2);
        gpu.wait().unwrap();
        assert_eq!(gpu.errors(), 0);
    }

    /// Small submissions sent in a burst behind long work (copies to and fro of two big textures)
    /// leave the GPU at most [`MOST_IN_FLIGHT`] behind: one past them waits for the GPU. Before,
    /// all of them were left to it at once, wgpu keeping a command pool for each for good (with
    /// what the Adreno Vulkan driver keeps in it). Printed: the most found in flight, and how long
    /// the burst and the long work took. `LONG_WAIT_COPIES` (600) says how much work that is.
    #[test]
    fn a_burst_of_submissions_never_leaves_the_gpu_more_than_its_most_behind() {
        let Ok(gpu) = crate::Gpu::headless() else { return eprintln!("skipped: no GPU") };
        let copies: usize = std::env::var("LONG_WAIT_COPIES").ok().and_then(|v| v.parse().ok()).unwrap_or(600);
        let size = wgpu::Extent3d { width: 4096, height: 4096, depth_or_array_layers: 1 };
        let texture = |label| {
            gpu.device.create_texture(&wgpu::TextureDescriptor {
                label: Some(label),
                size,
                mip_level_count: 1,
                sample_count: 1,
                dimension: wgpu::TextureDimension::D2,
                format: wgpu::TextureFormat::Rgba8Unorm,
                usage: wgpu::TextureUsages::COPY_SRC | wgpu::TextureUsages::COPY_DST,
                view_formats: &[],
            })
        };
        let (a, b) = (texture("a"), texture("b"));
        let small = gpu.device.create_buffer(&wgpu::BufferDescriptor {
            label: Some("small"),
            size: 256,
            usage: wgpu::BufferUsages::COPY_DST,
            mapped_at_creation: false,
        });
        // whether `index` is done, looked at without waiting
        let done = |index: &wgpu::SubmissionIndex| {
            let now = wgpu::PollType::Wait { submission_index: Some(index.clone()), timeout: Some(Duration::ZERO) };
            crate::poll(&gpu.device, now).is_ok()
        };
        gpu.wait().unwrap();
        let mut encoder = gpu.device.create_command_encoder(&Default::default());
        for _ in 0..copies {
            encoder.copy_texture_to_texture(a.as_image_copy(), b.as_image_copy(), size);
            encoder.copy_texture_to_texture(b.as_image_copy(), a.as_image_copy(), size);
        }
        let long = gpu.queue.submit([encoder.finish()]);
        let started = Instant::now();
        // the burst: each looked at as it is sent, how many sent the GPU hasn't finished (it
        // finishes them in order)
        let (mut sent, mut first_left, mut most) = (Vec::new(), 0, 0);
        let mut behind_at_first = false;
        for k in 0..4 * MOST_IN_FLIGHT {
            let mut encoder = gpu.device.create_command_encoder(&Default::default());
            encoder.clear_buffer(&small, 0, None);
            sent.push(gpu.queue.submit([encoder.finish()]));
            while sent.get(first_left).is_some_and(done) {
                first_left += 1;
            }
            if k == 0 {
                behind_at_first = !done(&long);
            }
            most = most.max(sent.len() - first_left);
        }
        let burst = started.elapsed();
        gpu.wait().unwrap();
        let worked = started.elapsed();
        println!(
            "{}: {} small submissions sent behind long copies in {} ms, all of it done in {} ms; the most the GPU was \
             behind: {most} (at most {MOST_IN_FLIGHT})",
            gpu.adapter.get_info().name,
            sent.len(),
            burst.as_millis(),
            worked.as_millis()
        );
        assert!(most <= MOST_IN_FLIGHT, "the GPU was {most} submissions behind");
        assert_eq!(gpu.errors(), 0);
        // (a GPU through the long work before the burst came near the most, as OpenGL ES on an
        // Adreno 750 was in 26 ms, has nothing to wait for: shown, not failed)
        if !behind_at_first || most < MOST_IN_FLIGHT / 2 {
            eprintln!("the GPU kept up with the burst: nothing waited");
        }
    }

    /// A queue caught up (as a read does before it takes the canvas) has room for half of
    /// [`MOST_IN_FLIGHT`] submissions more, none of which waits: before, a read's own submissions,
    /// sent in its hold of the canvas, waited there for the older half of the GPU's backlog.
    /// Printed: how many submissions were in flight before and after catching up.
    #[test]
    fn a_caught_up_queue_sends_half_its_most_without_a_wait() {
        let Ok(gpu) = crate::Gpu::headless() else { return eprintln!("skipped: no GPU") };
        let send = || gpu.queue.submit([gpu.device.create_command_encoder(&Default::default()).finish()]);
        let in_flight = || gpu.queue.in_flight.lock().unwrap().len();
        for _ in 0..MOST_IN_FLIGHT + 5 {
            send();
        }
        let before = in_flight();
        gpu.queue.catch_up();
        let after = in_flight();
        println!("in flight: {before} before catching up, {after} after");
        assert!(before <= MOST_IN_FLIGHT && after <= MOST_IN_FLIGHT / 2, "{before} in flight, then {after}");
        for i in 0..MOST_IN_FLIGHT / 2 {
            send();
            assert_eq!(in_flight(), after + i + 1, "submission {i} after catching up waited");
        }
    }
}
