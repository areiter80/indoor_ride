//! Tests for the Bluetooth trainer task, against Fiets' fake peripheral: what reaches the
//! Control Point, byte for byte, and what the controller hears back.

use super::*;
use ftms::testing::{fitness_machine_service, Call, FakePeripheral};
use ftms::uuids::{FMC_CONTROL_POINT_UUID, FMC_STATUS_UUID};
use TrainerEvent::{CommandDone, CommandFailed, ControlLost, LinkLost, Reconnected};

const SETUP: TrainerSetup = TrainerSetup {
    limits: PowerLimits {
        ceiling_watts: 400,
        steady_max_watts: 300,
    },
    ranges: TrainerRanges {
        power_watts: None,
        resistance: None,
    },
    low_target_watts: 50,
};

const REQUEST_CONTROL: [u8; 1] = [0x00];
const RESET: [u8; 1] = [0x01];
const START: [u8; 1] = [0x07];
/// Fitness Machine Status: Reset, and Control Permission Lost.
const STATUS_RESET: [u8; 1] = [0x01];
const STATUS_CONTROL_LOST: [u8; 1] = [0xFF];

fn set_power(watts: u16) -> Vec<u8> {
    let [low, high] = watts.to_le_bytes();
    vec![0x05, low, high]
}

fn target(watts: u16) -> TrainerCommand {
    TrainerCommand::SetTargetPower {
        watts,
        source: TargetSource::Workout,
    }
}

/// A trainer that answers every Control Point write with success, connected.
async fn connected() -> (FitnessMachineService<FakePeripheral>, FakePeripheral) {
    let peripheral = FakePeripheral::new().with_control_point_responder();
    let fms = FitnessMachineService::new(peripheral.clone(), fitness_machine_service())
        .expect("the fixture has a control point");
    fms.connect().await.expect("the fake connects");
    (fms, peripheral)
}

async fn started(setup: TrainerSetup) -> (BleTrainer, TrainerTask, FakePeripheral) {
    let (fms, peripheral) = connected().await;
    let (trainer, task) = spawn(fms, setup);
    (trainer, task, peripheral)
}

/// Everything written to the Control Point, in order.
fn control_writes(peripheral: &FakePeripheral) -> Vec<Vec<u8>> {
    peripheral
        .calls()
        .into_iter()
        .filter_map(|call| match call {
            Call::Write(uuid, bytes) if uuid == FMC_CONTROL_POINT_UUID => Some(bytes),
            _ => None,
        })
        .collect()
}

/// Let the task and the fake run. Time is paused, so this only takes as long as they need.
async fn settle() {
    time::sleep(Duration::from_secs(2)).await;
}

async fn wait_until_finished(task: &TrainerTask) {
    time::timeout(Duration::from_secs(30), async {
        while !task.is_finished() {
            time::sleep(Duration::from_millis(100)).await;
        }
    })
    .await
    .expect("the task ends");
}

#[tokio::test(start_paused = true)]
async fn commands_reach_the_trainer_clamped_to_the_ceiling() {
    let (mut trainer, _task, peripheral) = started(SETUP).await;

    trainer.send(TrainerCommand::RequestControl);
    trainer.send(TrainerCommand::Start);
    trainer.send(target(1000));
    settle().await;

    assert_eq!(
        control_writes(&peripheral),
        vec![REQUEST_CONTROL.to_vec(), START.to_vec(), set_power(400)]
    );
    assert_eq!(
        trainer.poll_events(),
        vec![
            CommandDone(ControlWrite::RequestControl),
            CommandDone(ControlWrite::StartOrResume),
            CommandDone(ControlWrite::SetTargetPower(400)),
        ]
    );
}

#[tokio::test(start_paused = true)]
async fn generated_targets_are_held_to_the_steady_max_and_all_to_the_trainers_range() {
    let setup = TrainerSetup {
        ranges: TrainerRanges {
            power_watts: Some((0, 250)),
            resistance: None,
        },
        ..SETUP
    };
    let (mut trainer, _task, peripheral) = started(setup).await;

    trainer.send(TrainerCommand::RequestControl);
    trainer.send(target(300));
    settle().await;
    trainer.send(TrainerCommand::SetTargetPower {
        watts: 350,
        source: TargetSource::Generated,
    });
    settle().await;

    assert_eq!(
        control_writes(&peripheral),
        vec![REQUEST_CONTROL.to_vec(), set_power(250), set_power(250)]
    );
}

#[tokio::test(start_paused = true)]
async fn a_resistance_level_reaches_the_trainer_as_a_share_of_its_range() {
    // 1.0 to 5.0 in steps of 0.5: 50% is 3.0.
    let setup = TrainerSetup {
        ranges: TrainerRanges {
            power_watts: None,
            resistance: Some((10, 50, 5)),
        },
        ..SETUP
    };
    let (mut trainer, task, peripheral) = started(setup).await;

    trainer.send(TrainerCommand::RequestControl);
    trainer.send(TrainerCommand::SetResistance { percent: 50 });
    settle().await;
    assert_eq!(
        control_writes(&peripheral),
        vec![REQUEST_CONTROL.to_vec(), vec![0x04, 30]]
    );
    assert_eq!(
        trainer.poll_events(),
        vec![
            CommandDone(ControlWrite::RequestControl),
            CommandDone(ControlWrite::SetTargetResistance(30)),
        ]
    );

    // Released in resistance mode: the low target, then Reset.
    task.stop().await;
    assert_eq!(
        control_writes(&peripheral)[2..],
        [set_power(50), RESET.to_vec()]
    );
}

#[tokio::test(start_paused = true)]
async fn nothing_is_written_before_control_is_requested() {
    let (mut trainer, _task, peripheral) = started(SETUP).await;

    trainer.send(target(200));
    trainer.send(TrainerCommand::Start);
    settle().await;

    // Start is written but refused for want of control; the target never gets that far.
    assert!(control_writes(&peripheral).is_empty());
    assert!(matches!(
        trainer.poll_events().as_slice(),
        [CommandFailed {
            write: ControlWrite::StartOrResume,
            ..
        }]
    ));
}

#[tokio::test(start_paused = true)]
async fn targets_are_rate_limited_and_the_newest_one_wins() {
    let (mut trainer, _task, peripheral) = started(SETUP).await;
    trainer.send(TrainerCommand::RequestControl);
    settle().await;

    trainer.send(target(200));
    trainer.send(target(210));
    trainer.send(target(220));
    settle().await;

    assert_eq!(
        control_writes(&peripheral),
        vec![REQUEST_CONTROL.to_vec(), set_power(200), set_power(220)]
    );
}

#[tokio::test(start_paused = true)]
async fn control_taken_away_is_reported_and_never_taken_back_unasked() {
    let (mut trainer, _task, peripheral) = started(SETUP).await;
    trainer.send(TrainerCommand::RequestControl);
    trainer.send(target(200));
    settle().await;
    trainer.poll_events();

    peripheral.notify(FMC_STATUS_UUID, &STATUS_CONTROL_LOST);
    settle().await;
    assert_eq!(trainer.poll_events(), vec![ControlLost]);

    trainer.send(target(210));
    settle().await;
    assert_eq!(
        control_writes(&peripheral).len(),
        2,
        "no write without control"
    );

    // Asking again works.
    trainer.send(TrainerCommand::RequestControl);
    trainer.send(target(220));
    settle().await;
    assert_eq!(
        control_writes(&peripheral)[2..],
        [REQUEST_CONTROL.to_vec(), set_power(220)]
    );
}

#[tokio::test(start_paused = true)]
async fn the_status_after_our_own_reset_is_not_control_lost() {
    let (mut trainer, _task, peripheral) = started(SETUP).await;
    trainer.send(TrainerCommand::RequestControl);
    trainer.send(target(200));
    trainer.send(TrainerCommand::Reset);
    settle().await;

    peripheral.notify(FMC_STATUS_UUID, &STATUS_RESET);
    settle().await;

    assert_eq!(control_writes(&peripheral).last(), Some(&RESET.to_vec()));
    assert!(!trainer.poll_events().contains(&ControlLost));
}

#[tokio::test(start_paused = true)]
async fn a_lost_link_and_its_return_are_reported() {
    let (fms, peripheral) = connected().await;
    let (mut trainer, _task) = spawn(fms.clone(), SETUP);
    trainer.send(TrainerCommand::RequestControl);
    settle().await;
    trainer.poll_events();

    peripheral.drop_link();
    settle().await;
    assert_eq!(trainer.poll_events(), vec![LinkLost]);

    // The link supervisor reconnects in the app.
    fms.connect().await.expect("the fake reconnects");
    settle().await;
    assert_eq!(trainer.poll_events(), vec![Reconnected]);

    // Control went with the old link: a target waits for Request Control.
    trainer.send(target(200));
    settle().await;
    assert_eq!(control_writes(&peripheral), vec![REQUEST_CONTROL.to_vec()]);
    trainer.send(TrainerCommand::RequestControl);
    trainer.send(target(200));
    settle().await;
    assert_eq!(
        control_writes(&peripheral)[1..],
        [REQUEST_CONTROL.to_vec(), set_power(200)]
    );
}

#[tokio::test(start_paused = true)]
async fn a_refused_request_for_control_ends_in_control_lost() {
    let (mut trainer, _task, peripheral) = started(SETUP).await;
    peripheral.stop_answering_control_point();

    trainer.send(TrainerCommand::RequestControl);
    trainer.send(target(200));
    time::sleep(IN_FLIGHT_TIMEOUT).await;

    let events = trainer.poll_events();
    assert!(
        matches!(
            events.as_slice(),
            [
                CommandFailed {
                    write: ControlWrite::RequestControl,
                    ..
                },
                CommandFailed {
                    write: ControlWrite::SetTargetPower(200),
                    ..
                },
                ControlLost,
            ]
        ),
        "{events:?}"
    );
    // The target was never written.
    assert_eq!(control_writes(&peripheral), vec![REQUEST_CONTROL.to_vec()]);
}

#[tokio::test(start_paused = true)]
async fn dropping_the_trainer_while_in_control_releases_it() {
    let (mut trainer, task, peripheral) = started(SETUP).await;
    trainer.send(TrainerCommand::RequestControl);
    trainer.send(TrainerCommand::Start);
    trainer.send(target(300));
    settle().await;

    drop(trainer);
    wait_until_finished(&task).await;

    assert_eq!(
        control_writes(&peripheral)[3..],
        [set_power(50), RESET.to_vec()]
    );
}

#[tokio::test(start_paused = true)]
async fn stopping_the_task_writes_what_was_sent_then_releases() {
    let (mut trainer, task, peripheral) = started(SETUP).await;
    trainer.send(TrainerCommand::RequestControl);
    trainer.send(target(300));
    trainer.send(target(310));

    task.stop().await;

    let writes = control_writes(&peripheral);
    assert_eq!(writes.first(), Some(&REQUEST_CONTROL.to_vec()));
    assert_eq!(writes[writes.len() - 2..], [set_power(50), RESET.to_vec()]);
    assert_eq!(trainer.poll_events().last(), Some(&LinkLost));
}

#[tokio::test(start_paused = true)]
async fn a_ride_that_released_the_trainer_gets_nothing_more_on_stop() {
    let (mut trainer, task, peripheral) = started(SETUP).await;
    trainer.send(TrainerCommand::RequestControl);
    trainer.send(target(300));
    settle().await;
    trainer.send(TrainerCommand::SetTargetPower {
        watts: 50,
        source: TargetSource::Generated,
    });
    trainer.send(TrainerCommand::Reset);

    task.stop().await;

    assert_eq!(
        control_writes(&peripheral),
        vec![
            REQUEST_CONTROL.to_vec(),
            set_power(300),
            set_power(50),
            RESET.to_vec()
        ]
    );
}

#[tokio::test(start_paused = true)]
async fn reset_without_control_writes_nothing() {
    let (mut trainer, task, peripheral) = started(SETUP).await;

    trainer.send(TrainerCommand::Reset);
    settle().await;

    assert!(control_writes(&peripheral).is_empty());
    assert_eq!(
        trainer.poll_events(),
        vec![CommandDone(ControlWrite::Reset)]
    );

    task.stop().await;
    assert_eq!(trainer.poll_events(), vec![LinkLost]);
    assert_eq!(trainer.poll_events(), vec![], "reported once");
}
