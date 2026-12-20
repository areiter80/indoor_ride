//! The one command filter every FTMS Control Point write passes through.
//!
//! - Only the operations the app uses exist (`ControlWrite`): Request Control, Start or
//!   Resume, Set Target Power, Set Target Resistance Level and Reset.
//! - Every power target is clamped to the absolute ceiling, targets the app makes up also
//!   to the steady max, and all of them to the power range the trainer reported. A
//!   resistance level is a share of the resistance range the trainer reported, so it
//!   can't go past either end.
//! - Targets (power or resistance) are rate limited, and a newer target replaces one
//!   still waiting, so a slow trainer gets the latest value instead of a backlog.
//! - One write is in flight at a time: the next waits until the trainer answered the last
//!   one or it timed out.
//! - After Reset no target is written until control is requested again, so a stray target
//!   can't take the trainer back after the app released it.
//!
//! Adapted from OsmolControl's `crates/bike-protocol/src/ftms_control.rs` (the filter and
//! its coalescing `CommandQueue`), https://github.com/parapeth962/osmolcontrol at commit
//! `aab7809`, MIT license, Copyright (c) 2026 OsmolControl contributors (see
//! `OSMOLCONTROL-LICENSE` beside this file). OsmolControl filters raw bytes relayed from
//! another app; here the commands are typed and the power limits come from settings.

use std::collections::VecDeque;
use std::time::Duration;

use super::{TargetSource, TrainerCommand};

/// Minimum time between two power target writes.
pub const MIN_TARGET_INTERVAL: Duration = Duration::from_millis(500);

/// A write that hasn't been finished after this is taken as lost, so one hung write
/// can't block the trainer for good. The Bluetooth layer times out sooner.
pub const IN_FLIGHT_TIMEOUT: Duration = Duration::from_secs(30);

/// Pending writes beyond this are dropped (the newest target is always kept).
const QUEUE_CAPACITY: usize = 8;

/// The power limits from settings, in watts.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct PowerLimits {
    /// Every target is clamped to this.
    pub ceiling_watts: u16,
    /// Targets the app makes up are also clamped to this.
    pub steady_max_watts: u16,
}

/// What the trainer reported it supports.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub struct TrainerRanges {
    /// Supported Power Range (0x2AD8): minimum and maximum watts, if it was read.
    pub power_watts: Option<(i16, i16)>,
    /// Supported Resistance Level Range (0x2AD6): minimum, maximum and step, in the
    /// characteristic's 0.1 units, if it was read.
    pub resistance: Option<(i16, i16, u16)>,
}

/// The resistance range taken when the trainer didn't report one: 0.0 to 10.0, the
/// KICKR's, and well inside what the one-byte level can say.
const DEFAULT_RESISTANCE: (i16, i16, u16) = (0, 100, 1);

/// A Control Point write, after filtering: exactly what goes to the trainer.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ControlWrite {
    RequestControl,
    StartOrResume,
    /// Watts, already clamped.
    SetTargetPower(i16),
    /// Resistance level in 0.1 units, already inside the trainer's range.
    SetTargetResistance(u8),
    Reset,
}

impl ControlWrite {
    /// Whether this sets a target: those are rate limited, and the newest replaces one
    /// still waiting.
    pub fn is_target(self) -> bool {
        matches!(
            self,
            ControlWrite::SetTargetPower(_) | ControlWrite::SetTargetResistance(_)
        )
    }
}

/// What became of a submitted command.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Submitted {
    /// It will be written (possibly clamped, possibly replacing a waiting target).
    Queued(ControlWrite),
    /// A target after Reset and before Request Control: not written.
    DroppedAfterReset,
    /// The queue was full.
    DroppedQueueFull,
}

/// The command filter. Time comes in as an argument.
#[derive(Debug)]
pub struct CommandFilter {
    limits: PowerLimits,
    ranges: TrainerRanges,
    pending: VecDeque<ControlWrite>,
    in_flight: Option<(ControlWrite, Duration)>,
    last_target_at: Option<Duration>,
    /// True after Reset until the next Request Control (and at the start).
    released: bool,
}

impl CommandFilter {
    pub fn new(limits: PowerLimits) -> Self {
        Self {
            limits,
            ranges: TrainerRanges::default(),
            pending: VecDeque::new(),
            in_flight: None,
            last_target_at: None,
            released: true,
        }
    }

    /// New limits from settings (e.g. FTP changed). Applies to later targets.
    pub fn set_limits(&mut self, limits: PowerLimits) {
        self.limits = limits;
    }

    /// What the trainer reported. Applies to later targets.
    pub fn set_ranges(&mut self, ranges: TrainerRanges) {
        self.ranges = ranges;
    }

    /// The target that would be written for `watts` from `source`.
    pub fn clamp_target(&self, watts: u16, source: TargetSource) -> i16 {
        let mut limit = self.limits.ceiling_watts;
        if source == TargetSource::Generated {
            limit = limit.min(self.limits.steady_max_watts);
        }
        let limit = i16::try_from(limit).unwrap_or(i16::MAX);
        let mut watts = i16::try_from(watts).unwrap_or(i16::MAX).min(limit);
        if let Some((min, max)) = self.ranges.power_watts {
            let (min, max) = (min.max(0), max.max(0));
            // A range with its ends swapped is nonsense: ignore it.
            if min <= max {
                watts = watts.clamp(min, max);
            }
        }
        // Raising a target to the trainer's minimum never takes it past our own limit.
        watts.min(limit).max(0)
    }

    /// The level that would be written for `percent` of the trainer's resistance range,
    /// in 0.1 units, on the range's steps.
    pub fn resistance_level(&self, percent: u8) -> u8 {
        let (min, max, step) = self
            .ranges
            .resistance
            .map(|(min, max, step)| (min.clamp(0, 255), max.clamp(0, 255), step.max(1)))
            .filter(|(min, max, _)| min <= max)
            .unwrap_or(DEFAULT_RESISTANCE);
        let (min, max, step) = (i32::from(min), i32::from(max), i32::from(step));
        let percent = i32::from(percent.min(100));
        let wanted = min + (max - min) * percent / 100;
        // Down to a step from the bottom, so the level never goes past what was asked.
        let level = min + (wanted - min) / step * step;
        u8::try_from(level.clamp(min, max)).unwrap_or(0)
    }

    /// Queue a command.
    pub fn submit(&mut self, command: TrainerCommand) -> Submitted {
        let write = match command {
            TrainerCommand::RequestControl => {
                self.released = false;
                ControlWrite::RequestControl
            }
            TrainerCommand::Start => ControlWrite::StartOrResume,
            TrainerCommand::Reset => {
                self.released = true;
                // A target still waiting would be written before the Reset; that's fine,
                // the Reset comes last.
                ControlWrite::Reset
            }
            TrainerCommand::SetTargetPower { .. } | TrainerCommand::SetResistance { .. } => {
                if self.released {
                    return Submitted::DroppedAfterReset;
                }
                let write = self.filtered(command);
                if let Some(slot) = self.pending.iter_mut().find(|w| w.is_target()) {
                    *slot = write;
                    return Submitted::Queued(write);
                }
                write
            }
        };
        if self.pending.len() >= QUEUE_CAPACITY {
            if write != ControlWrite::Reset {
                return Submitted::DroppedQueueFull;
            }
            // Reset is never dropped: it releases the trainer. Only the target waiting
            // before it is kept, so the trainer still gets the low target first.
            self.pending.retain(|w| w.is_target());
        }
        self.pending.push_back(write);
        Submitted::Queued(write)
    }

    /// The write `command` becomes: targets clamped, the rest as they are.
    pub fn filtered(&self, command: TrainerCommand) -> ControlWrite {
        match command {
            TrainerCommand::RequestControl => ControlWrite::RequestControl,
            TrainerCommand::Start => ControlWrite::StartOrResume,
            TrainerCommand::SetTargetPower { watts, source } => {
                ControlWrite::SetTargetPower(self.clamp_target(watts, source))
            }
            TrainerCommand::SetResistance { percent } => {
                ControlWrite::SetTargetResistance(self.resistance_level(percent))
            }
            TrainerCommand::Reset => ControlWrite::Reset,
        }
    }

    /// The write to perform now, if any. It counts as in flight until `finish`.
    pub fn next(&mut self, now: Duration) -> Option<ControlWrite> {
        if let Some((_, started)) = self.in_flight {
            if now.saturating_sub(started) < IN_FLIGHT_TIMEOUT {
                return None;
            }
            tracing::warn!("A trainer write was never finished; going on without it");
            self.in_flight = None;
        }
        let write = *self.pending.front()?;
        if write.is_target() {
            if let Some(last) = self.last_target_at {
                if now.saturating_sub(last) < MIN_TARGET_INTERVAL {
                    return None;
                }
            }
            self.last_target_at = Some(now);
        }
        self.pending.pop_front();
        self.in_flight = Some((write, now));
        Some(write)
    }

    /// The write in flight finished, whether it worked or not.
    pub fn finish(&mut self) {
        self.in_flight = None;
    }

    /// When `next` may have something to write that it can't write yet (rate limit or a
    /// write in flight), so the caller knows when to ask again.
    pub fn next_ready_at(&self) -> Option<Duration> {
        if let Some((_, started)) = self.in_flight {
            return Some(started + IN_FLIGHT_TIMEOUT);
        }
        if self.pending.front()?.is_target() {
            Some(
                self.last_target_at
                    .map_or(Duration::ZERO, |last| last + MIN_TARGET_INTERVAL),
            )
        } else {
            Some(Duration::ZERO)
        }
    }

    /// The link was lost: nothing waiting will be written, and control is gone.
    pub fn clear(&mut self) {
        self.pending.clear();
        self.in_flight = None;
        self.released = true;
    }

    /// Whether anything is waiting or in flight.
    pub fn is_idle(&self) -> bool {
        self.pending.is_empty() && self.in_flight.is_none()
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use TargetSource::{Generated, Workout};

    const MS: Duration = Duration::from_millis(1);

    fn filter() -> CommandFilter {
        let mut filter = CommandFilter::new(PowerLimits {
            ceiling_watts: 600,
            steady_max_watts: 300,
        });
        filter.submit(TrainerCommand::RequestControl);
        assert_eq!(
            filter.next(Duration::ZERO),
            Some(ControlWrite::RequestControl)
        );
        filter.finish();
        filter
    }

    fn target(watts: u16, source: TargetSource) -> TrainerCommand {
        TrainerCommand::SetTargetPower { watts, source }
    }

    /// Write everything that is ready, finishing each write at once.
    fn drain(filter: &mut CommandFilter, now: Duration) -> Vec<ControlWrite> {
        let mut writes = Vec::new();
        while let Some(write) = filter.next(now) {
            writes.push(write);
            filter.finish();
        }
        writes
    }

    #[test]
    fn workout_targets_are_clamped_to_the_ceiling_only() {
        let mut filter = filter();
        assert_eq!(
            filter.submit(target(450, Workout)),
            Submitted::Queued(ControlWrite::SetTargetPower(450))
        );
        filter.next(Duration::from_secs(1));
        filter.finish();
        assert_eq!(
            filter.submit(target(1500, Workout)),
            Submitted::Queued(ControlWrite::SetTargetPower(600))
        );
    }

    #[test]
    fn generated_targets_are_also_clamped_to_the_steady_max() {
        let filter = filter();
        assert_eq!(filter.clamp_target(450, Generated), 300);
        assert_eq!(filter.clamp_target(250, Generated), 250);
        assert_eq!(filter.clamp_target(u16::MAX, Workout), 600);
    }

    #[test]
    fn targets_are_clamped_to_the_trainers_range() {
        let mut filter = filter();
        filter.set_ranges(TrainerRanges {
            power_watts: Some((20, 500)),
            resistance: None,
        });
        assert_eq!(filter.clamp_target(550, Workout), 500);
        assert_eq!(filter.clamp_target(5, Workout), 20);
        // A trainer maximum above the ceiling doesn't raise it.
        filter.set_ranges(TrainerRanges {
            power_watts: Some((0, 2000)),
            resistance: None,
        });
        assert_eq!(filter.clamp_target(900, Workout), 600);
    }

    #[test]
    fn only_one_write_is_in_flight() {
        let mut filter = filter();
        filter.submit(TrainerCommand::Start);
        filter.submit(target(200, Workout));

        assert_eq!(
            filter.next(Duration::ZERO),
            Some(ControlWrite::StartOrResume)
        );
        assert_eq!(filter.next(Duration::ZERO), None);
        filter.finish();
        assert_eq!(
            filter.next(Duration::ZERO),
            Some(ControlWrite::SetTargetPower(200))
        );
    }

    #[test]
    fn a_write_that_never_finishes_times_out() {
        let mut filter = filter();
        filter.submit(TrainerCommand::Start);
        filter.submit(TrainerCommand::Reset);
        assert_eq!(
            filter.next(Duration::ZERO),
            Some(ControlWrite::StartOrResume)
        );
        assert_eq!(filter.next(IN_FLIGHT_TIMEOUT - MS), None);
        assert_eq!(filter.next(IN_FLIGHT_TIMEOUT), Some(ControlWrite::Reset));
    }

    #[test]
    fn targets_are_rate_limited() {
        let mut filter = filter();
        let t0 = Duration::from_secs(10);
        filter.submit(target(200, Workout));
        assert_eq!(drain(&mut filter, t0), [ControlWrite::SetTargetPower(200)]);

        filter.submit(target(210, Workout));
        assert_eq!(drain(&mut filter, t0 + 100 * MS), []);
        assert_eq!(filter.next_ready_at(), Some(t0 + MIN_TARGET_INTERVAL));
        assert_eq!(
            drain(&mut filter, t0 + MIN_TARGET_INTERVAL),
            [ControlWrite::SetTargetPower(210)]
        );
    }

    #[test]
    fn a_newer_target_replaces_a_waiting_one() {
        let mut filter = filter();
        filter.submit(TrainerCommand::Start);
        filter.submit(target(200, Workout));
        filter.submit(target(220, Workout));
        filter.submit(target(240, Workout));
        assert_eq!(
            drain(&mut filter, Duration::from_secs(1)),
            [
                ControlWrite::StartOrResume,
                ControlWrite::SetTargetPower(240)
            ]
        );
    }

    #[test]
    fn writes_keep_their_order() {
        let mut filter = CommandFilter::new(PowerLimits {
            ceiling_watts: 600,
            steady_max_watts: 300,
        });
        filter.submit(TrainerCommand::RequestControl);
        filter.submit(TrainerCommand::Start);
        filter.submit(target(50, Generated));
        filter.submit(TrainerCommand::Reset);
        assert_eq!(
            drain(&mut filter, Duration::from_secs(1)),
            [
                ControlWrite::RequestControl,
                ControlWrite::StartOrResume,
                ControlWrite::SetTargetPower(50),
                ControlWrite::Reset,
            ]
        );
    }

    #[test]
    fn no_target_is_written_before_control_is_requested_or_after_reset() {
        let mut fresh = CommandFilter::new(PowerLimits {
            ceiling_watts: 600,
            steady_max_watts: 300,
        });
        assert_eq!(
            fresh.submit(target(200, Workout)),
            Submitted::DroppedAfterReset
        );

        let mut filter = filter();
        filter.submit(TrainerCommand::Reset);
        assert_eq!(
            filter.submit(target(200, Workout)),
            Submitted::DroppedAfterReset
        );
        assert_eq!(
            drain(&mut filter, Duration::from_secs(1)),
            [ControlWrite::Reset]
        );

        filter.submit(TrainerCommand::RequestControl);
        filter.submit(target(200, Workout));
        assert_eq!(
            drain(&mut filter, Duration::from_secs(2)),
            [
                ControlWrite::RequestControl,
                ControlWrite::SetTargetPower(200)
            ]
        );
    }

    #[test]
    fn a_lost_link_drops_everything_waiting() {
        let mut filter = filter();
        filter.submit(TrainerCommand::Start);
        filter.submit(target(200, Workout));
        filter.next(Duration::ZERO);
        filter.clear();
        assert!(filter.is_idle());
        assert_eq!(filter.next(Duration::from_secs(1)), None);
        assert_eq!(
            filter.submit(target(200, Workout)),
            Submitted::DroppedAfterReset
        );
    }

    #[test]
    fn the_queue_is_bounded() {
        let mut filter = filter();
        for _ in 0..QUEUE_CAPACITY {
            assert!(matches!(
                filter.submit(TrainerCommand::Start),
                Submitted::Queued(_)
            ));
        }
        assert_eq!(
            filter.submit(TrainerCommand::Start),
            Submitted::DroppedQueueFull
        );
    }

    #[test]
    fn reset_gets_in_even_when_the_queue_is_full() {
        let mut filter = filter();
        filter.submit(target(50, Generated));
        while filter.submit(TrainerCommand::Start) != Submitted::DroppedQueueFull {}
        assert_eq!(
            filter.submit(TrainerCommand::Reset),
            Submitted::Queued(ControlWrite::Reset)
        );
        assert_eq!(
            drain(&mut filter, Duration::from_secs(1)),
            [ControlWrite::SetTargetPower(50), ControlWrite::Reset]
        );
    }

    #[test]
    fn no_clamped_target_is_ever_above_the_ceiling_or_negative() {
        let mut filter = filter();
        for range in [None, Some((0, 2000)), Some((-100, 100)), Some((50, 40))] {
            filter.set_ranges(TrainerRanges {
                power_watts: range,
                resistance: None,
            });
            for watts in (0..=u16::MAX).step_by(97) {
                for source in [Workout, Generated] {
                    let clamped = filter.clamp_target(watts, source);
                    assert!(
                        (0..=600).contains(&clamped),
                        "{watts} {range:?} -> {clamped}"
                    );
                    if source == Generated {
                        assert!(clamped <= 300, "{watts} {range:?} -> {clamped}");
                    }
                }
            }
        }
    }

    fn resistance(percent: u8) -> TrainerCommand {
        TrainerCommand::SetResistance { percent }
    }

    fn with_resistance_range(range: Option<(i16, i16, u16)>) -> CommandFilter {
        let mut filter = filter();
        filter.set_ranges(TrainerRanges {
            power_watts: None,
            resistance: range,
        });
        filter
    }

    #[test]
    fn a_resistance_level_is_a_share_of_the_trainers_range() {
        // The KICKR's: 0.0 to 10.0 in steps of 0.1. The same without a range.
        for range in [Some((0, 100, 1)), None] {
            let filter = with_resistance_range(range);
            assert_eq!(filter.resistance_level(0), 0);
            assert_eq!(filter.resistance_level(25), 25);
            assert_eq!(filter.resistance_level(100), 100);
            assert_eq!(filter.resistance_level(255), 100, "past 100% is 100%");
        }
        // 1.0 to 5.0 in steps of 1.0: down to a step, never past what was asked.
        let filter = with_resistance_range(Some((10, 50, 10)));
        assert_eq!(filter.resistance_level(0), 10);
        assert_eq!(filter.resistance_level(50), 30);
        assert_eq!(filter.resistance_level(99), 40);
        assert_eq!(filter.resistance_level(100), 50);
    }

    #[test]
    fn a_nonsense_resistance_range_falls_back_or_is_cut_to_what_fits() {
        // Ends swapped: the default range.
        assert_eq!(
            with_resistance_range(Some((80, 20, 1))).resistance_level(50),
            50
        );
        // Below zero or past what one byte holds: cut to 0 to 25.5.
        let wide = with_resistance_range(Some((-100, 1000, 0)));
        assert_eq!(wide.resistance_level(0), 0);
        assert_eq!(wide.resistance_level(100), 255);
        for range in [
            None,
            Some((0, 100, 1)),
            Some((10, 50, 10)),
            Some((-5, 300, 7)),
            Some((40, 40, 1)),
        ] {
            let filter = with_resistance_range(range);
            let (min, max) = range
                .map(|(min, max, _)| (min.clamp(0, 255), max.clamp(0, 255)))
                .unwrap_or((0, 100));
            for percent in 0..=u8::MAX {
                let level = i16::from(filter.resistance_level(percent));
                assert!(
                    (min..=max).contains(&level),
                    "{range:?} {percent}% -> {level}"
                );
            }
        }
    }

    #[test]
    fn the_newest_target_wins_whether_power_or_resistance() {
        let mut filter = filter();
        filter.submit(TrainerCommand::Start);
        filter.submit(target(200, Workout));
        assert_eq!(
            filter.submit(resistance(30)),
            Submitted::Queued(ControlWrite::SetTargetResistance(30))
        );
        assert_eq!(
            drain(&mut filter, Duration::from_secs(1)),
            [
                ControlWrite::StartOrResume,
                ControlWrite::SetTargetResistance(30)
            ]
        );

        // Pausing in resistance mode: the low target replaces the waiting level.
        filter.submit(resistance(40));
        filter.submit(target(50, Generated));
        assert_eq!(
            drain(&mut filter, Duration::from_secs(2)),
            [ControlWrite::SetTargetPower(50)]
        );
    }

    #[test]
    fn resistance_is_rate_limited_and_not_written_after_reset() {
        let mut filter = filter();
        let t0 = Duration::from_secs(10);
        filter.submit(target(200, Workout));
        assert_eq!(drain(&mut filter, t0), [ControlWrite::SetTargetPower(200)]);
        filter.submit(resistance(20));
        assert_eq!(drain(&mut filter, t0 + 100 * MS), []);
        assert_eq!(
            drain(&mut filter, t0 + MIN_TARGET_INTERVAL),
            [ControlWrite::SetTargetResistance(20)]
        );

        filter.submit(TrainerCommand::Reset);
        assert_eq!(filter.submit(resistance(20)), Submitted::DroppedAfterReset);
        let mut fresh = CommandFilter::new(PowerLimits {
            ceiling_watts: 600,
            steady_max_watts: 300,
        });
        assert_eq!(fresh.submit(resistance(20)), Submitted::DroppedAfterReset);
    }

    #[test]
    fn reset_keeps_a_waiting_resistance_level_when_the_queue_is_full() {
        let mut filter = filter();
        filter.submit(resistance(10));
        while filter.submit(TrainerCommand::Start) != Submitted::DroppedQueueFull {}
        filter.submit(TrainerCommand::Reset);
        assert_eq!(
            drain(&mut filter, Duration::from_secs(1)),
            [ControlWrite::SetTargetResistance(10), ControlWrite::Reset]
        );
    }
}
