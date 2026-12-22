//! Measures how long a frame takes on the CPU and on the GPU, for `--measure`.

use std::collections::BTreeMap;
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, Ordering};
use std::time::Duration;

use fauna::math::{count, float};
use game_toolkit::prelude::{Graphics, wgpu};

/// The points in a frame where the GPU's clock is read.
#[derive(Clone, Copy, Debug)]
pub enum Mark {
    /// Before anything.
    Start,
    /// After the shadows of the plants.
    Shadows,
    /// After the ground.
    Ground,
    /// After the plants.
    Plants,
}

/// Where the readings of a frame are. Only one frame is measured at a time, and nothing waits for
/// it: a GPU that runs dry lowers its clock.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum State {
    /// The next frame will be measured.
    Idle,
    /// The frame has recorded them.
    Recorded,
    /// The CPU has asked for them.
    Asked,
}

/// Number of [`Mark`]s.
const MARKS: u32 = 4;

/// The clock.
pub struct Meter {
    /// The GPU's clock readings.
    queries: wgpu::QuerySet,
    /// Where they go first.
    resolved: wgpu::Buffer,
    /// Where the CPU can read them.
    readable: wgpu::Buffer,
    /// Frames measured.
    frames: u32,
    /// Frames shown since the clock began, measured or not.
    shown: u32,
    /// When the clock began.
    since: web_time::Instant,
    /// Milliseconds between the marks, and on the CPU, for all frames.
    total: [f32; MARKS as usize],
    /// The longest time on the CPU.
    worst: f32,
    /// Milliseconds of each render pass by its label, from the toolkit's pass timer; passes
    /// with the same label add up.
    passes: BTreeMap<String, f32>,
    /// Frames whose passes the toolkit timed.
    timed: u32,
    /// How far the readings on their way are.
    state: State,
    /// Set when [`Self::readable`] can be read.
    is_mapped: Arc<AtomicBool>,
}

/// The features that a [`Meter`] needs.
pub const FEATURES: wgpu::Features =
    wgpu::Features::TIMESTAMP_QUERY.union(wgpu::Features::TIMESTAMP_QUERY_INSIDE_ENCODERS);

impl Meter {
    /// A clock, if the GPU has one. It also times each render pass.
    pub fn new(gfx: &mut Graphics) -> Option<Self> {
        if !gfx.device().features().contains(FEATURES) || !gfx.set_pass_timing(true) {
            return None;
        }
        let device = gfx.device();
        let buffer = |usage| {
            device.create_buffer(&wgpu::BufferDescriptor {
                label: Some("studio.meter"),
                size: u64::from(MARKS) * 8,
                usage: usage | wgpu::BufferUsages::COPY_DST,
                mapped_at_creation: false,
            })
        };

        Some(Self {
            queries: device.create_query_set(&wgpu::QuerySetDescriptor {
                label: Some("studio.meter"),
                ty: wgpu::QueryType::Timestamp,
                count: MARKS,
            }),
            resolved: buffer(wgpu::BufferUsages::QUERY_RESOLVE | wgpu::BufferUsages::COPY_SRC),
            readable: buffer(wgpu::BufferUsages::MAP_READ),
            frames: 0,
            shown: 0,
            since: web_time::Instant::now(),
            total: [0.0; MARKS as usize],
            worst: 0.0,
            passes: BTreeMap::new(),
            timed: 0,
            state: State::Idle,
            is_mapped: Arc::default(),
        })
    }

    /// Read the clock at `mark`.
    pub fn mark(&mut self, encoder: &mut wgpu::CommandEncoder, mark: Mark) {
        if self.state != State::Idle {
            return;
        }
        encoder.write_timestamp(&self.queries, mark as u32);
        if matches!(mark, Mark::Plants) {
            encoder.resolve_query_set(&self.queries, 0..MARKS, &self.resolved, 0);
            encoder.copy_buffer_to_buffer(
                &self.resolved,
                0,
                &self.readable,
                0,
                u64::from(MARKS) * 8,
            );
            self.state = State::Recorded;
        }
    }

    /// Add the readings that have arrived, and the time `cpu` of the last frame.
    pub fn collect(&mut self, gfx: &mut Graphics, cpu: Duration) {
        if let Some(passes) = gfx.take_pass_timings() {
            self.timed += 1;
            for pass in passes {
                *self.passes.entry(pass.label).or_default() += pass.duration_ms;
            }
        }
        let cpu = cpu.as_secs_f32() * 1000.0;
        self.worst = self.worst.max(cpu);
        self.shown += 1;
        if self.state == State::Recorded {
            self.state = State::Asked;
            let is_mapped = Arc::clone(&self.is_mapped);
            let done = move |_| is_mapped.store(true, Ordering::Release);
            self.readable.slice(..).map_async(wgpu::MapMode::Read, done);
        }
        if gfx.device().poll(wgpu::PollType::Poll).is_err()
            || !self.is_mapped.swap(false, Ordering::Acquire)
        {
            return;
        }

        if let Ok(view) = self.readable.slice(..).get_mapped_range() {
            let ticks: Vec<u64> = view
                .chunks(8)
                .map(|b| u64::from_le_bytes(b.try_into().unwrap_or_default()))
                .collect();
            let period = gfx.queue().get_timestamp_period();
            for (total, pair) in self.total.iter_mut().zip(ticks.windows(2)) {
                let passed = Duration::from_nanos(pair[1].saturating_sub(pair[0]));
                *total += passed.as_secs_f32() * 1000.0 * period;
            }
        }
        self.readable.unmap();
        self.state = State::Idle;
        self.total[3] += cpu;
        self.frames += 1;
    }

    /// The averages as text.
    pub fn report(&self) -> String {
        let [shadows, ground, plants, cpu] = self
            .total
            .map(|t| t / float(count(self.frames.max(1) as usize)));
        let all = shadows + ground + plants;
        // Not every frame is measured, so the time of a frame comes from all that were shown.
        let frame = self.since.elapsed().as_secs_f32() * 1000.0 / float(self.shown.max(1));

        format!(
            "{} frames. GPU {all:.2} ms: shadows {shadows:.2}, ground {ground:.2}, plants {plants:.2}. CPU {cpu:.2} ms, at most {:.2}. A frame took {frame:.2} ms",
            self.frames, self.worst
        ) + &self.report_passes()
    }

    /// The time of each render pass in a frame, the longest first, on lines of their own.
    fn report_passes(&self) -> String {
        let frames = float(count(self.timed.max(1) as usize));
        let mut passes: Vec<_> = (self.passes.iter())
            .map(|(label, &total)| (label, total / frames))
            .collect();
        passes.sort_by(|a, b| b.1.total_cmp(&a.1));
        let all: f32 = passes.iter().map(|p| p.1).sum();
        let lines = passes
            .iter()
            .map(|(label, ms)| format!("\n  {ms:6.2} ms  {label}"));

        format!("\nRender passes, {all:.2} ms:") + &lines.collect::<String>()
    }
}
