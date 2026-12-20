//! Which reader a workout file goes to, by its extension, and reading its bytes. The data
//! folder code in `storage::workout_files` does the file work.

use crate::workouts::course::{read_course, Imported};
use crate::workouts::fit_workout::read_fit_workout;
use crate::workouts::shorthand::read_shorthand;
use crate::workouts::types::ReadError;

/// The formats a workout can be imported from.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum WorkoutFormat {
    /// Workout shorthand `.txt`, the library's own format.
    Shorthand,
    /// TrainerRoad `.mrc` or `.erg`.
    Course,
    /// A FIT workout file.
    Fit,
}

/// What a file is, by its extension.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum FileKind {
    Workout(WorkoutFormat),
    /// A workout format this app doesn't read, and what to do instead.
    Unsupported(&'static str),
    /// Not a workout file.
    Other,
}

impl FileKind {
    /// The kind of a file with this extension (without the dot, any case).
    pub fn of(extension: &str) -> FileKind {
        match extension.to_ascii_lowercase().as_str() {
            "txt" => FileKind::Workout(WorkoutFormat::Shorthand),
            "mrc" | "erg" => FileKind::Workout(WorkoutFormat::Course),
            "fit" => FileKind::Workout(WorkoutFormat::Fit),
            "zwo" => FileKind::Unsupported(
                "Zwift .zwo files aren't supported; export the workout as .mrc, .erg or .fit",
            ),
            _ => FileKind::Other,
        }
    }
}

/// Reads a workout file's bytes. `name` is the file name without its extension, which
/// names the workout unless the file has a name of its own (a FIT workout). Watts in an
/// `.erg` or `.mrc` without an FTP become % of `ftp_for_watts`, or `ReadError::NeedsFtp`.
pub fn read_workout_file(
    format: WorkoutFormat,
    bytes: &[u8],
    name: &str,
    ftp_for_watts: Option<u16>,
) -> Result<Imported, ReadError> {
    match format {
        WorkoutFormat::Fit => read_fit_workout(bytes, name),
        WorkoutFormat::Shorthand | WorkoutFormat::Course => {
            let (text, note) = decode_text(bytes)?;
            let mut imported = match format {
                WorkoutFormat::Shorthand => Imported {
                    workout: read_shorthand(&text, name)?,
                    notes: Vec::new(),
                },
                _ => read_course(&text, name, ftp_for_watts)?,
            };
            imported.notes.splice(0..0, note);
            Ok(imported)
        }
    }
}

/// The file's text: UTF-8, or else Windows-1252 (what older Windows tools write .mrc
/// files in), with a note saying so. Bytes that are neither are an error.
pub fn decode_text(bytes: &[u8]) -> Result<(String, Option<String>), ReadError> {
    if let Ok(text) = std::str::from_utf8(bytes) {
        return Ok((text.to_string(), None));
    }
    let text = bytes
        .iter()
        .map(|&byte| windows_1252(byte))
        .collect::<Option<String>>()
        .ok_or_else(|| {
            ReadError::File("the file isn't text (neither UTF-8 nor Windows-1252)".to_string())
        })?;
    Ok((
        text,
        Some("Read as Windows-1252 text, since it isn't UTF-8.".to_string()),
    ))
}

/// A Windows-1252 byte as a character; None for the five bytes it leaves undefined.
fn windows_1252(byte: u8) -> Option<char> {
    const HIGH: [Option<char>; 32] = [
        Some('\u{20AC}'),
        None,
        Some('\u{201A}'),
        Some('\u{0192}'),
        Some('\u{201E}'),
        Some('\u{2026}'),
        Some('\u{2020}'),
        Some('\u{2021}'),
        Some('\u{02C6}'),
        Some('\u{2030}'),
        Some('\u{0160}'),
        Some('\u{2039}'),
        Some('\u{0152}'),
        None,
        Some('\u{017D}'),
        None,
        None,
        Some('\u{2018}'),
        Some('\u{2019}'),
        Some('\u{201C}'),
        Some('\u{201D}'),
        Some('\u{2022}'),
        Some('\u{2013}'),
        Some('\u{2014}'),
        Some('\u{02DC}'),
        Some('\u{2122}'),
        Some('\u{0161}'),
        Some('\u{203A}'),
        Some('\u{0153}'),
        None,
        Some('\u{017E}'),
        Some('\u{0178}'),
    ];
    match byte {
        0x80..=0x9F => HIGH[usize::from(byte - 0x80)],
        // The rest is Latin-1, whose code points are the byte values.
        _ => Some(char::from(byte)),
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::workouts::types::{Power, Step, Target};

    #[test]
    fn extensions_pick_the_reader_and_zwo_says_what_to_do_instead() {
        assert_eq!(
            FileKind::of("TXT"),
            FileKind::Workout(WorkoutFormat::Shorthand)
        );
        assert_eq!(
            FileKind::of("mrc"),
            FileKind::Workout(WorkoutFormat::Course)
        );
        assert_eq!(
            FileKind::of("Erg"),
            FileKind::Workout(WorkoutFormat::Course)
        );
        assert_eq!(FileKind::of("fit"), FileKind::Workout(WorkoutFormat::Fit));
        assert!(matches!(FileKind::of("zwo"), FileKind::Unsupported(m) if m.contains(".mrc")));
        assert_eq!(FileKind::of("pdf"), FileKind::Other);
        assert_eq!(FileKind::of(""), FileKind::Other);
    }

    #[test]
    fn shorthand_and_course_files_are_read_by_their_readers() {
        let shorthand =
            read_workout_file(WorkoutFormat::Shorthand, b"- 5m 50%\n", "Easy", None).unwrap();
        assert_eq!(shorthand.workout.name, "Easy");
        assert_eq!(
            shorthand.workout.steps().next().unwrap(),
            &Step::seconds(300, Target::Steady(Power::PercentFtp(50.0)))
        );

        let course = b"[COURSE HEADER]\nMINUTES WATTS\n[END COURSE HEADER]\n\
            [COURSE DATA]\n0\t100\n10\t100\n[END COURSE DATA]\n";
        assert!(matches!(
            read_workout_file(WorkoutFormat::Course, course, "Watts", None),
            Err(ReadError::NeedsFtp)
        ));
        let read = read_workout_file(WorkoutFormat::Course, course, "Watts", Some(200)).unwrap();
        assert_eq!(
            read.workout.steps().next().unwrap().target,
            Target::Steady(Power::PercentFtp(50.0))
        );

        assert_eq!(
            read_workout_file(WorkoutFormat::Fit, b"- 5m 50%\n", "x", None)
                .unwrap_err()
                .to_string(),
            "the file isn't a FIT file"
        );
    }

    #[test]
    fn windows_1252_text_is_read_with_a_note_and_other_bytes_are_an_error() {
        let (text, note) = decode_text(b"Don\x92t stop \x96 caf\xe9").unwrap();
        assert_eq!(text, "Don\u{2019}t stop \u{2013} caf\u{e9}");
        assert!(note.unwrap().contains("Windows-1252"));

        let (text, note) = decode_text("Don\u{2019}t".as_bytes()).unwrap();
        assert_eq!(text, "Don\u{2019}t");
        assert_eq!(note, None);

        assert!(decode_text(b"bad \x81 byte").is_err());

        let file = b"# Caf\xe9 ride\n- 5m 50%\n";
        let read = read_workout_file(WorkoutFormat::Shorthand, file, "W", None).unwrap();
        assert_eq!(read.workout.description, ["Caf\u{e9} ride"]);
        assert_eq!(read.notes.len(), 1);
    }
}
