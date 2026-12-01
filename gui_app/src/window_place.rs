//! Where the window is: read when it closes, put back when it opens.
//!
//! On Windows the system keeps this itself, as a *placement*: the rectangle the window has when
//! it is not maximised, in real pixels, and whether it is maximised. That survives monitors of
//! different scales, which a size in iced's scaled pixels does not, and the system moves a
//! placement back into view when the monitor it was on has gone. Elsewhere nothing is kept, and
//! the window opens at its standard size.

use core_domain::WindowPlacement;
use iced::window::raw_window_handle::WindowHandle;

/// Smaller than this is not a window anyone chose: a damaged settings file.
const MIN_WIDTH: i32 = 480;
const MIN_HEIGHT: i32 = 320;
/// More than any desktop spans, and well inside what the system's arithmetic holds.
const MAX_EXTENT: i32 = 32_000;

/// A placement worth putting back, or `None`.
fn usable(placement: &WindowPlacement) -> Option<&WindowPlacement> {
    let sized = (MIN_WIDTH..=MAX_EXTENT).contains(&placement.width) && (MIN_HEIGHT..=MAX_EXTENT).contains(&placement.height);
    let placed = placement.x.unsigned_abs() <= MAX_EXTENT as u32 && placement.y.unsigned_abs() <= MAX_EXTENT as u32;
    (sized && placed).then_some(placement)
}

#[cfg(windows)]
mod system {
    use core_domain::WindowPlacement;
    use iced::window::raw_window_handle::{RawWindowHandle, WindowHandle};
    use windows_sys::Win32::Foundation::{HWND, RECT};
    use windows_sys::Win32::UI::WindowsAndMessaging::{
        GetWindowPlacement, SetWindowPlacement, SW_SHOWMAXIMIZED, SW_SHOWMINIMIZED, SW_SHOWNORMAL, WINDOWPLACEMENT,
        WPF_RESTORETOMAXIMIZED,
    };

    fn window(handle: WindowHandle<'_>) -> Option<HWND> {
        match handle.as_raw() {
            RawWindowHandle::Win32(handle) => Some(handle.hwnd.get() as HWND),
            _ => None,
        }
    }

    fn current(window: HWND) -> Option<WINDOWPLACEMENT> {
        let mut placement =
            WINDOWPLACEMENT { length: std::mem::size_of::<WINDOWPLACEMENT>() as u32, ..WINDOWPLACEMENT::default() };
        // SAFETY: the caller's `WindowHandle` keeps the window alive for this call, and
        // `placement` is a live, writable struct whose `length` says its size, as the call asks.
        let read = unsafe { GetWindowPlacement(window, &mut placement) };
        (read != 0).then_some(placement)
    }

    pub(super) fn read(handle: WindowHandle<'_>) -> Option<WindowPlacement> {
        let placement = current(window(handle)?)?;
        let rect = placement.rcNormalPosition;
        let show = placement.showCmd as i32;
        // A minimised window remembers what it goes back to.
        let maximised =
            show == SW_SHOWMAXIMIZED || (show == SW_SHOWMINIMIZED && placement.flags & WPF_RESTORETOMAXIMIZED != 0);
        Some(WindowPlacement {
            x: rect.left,
            y: rect.top,
            width: rect.right - rect.left,
            height: rect.bottom - rect.top,
            maximised,
        })
    }

    pub(super) fn restore(handle: WindowHandle<'_>, placement: &WindowPlacement) {
        let Some(window) = window(handle) else {
            return;
        };
        let Some(mut target) = current(window) else {
            return;
        };
        target.showCmd = if placement.maximised { SW_SHOWMAXIMIZED } else { SW_SHOWNORMAL } as u32;
        target.flags = 0;
        target.rcNormalPosition = RECT {
            left: placement.x,
            top: placement.y,
            right: placement.x + placement.width,
            bottom: placement.y + placement.height,
        };
        // Twice: moving to a monitor of another scale resizes the window on the way, so the
        // first call only gets it there and the second sets the size it had there.
        for _ in 0..2 {
            // SAFETY: as in `current`; `target` came from the system and stays alive.
            if unsafe { SetWindowPlacement(window, &target) } == 0 {
                return;
            }
        }
    }
}

#[cfg(not(windows))]
mod system {
    use core_domain::WindowPlacement;
    use iced::window::raw_window_handle::WindowHandle;

    pub(super) fn read(_handle: WindowHandle<'_>) -> Option<WindowPlacement> {
        None
    }

    pub(super) fn restore(_handle: WindowHandle<'_>, _placement: &WindowPlacement) {}
}

/// Where the window is now, or `None` when the system cannot say.
pub(crate) fn read(handle: WindowHandle<'_>) -> Option<WindowPlacement> {
    system::read(handle).filter(|placement| usable(placement).is_some())
}

/// Put the window back where it was. A placement that makes no sense is ignored.
pub(crate) fn restore(handle: WindowHandle<'_>, placement: &WindowPlacement) {
    if let Some(placement) = usable(placement) {
        system::restore(handle, placement);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn only_a_placement_someone_could_have_chosen_is_put_back() {
        let chosen = WindowPlacement { x: -1_900, y: 40, width: 1_600, height: 900, maximised: true };
        assert!(usable(&chosen).is_some(), "a monitor left of the first has negative places");
        for bad in [
            WindowPlacement { width: 0, ..chosen },
            WindowPlacement { height: -5, ..chosen },
            WindowPlacement { width: i32::MAX, ..chosen },
            WindowPlacement { x: i32::MIN, ..chosen },
            WindowPlacement { y: i32::MAX, ..chosen },
        ] {
            assert!(usable(&bad).is_none(), "{bad:?}");
        }
    }
}
