//! Metrics module for training calculations and zones.
pub mod calculator;
pub mod smoothing;
pub mod workout_stats;
pub mod zones;

pub use calculator::MetricsCalculator;
pub use zones::{CadenceZones, HRZones, PowerZones, ZoneEvent, ZoneTracker, CADENCE_ZONE_COLORS};

// Re-export key analytics types for convenience
