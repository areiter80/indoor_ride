//! Workout shorthand: the master saved format (`.txt`). The grammar is in the brief
//! ("Workout shorthand (v1)"):
//!
//! ```text
//! # SST 3x15
//! Warmup
//! - 10m ramp 50-75%
//!
//! Main Set 3x
//! # cue: Stay seated, smooth pedaling
//! - 15m 88-93% 90rpm
//! - 5m 55%
//! ```
//!
//! The file name is the workout's name; comment lines before the first block are its
//! description. `# cue:` lines go with the next step. A header line starts a block and
//! a blank line ends it; `3x` at the end of a header repeats the block.
//!
//! Reading never guesses: a line it can't read is an error with its line number.

use crate::workouts::types::{
    Block, Cadence, Length, Power, PowerRange, ReadError, Step, Target, Workout, MAX_REPEAT,
};

/// Reads shorthand text into a workout named `name`.
pub fn read_shorthand(text: &str, name: &str) -> Result<Workout, ReadError> {
    let text = text.strip_prefix('\u{feff}').unwrap_or(text);
    let mut reader = Reader::default();
    for line in text.lines() {
        reader.line(line.trim())?;
    }
    reader.finish(name)
}

/// A block being read, and the line its header is on.
#[derive(Debug)]
struct Open {
    block: Block,
    header_line: Option<usize>,
}

#[derive(Debug, Default)]
struct Reader {
    line: usize,
    description: Vec<String>,
    blocks: Vec<Block>,
    open: Option<Open>,
    /// Cue lines waiting for the next step, with the line of the first.
    cues: Vec<String>,
    cue_line: usize,
    /// A header or step has been seen: comments are no longer the description.
    started: bool,
}

impl Reader {
    fn line(&mut self, line: &str) -> Result<(), ReadError> {
        self.line += 1;
        if line.is_empty() {
            return self.close();
        }
        if !line.starts_with(['#', '-']) {
            if read_step(line).is_ok() {
                return Err(ReadError::line(
                    self.line,
                    format!("\"{line}\" reads as a step; start a step line with \"- \""),
                ));
            }
            // A header ends the block before it, even without a blank line.
            self.close()?;
        }
        self.read(line)
            .map_err(|message| ReadError::line(self.line, message))
    }

    fn read(&mut self, line: &str) -> Result<(), String> {
        if let Some(comment) = line.strip_prefix('#') {
            if let Some(cue) = cue_text(comment) {
                if cue.is_empty() {
                    return Err("the cue has no text".to_string());
                }
                if self.cues.is_empty() {
                    self.cue_line = self.line;
                }
                self.cues.push(cue.to_string());
            } else if !self.started {
                let text = comment.strip_prefix(' ').unwrap_or(comment);
                self.description.push(text.trim_end().to_string());
            }
            return Ok(());
        }
        self.started = true;
        if let Some(step) = line.strip_prefix('-') {
            let mut step = read_step(step.trim())?;
            step.cues = std::mem::take(&mut self.cues);
            step.check()?;
            self.open
                .get_or_insert_with(|| Open {
                    block: Block::once(None, Vec::new()),
                    header_line: None,
                })
                .block
                .steps
                .push(step);
            return Ok(());
        }
        let (name, repeat) = read_header(line)?;
        self.open = Some(Open {
            block: Block {
                name,
                repeat,
                steps: Vec::new(),
            },
            header_line: Some(self.line),
        });
        Ok(())
    }

    /// Ends the open block, if any. A block without steps is an error on its header's
    /// line.
    fn close(&mut self) -> Result<(), ReadError> {
        let Some(open) = self.open.take() else {
            return Ok(());
        };
        if open.block.steps.is_empty() {
            let name = open.block.name.as_deref().unwrap_or("This block");
            return Err(ReadError::line(
                open.header_line.unwrap_or(self.line),
                format!("{name} has no steps (a blank line ends a block)"),
            ));
        }
        self.blocks.push(open.block);
        Ok(())
    }

    fn finish(mut self, name: &str) -> Result<Workout, ReadError> {
        self.close()?;
        if !self.cues.is_empty() {
            return Err(ReadError::line(
                self.cue_line,
                "a cue goes before a step, and no step follows this one",
            ));
        }
        if self.blocks.is_empty() {
            return Err(ReadError::File("the workout has no steps".to_string()));
        }
        let workout = Workout {
            name: name.to_string(),
            description: self.description,
            blocks: self.blocks,
        };
        workout.check()?;
        Ok(workout)
    }
}

/// The text of a `# cue:` comment (given without its `#`), or None for another comment.
fn cue_text(comment: &str) -> Option<&str> {
    let comment = comment.trim_start();
    let prefix = comment.get(..4)?;
    prefix
        .eq_ignore_ascii_case("cue:")
        .then(|| comment[4..].trim())
}

/// A header line: its name and repeat count. `Main Set 3x` is "Main Set" three times;
/// `3x` alone is a nameless block three times.
fn read_header(line: &str) -> Result<(Option<String>, u32), String> {
    let (rest, last) = match line.rsplit_once(char::is_whitespace) {
        Some((rest, last)) => (rest.trim_end(), last),
        None => ("", line),
    };
    let count = last
        .strip_suffix(['x', 'X'])
        .filter(|n| !n.is_empty() && n.bytes().all(|b| b.is_ascii_digit()));
    let Some(count) = count else {
        return Ok((Some(line.to_string()), 1));
    };
    let repeat: u32 = count
        .parse()
        .ok()
        .filter(|n| (1..=MAX_REPEAT).contains(n))
        .ok_or_else(|| format!("{last}: a block repeats 1 to {MAX_REPEAT} times"))?;
    let name = (!rest.is_empty()).then(|| rest.to_string());
    Ok((name, repeat))
}

/// A step line without its `-`: `<duration> <target> [cadence]`.
fn read_step(text: &str) -> Result<Step, String> {
    let mut words = text.split_whitespace().peekable();
    let Some(first) = words.next() else {
        return Err("the step is empty; it needs a duration and a target".to_string());
    };
    let length = read_length(first)?;
    let target = match words.next() {
        None => return Err("the step has no target, e.g. 75% or freeride".to_string()),
        Some(word) if word.eq_ignore_ascii_case("ramp") => {
            let range = words
                .next()
                .ok_or("a ramp needs its two ends, e.g. ramp 50-75%")?;
            match read_power(range)? {
                Read::Range(range) => Target::Ramp(range),
                Read::One(_) => {
                    return Err(format!(
                        "\"ramp {range}\": a ramp needs two ends, e.g. ramp 50-75%"
                    ))
                }
            }
        }
        Some(word) if word.eq_ignore_ascii_case("freeride") => Target::FreeRide,
        Some(word) => match read_power(word)? {
            Read::One(power) => Target::Steady(power),
            Read::Range(range) => Target::Band(range),
        },
    };
    let cadence = match words.next() {
        None => None,
        Some(word) => Some(read_cadence(word)?),
    };
    if let Some(word) = words.next() {
        return Err(unexpected(word));
    }
    Ok(Step {
        length,
        target,
        cadence,
        cues: Vec::new(),
    })
}

/// Why a word doesn't belong on a step line.
fn unexpected(word: &str) -> String {
    let lower = word.to_ascii_lowercase();
    if lower.starts_with('#') {
        "a comment goes on its own line".to_string()
    } else if lower == "hr" || lower.ends_with("bpm") {
        format!("\"{word}\": heart-rate targets aren't supported yet; use % of FTP or watts")
    } else {
        format!(
            "\"{word}\" isn't a cadence and nothing else goes after the target{}",
            cue_hint(word)
        )
    }
}

/// For a word that reads like prose: where such text goes instead.
fn cue_hint(word: &str) -> &'static str {
    if word.chars().all(char::is_alphabetic) {
        "; cue text goes on a \"# cue:\" line before the step"
    } else {
        ""
    }
}

/// `1h5m`, `12m`, `1m30`, `1m30s`, `30s` or `lap`.
fn read_length(word: &str) -> Result<Length, String> {
    if word.eq_ignore_ascii_case("lap") {
        return Ok(Length::Lap);
    }
    let lower = word.to_ascii_lowercase();
    let not_a_duration = || {
        if lower.ends_with("km") || lower.ends_with("mi") {
            format!("\"{word}\": distance steps aren't supported yet; give a time like 10m")
        } else if lower.starts_with('z') {
            format!("\"{word}\": zone targets aren't supported yet; use % of FTP")
        } else if lower
            .strip_suffix('x')
            .is_some_and(|n| !n.is_empty() && n.chars().all(|c| c.is_ascii_digit()))
        {
            format!(
                "\"{word}\" isn't a duration; a block that repeats has a line of its own above \
                 its steps, like \"Main Set {word}\""
            )
        } else {
            format!(
                "\"{word}\" isn't a duration like 10m, 1m30s, 1h5m or lap{}",
                cue_hint(word)
            )
        }
    };
    let mut seconds: u64 = 0;
    let mut number = String::new();
    // The units still allowed, in order.
    let mut units = "hms";
    let mut after_minutes = false;
    for c in lower.chars() {
        if c.is_ascii_digit() {
            number.push(c);
            continue;
        }
        let at = units.find(c).ok_or_else(not_a_duration)?;
        if number.is_empty() {
            return Err(not_a_duration());
        }
        let value: u64 = number.parse().map_err(|_| not_a_duration())?;
        seconds = seconds.saturating_add(value.saturating_mul([3600, 60, 1][at + 3 - units.len()]));
        after_minutes = c == 'm';
        units = &units[at + 1..];
        number.clear();
    }
    if !number.is_empty() {
        // Bare seconds after minutes: `1m30`.
        if !after_minutes {
            return Err(not_a_duration());
        }
        seconds = seconds.saturating_add(number.parse::<u64>().map_err(|_| not_a_duration())?);
    }
    match u32::try_from(seconds) {
        Ok(0) => Err(format!("\"{word}\" lasts no time")),
        Ok(seconds) => Ok(Length::Seconds(seconds)),
        Err(_) => Err(format!("\"{word}\" is too long")),
    }
}

/// One power or a range.
enum Read {
    One(Power),
    Range(PowerRange),
}

/// `92%`, `62.5%`, `88-93%`, `250w`, `240-260w`.
fn read_power(word: &str) -> Result<Read, String> {
    let lower = word.to_ascii_lowercase();
    let bad = || {
        if lower.starts_with('z') {
            format!("\"{word}\": zone targets aren't supported yet; use % of FTP")
        } else if lower.ends_with("bpm") || lower == "hr" {
            format!("\"{word}\": heart-rate targets aren't supported yet; use % of FTP or watts")
        } else {
            format!(
                "\"{word}\" isn't a target like 75%, 88-93%, ramp 50-75%, 250w or freeride{}",
                cue_hint(word)
            )
        }
    };
    if let Some(number) = lower.strip_suffix('%') {
        let (a, b) = split_range(number);
        let a = decimal(a).ok_or_else(bad)?;
        return match b {
            None => Ok(Read::One(Power::PercentFtp(a))),
            Some(b) => {
                let b = decimal(b).ok_or_else(bad)?;
                Ok(Read::Range(PowerRange::PercentFtp(a, b)))
            }
        };
    }
    if let Some(number) = lower.strip_suffix('w') {
        let (a, b) = split_range(number);
        let a = whole(a).ok_or_else(bad)?;
        return match b {
            None => Ok(Read::One(Power::Watts(a))),
            Some(b) => {
                let b = whole(b).ok_or_else(bad)?;
                Ok(Read::Range(PowerRange::Watts(a, b)))
            }
        };
    }
    Err(bad())
}

/// `85-95` into its ends, or the one number.
fn split_range(text: &str) -> (&str, Option<&str>) {
    match text.split_once('-') {
        Some((a, b)) => (a, Some(b)),
        None => (text, None),
    }
}

/// A plain decimal like `62.5`: digits with at most one point, nothing else.
fn decimal(text: &str) -> Option<f64> {
    let (whole, fraction) = text.split_once('.').unwrap_or((text, ""));
    let digits = |t: &str| t.bytes().all(|b| b.is_ascii_digit());
    if whole.is_empty() || !digits(whole) || !digits(fraction) || text.ends_with('.') {
        return None;
    }
    text.parse().ok()
}

fn whole(text: &str) -> Option<u16> {
    if text.is_empty() || !text.bytes().all(|b| b.is_ascii_digit()) {
        return None;
    }
    text.parse().ok()
}

/// `90rpm` or `85-95rpm`.
fn read_cadence(word: &str) -> Result<Cadence, String> {
    let lower = word.to_ascii_lowercase();
    let Some(number) = lower.strip_suffix("rpm") else {
        return Err(unexpected(word));
    };
    let bad = || format!("\"{word}\" isn't a cadence like 90rpm or 85-95rpm");
    let rpm = |t: &str| whole(t).and_then(|n| u8::try_from(n).ok()).ok_or_else(bad);
    let (a, b) = split_range(number);
    let low = rpm(a)?;
    let high = b.map(rpm).transpose()?.unwrap_or(low);
    Ok(Cadence {
        low_rpm: low,
        high_rpm: high,
    })
}

/// Writes `workout` as shorthand. Reading the text back gives the same workout.
pub fn write_shorthand(workout: &Workout) -> String {
    let mut text = String::new();
    for line in &workout.description {
        if line.is_empty() {
            text.push_str("#\n");
        } else {
            text.push_str(&format!("# {line}\n"));
        }
    }
    for (index, block) in workout.blocks.iter().enumerate() {
        if index > 0 || !workout.description.is_empty() {
            text.push('\n');
        }
        let header = match (&block.name, block.repeat) {
            (Some(name), 1) if read_header(name) == Ok((Some(name.clone()), 1)) => {
                Some(name.clone())
            }
            (Some(name), repeat) => Some(format!("{name} {repeat}x")),
            (None, 1) => None,
            (None, repeat) => Some(format!("{repeat}x")),
        };
        if let Some(header) = header {
            text.push_str(&header);
            text.push('\n');
        }
        for step in &block.steps {
            for cue in &step.cues {
                text.push_str(&format!("# cue: {cue}\n"));
            }
            text.push_str(&format!("- {}\n", step_text(step)));
        }
    }
    text
}

/// The line numbers (from 1) of `text`'s step lines, in order: the line of the workout's
/// `n`th step (counted before repeats are expanded) is at index `n - 1`.
pub fn step_lines(text: &str) -> Vec<usize> {
    text.lines()
        .enumerate()
        .filter(|(_, line)| is_step_line(line))
        .map(|(index, _)| index + 1)
        .collect()
}

fn is_step_line(line: &str) -> bool {
    line.trim_start_matches('\u{feff}').trim().starts_with('-')
}

/// `text` with the step lines whose step differs between `before` (`text` as read) and
/// `after` (the same steps, changed) written for `after`. Everything else is kept as
/// written: comments, cues, headers, blank lines and the steps that didn't change.
pub fn rewrite_steps(text: &str, before: &Workout, after: &Workout) -> String {
    let all = |workout: &Workout| -> Vec<Step> {
        workout
            .blocks
            .iter()
            .flat_map(|b| b.steps.iter().cloned())
            .collect()
    };
    let (before, after) = (all(before), all(after));
    let mut next = 0;
    let mut rewritten = String::with_capacity(text.len());
    for line in text.split_inclusive('\n') {
        if !is_step_line(line) {
            rewritten.push_str(line);
            continue;
        }
        let index = next;
        next += 1;
        match (before.get(index), after.get(index)) {
            (Some(old), Some(new)) if old != new => {
                let body = line.trim_end_matches(['\n', '\r']);
                let ending = &line[body.len()..];
                let indent_len = body.len() - body.trim_start().len();
                rewritten.push_str(&body[..indent_len]);
                rewritten.push_str("- ");
                rewritten.push_str(&step_text(new));
                rewritten.push_str(ending);
            }
            _ => rewritten.push_str(line),
        }
    }
    rewritten
}

/// A step line without its `- `.
pub fn step_text(step: &Step) -> String {
    let mut text = match step.length {
        Length::Lap => "lap".to_string(),
        Length::Seconds(seconds) => duration_text(seconds),
    };
    text.push(' ');
    text.push_str(&target_text(step.target));
    if let Some(cadence) = step.cadence {
        if cadence.low_rpm == cadence.high_rpm {
            text.push_str(&format!(" {}rpm", cadence.low_rpm));
        } else {
            text.push_str(&format!(" {}-{}rpm", cadence.low_rpm, cadence.high_rpm));
        }
    }
    text
}

/// `1h5m`, `12m`, `1m30s`, `30s`.
pub fn duration_text(seconds: u32) -> String {
    let (h, m, s) = (seconds / 3600, seconds % 3600 / 60, seconds % 60);
    let mut text = String::new();
    if h > 0 {
        text.push_str(&format!("{h}h"));
    }
    if m > 0 {
        text.push_str(&format!("{m}m"));
    }
    if s > 0 || text.is_empty() {
        text.push_str(&format!("{s}s"));
    }
    text
}

/// `92%`, `88-93%`, `ramp 50-75%`, `250w`, `freeride`.
pub fn target_text(target: Target) -> String {
    let range = |range: PowerRange| match range {
        PowerRange::PercentFtp(a, b) => format!("{a}-{b}%"),
        PowerRange::Watts(a, b) => format!("{a}-{b}w"),
    };
    match target {
        Target::Steady(Power::PercentFtp(p)) => format!("{p}%"),
        Target::Steady(Power::Watts(w)) => format!("{w}w"),
        Target::Band(r) => range(r),
        Target::Ramp(r) => format!("ramp {}", range(r)),
        Target::FreeRide => "freeride".to_string(),
    }
}

#[cfg(test)]
#[path = "shorthand_tests.rs"]
mod tests;
