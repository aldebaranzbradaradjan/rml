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
}

#[cfg(not(feature = "timing"))]
impl Stopwatch {
    pub(crate) fn start() -> Self {
        Self
    }

    pub(crate) fn add_to(self, _total: &mut u64) {}
}
