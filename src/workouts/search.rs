//! Searching the library: filter by folder, name, duration, TSS, IF and tag, and sort by
//! any column.
//!
//! Numbers are compared as the table shows them (TSS in whole points, IF to two places),
//! so a filter never hides a row whose shown value is inside it. A workout with nothing to
//! compare (it can't be read, or has no power target) is left out by any filter on
//! numbers or tag, and sorts last whichever way a column is sorted.

use std::cmp::Ordering;

use crate::metrics::workout_stats::{Tag, WorkoutStats};

/// One workout as the search sees it.
#[derive(Debug, Clone, Copy)]
pub struct Row<'a> {
    /// The workout's name, or its file when it can't be read.
    pub name: &'a str,
    /// Its path in `workouts/`, which also matches the text filter.
    pub path: &'a str,
    pub stats: Option<&'a WorkoutStats>,
}

/// A column the library can be sorted by.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum Column {
    #[default]
    Name,
    Duration,
    Tss,
    IntensityFactor,
    NormalizedPower,
    Tag,
}

/// A range; either end may be open.
#[derive(Debug, Clone, Copy, PartialEq, Default)]
pub struct Bounds {
    pub min: Option<f64>,
    pub max: Option<f64>,
}

impl Bounds {
    pub fn is_open(self) -> bool {
        self.min.is_none() && self.max.is_none()
    }

    fn holds(self, value: f64) -> bool {
        self.min.is_none_or(|min| value >= min) && self.max.is_none_or(|max| value <= max)
    }
}

/// What the rider is looking for, and the order to show it in.
#[derive(Debug, Clone, PartialEq, Default)]
pub struct Query {
    /// Part of the name or path, any case.
    pub text: String,
    pub minutes: Bounds,
    pub tss: Bounds,
    pub intensity_factor: Bounds,
    pub tag: Option<Tag>,
    /// Only the workouts in this folder of `workouts/` (and the folders inside it); `""`
    /// is the workouts in no folder. `None` is every workout.
    pub folder: Option<String>,
    pub sort: Column,
    pub descending: bool,
}

impl Query {
    /// A click on `column`'s header: sort by it, or turn its order round if it's already
    /// the sort.
    pub fn sort_by(&mut self, column: Column) {
        if self.sort == column {
            self.descending = !self.descending;
        } else {
            self.sort = column;
            self.descending = false;
        }
    }

    /// Whether any filter besides the text is set.
    pub fn filters_numbers(&self) -> bool {
        !(self.minutes.is_open() && self.tss.is_open() && self.intensity_factor.is_open())
            || self.tag.is_some()
    }

    fn matches(&self, row: &Row, text: &str) -> bool {
        if self
            .folder
            .as_deref()
            .is_some_and(|folder| !top_folder(row.path).eq_ignore_ascii_case(folder))
        {
            return false;
        }
        if !text.is_empty()
            && !row.name.to_lowercase().contains(text)
            && !row.path.to_lowercase().contains(text)
        {
            return false;
        }
        if !self.filters_numbers() {
            return true;
        }
        let Some(stats) = row.stats else {
            return false;
        };
        let in_range = |bounds: Bounds, value: Option<f64>| {
            bounds.is_open() || value.is_some_and(|value| bounds.holds(value))
        };
        in_range(self.minutes, Some(f64::from(stats.seconds) / 60.0))
            && in_range(self.tss, Some(shown_tss(stats)))
            && in_range(self.intensity_factor, shown_intensity_factor(stats))
            && self.tag.is_none_or(|tag| stats.tag == Some(tag))
    }
}

/// TSS as the table shows it: whole points.
pub fn shown_tss(stats: &WorkoutStats) -> f64 {
    stats.tss.round()
}

/// IF as the table shows it: two places.
pub fn shown_intensity_factor(stats: &WorkoutStats) -> Option<f64> {
    stats
        .intensity_factor
        .map(|factor| (factor * 100.0).round() / 100.0)
}

/// The folder in `workouts/` a path (relative to `workouts/`, with `/` between folders)
/// is in, or `""` for a workout in no folder.
pub fn top_folder(path: &str) -> &str {
    path.split_once('/').map_or("", |(folder, _)| folder)
}

/// The folders the rows are in, each once, sorted by name in any case. `""` (workouts in
/// no folder) comes first when there are any.
pub fn folders(rows: &[Row]) -> Vec<String> {
    let mut found: Vec<String> = Vec::new();
    for row in rows {
        let folder = top_folder(row.path);
        if !found.iter().any(|f| f.eq_ignore_ascii_case(folder)) {
            found.push(folder.to_string());
        }
    }
    found.sort_by_key(|f| (!f.is_empty(), f.to_lowercase()));
    found
}

/// The rows that match `query`, as indexes into `rows`, in its order.
pub fn search(rows: &[Row], query: &Query) -> Vec<usize> {
    let text = query.text.trim().to_lowercase();
    let mut found: Vec<usize> = (0..rows.len())
        .filter(|&i| query.matches(&rows[i], &text))
        .collect();
    found.sort_by(|&a, &b| compare(&rows[a], &rows[b], query.sort, query.descending));
    found
}

fn compare(a: &Row, b: &Row, column: Column, descending: bool) -> Ordering {
    let by_name = || {
        a.name
            .to_lowercase()
            .cmp(&b.name.to_lowercase())
            .then_with(|| a.path.cmp(b.path))
    };
    let flip = |order: Ordering| if descending { order.reverse() } else { order };
    if column == Column::Name {
        return flip(by_name());
    }
    let key = |row: &Row| -> Option<f64> {
        let stats = row.stats?;
        match column {
            Column::Name => None,
            Column::Duration => Some(f64::from(stats.seconds)),
            Column::Tss => Some(stats.tss),
            Column::IntensityFactor => stats.intensity_factor,
            Column::NormalizedPower => stats.normalized_watts,
            Column::Tag => stats.tag.map(|tag| tag as usize as f64),
        }
    };
    match (key(a), key(b)) {
        (Some(x), Some(y)) => flip(x.total_cmp(&y)).then_with(by_name),
        (Some(_), None) => Ordering::Less,
        (None, Some(_)) => Ordering::Greater,
        (None, None) => by_name(),
    }
}

/// A filter box's text as one end of a range: empty is open.
pub fn parse_bound(text: &str) -> Result<Option<f64>, String> {
    let text = text.trim();
    if text.is_empty() {
        return Ok(None);
    }
    match text.parse::<f64>() {
        Ok(value) if value.is_finite() && value >= 0.0 => Ok(Some(value)),
        _ => Err(format!("\"{text}\" isn't a number")),
    }
}

#[cfg(test)]
#[path = "search_tests.rs"]
mod tests;
