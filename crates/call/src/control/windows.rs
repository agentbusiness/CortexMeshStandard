// The window list is read through Core Graphics; each value is checked before it is used.
#![allow(unsafe_code)]

use core_foundation::array::CFArray;
use core_foundation::base::{CFType, TCFType};
use core_foundation::dictionary::CFDictionary;
use core_foundation::number::CFNumber;
use core_foundation::string::CFString;
use core_graphics::geometry::CGRect;
use core_graphics::window::{copy_window_info, kCGWindowBounds, kCGWindowNumber, kCGWindowOwnerPID};

use super::Rect;

/// One window as macOS lists it.
pub(super) struct Window {
    pub id: u32,
    pub pid: i32,
    pub rect: Rect,
}

/// The windows macOS lists for `option` relative to `relative`.
/// A window whose number, owner or area cannot be read is left out.
pub(super) fn windows(option: u32, relative: u32) -> Vec<Window> {
    let Some(list) = copy_window_info(option, relative) else { return Vec::new() };
    // SAFETY: the list holds one dictionary per window, as Core Graphics documents.
    let list: CFArray<CFDictionary<CFString, CFType>> = unsafe { CFArray::wrap_under_get_rule(list.as_concrete_TypeRef() as _) };
    // SAFETY: the keys are Core Graphics' own constant strings.
    let key = |raw| unsafe { CFString::wrap_under_get_rule(raw) };
    list.iter()
        .filter_map(|entry| {
            let number = |name| entry.find(key(name)).and_then(|value| value.downcast::<CFNumber>()).and_then(|number| number.to_i64());
            // SAFETY: reading Core Graphics' constant key strings.
            let (id_key, pid_key, bounds_key) = unsafe { (kCGWindowNumber, kCGWindowOwnerPID, kCGWindowBounds) };
            let id = u32::try_from(number(id_key)?).ok()?;
            let pid = i32::try_from(number(pid_key)?).ok()?;
            let bounds = entry.find(key(bounds_key)).and_then(|value| value.downcast::<CFDictionary>()).and_then(|dict| CGRect::from_dict_representation(&dict))?;
            Some(Window { id, pid, rect: Rect { x: bounds.origin.x, y: bounds.origin.y, width: bounds.size.width, height: bounds.size.height } })
        })
        .collect()
}
