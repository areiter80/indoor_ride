use super::*;
use crate::metrics::workout_stats::Tag;
use crate::storage::settings::Settings;
use crate::workouts::course::read_course;
use crate::workouts::fit_workout::tests::{power, timed, workout_file};
use crate::workouts::types::{Power, Target};

const LIMITS: StepLimits = StepLimits {
    ftp_watts: 200,
    steady_max_watts: 300,
    ceiling_watts: 800,
    long_step_seconds: 60,
};

fn zones() -> ZoneBounds {
    Settings::default().zones.bounds()
}

const ENDURANCE: &str = include_str!("../../tests/fixtures/workouts/endurance.mrc");

const WATTS_ERG: &str = "[COURSE HEADER]
MINUTES WATTS
[END COURSE HEADER]
[COURSE DATA]
0\t100
10\t100
[END COURSE DATA]
";

/// A data folder in `data/`, beside a `src/` folder for files to import.
fn data_folder() -> (tempfile::TempDir, DataFolder, PathBuf) {
    let dir = tempfile::tempdir().unwrap();
    let (folder, _) = DataFolder::open(&dir.path().join("data"), Settings::default).unwrap();
    let src = dir.path().join("src");
    fs::create_dir_all(&src).unwrap();
    (dir, folder, src)
}

fn write(path: &Path, contents: impl AsRef<[u8]>) {
    fs::create_dir_all(path.parent().unwrap()).unwrap();
    fs::write(path, contents).unwrap();
}

/// Every file under `dir`, relative and sorted.
fn files_in(dir: &Path) -> Vec<String> {
    let mut found = Vec::new();
    let mut pending = vec![dir.to_path_buf()];
    while let Some(next) = pending.pop() {
        for entry in fs::read_dir(next).unwrap() {
            let path = entry.unwrap().path();
            if path.is_dir() {
                pending.push(path);
            } else {
                found.push(relative_to(&path, dir));
            }
        }
    }
    found.sort();
    found
}

fn import(folder: &DataFolder, chosen: &[PathBuf], ftp: Option<u16>) -> ImportReport {
    let mut report = ImportReport::default();
    let files = plan_import(folder, chosen, &mut report);
    import_files(folder, files, ftp, LIMITS, &mut report, |_| {});
    report
}

fn saved(report: &ImportReport) -> Vec<(&str, &str)> {
    report
        .imported
        .iter()
        .map(|i| (i.file.as_str(), i.saved_as.as_str()))
        .collect()
}

fn failed(report: &ImportReport) -> Vec<(&str, &str)> {
    report
        .failed
        .iter()
        .map(|f| (f.file.as_str(), f.error.as_str()))
        .collect()
}

#[test]
fn the_library_is_the_shorthand_files_with_other_formats_listed_as_not_imported() {
    let (_dir, folder, _) = data_folder();
    let workouts = folder.workouts_dir();
    write(&workouts.join("easy.txt"), "# Easy spin\n- 10m 50%\n");
    write(&workouts.join("broken.txt"), "- 10m 50%\n- ten minutes\n");
    write(&workouts.join("vo2.txt"), "- 3m 160%\n");
    write(&workouts.join("sprints.txt"), "- 30s 200%\n- 5m 50%\n");
    write(&workouts.join("tr/endurance.mrc"), ENDURANCE);
    write(&workouts.join("originals/old.mrc"), ENDURANCE);

    let library = load_library(&folder, LIMITS, &zones()).unwrap();

    let names: Vec<&str> = library
        .workouts
        .iter()
        .map(|w| w.relative.as_str())
        .collect();
    assert_eq!(names, ["broken.txt", "easy.txt", "sprints.txt", "vo2.txt"]);
    let [broken, easy, sprints, vo2] = &library.workouts[..] else {
        unreachable!()
    };
    assert!(broken.workout.as_ref().unwrap_err().starts_with("line 2: "));
    let easy_workout = easy.workout.as_ref().unwrap();
    assert_eq!(easy_workout.name, "easy");
    assert_eq!(easy_workout.description, ["Easy spin"]);
    assert!(easy.high_steps.is_empty());
    // Ten minutes at 50% of 200 W.
    let easy_stats = easy.stats.as_ref().unwrap();
    assert_eq!(easy_stats.seconds, 600);
    assert_eq!(easy_stats.normalized_watts, Some(100.0));
    assert_eq!(easy_stats.tag, Some(Tag::Recovery));
    assert_eq!(broken.stats, None);
    assert_eq!(vo2.stats, None);
    assert_eq!(sprints.high_steps.len(), 1);
    assert_eq!(sprints.high_steps[0].peak_watts, 400);
    assert!(
        vo2.workout
            .as_ref()
            .unwrap_err()
            .starts_with("step 1: it asks for 320 W"),
        "{:?}",
        vo2.workout
    );
    let not_imported: Vec<&str> = library
        .not_imported
        .iter()
        .map(|f| f.relative.as_str())
        .collect();
    assert_eq!(not_imported, ["tr/endurance.mrc"]);
}

#[test]
fn importing_writes_shorthand_keeps_the_original_and_never_overwrites() {
    let (_dir, folder, src) = data_folder();
    let source = src.join("endurance.mrc");
    write(&source, ENDURANCE);

    let report = import(&folder, std::slice::from_ref(&source), None);

    assert_eq!(saved(&report), [("endurance.mrc", "endurance.txt")]);
    assert!(report.imported[0].notes[0].contains("coaching texts"));
    assert_eq!(
        files_in(&folder.workouts_dir()),
        ["endurance.txt", "originals/endurance.mrc"]
    );
    assert_eq!(
        fs::read_to_string(folder.originals_dir().join("endurance.mrc")).unwrap(),
        ENDURANCE
    );
    let library = load_library(&folder, LIMITS, &zones()).unwrap();
    assert_eq!(
        library.workouts[0].workout.as_ref().unwrap(),
        &read_course(ENDURANCE, "endurance", None).unwrap().workout
    );

    // The same file again changes nothing.
    let report = import(&folder, std::slice::from_ref(&source), None);
    assert_eq!(report.unchanged, ["endurance.mrc"]);
    assert!(report.imported.is_empty());
    assert_eq!(files_in(&folder.workouts_dir()).len(), 2);

    // A different file of the same name gets a number, beside the first.
    write(
        &source,
        ENDURANCE
            .replace("\t65\n", "\t70\n")
            .replace("   65", "   70"),
    );
    let report = import(&folder, std::slice::from_ref(&source), None);
    assert_eq!(saved(&report), [("endurance.mrc", "endurance (2).txt")]);
    assert_eq!(
        files_in(&folder.workouts_dir()),
        [
            "endurance (2).txt",
            "endurance.txt",
            "originals/endurance (2).mrc",
            "originals/endurance.mrc"
        ]
    );
}

#[test]
fn a_folder_is_imported_with_its_subfolders_and_watts_wait_for_an_ftp() {
    let (_dir, folder, src) = data_folder();
    let tr = src.join("TR");
    write(&tr.join("a.mrc"), ENDURANCE);
    write(&tr.join("sub/b.erg"), WATTS_ERG);
    write(&tr.join("sub/d.txt"), "- 5m 60%\n");
    write(&tr.join("readme.pdf"), "x");
    write(&tr.join("c.zwo"), "<workout_file/>");
    write(&tr.join(".DS_Store"), "x");

    let report = import(&folder, std::slice::from_ref(&tr), None);

    assert_eq!(
        saved(&report),
        [("TR/a.mrc", "TR/a.txt"), ("TR/sub/d.txt", "TR/sub/d.txt")]
    );
    assert_eq!(report.failed.len(), 1);
    assert_eq!(report.failed[0].file, "TR/c.zwo");
    assert!(report.failed[0]
        .error
        .contains(".zwo files aren't supported"));
    assert_eq!(report.ignored, 1, "readme.pdf; hidden files aren't counted");
    let waiting: Vec<&str> = report
        .needs_ftp
        .iter()
        .map(|f| f.shown_as.as_str())
        .collect();
    assert_eq!(waiting, ["TR/sub/b.erg"]);

    let mut again = ImportReport::default();
    import_files(
        &folder,
        report.needs_ftp,
        Some(250),
        LIMITS,
        &mut again,
        |_| {},
    );
    assert_eq!(saved(&again), [("TR/sub/b.erg", "TR/sub/b.txt")]);
    assert_eq!(
        files_in(&folder.workouts_dir()),
        [
            "TR/a.txt",
            "TR/sub/b.txt",
            "TR/sub/d.txt",
            "originals/TR/a.mrc",
            "originals/TR/sub/b.erg"
        ]
    );
    let text = fs::read_to_string(folder.workouts_dir().join("TR/sub/b.txt")).unwrap();
    assert_eq!(text, "- 10m 40%\n", "100 W of an FTP of 250 W");
}

#[test]
fn files_put_in_workouts_are_imported_where_they_are_and_their_originals_move() {
    let (_dir, folder, _) = data_folder();
    let workouts = folder.workouts_dir();
    write(&workouts.join("tr/endurance.mrc"), ENDURANCE);
    let fit = workout_file(Some("Over-unders"), &[timed(60_000, &[power(95, 105)])]);
    write(&workouts.join("x.fit"), &fit);
    write(&workouts.join("garmin/raw/r.mrc"), ENDURANCE);
    write(&workouts.join("originals/o.mrc"), ENDURANCE);
    write(&workouts.join("easy.txt"), "- 10m 50%\n");

    let report = import(&folder, std::slice::from_ref(&workouts), None);

    assert_eq!(
        saved(&report),
        [
            ("tr/endurance.mrc", "tr/endurance.txt"),
            ("x.fit", "Over-unders.txt")
        ]
    );
    assert!(report.failed.is_empty() && report.unchanged.is_empty());
    let after = [
        "Over-unders.txt",
        "easy.txt",
        "garmin/raw/r.mrc",
        "originals/o.mrc",
        "originals/tr/endurance.mrc",
        "originals/x.fit",
        "tr/endurance.txt",
    ];
    assert_eq!(files_in(&workouts), after);
    let library = load_library(&folder, LIMITS, &zones()).unwrap();
    assert!(library.not_imported.is_empty());
    let over_unders = library
        .workouts
        .iter()
        .find(|w| w.relative == "Over-unders.txt")
        .and_then(|w| w.workout.as_ref().ok())
        .unwrap();
    assert_eq!(over_unders.name, "Over-unders");
    assert_eq!(
        over_unders.steps().next().unwrap().target,
        Target::Band(crate::workouts::types::PowerRange::PercentFtp(95.0, 105.0))
    );

    // The same file dropped in again: already kept, so the loose copy goes.
    let again = workouts.join("tr/endurance.mrc");
    write(&again, ENDURANCE);
    let report = import(&folder, &[again], None);
    assert_eq!(report.unchanged, ["tr/endurance.mrc"]);
    assert_eq!(files_in(&workouts), after);
}

#[test]
fn what_cant_be_imported_says_why_and_nothing_is_written() {
    let (dir, folder, src) = data_folder();
    write(
        &src.join("broken.mrc"),
        "[COURSE HEADER]\nMINUTES PERCENT\n[END COURSE HEADER]\n[COURSE DATA]\n0\t50\n\
         soon\t50\n[END COURSE DATA]\n",
    );
    write(&src.join("long.txt"), "- 5m 200%\n");
    write(&src.join("notes.pdf"), "x");
    write(&src.join("ride.fit"), "not a FIT file at all");
    let chosen = [
        src.join("broken.mrc"),
        src.join("long.txt"),
        src.join("notes.pdf"),
        src.join("ride.fit"),
        src.join("missing.mrc"),
        dir.path().join("data"),
    ];

    let report = import(&folder, &chosen, None);

    assert!(report.imported.is_empty());
    let failed = failed(&report);
    let expected = [
        ("data", "it holds the workout library itself"),
        ("broken.mrc", "line 6: "),
        ("long.txt", "step 1: it asks for 400 W"),
        ("missing.mrc", "Could not read"),
        ("notes.pdf", "it isn't a workout file"),
        ("ride.fit", "the file isn't a FIT file"),
    ];
    assert_eq!(failed.len(), expected.len(), "{failed:?}");
    for ((file, error), (expected_file, start)) in failed.iter().zip(expected) {
        assert_eq!(*file, expected_file);
        assert!(error.starts_with(start), "{file}: {error}");
    }
    assert!(files_in(&folder.workouts_dir()).is_empty());
}

#[test]
fn a_windows_1252_file_is_saved_as_utf8_with_a_note() {
    let (_dir, folder, src) = data_folder();
    let mut mrc = b"[COURSE HEADER]\nDESCRIPTION = Don\x92t stop\nMINUTES PERCENT\n\
        [END COURSE HEADER]\n[COURSE DATA]\n0\t50\n10\t50\n[END COURSE DATA]\n"
        .to_vec();
    let source = src.join("smart quotes.mrc");
    write(&source, &mrc);

    let report = import(&folder, &[source], None);

    assert_eq!(saved(&report), [("smart quotes.mrc", "smart quotes.txt")]);
    assert!(report.imported[0].notes[0].contains("Windows-1252"));
    let text = fs::read_to_string(folder.workouts_dir().join("smart quotes.txt")).unwrap();
    assert_eq!(text, "# Don\u{2019}t stop\n\n- 10m 50%\n");
    mrc.clear();
}

#[test]
fn an_import_task_runs_on_its_own_thread_and_reports_when_done() {
    let (_dir, folder, src) = data_folder();
    write(&src.join("a.mrc"), ENDURANCE);
    write(&src.join("b.txt"), "- 1m 50%\n");

    let mut task =
        ImportTask::start(folder.clone(), ImportJob::Chosen(vec![src]), None, LIMITS).unwrap();
    let report = (0..1000)
        .find_map(|_| {
            std::thread::sleep(std::time::Duration::from_millis(10));
            task.take_report()
        })
        .expect("the import finishes");

    assert_eq!(report.imported.len(), 2);
    assert_eq!(task.progress(), (2, 2));
    assert!(task.take_report().is_none(), "the report is taken once");
}

#[test]
fn watts_steps_from_a_fit_file_stay_watts() {
    let (_dir, folder, src) = data_folder();
    let fit = workout_file(None, &[timed(120_000, &[power(1_150, 1_150)])]);
    write(&src.join("150 W.fit"), &fit);

    let report = import(&folder, &[src.join("150 W.fit")], None);

    assert_eq!(saved(&report), [("150 W.fit", "150 W.txt")]);
    let library = load_library(&folder, LIMITS, &zones()).unwrap();
    let workout = library.workouts[0].workout.as_ref().unwrap();
    assert_eq!(
        workout.steps().next().unwrap().target,
        Target::Steady(Power::Watts(150))
    );
}

#[test]
fn an_export_is_written_where_chosen_under_a_safe_name() {
    let (dir, _, _) = data_folder();
    assert_eq!(
        export_file_name("Over/unders: 3x", "mrc"),
        "Over-unders- 3x.mrc"
    );
    assert_eq!(export_file_name(" . ", "mrc"), "Workout.mrc");
    let path = dir.path().join("out.mrc");
    export_workout(&path, "text").unwrap();
    assert_eq!(fs::read_to_string(&path).unwrap(), "text");
}

#[test]
fn the_example_workouts_import() {
    let (_dir, folder, _) = data_folder();
    let examples = Path::new(env!("CARGO_MANIFEST_DIR")).join("examples/workouts");

    let report = import(&folder, &[examples], None);

    assert!(report.failed.is_empty(), "{:#?}", report.failed);
    assert_eq!(
        saved(&report),
        [
            ("workouts/ERG check.mrc", "workouts/ERG check.txt"),
            ("workouts/Library check.txt", "workouts/Library check.txt")
        ]
    );
    let library = load_library(&folder, LIMITS, &zones()).unwrap();
    let check = library.workouts[1].workout.as_ref().unwrap();
    assert_eq!(check.name, "Library check");
    assert_eq!(check.step_count(), 10);
    assert_eq!(check.seconds(), 13 * 60);
    assert!(check.has_laps());
    assert_eq!(check.description.len(), 2);
}

/// Imports every workout file in `tests/fixtures/private/` (gitignored: the rider's own
/// TrainerRoad files) and fails listing any that don't import. Skips when it's missing.
#[test]
fn the_private_fixtures_all_import() {
    let private = Path::new(env!("CARGO_MANIFEST_DIR")).join("tests/fixtures/private");
    if !private.is_dir() {
        eprintln!("skipped: no {}", private.display());
        return;
    }
    let (_dir, folder, _) = data_folder();

    let report = import(&folder, &[private], None);

    eprintln!(
        "{} imported, {} needing an FTP, {} failed, {} other files",
        report.imported.len(),
        report.needs_ftp.len(),
        report.failed.len(),
        report.ignored
    );
    assert!(report.failed.is_empty(), "{:#?}", report.failed);
    let library = load_library(&folder, LIMITS, &zones()).unwrap();
    let broken: Vec<_> = library
        .workouts
        .iter()
        .filter_map(|w| w.workout.as_ref().err().map(|e| (&w.relative, e)))
        .collect();
    assert!(broken.is_empty(), "{broken:#?}");
}

#[test]
fn a_downloaded_workout_is_imported_beside_its_folder_and_again_gives_the_same_txt() {
    let (_dir, folder, _src) = data_folder();
    let first = import_download(
        &folder,
        "intervals.icu",
        "2026-12-15 Sweet: spot.mrc",
        ENDURANCE.as_bytes(),
        LIMITS,
    )
    .unwrap();
    assert!(
        first.saved_as.starts_with("intervals.icu/") && first.saved_as.ends_with(".txt"),
        "{first:?}"
    );
    let again = import_download(
        &folder,
        "intervals.icu",
        "2026-12-15 Sweet: spot.mrc",
        ENDURANCE.as_bytes(),
        LIMITS,
    )
    .unwrap();
    assert_eq!(again.saved_as, first.saved_as);
    let workouts = files_in(&folder.workouts_dir());
    assert!(workouts.contains(&first.saved_as), "{workouts:?}");
    assert!(
        !workouts
            .iter()
            .any(|f| f.starts_with("intervals.icu/") && f.ends_with(".mrc")),
        "the original moved to originals/: {workouts:?}"
    );
    assert!(
        files_in(&folder.originals_dir())
            .iter()
            .any(|f| f.starts_with("intervals.icu/") && f.ends_with(".mrc")),
        "{:?}",
        files_in(&folder.originals_dir())
    );
}

#[test]
fn a_downloaded_file_that_does_not_import_leaves_nothing_behind() {
    let (_dir, folder, _src) = data_folder();
    let error = import_download(
        &folder,
        "intervals.icu",
        "Broken.mrc",
        b"not a course",
        LIMITS,
    )
    .unwrap_err();
    assert!(!error.is_empty());
    assert!(
        files_in(&folder.workouts_dir())
            .iter()
            .all(|f| !f.starts_with("intervals.icu/")),
        "{:?}",
        files_in(&folder.workouts_dir())
    );
}
