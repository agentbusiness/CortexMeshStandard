// macOS is asked through its C interface; the call takes no arguments and only reads.
#![allow(unsafe_code)]

/// Whether this computer can post another participant's input: on macOS, whether the app holds
/// Accessibility permission (without it macOS drops posted input without a word). Never elsewhere.
pub(crate) fn may_post() -> bool {
    #[cfg(target_os = "macos")]
    {
        #[link(name = "ApplicationServices", kind = "framework")]
        unsafe extern "C" {
            fn AXIsProcessTrusted() -> bool;
        }
        // SAFETY: a plain query of the process's own permission.
        unsafe { AXIsProcessTrusted() }
    }
    #[cfg(not(target_os = "macos"))]
    {
        false
    }
}
