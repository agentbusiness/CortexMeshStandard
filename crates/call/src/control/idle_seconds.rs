// macOS is asked through its C interface; the call only reads a counter.
#![allow(unsafe_code)]

/// How long ago the participant last used this computer's own mouse, trackpad or keyboard, in seconds.
/// Input posted for someone in control does not count (it is posted at the HID tap, which this
/// counter does not see). Infinite where it cannot be read.
pub(crate) fn idle_seconds() -> f64 {
    #[cfg(target_os = "macos")]
    {
        #[link(name = "CoreGraphics", kind = "framework")]
        unsafe extern "C" {
            fn CGEventSourceSecondsSinceLastEventType(source: i32, event_type: u32) -> f64;
        }
        // The hardware's own state (kCGEventSourceStateHIDSystemState = 1), any kind of input.
        // SAFETY: a plain query with constant arguments.
        unsafe { CGEventSourceSecondsSinceLastEventType(1, u32::MAX) }
    }
    #[cfg(not(target_os = "macos"))]
    {
        f64::INFINITY
    }
}
