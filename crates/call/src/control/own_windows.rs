use super::Rect;

/// The areas of this app's own windows on screen now: the process that started this one (the
/// app's window, when the engine runs in a process it started) owns them. Pointer input from
/// someone in control never lands on them, so the app's own controls stay the sharer's alone.
/// Empty when no window of the parent is on screen, and elsewhere than macOS.
pub(crate) fn own_windows() -> Vec<Rect> {
    #[cfg(target_os = "macos")]
    {
        use core_graphics::window::{kCGNullWindowID, kCGWindowListOptionOnScreenOnly};

        let app = std::os::unix::process::parent_id();
        super::windows(kCGWindowListOptionOnScreenOnly, kCGNullWindowID).into_iter().filter(|window| u32::try_from(window.pid).is_ok_and(|pid| pid == app)).map(|window| window.rect).collect()
    }
    #[cfg(not(target_os = "macos"))]
    {
        Vec::new()
    }
}
