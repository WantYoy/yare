use std::path::{Path, PathBuf};

/// Outcome of requesting a native OS file/folder dialog.
#[derive(Debug, Clone)]
pub enum DialogOutcome {
    Selected(PathBuf),
    Cancelled,
    /// Native OS picker is unavailable (e.g., headless Linux without zenity/kdialog);
    /// callers should fall back to the in-app path prompt modal.
    #[cfg_attr(windows, allow(dead_code))]
    Unavailable,
}

#[cfg(windows)]
pub fn pick_open_file(start_dir: Option<&Path>) -> DialogOutcome {
    let mut dlg = rfd::FileDialog::new().set_title("Open File");
    if let Some(dir) = start_dir.filter(|p| p.is_dir()) {
        dlg = dlg.set_directory(dir);
    }
    match dlg.pick_file() {
        Some(p) => DialogOutcome::Selected(p),
        None => DialogOutcome::Cancelled,
    }
}

#[cfg(windows)]
pub fn pick_open_folder(start_dir: Option<&Path>) -> DialogOutcome {
    let mut dlg = rfd::FileDialog::new().set_title("Open Folder");
    if let Some(dir) = start_dir.filter(|p| p.is_dir()) {
        dlg = dlg.set_directory(dir);
    }
    match dlg.pick_folder() {
        Some(p) => DialogOutcome::Selected(p),
        None => DialogOutcome::Cancelled,
    }
}

#[cfg(windows)]
pub fn pick_save_file(start_dir: Option<&Path>, suggested_name: &str) -> DialogOutcome {
    let mut dlg = rfd::FileDialog::new()
        .set_title("Save File As")
        .set_file_name(suggested_name);
    if let Some(dir) = start_dir.filter(|p| p.is_dir()) {
        dlg = dlg.set_directory(dir);
    }
    match dlg.save_file() {
        Some(p) => DialogOutcome::Selected(p),
        None => DialogOutcome::Cancelled,
    }
}

#[cfg(windows)]
pub fn pick_extension_file(start_dir: Option<&Path>) -> DialogOutcome {
    let mut dlg = rfd::FileDialog::new()
        .set_title("Import Extension Package (.yare / .vsix)")
        .add_filter("yare / VS Code Extension (*.yare, *.vsix)", &["yare", "vsix"]);
    if let Some(dir) = start_dir.filter(|p| p.is_dir()) {
        dlg = dlg.set_directory(dir);
    }
    match dlg.pick_file() {
        Some(p) => DialogOutcome::Selected(p),
        None => DialogOutcome::Cancelled,
    }
}

#[cfg(not(windows))]
fn run_linux_dialog(program: &str, args: &[String]) -> Option<DialogOutcome> {
    let output = std::process::Command::new(program).args(args).output().ok()?;
    if output.status.success() {
        let raw = String::from_utf8_lossy(&output.stdout).trim().to_string();
        if raw.is_empty() {
            Some(DialogOutcome::Cancelled)
        } else {
            Some(DialogOutcome::Selected(PathBuf::from(raw)))
        }
    } else {
        Some(DialogOutcome::Cancelled)
    }
}

#[cfg(not(windows))]
pub fn pick_open_file(start_dir: Option<&Path>) -> DialogOutcome {
    let mut z_args = vec!["--file-selection".to_string(), "--title=Open File".to_string()];
    if let Some(dir) = start_dir.filter(|p| p.is_dir()) {
        z_args.push(format!("--filename={}/", dir.display()));
    }
    if let Some(res) = run_linux_dialog("zenity", &z_args) {
        return res;
    }

    let k_start = start_dir
        .filter(|p| p.is_dir())
        .map(|p| p.to_string_lossy().into_owned())
        .unwrap_or_else(|| ".".to_string());
    if let Some(res) = run_linux_dialog(
        "kdialog",
        &["--getopenfilename".to_string(), k_start],
    ) {
        return res;
    }

    DialogOutcome::Unavailable
}

#[cfg(not(windows))]
pub fn pick_open_folder(start_dir: Option<&Path>) -> DialogOutcome {
    let mut z_args = vec![
        "--file-selection".to_string(),
        "--directory".to_string(),
        "--title=Open Folder".to_string(),
    ];
    if let Some(dir) = start_dir.filter(|p| p.is_dir()) {
        z_args.push(format!("--filename={}/", dir.display()));
    }
    if let Some(res) = run_linux_dialog("zenity", &z_args) {
        return res;
    }

    let k_start = start_dir
        .filter(|p| p.is_dir())
        .map(|p| p.to_string_lossy().into_owned())
        .unwrap_or_else(|| ".".to_string());
    if let Some(res) = run_linux_dialog(
        "kdialog",
        &["--getexistingdirectory".to_string(), k_start],
    ) {
        return res;
    }

    DialogOutcome::Unavailable
}

#[cfg(not(windows))]
pub fn pick_save_file(start_dir: Option<&Path>, suggested_name: &str) -> DialogOutcome {
    let initial = match start_dir.filter(|p| p.is_dir()) {
        Some(dir) => dir.join(suggested_name).to_string_lossy().into_owned(),
        None => suggested_name.to_string(),
    };
    let z_args = vec![
        "--file-selection".to_string(),
        "--save".to_string(),
        "--confirm-overwrite".to_string(),
        "--title=Save File As".to_string(),
        format!("--filename={initial}"),
    ];
    if let Some(res) = run_linux_dialog("zenity", &z_args) {
        return res;
    }

    if let Some(res) = run_linux_dialog(
        "kdialog",
        &["--getsavefilename".to_string(), initial],
    ) {
        return res;
    }

    DialogOutcome::Unavailable
}

#[cfg(not(windows))]
pub fn pick_extension_file(start_dir: Option<&Path>) -> DialogOutcome {
    let mut z_args = vec![
        "--file-selection".to_string(),
        "--title=Import Extension Package (.yare / .vsix)".to_string(),
        "--file-filter=Extension Packages (*.yare, *.vsix) | *.yare *.vsix".to_string(),
    ];
    if let Some(dir) = start_dir.filter(|p| p.is_dir()) {
        z_args.push(format!("--filename={}/", dir.display()));
    }
    if let Some(res) = run_linux_dialog("zenity", &z_args) {
        return res;
    }

    let k_start = start_dir
        .filter(|p| p.is_dir())
        .map(|p| p.to_string_lossy().into_owned())
        .unwrap_or_else(|| ".".to_string());
    if let Some(res) = run_linux_dialog(
        "kdialog",
        &[
            "--getopenfilename".to_string(),
            k_start,
            "*.yare *.vsix|Extension Package".to_string(),
        ],
    ) {
        return res;
    }

    DialogOutcome::Unavailable
}
