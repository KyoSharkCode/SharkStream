//! A single running copy of SharkStream: two would write the same settings and
//! scenes. A second copy asks the first one to show its window and ends.

use std::sync::atomic::{AtomicBool, Ordering};

/// Set when another copy asks this one to show its window.
static SHOW: AtomicBool = AtomicBool::new(false);

/// Whether another copy asked for the window since the last call.
pub fn show_requested() -> bool {
    SHOW.swap(false, Ordering::Relaxed)
}

#[cfg(windows)]
mod imp {
    use super::*;
    use eframe::egui;
    use windows_sys::Win32::Foundation::{GetLastError, ERROR_ALREADY_EXISTS, HANDLE};
    use windows_sys::Win32::System::Threading::{
        CreateEventW, CreateMutexW, OpenEventW, SetEvent, WaitForSingleObject, EVENT_MODIFY_STATE, INFINITE,
    };
    use windows_sys::Win32::UI::WindowsAndMessaging::{AllowSetForegroundWindow, ASFW_ANY};

    const MUTEX: &str = "Local\\KyoSumiVT.SharkStream.Instancia";
    const SHOW_EVENT: &str = "Local\\KyoSumiVT.SharkStream.Mostrar";

    fn wide(text: &str) -> Vec<u16> {
        text.encode_utf16().chain(std::iter::once(0)).collect()
    }

    /// Kept for as long as SharkStream runs: it is what a second copy finds.
    pub struct Instance {
        _mutex: HANDLE,
        show_event: HANDLE,
    }

    /// `None` when SharkStream is already running: that copy has been asked to
    /// show its window.
    pub fn single() -> Option<Instance> {
        // SAFETY: plain Win32 calls with names ended in zero that live during them.
        unsafe {
            let mutex = CreateMutexW(std::ptr::null(), 0, wide(MUTEX).as_ptr());
            if GetLastError() == ERROR_ALREADY_EXISTS {
                let event = OpenEventW(EVENT_MODIFY_STATE, 0, wide(SHOW_EVENT).as_ptr());
                if !event.is_null() {
                    // Lets the running copy come to the front.
                    AllowSetForegroundWindow(ASFW_ANY);
                    SetEvent(event);
                }
                return None;
            }
            let show_event = CreateEventW(std::ptr::null(), 0, 0, wide(SHOW_EVENT).as_ptr());
            Some(Instance { _mutex: mutex, show_event })
        }
    }

    impl Instance {
        /// Listens for other copies asking this one to show its window.
        pub fn listen(&self, ctx: egui::Context) {
            if self.show_event.is_null() {
                return;
            }
            let event = self.show_event as usize;
            std::thread::spawn(move || {
                // SAFETY: the event lives as long as the process.
                while unsafe { WaitForSingleObject(event as HANDLE, INFINITE) } == 0 {
                    SHOW.store(true, Ordering::Relaxed);
                    ctx.request_repaint();
                }
            });
        }
    }
}

#[cfg(not(windows))]
mod imp {
    pub struct Instance;

    pub fn single() -> Option<Instance> {
        Some(Instance)
    }

    impl Instance {
        pub fn listen(&self, _ctx: eframe::egui::Context) {}
    }
}

pub use imp::single;
