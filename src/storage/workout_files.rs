//! The library: the shorthand `.txt` workouts in the data folder's `workouts/`, and
//! importing `.mrc`, `.erg`, `.fit` and shorthand files into it.
//!
//! Import writes the workout as shorthand into `workouts/` and keeps the file as received
//! in `workouts/originals/`. A file already inside `workouts/` (put there in Finder or
//! Explorer) gets its `.txt` beside it, and the file itself moves into `originals/`.
//! Nothing is ever overwritten: a different file of the same name gets a number.
//!
//! A file that can't be read, parsed or ridden is listed with its error rather than left
//! out, so the rider sees why a workout is missing.

use std::fs;
use std::io;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicUsize, Ordering};
use std::sync::Arc;
use std::thread::JoinHandle;

use crate::metrics::workout_stats::{workout_stats, WorkoutStats, ZoneBounds};
use crate::workouts::import::{decode_text, read_workout_file, FileKind, WorkoutFormat};
use crate::workouts::limits::{check_limits, HighStep, StepLimits};
use crate::workouts::shorthand::{read_shorthand, write_shorthand};
use crate::workouts::types::{ReadError, Workout};

use super::data_folder::{
    extension, read_limited, relative_to, safe_file_stem, DataFolder, DataFolderError, WorkoutFile,
    NOT_LIBRARY, ORIGINALS_DIR,
};
use super::safe_write::write_atomically;

/// One library file and what became of it.
#[derive(Debug, Clone)]
pub struct LoadedWorkout {
    /// Path relative to `workouts/`, for display.
    pub relative: String,
    /// The workout, or why it can't be ridden.
    pub workout: Result<Workout, String>,
    /// Steps above the steady max, to flag.
    pub high_steps: Vec<HighStep>,
    /// What reading changed, e.g. the text's encoding.
    pub notes: Vec<String>,
    /// Duration, TSS, IF, NP, time in zones and tag at the rider's FTP; None if the
    /// workout can't be used.
    pub stats: Option<WorkoutStats>,
}

/// What's in `workouts/`.
#[derive(Debug, Clone, Default)]
pub struct Library {
    /// The shorthand workouts, sorted by relative path.
    pub workouts: Vec<LoadedWorkout>,
    /// Other workout files in `workouts/` (outside `originals/`), not imported yet.
    pub not_imported: Vec<WorkoutFile>,
}

/// Read every workout in `workouts/`, check it against `limits`, and work out its numbers
/// at `limits.ftp_watts` with `zones`. An error only if `workouts/` can't be listed.
pub fn load_library(
    folder: &DataFolder,
    limits: StepLimits,
    zones: &ZoneBounds,
) -> Result<Library, DataFolderError> {
    let mut library = Library::default();
    for file in folder.list_workouts()? {
        if FileKind::of(&extension(&file.path)) == FileKind::Workout(WorkoutFormat::Shorthand) {
            library.workouts.push(load_one(folder, file, limits, zones));
        } else {
            library.not_imported.push(file);
        }
    }
    Ok(library)
}

fn load_one(
    folder: &DataFolder,
    file: WorkoutFile,
    limits: StepLimits,
    zones: &ZoneBounds,
) -> LoadedWorkout {
    let read = folder
        .read_workout(&file)
        .map_err(|e| e.to_string())
        .and_then(|bytes| {
            read_workout_file(WorkoutFormat::Shorthand, &bytes, &file.name(), None)
                .map_err(|e| e.to_string())
        });
    let (workout, high_steps, notes) = match read {
        Ok(imported) => match check_limits(&imported.workout, limits) {
            Ok(high) => (Ok(imported.workout), high, imported.notes),
            Err(e) => (Err(e.to_string()), Vec::new(), imported.notes),
        },
        Err(e) => (Err(e), Vec::new(), Vec::new()),
    };
    if let Err(e) = &workout {
        tracing::warn!("Workout {} can't be used: {e}", file.relative);
    }
    let stats = workout
        .as_ref()
        .ok()
        .map(|workout| workout_stats(workout, limits.ftp_watts, zones));
    LoadedWorkout {
        relative: file.relative,
        workout,
        high_steps,
        notes,
        stats,
    }
}

/// A file to import, and where its workout goes.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ImportFile {
    source: PathBuf,
    /// For the report: the path from the folder chosen, or from `workouts/`.
    pub shown_as: String,
    /// The folder inside `workouts/` the `.txt` goes in (and inside `originals/` the
    /// original goes in).
    into: PathBuf,
    /// The file is in `workouts/` already: it moves into `originals/`.
    in_place: bool,
}

#[cfg(test)]
impl ImportFile {
    /// A file waiting in a report, for screen tests.
    pub(crate) fn example(shown_as: &str) -> ImportFile {
        ImportFile {
            source: PathBuf::from(shown_as),
            shown_as: shown_as.to_string(),
            into: PathBuf::new(),
            in_place: false,
        }
    }
}

/// A workout file imported.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ImportedFile {
    pub file: String,
    /// The `.txt` written, relative to `workouts/`.
    pub saved_as: String,
    /// What didn't come across, e.g. coaching text.
    pub notes: Vec<String>,
}

/// A file that wasn't imported, and why.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ImportFailure {
    pub file: String,
    pub error: String,
}

/// What an import did.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct ImportReport {
    pub imported: Vec<ImportedFile>,
    /// Already in the library, word for word.
    pub unchanged: Vec<String>,
    pub failed: Vec<ImportFailure>,
    /// Files in watts without an FTP: ask the rider for one and import these again.
    pub needs_ftp: Vec<ImportFile>,
    /// Files in the folders chosen that aren't workout files.
    pub ignored: usize,
}

impl ImportReport {
    fn fail(&mut self, file: impl Into<String>, error: impl Into<String>) {
        self.failed.push(ImportFailure {
            file: file.into(),
            error: error.into(),
        });
    }
}

/// The files to import from what the rider chose: files, and folders searched through
/// (hidden files and files that aren't workouts are left out). Files already in
/// `workouts/` will move into `originals/` once imported.
pub fn plan_import(
    folder: &DataFolder,
    chosen: &[PathBuf],
    report: &mut ImportReport,
) -> Vec<ImportFile> {
    let workouts = canonical(&folder.workouts_dir());
    let mut files = Vec::new();
    for path in chosen {
        let path = canonical(path);
        let shown = path
            .file_name()
            .map(|n| n.to_string_lossy().into_owned())
            .unwrap_or_else(|| path.display().to_string());
        // Inside workouts/ but not in originals/: import in place.
        let in_library = path
            .strip_prefix(&workouts)
            .ok()
            .filter(|rel| !rel.starts_with(ORIGINALS_DIR))
            .map(Path::to_path_buf);
        if !path.is_dir() {
            let (into, shown_as, in_place) = match &in_library {
                Some(rel) => (
                    rel.parent().map(Path::to_path_buf).unwrap_or_default(),
                    relative_to(&path, &workouts),
                    true,
                ),
                None => (PathBuf::new(), shown, false),
            };
            files.push(ImportFile {
                source: path,
                shown_as,
                into,
                in_place,
            });
            continue;
        }
        if in_library.is_none() && workouts.starts_with(&path) {
            report.fail(
                shown,
                "it holds the workout library itself; choose the folder with the files to \
                 import",
            );
            continue;
        }
        let mut pending = vec![path.clone()];
        while let Some(dir) = pending.pop() {
            let entries = match fs::read_dir(&dir) {
                Ok(entries) => entries,
                Err(e) => {
                    report.fail(dir.display().to_string(), format!("can't be listed: {e}"));
                    continue;
                }
            };
            for entry in entries.flatten() {
                let entry_path = entry.path();
                if entry.file_name().to_string_lossy().starts_with('.') {
                    continue;
                }
                let Ok(file_type) = entry.file_type() else {
                    continue;
                };
                if file_type.is_dir() {
                    let skip = in_library.is_some()
                        && NOT_LIBRARY.iter().any(|not| {
                            relative_to(&entry_path, &workouts).eq_ignore_ascii_case(not)
                        });
                    if !skip {
                        pending.push(entry_path);
                    }
                    continue;
                }
                if !file_type.is_file() {
                    continue;
                }
                let kind = FileKind::of(&extension(&entry_path));
                match (kind, in_library.is_some()) {
                    (FileKind::Other, _) => report.ignored += 1,
                    // The library's own files.
                    (FileKind::Workout(WorkoutFormat::Shorthand), true) => {}
                    _ => {
                        let (base, prefix) = match &in_library {
                            Some(_) => (&workouts, PathBuf::new()),
                            None => (&path, PathBuf::from(&shown)),
                        };
                        let inside = entry_path.strip_prefix(base).unwrap_or(&entry_path);
                        files.push(ImportFile {
                            shown_as: prefix.join(inside).to_string_lossy().replace('\\', "/"),
                            into: prefix.join(inside.parent().unwrap_or(Path::new(""))),
                            source: entry_path,
                            in_place: in_library.is_some(),
                        });
                    }
                }
            }
        }
    }
    files.sort_by_key(|f| f.shown_as.to_lowercase());
    files
}

/// Import `files`, reading watts in files without an FTP as % of `ftp_for_watts` (None:
/// they go in `needs_ftp`). `progress` hears after each file how many are done.
pub fn import_files(
    folder: &DataFolder,
    files: Vec<ImportFile>,
    ftp_for_watts: Option<u16>,
    limits: StepLimits,
    report: &mut ImportReport,
    mut progress: impl FnMut(usize),
) {
    for (done, file) in files.into_iter().enumerate() {
        match import_one(folder, &file, ftp_for_watts, limits) {
            Outcome::Imported { saved_as, notes } => report.imported.push(ImportedFile {
                file: file.shown_as,
                saved_as,
                notes,
            }),
            Outcome::Unchanged(_) => report.unchanged.push(file.shown_as),
            Outcome::NeedsFtp => report.needs_ftp.push(file),
            Outcome::Failed(error) => {
                tracing::warn!("Not imported: {}: {error}", file.shown_as);
                report.fail(file.shown_as, error);
            }
        }
        progress(done + 1);
    }
}

enum Outcome {
    Imported {
        saved_as: String,
        notes: Vec<String>,
    },
    /// Already in the library word for word, as this `.txt` (if known).
    Unchanged(Option<String>),
    NeedsFtp,
    Failed(String),
}

fn import_one(
    folder: &DataFolder,
    file: &ImportFile,
    ftp_for_watts: Option<u16>,
    limits: StepLimits,
) -> Outcome {
    let format = match FileKind::of(&extension(&file.source)) {
        FileKind::Workout(format) => format,
        FileKind::Unsupported(why) => return Outcome::Failed(why.to_string()),
        FileKind::Other => {
            return Outcome::Failed(
                "it isn't a workout file (.txt, .mrc, .erg or .fit)".to_string(),
            )
        }
    };
    if file.in_place && format == WorkoutFormat::Shorthand {
        return Outcome::Unchanged(None);
    }
    let bytes = match read_limited(&file.source) {
        Ok(bytes) => bytes,
        Err(e) => return Outcome::Failed(e.to_string()),
    };
    let stem = file
        .source
        .file_stem()
        .map(|s| s.to_string_lossy().into_owned())
        .unwrap_or_default();
    let imported = match read_workout_file(format, &bytes, &stem, ftp_for_watts) {
        Ok(imported) => imported,
        Err(ReadError::NeedsFtp) => return Outcome::NeedsFtp,
        Err(e) => return Outcome::Failed(e.to_string()),
    };
    if let Err(e) = check_limits(&imported.workout, limits) {
        return Outcome::Failed(e.to_string());
    }

    let name = safe_file_stem(&imported.workout.name, "Workout");
    let text = match format {
        // Kept as written, comments and all (as UTF-8).
        WorkoutFormat::Shorthand => match decode_text(&bytes) {
            Ok((text, _)) => text,
            Err(e) => return Outcome::Failed(e.to_string()),
        },
        _ => write_shorthand(&imported.workout),
    };
    let expected = Workout {
        name: name.clone(),
        ..imported.workout.clone()
    };
    if read_shorthand(&text, &name).ok() != Some(expected) {
        return Outcome::Failed(
            "it can't be saved as shorthand without changing it; please report this file"
                .to_string(),
        );
    }

    let into = folder.workouts_dir().join(&file.into);
    let saved = fs::create_dir_all(&into)
        .and_then(|()| free_path(&into, &name, "txt", text.as_bytes()))
        .and_then(|(path, same)| {
            if !same {
                write_atomically(&path, text.as_bytes())?;
            }
            Ok((path, same))
        });
    let (path, same) = match saved {
        Ok(saved) => saved,
        Err(e) => return Outcome::Failed(format!("can't be saved in workouts/: {e}")),
    };
    let saved_as = relative_to(&path, &folder.workouts_dir());
    if format != WorkoutFormat::Shorthand {
        if let Err(e) = keep_original(folder, file, &bytes) {
            return Outcome::Failed(format!(
                "saved as {saved_as}, but the original can't be kept in {ORIGINALS_DIR}/: {e}"
            ));
        }
    }
    if same {
        Outcome::Unchanged(Some(saved_as))
    } else {
        Outcome::Imported {
            saved_as,
            notes: imported.notes,
        }
    }
}

/// A workout downloaded from a service, once imported.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Downloaded {
    /// The `.txt`, relative to `workouts/`.
    pub saved_as: String,
    /// What didn't come across.
    pub notes: Vec<String>,
}

/// Import a downloaded workout file: it's written to `workouts/<into>/<file_name>` (the
/// name made safe), then imported in place like any file put there, so the `.txt` lands
/// beside it and the original moves into `originals/`. Fetching the same workout again
/// gives the same `.txt`.
pub fn import_download(
    folder: &DataFolder,
    into: &str,
    file_name: &str,
    bytes: &[u8],
    limits: StepLimits,
) -> Result<Downloaded, String> {
    let path = Path::new(file_name);
    let stem = path
        .file_stem()
        .map(|s| s.to_string_lossy().into_owned())
        .unwrap_or_default();
    let ext = extension(path);
    let dir = folder
        .workouts_dir()
        .join(safe_file_stem(into, "Downloads"));
    let target = dir.join(format!("{}.{ext}", safe_file_stem(&stem, "Workout")));
    fs::create_dir_all(&dir)
        .and_then(|()| write_atomically(&target, bytes))
        .map_err(|e| format!("couldn't write {}: {e}", target.display()))?;
    let mut report = ImportReport::default();
    let files = plan_import(folder, std::slice::from_ref(&target), &mut report);
    let Some(file) = files.into_iter().next() else {
        return Err("the downloaded file couldn't be imported".to_string());
    };
    let outcome = import_one(folder, &file, None, limits);
    if !matches!(
        outcome,
        Outcome::Imported { .. } | Outcome::Unchanged(Some(_))
    ) {
        // Nothing to keep: the library shouldn't list a file that didn't import.
        let _ = fs::remove_file(&target);
    }
    match outcome {
        Outcome::Imported { saved_as, notes } => Ok(Downloaded { saved_as, notes }),
        Outcome::Unchanged(Some(saved_as)) => Ok(Downloaded {
            saved_as,
            notes: Vec::new(),
        }),
        Outcome::Unchanged(None) => Err("the downloaded file couldn't be imported".to_string()),
        Outcome::NeedsFtp => {
            Err("the file is in watts with no FTP; it can't be read as % of FTP".to_string())
        }
        Outcome::Failed(why) => Err(why),
    }
}

/// Copy the file into `originals/`, or move it there if it was in `workouts/`. A copy
/// that's already there, byte for byte, isn't made twice.
fn keep_original(folder: &DataFolder, file: &ImportFile, bytes: &[u8]) -> io::Result<()> {
    let dir = folder.originals_dir().join(&file.into);
    fs::create_dir_all(&dir)?;
    let stem = file
        .source
        .file_stem()
        .map(|s| s.to_string_lossy().into_owned())
        .unwrap_or_default();
    let (path, same) = free_path(&dir, &stem, &extension(&file.source), bytes)?;
    if canonical(&path) == file.source {
        return Ok(());
    }
    match (file.in_place, same) {
        // Kept already: the loose copy is a duplicate.
        (true, true) => fs::remove_file(&file.source),
        (true, false) => fs::rename(&file.source, &path),
        (false, true) => Ok(()),
        (false, false) => write_atomically(&path, bytes),
    }
}

/// `dir/stem.ext`, or `dir/stem (2).ext` and so on: the first name that's free or holds
/// exactly `contents` (then true).
fn free_path(dir: &Path, stem: &str, ext: &str, contents: &[u8]) -> io::Result<(PathBuf, bool)> {
    for n in 1u32.. {
        let name = match (n, ext.is_empty()) {
            (1, true) => stem.to_string(),
            (1, false) => format!("{stem}.{ext}"),
            (n, true) => format!("{stem} ({n})"),
            (n, false) => format!("{stem} ({n}).{ext}"),
        };
        let path = dir.join(name);
        match fs::read(&path) {
            Ok(existing) if existing == contents => return Ok((path, true)),
            Ok(_) => continue,
            Err(e) if e.kind() == io::ErrorKind::NotFound => return Ok((path, false)),
            Err(e) => return Err(e),
        }
    }
    Err(io::Error::other("no free file name"))
}

/// The path with links and `..` resolved, so paths can be compared; as given if it
/// doesn't exist.
fn canonical(path: &Path) -> PathBuf {
    fs::canonicalize(path).unwrap_or_else(|_| path.to_path_buf())
}

/// A file name for exporting a workout: its name made safe, with `extension`.
pub fn export_file_name(workout_name: &str, extension: &str) -> String {
    format!("{}.{extension}", safe_file_stem(workout_name, "Workout"))
}

/// Write an exported workout where the rider chose, which may be outside the data folder.
pub fn export_workout(path: &Path, text: &str) -> io::Result<()> {
    write_atomically(path, text.as_bytes())
}

/// What to import.
#[derive(Debug, Clone)]
pub enum ImportJob {
    /// Files and folders the rider chose, or dropped on the window.
    Chosen(Vec<PathBuf>),
    /// Files from an earlier report, e.g. its `needs_ftp`.
    Again(Vec<ImportFile>),
}

/// An import running on its own thread, so a big library doesn't stop the window.
#[derive(Debug)]
pub struct ImportTask {
    done: Arc<AtomicUsize>,
    total: Arc<AtomicUsize>,
    handle: Option<JoinHandle<ImportReport>>,
}

impl ImportTask {
    /// Start importing. See `import_files` for `ftp_for_watts`.
    pub fn start(
        folder: DataFolder,
        job: ImportJob,
        ftp_for_watts: Option<u16>,
        limits: StepLimits,
    ) -> io::Result<ImportTask> {
        let done = Arc::new(AtomicUsize::new(0));
        let total = Arc::new(AtomicUsize::new(0));
        let (thread_done, thread_total) = (done.clone(), total.clone());
        let handle = std::thread::Builder::new()
            .name("workout import".to_string())
            .spawn(move || {
                let mut report = ImportReport::default();
                let files = match job {
                    ImportJob::Chosen(chosen) => plan_import(&folder, &chosen, &mut report),
                    ImportJob::Again(files) => files,
                };
                thread_total.store(files.len(), Ordering::Relaxed);
                import_files(&folder, files, ftp_for_watts, limits, &mut report, |n| {
                    thread_done.store(n, Ordering::Relaxed)
                });
                report
            })?;
        Ok(ImportTask {
            done,
            total,
            handle: Some(handle),
        })
    }

    /// Files done, and how many there are (0 while the folders are still searched).
    pub fn progress(&self) -> (usize, usize) {
        (
            self.done.load(Ordering::Relaxed),
            self.total.load(Ordering::Relaxed),
        )
    }

    /// The report once the import has finished; None before, and after it was taken.
    pub fn take_report(&mut self) -> Option<ImportReport> {
        if !self.handle.as_ref()?.is_finished() {
            return None;
        }
        let report = self.handle.take()?.join().unwrap_or_else(|_| {
            let mut report = ImportReport::default();
            report.fail("import", "it stopped unexpectedly; see the log");
            report
        });
        Some(report)
    }
}

#[cfg(test)]
#[path = "workout_files_tests.rs"]
mod tests;
