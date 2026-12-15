//! Desktop entry point.

use std::sync::Mutex;

use eframe::egui;
use rustride::storage::config::get_data_dir;
use rustride::storage::local::{create_log_file, LOG_FILE};
use tracing_subscriber::{layer::SubscriberExt, util::SubscriberInitExt, EnvFilter};

mod app;

fn main() {
    // The log goes to the Terminal and to last-run.log in the app-data folder; the run
    // before's is kept as previous-run.log. The FTMS crate's and btleplug's `log` records
    // reach it through tracing-subscriber's `tracing-log` feature.
    let log_file = create_log_file(&get_data_dir());
    let file_layer = log_file.as_ref().ok().and_then(|file| {
        let file = file.try_clone().ok()?;
        Some(
            tracing_subscriber::fmt::layer()
                .with_ansi(false)
                .with_writer(Mutex::new(file)),
        )
    });
    tracing_subscriber::registry()
        .with(EnvFilter::try_from_default_env().unwrap_or_else(|_| EnvFilter::new("info")))
        .with(tracing_subscriber::fmt::layer())
        .with(file_layer)
        .init();

    tracing::info!("Starting v{}", env!("CARGO_PKG_VERSION"));
    match &log_file {
        Ok(_) => tracing::info!("Logging to {}", get_data_dir().join(LOG_FILE).display()),
        Err(e) => tracing::warn!("No log file: {e}"),
    }

    if let Err(e) = run_gui() {
        eprintln!("Error running the app: {e}");
        std::process::exit(1);
    }
}

fn run_gui() -> eframe::Result<()> {
    let options = eframe::NativeOptions {
        viewport: egui::ViewportBuilder::default()
            .with_inner_size([1280.0, 800.0])
            .with_min_inner_size([800.0, 600.0])
            .with_title("Indoor Ride"),
        ..Default::default()
    };

    eframe::run_native(
        "Indoor Ride",
        options,
        Box::new(|cc| Ok(Box::new(app::RustRideApp::new(cc)))),
    )
}
