use super::*;

fn stats(minutes: u32, tss: f64, intensity_factor: Option<f64>, tag: Option<Tag>) -> WorkoutStats {
    WorkoutStats {
        seconds: minutes * 60,
        target_seconds: minutes * 60,
        has_laps: false,
        normalized_watts: intensity_factor.map(|f| f * 200.0),
        intensity_factor,
        tss,
        zone_seconds: [0; 7],
        tag,
    }
}

struct Library {
    names: Vec<(&'static str, &'static str)>,
    stats: Vec<Option<WorkoutStats>>,
}

impl Library {
    fn rows(&self) -> Vec<Row<'_>> {
        self.names
            .iter()
            .zip(&self.stats)
            .map(|(&(name, path), stats)| Row {
                name,
                path,
                stats: stats.as_ref(),
            })
            .collect()
    }

    fn find(&self, query: &Query) -> Vec<&'static str> {
        search(&self.rows(), query)
            .into_iter()
            .map(|i| self.names[i].0)
            .collect()
    }
}

fn library() -> Library {
    Library {
        names: vec![
            ("Spin", "easy/Spin.txt"),
            ("Base Miles", "easy/Base Miles.txt"),
            ("Sweet Spot 3x15", "tr/Sweet Spot 3x15.txt"),
            ("over-unders", "tr/Over-unders.txt"),
            ("VO2 5x3", "fascat/VO2 5x3.txt"),
            ("broken.txt", "broken.txt"),
            ("Free ride", "Free ride.txt"),
        ],
        stats: vec![
            Some(stats(30, 14.6, Some(0.54), Some(Tag::Recovery))),
            Some(stats(120, 84.5, Some(0.65), Some(Tag::Endurance))),
            Some(stats(80, 79.5, Some(0.773), Some(Tag::SweetSpot))),
            Some(stats(60, 79.4, Some(0.89), Some(Tag::Threshold))),
            Some(stats(60, 69.0, Some(0.83), Some(Tag::Vo2))),
            None,
            Some(stats(45, 0.0, None, None)),
        ],
    }
}

#[test]
fn with_no_filter_everything_shows_by_name() {
    assert_eq!(
        library().find(&Query::default()),
        [
            "Base Miles",
            "broken.txt",
            "Free ride",
            "over-unders",
            "Spin",
            "Sweet Spot 3x15",
            "VO2 5x3"
        ]
    );
}

#[test]
fn text_matches_the_name_or_the_path_in_any_case() {
    let library = library();
    let query = |text: &str| Query {
        text: text.to_string(),
        ..Query::default()
    };
    assert_eq!(library.find(&query("SWEET")), ["Sweet Spot 3x15"]);
    assert_eq!(
        library.find(&query(" tr/ ")),
        ["over-unders", "Sweet Spot 3x15"]
    );
    assert_eq!(library.find(&query("fascat")), ["VO2 5x3"]);
    assert!(library.find(&query("zwift")).is_empty());
}

#[test]
fn ranges_include_their_ends() {
    let library = library();
    let minutes = Query {
        minutes: Bounds {
            min: Some(60.0),
            max: Some(80.0),
        },
        ..Query::default()
    };
    assert_eq!(
        library.find(&minutes),
        ["over-unders", "Sweet Spot 3x15", "VO2 5x3"]
    );

    let short = Query {
        minutes: Bounds {
            min: None,
            max: Some(45.0),
        },
        ..Query::default()
    };
    assert_eq!(library.find(&short), ["Free ride", "Spin"]);
}

#[test]
fn tss_and_if_compare_as_shown() {
    let library = library();
    // 79.5 shows as 80 and 79.4 as 79.
    let tss = Query {
        tss: Bounds {
            min: Some(80.0),
            max: None,
        },
        ..Query::default()
    };
    assert_eq!(library.find(&tss), ["Base Miles", "Sweet Spot 3x15"]);

    // 0.773 shows as 0.77.
    let intensity = Query {
        intensity_factor: Bounds {
            min: Some(0.65),
            max: Some(0.77),
        },
        ..Query::default()
    };
    assert_eq!(library.find(&intensity), ["Base Miles", "Sweet Spot 3x15"]);
}

#[test]
fn a_workout_without_numbers_is_left_out_by_number_filters_only() {
    let library = library();
    let any_minutes = Query {
        minutes: Bounds {
            min: Some(0.0),
            max: None,
        },
        ..Query::default()
    };
    let found = library.find(&any_minutes);
    assert!(!found.contains(&"broken.txt"));
    assert!(found.contains(&"Free ride"));

    // Free ride has a TSS of 0 but no IF.
    let any_if = Query {
        intensity_factor: Bounds {
            min: Some(0.0),
            max: None,
        },
        ..Query::default()
    };
    assert!(!library.find(&any_if).contains(&"Free ride"));
    let no_tss = Query {
        tss: Bounds {
            min: None,
            max: Some(0.0),
        },
        ..Query::default()
    };
    assert_eq!(library.find(&no_tss), ["Free ride"]);
}

#[test]
fn tag_and_other_filters_combine() {
    let library = library();
    let threshold = Query {
        tag: Some(Tag::Threshold),
        ..Query::default()
    };
    assert_eq!(library.find(&threshold), ["over-unders"]);
    let both = Query {
        text: "tr/".to_string(),
        tss: Bounds {
            min: Some(80.0),
            max: None,
        },
        ..Query::default()
    };
    assert_eq!(library.find(&both), ["Sweet Spot 3x15"]);
    assert!(library
        .find(&Query {
            tag: Some(Tag::Anaerobic),
            ..Query::default()
        })
        .is_empty());
}

#[test]
fn each_column_sorts_both_ways_with_blanks_last() {
    let library = library();
    let sorted = |sort: Column, descending: bool| {
        library.find(&Query {
            sort,
            descending,
            ..Query::default()
        })
    };
    assert_eq!(
        sorted(Column::Duration, false),
        [
            "Spin",
            "Free ride",
            "over-unders",
            "VO2 5x3",
            "Sweet Spot 3x15",
            "Base Miles",
            "broken.txt"
        ]
    );
    assert_eq!(
        sorted(Column::Duration, true),
        [
            "Base Miles",
            "Sweet Spot 3x15",
            "over-unders",
            "VO2 5x3",
            "Free ride",
            "Spin",
            "broken.txt"
        ]
    );
    assert_eq!(
        sorted(Column::Tss, true)[..3],
        ["Base Miles", "Sweet Spot 3x15", "over-unders"]
    );
    assert_eq!(
        sorted(Column::IntensityFactor, false),
        [
            "Spin",
            "Base Miles",
            "Sweet Spot 3x15",
            "VO2 5x3",
            "over-unders",
            "broken.txt",
            "Free ride"
        ]
    );
    assert_eq!(sorted(Column::NormalizedPower, true)[0], "over-unders");
    assert_eq!(
        sorted(Column::Tag, true),
        [
            "VO2 5x3",
            "over-unders",
            "Sweet Spot 3x15",
            "Base Miles",
            "Spin",
            "broken.txt",
            "Free ride"
        ]
    );
    assert_eq!(sorted(Column::Name, true)[0], "VO2 5x3");
}

#[test]
fn a_header_click_sorts_then_turns_the_order_round() {
    let mut query = Query::default();
    query.sort_by(Column::Name);
    assert_eq!((query.sort, query.descending), (Column::Name, true));
    query.sort_by(Column::Tss);
    assert_eq!((query.sort, query.descending), (Column::Tss, false));
    query.sort_by(Column::Tss);
    assert_eq!((query.sort, query.descending), (Column::Tss, true));
}

#[test]
fn filter_boxes_read_numbers_or_nothing() {
    assert_eq!(parse_bound(""), Ok(None));
    assert_eq!(parse_bound("  "), Ok(None));
    assert_eq!(parse_bound(" 60 "), Ok(Some(60.0)));
    assert_eq!(parse_bound("0.85"), Ok(Some(0.85)));
    assert!(parse_bound("1h")
        .unwrap_err()
        .contains("\"1h\" isn't a number"));
    assert!(parse_bound("-5").is_err());
    assert!(parse_bound("NaN").is_err());
    assert!(parse_bound("inf").is_err());
}

#[test]
fn the_folders_are_listed_once_with_no_folder_first() {
    assert_eq!(
        folders(&library().rows()),
        ["", "easy", "fascat", "tr"].map(String::from)
    );
    assert_eq!(top_folder("tr/build/Over-unders.txt"), "tr");
    assert_eq!(top_folder("Free ride.txt"), "");
}

#[test]
fn a_folder_filter_shows_only_that_folder_with_its_subfolders() {
    let lib = Library {
        names: vec![
            ("Spin", "TR/Spin.txt"),
            ("Deep", "tr/Base/Deep.txt"),
            ("Loose", "Loose.txt"),
            ("Other", "trainer/Other.txt"),
        ],
        stats: vec![None, None, None, None],
    };
    let only = |folder: &str| Query {
        folder: Some(folder.to_string()),
        ..Query::default()
    };
    assert_eq!(lib.find(&only("tr")), ["Deep", "Spin"]);
    assert_eq!(lib.find(&only("")), ["Loose"]);
    assert_eq!(lib.find(&Query::default()).len(), 4);
    let mut both = only("tr");
    both.text = "dee".to_string();
    assert_eq!(lib.find(&both), ["Deep"]);
}
