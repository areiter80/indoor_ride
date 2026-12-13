//! Desktop entry point.

use eframe::egui;
use tracing_subscriber::{layer::SubscriberExt, util::SubscriberInitExt, EnvFilter};

mod app;

fn main() {
    tracing_subscriber::registry()
        .with(EnvFilter::try_from_default_env().unwrap_or_else(|_| EnvFilter::new("info")))
        .with(tracing_subscriber::fmt::layer())
        .init();

    tracing::info!("Starting v{}", env!("CARGO_PKG_VERSION"));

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
