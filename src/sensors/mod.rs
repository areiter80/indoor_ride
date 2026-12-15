//! Bluetooth sensors: the FTMS trainer and heart-rate straps, over the FTMS crate
//! (`crates/ftms`). btleplug is used only here and in that crate.
pub mod devices;
pub mod follow;
pub mod manager;
pub mod trainer;
pub mod types;

pub use manager::SensorManager;
pub use types::{
    ConnectionState, DiscoveredSensor, Protocol, SensorConfig, SensorError, SensorEvent,
    SensorReading, SensorState, SensorType,
};
