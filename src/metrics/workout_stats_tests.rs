use super::*;
use crate::metrics::smoothing::NormalizedPowerCalculator;
use crate::workouts::types::{Block, Power, PowerRange, Step, Target};

fn zones() -> ZoneBounds {
    ZoneBounds {
        tops: [55.0, 75.0, 90.0, 105.0, 120.0, 150.0],
        sweet_spot: (88.0, 94.0),
    }
}

fn pct(percent: f64) -> Target {
    Target::Steady(Power::PercentFtp(percent))
}

fn watts(watts: u16) -> Target {
    Target::Steady(Power::Watts(watts))
}

fn minutes(minutes: u32, target: Target) -> Step {
    Step::seconds(minutes * 60, target)
}

fn repeat(times: u32, steps: Vec<Step>) -> Block {
    Block {
        name: None,
        repeat: times,
        steps,
    }
}

fn stats(steps: Vec<Step>, ftp: u16) -> WorkoutStats {
    workout_stats(&Workout::from_steps("test", steps), ftp, &zones())
}

fn stats_of_blocks(blocks: Vec<Block>, ftp: u16) -> WorkoutStats {
    workout_stats(&Workout::new("test", blocks), ftp, &zones())
}

fn assert_close(actual: f64, expected: f64) {
    assert!(
        (actual - expected).abs() < 1e-6,
        "expected {expected}, got {actual}"
    );
}

#[test]
fn an_hour_at_ftp_is_100_tss() {
    let stats = stats(vec![minutes(60, pct(100.0))], 250);
    assert_eq!(stats.seconds, 3600);
    assert_eq!(stats.target_seconds, 3600);
    assert!(!stats.has_laps);
    assert_close(stats.normalized_watts.unwrap(), 250.0);
    assert_close(stats.intensity_factor.unwrap(), 1.0);
    assert_close(stats.tss, 100.0);
    assert_eq!(stats.zone_seconds, [0, 0, 0, 3600, 0, 0, 0]);
    assert_eq!(stats.tag, Some(Tag::Threshold));
}

#[test]
fn tss_grows_with_time_and_the_square_of_if() {
    // Two hours at 65%: 2 × 0.65² × 100.
    let stats = stats(vec![minutes(120, pct(65.0))], 200);
    assert_close(stats.intensity_factor.unwrap(), 0.65);
    assert_close(stats.tss, 84.5);
    assert_eq!(stats.zone_seconds[1], 7200);
    assert_eq!(stats.tag, Some(Tag::Endurance));
}

#[test]
fn percent_steps_scale_with_ftp_and_watt_steps_dont() {
    let at_200 = stats(vec![minutes(60, pct(90.0))], 200);
    let at_300 = stats(vec![minutes(60, pct(90.0))], 300);
    assert_close(at_200.normalized_watts.unwrap(), 180.0);
    assert_close(at_300.normalized_watts.unwrap(), 270.0);
    assert_close(at_200.tss, at_300.tss);

    // 250 W is FTP for one rider and 125% for another.
    let even = stats(vec![minutes(60, watts(250))], 250);
    let hard = stats(vec![minutes(60, watts(250))], 200);
    assert_close(even.tss, 100.0);
    assert_close(hard.normalized_watts.unwrap(), 250.0);
    assert_close(hard.intensity_factor.unwrap(), 1.25);
    assert_close(hard.tss, 156.25);
    assert_eq!(hard.zone_seconds[5], 3600);
    assert_eq!(hard.tag, Some(Tag::Anaerobic));
}

#[test]
fn a_band_counts_at_its_midpoint() {
    // 88-94% is held at 91%: above zone 3, inside the sweet spot.
    let stats = stats(
        vec![minutes(
            20,
            Target::Band(PowerRange::PercentFtp(88.0, 94.0)),
        )],
        200,
    );
    assert_close(stats.normalized_watts.unwrap(), 182.0);
    assert_eq!(stats.zone_seconds[3], 1200);
    assert_eq!(stats.tag, Some(Tag::SweetSpot));
}

#[test]
fn a_ramp_is_sampled_mid_second() {
    // 50% to 100% over ten minutes: 50% + 50% × (i + 0.5) / 600 at second i.
    let stats = stats(
        vec![minutes(
            10,
            Target::Ramp(PowerRange::PercentFtp(50.0, 100.0)),
        )],
        200,
    );
    // ≤ 55% for the first 60 seconds, ≤ 75% to 300, ≤ 90% to 480, then zone 4.
    assert_eq!(stats.zone_seconds, [60, 240, 180, 120, 0, 0, 0]);
    // A rising profile's NP is above its 150 W average and below its 200 W top.
    let np = stats.normalized_watts.unwrap();
    assert!(np > 150.0 && np < 200.0, "{np}");

    // Down is the same profile reversed.
    let down = workout_stats(
        &Workout::from_steps(
            "down",
            vec![minutes(
                10,
                Target::Ramp(PowerRange::PercentFtp(100.0, 50.0)),
            )],
        ),
        200,
        &zones(),
    );
    assert_eq!(down.zone_seconds, stats.zone_seconds);
    assert_close(down.normalized_watts.unwrap(), np);
}

#[test]
fn np_smooths_over_30_seconds() {
    // One second at 1000 W in a minute at 100 W. Thirty of the 31 rolling averages hold
    // it, at 130 W; the last doesn't.
    let stats = stats(
        vec![
            Step::seconds(29, watts(100)),
            Step::seconds(1, watts(1000)),
            Step::seconds(30, watts(100)),
        ],
        200,
    );
    let expected = ((30.0 * 130f64.powi(4) + 100f64.powi(4)) / 31.0).powf(0.25);
    assert_close(stats.normalized_watts.unwrap(), expected);
}

#[test]
fn np_agrees_with_the_ride_recorder() {
    let steps = vec![
        Step::seconds(300, watts(120)),
        Step::seconds(45, watts(310)),
        Step::seconds(15, watts(90)),
        Step::seconds(240, watts(240)),
        Step::seconds(7, watts(600)),
        Step::seconds(180, watts(150)),
    ];
    let ours = stats(steps.clone(), 250).normalized_watts.unwrap();
    let mut recorder = NormalizedPowerCalculator::new();
    let mut theirs = None;
    for step in &steps {
        let Length::Seconds(length) = step.length else {
            unreachable!()
        };
        let Target::Steady(Power::Watts(watts)) = step.target else {
            unreachable!()
        };
        for _ in 0..length {
            theirs = recorder.add(watts);
        }
    }
    // The recorder rounds to whole watts.
    let theirs = f64::from(theirs.unwrap());
    assert!((ours - theirs).abs() <= 1.0, "{ours} vs {theirs}");
}

#[test]
fn under_30_seconds_np_is_the_average() {
    let stats = stats(
        vec![Step::seconds(10, watts(100)), Step::seconds(10, watts(300))],
        200,
    );
    assert_close(stats.normalized_watts.unwrap(), 200.0);
}

#[test]
fn free_ride_counts_in_time_but_not_in_stress() {
    let stats = stats(
        vec![minutes(10, Target::FreeRide), minutes(60, pct(100.0))],
        200,
    );
    assert_eq!(stats.seconds, 4200);
    assert_eq!(stats.target_seconds, 3600);
    assert_close(stats.normalized_watts.unwrap(), 200.0);
    assert_close(stats.tss, 100.0);
    assert_eq!(stats.zone_seconds.iter().sum::<u32>(), 3600);
}

#[test]
fn lap_steps_are_left_out_and_noted() {
    let stats = stats(vec![minutes(30, pct(60.0)), Step::lap(pct(100.0))], 200);
    assert!(stats.has_laps);
    assert_eq!(stats.seconds, 1800);
    assert_eq!(stats.target_seconds, 1800);
    assert_close(stats.normalized_watts.unwrap(), 120.0);
    assert_eq!(stats.tag, Some(Tag::Endurance));
}

#[test]
fn nothing_to_hold_has_no_numbers() {
    let stats = stats(vec![minutes(20, Target::FreeRide)], 200);
    assert_eq!(stats.seconds, 1200);
    assert_eq!(stats.target_seconds, 0);
    assert_eq!(stats.normalized_watts, None);
    assert_eq!(stats.intensity_factor, None);
    assert_eq!(stats.tss, 0.0);
    assert_eq!(stats.zone_seconds, [0; 7]);
    assert_eq!(stats.tag, None);

    let laps_only = stats_of_blocks(vec![Block::once(None, vec![Step::lap(pct(50.0))])], 200);
    assert!(laps_only.has_laps);
    assert_eq!(laps_only.seconds, 0);
    assert_eq!(laps_only.tag, None);
}

#[test]
fn repeats_are_counted_each_time() {
    let stats = stats_of_blocks(
        vec![
            Block::once(None, vec![minutes(10, pct(50.0))]),
            repeat(3, vec![minutes(15, pct(90.0)), minutes(5, pct(50.0))]),
            Block::once(None, vec![minutes(10, pct(50.0))]),
        ],
        200,
    );
    assert_eq!(stats.seconds, 80 * 60);
    assert_eq!(stats.zone_seconds, [35 * 60, 0, 45 * 60, 0, 0, 0, 0]);
    assert_eq!(stats.tag, Some(Tag::SweetSpot));
}

#[test]
fn zones_and_tags_at_their_edges() {
    let zones = zones();
    let zone = |percent: f64| {
        let stats = workout_stats(
            &Workout::from_steps("edge", vec![Step::seconds(1, pct(percent))]),
            100,
            &zones,
        );
        stats.zone_seconds.iter().position(|&s| s == 1).unwrap() + 1
    };
    assert_eq!(zone(55.0), 1);
    assert_eq!(zone(56.0), 2);
    assert_eq!(zone(75.0), 2);
    assert_eq!(zone(76.0), 3);
    assert_eq!(zone(90.0), 3);
    assert_eq!(zone(91.0), 4);
    assert_eq!(zone(105.0), 4);
    assert_eq!(zone(106.0), 5);
    assert_eq!(zone(120.0), 5);
    assert_eq!(zone(121.0), 6);
    assert_eq!(zone(150.0), 6);
    assert_eq!(zone(151.0), 7);

    // An edge that isn't exact in watts: 55% of 213 W is 117.15 W.
    let odd_ftp = workout_stats(
        &Workout::from_steps("edge", vec![Step::seconds(1, pct(55.0))]),
        213,
        &zones,
    );
    assert_eq!(odd_ftp.zone_seconds[0], 1);
    for ftp in 100..400 {
        for percent in [55.0, 75.0, 90.0, 105.0, 120.0, 150.0] {
            let at_edge = workout_stats(
                &Workout::from_steps("edge", vec![Step::seconds(1, pct(percent))]),
                ftp,
                &zones,
            );
            let below = zones.tops.iter().position(|&top| top == percent).unwrap();
            assert_eq!(at_edge.zone_seconds[below], 1, "{percent}% of {ftp} W");
        }
    }

    let tag = |percent: f64| Tag::of(percent, &zones);
    assert_eq!(tag(55.0), Tag::Recovery);
    assert_eq!(tag(55.5), Tag::Endurance);
    assert_eq!(tag(75.0), Tag::Endurance);
    assert_eq!(tag(75.5), Tag::Tempo);
    assert_eq!(tag(87.9), Tag::Tempo);
    assert_eq!(tag(88.0), Tag::SweetSpot);
    assert_eq!(tag(94.0), Tag::SweetSpot);
    assert_eq!(tag(94.5), Tag::Threshold);
    assert_eq!(tag(105.0), Tag::Threshold);
    assert_eq!(tag(105.5), Tag::Vo2);
    assert_eq!(tag(120.0), Tag::Vo2);
    assert_eq!(tag(120.5), Tag::Anaerobic);
}

#[test]
fn zone_edges_come_from_the_settings() {
    let wide = ZoneBounds {
        tops: [60.0, 80.0, 95.0, 110.0, 130.0, 160.0],
        sweet_spot: (85.0, 92.0),
    };
    let stats = workout_stats(
        &Workout::from_steps(
            "custom",
            vec![minutes(20, pct(58.0)), minutes(20, pct(84.0))],
        ),
        200,
        &wide,
    );
    assert_eq!(stats.zone_seconds, [1200, 0, 1200, 0, 0, 0, 0]);
    // 84% is tempo here: below this sweet spot.
    assert_eq!(stats.tag, Some(Tag::Tempo));
}

#[test]
fn each_kind_of_workout_gets_its_tag() {
    let tag = |blocks: Vec<Block>| stats_of_blocks(blocks, 200).tag;
    let once = |steps: Vec<Step>| Block::once(None, steps);

    assert_eq!(
        tag(vec![once(vec![minutes(30, pct(50.0))])]),
        Some(Tag::Recovery)
    );
    assert_eq!(
        tag(vec![once(vec![minutes(90, pct(68.0))])]),
        Some(Tag::Endurance)
    );
    assert_eq!(
        tag(vec![once(vec![minutes(60, pct(82.0))])]),
        Some(Tag::Tempo)
    );
    assert_eq!(
        tag(vec![
            once(vec![minutes(10, pct(55.0))]),
            repeat(2, vec![minutes(20, pct(100.0)), minutes(5, pct(50.0))]),
        ]),
        Some(Tag::Threshold)
    );
    assert_eq!(
        tag(vec![
            once(vec![minutes(10, pct(60.0))]),
            repeat(5, vec![minutes(3, pct(115.0)), minutes(3, pct(50.0))]),
            once(vec![minutes(10, pct(50.0))]),
        ]),
        Some(Tag::Vo2)
    );
    assert_eq!(
        tag(vec![repeat(
            10,
            vec![Step::seconds(30, pct(150.0)), Step::seconds(30, pct(50.0))]
        )]),
        Some(Tag::Anaerobic)
    );
}

#[test]
fn a_few_short_efforts_dont_change_an_endurance_ride() {
    // Two hours at 65% with six 10-second sprints: the sprints are 7% of the stress.
    let stats = stats_of_blocks(
        vec![
            Block::once(None, vec![minutes(60, pct(65.0))]),
            repeat(
                6,
                vec![Step::seconds(10, pct(200.0)), Step::seconds(590, pct(65.0))],
            ),
        ],
        200,
    );
    assert_eq!(stats.zone_seconds[6], 60);
    assert_eq!(stats.tag, Some(Tag::Endurance));

    // The same sprints in a 20-minute spin are most of its stress.
    let short = stats_of_blocks(
        vec![repeat(
            2,
            vec![Step::seconds(10, pct(200.0)), Step::seconds(590, pct(50.0))],
        )],
        200,
    );
    // 20 × 4 = 80 against 1180 × 0.25 = 295: 21%, still under the 25% line.
    assert_eq!(short.tag, Some(Tag::Recovery));
    let shorter = stats_of_blocks(
        vec![repeat(
            2,
            vec![Step::seconds(10, pct(200.0)), Step::seconds(290, pct(50.0))],
        )],
        200,
    );
    // 80 against 580 × 0.25 = 145: 36%.
    assert_eq!(shorter.tag, Some(Tag::Anaerobic));
}

#[test]
fn a_tie_goes_to_the_harder_tag() {
    // 225 s at 100% and 100 s at 150% are both 225 of stress.
    let hard = stats(
        vec![
            Step::seconds(225, pct(100.0)),
            Step::seconds(100, pct(150.0)),
        ],
        200,
    );
    assert_eq!(hard.tag, Some(Tag::Anaerobic));
    // Recovery against endurance: 100 s at 50% and 64 s at 62.5% are both 25.
    let easy = stats(
        vec![Step::seconds(100, pct(50.0)), Step::seconds(64, pct(62.5))],
        200,
    );
    assert_eq!(easy.tag, Some(Tag::Endurance));
}
