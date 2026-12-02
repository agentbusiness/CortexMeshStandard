use super::Area;

/// The area a share covers now, from its desktop capture id: `screen:<display>:<n>` is that
/// display, `window:<window>:<n>` that window where it is now, with the app that owns it. `None`
/// when the display or the window is gone, the id is not one of these, or this is not macOS.
pub(crate) fn share_area(source: &str) -> Option<Area> {
    #[cfg(target_os = "macos")]
    {
        use core_graphics::display::CGDisplay;
        use core_graphics::window::kCGWindowListOptionIncludingWindow;

        use super::{Rect, Window, windows};

        let mut parts = source.split(':');
        let kind = parts.next()?;
        let id: u32 = parts.next()?.parse().ok()?;
        match kind {
            "screen" => {
                let display = CGDisplay::new(id);
                let bounds = display.bounds();
                (bounds.size.width > 0.0).then_some(Area { rect: Rect { x: bounds.origin.x, y: bounds.origin.y, width: bounds.size.width, height: bounds.size.height }, pid: None })
            }
            "window" => windows(kCGWindowListOptionIncludingWindow, id).into_iter().find(|window: &Window| window.id == id).map(|window| Area { rect: window.rect, pid: Some(window.pid) }),
            _ => None,
        }
    }
    #[cfg(not(target_os = "macos"))]
    {
        let _ = source;
        None
    }
}
