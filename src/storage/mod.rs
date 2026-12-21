//! Storage module for database and configuration.
pub mod config;
pub mod data_folder;
pub mod database;
pub mod ftp_history;
pub mod key_map;
pub mod local;
pub mod plan_links;
pub mod ride_files;
pub mod ride_history;
pub mod safe_write;
pub mod schema;
pub mod settings;
pub mod uploads;
pub mod workout_edit;
pub mod workout_files;

pub use config::{AppConfig, DashboardLayout, MetricType, Theme, UiSettings, Units, UserProfile};
pub use database::{Database, DatabaseError};

// Competitive features storage (Feature 010)
