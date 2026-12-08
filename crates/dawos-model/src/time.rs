//! The time of a project (ADR 0030): samples, ticks, and the one
//! function that ties them.
//!
//! - **Samples** count frames at the rate of the project, from the
//!   start of the song: an unsigned whole number of 64 bits. It is what
//!   the engine knows.
//! - **Ticks** count musical time: [`TICKS_PER_QUARTER`] to a quarter
//!   note, a signed whole number of 64 bits. It is what the musician
//!   sees.
//! - The **tempo** is written as whole nanoseconds per quarter note.
//!
//! A [`TempoMap`] is a list of points: from this tick on, so many
//! nanoseconds per quarter. Between two points the tempo does not
//! change, and the place in samples of a tick is one multiplication and
//! one division between whole numbers of 128 bits, rounded down.
//!
//! **No error adds up.** A tick falls, in general, between two samples:
//! its exact place is a whole number of samples and a fraction. Every
//! point of the map keeps both, the fraction as the whole numerator of
//! a fixed denominator ([`DENOMINATOR`]); the next point is reckoned
//! from them and not from the rounded sample. The place of a tick after
//! a thousand changes of tempo is the exact one, rounded down once.
//!
//! The metre (how many beats in a bar) is another list, [`MeterMap`]:
//! it says how a tick is shown, as bar, beat and ticks, and does not
//! touch the conversion.

use std::fmt;

/// Ticks in a quarter note.
pub const TICKS_PER_QUARTER: i64 = 15_360;

/// The denominator of the fractions of a sample: ticks per quarter
/// times nanoseconds per second. A tick at `n` nanoseconds per quarter
/// and `r` frames per second lasts `n * r / DENOMINATOR` samples.
pub const DENOMINATOR: u128 = 15_360 * 1_000_000_000;

/// The quickest tempo: 20 milliseconds per quarter, 3000 to the minute.
pub const NS_PER_QUARTER_MIN: u64 = 20_000_000;

/// The slowest tempo: 20 seconds per quarter, 3 to the minute.
pub const NS_PER_QUARTER_MAX: u64 = 20_000_000_000;

/// The rates a project may have, in frames per second.
pub const RATES: [u32; 6] = [44_100, 48_000, 88_200, 96_000, 176_400, 192_000];

/// How the tempo goes from a point to the next.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum TempoCurve {
    /// It stays, and changes at once at the next point.
    Step,
}

/// A point of the tempo map: from `tick` on, the tempo is this.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct TempoPoint {
    /// Where, in ticks: zero or more.
    pub tick: i64,
    /// Nanoseconds per quarter note.
    pub ns_per_quarter: u64,
    /// How the tempo goes from here to the next point.
    pub curve: TempoCurve,
}

impl TempoPoint {
    /// A point from which the tempo stays at `ns_per_quarter`.
    #[must_use]
    pub const fn step(tick: i64, ns_per_quarter: u64) -> Self {
        Self {
            tick,
            ns_per_quarter,
            curve: TempoCurve::Step,
        }
    }
}

/// Why a list of points is not a map, of tempo or of metre.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum TimeError {
    /// The rate is not one of [`RATES`].
    Rate,
    /// There is no point at tick zero.
    NoStart,
    /// The points are not in ascending order of tick, each tick once.
    Order,
    /// A tempo outside [`NS_PER_QUARTER_MIN`] ..= [`NS_PER_QUARTER_MAX`].
    Tempo,
    /// A point so far that its place in samples does not fit 64 bits.
    TooFar,
    /// A metre that is not 1 to 64 beats of a whole, half, quarter ...
    /// sixty-fourth note.
    Meter,
    /// A change of metre that does not fall where a bar begins.
    MidBar,
    /// The point at tick zero cannot be taken away.
    Start,
    /// No point at that tick.
    NoPoint,
}

impl fmt::Display for TimeError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(match self {
            Self::Rate => "the rate is not one a project may have",
            Self::NoStart => "the first point is at tick zero",
            Self::Order => "the points are in ascending order of tick, each tick once",
            Self::Tempo => "the tempo is between 3 and 3000 quarter notes to the minute",
            Self::TooFar => "a point too far: its place in samples does not fit 64 bits",
            Self::Meter => {
                "a metre is 1 to 64 beats of a whole, half, quarter ... sixty-fourth note"
            }
            Self::MidBar => "a change of metre falls where a bar begins",
            Self::Start => "the point at tick zero stays",
            Self::NoPoint => "no point at that tick",
        })
    }
}

impl std::error::Error for TimeError {}

/// A point with its exact place: `sample` whole samples and
/// `rest / DENOMINATOR` of one more.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
struct Anchor {
    point: TempoPoint,
    sample: u64,
    rest: u128,
}

/// The tempo of a project along the song, and the conversion between
/// ticks and samples.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct TempoMap {
    rate: u32,
    anchors: Vec<Anchor>,
}

impl TempoMap {
    /// The map made of these points, at this rate.
    ///
    /// # Errors
    ///
    /// A [`TimeError`] that says why the points are not a map.
    pub fn new(rate: u32, points: &[TempoPoint]) -> Result<Self, TimeError> {
        if !RATES.contains(&rate) {
            return Err(TimeError::Rate);
        }
        if points.first().is_none_or(|first| first.tick != 0) {
            return Err(TimeError::NoStart);
        }
        let mut anchors: Vec<Anchor> = Vec::with_capacity(points.len());
        for point in points {
            if !(NS_PER_QUARTER_MIN..=NS_PER_QUARTER_MAX).contains(&point.ns_per_quarter) {
                return Err(TimeError::Tempo);
            }
            let anchor = match anchors.last() {
                None => Anchor {
                    point: *point,
                    sample: 0,
                    rest: 0,
                },
                Some(last) => {
                    if point.tick <= last.point.tick {
                        return Err(TimeError::Order);
                    }
                    let (sample, rest) = last.place(point.tick, rate).ok_or(TimeError::TooFar)?;
                    Anchor {
                        point: *point,
                        sample,
                        rest,
                    }
                }
            };
            anchors.push(anchor);
        }
        Ok(Self { rate, anchors })
    }

    /// One tempo from the start to the end.
    ///
    /// # Errors
    ///
    /// As [`TempoMap::new`].
    pub fn constant(rate: u32, ns_per_quarter: u64) -> Result<Self, TimeError> {
        Self::new(rate, &[TempoPoint::step(0, ns_per_quarter)])
    }

    /// Frames per second.
    #[must_use]
    pub const fn rate(&self) -> u32 {
        self.rate
    }

    /// The points, in order.
    pub fn points(&self) -> impl ExactSizeIterator<Item = TempoPoint> + '_ {
        self.anchors.iter().map(|anchor| anchor.point)
    }

    /// The map with one point more, or with the point at that tick
    /// changed.
    ///
    /// # Errors
    ///
    /// As [`TempoMap::new`].
    pub fn with_point(&self, point: TempoPoint) -> Result<Self, TimeError> {
        let mut points: Vec<TempoPoint> = self.points().collect();
        match points.binary_search_by_key(&point.tick, |other| other.tick) {
            Ok(index) => points[index] = point,
            Err(index) => points.insert(index, point),
        }
        Self::new(self.rate, &points)
    }

    /// The map without the point at `tick`.
    ///
    /// # Errors
    ///
    /// [`TimeError::Start`] for tick zero, [`TimeError::NoPoint`] when
    /// no point is there.
    pub fn without_point(&self, tick: i64) -> Result<Self, TimeError> {
        if tick == 0 {
            return Err(TimeError::Start);
        }
        let mut points: Vec<TempoPoint> = self.points().collect();
        let index = points
            .binary_search_by_key(&tick, |other| other.tick)
            .map_err(|_| TimeError::NoPoint)?;
        points.remove(index);
        Self::new(self.rate, &points)
    }

    /// The same points at another rate.
    ///
    /// # Errors
    ///
    /// As [`TempoMap::new`].
    pub fn at_rate(&self, rate: u32) -> Result<Self, TimeError> {
        Self::new(rate, &self.points().collect::<Vec<_>>())
    }

    /// The tempo at `tick`, in nanoseconds per quarter note.
    #[must_use]
    pub fn ns_per_quarter_at(&self, tick: i64) -> u64 {
        self.anchor_of_tick(tick).point.ns_per_quarter
    }

    fn anchor_of_tick(&self, tick: i64) -> &Anchor {
        let after = self
            .anchors
            .partition_point(|anchor| anchor.point.tick <= tick);
        &self.anchors[after.saturating_sub(1)]
    }

    /// The sample in which `tick` falls: its exact place, rounded down.
    /// `None` for a tick before zero, or so far that the sample does
    /// not fit 64 bits.
    #[must_use]
    pub fn sample_of(&self, tick: i64) -> Option<u64> {
        if tick < 0 {
            return None;
        }
        self.anchor_of_tick(tick)
            .place(tick, self.rate)
            .map(|(sample, _)| sample)
    }

    /// The first tick that does not fall before the start of `sample`.
    /// `None` when it does not fit 64 bits.
    ///
    /// With `t = tick_of(s)`: `sample_of(t - 1) < s <= sample_of(t)`.
    /// And going there and back holds still: `tick_of(sample_of(t))`
    /// is a tick in the same sample as `t`, and is `t` itself wherever
    /// a tick lasts a sample or more.
    #[must_use]
    pub fn tick_of(&self, sample: u64) -> Option<i64> {
        // The last point whose exact place is not after the start of
        // the sample: a point that falls inside this very sample, after
        // its start, comes after it.
        let after = self.anchors.partition_point(|anchor| {
            anchor.sample < sample || (anchor.sample == sample && anchor.rest == 0)
        });
        let anchor = &self.anchors[after.saturating_sub(1)];
        let fractions = u128::from(sample - anchor.sample) * DENOMINATOR - anchor.rest;
        let per_tick = u128::from(anchor.point.ns_per_quarter) * u128::from(self.rate);
        let ticks = i64::try_from(fractions.div_ceil(per_tick)).ok()?;
        let tick = anchor.point.tick.checked_add(ticks)?;
        // No tick of this stretch may be at or after the sample: then
        // the first is the next point, which is after it.
        Some(
            self.anchors
                .get(after)
                .map_or(tick, |next| tick.min(next.point.tick)),
        )
    }
}

impl Anchor {
    /// The exact place of `tick`, at or after this point and before the
    /// next: whole samples, and the numerator of the fraction.
    fn place(&self, tick: i64, rate: u32) -> Option<(u64, u128)> {
        let ticks = u128::try_from(tick - self.point.tick).ok()?;
        // Less than 2^63 * 2^35 * 2^18: it fits 128 bits.
        let fractions =
            ticks * u128::from(self.point.ns_per_quarter) * u128::from(rate) + self.rest;
        let samples = u64::try_from(fractions / DENOMINATOR).ok()?;
        Some((self.sample.checked_add(samples)?, fractions % DENOMINATOR))
    }
}

/// Nanoseconds per quarter note of a tempo given in thousandths of a
/// quarter note to the minute (120 to the minute is 120 000), rounded
/// to the nearest. `None` for zero.
#[must_use]
pub const fn ns_per_quarter_of_millibpm(millibpm: u64) -> Option<u64> {
    if millibpm == 0 {
        return None;
    }
    Some((60_000_000_000_000 + millibpm / 2) / millibpm)
}

/// Thousandths of a quarter note to the minute of a tempo given in
/// nanoseconds per quarter note, rounded to the nearest: to show it.
/// `None` for zero.
#[must_use]
pub const fn millibpm_of_ns_per_quarter(ns_per_quarter: u64) -> Option<u64> {
    ns_per_quarter_of_millibpm(ns_per_quarter)
}

/// A point of the metre: from `tick` on, bars of `beats` beats, each a
/// note of `unit` to the whole (4 is a quarter).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct MeterPoint {
    /// Where, in ticks: zero or more, and where a bar begins.
    pub tick: i64,
    /// Beats in a bar, 1 to 64.
    pub beats: u8,
    /// The note that is a beat: 1, 2, 4, 8, 16, 32 or 64.
    pub unit: u8,
}

impl MeterPoint {
    /// Ticks of a beat.
    #[must_use]
    pub const fn beat_ticks(&self) -> i64 {
        TICKS_PER_QUARTER * 4 / self.unit as i64
    }

    /// Ticks of a bar.
    #[must_use]
    pub const fn bar_ticks(&self) -> i64 {
        self.beat_ticks() * self.beats as i64
    }
}

/// A tick as a musician reads it. Bars and beats are counted from one.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord)]
pub struct BarBeat {
    /// The bar, from 1.
    pub bar: u64,
    /// The beat in the bar, from 1.
    pub beat: u32,
    /// Ticks after the beat.
    pub tick: u32,
}

/// The metre of a project along the song.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct MeterMap {
    /// Each point, and how many bars come before it.
    points: Vec<(MeterPoint, u64)>,
}

impl MeterMap {
    /// The map made of these points.
    ///
    /// # Errors
    ///
    /// A [`TimeError`] that says why the points are not a map.
    pub fn new(points: &[MeterPoint]) -> Result<Self, TimeError> {
        if points.first().is_none_or(|first| first.tick != 0) {
            return Err(TimeError::NoStart);
        }
        let mut anchored: Vec<(MeterPoint, u64)> = Vec::with_capacity(points.len());
        for point in points {
            if !(1..=64).contains(&point.beats) || !point.unit.is_power_of_two() || point.unit > 64
            {
                return Err(TimeError::Meter);
            }
            let bars = match anchored.last() {
                None => 0,
                Some((last, bars)) => {
                    if point.tick <= last.tick {
                        return Err(TimeError::Order);
                    }
                    let ticks = point.tick - last.tick;
                    if ticks % last.bar_ticks() != 0 {
                        return Err(TimeError::MidBar);
                    }
                    bars + (ticks / last.bar_ticks()).unsigned_abs()
                }
            };
            anchored.push((*point, bars));
        }
        Ok(Self { points: anchored })
    }

    /// One metre from the start to the end.
    ///
    /// # Errors
    ///
    /// As [`MeterMap::new`].
    pub fn constant(beats: u8, unit: u8) -> Result<Self, TimeError> {
        Self::new(&[MeterPoint {
            tick: 0,
            beats,
            unit,
        }])
    }

    /// The points, in order.
    pub fn points(&self) -> impl ExactSizeIterator<Item = MeterPoint> + '_ {
        self.points.iter().map(|(point, _)| *point)
    }

    /// The map with one point more, or with the point at that tick
    /// changed.
    ///
    /// # Errors
    ///
    /// As [`MeterMap::new`].
    pub fn with_point(&self, point: MeterPoint) -> Result<Self, TimeError> {
        let mut points: Vec<MeterPoint> = self.points().collect();
        match points.binary_search_by_key(&point.tick, |other| other.tick) {
            Ok(index) => points[index] = point,
            Err(index) => points.insert(index, point),
        }
        Self::new(&points)
    }

    /// The map without the point at `tick`.
    ///
    /// # Errors
    ///
    /// [`TimeError::Start`] for tick zero, [`TimeError::NoPoint`] when
    /// no point is there, [`TimeError::MidBar`] when a later point
    /// would no longer fall where a bar begins.
    pub fn without_point(&self, tick: i64) -> Result<Self, TimeError> {
        if tick == 0 {
            return Err(TimeError::Start);
        }
        let mut points: Vec<MeterPoint> = self.points().collect();
        let index = points
            .binary_search_by_key(&tick, |other| other.tick)
            .map_err(|_| TimeError::NoPoint)?;
        points.remove(index);
        Self::new(&points)
    }

    /// Bar, beat and ticks of `tick`. `None` before zero.
    #[must_use]
    pub fn position(&self, tick: i64) -> Option<BarBeat> {
        if tick < 0 {
            return None;
        }
        let after = self.points.partition_point(|(point, _)| point.tick <= tick);
        let (point, bars) = &self.points[after.saturating_sub(1)];
        let ticks = tick - point.tick;
        let in_bar = ticks % point.bar_ticks();
        Some(BarBeat {
            bar: bars + (ticks / point.bar_ticks()).unsigned_abs() + 1,
            beat: u32::try_from(in_bar / point.beat_ticks()).ok()? + 1,
            tick: u32::try_from(in_bar % point.beat_ticks()).ok()?,
        })
    }

    /// The tick of a bar, a beat and ticks after it. `None` when the
    /// bar or the beat is zero, the beat is not in the bar, the ticks
    /// are not in the beat, or the tick does not fit 64 bits.
    #[must_use]
    pub fn tick_of(&self, at: BarBeat) -> Option<i64> {
        let bar = at.bar.checked_sub(1)?;
        let beat = at.beat.checked_sub(1)?;
        let after = self.points.partition_point(|(_, bars)| *bars <= bar);
        let (point, bars) = &self.points[after.saturating_sub(1)];
        if beat >= u32::from(point.beats) || i64::from(at.tick) >= point.beat_ticks() {
            return None;
        }
        let whole = i64::try_from(bar - bars)
            .ok()?
            .checked_mul(point.bar_ticks())?;
        point
            .tick
            .checked_add(whole)?
            .checked_add(i64::from(beat) * point.beat_ticks() + i64::from(at.tick))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// 120 quarter notes to the minute.
    const NS_120: u64 = 500_000_000;

    /// Numbers that look like chance and are the same at every run.
    struct Dice(u64);

    impl Dice {
        fn roll(&mut self) -> u64 {
            self.0 ^= self.0 << 13;
            self.0 ^= self.0 >> 7;
            self.0 ^= self.0 << 17;
            self.0
        }

        fn below(&mut self, limit: u64) -> u64 {
            self.roll() % limit
        }
    }

    /// A map with many changes of tempo at ticks that fall between
    /// samples.
    fn winding(rate: u32, changes: usize, dice: &mut Dice) -> TempoMap {
        let mut points = vec![TempoPoint::step(0, NS_120)];
        let mut tick = 0;
        for _ in 0..changes {
            tick += 1 + i64::try_from(dice.below(200_000)).expect("small");
            // 30 to 3000 to the minute, to the nanosecond: among them
            // tempos at which a tick is shorter than a sample, at every
            // rate.
            let ns = NS_PER_QUARTER_MIN + dice.below(1_980_000_000);
            points.push(TempoPoint::step(tick, ns));
        }
        TempoMap::new(rate, &points).expect("a map")
    }

    #[test]
    fn at_one_tempo_the_conversion_is_the_one_made_by_hand() {
        let map = TempoMap::constant(48_000, NS_120).expect("a map");
        // A quarter at 120 lasts half a second.
        assert_eq!(map.sample_of(TICKS_PER_QUARTER), Some(24_000));
        assert_eq!(map.sample_of(0), Some(0));
        // A tick lasts 1.5625 samples: rounded down.
        assert_eq!(map.sample_of(1), Some(1));
        assert_eq!(map.sample_of(2), Some(3));
        assert_eq!(map.sample_of(16), Some(25));
        assert_eq!(map.tick_of(24_000), Some(TICKS_PER_QUARTER));
        // Tick 1 falls at 1.5625, tick 2 at 3.125: the first tick not
        // before sample 2 is tick 2, and so for sample 3.
        assert_eq!(map.tick_of(1), Some(1));
        assert_eq!(map.tick_of(2), Some(2));
        assert_eq!(map.tick_of(3), Some(2));
        assert_eq!(map.tick_of(25), Some(16));
        assert_eq!(map.tick_of(26), Some(17));
        assert_eq!(map.sample_of(-1), None);
        // Twenty-four hours at 192 kHz, to the sample.
        let day = TempoMap::constant(192_000, NS_120).expect("a map");
        assert_eq!(
            day.sample_of(TICKS_PER_QUARTER * 2 * 86_400),
            Some(192_000 * 86_400)
        );
        assert_eq!(day.ns_per_quarter_at(i64::MAX), NS_120);
    }

    #[test]
    fn a_thousand_changes_of_tempo_add_up_no_error() {
        for rate in RATES {
            let mut dice = Dice(0x9E37_79B9_7F4A_7C15 ^ u64::from(rate));
            let map = winding(rate, 1000, &mut dice);
            // The exact place of every point, reckoned another way: one
            // sum of whole numerators from the start, divided once.
            let points: Vec<TempoPoint> = map.points().collect();
            let mut numerator: u128 = 0;
            for pair in points.windows(2) {
                let ticks = u128::try_from(pair[1].tick - pair[0].tick).expect("ascending");
                numerator += ticks * u128::from(pair[0].ns_per_quarter) * u128::from(rate);
                let sample = u64::try_from(numerator / DENOMINATOR).expect("near");
                assert_eq!(map.sample_of(pair[1].tick), Some(sample));
                // And one tick before the point is still at the tempo
                // before it.
                let before = numerator - u128::from(pair[0].ns_per_quarter) * u128::from(rate);
                assert_eq!(
                    map.sample_of(pair[1].tick - 1),
                    Some(u64::try_from(before / DENOMINATOR).expect("near"))
                );
            }
        }
    }

    #[test]
    fn going_and_coming_back_holds_still() {
        for rate in RATES {
            let mut dice = Dice(0xD1B5_4A32_D192_ED03 ^ u64::from(rate));
            let map = winding(rate, 300, &mut dice);
            let end = map.points().last().expect("points").tick + 100_000;
            let last_sample = map.sample_of(end).expect("near");
            let (mut same, mut earlier) = (0, 0);
            for _ in 0..20_000 {
                // From a sample: the first tick not before it.
                let sample = dice.below(last_sample);
                let tick = map.tick_of(sample).expect("near");
                assert!(map.sample_of(tick).expect("near") >= sample);
                assert!(tick == 0 || map.sample_of(tick - 1).expect("near") < sample);

                // From a tick, there and back: a tick in the same
                // sample, so that a second journey changes nothing.
                let tick = 1 + i64::try_from(dice.below(end.unsigned_abs())).expect("near");
                let sample = map.sample_of(tick).expect("near");
                let back = map.tick_of(sample).expect("near");
                assert!(back <= tick, "{back} <= {tick}");
                assert_eq!(map.sample_of(back), Some(sample));
                assert_eq!(map.tick_of(sample), Some(back));
                // Where the tick before lasts a sample or more, it is
                // the very tick one left from.
                let per_tick = u128::from(map.ns_per_quarter_at(tick - 1)) * u128::from(rate);
                if per_tick >= DENOMINATOR {
                    assert_eq!(back, tick);
                    same += 1;
                } else {
                    earlier += u64::from(back < tick);
                }
            }
            // Both cases were met: slow stretches, and quick ones where
            // more ticks than one fall in a sample.
            assert!(same > 1000 && earlier > 0, "{same} {earlier}");
        }
    }

    #[test]
    fn both_ways_never_go_back() {
        let mut dice = Dice(0x2545_F491_4F6C_DD1D);
        let map = winding(96_000, 200, &mut dice);
        let end = map.points().last().expect("points").tick + 50_000;
        let mut last = 0;
        // Every tick, across every change of tempo.
        for tick in 0..end.min(3_000_000) {
            let sample = map.sample_of(tick).expect("near");
            assert!(sample >= last, "tick {tick}");
            last = sample;
        }
        let mut last = 0;
        for sample in 0..2_000_000 {
            let tick = map.tick_of(sample).expect("near");
            assert!(tick >= last, "sample {sample}");
            last = tick;
        }
    }

    #[test]
    fn a_point_inside_a_sample_comes_after_the_start_of_that_sample() {
        // At 48 kHz and 120 a tick is 1.5625 samples: tick 1 falls at
        // 1.5625. From there, a tempo four times as slow.
        let map = TempoMap::new(
            48_000,
            &[TempoPoint::step(0, NS_120), TempoPoint::step(1, 4 * NS_120)],
        )
        .expect("a map");
        assert_eq!(map.sample_of(1), Some(1));
        // The start of sample 1 is before the point, and the point is
        // the first tick after it. The start of sample 2 is after the
        // point: the first tick after it is a slow tick later.
        assert_eq!(map.tick_of(1), Some(1));
        assert_eq!(map.tick_of(2), Some(2));
        // Tick 2 is at 1.5625 + 6.25 = 7.8125, not at 1 + 6.25.
        assert_eq!(map.sample_of(2), Some(7));
        assert_eq!(map.sample_of(3), Some(14));
        assert_eq!(map.tick_of(7), Some(2));
        assert_eq!(map.tick_of(8), Some(3));
        // A stretch with no tick at or after the sample: the answer is
        // the next point. Tick 1 at 1.5625, and from it a quick tempo.
        let quick = TempoMap::new(
            48_000,
            &[
                TempoPoint::step(0, NS_120),
                TempoPoint::step(1, NS_PER_QUARTER_MIN),
            ],
        )
        .expect("a map");
        assert_eq!(quick.tick_of(1), Some(1));
        assert_eq!(quick.sample_of(1), Some(1));
    }

    #[test]
    fn what_is_not_a_map_is_refused() {
        let step = TempoPoint::step;
        assert_eq!(
            TempoMap::new(47_999, &[step(0, NS_120)]),
            Err(TimeError::Rate)
        );
        assert_eq!(TempoMap::new(48_000, &[]), Err(TimeError::NoStart));
        assert_eq!(
            TempoMap::new(48_000, &[step(1, NS_120)]),
            Err(TimeError::NoStart)
        );
        assert_eq!(
            TempoMap::new(48_000, &[step(0, NS_120), step(5, NS_120), step(5, NS_120)]),
            Err(TimeError::Order)
        );
        assert_eq!(
            TempoMap::new(48_000, &[step(0, NS_PER_QUARTER_MIN - 1)]),
            Err(TimeError::Tempo)
        );
        assert_eq!(
            TempoMap::new(48_000, &[step(0, NS_PER_QUARTER_MAX + 1)]),
            Err(TimeError::Tempo)
        );
        // The farthest tick at the slowest tempo and the highest rate
        // is beyond the last sample: said, not wrapped around.
        assert_eq!(
            TempoMap::new(
                192_000,
                &[step(0, NS_PER_QUARTER_MAX), step(i64::MAX, NS_120)]
            ),
            Err(TimeError::TooFar)
        );
        let slow = TempoMap::constant(192_000, NS_PER_QUARTER_MAX).expect("a map");
        assert_eq!(slow.sample_of(i64::MAX), None);
        let quick = TempoMap::constant(44_100, NS_PER_QUARTER_MIN).expect("a map");
        assert_eq!(quick.tick_of(u64::MAX), None);
        assert!(quick.sample_of(i64::MAX).is_some());
    }

    #[test]
    fn a_map_is_changed_by_making_another() {
        let map = TempoMap::constant(48_000, NS_120).expect("a map");
        let two = map
            .with_point(TempoPoint::step(TICKS_PER_QUARTER * 4, NS_120 / 2))
            .expect("a map");
        // The first is as it was.
        assert_eq!(map.points().len(), 1);
        assert_eq!(two.points().len(), 2);
        // A bar at 120, then a quarter at 240.
        assert_eq!(
            two.sample_of(TICKS_PER_QUARTER * 5),
            Some(4 * 24_000 + 12_000)
        );
        assert_eq!(two.ns_per_quarter_at(TICKS_PER_QUARTER * 4 - 1), NS_120);
        assert_eq!(two.ns_per_quarter_at(TICKS_PER_QUARTER * 4), NS_120 / 2);
        let changed = two
            .with_point(TempoPoint::step(0, NS_120 * 2))
            .expect("a map");
        assert_eq!(changed.points().len(), 2);
        assert_eq!(changed.sample_of(TICKS_PER_QUARTER * 4), Some(4 * 48_000));
        assert_eq!(two.without_point(TICKS_PER_QUARTER * 4), Ok(map.clone()));
        assert_eq!(two.without_point(0), Err(TimeError::Start));
        assert_eq!(two.without_point(7), Err(TimeError::NoPoint));
        assert_eq!(
            map.at_rate(96_000)
                .expect("a map")
                .sample_of(TICKS_PER_QUARTER),
            Some(48_000)
        );
    }

    #[test]
    fn a_tempo_is_shown_in_quarters_to_the_minute() {
        assert_eq!(ns_per_quarter_of_millibpm(120_000), Some(NS_120));
        assert_eq!(millibpm_of_ns_per_quarter(NS_120), Some(120_000));
        assert_eq!(ns_per_quarter_of_millibpm(0), None);
        // Every tempo a person can write with three decimals comes back
        // as it was written.
        for millibpm in (3_000..=3_000_000).step_by(7) {
            let ns = ns_per_quarter_of_millibpm(millibpm).expect("not zero");
            assert!((NS_PER_QUARTER_MIN..=NS_PER_QUARTER_MAX).contains(&ns));
            assert_eq!(millibpm_of_ns_per_quarter(ns), Some(millibpm), "{millibpm}");
        }
    }

    #[test]
    fn bars_and_beats_are_counted_from_one_across_changes_of_metre() {
        let quarter = TICKS_PER_QUARTER;
        // Two bars of 4/4, three of 6/8, then 3/4.
        let map = MeterMap::new(&[
            MeterPoint {
                tick: 0,
                beats: 4,
                unit: 4,
            },
            MeterPoint {
                tick: 8 * quarter,
                beats: 6,
                unit: 8,
            },
            MeterPoint {
                tick: 17 * quarter,
                beats: 3,
                unit: 4,
            },
        ])
        .expect("a map");
        let at = |bar, beat, tick| BarBeat { bar, beat, tick };
        for (tick, position) in [
            (0, at(1, 1, 0)),
            (quarter - 1, at(1, 1, 15_359)),
            (quarter, at(1, 2, 0)),
            (4 * quarter, at(2, 1, 0)),
            (8 * quarter, at(3, 1, 0)),
            (8 * quarter + quarter / 2, at(3, 2, 0)),
            (11 * quarter - 1, at(3, 6, 7_679)),
            (11 * quarter, at(4, 1, 0)),
            (17 * quarter, at(6, 1, 0)),
            (19 * quarter + 5, at(6, 3, 5)),
            (20 * quarter, at(7, 1, 0)),
        ] {
            assert_eq!(map.position(tick), Some(position), "tick {tick}");
            assert_eq!(map.tick_of(position), Some(tick), "{position:?}");
        }
        assert_eq!(map.position(-1), None);
        // No bar zero, no beat zero, no seventh beat in 6/8, no ticks
        // beyond the beat.
        for none in [
            at(0, 1, 0),
            at(1, 0, 0),
            at(3, 7, 0),
            at(3, 1, 7_680),
            at(1, 5, 0),
        ] {
            assert_eq!(map.tick_of(none), None, "{none:?}");
        }
    }

    #[test]
    fn a_metre_changes_where_a_bar_begins() {
        let quarter = TICKS_PER_QUARTER;
        let map = MeterMap::constant(4, 4).expect("a map");
        assert_eq!(
            map.with_point(MeterPoint {
                tick: 6 * quarter,
                beats: 3,
                unit: 4
            }),
            Err(TimeError::MidBar)
        );
        let two = map
            .with_point(MeterPoint {
                tick: 8 * quarter,
                beats: 3,
                unit: 4,
            })
            .expect("a map");
        let three = two
            .with_point(MeterPoint {
                tick: 11 * quarter,
                beats: 4,
                unit: 4,
            })
            .expect("a map");
        // Without the bars of three the last change would be in the
        // middle of a bar of four.
        assert_eq!(three.without_point(8 * quarter), Err(TimeError::MidBar));
        assert_eq!(three.without_point(11 * quarter), Ok(two));
        assert_eq!(three.without_point(0), Err(TimeError::Start));
        for (beats, unit) in [(0, 4), (65, 4), (4, 3), (4, 0), (4, 128)] {
            assert_eq!(MeterMap::constant(beats, unit), Err(TimeError::Meter));
        }
        assert_eq!(MeterMap::new(&[]), Err(TimeError::NoStart));
    }
}
