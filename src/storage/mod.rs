//! Storage module for database and configuration.
pub mod config;
pub mod data_folder;
pub mod database;
pub mod local;
pub mod safe_write;
pub mod schema;
pub mod settings;

pub use config::{AppConfig, DashboardLayout, MetricType, Theme, UiSettings, Units, UserProfile};
pub use database::{Database, DatabaseError};

// Competitive features storage (Feature 010)
