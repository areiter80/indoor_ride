//! The interval beeps: simple tones, played on a thread of their own so the ride's
//! driver never waits for the sound card. On Linux (CI only) the beeper is silent.

use std::sync::mpsc;
use std::time::Duration;

use crate::ride::{RideSound, SoundSink};

/// Plays the ride's sounds.
pub struct Beeper {
    sounds: mpsc::Sender<RideSound>,
}

/// A tone: its pitch and how long it lasts.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Tone {
    pub hertz: f32,
    pub length: Duration,
}

/// Short and lower for the countdown, longer and higher for the change.
pub fn tone(sound: RideSound) -> Tone {
    match sound {
        RideSound::Countdown => Tone {
            hertz: 880.0,
            length: Duration::from_millis(150),
        },
        RideSound::Change => Tone {
            hertz: 1320.0,
            length: Duration::from_millis(450),
        },
    }
}

impl Beeper {
    /// Start the beeper's thread. It opens the default sound output; if there is none,
    /// the sounds are dropped and the problem is logged.
    pub fn start() -> Self {
        let (sounds, received) = mpsc::channel();
        let started = std::thread::Builder::new()
            .name("beeper".to_string())
            .spawn(move || play(received));
        if let Err(e) = started {
            tracing::warn!("No interval beeps: the beeper didn't start: {e}");
        }
        Self { sounds }
    }

    /// Where the ride's driver sends its sounds. It never blocks.
    pub fn sink(&self) -> SoundSink {
        let sounds = self.sounds.clone();
        Box::new(move |sound| {
            let _ = sounds.send(sound);
        })
    }
}

#[cfg(not(target_os = "linux"))]
fn play(received: mpsc::Receiver<RideSound>) {
    use rodio::source::{SineWave, Source};

    let mut output = match rodio::DeviceSinkBuilder::open_default_sink() {
        Ok(output) => output,
        Err(e) => {
            tracing::warn!("No interval beeps: no sound output: {e}");
            received.iter().for_each(drop);
            return;
        }
    };
    output.log_on_drop(false);
    for sound in received {
        let Tone { hertz, length } = tone(sound);
        let mut beep = SineWave::new(hertz).take_duration(length);
        // Fade the end so the tone doesn't click.
        beep.set_filter_fadeout();
        output
            .mixer()
            .add(beep.fade_in(Duration::from_millis(5)).amplify(0.3));
    }
}

#[cfg(target_os = "linux")]
fn play(received: mpsc::Receiver<RideSound>) {
    received.iter().for_each(drop);
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_change_is_longer_and_higher_than_the_countdown() {
        let countdown = tone(RideSound::Countdown);
        let change = tone(RideSound::Change);
        assert!(change.hertz > countdown.hertz);
        assert!(change.length > countdown.length);
        // A countdown beep ends well before the next second's.
        assert!(countdown.length < Duration::from_millis(500));
    }

    #[test]
    fn the_sink_never_blocks_even_after_the_beeper_is_gone() {
        let beeper = Beeper::start();
        let mut sink = beeper.sink();
        for _ in 0..100 {
            sink(RideSound::Countdown);
        }
        drop(beeper);
        sink(RideSound::Change);
    }
}
