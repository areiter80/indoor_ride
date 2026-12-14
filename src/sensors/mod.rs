//! Bluetooth sensors: FTMS trainers, cycling power meters and heart-rate straps.
pub mod ftms;
pub mod manager;
pub mod reconnection;
pub mod trainer;
pub mod types;

pub use manager::SensorManager;
pub use reconnection::{ExponentialBackoff, ExponentialBackoffConfig};
pub use types::{
    ConnectionState, DiscoveredSensor, Protocol, SensorConfig, SensorError, SensorEvent,
    SensorReading, SensorState, SensorType,
};
