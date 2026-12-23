//! Native Windows shell and DWM integration for the graphical client.
//!
//! The terminal surface itself is rendered by `eframe`/`egui` (OpenGL), which
//! avoids a second rendering stack. This module only applies native window
//! chrome and shell identity that the cross-platform toolkit does not expose:
//! DWM dark title bar, Windows 11 rounded corners, and a stable AppUserModelID
//! so Start Menu/taskbar grouping and notifications identify 0xTerm.

use raw_window_handle::{HasWindowHandle, RawWindowHandle};
use std::mem::size_of;
use windows_sys::Win32::Foundation::HWND;
use windows_sys::Win32::Graphics::Dwm::DwmSetWindowAttribute;
use windows_sys::Win32::UI::Accessibility::{HCF_HIGHCONTRASTON, HIGHCONTRASTW};
use windows_sys::Win32::UI::Shell::SetCurrentProcessExplicitAppUserModelID;
use windows_sys::Win32::UI::WindowsAndMessaging::{SystemParametersInfoW, SPI_GETHIGHCONTRAST};

const DWMWA_USE_IMMERSIVE_DARK_MODE: u32 = 20;
const DWMWA_USE_IMMERSIVE_DARK_MODE_PRE_20H1: u32 = 19;
const DWMWA_WINDOW_CORNER_PREFERENCE: u32 = 33;
const DWMWA_BORDER_COLOR: u32 = 34;
const DWMWA_CAPTION_COLOR: u32 = 35;
const DWMWA_TEXT_COLOR: u32 = 36;
const DWMWA_SYSTEMBACKDROP_TYPE: u32 = 38;
const DWMWCP_ROUND: i32 = 2;
const DWMSBT_NONE: i32 = 1;
const DWMSBT_ACRYLIC: i32 = 3;
const APP_USER_MODEL_ID: &str = "toxxxaka.0xTerm";

/// Win32 COLORREF is 0x00BBGGRR.
const fn colorref(r: u8, g: u8, b: u8) -> u32 {
    r as u32 | (g as u32) << 8 | (b as u32) << 16
}
const DARK_CAPTION: u32 = colorref(16, 20, 29); // #10141D canvas
const DARK_TEXT: u32 = colorref(229, 234, 243); // #E5EAF3 primary text
const DARK_BORDER: u32 = colorref(58, 84, 122); // restrained midnight-blue edge
const LIGHT_CAPTION: u32 = colorref(238, 242, 248);
const LIGHT_TEXT: u32 = colorref(23, 34, 52);
const LIGHT_BORDER: u32 = colorref(160, 180, 210);

/// Respect Windows High Contrast themes: never paint custom caption colours
/// over a user-selected accessibility scheme.
fn high_contrast_active() -> bool {
    let mut hc = HIGHCONTRASTW {
        cbSize: size_of::<HIGHCONTRASTW>() as u32,
        ..Default::default()
    };
    let ok = unsafe {
        SystemParametersInfoW(
            SPI_GETHIGHCONTRAST,
            size_of::<HIGHCONTRASTW>() as u32,
            &mut hc as *mut _ as *mut core::ffi::c_void,
            0,
        )
    };
    ok != 0 && (hc.dwFlags & HCF_HIGHCONTRASTON) != 0
}

fn wide_null(value: &str) -> Vec<u16> {
    value.encode_utf16().chain(std::iter::once(0)).collect()
}

/// Group all 0xTerm windows under one stable taskbar/Start identity. This is
/// purely a per-process shell hint; it does not modify registry defaults.
pub fn set_app_user_model_id() {
    let id = wide_null(APP_USER_MODEL_ID);
    // Ignore failures: the window still works with default shell grouping.
    unsafe {
        SetCurrentProcessExplicitAppUserModelID(id.as_ptr());
    }
}

/// Apply dark DWM chrome matching the application's dark UI and rounded
/// corners on Windows 11. Older Windows builds reject unsupported attributes;
/// those calls are best-effort and never affect rendering.
fn apply_window_style(hwnd: HWND, is_dark: bool, glass: bool) {
    if hwnd.is_null() {
        return;
    }
    let dark = i32::from(is_dark);
    let size = std::mem::size_of::<i32>() as u32;
    unsafe {
        let result = DwmSetWindowAttribute(
            hwnd,
            DWMWA_USE_IMMERSIVE_DARK_MODE,
            &dark as *const _ as *const _,
            size,
        );
        if result < 0 {
            // Windows 10 1809-1909 used attribute 19 before the stable value.
            DwmSetWindowAttribute(
                hwnd,
                DWMWA_USE_IMMERSIVE_DARK_MODE_PRE_20H1,
                &dark as *const _ as *const _,
                size,
            );
        }
        let corner: i32 = DWMWCP_ROUND;
        DwmSetWindowAttribute(
            hwnd,
            DWMWA_WINDOW_CORNER_PREFERENCE,
            &corner as *const _ as *const _,
            size,
        );
        // Windows 11 native caption: deep ink caption matching the canvas,
        // light title text and a subtle crimson-edged frame. On older builds
        // these attributes simply fail and leave the system theme untouched.
        if !high_contrast_active() {
            let (caption, text, border) = if is_dark {
                (DARK_CAPTION, DARK_TEXT, DARK_BORDER)
            } else {
                (LIGHT_CAPTION, LIGHT_TEXT, LIGHT_BORDER)
            };
            let color_size = size_of::<u32>() as u32;
            for (attr, color) in [
                (DWMWA_CAPTION_COLOR, caption),
                (DWMWA_TEXT_COLOR, text),
                (DWMWA_BORDER_COLOR, border),
            ] {
                DwmSetWindowAttribute(hwnd, attr, &color as *const _ as *const _, color_size);
            }
            // Windows 11 22H2+ backdrop material hint. The application always
            // paints its own layered Liquid Glass materials, so this is a
            // best-effort native composition hint, never a requirement.
            let backdrop: i32 = if glass { DWMSBT_ACRYLIC } else { DWMSBT_NONE };
            DwmSetWindowAttribute(
                hwnd,
                DWMWA_SYSTEMBACKDROP_TYPE,
                &backdrop as *const _ as *const _,
                size,
            );
        }
    }
}

pub fn apply_to_creation_context(cc: &eframe::CreationContext<'_>) {
    let Ok(handle) = cc.window_handle() else {
        return;
    };
    if let RawWindowHandle::Win32(handle) = handle.as_raw() {
        apply_window_style(
            handle.hwnd.get() as HWND,
            cc.egui_ctx.theme() == eframe::egui::Theme::Dark,
            false,
        );
    }
}

pub fn sync_theme(frame: &eframe::Frame, dark: bool, glass: bool) {
    if let Ok(handle) = frame.window_handle() {
        if let RawWindowHandle::Win32(h) = handle.as_raw() {
            apply_window_style(h.hwnd.get() as HWND, dark, glass);
        }
    }
}

pub fn animations_enabled() -> bool {
    use windows_sys::Win32::UI::WindowsAndMessaging::{
        SystemParametersInfoW, SPI_GETCLIENTAREAANIMATION,
    };
    let mut enabled = 1i32;
    // SPI_GETCLIENTAREAANIMATION writes a single BOOL to the provided address.
    unsafe {
        SystemParametersInfoW(
            SPI_GETCLIENTAREAANIMATION,
            0,
            std::ptr::addr_of_mut!(enabled).cast(),
            0,
        );
    }
    enabled != 0
}
