//! The preview: a child window, placed over its spot in the interface, on which
//! the engine draws the canvas directly with its own Direct3D device.
//!
//! The interface never draws there; it only says where the window goes.

use std::ffi::c_void;

use windows_sys::Win32::Foundation::{HWND, LPARAM, LRESULT, WPARAM};
use windows_sys::Win32::System::LibraryLoader::GetModuleHandleW;
use windows_sys::Win32::UI::WindowsAndMessaging::{
    CreateWindowExW, DefWindowProcW, DestroyWindow, GetWindowLongPtrW, RegisterClassW, SetWindowLongPtrW, SetWindowPos,
    ShowWindow, GWL_STYLE, HTTRANSPARENT, SWP_NOACTIVATE, SWP_NOZORDER, SW_HIDE, SW_SHOWNA, WM_ERASEBKGND,
    WM_NCHITTEST, WNDCLASSW, WS_CHILD, WS_CLIPCHILDREN, WS_VISIBLE,
};

use crate::engine::{ss_preview_create, ss_preview_destroy, ss_preview_resize, ss_preview_set_box};
use sharkstream::log;
use sharkstream::scenes::Canvas;

/// A rectangle of the window, in physical pixels.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Area {
    pub x: i32,
    pub y: i32,
    pub width: u32,
    pub height: u32,
}

pub struct Preview {
    window: HWND,
    display: *mut c_void,
    /// The box last given to the engine, not to repeat it on every frame.
    shown_box: Option<([f32; 4], bool)>,
    area: Area,
    visible: bool,
}

fn wide(text: &str) -> Vec<u16> {
    text.encode_utf16().chain(std::iter::once(0)).collect()
}

/// The child window lets the mouse through to the interface and never clears
/// itself: the engine paints all of it.
unsafe extern "system" fn window_proc(window: HWND, message: u32, wparam: WPARAM, lparam: LPARAM) -> LRESULT {
    match message {
        WM_NCHITTEST => HTTRANSPARENT as LRESULT,
        WM_ERASEBKGND => 1,
        // SAFETY: the default handling, with the arguments as received.
        _ => unsafe { DefWindowProcW(window, message, wparam, lparam) },
    }
}

impl Preview {
    /// Creates the preview of `canvas` inside `parent` (the window of the
    /// application), at `area`. `background` is 0xAABBGGRR. The engine must be
    /// running, and must outlive the preview.
    pub fn new(parent: HWND, area: Area, background: u32, canvas: Canvas) -> Option<Preview> {
        let class = wide("SharkStreamVistaPrevia");
        // SAFETY: plain window calls from the thread that owns `parent`; the
        // texts live during the calls.
        let window = unsafe {
            let instance = GetModuleHandleW(std::ptr::null());
            let definition = WNDCLASSW {
                style: 0,
                lpfnWndProc: Some(window_proc),
                cbClsExtra: 0,
                cbWndExtra: 0,
                hInstance: instance,
                hIcon: std::ptr::null_mut(),
                hCursor: std::ptr::null_mut(),
                hbrBackground: std::ptr::null_mut(),
                lpszMenuName: std::ptr::null(),
                lpszClassName: class.as_ptr(),
            };
            // Fails harmlessly if the class is already registered.
            RegisterClassW(&definition);

            // The interface must not paint over the preview.
            let style = GetWindowLongPtrW(parent, GWL_STYLE);
            SetWindowLongPtrW(parent, GWL_STYLE, style | WS_CLIPCHILDREN as isize);

            CreateWindowExW(
                0,
                class.as_ptr(),
                std::ptr::null(),
                WS_CHILD | WS_VISIBLE,
                area.x,
                area.y,
                area.width as i32,
                area.height as i32,
                parent,
                std::ptr::null_mut(),
                instance,
                std::ptr::null(),
            )
        };
        if window.is_null() {
            log::error("No se pudo crear la ventana de la vista previa");
            return None;
        }

        // SAFETY: `window` is a live window and the engine is running.
        let display = unsafe { ss_preview_create(window, area.width, area.height, background, canvas.index()) };
        if display.is_null() {
            log::error("El motor no pudo crear la vista previa");
            // SAFETY: the window was created above and nothing else uses it.
            unsafe { DestroyWindow(window) };
            return None;
        }
        log::info(&format!("Vista previa {canvas:?} creada ({}x{})", area.width, area.height));
        Some(Preview { window, display, shown_box: None, area, visible: true })
    }

    /// Moves the preview to `area`.
    pub fn place(&mut self, area: Area) {
        if area != self.area {
            // SAFETY: `window` and `display` live as long as `self`.
            unsafe {
                SetWindowPos(
                    self.window,
                    std::ptr::null_mut(),
                    area.x,
                    area.y,
                    area.width as i32,
                    area.height as i32,
                    SWP_NOZORDER | SWP_NOACTIVATE,
                );
                if (area.width, area.height) != (self.area.width, self.area.height) {
                    ss_preview_resize(self.display, area.width, area.height);
                }
            }
            self.area = area;
        }
        self.show(true);
    }

    /// The box of the chosen source, in pixels of the canvas (`[x0, y0, x1,
    /// y1]`), with its handles or not; `None` for no box.
    pub fn set_box(&mut self, chosen: Option<([f32; 4], bool)>) {
        if chosen == self.shown_box {
            return;
        }
        let ([x0, y0, x1, y1], handles) = chosen.unwrap_or(([0.0; 4], false));
        // SAFETY: `display` lives as long as `self`.
        unsafe { ss_preview_set_box(self.display, chosen.is_some(), handles, x0, y0, x1, y1) };
        self.shown_box = chosen;
    }

    /// Shows or hides the preview (hidden while something of the interface has
    /// to be drawn in its place).
    pub fn show(&mut self, visible: bool) {
        if visible != self.visible {
            // SAFETY: `window` lives as long as `self`.
            unsafe { ShowWindow(self.window, if visible { SW_SHOWNA } else { SW_HIDE }) };
            self.visible = visible;
        }
    }
}

impl Drop for Preview {
    fn drop(&mut self) {
        // SAFETY: both were created in `new` and are not used after this.
        unsafe {
            ss_preview_destroy(self.display);
            DestroyWindow(self.window);
        }
    }
}
