//! The trainer over Bluetooth: a [`Trainer`] backed by the FTMS crate.
//!
//! [`spawn`] starts a task that owns the trainer's Fitness Machine Service and the
//! [`CommandFilter`]. The ride controller's commands go into the filter, and only what the
//! filter lets out is written to the Control Point, one write at a time. The task reports
//! each write's outcome, a lost or restored link, and control taken away by the trainer.
//!
//! - It never takes control on its own: only Request Control asks for it, and every other
//!   write is sent only while the app holds control.
//! - When the controller goes away (the ride ended, the app is closing, or something went
//!   wrong) or the task is stopped while the app still holds control, it sends a low target
//!   and then Reset, which releases the trainer, before it ends.
//!
//! One task serves one ride. The link itself is kept up by the sensor manager's link
//! supervisor; this task only watches it.

use std::sync::mpsc as std_mpsc;
use std::time::Duration;

use ftms::control_point::{ControlPointCommand, ControlPointError, FMControlPointOpCode};
use ftms::fitness_machine_service::FitnessMachineService;
use ftms::gatt::GattPeripheral;
use futures::future::{BoxFuture, FutureExt, OptionFuture};
use tokio::sync::mpsc;
use tokio::task::JoinHandle;
use tokio::time::{self, Instant};
use tokio_util::sync::CancellationToken;

use crate::trainer::filter::{Submitted, IN_FLIGHT_TIMEOUT};
use crate::trainer::{
    CommandFilter, ControlWrite, PowerLimits, TargetSource, Trainer, TrainerCommand, TrainerEvent,
    TrainerRanges,
};

/// How long the task keeps trying to release the trainer when it ends.
pub const RELEASE_TIMEOUT: Duration = Duration::from_secs(4);

/// What the task needs from settings and from the trainer.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct TrainerSetup {
    pub limits: PowerLimits,
    /// The ranges the trainer reported when it connected.
    pub ranges: TrainerRanges,
    /// The target sent before Reset when the task releases the trainer itself.
    pub low_target_watts: u16,
}

/// The ride controller's end of a trainer task.
pub struct BleTrainer {
    commands: mpsc::UnboundedSender<TrainerCommand>,
    events: std_mpsc::Receiver<TrainerEvent>,
    ended_reported: bool,
}

/// The app's end of a trainer task.
pub struct TrainerTask {
    token: CancellationToken,
    handle: JoinHandle<()>,
}

/// Start a trainer task on a connected trainer. Needs a tokio runtime.
pub fn spawn<P: GattPeripheral>(
    fms: FitnessMachineService<P>,
    setup: TrainerSetup,
) -> (BleTrainer, TrainerTask) {
    let (commands_tx, commands_rx) = mpsc::unbounded_channel();
    let (events_tx, events_rx) = std_mpsc::channel();
    let token = CancellationToken::new();
    let handle = tokio::spawn(run(fms, setup, commands_rx, events_tx, token.clone()));
    (
        BleTrainer {
            commands: commands_tx,
            events: events_rx,
            ended_reported: false,
        },
        TrainerTask { token, handle },
    )
}

impl Trainer for BleTrainer {
    fn send(&mut self, command: TrainerCommand) {
        if self.commands.send(command).is_err() {
            tracing::debug!("The trainer task has ended; {command:?} not sent");
        }
    }

    fn poll_events(&mut self) -> Vec<TrainerEvent> {
        let mut events = Vec::new();
        loop {
            match self.events.try_recv() {
                Ok(event) => events.push(event),
                Err(std_mpsc::TryRecvError::Empty) => break,
                Err(std_mpsc::TryRecvError::Disconnected) => {
                    // Nothing more can reach the trainer through this task.
                    if !self.ended_reported {
                        self.ended_reported = true;
                        events.push(TrainerEvent::LinkLost);
                    }
                    break;
                }
            }
        }
        events
    }
}

impl TrainerTask {
    /// End the task: commands already sent are still written, the trainer is released if
    /// the app still holds control, and this waits for that (at most about
    /// [`RELEASE_TIMEOUT`]).
    pub async fn stop(self) {
        self.token.cancel();
        if time::timeout(RELEASE_TIMEOUT + Duration::from_secs(1), self.handle)
            .await
            .is_err()
        {
            tracing::warn!("The trainer task did not end in time");
        }
    }

    /// Whether the task has ended.
    pub fn is_finished(&self) -> bool {
        self.handle.is_finished()
    }
}

/// A write on its way to the trainer, and what came of it.
type InFlight = BoxFuture<'static, (ControlWrite, Result<(), ControlPointError>)>;

/// The task's state, apart from the write in flight.
struct Pump {
    filter: CommandFilter,
    events: std_mpsc::Sender<TrainerEvent>,
    low_target_watts: u16,
    /// Whether the link is up, as far as the task has reported it.
    link_up: bool,
    /// Whether the app asked for control and hasn't given it up or lost it since.
    wants_control: bool,
}

async fn run<P: GattPeripheral>(
    fms: FitnessMachineService<P>,
    setup: TrainerSetup,
    mut commands: mpsc::UnboundedReceiver<TrainerCommand>,
    events: std_mpsc::Sender<TrainerEvent>,
    token: CancellationToken,
) {
    let start = Instant::now();
    let mut link_up = fms.link_up_changes();
    let mut links = fms.link_changes();
    let mut revocations = fms.control_revocations();
    let mut generation = *links.borrow_and_update();
    revocations.borrow_and_update();

    let mut filter = CommandFilter::new(setup.limits);
    filter.set_ranges(setup.ranges);
    let mut pump = Pump {
        filter,
        events,
        low_target_watts: setup.low_target_watts,
        link_up: *link_up.borrow_and_update(),
        wants_control: false,
    };
    let mut in_flight: Option<InFlight> = None;
    // Set once the task is ending: no more commands, only what's needed to release.
    let mut release_deadline: Option<Instant> = None;

    loop {
        if in_flight.is_none() {
            if let Some(write) = pump.filter.next(start.elapsed()) {
                in_flight = Some(write_to_trainer(fms.clone(), write).boxed());
            }
        }
        if release_deadline.is_some() && in_flight.is_none() && pump.filter.is_idle() {
            break;
        }
        let ready_at = match in_flight {
            None => pump.filter.next_ready_at().map(|at| start + at),
            Some(_) => None,
        };

        tokio::select! {
            command = commands.recv(), if release_deadline.is_none() => match command {
                Some(command) => pump.submit(command),
                None => {
                    tracing::debug!("The ride let go of the trainer");
                    release_deadline = Some(Instant::now() + RELEASE_TIMEOUT);
                    pump.release();
                }
            },
            _ = token.cancelled(), if release_deadline.is_none() => {
                // Commands sent before the stop still count.
                while let Ok(command) = commands.try_recv() {
                    pump.submit(command);
                }
                release_deadline = Some(Instant::now() + RELEASE_TIMEOUT);
                pump.release();
            }
            Some((write, result)) = OptionFuture::from(in_flight.as_mut()) => {
                in_flight = None;
                pump.filter.finish();
                pump.finished(write, result, fms.is_link_up());
            }
            changed = link_up.changed() => {
                if changed.is_err() {
                    break;
                }
                if !*link_up.borrow_and_update() {
                    pump.lost_link();
                }
            }
            changed = links.changed() => {
                if changed.is_err() {
                    break;
                }
                let current = *links.borrow_and_update();
                if current != generation {
                    generation = current;
                    pump.new_link();
                }
            }
            changed = revocations.changed() => {
                if changed.is_err() {
                    break;
                }
                revocations.borrow_and_update();
                pump.control_revoked();
            }
            _ = sleep_until(ready_at) => {}
            _ = sleep_until(release_deadline) => {
                tracing::warn!("Could not finish releasing the trainer in time");
                break;
            }
        }
    }
    tracing::debug!("Trainer task ended");
}

impl Pump {
    fn emit(&self, event: TrainerEvent) {
        // Fails only once the controller is gone, and then nobody is listening.
        let _ = self.events.send(event);
    }

    fn submit(&mut self, command: TrainerCommand) {
        match command {
            TrainerCommand::RequestControl => self.wants_control = true,
            TrainerCommand::Reset => self.wants_control = false,
            TrainerCommand::Start | TrainerCommand::SetTargetPower { .. } => {}
        }
        match self.filter.submit(command) {
            Submitted::Queued(_) => {}
            Submitted::DroppedAfterReset => {
                tracing::debug!("Not in control of the trainer; {command:?} not sent");
            }
            Submitted::DroppedQueueFull => {
                let write = self.filtered(command);
                tracing::warn!("Too many trainer commands waiting; {write:?} dropped");
                self.emit(TrainerEvent::CommandFailed {
                    write,
                    error: String::from("too many commands were waiting for the trainer"),
                });
            }
        }
    }

    /// The write `command` would have become.
    fn filtered(&self, command: TrainerCommand) -> ControlWrite {
        match command {
            TrainerCommand::RequestControl => ControlWrite::RequestControl,
            TrainerCommand::Start => ControlWrite::StartOrResume,
            TrainerCommand::SetTargetPower { watts, source } => {
                ControlWrite::SetTargetPower(self.filter.clamp_target(watts, source))
            }
            TrainerCommand::Reset => ControlWrite::Reset,
        }
    }

    /// The task is ending: if the app still holds control, send a low target and Reset.
    fn release(&mut self) {
        if !(self.wants_control && self.link_up) {
            return;
        }
        tracing::info!("Releasing the trainer: low target, then Reset");
        self.submit(TrainerCommand::SetTargetPower {
            watts: self.low_target_watts,
            source: TargetSource::Generated,
        });
        self.submit(TrainerCommand::Reset);
    }

    fn finished(
        &mut self,
        write: ControlWrite,
        result: Result<(), ControlPointError>,
        link_is_up: bool,
    ) {
        let error = match result {
            Ok(()) => {
                self.emit(TrainerEvent::CommandDone(write));
                return;
            }
            Err(error) => error,
        };
        tracing::warn!("Trainer write {write:?} failed: {error}");
        let refused = matches!(error, ControlPointError::ControlNotPermitted(_));
        self.emit(TrainerEvent::CommandFailed {
            write,
            error: error.to_string(),
        });
        // Refused for want of control while the link is up and the app wants control:
        // another app has the trainer, or it dropped control without saying so. A refusal
        // on a lost link is the link's.
        if refused && link_is_up && self.wants_control {
            self.lost_control();
        }
    }

    fn lost_link(&mut self) {
        if !self.link_up {
            return;
        }
        tracing::warn!("Lost the link to the trainer");
        self.link_up = false;
        self.forget_control();
        self.emit(TrainerEvent::LinkLost);
    }

    fn new_link(&mut self) {
        if self.link_up {
            // The link dropped and came back before the task saw it go: control, the
            // session and the target went with the old one.
            self.link_up = false;
            self.forget_control();
            self.emit(TrainerEvent::LinkLost);
        }
        tracing::info!("The link to the trainer is up again");
        self.link_up = true;
        self.emit(TrainerEvent::Reconnected);
    }

    /// The trainer reported that control was revoked (Reset or Control Permission Lost).
    fn control_revoked(&mut self) {
        // After our own Reset, or while the link is down, that's expected.
        if self.wants_control && self.link_up {
            self.lost_control();
        }
    }

    fn lost_control(&mut self) {
        tracing::warn!("The trainer took control away");
        self.forget_control();
        self.emit(TrainerEvent::ControlLost);
    }

    /// Nothing waiting may be written, and no target until control is requested again.
    fn forget_control(&mut self) {
        self.wants_control = false;
        self.filter.clear();
    }
}

/// Perform one filtered write. Only Request Control asks for control.
async fn write_to_trainer<P: GattPeripheral>(
    fms: FitnessMachineService<P>,
    write: ControlWrite,
) -> (ControlWrite, Result<(), ControlPointError>) {
    let command = match write {
        ControlWrite::RequestControl => {
            let result = time::timeout(IN_FLIGHT_TIMEOUT, fms.request_control()).await;
            let result = result
                .unwrap_or(Err(ControlPointError::Timeout(
                    FMControlPointOpCode::RequestControl,
                )))
                .map(drop);
            return (write, result);
        }
        ControlWrite::StartOrResume => ControlPointCommand::StartOrResume,
        ControlWrite::SetTargetPower(watts) => ControlPointCommand::SetTargetPower(watts),
        ControlWrite::Reset => {
            if !fms.has_control() {
                tracing::info!("Not in control of the trainer, so there is nothing to release");
                return (write, Ok(()));
            }
            ControlPointCommand::Reset
        }
    };
    let result = time::timeout(IN_FLIGHT_TIMEOUT, fms.send_command_in_control(&command))
        .await
        .unwrap_or(Err(ControlPointError::Timeout(command.op_code())))
        .map(drop);
    (write, result)
}

async fn sleep_until(at: Option<Instant>) {
    match at {
        Some(at) => time::sleep_until(at).await,
        None => std::future::pending().await,
    }
}

#[cfg(test)]
#[path = "trainer_tests.rs"]
mod tests;
