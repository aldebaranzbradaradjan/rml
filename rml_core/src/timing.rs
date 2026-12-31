//! The time spent in the steps of a frame, measured with the `timing` feature and read with
//! [`crate::RmlEngine::take_timing`]. Without the feature, no clock is read and the totals
//! stay at 0 (`std::time::Instant` panics on wasm32-unknown-unknown).

/// Measures the time since it was started.
#[cfg(feature = "timing")]
pub(crate) struct Stopwatch(std::time::Instant);

/// Measures nothing (no `timing` feature).
#[cfg(not(feature = "timing"))]
pub(crate) struct Stopwatch;

#[cfg(feature = "timing")]
impl Stopwatch {
    pub(crate) fn start() -> Self {
        Self(std::time::Instant::now())
    }

    /// Add the time since the start to `total`, in microseconds.
    pub(crate) fn add_to(self, total: &mut u64) {
        *total += self.0.elapsed().as_micros() as u64;
    }

    /// Add the time since the start to `total`, in nanoseconds: for what takes less than a
    /// microsecond.
    pub(crate) fn add_ns_to(self, total: &mut u64) {
        *total += self.0.elapsed().as_nanos() as u64;
    }
}

#[cfg(not(feature = "timing"))]
impl Stopwatch {
    pub(crate) fn start() -> Self {
        Self
    }

    pub(crate) fn add_to(self, _total: &mut u64) {}

    pub(crate) fn add_ns_to(self, _total: &mut u64) {}
}

/// What the bindings cost, since the last [`crate::RmlEngine::take_binding_stats`]: how
/// many evaluations, and how they come in waves (the bindings queued together by a pass of
/// [`crate::RmlEngine::run_callbacks`], which nothing orders among themselves). The time is
/// measured with the `timing` feature only.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct BindingStats {
    /// Bindings evaluated: when created, and again in the waves.
    pub evaluations: u64,
    /// Of them, those evaluated when they were created.
    pub created: u64,
    /// Time in the bindings, in nanoseconds (those evaluated inside another counted once).
    pub time_ns: u64,
    /// Of it, the time of the bindings evaluated when they were created.
    pub created_ns: u64,
    /// Passes of `run_callbacks` that evaluated bindings.
    pub waves: u64,
    /// The most bindings of one wave.
    pub largest_wave: u64,
    /// Waves by size: 1, 2–15, 16–127, 128–1023, 1024 and more.
    pub wave_sizes: [u64; 5],
    /// The slowest evaluation: `node.property` and its time in nanoseconds (`timing` feature).
    pub slowest: Option<(String, u64)>,
}

impl BindingStats {
    pub(crate) fn wave(&mut self, size: u64) {
        if size == 0 {
            return;
        }
        self.waves += 1;
        self.largest_wave = self.largest_wave.max(size);
        let bucket = match size {
            1 => 0,
            2..=15 => 1,
            16..=127 => 2,
            128..=1023 => 3,
            _ => 4,
        };
        self.wave_sizes[bucket] += 1;
    }
}

/// The report of [`crate::RmlEngine`] every 60 frames on stderr, when `RML_FRAME_STATS` is set
/// and the `timing` feature on: where the time of a frame goes, and what the bindings cost.
#[cfg(feature = "timing")]
pub(crate) struct FrameReport {
    frames: u32,
    since: std::time::Instant,
    /// The binding time and evaluations at the end of the last frame.
    last: (u64, u64),
    /// The frame which spent the most in the bindings: its time (ns) and evaluations.
    pub(crate) worst: (u64, u64),
}

#[cfg(feature = "timing")]
impl FrameReport {
    pub(crate) const FRAMES: u32 = 60;

    pub(crate) fn from_env() -> Option<Box<Self>> {
        std::env::var_os("RML_FRAME_STATS")
            .filter(|v| !v.is_empty())
            .map(|_| Box::new(Self { frames: 0, since: std::time::Instant::now(), last: (0, 0), worst: (0, 0) }))
    }

    /// A frame drawn: the report line when it is the last of `FRAMES`.
    pub(crate) fn frame(&mut self, bindings: &BindingStats) -> Option<f64> {
        let this = (bindings.time_ns - self.last.0, bindings.evaluations - self.last.1);
        self.last = (bindings.time_ns, bindings.evaluations);
        if this.0 > self.worst.0 {
            self.worst = this;
        }
        self.frames += 1;
        if self.frames < Self::FRAMES {
            return None;
        }
        let frame_ms = self.since.elapsed().as_secs_f64() * 1000.0 / f64::from(self.frames);
        self.frames = 0;
        self.last = (0, 0);
        self.since = std::time::Instant::now();
        Some(frame_ms)
    }
}
