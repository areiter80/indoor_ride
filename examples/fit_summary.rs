//! Print what a `.fit` ride file holds, for checking what the app saved:
//!
//! ```text
//! cargo run --example fit_summary -- ~/Documents/Indoor\ Ride/rides/*.fit
//! ```
//!
//! It prints the message counts, the file's header message, the first and last few
//! records, the laps and the session. Only numbers and times, nothing else from the
//! data folder.

use std::collections::BTreeMap;

use fitparser::FitDataRecord;

fn fields(record: &FitDataRecord, names: &[&str]) -> String {
    names
        .iter()
        .filter_map(|name| {
            record
                .fields()
                .iter()
                .find(|f| f.name() == *name)
                .map(|f| format!("{name}={}", f.value()))
        })
        .collect::<Vec<_>>()
        .join(" ")
}

fn main() {
    let paths: Vec<String> = std::env::args().skip(1).collect();
    if paths.is_empty() {
        eprintln!("usage: cargo run --example fit_summary -- <file.fit>...");
        std::process::exit(2);
    }
    for path in paths {
        println!("== {path}");
        summarize(&path);
        println!();
    }
}

fn summarize(path: &str) {
    let bytes = match std::fs::read(path) {
        Ok(bytes) => bytes,
        Err(e) => {
            println!("could not read it: {e}");
            return;
        }
    };
    println!("size: {} bytes", bytes.len());
    let messages = match fitparser::from_bytes(&bytes) {
        Ok(messages) => messages,
        Err(e) => {
            println!("does not decode: {e}");
            return;
        }
    };

    let mut counts: BTreeMap<String, usize> = BTreeMap::new();
    for message in &messages {
        *counts.entry(message.kind().to_string()).or_default() += 1;
    }
    println!("messages: {counts:?}");

    let of_kind = |kind: &str| -> Vec<&FitDataRecord> {
        messages
            .iter()
            .filter(|m| m.kind().to_string() == kind)
            .collect()
    };
    for file_id in of_kind("file_id") {
        println!(
            "file_id: {}",
            fields(
                file_id,
                &["type", "manufacturer", "product", "time_created"]
            )
        );
    }

    let record_fields = [
        "timestamp",
        "power",
        "cadence",
        "heart_rate",
        "enhanced_speed",
        "distance",
    ];
    let points = of_kind("record");
    let with_power = points
        .iter()
        .filter(|p| p.fields().iter().any(|f| f.name() == "power"))
        .count();
    println!("records: {} ({with_power} with power)", points.len());
    let shown = 3.min(points.len());
    for point in &points[..shown] {
        println!("  first: {}", fields(point, &record_fields));
    }
    for point in &points[points.len().saturating_sub(shown)..] {
        println!("  last:  {}", fields(point, &record_fields));
    }

    let summary = [
        "start_time",
        "timestamp",
        "total_elapsed_time",
        "total_timer_time",
        "total_distance",
        "avg_power",
        "max_power",
        "normalized_power",
        "avg_heart_rate",
        "avg_cadence",
        "num_laps",
    ];
    for lap in of_kind("lap") {
        println!("lap: {}", fields(lap, &summary));
    }
    for session in of_kind("session") {
        println!("session: {}", fields(session, &summary));
    }
    for activity in of_kind("activity") {
        println!(
            "activity: {}",
            fields(
                activity,
                &["timestamp", "local_timestamp", "total_timer_time"]
            )
        );
    }
}
