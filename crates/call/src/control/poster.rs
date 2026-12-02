use std::collections::BTreeSet;

#[cfg(target_os = "macos")]
use super::keycode;
use super::{Area, InputEvent, Rect};

/// Posts one controller's input on this computer, remembering what their input holds down (mouse
/// buttons, keys), so a drag is a drag and a shortcut is a shortcut. [`Poster::release_all`] lets
/// go of everything it still holds; the hub calls it whenever control ends.
#[derive(Debug, Default)]
pub(crate) struct Poster {
    /// Mouse buttons held, by button number (0 left, 1 middle, 2 right).
    buttons: [bool; 3],
    /// Modifier keys held, as macOS event flags.
    flags: u64,
    /// The last point the pointer was posted at.
    at: Option<(f64, f64)>,
    /// Keys held, by their code.
    keys: BTreeSet<String>,
}

/// The macOS event flag of a modifier key, by its code.
fn modifier(code: &str) -> Option<u64> {
    Some(match code {
        "ShiftLeft" | "ShiftRight" => 0x0002_0000,
        "ControlLeft" | "ControlRight" => 0x0004_0000,
        "AltLeft" | "AltRight" => 0x0008_0000,
        "MetaLeft" | "MetaRight" => 0x0010_0000,
        "CapsLock" => 0x0001_0000,
        _ => return None,
    })
}

/// A point of the shared picture (fractions) on the screen, kept inside the shared area.
fn place(area: &Area, x: f64, y: f64) -> (f64, f64) {
    let Rect { x: left, y: top, width, height } = area.rect;
    (left + x.clamp(0.0, 1.0) * (width - 1.0).max(0.0), top + y.clamp(0.0, 1.0) * (height - 1.0).max(0.0))
}

impl Poster {
    /// Posts `event` inside `area`. Pointer input on one of `own` (this app's windows) is dropped;
    /// with one window shared, keys go to that window's app alone. `false` when nothing was posted.
    pub(crate) fn post(&mut self, event: &InputEvent, area: &Area, own: &[Rect]) -> bool {
        #[cfg(target_os = "macos")]
        {
            use core_graphics::event::{CGEvent, CGEventFlags, CGEventTapLocation, CGEventType, CGMouseButton, ScrollEventUnit};
            use core_graphics::event_source::{CGEventSource, CGEventSourceStateID};
            use core_graphics::geometry::CGPoint;

            let source = || CGEventSource::new(CGEventSourceStateID::Private).ok();
            let on_own = |(x, y): (f64, f64)| own.iter().any(|rect| rect.contains(x, y));
            let button_of = |button: u8| match button {
                2 => (CGMouseButton::Right, CGEventType::RightMouseDown, CGEventType::RightMouseUp, CGEventType::RightMouseDragged),
                1 => (CGMouseButton::Center, CGEventType::OtherMouseDown, CGEventType::OtherMouseUp, CGEventType::OtherMouseDragged),
                _ => (CGMouseButton::Left, CGEventType::LeftMouseDown, CGEventType::LeftMouseUp, CGEventType::LeftMouseDragged),
            };
            let flags = CGEventFlags::from_bits_truncate(self.flags);
            match event {
                InputEvent::Move { x, y } => {
                    let point = place(area, *x, *y);
                    if on_own(point) {
                        return false;
                    }
                    let held = self.buttons.iter().position(|held| *held);
                    let (button, kind) = match held {
                        Some(index) => {
                            let (button, _, _, dragged) = button_of(index as u8);
                            (button, dragged)
                        }
                        None => (CGMouseButton::Left, CGEventType::MouseMoved),
                    };
                    let Some(made) = source().and_then(|source| CGEvent::new_mouse_event(source, kind, CGPoint::new(point.0, point.1), button).ok()) else { return false };
                    made.set_flags(flags);
                    made.post(CGEventTapLocation::HID);
                    self.at = Some(point);
                    true
                }
                InputEvent::Down { x, y, button } | InputEvent::Up { x, y, button } => {
                    let down = matches!(event, InputEvent::Down { .. });
                    let point = place(area, *x, *y);
                    // A press never starts on this app's windows; a release always lets go.
                    if down && on_own(point) {
                        return false;
                    }
                    let index = usize::from((*button).min(2));
                    let (which, pressed, released, _) = button_of(*button);
                    let Some(made) = source().and_then(|source| CGEvent::new_mouse_event(source, if down { pressed } else { released }, CGPoint::new(point.0, point.1), which).ok()) else {
                        return false;
                    };
                    made.set_flags(flags);
                    made.post(CGEventTapLocation::HID);
                    self.buttons[index] = down;
                    self.at = Some(point);
                    true
                }
                InputEvent::Wheel { x, y, dx, dy } => {
                    let point = place(area, *x, *y);
                    if on_own(point) {
                        return false;
                    }
                    // A client's wheel goes down for positive y; macOS scrolls up for positive values.
                    let vertical = (-dy).round().clamp(f64::from(i32::MIN), f64::from(i32::MAX)) as i32;
                    let horizontal = (-dx).round().clamp(f64::from(i32::MIN), f64::from(i32::MAX)) as i32;
                    let Some(made) = source().and_then(|source| CGEvent::new_scroll_event(source, ScrollEventUnit::PIXEL, 2, vertical, horizontal, 0).ok()) else { return false };
                    made.set_location(CGPoint::new(point.0, point.1));
                    made.set_flags(flags);
                    made.post(CGEventTapLocation::HID);
                    true
                }
                InputEvent::Key { code, down } => {
                    let Some(key) = keycode(code) else { return false };
                    if let Some(bit) = modifier(code) {
                        if *down { self.flags |= bit } else { self.flags &= !bit }
                    }
                    if *down {
                        self.keys.insert(code.clone());
                    } else {
                        self.keys.remove(code);
                    }
                    let Some(made) = source().and_then(|source| CGEvent::new_keyboard_event(source, key, *down).ok()) else { return false };
                    made.set_flags(CGEventFlags::from_bits_truncate(self.flags));
                    match area.pid {
                        Some(pid) => made.post_to_pid(pid),
                        None => made.post(CGEventTapLocation::HID),
                    }
                    true
                }
            }
        }
        #[cfg(not(target_os = "macos"))]
        {
            let _ = (event, area, own, place, modifier);
            false
        }
    }

    /// Lets go of every button and modifier this controller's input still holds.
    pub(crate) fn release_all(&mut self, area: &Area) {
        let (x, y) = self.at.map_or((0.5, 0.5), |(x, y)| ((x - area.rect.x) / area.rect.width.max(1.0), (y - area.rect.y) / area.rect.height.max(1.0)));
        for button in 0..3u8 {
            if self.buttons[usize::from(button)] {
                self.post(&InputEvent::Up { x, y, button }, area, &[]);
            }
        }
        let held: Vec<String> = self.keys.iter().cloned().collect();
        for code in held {
            self.post(&InputEvent::Key { code, down: false }, area, &[]);
        }
        self.flags = 0;
    }
}
