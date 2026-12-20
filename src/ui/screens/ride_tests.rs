//! Tests for the ride screen: what it shows, its colours and its keys.

use super::*;
use crate::ride::{GearView, HeartRateView, Measurement, RideMessage};
use crate::storage::settings::ZoneSettings;
use crate::ui::render_check::{assert_shows, painted_text};

fn screen() -> RideScreen {
    RideScreen::new(
        200,
        ZoneSettings::default().bounds(),
        KeySettings::default(),
        ControllerSettings::default(),
    )
}

fn view(phase: RidePhase) -> RideView {
    RideView {
        phase,
        elapsed_seconds: 754,
        distance_meters: 5000.0,
        controls_trainer: true,
        hold: Some(TrainerHold::Power(200)),
        gears_mode: false,
        gears: None,
        heart_rate: None,
        spiral: false,
        pedal_to_go_rpm: None,
        intensity_percent: 100,
        ramping: false,
        workout: Some(WorkoutProgress {
            name: "Sweet spot".into(),
            step: 2,
            steps: 4,
            step_elapsed_seconds: 60,
            step_remaining_seconds: Some(125),
            step_target_watts: Some(200),
            free_ride: false,
            cues: vec!["Stay seated".into()],
            remaining_seconds: 3600,
            complete: false,
            next: Some(NextStep {
                seconds: Some(180),
                watts: Some((250, 250)),
            }),
        }),
        current: Measurement {
            power_watts: Some(198),
            cadence_rpm: Some(91),
            heart_rate_bpm: Some(142),
            speed_kmh: Some(32.0),
        },
        messages: vec![RideMessage {
            text: "The trainer didn't take the 200 W target: timeout".into(),
            is_error: true,
        }],
    }
}

fn painted(screen: &mut RideScreen, view: &RideView, save: &SaveStatus) -> Vec<String> {
    painted_text(|ui| {
        screen.show(ui, "Sweet spot", view, save);
    })
}

#[test]
fn a_ride_shows_its_numbers_step_cue_next_step_messages_and_controls() {
    let texts = painted(&mut screen(), &view(RidePhase::Riding), &SaveStatus::NotYet);
    for needle in [
        "Sweet spot",
        "Step 2 of 4",
        "ERG: zone 4, Threshold.",
        "POWER",
        "198",
        "TARGET",
        "200",
        "STEP LEFT",
        "2:05",
        "HEART RATE",
        "142",
        "CADENCE",
        "91",
        "RIDE TIME",
        "12:34",
        "WORKOUT LEFT",
        "1:00:00",
        "Stay seated",
        "Next: 3:00 at 250 W",
        "didn't take the 200 W target",
        "Dismiss messages (D)",
        "Pause (Space)",
        "Skip step (S)",
        "End ride (E)",
        "Intensity: Up arrow / Down arrow for 1%, Page Up / Page Down for 5%.",
        "ERG or gears: M.",
    ] {
        assert_shows(&texts, needle);
    }
    assert!(
        !texts.iter().any(|t| t.contains("Shift:")),
        "no shifting in ERG: {texts:?}"
    );
}

fn gears() -> GearView {
    GearView {
        gear: 12,
        gears: 22,
        grade_percent: 2.5,
        speed_kmh: 28.44,
    }
}

#[test]
fn in_gears_the_gear_grade_and_speed_show_and_shifting_keys_are_listed() {
    let mut riding = view(RidePhase::Riding);
    riding.gears_mode = true;
    riding.gears = Some(gears());
    riding.hold = Some(TrainerHold::Power(185));
    let texts = painted(&mut screen(), &riding, &SaveStatus::NotYet);
    for needle in [
        "Gears: gear 12 of 22, grade 2.5%, 28.4 km/h.",
        "GEAR",
        "12",
        "Shift: Right arrow / Left arrow.",
        "Grade: = / -.",
        "ERG or gears: M.",
    ] {
        assert_shows(&texts, needle);
    }

    let mut paused = riding.clone();
    paused.phase = RidePhase::Paused;
    paused.hold = Some(TrainerHold::Power(50));
    let texts = painted(&mut screen(), &paused, &SaveStatus::NotYet);
    assert_shows(&texts, "Paused: the trainer holds an easy 50 W.");
    assert_shows(&texts, "TARGET");
}

#[test]
fn a_heart_rate_ride_shows_its_target_and_the_keys_move_it() {
    let mut riding = view(RidePhase::Riding);
    riding.workout = None;
    riding.hold = Some(TrainerHold::Power(120));
    riding.heart_rate = Some(HeartRateView {
        target_bpm: 135,
        watts: 120,
        lost: false,
    });
    let texts = painted(&mut screen(), &riding, &SaveStatus::NotYet);
    assert_shows(&texts, "Heart rate: target 135 bpm, holding 120 W.");
    assert_shows(
        &texts,
        "Target heart rate: Up arrow / Down arrow for 1 bpm, Page Up / Page Down for 5 bpm.",
    );

    riding.heart_rate = Some(HeartRateView {
        target_bpm: 135,
        watts: 96,
        lost: true,
    });
    riding.hold = Some(TrainerHold::Power(96));
    let texts = painted(&mut screen(), &riding, &SaveStatus::NotYet);
    assert_shows(
        &texts,
        "Heart rate: target 135 bpm, no heart rate, holding 96 W.",
    );
}

#[test]
fn spiral_ramp_and_intensity_say_so() {
    let mut harder = view(RidePhase::Riding);
    harder.intensity_percent = 95;
    let texts = painted(&mut screen(), &harder, &SaveStatus::NotYet);
    assert_shows(&texts, "ERG: zone 4, Threshold.   Intensity 95%.");

    let mut spiral = view(RidePhase::Riding);
    spiral.hold = Some(TrainerHold::Resistance(10));
    spiral.spiral = true;
    let texts = painted(&mut screen(), &spiral, &SaveStatus::NotYet);
    assert_shows(&texts, "Spiral protection: ERG let go");

    let mut ramping = view(RidePhase::Riding);
    ramping.hold = Some(TrainerHold::Power(160));
    ramping.ramping = true;
    let texts = painted(&mut screen(), &ramping, &SaveStatus::NotYet);
    assert_shows(&texts, "ERG: ramping up, now 160 W.");
    assert_shows(&texts, "TARGET (RAMPING)");
}

#[test]
fn a_lost_link_and_an_ended_ride_say_so() {
    let mut screen = screen();
    let texts = painted(&mut screen, &view(RidePhase::LinkLost), &SaveStatus::NotYet);
    assert_shows(&texts, "TRAINER CONNECTION LOST");

    let mut paused = view(RidePhase::Paused);
    paused.hold = Some(TrainerHold::Power(50));
    let texts = painted(&mut screen, &paused, &SaveStatus::NotYet);
    assert_shows(&texts, "PAUSED");
    assert_shows(&texts, "Paused: the trainer holds an easy 50 W.");
    assert_shows(&texts, "Resume (Space)");

    let saved = SaveStatus::Saved("/rides/2026-12-14 1800 Sweet spot.fit".into());
    let texts = painted(&mut screen, &view(RidePhase::Ended), &saved);
    assert_shows(&texts, "Saved to /rides/2026-12-14 1800 Sweet spot.fit");
    assert_shows(&texts, "Back to Home");
}

#[test]
fn a_free_ride_says_the_trainer_is_not_controlled() {
    let mut free = view(RidePhase::Riding);
    free.controls_trainer = false;
    free.hold = None;
    free.workout = None;
    let texts = painted(&mut screen(), &free, &SaveStatus::NotYet);
    assert_shows(&texts, "Free ride: the trainer isn't controlled.");
    assert!(!texts.iter().any(|t| t.contains("Intensity:")));
}

#[test]
fn an_open_ended_step_a_free_ride_step_and_a_ramp_next_say_so() {
    let mut lap = view(RidePhase::Riding);
    lap.hold = Some(TrainerHold::Power(150));
    lap.gears = Some(gears());
    if let Some(workout) = lap.workout.as_mut() {
        workout.step_remaining_seconds = None;
        workout.free_ride = true;
        workout.next = Some(NextStep {
            seconds: Some(300),
            watts: Some((150, 200)),
        });
    }
    let texts = painted(&mut screen(), &lap, &SaveStatus::NotYet);
    assert_shows(&texts, "OPEN STEP");
    assert_shows(&texts, "Open-ended step: press S or Skip step to move on.");
    assert_shows(
        &texts,
        "Free-ride step in gears: gear 12 of 22, grade 2.5%, 28.4 km/h.",
    );
    assert_shows(&texts, "Next: 5:00 ramp from 150 to 200 W");
    assert_eq!(
        next_line(&NextStep {
            seconds: None,
            watts: None
        }),
        "Next: open-ended step free ride"
    );
}

#[test]
fn the_background_is_the_targets_zone_while_riding_in_erg() {
    let zones = ZoneSettings::default().bounds();
    let zone = |view: &RideView| target_zone(view, 200, &zones);
    let mut riding = view(RidePhase::Riding);
    for (watts, expected) in [
        (100, 1),
        (110, 1),
        (111, 2),
        (200, 4),
        (210, 4),
        (240, 5),
        (301, 7),
    ] {
        riding.hold = Some(TrainerHold::Power(watts));
        assert_eq!(zone(&riding), Some(expected - 1), "{watts} W");
    }

    riding.hold = Some(TrainerHold::Power(200));
    let mut paused = riding.clone();
    paused.phase = RidePhase::Paused;
    let mut in_gears = riding.clone();
    in_gears.gears = Some(gears());
    let mut spiral = riding.clone();
    spiral.spiral = true;
    let mut free = riding.clone();
    free.controls_trainer = false;
    let mut complete = riding.clone();
    complete.workout.as_mut().unwrap().complete = true;
    for view in [paused, in_gears, spiral, free, complete] {
        assert_eq!(zone(&view), None);
    }
}

#[test]
fn keys_do_what_the_key_map_says() {
    let mut screen = screen();
    let riding = view(RidePhase::Riding);
    let mut paused = view(RidePhase::Paused);
    paused.hold = Some(TrainerHold::Power(50));
    assert_eq!(
        screen.on_key(RideKey::PauseResume, &riding),
        Some(RideAction::Pause)
    );
    assert_eq!(
        screen.on_key(RideKey::PauseResume, &paused),
        Some(RideAction::Resume)
    );
    for (key, action) in [
        (RideKey::SkipStep, RideAction::SkipStep),
        (RideKey::IntensityUp1, RideAction::ChangeIntensity(1)),
        (RideKey::IntensityDown1, RideAction::ChangeIntensity(-1)),
        (RideKey::IntensityUp5, RideAction::ChangeIntensity(5)),
        (RideKey::IntensityDown5, RideAction::ChangeIntensity(-5)),
        (RideKey::ShiftUp, RideAction::ShiftUp),
        (RideKey::ShiftDown, RideAction::ShiftDown),
        (RideKey::GradeUp, RideAction::GradeUp),
        (RideKey::GradeDown, RideAction::GradeDown),
        (RideKey::SwitchMode, RideAction::SwitchMode),
        (RideKey::DismissMessages, RideAction::DismissMessages),
    ] {
        assert_eq!(screen.on_key(key, &riding), Some(action), "{key:?}");
    }
}

#[test]
fn ending_by_key_takes_two_presses_in_a_row() {
    let mut screen = screen();
    let riding = view(RidePhase::Riding);
    assert_eq!(screen.on_key(RideKey::EndRide, &riding), None);
    let texts = painted(&mut screen, &riding, &SaveStatus::NotYet);
    assert_shows(&texts, "End the ride and save it? Press E again, or");
    assert_shows(&texts, "Keep riding");
    assert_eq!(
        screen.on_key(RideKey::EndRide, &riding),
        Some(RideAction::End)
    );

    // Another key in between calls it off (and does its own thing).
    assert_eq!(screen.on_key(RideKey::EndRide, &riding), None);
    assert_eq!(
        screen.on_key(RideKey::IntensityUp1, &riding),
        Some(RideAction::ChangeIntensity(1))
    );
    assert_eq!(screen.on_key(RideKey::EndRide, &riding), None);
}

#[test]
fn keys_that_do_not_apply_do_nothing() {
    let mut screen = screen();
    let mut free = view(RidePhase::Riding);
    free.controls_trainer = false;
    free.workout = None;
    for key in [
        RideKey::IntensityUp1,
        RideKey::ShiftUp,
        RideKey::GradeUp,
        RideKey::SwitchMode,
        RideKey::SkipStep,
    ] {
        assert_eq!(screen.on_key(key, &free), None, "{key:?}");
    }
    let ended = view(RidePhase::Ended);
    assert_eq!(screen.on_key(RideKey::PauseResume, &ended), None);
    assert_eq!(screen.on_key(RideKey::EndRide, &ended), None);
}

#[test]
fn an_ended_ride_shows_the_totals_read_back_from_its_file() {
    let mut screen = screen();
    screen.summary = Some(RideSummary {
        started_at: None,
        timer_seconds: 2700,
        elapsed_seconds: 2760,
        distance_meters: 0.0,
        avg_power: Some(181),
        max_power: Some(305),
        normalized_power: Some(196),
        avg_heart_rate: Some(139),
        max_heart_rate: Some(160),
        avg_cadence: Some(90),
        calories: None,
        ftp_watts: Some(200),
        laps: 4,
    });
    screen.uploads = vec![crate::ui::upload_status::UploadLine {
        text: "intervals.icu: uploaded".to_string(),
        tone: crate::ui::upload_status::Tone::Good,
    }];
    let saved = SaveStatus::Saved("/rides/2026-12-14 1800 Sweet spot.fit".into());
    let texts = painted(&mut screen, &view(RidePhase::Ended), &saved);
    for needle in [
        "intervals.icu: uploaded",
        "ENDED",
        "RIDING TIME",
        "45:00",
        "181 W",
        "196 W",
        "0.98",
        "72",
        "139 bpm",
        "Saved to /rides/2026-12-14 1800 Sweet spot.fit",
        "Back to Home",
    ] {
        assert_shows(&texts, needle);
    }
    assert!(
        !texts.iter().any(|t| t == "POWER"),
        "no live numbers after the end"
    );
    assert!(
        !texts.iter().any(|t| t.starts_with("ERG")),
        "no mode line after the end: {texts:?}"
    );
}

#[test]
fn an_ended_ride_shows_claudes_debrief_or_why_it_failed() {
    let mut screen = screen();
    screen.summary = Some(RideSummary {
        started_at: None,
        timer_seconds: 600,
        elapsed_seconds: 600,
        distance_meters: 0.0,
        avg_power: Some(150),
        max_power: Some(220),
        normalized_power: Some(160),
        avg_heart_rate: None,
        max_heart_rate: None,
        avg_cadence: Some(90),
        calories: None,
        ftp_watts: Some(200),
        laps: 3,
    });
    let saved = SaveStatus::Saved("/rides/ride.fit".into());
    let ended = view(RidePhase::Ended);

    // AI off: nothing about Claude.
    let texts = painted(&mut screen, &ended, &saved);
    assert!(!texts.iter().any(|t| t.contains("Claude")), "{texts:?}");

    screen.debrief = Some(Debrief::Asking(
        Job::done(Ok("You held every interval on target.".to_string())),
        "the ride".to_string(),
    ));
    let texts = painted(&mut screen, &ended, &saved);
    assert_shows(&texts, "Debrief from Claude");
    assert_shows(&texts, "You held every interval on target.");

    screen.debrief = Some(Debrief::Asking(
        Job::done(Err(crate::ai::api::AiError::NoKey)),
        "the ride".to_string(),
    ));
    let texts = painted(&mut screen, &ended, &saved);
    assert_shows(&texts, "No Claude API key is saved. Add one in Settings.");
    assert_shows(&texts, "Ask again");
    assert!(
        matches!(&screen.debrief, Some(Debrief::Failed(_, report)) if report == "the ride"),
        "the ride is kept to ask again"
    );
}

#[test]
fn an_ended_workout_ride_shows_the_plan_against_the_ride() {
    use crate::recording::types::RideSample;
    use crate::workouts::shorthand::read_shorthand;
    let workout =
        read_shorthand("Warmup\n- 1m 50%\n\nMain 2x\n- 2m 100%\n- 1m 50%", "Test").unwrap();
    let mut samples = Vec::new();
    // Warmup, two efforts (the second skipped at 1:00) with rising heart rate, and the
    // last recovery not ridden.
    for (seconds, target, power, hr) in [
        (60, 100, 100, 110),
        (120, 200, 190, 150),
        (60, 100, 100, 130),
        (60, 200, 200, 160),
    ] {
        for _ in 0..seconds {
            let mut sample = RideSample::new(samples.len() as u32);
            sample.target_power = Some(target);
            sample.power_watts = Some(power);
            sample.heart_rate_bpm = Some(hr);
            sample.cadence_rpm = Some(90);
            samples.push(sample);
        }
    }
    let mut screen = screen();
    screen.summary = Some(RideSummary {
        started_at: None,
        timer_seconds: 300,
        elapsed_seconds: 300,
        distance_meters: 0.0,
        avg_power: Some(160),
        max_power: Some(200),
        normalized_power: Some(170),
        avg_heart_rate: None,
        max_heart_rate: None,
        avg_cadence: Some(90),
        calories: None,
        ftp_watts: Some(200),
        laps: 4,
    });
    screen.plan_review = Some(PlanReview::new(
        &workout,
        &samples,
        &[59, 179, 239, 299],
        200,
    ));
    let saved = SaveStatus::Saved("/rides/ride.fit".into());
    let texts = painted(&mut screen, &view(RidePhase::Ended), &saved);
    for needle in [
        "Planned and ridden",
        "3 of 5 steps done.",
        "Heart-rate drift, Main, 2m 100%: 150 to 160 bpm over 2 rounds (+10 bpm), 1% more beats per watt.",
        "Warmup",
        "Of target",
        "Back to Home",
    ] {
        assert_shows(&texts, needle);
    }
    // The rows further down scroll; their text:
    let steps = &screen.plan_review.as_ref().unwrap().debrief.steps;
    assert_eq!(steps[1].label, "Main, round 1 of 2");
    assert_eq!(steps[1].compliance_percent, Some(95.0));
    assert_eq!(ridden_text(&steps[3]), "1:00 of 2:00 (skipped)");
    assert_eq!(ridden_text(&steps[4]), "not ridden");
}

#[test]
fn the_live_chart_has_a_bar_for_each_step_the_ride_counts() {
    use crate::workouts::engine::WorkoutEngine;
    use crate::workouts::shorthand::read_shorthand;
    let workout =
        read_shorthand("Warmup\n- 1m 50%\n\nMain 3x\n- 2m 100%\n- 1m 50%", "Test").unwrap();
    let engine = WorkoutEngine::new(&workout, 200).unwrap();
    assert_eq!(
        segments(&workout, 200).len(),
        engine.progress().steps,
        "the marker finds each step's bar by its number"
    );
}

fn live_view(elapsed: u32, step: usize, step_elapsed: u32, watts: u16) -> RideView {
    let mut view = view(RidePhase::Riding);
    view.elapsed_seconds = elapsed;
    view.current.power_watts = Some(watts);
    let progress = view.workout.as_mut().unwrap();
    progress.step = step;
    progress.step_elapsed_seconds = step_elapsed;
    view
}

#[test]
fn the_live_chart_marks_where_the_rider_is_and_draws_power_behind() {
    use crate::workouts::shorthand::read_shorthand;
    let workout = read_shorthand("Ride\n- 1m 50%\n- 2m 100%\n- 1m 50%", "Test").unwrap();
    let mut live = LiveChart::new(&workout, 200);

    let at = live_view(70, 2, 10, 200);
    assert_eq!(live.position(at.workout.as_ref().unwrap()), 70.0);
    live.update(&at);
    // The same second again (another frame) adds nothing.
    live.update(&at);
    live.update(&live_view(71, 2, 11, 100));
    assert_eq!(live.runs(), &[vec![(70.0, 100.0), (71.0, 75.0)]]);

    // Skipping the rest of step 2 jumps ahead: the line breaks and its smoothing
    // starts again.
    live.update(&live_view(72, 3, 0, 100));
    assert_eq!(live.runs().len(), 2);
    assert_eq!(live.runs()[1], vec![(180.0, 50.0)]);

    // A finished workout puts the marker at the end and draws no more.
    let mut done = live_view(73, 3, 60, 100);
    done.workout.as_mut().unwrap().complete = true;
    assert_eq!(live.position(done.workout.as_ref().unwrap()), 240.0);
    live.update(&done);
    assert_eq!(live.runs()[1].len(), 1);
}

#[test]
fn a_waiting_ride_asks_the_rider_to_pedal_and_offers_start_now() {
    let mut waiting = view(RidePhase::Waiting);
    waiting.pedal_to_go_rpm = Some(70);
    waiting.hold = Some(TrainerHold::Resistance(10));
    waiting.messages.clear();
    let texts = painted(&mut screen(), &waiting, &SaveStatus::NotYet);
    for needle in [
        "START PEDALING: the clock starts at 70 rpm",
        "Waiting to start: a light load (10% resistance) to spin up against.",
        "Start now",
    ] {
        assert_shows(&texts, needle);
    }

    let mut paused = view(RidePhase::Paused);
    paused.pedal_to_go_rpm = Some(70);
    let texts = painted(&mut screen(), &paused, &SaveStatus::NotYet);
    assert_shows(&texts, "PAUSED: pedal at 70 rpm to carry on");
}

/// What one frame of the screen returns for `events`, after `before` frames that each
/// carry a single event (to move keyboard focus first).
fn actions_after(
    before: &[egui::Event],
    events: Vec<egui::Event>,
    view: &RideView,
) -> Vec<RideAction> {
    let ctx = egui::Context::default();
    crate::ui::theme::install(&ctx);
    let mut screen = screen();
    let rect = egui::Rect::from_min_size(egui::Pos2::ZERO, egui::vec2(1280.0, 800.0));
    let mut run = |events: Vec<egui::Event>| {
        let mut actions = Vec::new();
        let _ = ctx.run(
            egui::RawInput {
                screen_rect: Some(rect),
                events,
                ..Default::default()
            },
            |ctx| {
                egui::CentralPanel::default().show(ctx, |ui| {
                    actions = screen.show(ui, "Sweet spot", view, &SaveStatus::NotYet);
                });
            },
        );
        actions
    };
    run(Vec::new());
    for event in before {
        run(vec![event.clone()]);
    }
    run(events)
}

fn press(key: egui::Key) -> egui::Event {
    egui::Event::Key {
        key,
        physical_key: None,
        pressed: true,
        repeat: false,
        modifiers: egui::Modifiers::NONE,
    }
}

/// Space pauses; it mustn't also press whichever ride button has keyboard focus, such
/// as Skip step after Tab or an arrow key moved focus there.
#[test]
fn during_a_ride_only_the_key_map_acts_on_keys() {
    for (phase, expected) in [
        (RidePhase::Riding, Some(RideAction::Pause)),
        (RidePhase::Paused, Some(RideAction::Resume)),
        (RidePhase::Waiting, Some(RideAction::Resume)),
        (RidePhase::LinkLost, None),
    ] {
        let view = view(phase);
        for focus_key in [egui::Key::Tab, egui::Key::ArrowDown, egui::Key::ArrowRight] {
            for presses in 0..8 {
                let before = vec![press(focus_key); presses];
                for key in [egui::Key::Space, egui::Key::Enter] {
                    let actions = actions_after(&before, vec![press(key)], &view);
                    let wanted: Vec<RideAction> = if key == egui::Key::Space {
                        expected.into_iter().collect()
                    } else {
                        Vec::new()
                    };
                    assert_eq!(
                        actions, wanted,
                        "{phase:?}, {presses} x {focus_key:?}, then {key:?}"
                    );
                }
            }
        }
    }
}

/// What one frame of `screen` returns, with no keys pressed.
fn one_frame(screen: &mut RideScreen, view: &RideView) -> Vec<RideAction> {
    let ctx = egui::Context::default();
    crate::ui::theme::install(&ctx);
    let mut actions = Vec::new();
    let _ = ctx.run(
        egui::RawInput {
            screen_rect: Some(egui::Rect::from_min_size(
                egui::Pos2::ZERO,
                egui::vec2(1280.0, 800.0),
            )),
            ..Default::default()
        },
        |ctx| {
            egui::CentralPanel::default().show(ctx, |ui| {
                actions = screen.show(ui, "Sweet spot", view, &SaveStatus::NotYet);
            });
        },
    );
    actions
}

#[test]
fn a_controller_press_does_one_thing_that_suits_the_mode() {
    let mut screen = screen();
    let erg = view(RidePhase::Riding);
    let mut in_gears = view(RidePhase::Riding);
    in_gears.gears_mode = true;
    in_gears.gears = Some(gears());
    // BikeControl's "plus": Shift Up, Increase Difficulty and Select at once.
    let plus = vec![0x01, 0x30, 0x14];

    screen.press(plus.clone());
    assert_eq!(
        one_frame(&mut screen, &erg),
        vec![RideAction::ChangeIntensity(1)]
    );
    screen.press(plus);
    assert_eq!(one_frame(&mut screen, &in_gears), vec![RideAction::ShiftUp]);
    // Each press once, in order, and then nothing more.
    screen.press(vec![0x32]);
    screen.press(vec![0x38]);
    assert_eq!(
        one_frame(&mut screen, &erg),
        vec![RideAction::SkipStep, RideAction::SwitchMode]
    );
    assert_eq!(one_frame(&mut screen, &erg), vec![]);
}

#[test]
fn the_pause_button_only_pauses_and_resume_only_resumes() {
    let mut screen = screen();
    let riding = view(RidePhase::Riding);
    let mut paused = view(RidePhase::Paused);
    paused.hold = Some(TrainerHold::Power(50));
    let waiting = view(RidePhase::Waiting);

    for (ids, view, expected) in [
        (vec![0x33], &riding, vec![RideAction::Pause]),
        (vec![0x33], &paused, vec![]),
        (vec![0x34], &paused, vec![RideAction::Resume]),
        (vec![0x34], &waiting, vec![RideAction::Resume]),
        (vec![0x34], &riding, vec![]),
        // An unused button does nothing.
        (vec![0x14], &riding, vec![]),
    ] {
        screen.press(ids.clone());
        assert_eq!(one_frame(&mut screen, view), expected, "{ids:02x?}");
    }
}
