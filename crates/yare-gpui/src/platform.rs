use std::rc::Rc;

use gpui::{Application, Platform};

/// Creates the native desktop GPUI [`Platform`] backend for the current OS.
///
/// Desktop platform selection lives exclusively in this thin adapter module so core editor and
/// workbench views remain 100% OS-agnostic (Linux X11/Wayland, Windows DX11, macOS Metal).
pub fn current_platform(headless: bool) -> Rc<dyn Platform> {
    #[cfg(all(
        any(target_os = "linux", target_os = "freebsd"),
        not(target_env = "ohos")
    ))]
    {
        gpui_platform_linux::current_platform(headless)
    }

    #[cfg(target_os = "windows")]
    {
        Rc::new(
            gpui_platform_windows::WindowsPlatform::new(headless)
                .expect("failed to initialize GPUI Windows platform"),
        )
    }

    #[cfg(target_os = "macos")]
    {
        Rc::new(gpui_platform_macos::MacPlatform::new(headless))
    }

    #[cfg(not(any(
        all(
            any(target_os = "linux", target_os = "freebsd"),
            not(target_env = "ohos")
        ),
        target_os = "windows",
        target_os = "macos"
    )))]
    {
        let _ = headless;
        panic!("unsupported GPUI desktop target OS")
    }
}

pub fn application() -> Application {
    Application::with_platform(current_platform(false))
}
