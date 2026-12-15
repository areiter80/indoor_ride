//! Opening a library workout's text for the builder, and saving the builder's text.
//!
//! The builder saves the shorthand exactly as the rider typed it, comments and all. A new
//! workout never replaces another file: a name that's taken is an error. Saving over the
//! file being edited first checks that nothing else (a sync client, `garmin_pull.py`, a
//! text editor) changed it since it was opened, unless the rider says to save anyway.

use std::fs;
use std::io;
use std::path::{Component, Path, PathBuf};

use thiserror::Error;

use crate::workouts::import::decode_text;

use super::data_folder::{read_limited, safe_file_stem, DataFolder, DataFolderError};
use super::safe_write::write_atomically;

/// A library workout's text, opened for editing.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct WorkoutText {
    /// Path relative to `workouts/`, with `/` between folders.
    pub relative: String,
    /// The workout's name: the file name without `.txt`.
    pub name: String,
    /// The text, with `\n` line endings and no byte-order mark.
    pub text: String,
    /// The file as read, to tell whether it changed before saving over it.
    pub bytes: Vec<u8>,
    /// What reading changed, e.g. the text's encoding.
    pub notes: Vec<String>,
}

/// Why the builder's text wasn't saved.
#[derive(Debug, Error)]
pub enum SaveError {
    #[error("Give the workout a name first.")]
    NoName,
    #[error(
        "There's already a workout at workouts/{0}. Choose another name, or open that one \
         to edit it."
    )]
    Taken(String),
    #[error(
        "workouts/{0} has changed since you opened it: another app, a sync or a text editor \
         wrote it."
    )]
    Changed(String),
    #[error(transparent)]
    Folder(#[from] DataFolderError),
}

/// What was saved.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Saved {
    /// Path relative to `workouts/`.
    pub relative: String,
    /// The workout's name: the file name without `.txt`.
    pub name: String,
    /// The bytes written.
    pub bytes: Vec<u8>,
    /// A new file, rather than the one being edited.
    pub new_file: bool,
}

/// The file being edited: where it is and what it held when it was opened.
#[derive(Debug, Clone, Copy)]
pub struct Editing<'a> {
    pub relative: &'a str,
    pub bytes: &'a [u8],
}

/// Read `relative` (under `workouts/`) for editing.
pub fn read_workout_text(folder: &DataFolder, relative: &str) -> Result<WorkoutText, String> {
    let path = library_path(folder, relative)?;
    let bytes = read_limited(&path).map_err(|e| e.to_string())?;
    let (text, note) = decode_text(&bytes).map_err(|e| e.to_string())?;
    let text = text
        .strip_prefix('\u{feff}')
        .unwrap_or(&text)
        .replace("\r\n", "\n");
    Ok(WorkoutText {
        relative: relative.to_string(),
        name: stem_of(relative),
        text,
        bytes,
        notes: note.into_iter().collect(),
    })
}

/// Save `text` as the workout `name`. When `editing`, the file goes in the same folder as
/// the one being edited, and replaces it if the name is the same; otherwise it's a new
/// file in `workouts/`. `overwrite` saves over the edited file even if it changed since it
/// was opened.
pub fn save_workout_text(
    folder: &DataFolder,
    name: &str,
    text: &str,
    editing: Option<Editing<'_>>,
    overwrite: bool,
) -> Result<Saved, SaveError> {
    let mut relative =
        target_relative(name, editing.map(|e| e.relative)).ok_or(SaveError::NoName)?;
    // On macOS and Windows a change of case alone names the same file.
    let same_file = editing.filter(|e| e.relative.eq_ignore_ascii_case(&relative));
    if let Some(edited) = same_file {
        relative = edited.relative.to_string();
    }
    let path = library_path(folder, &relative).map_err(|e| io_error(folder, &relative, e))?;

    match same_file {
        Some(edited) if !overwrite => match fs::read(&path) {
            Ok(now) if now == edited.bytes => {}
            Ok(_) => return Err(SaveError::Changed(relative)),
            Err(e) if e.kind() == io::ErrorKind::NotFound => {
                return Err(SaveError::Changed(relative))
            }
            Err(e) => return Err(io_error(folder, &relative, e.to_string())),
        },
        Some(_) => {}
        None => {
            if path.exists() {
                return Err(SaveError::Taken(relative));
            }
        }
    }

    let mut bytes = text.as_bytes().to_vec();
    if !bytes.ends_with(b"\n") {
        bytes.push(b'\n');
    }
    if let Some(parent) = path.parent() {
        fs::create_dir_all(parent).map_err(|e| io_error(folder, &relative, e.to_string()))?;
    }
    write_atomically(&path, &bytes).map_err(|e| io_error(folder, &relative, e.to_string()))?;
    tracing::info!("Saved workout {relative}");
    Ok(Saved {
        name: stem_of(&relative),
        relative,
        bytes,
        new_file: same_file.is_none(),
    })
}

/// Where a workout named `name` is saved, relative to `workouts/`: beside the file being
/// edited, or in `workouts/` itself. None without a name.
pub fn target_relative(name: &str, editing: Option<&str>) -> Option<String> {
    let name = name.trim();
    if name.is_empty() {
        return None;
    }
    let file_name = format!("{}.txt", safe_file_stem(name, "Workout"));
    let dir = editing
        .and_then(|relative| relative.rsplit_once('/').map(|(dir, _)| dir))
        .unwrap_or("");
    Some(if dir.is_empty() {
        file_name
    } else {
        format!("{dir}/{file_name}")
    })
}

/// The full path of `relative` under `workouts/`, refusing anything that would leave it.
fn library_path(folder: &DataFolder, relative: &str) -> Result<PathBuf, String> {
    let inside = !relative.is_empty()
        && Path::new(relative)
            .components()
            .all(|c| matches!(c, Component::Normal(_)));
    if !inside {
        return Err(format!("{relative} isn't a file in workouts/"));
    }
    Ok(folder.workouts_dir().join(relative))
}

fn stem_of(relative: &str) -> String {
    let file = relative.rsplit('/').next().unwrap_or(relative);
    file.strip_suffix(".txt")
        .or_else(|| file.strip_suffix(".TXT"))
        .unwrap_or(file)
        .to_string()
}

fn io_error(folder: &DataFolder, relative: &str, message: String) -> SaveError {
    SaveError::Folder(DataFolderError::Io {
        action: "Could not save",
        path: folder.workouts_dir().join(relative),
        source: io::Error::other(message),
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::storage::settings::Settings;

    fn folder() -> (tempfile::TempDir, DataFolder) {
        let dir = tempfile::tempdir().unwrap();
        let (folder, _) = DataFolder::open(dir.path(), Settings::default).unwrap();
        (dir, folder)
    }

    fn file(folder: &DataFolder, relative: &str) -> String {
        fs::read_to_string(folder.workouts_dir().join(relative)).unwrap()
    }

    #[test]
    fn a_new_workout_is_saved_as_typed_and_never_replaces_another() {
        let (_dir, folder) = folder();
        let text = "# Mine\n- 10m 60%\n\n# a note\n- 5m 50%";
        let saved = save_workout_text(&folder, " Tempo: 2x20 ", text, None, false).unwrap();
        assert_eq!(saved.relative, "Tempo- 2x20.txt");
        assert_eq!(saved.name, "Tempo- 2x20");
        assert!(saved.new_file);
        assert_eq!(file(&folder, "Tempo- 2x20.txt"), format!("{text}\n"));

        let again = save_workout_text(&folder, "Tempo: 2x20", "- 1m 50%\n", None, true);
        assert!(matches!(again, Err(SaveError::Taken(ref r)) if r == "Tempo- 2x20.txt"));
        assert_eq!(file(&folder, "Tempo- 2x20.txt"), format!("{text}\n"));

        assert!(matches!(
            save_workout_text(&folder, "  ", "- 1m 50%\n", None, false),
            Err(SaveError::NoName)
        ));
    }

    #[test]
    fn an_edit_saves_over_its_file_unless_it_changed_on_disk() {
        let (_dir, folder) = folder();
        let path = folder.workouts_dir().join("garmin/SST.txt");
        fs::create_dir_all(path.parent().unwrap()).unwrap();
        fs::write(&path, "\u{feff}- 10m 60%\r\n- 5m 50%\r\n").unwrap();

        let opened = read_workout_text(&folder, "garmin/SST.txt").unwrap();
        assert_eq!(opened.name, "SST");
        assert_eq!(opened.text, "- 10m 60%\n- 5m 50%\n");
        let editing = Editing {
            relative: &opened.relative,
            bytes: &opened.bytes,
        };

        let saved = save_workout_text(&folder, "SST", "- 12m 60%\n", Some(editing), false).unwrap();
        assert_eq!(saved.relative, "garmin/SST.txt");
        assert!(!saved.new_file);
        assert_eq!(file(&folder, "garmin/SST.txt"), "- 12m 60%\n");

        // Another app writes it: saving over it now needs the rider's say-so.
        fs::write(&path, "- 20m 60%\n").unwrap();
        let editing = Editing {
            relative: &saved.relative,
            bytes: &saved.bytes,
        };
        let changed = save_workout_text(&folder, "SST", "- 15m 60%\n", Some(editing), false);
        assert!(matches!(changed, Err(SaveError::Changed(ref r)) if r == "garmin/SST.txt"));
        assert_eq!(file(&folder, "garmin/SST.txt"), "- 20m 60%\n");
        save_workout_text(&folder, "SST", "- 15m 60%\n", Some(editing), true).unwrap();
        assert_eq!(file(&folder, "garmin/SST.txt"), "- 15m 60%\n");
    }

    #[test]
    fn a_new_name_saves_a_new_file_beside_the_old_one() {
        let (_dir, folder) = folder();
        fs::write(folder.workouts_dir().join("SST.txt"), "- 10m 60%\n").unwrap();
        let opened = read_workout_text(&folder, "SST.txt").unwrap();
        let editing = Editing {
            relative: &opened.relative,
            bytes: &opened.bytes,
        };
        let saved =
            save_workout_text(&folder, "SST long", "- 20m 60%\n", Some(editing), false).unwrap();
        assert_eq!(saved.relative, "SST long.txt");
        assert!(saved.new_file);
        assert_eq!(file(&folder, "SST.txt"), "- 10m 60%\n");
        assert_eq!(file(&folder, "SST long.txt"), "- 20m 60%\n");

        // A change of case alone is the same file.
        let saved = save_workout_text(&folder, "sst", "- 11m 60%\n", Some(editing), false).unwrap();
        assert_eq!(saved.relative, "SST.txt");
        assert!(!saved.new_file);
    }

    #[test]
    fn paths_outside_workouts_are_refused() {
        let (_dir, folder) = folder();
        assert!(read_workout_text(&folder, "../settings.toml").is_err());
        assert!(read_workout_text(&folder, "").is_err());
        assert!(read_workout_text(&folder, "missing.txt").is_err());
    }
}
