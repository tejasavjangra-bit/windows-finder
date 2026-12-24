//! Liquid Glass material system, continuous corner geometry, and Windows DWM/Acrylic composition.

use gpui::{Rgba, rgba};
use windows::Win32::Foundation::HWND;
use windows::Win32::Graphics::Dwm::{
    DWM_BB_BLURREGION, DWM_BB_ENABLE, DWM_BLURBEHIND, DWMWA_BORDER_COLOR, DWMWA_NCRENDERING_POLICY,
    DWMWA_WINDOW_CORNER_PREFERENCE, DwmEnableBlurBehindWindow, DwmSetWindowAttribute,
};

/// Large continuous corner curvature matching the Liquid Glass reference window.
pub const WINDOW_RADIUS: f32 = 24.0;
pub const CAPSULE_RADIUS: f32 = 18.0;
pub const SIDEBAR_PILL_RADIUS: f32 = 16.0;
pub const GRID_CARD_RADIUS: f32 = 14.0;

#[link(name = "gdi32")]
unsafe extern "system" {
    fn CreateRoundRectRgn(x1: i32, y1: i32, x2: i32, y2: i32, w: i32, h: i32) -> isize;
    fn DeleteObject(ho: isize) -> i32;
}

/// Applies DWM blur-behind clipped strictly inside the 24pt rounded-corner region
/// so no rectangular backdrop or white corner artifacts appear outside the curve.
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

        let diam = ((2.0 * WINDOW_RADIUS * scale).round() as i32).max(2);
        // Inset by 3px so the DWM blur region stays strictly inside GPUI's anti-aliased 24pt curve.
        let blur_rgn = if maximized {
            0
        } else {
            CreateRoundRectRgn(3, 3, width_px - 2, height_px - 2, diam, diam)
        };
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

/// Base translucent tint over the live blurred desktop (kept light so sidebar & content don't double-opaque).
pub fn window_base_tint() -> Rgba {
    if crate::theme::is_dark() { rgba(0x14161a38) } else { rgba(0xf4f8fc28) }
}

/// Thin luminous outer perimeter highlight around the glass sheet.
pub fn window_rim_color(active: bool) -> Rgba {
    if crate::theme::is_dark() {
        rgba(if active { 0xffffff48 } else { 0xffffff26 })
    } else {
        rgba(if active { 0xfffffff0 } else { 0xffffffa8 })
    }
}

/// Sidebar translucent glass fill (slightly cooler & more translucent than content).
pub fn sidebar_bg() -> Rgba {
    if crate::theme::is_dark() { rgba(0x22252aa6) } else { rgba(0xe8eef58c) }
}

/// Fine luminous vertical seam between sidebar and content.
pub fn sidebar_seam() -> Rgba {
    if crate::theme::is_dark() { rgba(0xffffff22) } else { rgba(0xffffffc8) }
}

/// Subtle shadow line beside the luminous seam for physical glass separation.
pub fn sidebar_seam_shadow() -> Rgba {
    if crate::theme::is_dark() { rgba(0x00000038) } else { rgba(0x00000010) }
}

/// Main content glass surface (brighter frosted glass for crisp icon & text readability).
pub fn content_bg() -> Rgba {
    if crate::theme::is_dark() { rgba(0x1c1e23cc) } else { rgba(0xf8fafcd8) }
}

/// Selected sidebar item: softly illuminated translucent glass capsule.
pub fn sidebar_selected_bg() -> Rgba {
    if crate::theme::is_dark() { rgba(0xffffff28) } else { rgba(0xffffffe0) }
}

pub fn sidebar_selected_border() -> Rgba {
    if crate::theme::is_dark() { rgba(0xffffff42) } else { rgba(0xfffffff8) }
}

pub fn sidebar_hover_bg() -> Rgba {
    if crate::theme::is_dark() { rgba(0xffffff14) } else { rgba(0xffffff70) }
}

/// Floating glass toolbar capsule colors.
pub fn capsule_bg() -> Rgba {
    if crate::theme::is_dark() { rgba(0x2e3138a8) } else { rgba(0xffffffc8) }
}

pub fn capsule_border() -> Rgba {
    if crate::theme::is_dark() { rgba(0xffffff32) } else { rgba(0xfffffff0) }
}

pub fn capsule_hover_bg() -> Rgba {
    if crate::theme::is_dark() { rgba(0xffffff20) } else { rgba(0xffffffe8) }
}

pub fn capsule_active_bg() -> Rgba {
    if crate::theme::is_dark() { rgba(0xffffff2c) } else { rgba(0xffffffff) }
}

pub fn capsule_divider() -> Rgba {
    if crate::theme::is_dark() { rgba(0xffffff1c) } else { rgba(0x00000014) }
}

/// Icon grid item selection & hover glass surfaces.
pub fn grid_selected_bg() -> Rgba {
    if crate::theme::is_dark() { rgba(0xffffff26) } else { rgba(0xffffffb8) }
}

pub fn grid_selected_border() -> Rgba {
    if crate::theme::is_dark() { rgba(0xffffff46) } else { rgba(0xfffffff5) }
}

pub fn grid_hover_bg() -> Rgba {
    if crate::theme::is_dark() { rgba(0xffffff14) } else { rgba(0xffffff60) }
}

/// Muted section heading color in sidebar and icon groups.
pub fn heading_color() -> Rgba {
    if crate::theme::is_dark() { rgba(0xffffff7a) } else { rgba(0x0000007a) }
}

/// Subtle horizontal hairline divider inside content (bottom bar, headers).
pub fn hairline() -> Rgba {
    if crate::theme::is_dark() { rgba(0xffffff18) } else { rgba(0x00000012) }
}
