//! The workout model. Every format reads into it and writes from it, and the engine rides
//! it.
//!
//! A workout is a list of blocks; a block is a list of steps, ridden `repeat` times. Power
//! is either a share of FTP (decimals allowed) or absolute watts.

use thiserror::Error;

/// One power level.
#[derive(Debug, Clone, Copy, PartialEq)]
pub enum Power {
    /// Percent of the rider's FTP.
    PercentFtp(f64),
    /// Absolute watts; doesn't scale with FTP.
    Watts(u16),
}

impl Power {
    /// In watts at `ftp`, not rounded.
    pub fn watts_at(self, ftp: u16) -> f64 {
        match self {
            Power::PercentFtp(percent) => f64::from(ftp) * percent / 100.0,
            Power::Watts(watts) => f64::from(watts),
        }
    }
}

/// Two power levels in the same unit: a band's low and high end, or where a ramp starts
/// and ends.
#[derive(Debug, Clone, Copy, PartialEq)]
pub enum PowerRange {
    PercentFtp(f64, f64),
    Watts(u16, u16),
}

impl PowerRange {
    /// The two levels, in order.
    pub fn ends(self) -> (Power, Power) {
        match self {
            PowerRange::PercentFtp(a, b) => (Power::PercentFtp(a), Power::PercentFtp(b)),
            PowerRange::Watts(a, b) => (Power::Watts(a), Power::Watts(b)),
        }
    }
}

/// What the trainer is asked to hold during a step.
#[derive(Debug, Clone, Copy, PartialEq)]
pub enum Target {
    /// One level for the whole step.
    Steady(Power),
    /// A band from low to high: ERG holds the midpoint, the screen shows the band.
    Band(PowerRange),
    /// A linear change from the first level at the start to the second at the end.
    Ramp(PowerRange),
    /// No ERG target.
    FreeRide,
}

impl Target {
    /// The watts ERG holds at `fraction` (0 to 1) of the way through the step, at `ftp`;
    /// None for a free ride.
    pub fn watts_at(self, ftp: u16, fraction: f64) -> Option<f64> {
        match self {
            Target::Steady(power) => Some(power.watts_at(ftp)),
            Target::Band(range) => {
                let (low, high) = range.ends();
                Some((low.watts_at(ftp) + high.watts_at(ftp)) / 2.0)
            }
            Target::Ramp(range) => {
                let (from, to) = range.ends();
                let (from, to) = (from.watts_at(ftp), to.watts_at(ftp));
                Some(from + (to - from) * fraction.clamp(0.0, 1.0))
            }
            Target::FreeRide => None,
        }
    }

    /// The most watts ERG holds at any point of the step, at `ftp`.
    pub fn peak_watts(self, ftp: u16) -> Option<f64> {
        match self {
            Target::Ramp(_) => {
                let start = self.watts_at(ftp, 0.0)?;
                let end = self.watts_at(ftp, 1.0)?;
                Some(start.max(end))
            }
            _ => self.watts_at(ftp, 0.0),
        }
    }
}

/// How long a step lasts.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Length {
    Seconds(u32),
    /// Open-ended: the step lasts until the rider skips it.
    Lap,
}

/// A cadence target: shown, not enforced. One value has `low_rpm == high_rpm`.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Cadence {
    pub low_rpm: u8,
    pub high_rpm: u8,
}

/// One step of a workout.
#[derive(Debug, Clone, PartialEq)]
pub struct Step {
    pub length: Length,
    pub target: Target,
    pub cadence: Option<Cadence>,
    /// Shown at the start of the step, in order.
    pub cues: Vec<String>,
}

impl Step {
    /// A step of `seconds` with no cadence or cues.
    pub fn seconds(seconds: u32, target: Target) -> Self {
        Self {
            length: Length::Seconds(seconds),
            target,
            cadence: None,
            cues: Vec::new(),
        }
    }

    /// An open-ended step with no cadence or cues.
    pub fn lap(target: Target) -> Self {
        Self {
            length: Length::Lap,
            target,
            cadence: None,
            cues: Vec::new(),
        }
    }

    /// Its length in seconds, or None for a lap step.
    pub fn fixed_seconds(&self) -> Option<u32> {
        match self.length {
            Length::Seconds(seconds) => Some(seconds),
            Length::Lap => None,
        }
    }
}

/// The most times a block can be repeated.
pub const MAX_REPEAT: u32 = 100;

/// Steps ridden together, `repeat` times.
#[derive(Debug, Clone, PartialEq)]
pub struct Block {
    /// Its header, e.g. "Warmup" or "Main Set"; None for steps without one.
    pub name: Option<String>,
    /// How many times the block is ridden: 1 is once.
    pub repeat: u32,
    pub steps: Vec<Step>,
}

impl Block {
    /// A block ridden once.
    pub fn once(name: Option<&str>, steps: Vec<Step>) -> Self {
        Self {
            name: name.map(str::to_string),
            repeat: 1,
            steps,
        }
    }
}

/// A workout.
#[derive(Debug, Clone, PartialEq)]
pub struct Workout {
    pub name: String,
    /// Free text, one entry per line (a shorthand file's leading comments).
    pub description: Vec<String>,
    pub blocks: Vec<Block>,
}

impl Workout {
    /// A workout with no description.
    pub fn new(name: impl Into<String>, blocks: Vec<Block>) -> Self {
        Self {
            name: name.into(),
            description: Vec::new(),
            blocks,
        }
    }

    /// A workout of one unnamed block holding `steps`.
    pub fn from_steps(name: impl Into<String>, steps: Vec<Step>) -> Self {
        Self::new(name, vec![Block::once(None, steps)])
    }

    /// The steps in riding order, with repeats expanded.
    pub fn steps(&self) -> impl Iterator<Item = &Step> + '_ {
        self.blocks
            .iter()
            .flat_map(|block| (0..block.repeat).flat_map(move |_| block.steps.iter()))
    }

    /// How many steps are ridden, with repeats expanded.
    pub fn step_count(&self) -> usize {
        self.blocks
            .iter()
            .map(|b| b.steps.len() * b.repeat as usize)
            .sum()
    }

    /// The seconds of every fixed-length step; lap steps add none.
    pub fn seconds(&self) -> u32 {
        self.steps().filter_map(Step::fixed_seconds).sum()
    }

    /// Whether any step is open-ended.
    pub fn has_laps(&self) -> bool {
        self.steps().any(|s| s.length == Length::Lap)
    }

    /// Checks that the workout can be ridden: it has steps, every block has steps and is
    /// ridden at least once, and every step's length, power and cadence make sense.
    pub fn check(&self) -> Result<(), WorkoutError> {
        if self.blocks.is_empty() {
            return Err(WorkoutError::new(None, "the workout has no steps"));
        }
        let mut number = 0;
        for block in &self.blocks {
            if block.steps.is_empty() {
                let name = block.name.as_deref().unwrap_or("a block");
                return Err(WorkoutError::new(None, format!("{name} has no steps")));
            }
            if block.repeat == 0 || block.repeat > MAX_REPEAT {
                return Err(WorkoutError::new(
                    None,
                    format!(
                        "a block is repeated {} times; it can be 1 to {MAX_REPEAT}",
                        block.repeat
                    ),
                ));
            }
            for step in &block.steps {
                number += 1;
                step.check()
                    .map_err(|message| WorkoutError::new(Some(number), message))?;
            }
        }
        Ok(())
    }
}

impl Step {
    /// Checks that the step can be ridden: it has a length, its powers and cadence make
    /// sense, and a ramp has an end.
    pub fn check(&self) -> Result<(), String> {
        check_step(self)
    }
}

fn check_step(step: &Step) -> Result<(), String> {
    if step.length == Length::Seconds(0) {
        return Err("it lasts 0 seconds".to_string());
    }
    let percent_ok = |p: f64| p.is_finite() && p >= 0.0;
    match step.target {
        Target::Steady(Power::PercentFtp(p)) if !percent_ok(p) => {
            return Err(format!("{p}% isn't a power"));
        }
        Target::Band(range) | Target::Ramp(range) => {
            if let PowerRange::PercentFtp(a, b) = range {
                if !percent_ok(a) || !percent_ok(b) {
                    return Err(format!("{a}-{b}% isn't a power range"));
                }
            }
            if let Target::Band(_) = step.target {
                let (low, high) = range.ends();
                if low.watts_at(100) > high.watts_at(100) {
                    return Err("its band goes from high to low".to_string());
                }
            }
            if matches!(step.target, Target::Ramp(_)) && step.length == Length::Lap {
                return Err("a ramp needs a fixed length, not lap".to_string());
            }
        }
        _ => {}
    }
    if let Some(cadence) = step.cadence {
        if cadence.low_rpm == 0 || cadence.low_rpm > cadence.high_rpm {
            return Err(format!(
                "{}-{} rpm isn't a cadence range",
                cadence.low_rpm, cadence.high_rpm
            ));
        }
    }
    Ok(())
}

/// A workout that can't be ridden.
#[derive(Debug, Clone, PartialEq, Eq, Error)]
#[error("{}{message}", step.map(|n| format!("step {n}: ")).unwrap_or_default())]
pub struct WorkoutError {
    /// The step it's about, counted from 1 before repeats are expanded.
    pub step: Option<usize>,
    pub message: String,
}

impl WorkoutError {
    pub fn new(step: Option<usize>, message: impl Into<String>) -> Self {
        Self {
            step,
            message: message.into(),
        }
    }
}

/// Why a file couldn't be read as a workout. Import never guesses: a line it can't read
/// is an error with its line number.
#[derive(Debug, Clone, PartialEq, Eq, Error)]
pub enum ReadError {
    #[error("line {line}: {message}")]
    Line { line: usize, message: String },
    /// The file holds watts and no FTP to turn them into shares of FTP: ask the rider
    /// which FTP to use and read it again.
    #[error("the file gives power in watts but no FTP; choose the FTP it was written for")]
    NeedsFtp,
    #[error("{0}")]
    File(String),
}

impl ReadError {
    pub fn line(line: usize, message: impl Into<String>) -> Self {
        ReadError::Line {
            line,
            message: message.into(),
        }
    }
}

impl From<WorkoutError> for ReadError {
    fn from(error: WorkoutError) -> Self {
        ReadError::File(error.to_string())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn pct(p: f64) -> Target {
        Target::Steady(Power::PercentFtp(p))
    }

    #[test]
    fn repeats_are_expanded_in_riding_order() {
        let workout = Workout::new(
            "W",
            vec![
                Block::once(Some("Warmup"), vec![Step::seconds(60, pct(50.0))]),
                Block {
                    name: Some("Main Set".to_string()),
                    repeat: 3,
                    steps: vec![Step::seconds(30, pct(120.0)), Step::seconds(30, pct(50.0))],
                },
                Block::once(None, vec![Step::lap(Target::FreeRide)]),
            ],
        );
        let lengths: Vec<Option<u32>> = workout.steps().map(Step::fixed_seconds).collect();
        assert_eq!(
            lengths,
            [
                Some(60),
                Some(30),
                Some(30),
                Some(30),
                Some(30),
                Some(30),
                Some(30),
                None
            ]
        );
        assert_eq!(workout.step_count(), 8);
        assert_eq!(workout.seconds(), 240);
        assert!(workout.has_laps());
    }

    #[test]
    fn targets_in_watts() {
        let ftp = 250;
        assert_eq!(pct(62.5).watts_at(ftp, 0.0), Some(156.25));
        assert_eq!(
            Target::Steady(Power::Watts(180)).watts_at(ftp, 0.5),
            Some(180.0)
        );
        let band = Target::Band(PowerRange::PercentFtp(88.0, 92.0));
        assert_eq!(
            band.watts_at(ftp, 0.0),
            Some(225.0),
            "ERG holds the midpoint"
        );
        let ramp = Target::Ramp(PowerRange::Watts(100, 200));
        assert_eq!(ramp.watts_at(ftp, 0.0), Some(100.0));
        assert_eq!(ramp.watts_at(ftp, 0.25), Some(125.0));
        assert_eq!(ramp.watts_at(ftp, 1.0), Some(200.0));
        assert_eq!(
            Target::Ramp(PowerRange::PercentFtp(80.0, 40.0)).peak_watts(ftp),
            Some(200.0)
        );
        assert_eq!(Target::FreeRide.watts_at(ftp, 0.0), None);
    }

    #[test]
    fn check_finds_what_cant_be_ridden() {
        let one = |step: Step| Workout::from_steps("W", vec![step]);
        assert!(one(Step::seconds(60, pct(60.0))).check().is_ok());
        assert!(one(Step::lap(Target::FreeRide)).check().is_ok());

        let error = |w: Workout| w.check().unwrap_err().to_string();
        assert_eq!(
            error(one(Step::seconds(0, pct(60.0)))),
            "step 1: it lasts 0 seconds"
        );
        assert_eq!(
            error(one(Step::lap(Target::Ramp(PowerRange::PercentFtp(
                50.0, 70.0
            ))))),
            "step 1: a ramp needs a fixed length, not lap"
        );
        assert_eq!(
            error(one(Step::seconds(
                60,
                Target::Band(PowerRange::Watts(260, 240))
            ))),
            "step 1: its band goes from high to low"
        );
        assert_eq!(
            error(one(Step::seconds(60, pct(f64::NAN)))),
            "step 1: NaN% isn't a power"
        );
        let mut slow = Step::seconds(60, pct(60.0));
        slow.cadence = Some(Cadence {
            low_rpm: 95,
            high_rpm: 85,
        });
        assert_eq!(error(one(slow)), "step 1: 95-85 rpm isn't a cadence range");
        assert_eq!(error(Workout::new("W", vec![])), "the workout has no steps");
        assert_eq!(
            error(Workout::new(
                "W",
                vec![Block::once(Some("Main Set"), vec![])]
            )),
            "Main Set has no steps"
        );
    }
}
