//! A trainer for tests: records every command, holds the last ERG target as its
//! simulated power (or the resistance level, in resistance mode), and fails, drops the
//! link or loses control on cue.

use super::{ControlWrite, Trainer, TrainerCommand, TrainerEvent};

/// A fake trainer. It doesn't filter: `sent` is what the caller asked for.
#[derive(Debug, Default)]
pub struct FakeTrainer {
    /// Every command sent, in order.
    pub sent: Vec<TrainerCommand>,
    events: Vec<TrainerEvent>,
    fail_next: Option<String>,
    link_down: bool,
    has_control: bool,
    target: Option<u16>,
    resistance: Option<u8>,
}

impl FakeTrainer {
    pub fn new() -> Self {
        Self::default()
    }

    /// The next command fails with `error`.
    pub fn fail_next(&mut self, error: &str) {
        self.fail_next = Some(error.to_string());
    }

    /// The link drops. Control and the target go with it; commands fail until
    /// `restore_link`.
    pub fn drop_link(&mut self) {
        self.link_down = true;
        self.has_control = false;
        self.target = None;
        self.resistance = None;
        self.events.push(TrainerEvent::LinkLost);
    }

    /// The link comes back, without control or a target.
    pub fn restore_link(&mut self) {
        self.link_down = false;
        self.events.push(TrainerEvent::Reconnected);
    }

    /// The trainer takes control away, e.g. because another app asked for it.
    pub fn take_control_away(&mut self) {
        self.has_control = false;
        self.target = None;
        self.resistance = None;
        self.events.push(TrainerEvent::ControlLost);
    }

    /// Whether the app holds control.
    pub fn has_control(&self) -> bool {
        self.has_control
    }

    /// The ERG target in force, which is also the simulated power. None in resistance
    /// mode.
    pub fn target(&self) -> Option<u16> {
        self.target
    }

    /// The resistance level in force, in % of the range; None in ERG.
    pub fn resistance(&self) -> Option<u8> {
        self.resistance
    }

    /// The level of every resistance command sent, in order.
    pub fn sent_resistances(&self) -> Vec<u8> {
        self.sent
            .iter()
            .filter_map(|c| match c {
                TrainerCommand::SetResistance { percent } => Some(*percent),
                _ => None,
            })
            .collect()
    }

    /// The watts of every target sent, in order.
    pub fn sent_targets(&self) -> Vec<u16> {
        self.sent
            .iter()
            .filter_map(|c| match c {
                TrainerCommand::SetTargetPower { watts, .. } => Some(*watts),
                _ => None,
            })
            .collect()
    }

    /// Forget what was sent so far (events are kept).
    pub fn clear_sent(&mut self) {
        self.sent.clear();
    }
}

impl Trainer for FakeTrainer {
    fn send(&mut self, command: TrainerCommand) {
        self.sent.push(command);
        let write = match command {
            TrainerCommand::RequestControl => ControlWrite::RequestControl,
            TrainerCommand::Start => ControlWrite::StartOrResume,
            TrainerCommand::SetTargetPower { watts, .. } => {
                ControlWrite::SetTargetPower(i16::try_from(watts).unwrap_or(i16::MAX))
            }
            TrainerCommand::SetResistance { percent } => ControlWrite::SetTargetResistance(percent),
            TrainerCommand::Reset => ControlWrite::Reset,
        };
        let failure = if self.link_down {
            Some("the trainer is not connected".to_string())
        } else {
            self.fail_next.take()
        };
        if let Some(error) = failure {
            self.events
                .push(TrainerEvent::CommandFailed { write, error });
            return;
        }
        match command {
            TrainerCommand::RequestControl => self.has_control = true,
            TrainerCommand::SetTargetPower { watts, .. } => {
                self.target = Some(watts);
                self.resistance = None;
            }
            TrainerCommand::SetResistance { percent } => {
                self.resistance = Some(percent);
                self.target = None;
            }
            TrainerCommand::Reset => {
                self.has_control = false;
                self.target = None;
                self.resistance = None;
            }
            TrainerCommand::Start => {}
        }
        self.events.push(TrainerEvent::CommandDone(write));
    }

    fn poll_events(&mut self) -> Vec<TrainerEvent> {
        std::mem::take(&mut self.events)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::trainer::TargetSource;

    #[test]
    fn records_commands_and_holds_the_target() {
        let mut trainer = FakeTrainer::new();
        trainer.send(TrainerCommand::RequestControl);
        trainer.send(TrainerCommand::SetTargetPower {
            watts: 200,
            source: TargetSource::Workout,
        });
        assert!(trainer.has_control());
        assert_eq!(trainer.target(), Some(200));
        assert_eq!(trainer.sent_targets(), [200]);
        assert_eq!(
            trainer.poll_events(),
            [
                TrainerEvent::CommandDone(ControlWrite::RequestControl),
                TrainerEvent::CommandDone(ControlWrite::SetTargetPower(200)),
            ]
        );
        assert!(trainer.poll_events().is_empty());
    }

    #[test]
    fn fails_on_cue_and_while_the_link_is_down() {
        let mut trainer = FakeTrainer::new();
        trainer.fail_next("busy");
        trainer.send(TrainerCommand::Start);
        trainer.drop_link();
        trainer.send(TrainerCommand::Reset);
        trainer.restore_link();

        let events = trainer.poll_events();
        assert_eq!(
            events,
            [
                TrainerEvent::CommandFailed {
                    write: ControlWrite::StartOrResume,
                    error: "busy".to_string()
                },
                TrainerEvent::LinkLost,
                TrainerEvent::CommandFailed {
                    write: ControlWrite::Reset,
                    error: "the trainer is not connected".to_string()
                },
                TrainerEvent::Reconnected,
            ]
        );
    }
}
