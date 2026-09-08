//! Observation chronology and elapsed-duration measurement.
//!
//! Two different clocks answer two different questions. The wall clock records
//! *when an executor believed an observation happened*; it is advisory
//! chronology that never establishes causal order, because executors record
//! offline, clocks step, and histories reconcile across machines that never
//! agreed on the time. A monotonic clock measures *how long an operation took*
//! on the one executor that performed it; only the resulting interval is
//! portable, so GIWRI persists elapsed milliseconds and never a raw monotonic
//! reading.

use serde::{Deserialize, Serialize};
use std::time::{Duration, Instant, SystemTime};

/// What an executor knows about its own wall clock when it records a fact.
///
/// The claim is self-reported and advisory. `Synchronized` means the value is
/// more likely to be close to real UTC; it never makes the timestamp
/// authoritative for ordering.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum ClockQuality {
    Synchronized,
    Unsynchronized,
    #[default]
    Unknown,
}

/// Which side of the Unix epoch a wall-clock reading fell on.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum EpochSide {
    Before,
    After,
}

/// Converts an offset from the Unix epoch into signed milliseconds, saturating
/// rather than wrapping a reading too extreme to represent.
fn utc_millis(offset: Duration, side: EpochSide) -> i64 {
    let millis = offset.as_millis();
    match side {
        EpochSide::After => i64::try_from(millis).unwrap_or(i64::MAX),
        // The signed range is asymmetric: a pre-epoch magnitude one past
        // i64::MAX is representable as i64::MIN, so it saturates there rather
        // than to -i64::MAX (which would be one short of the true value).
        EpochSide::Before => millis
            .try_into()
            .ok()
            .and_then(|magnitude: i64| magnitude.checked_neg())
            .unwrap_or(i64::MIN),
    }
}

/// Wall-clock chronology recorded with an independently created observation.
///
/// Timestamps are immutable facts about what the recording executor's clock
/// said; merge and replication never rewrite them, and conflicting chronology
/// across executors is expected rather than corruption.
///
/// The type deliberately implements neither `PartialOrd` nor `Ord`, so
/// observations cannot be sorted into a causal sequence. Causal order comes
/// from explicit edges — parentage, dataflow, continuation — and approximate
/// chronological filtering must reach through [`ObservationTimestamp::utc_ms`]
/// as a deliberate act:
///
/// ```
/// use giwri_domain::{ClockQuality, ObservationTimestamp};
///
/// let earlier = ObservationTimestamp::new(10, ClockQuality::Synchronized);
/// let later = ObservationTimestamp::new(20, ClockQuality::Synchronized);
/// assert!(earlier.utc_ms() < later.utc_ms());
/// ```
///
/// The identical setup fails to build the moment it asks the timestamps
/// themselves to order, because no `PartialOrd` implementation exists:
///
/// ```compile_fail
/// use giwri_domain::{ClockQuality, ObservationTimestamp};
///
/// let earlier = ObservationTimestamp::new(10, ClockQuality::Synchronized);
/// let later = ObservationTimestamp::new(20, ClockQuality::Synchronized);
/// let _ordered = earlier < later;
/// ```
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub struct ObservationTimestamp {
    utc_ms: i64,
    clock: ClockQuality,
}

impl ObservationTimestamp {
    /// Records an exact wall-clock reading with its self-reported quality.
    #[must_use]
    pub const fn new(utc_ms: i64, clock: ClockQuality) -> Self {
        Self { utc_ms, clock }
    }

    /// Reads this executor's wall clock now.
    #[must_use]
    pub fn observe(clock: ClockQuality) -> Self {
        Self::from_system_time(SystemTime::now(), clock)
    }

    /// Converts an exact system-clock reading into an observation timestamp.
    #[must_use]
    pub fn from_system_time(time: SystemTime, clock: ClockQuality) -> Self {
        let utc_ms = match time.duration_since(SystemTime::UNIX_EPOCH) {
            Ok(offset) => utc_millis(offset, EpochSide::After),
            Err(before) => utc_millis(before.duration(), EpochSide::Before),
        };
        Self { utc_ms, clock }
    }

    /// Milliseconds since the Unix epoch, UTC, as the recording clock read it.
    #[must_use]
    pub const fn utc_ms(self) -> i64 {
        self.utc_ms
    }

    #[must_use]
    pub const fn clock(self) -> ClockQuality {
        self.clock
    }
}

/// Elapsed real time measured by the single executor that performed an
/// operation.
///
/// The interval is measured from a monotonic clock, so a wall-clock step during
/// the operation cannot corrupt it. Only elapsed milliseconds persist:
/// monotonic epochs are executor-local, and the portable semantic value is the
/// measured interval. Intervals from different executors compare numerically
/// without synchronized wall clocks; whether that comparison is *meaningful*
/// depends on environment and workload cohort, not on clock synchronization.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub struct ObservationDuration {
    elapsed_ms: u64,
}

impl ObservationDuration {
    /// Records an already-measured elapsed interval in milliseconds.
    #[must_use]
    pub const fn from_millis(elapsed_ms: u64) -> Self {
        Self { elapsed_ms }
    }

    /// Converts a measured interval to the persisted millisecond unit,
    /// truncating sub-millisecond precision and saturating an interval too
    /// large to represent.
    #[must_use]
    pub fn from_elapsed(elapsed: Duration) -> Self {
        Self {
            elapsed_ms: u64::try_from(elapsed.as_millis()).unwrap_or(u64::MAX),
        }
    }

    /// Measures the interval from a monotonic start reading until now.
    #[must_use]
    pub fn since(start: Instant) -> Self {
        Self::from_elapsed(start.elapsed())
    }

    /// Measures the interval between two monotonic readings from one executor.
    #[must_use]
    pub fn between(start: Instant, end: Instant) -> Self {
        Self::from_elapsed(end.saturating_duration_since(start))
    }

    #[must_use]
    pub const fn elapsed_ms(self) -> u64 {
        self.elapsed_ms
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::time::{Duration, Instant, SystemTime};

    /// Wall clock that steps backward, as an administrative correction or a
    /// late synchronization would.
    struct RetreatingWallClock {
        readings: std::cell::Cell<i64>,
    }

    impl RetreatingWallClock {
        fn new(start_ms: i64) -> Self {
            Self {
                readings: std::cell::Cell::new(start_ms),
            }
        }

        fn observe(&self) -> ObservationTimestamp {
            let now = self.readings.get();
            self.readings.set(now - 60_000);
            ObservationTimestamp::new(now, ClockQuality::Unsynchronized)
        }
    }

    #[test]
    fn clock_quality_variants_have_stable_keywords() {
        let cases = [
            (ClockQuality::Synchronized, "\"synchronized\""),
            (ClockQuality::Unsynchronized, "\"unsynchronized\""),
            (ClockQuality::Unknown, "\"unknown\""),
        ];
        for (quality, encoded) in cases {
            assert_eq!(serde_json::to_string(&quality).unwrap(), encoded);
            assert_eq!(
                serde_json::from_str::<ClockQuality>(encoded).unwrap(),
                quality
            );
        }
        assert_eq!(ClockQuality::default(), ClockQuality::Unknown);
        assert!(serde_json::from_str::<ClockQuality>("\"atomic\"").is_err());
    }

    #[test]
    fn timestamps_record_wall_clock_milliseconds_and_self_reported_quality() {
        let stamp = ObservationTimestamp::new(1_724_700_000_000, ClockQuality::Synchronized);
        assert_eq!(stamp.utc_ms(), 1_724_700_000_000);
        assert_eq!(stamp.clock(), ClockQuality::Synchronized);

        let encoded = serde_json::to_string(&stamp).unwrap();
        assert_eq!(
            encoded,
            r#"{"utc_ms":1724700000000,"clock":"synchronized"}"#
        );
        assert_eq!(
            serde_json::from_str::<ObservationTimestamp>(&encoded).unwrap(),
            stamp
        );

        let observed = ObservationTimestamp::observe(ClockQuality::Unknown);
        assert_eq!(observed.clock(), ClockQuality::Unknown);
        assert!(observed.utc_ms() > 1_700_000_000_000);
    }

    #[test]
    fn wall_clock_readings_convert_on_both_sides_of_the_epoch() {
        assert_eq!(
            ObservationTimestamp::from_system_time(SystemTime::UNIX_EPOCH, ClockQuality::Unknown)
                .utc_ms(),
            0
        );
        assert_eq!(
            ObservationTimestamp::from_system_time(
                SystemTime::UNIX_EPOCH + Duration::from_millis(1_500),
                ClockQuality::Unknown,
            )
            .utc_ms(),
            1_500
        );
        assert_eq!(
            ObservationTimestamp::from_system_time(
                SystemTime::UNIX_EPOCH - Duration::from_millis(1_500),
                ClockQuality::Unknown,
            )
            .utc_ms(),
            -1_500
        );
        // A wall clock reading beyond the representable millisecond range
        // saturates rather than wrapping into a nonsense chronology. The
        // conversion is exercised directly because no portable `SystemTime`
        // arithmetic can reach those offsets without overflowing.
        assert_eq!(utc_millis(Duration::MAX, EpochSide::After), i64::MAX);
        // A pre-epoch magnitude past the representable range saturates to
        // i64::MIN — the extreme of the side it is on — not -i64::MAX.
        assert_eq!(utc_millis(Duration::MAX, EpochSide::Before), i64::MIN);
        // One millisecond past i64::MAX in magnitude is representable as
        // i64::MIN on the pre-epoch side; it must land there rather than at
        // -i64::MAX.
        let past_max = Duration::from_millis(i64::MAX as u64) + Duration::from_millis(1);
        assert_eq!(utc_millis(past_max, EpochSide::Before), i64::MIN);
        assert_eq!(utc_millis(Duration::from_millis(7), EpochSide::After), 7);
        assert_eq!(utc_millis(Duration::from_millis(7), EpochSide::Before), -7);
    }

    #[test]
    fn timestamps_carry_no_ordering_authority() {
        let earlier = ObservationTimestamp::new(10, ClockQuality::Synchronized);
        let later = ObservationTimestamp::new(20, ClockQuality::Synchronized);

        // Equality is identity of the recorded reading, not chronology, and no
        // ordering is derived from `utc_ms`. Sorting observations by timestamp
        // is impossible through this API: see the `compile_fail` example on
        // `ObservationTimestamp`, which fails to build precisely because no
        // `PartialOrd`/`Ord` implementation exists.
        assert_ne!(earlier, later);
        assert_eq!(
            earlier,
            ObservationTimestamp::new(10, ClockQuality::Synchronized)
        );

        // A caller that genuinely wants approximate chronological filtering must
        // reach through `utc_ms()` explicitly rather than ordering the records.
        assert!(earlier.utc_ms() < later.utc_ms());
    }

    #[test]
    fn durations_persist_elapsed_milliseconds_only() {
        let duration = ObservationDuration::from_millis(1_234);
        assert_eq!(duration.elapsed_ms(), 1_234);

        let encoded = serde_json::to_string(&duration).unwrap();
        assert_eq!(encoded, r#"{"elapsed_ms":1234}"#);
        assert_eq!(
            serde_json::from_str::<ObservationDuration>(&encoded).unwrap(),
            duration
        );

        assert_eq!(
            ObservationDuration::from_elapsed(Duration::from_micros(1_999)).elapsed_ms(),
            1
        );
        assert_eq!(
            ObservationDuration::from_elapsed(Duration::MAX).elapsed_ms(),
            u64::MAX
        );
    }

    #[test]
    fn duration_measurement_survives_wall_clock_adjustment() {
        let wall_clock = RetreatingWallClock::new(1_724_700_000_000);

        let started_at = Instant::now();
        let start_stamp = wall_clock.observe();
        std::thread::sleep(Duration::from_millis(5));
        let measured = ObservationDuration::since(started_at);
        let finish_stamp = wall_clock.observe();

        // The simulated wall clock went backward across the operation, so the
        // difference of the two recorded timestamps is negative and useless.
        assert!(finish_stamp.utc_ms() < start_stamp.utc_ms());

        // The monotonic measurement is unaffected.
        assert!(measured.elapsed_ms() >= 5);
        assert_eq!(
            ObservationDuration::between(started_at, started_at).elapsed_ms(),
            0
        );
    }
}
