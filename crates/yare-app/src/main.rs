#![cfg_attr(not(debug_assertions), windows_subsystem = "windows")]

mod app;
mod fonts;
mod ui;

pub use yare_workbench::{crash, dialogs, local_fs, state};

use std::path::PathBuf;

use app::YareApp;

fn main() -> eframe::Result {
    crash::install_panic_hook();

    tracing_subscriber::fmt()
        .with_env_filter(
            tracing_subscriber::EnvFilter::try_from_default_env()
                .unwrap_or_else(|_| tracing_subscriber::EnvFilter::new("info")),
        )
        .init();

    let startup_paths: Vec<PathBuf> = std::env::args_os().skip(1).map(PathBuf::from).collect();

    let options = eframe::NativeOptions {
        renderer: eframe::Renderer::Glow,
        // Strictly disable eframe's local window-state persistence to honor zero-local-cache design.
        persist_window: false,
        viewport: egui::ViewportBuilder::default()
            .with_title("yare — Code Editor")
            .with_decorations(false)
            .with_inner_size([1360.0, 840.0])
            .with_min_inner_size([840.0, 520.0]),
        ..Default::default()
    };

    let result = eframe::run_native(
        "yare",
        options,
        Box::new(move |cc| Ok(Box::new(YareApp::new(cc, startup_paths)))),
    );
    if let Err(ref err) = result {
        crash::report_fatal_error(
            "yare — Startup Failed",
            &format!("Failed to initialize application window/renderer:\n{err}"),
        );
    }
    result
}
