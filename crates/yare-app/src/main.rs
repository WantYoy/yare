#![cfg_attr(not(debug_assertions), windows_subsystem = "windows")]

mod elements;
mod inputs;
mod measurer;
mod model;
mod platform;
mod theme;
mod views;

use std::path::PathBuf;

use gpui::{
    App, Bounds, TitlebarOptions, WindowBounds, WindowDecorations, WindowOptions, prelude::*, px,
    size,
};
use gpui_component::{Root, TitleBar};
use yare_workbench::crash;

use crate::views::workbench_view::WorkbenchView;

fn main() {
    crash::install_panic_hook();
    tracing_subscriber::fmt()
        .with_env_filter(
            tracing_subscriber::EnvFilter::try_from_default_env()
                .unwrap_or_else(|_| tracing_subscriber::EnvFilter::new("info")),
        )
        .init();

    let startup_paths: Vec<PathBuf> = std::env::args_os().skip(1).map(PathBuf::from).collect();

    platform::application()
        .with_assets(gpui_kit_assets::Assets)
        .with_quit_mode(gpui::QuitMode::LastWindowClosed)
        .run(move |cx: &mut App| {
            gpui_component::init(cx);
            let bounds = Bounds::centered(None, size(px(1380.0), px(860.0)), cx);
            let paths = startup_paths.clone();
            let opening = cx.open_window(
                WindowOptions {
                    window_bounds: Some(WindowBounds::Windowed(bounds)),
                    window_min_size: Some(size(px(800.0), px(520.0))),
                    window_decorations: Some(WindowDecorations::Client),
                    titlebar: Some(TitlebarOptions {
                        title: Some("yare".into()),
                        ..TitleBar::title_bar_options()
                    }),
                    ..TitleBar::window_options()
                },
                move |window, cx| {
                    let workbench = cx.new(|cx| WorkbenchView::new(paths, window, cx));
                    let model_for_close = workbench.read(cx).model.clone();
                    window.on_window_should_close(cx, move |_, cx| {
                        WorkbenchView::shutdown_model(&model_for_close, cx);
                        true
                    });
                    cx.new(|cx| Root::new(workbench, window, cx))
                },
            );
            cx.spawn(async move |cx| {
                if let Err(err) = opening.await {
                    crash::report_fatal_error(
                        "yare — Startup Failed",
                        &format!("Failed to open GPUI window:\n{err}"),
                    );
                    cx.update(|cx| cx.quit());
                }
            })
            .detach();
        });
}
