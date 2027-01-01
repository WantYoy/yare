#![cfg_attr(not(debug_assertions), windows_subsystem = "windows")]

mod app;
mod dialogs;
mod fonts;
mod local_fs;
mod state;
mod ui;

use std::path::PathBuf;

use app::YareApp;

fn main() -> eframe::Result {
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

    eframe::run_native(
        "yare",
        options,
        Box::new(move |cc| Ok(Box::new(YareApp::new(cc, startup_paths)))),
    )
}
