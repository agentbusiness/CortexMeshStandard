//! Control of a shared screen (`docs/calls.md`, *Control*): another participant in the call
//! uses the sharer's pointer and keys on what is shared, after the sharer allowed it.
//!
//! Everything here runs on the sharer's computer, which alone decides: the call's hub keeps the
//! grant, and these functions find the shared area and post the input. macOS posts it at the
//! hardware level (`CGEventPost` at the HID tap): input posted there does not count as the
//! participant's own, so their own mouse or key, read from the hardware's idle time, takes control back
//! at once. Pointer input lands only inside the shared
//! area and never on this app's own windows; with one window shared, keys go to that window's app
//! alone. Elsewhere than macOS, control is refused.

mod idle_seconds;
#[cfg(target_os = "macos")]
mod keycode;
mod may_post;
mod own_windows;
mod poster;
mod share_area;
#[cfg(target_os = "macos")]
mod windows;

pub(crate) use idle_seconds::idle_seconds;
pub(crate) use may_post::may_post;
pub(crate) use own_windows::own_windows;
pub(crate) use poster::Poster;
pub(crate) use share_area::share_area;

#[cfg(target_os = "macos")]
use keycode::keycode;
#[cfg(target_os = "macos")]
use windows::{Window, windows};

use serde::{Deserialize, Serialize};

/// One input of the participant in control, as their client sends it. Positions are fractions of the
/// shared picture (0 to 1, from its top left); wheel distances are in pixels.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(tag = "type", rename_all = "snake_case")]
pub(crate) enum InputEvent {
    Move { x: f64, y: f64 },
    Down { x: f64, y: f64, button: u8 },
    Up { x: f64, y: f64, button: u8 },
    Wheel { x: f64, y: f64, dx: f64, dy: f64 },
    Key { code: String, down: bool },
}

/// An area of the screen in global points, from its top left.
#[derive(Debug, Clone, Copy, PartialEq, Serialize, Deserialize)]
pub(crate) struct Rect {
    pub x: f64,
    pub y: f64,
    pub width: f64,
    pub height: f64,
}

impl Rect {
    #[cfg_attr(not(target_os = "macos"), allow(dead_code))]
    pub(crate) fn contains(&self, x: f64, y: f64) -> bool {
        x >= self.x && y >= self.y && x < self.x + self.width && y < self.y + self.height
    }
}

/// What a share covers: a display, or one window and the process that owns it.
#[cfg_attr(not(target_os = "macos"), allow(dead_code))]
#[derive(Debug, Clone, Copy, PartialEq)]
pub(crate) struct Area {
    pub rect: Rect,
    /// The app a shared window belongs to; keys go to it alone. `None` for a whole display.
    pub pid: Option<i32>,
}
