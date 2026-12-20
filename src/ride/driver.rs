//! Runs a ride's controller on its own task.
//!
//! The workout clock must keep going when the window doesn't redraw (macOS stops redrawing
//! a hidden or minimized window), so the ride isn't ticked from the UI. The driver owns the
//! clock: it ticks the controller several times a second with a monotonic time, passes it
//! the sensor readings and the rider's requests, publishes what the screen shows, and
//! passes the ride's sounds on. The controller itself stays free of the clock.
//!
//! If the app lets go of the ride without ending it, the driver ends it, which releases
//! the trainer.

use std::time::Duration;

use chrono::Utc;
use tokio::sync::{broadcast, mpsc, oneshot, watch};
use tokio::task::JoinHandle;
use tokio::time::{self, Instant, MissedTickBehavior};

use super::controller::{
    FinishedRide, Measurement, RideController, RideError, RideSound, RideView,
};
use crate::sensors::types::SensorReading;
use crate::trainer::Trainer;

/// How often the controller is ticked. It counts whole seconds itself.
pub const TICK_INTERVAL: Duration = Duration::from_millis(250);

/// How long the driver keeps the trainer after the end, so a failed release still shows.
pub const AFTER_END: Duration = Duration::from_secs(5);

/// What the rider asks for during a ride.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum RideRequest {
    Pause,
    Resume,
    SkipStep,
    DismissMessages,
    /// Scale the workout's targets by this many percent more (or less); in a heart-rate
    /// ride, move the target heart rate by this many bpm.
    ChangeIntensity(i16),
    ShiftUp,
    ShiftDown,
    GradeUp,
    GradeDown,
    /// ERG to gears mode, or back.
    SwitchMode,
}

/// Plays the ride's sounds. It must not block: the driver calls it on its own task.
pub type SoundSink = Box<dyn FnMut(RideSound) + Send>;

enum Request {
    Rider(RideRequest),
    End,
}

/// The app's end of a running ride.
pub struct RideHandle {
    requests: mpsc::UnboundedSender<Request>,
    view: watch::Receiver<RideView>,
    finished: Option<oneshot::Receiver<Option<FinishedRide>>>,
    task: JoinHandle<()>,
}

/// Start the ride and its driver. Needs a tokio runtime.
pub fn start<T: Trainer + 'static>(
    mut controller: RideController<T>,
    readings: broadcast::Receiver<SensorReading>,
    sounds: SoundSink,
) -> Result<RideHandle, RideError> {
    let origin = Instant::now();
    controller.start(Duration::ZERO, Utc::now())?;
    let (view_tx, view_rx) = watch::channel(controller.view(Duration::ZERO));
    let (requests_tx, requests_rx) = mpsc::unbounded_channel();
    let (finished_tx, finished_rx) = oneshot::channel();
    let task = tokio::spawn(drive(
        controller,
        origin,
        readings,
        requests_rx,
        view_tx,
        finished_tx,
        sounds,
    ));
    Ok(RideHandle {
        requests: requests_tx,
        view: view_rx,
        finished: Some(finished_rx),
        task,
    })
}

impl RideHandle {
    /// What the screen shows now.
    pub fn view(&self) -> RideView {
        self.view.borrow().clone()
    }

    pub fn request(&self, request: RideRequest) {
        let _ = self.requests.send(Request::Rider(request));
    }

    /// End the ride. The finished ride arrives through `take_finished`.
    pub fn end(&self) {
        let _ = self.requests.send(Request::End);
    }

    /// The finished ride, once the ride has ended: `Some(None)` if nothing was recorded,
    /// None until then (and after it was taken).
    pub fn take_finished(&mut self) -> Option<Option<FinishedRide>> {
        let receiver = self.finished.as_mut()?;
        match receiver.try_recv() {
            Ok(finished) => {
                self.finished = None;
                Some(finished)
            }
            Err(oneshot::error::TryRecvError::Empty) => None,
            Err(oneshot::error::TryRecvError::Closed) => {
                self.finished = None;
                Some(None)
            }
        }
    }

    /// End the ride and wait for it (on app exit).
    pub async fn end_and_wait(mut self) -> Option<FinishedRide> {
        self.end();
        let receiver = self.finished.take()?;
        receiver.await.ok().flatten()
    }

    /// Whether the driver still runs (it stops a little after the end).
    pub fn is_running(&self) -> bool {
        !self.task.is_finished()
    }
}

fn measurement(reading: &SensorReading) -> Measurement {
    Measurement {
        power_watts: reading.power_watts,
        cadence_rpm: reading.cadence_rpm,
        heart_rate_bpm: reading.heart_rate_bpm,
        speed_kmh: reading.speed_kmh,
    }
}

async fn drive<T: Trainer>(
    mut controller: RideController<T>,
    origin: Instant,
    mut readings: broadcast::Receiver<SensorReading>,
    mut requests: mpsc::UnboundedReceiver<Request>,
    view: watch::Sender<RideView>,
    finished: oneshot::Sender<Option<FinishedRide>>,
    mut sounds: SoundSink,
) {
    let mut ticks = time::interval(TICK_INTERVAL);
    ticks.set_missed_tick_behavior(MissedTickBehavior::Delay);
    let mut readings_open = true;
    let mut finished = Some(finished);
    let mut stop_at: Option<Instant> = None;

    loop {
        tokio::select! {
            _ = ticks.tick() => {}
            reading = readings.recv(), if readings_open => match reading {
                Ok(reading) => controller.on_measurement(origin.elapsed(), measurement(&reading)),
                Err(broadcast::error::RecvError::Lagged(missed)) => {
                    tracing::debug!("The ride missed {missed} readings");
                }
                Err(broadcast::error::RecvError::Closed) => readings_open = false,
            },
            request = requests.recv(), if stop_at.is_none() => {
                let now = origin.elapsed();
                let result = match request {
                    Some(Request::Rider(RideRequest::Pause)) => controller.pause(),
                    Some(Request::Rider(RideRequest::Resume)) => controller.resume(now),
                    Some(Request::Rider(RideRequest::SkipStep)) => controller.skip_step(),
                    Some(Request::Rider(RideRequest::DismissMessages)) => {
                        controller.dismiss_messages();
                        Ok(())
                    }
                    Some(Request::Rider(RideRequest::ChangeIntensity(by))) => {
                        controller.change_intensity(by)
                    }
                    Some(Request::Rider(RideRequest::ShiftUp)) => controller.shift(true),
                    Some(Request::Rider(RideRequest::ShiftDown)) => controller.shift(false),
                    Some(Request::Rider(RideRequest::GradeUp)) => controller.change_grade(true),
                    Some(Request::Rider(RideRequest::GradeDown)) => {
                        controller.change_grade(false)
                    }
                    Some(Request::Rider(RideRequest::SwitchMode)) => controller.switch_mode(),
                    Some(Request::End) | None => {
                        if request.is_none() {
                            tracing::warn!("The app let go of the ride; ending it");
                        }
                        let ride = controller.end(Utc::now());
                        if let Some(sender) = finished.take() {
                            let _ = sender.send(ride);
                        }
                        stop_at = Some(Instant::now() + AFTER_END);
                        Ok(())
                    }
                };
                if let Err(e) = result {
                    tracing::debug!("Ride request ignored: {e}");
                }
            }
        }
        controller.tick(origin.elapsed());
        for sound in controller.take_sounds() {
            sounds(sound);
        }
        view.send_replace(controller.view(origin.elapsed()));
        if stop_at.is_some_and(|at| Instant::now() >= at) {
            break;
        }
    }
    tracing::debug!("Ride driver stopped");
}

#[cfg(test)]
#[path = "driver_tests.rs"]
mod tests;
