use std::path::PathBuf;
use std::sync::Arc;

use egui::{FontData, FontDefinitions, FontFamily};

/// Registers a lightweight native OS monospace code font (~200-400 KB) for crisp code alignment.
/// CJK and extended Unicode glyphs are resolved lazily via memory-mapped OS fallback
/// (`egui_system_font_provider` using DirectWrite on Windows and fontconfig on Linux),
/// avoiding eager multi-megabyte TTC font copies in RAM.
pub fn configure_fonts(ctx: &egui::Context) {
    let mut defs = FontDefinitions::default();

    if let Some((name, bytes)) = load_first_existing(&monospace_candidates()) {
        defs.font_data
            .insert(name.clone(), Arc::new(FontData::from_owned(bytes)));
        defs.families
            .entry(FontFamily::Monospace)
            .or_default()
            .insert(0, name);
    }

    ctx.set_fonts(defs);
}

fn load_first_existing(candidates: &[(&str, PathBuf)]) -> Option<(String, Vec<u8>)> {
    for (name, path) in candidates {
        if path.exists()
            && let Ok(bytes) = std::fs::read(path)
        {
            tracing::info!(
                "loaded system monospace font `{name}` ({} KB) from {}",
                bytes.len() / 1024,
                path.display()
            );
            return Some(((*name).to_string(), bytes));
        }
    }
    None
}

#[cfg(windows)]
fn win_fonts_dir() -> PathBuf {
    std::env::var_os("WINDIR")
        .map(PathBuf::from)
        .unwrap_or_else(|| PathBuf::from(r"C:\Windows"))
        .join("Fonts")
}

#[cfg(windows)]
fn monospace_candidates() -> Vec<(&'static str, PathBuf)> {
    let dir = win_fonts_dir();
    vec![
        ("cascadia-mono", dir.join("CascadiaMono.ttf")),
        ("cascadia-code", dir.join("CascadiaCode.ttf")),
        ("consolas", dir.join("consola.ttf")),
        ("lucida-console", dir.join("lucon.ttf")),
    ]
}

#[cfg(not(windows))]
fn monospace_candidates() -> Vec<(&'static str, PathBuf)> {
    vec![
        (
            "jetbrains-mono",
            PathBuf::from("/usr/share/fonts/truetype/jetbrains-mono/JetBrainsMono-Regular.ttf"),
        ),
        (
            "dejavu-mono",
            PathBuf::from("/usr/share/fonts/truetype/dejavu/DejaVuSansMono.ttf"),
        ),
        (
            "liberation-mono",
            PathBuf::from("/usr/share/fonts/truetype/liberation/LiberationMono-Regular.ttf"),
        ),
        (
            "ubuntu-mono",
            PathBuf::from("/usr/share/fonts/truetype/ubuntu/UbuntuMono-R.ttf"),
        ),
        (
            "noto-mono",
            PathBuf::from("/usr/share/fonts/truetype/noto/NotoSansMono-Regular.ttf"),
        ),
    ]
}
