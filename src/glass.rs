//! Liquid Glass material system, continuous corner geometry, and Windows DWM/Acrylic composition.

use gpui::{Rgba, rgba};
use windows::Win32::Foundation::HWND;
use windows::Win32::Graphics::Dwm::{
    DWM_BB_BLURREGION, DWM_BB_ENABLE, DWM_BLURBEHIND, DWMWA_BORDER_COLOR, DWMWA_NCRENDERING_POLICY,
    DWMWA_WINDOW_CORNER_PREFERENCE, DwmEnableBlurBehindWindow, DwmSetWindowAttribute,
};
use windows::Win32::System::LibraryLoader::{GetModuleHandleW, GetProcAddress};
use windows::core::{PCSTR, PCWSTR};

/// Large continuous corner curvature matching the Liquid Glass reference window.
pub const WINDOW_RADIUS: f32 = 24.0;
pub const CAPSULE_RADIUS: f32 = 18.0;
pub const SIDEBAR_PILL_RADIUS: f32 = 16.0;
pub const GRID_CARD_RADIUS: f32 = 14.0;

#[repr(C)]
struct AccentPolicy {
    accent_state: u32,
    accent_flags: u32,
    gradient_color: u32,
    animation_id: u32,
}

#[repr(C)]
struct WindowCompositionAttribData {
    attrib: u32,
    pv_data: *mut AccentPolicy,
    cb_data: usize,
}

#[link(name = "user32")]
unsafe extern "system" {
    fn SetWindowRgn(hwnd: isize, hrgn: isize, redraw: i32) -> i32;
}

#[link(name = "gdi32")]
unsafe extern "system" {
    fn CreateRoundRectRgn(x1: i32, y1: i32, x2: i32, y2: i32, w: i32, h: i32) -> isize;
    fn DeleteObject(ho: isize) -> i32;
}

unsafe fn set_window_composition_attribute(hwnd: HWND, data: *mut WindowCompositionAttribData) -> i32 {
    type FnType = unsafe extern "system" fn(isize, *mut WindowCompositionAttribData) -> i32;
    let wide: [u16; 11] = [b'u' as u16, b's' as u16, b'e' as u16, b'r' as u16, b'3' as u16, b'2' as u16, b'.' as u16, b'd' as u16, b'l' as u16, b'l' as u16, 0];
    let Ok(module) = (unsafe { GetModuleHandleW(PCWSTR(wide.as_ptr())) }) else {
        return 0;
    };
    let Some(proc) = (unsafe { GetProcAddress(module, PCSTR(c"SetWindowCompositionAttribute".as_ptr() as *const u8)) }) else {
        return 0;
    };
    let func: FnType = unsafe { std::mem::transmute(proc) };
    unsafe { func(hwnd.0 as isize, data) }
}

/// Applies hardware-accelerated Windows Acrylic live desktop blur and clips the HWND
/// to the exact rounded-corner silhouette so no rectangular blur halo leaks outside.
pub fn apply_window_glass(hwnd: HWND, width_px: i32, height_px: i32, scale: f32, maximized: bool) {
    if width_px <= 0 || height_px <= 0 {
        return;
    }
    unsafe {
        let donotround: i32 = 1; // DWMWCP_DONOTROUND
        let none: u32 = 0xFFFF_FFFE; // DWMWA_COLOR_NONE
        let disabled: i32 = 1; // DWMNCRP_DISABLED
        let _ = DwmSetWindowAttribute(hwnd, DWMWA_WINDOW_CORNER_PREFERENCE, &donotround as *const _ as *const _, 4);
        let _ = DwmSetWindowAttribute(hwnd, DWMWA_NCRENDERING_POLICY, &disabled as *const _ as *const _, 4);
        let _ = DwmSetWindowAttribute(hwnd, DWMWA_BORDER_COLOR, &none as *const _ as *const _, 4);

        // Clip window + backdrop to exact continuous rounded corners (or full rect when maximized).
        if maximized {
            SetWindowRgn(hwnd.0 as isize, 0, 1);
        } else {
            let diam = ((2.0 * WINDOW_RADIUS * scale).round() as i32).max(2);
            let rgn = CreateRoundRectRgn(0, 0, width_px + 1, height_px + 1, diam, diam);
            if rgn != 0 {
                if SetWindowRgn(hwnd.0 as isize, rgn, 1) == 0 {
                    DeleteObject(rgn);
                }
            }
        }

        // Enable live Acrylic desktop blur with near-zero tint so GPUI controls exact frost & contrast.
        let mut accent = AccentPolicy {
            accent_state: 4, // ACCENT_ENABLE_ACRYLICBLURBEHIND
            accent_flags: 2,
            gradient_color: 0x01_FF_FF_FF,
            animation_id: 0,
        };
        let mut data = WindowCompositionAttribData {
            attrib: 19, // WCA_ACCENT_POLICY
            pv_data: &mut accent,
            cb_data: size_of::<AccentPolicy>(),
        };
        let ok = set_window_composition_attribute(hwnd, &mut data);
        if ok == 0 {
            let diam = ((2.0 * WINDOW_RADIUS * scale).round() as i32).max(2);
            let blur_rgn = if maximized { 0 } else { CreateRoundRectRgn(0, 0, width_px + 1, height_px + 1, diam, diam) };
            let bb = DWM_BLURBEHIND {
                dwFlags: if blur_rgn != 0 { DWM_BB_ENABLE | DWM_BB_BLURREGION } else { DWM_BB_ENABLE },
                fEnable: true.into(),
                hRgnBlur: windows::Win32::Graphics::Gdi::HRGN(blur_rgn as *mut _),
                fTransitionOnMaximized: false.into(),
            };
            let _ = DwmEnableBlurBehindWindow(hwnd, &bb);
            if blur_rgn != 0 {
                DeleteObject(blur_rgn);
            }
        }
    }
}

/// Base translucent tint over the live blurred desktop.
pub fn window_base_tint() -> Rgba {
    if crate::theme::is_dark() { rgba(0x16181c96) } else { rgba(0xf0f4f878) }
}

/// Thin luminous outer perimeter highlight around the glass sheet.
pub fn window_rim_color(active: bool) -> Rgba {
    if crate::theme::is_dark() {
        rgba(if active { 0xffffff42 } else { 0xffffff24 })
    } else {
        rgba(if active { 0xffffffd8 } else { 0xffffff90 })
    }
}

/// Sidebar translucent glass fill (slightly cooler & more transparent than content).
pub fn sidebar_bg() -> Rgba {
    if crate::theme::is_dark() { rgba(0x20222768) } else { rgba(0xeef3f766) }
}

/// Fine luminous vertical seam between sidebar and content.
pub fn sidebar_seam() -> Rgba {
    if crate::theme::is_dark() { rgba(0xffffff1e) } else { rgba(0xffffff9c) }
}

/// Subtle shadow line beside the luminous seam for physical glass separation.
pub fn sidebar_seam_shadow() -> Rgba {
    if crate::theme::is_dark() { rgba(0x00000038) } else { rgba(0x00000012) }
}

/// Main content glass surface (brighter frosted glass for crisp icon & text readability).
pub fn content_bg() -> Rgba {
    if crate::theme::is_dark() { rgba(0x1b1d2298) } else { rgba(0xf8fafcb0) }
}

/// Selected sidebar item: softly illuminated translucent glass capsule.
pub fn sidebar_selected_bg() -> Rgba {
    if crate::theme::is_dark() { rgba(0xffffff26) } else { rgba(0xffffffb8) }
}

pub fn sidebar_selected_border() -> Rgba {
    if crate::theme::is_dark() { rgba(0xffffff3c) } else { rgba(0xffffffeb) }
}

pub fn sidebar_hover_bg() -> Rgba {
    if crate::theme::is_dark() { rgba(0xffffff14) } else { rgba(0xffffff52) }
}

/// Floating glass toolbar capsule colors.
pub fn capsule_bg() -> Rgba {
    if crate::theme::is_dark() { rgba(0x2e31388c) } else { rgba(0xffffff8c) }
}

pub fn capsule_border() -> Rgba {
    if crate::theme::is_dark() { rgba(0xffffff2e) } else { rgba(0xffffffcc) }
}

pub fn capsule_hover_bg() -> Rgba {
    if crate::theme::is_dark() { rgba(0xffffff1c) } else { rgba(0xffffffb8) }
}

pub fn capsule_active_bg() -> Rgba {
    if crate::theme::is_dark() { rgba(0xffffff28) } else { rgba(0xffffffd8) }
}

pub fn capsule_divider() -> Rgba {
    if crate::theme::is_dark() { rgba(0xffffff1a) } else { rgba(0x00000014) }
}

/// Icon grid item selection & hover glass surfaces.
pub fn grid_selected_bg() -> Rgba {
    if crate::theme::is_dark() { rgba(0xffffff24) } else { rgba(0xffffff88) }
}

pub fn grid_selected_border() -> Rgba {
    if crate::theme::is_dark() { rgba(0xffffff42) } else { rgba(0xffffffe0) }
}

pub fn grid_hover_bg() -> Rgba {
    if crate::theme::is_dark() { rgba(0xffffff12) } else { rgba(0xffffff44) }
}

/// Muted section heading color in sidebar and icon groups.
pub fn heading_color() -> Rgba {
    if crate::theme::is_dark() { rgba(0xffffff7a) } else { rgba(0x0000007a) }
}

/// Subtle horizontal hairline divider inside content (bottom bar, headers).
pub fn hairline() -> Rgba {
    if crate::theme::is_dark() { rgba(0xffffff18) } else { rgba(0x00000012) }
}
