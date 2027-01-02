use std::backtrace::Backtrace;
use std::cell::RefCell;
use std::fs;
use std::panic::{AssertUnwindSafe, PanicHookInfo};
use std::path::PathBuf;
use std::sync::{Mutex, Once, OnceLock};
use std::time::{SystemTime, UNIX_EPOCH};

/// Structured diagnostic report produced whenever a panic is captured on any thread.
#[derive(Debug, Clone)]
pub struct CrashReport {
    pub context: Option<String>,
    pub thread: String,
    pub location: String,
    pub message: String,
    pub backtrace: String,
    pub log_path: Option<PathBuf>,
    pub full_text: String,
}

static HOOK_INSTALLED: Once = Once::new();
static PENDING_REPORTS: OnceLock<Mutex<Vec<CrashReport>>> = OnceLock::new();

thread_local! {
    static GUARD_STACK: RefCell<Vec<String>> = const { RefCell::new(Vec::new()) };
}

fn pending_reports() -> &'static Mutex<Vec<CrashReport>> {
    PENDING_REPORTS.get_or_init(|| Mutex::new(Vec::new()))
}

struct GuardToken;

impl Drop for GuardToken {
    fn drop(&mut self) {
        GUARD_STACK.with(|s| {
            let _ = s.borrow_mut().pop();
        });
    }
}

/// Returns `%APPDATA%\yare\crash-latest.log` on Windows or `~/.config/yare/crash-latest.log` on Linux.
/// Stores strictly diagnostic panic metadata & stacktraces (never remote source files or credentials).
pub fn crash_log_path() -> Option<PathBuf> {
    let cfg = yare_remote::config_path().ok()?;
    Some(cfg.parent()?.join("crash-latest.log"))
}

/// Installs the process-wide panic hook once at startup.
///
/// - Always captures full backtrace (even without `RUST_BACKTRACE=1`), exact `file:line:col`,
///   thread name, and guarded context.
/// - Persists the latest report to `crash-latest.log` next to `config.toml` and queues it for
///   the in-app diagnostic modal.
/// - If an unguarded fatal panic unwinds on the main thread, displays a native OS error dialog
///   so Windows GUI builds (`windows_subsystem = "windows"`) never vanish silently.
pub fn install_panic_hook() {
    HOOK_INSTALLED.call_once(|| {
        std::panic::set_hook(Box::new(|info| {
            handle_panic(info);
        }));
    });
}

fn handle_panic(info: &PanicHookInfo<'_>) {
    let message = extract_panic_message(info);
    let location = info
        .location()
        .map(|l| format!("{}:{}:{}", l.file(), l.line(), l.column()))
        .unwrap_or_else(|| "<unknown location>".to_string());
    let thread = std::thread::current()
        .name()
        .unwrap_or("unnamed")
        .to_string();
    let (in_guarded, context) = GUARD_STACK.with(|s| {
        let borrow = s.borrow();
        (!borrow.is_empty(), borrow.last().cloned())
    });
    let backtrace = Backtrace::force_capture().to_string();
    let epoch_secs = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|d| d.as_secs())
        .unwrap_or(0);

    let log_path = crash_log_path();
    let mut full_text = String::with_capacity(1024 + backtrace.len());
    full_text.push_str(&format!(
        "yare v{} ({} {})\n",
        env!("CARGO_PKG_VERSION"),
        std::env::consts::OS,
        std::env::consts::ARCH
    ));
    full_text.push_str(&format!("Timestamp (unix): {epoch_secs}\n"));
    full_text.push_str(&format!("Thread: {thread}\n"));
    if let Some(ctx) = &context {
        full_text.push_str(&format!("Context: {ctx}\n"));
    }
    full_text.push_str(&format!("Location: {location}\n"));
    full_text.push_str(&format!("Message: {message}\n"));
    if let Some(p) = &log_path {
        full_text.push_str(&format!("Log file: {}\n", p.display()));
    }
    full_text.push_str("\nBacktrace:\n");
    full_text.push_str(&backtrace);

    if let Some(path) = &log_path {
        if let Some(parent) = path.parent() {
            let _ = fs::create_dir_all(parent);
        }
        let _ = fs::write(path, &full_text);
    }

    eprintln!("\n=== yare panic captured ===\n{full_text}");
    tracing::error!("panic captured at {location} ({thread}): {message}");

    let report = CrashReport {
        context,
        thread: thread.clone(),
        location: location.clone(),
        message: message.clone(),
        backtrace,
        log_path: log_path.clone(),
        full_text,
    };

    if let Ok(mut guard) = pending_reports().lock() {
        if guard.len() >= 16 {
            guard.remove(0);
        }
        guard.push(report);
    }

    // Only block with a native OS error dialog on unguarded fatal panics on the main thread.
    if !in_guarded && thread == "main" {
        let log_hint = log_path
            .as_ref()
            .map(|p| format!("\n\nFull crash log saved to:\n{}", p.display()))
            .unwrap_or_default();
        let body = format!(
            "yare encountered an unexpected error and had to close.\n\nLocation: {location}\nError: {message}{log_hint}"
        );
        show_fatal_dialog("yare — Unexpected Error", &body);
    }
}

fn extract_panic_message(info: &PanicHookInfo<'_>) -> String {
    if let Some(s) = info.payload().downcast_ref::<&str>() {
        (*s).to_string()
    } else if let Some(s) = info.payload().downcast_ref::<String>() {
        s.clone()
    } else {
        "non-string panic payload".to_string()
    }
}

/// Runs `f` inside a panic boundary tagged with `context`.
///
/// If `f` panics, the panic is caught cleanly (preventing app crash), written to `crash-latest.log`,
/// and queued for the in-app Error Diagnostic modal.
pub fn run_guarded<T>(context: impl Into<String>, f: impl FnOnce() -> T) -> Option<T> {
    let ctx = context.into();
    GUARD_STACK.with(|s| s.borrow_mut().push(ctx));
    let _token = GuardToken;
    std::panic::catch_unwind(AssertUnwindSafe(f)).ok()
}

/// Drains all newly captured panic reports for display in the in-app Error Diagnostic modal.
pub fn take_pending_reports() -> Vec<CrashReport> {
    match pending_reports().lock() {
        Ok(mut guard) => std::mem::take(&mut *guard),
        Err(poisoned) => std::mem::take(&mut *poisoned.into_inner()),
    }
}

/// Writes a startup/runtime fatal error message to `crash-latest.log` and displays a native OS dialog.
pub fn report_fatal_error(title: &str, err_detail: &str) {
    let log_path = crash_log_path();
    let full = format!(
        "yare v{} ({} {})\nFatal Error: {title}\n{err_detail}\n",
        env!("CARGO_PKG_VERSION"),
        std::env::consts::OS,
        std::env::consts::ARCH
    );
    if let Some(path) = &log_path {
        if let Some(parent) = path.parent() {
            let _ = fs::create_dir_all(parent);
        }
        let _ = fs::write(path, &full);
    }
    eprintln!("{full}");
    let log_hint = log_path
        .as_ref()
        .map(|p| format!("\n\nLog saved to:\n{}", p.display()))
        .unwrap_or_default();
    show_fatal_dialog(title, &format!("{err_detail}{log_hint}"));
}

// =============================================================================
// Platform-isolated native error dialog adapter
// =============================================================================

#[cfg(windows)]
pub fn show_fatal_dialog(title: &str, body: &str) {
    let _ = rfd::MessageDialog::new()
        .set_level(rfd::MessageLevel::Error)
        .set_title(title)
        .set_description(body)
        .set_buttons(rfd::MessageButtons::Ok)
        .show();
}

#[cfg(not(windows))]
pub fn show_fatal_dialog(title: &str, body: &str) {
    // Best-effort desktop dialog on Linux/macOS; stderr + crash-latest.log always capture details.
    if std::env::var_os("DISPLAY").is_none() && std::env::var_os("WAYLAND_DISPLAY").is_none() {
        return;
    }
    let _ = std::process::Command::new("zenity")
        .args(["--error", "--no-markup", &format!("--title={title}"), &format!("--text={body}")])
        .status()
        .or_else(|_| {
            std::process::Command::new("kdialog")
                .args(["--title", title, "--error", body])
                .status()
        });
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn run_guarded_catches_panic_and_records_structured_report() {
        install_panic_hook();
        let _ = take_pending_reports();

        let res: Option<i32> = run_guarded("unit-test-guard", || {
            panic!("synthetic plugin boom");
        });
        assert!(res.is_none());

        let reports = take_pending_reports();
        let found = reports
            .iter()
            .find(|r| r.context.as_deref() == Some("unit-test-guard"))
            .expect("expected captured CrashReport for unit-test-guard");
        assert!(found.message.contains("synthetic plugin boom"));
        assert!(found.location.contains("crash.rs"));
        assert!(found.full_text.contains("Backtrace:"));
    }
}
