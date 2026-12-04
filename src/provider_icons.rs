use std::sync::OnceLock;

use windows::Win32::Graphics::Gdi::*;
use windows::Win32::UI::WindowsAndMessaging::{
    CreateIconFromResourceEx, DestroyIcon, DrawIconEx, DI_NORMAL, HICON, LR_DEFAULTCOLOR,
};

use crate::native_interop::Color;

pub const SIZE: i32 = 16;
pub const RIGHT_MARGIN: i32 = 5;

#[derive(Clone, Copy)]
pub enum Provider {
    Claude,
    Codex,
    Antigravity,
    OpenCode,
    Cursor,
    Grok,
    Copilot,
}

pub fn codex_color(is_dark: bool) -> Color {
    Color::from_hex(if is_dark { "#34D399" } else { "#0F8F70" })
}

// CreateIconFromResourceEx requires DWORD-aligned resource data.
#[repr(C, align(4))]
struct AlignedIcon<const N: usize>([u8; N]);

macro_rules! icon_bytes {
    ($path:literal) => {{
        static ICON: AlignedIcon<{ include_bytes!($path).len() }> =
            AlignedIcon(*include_bytes!($path));
        &ICON.0
    }};
}

pub fn draw(hdc: HDC, x: i32, y: i32, size: i32, provider: Provider, tint: Option<[u8; 3]>) -> bool {
    if size <= 0 {
        return false;
    }
    // Successfully decoded handles live for the process lifetime.
    static CLAUDE: OnceLock<isize> = OnceLock::new();
    static CODEX: OnceLock<isize> = OnceLock::new();
    static ANTIGRAVITY: OnceLock<isize> = OnceLock::new();
    static OPENCODE: OnceLock<isize> = OnceLock::new();
    static CURSOR: OnceLock<isize> = OnceLock::new();
    static GROK: OnceLock<isize> = OnceLock::new();
    static COPILOT: OnceLock<isize> = OnceLock::new();
    let (cache, png): (&OnceLock<isize>, &[u8]) = match provider {
        Provider::Claude => (&CLAUDE, icon_bytes!("icons/providers/claude.png")),
        Provider::Codex => (&CODEX, icon_bytes!("icons/providers/openai.png")),
        Provider::Antigravity => (&ANTIGRAVITY, icon_bytes!("icons/providers/antigravity.png")),
        Provider::OpenCode => (&OPENCODE, icon_bytes!("icons/providers/opencode.png")),
        Provider::Cursor => (&CURSOR, icon_bytes!("icons/providers/cursor.png")),
        Provider::Grok => (&GROK, icon_bytes!("icons/providers/grok.png")),
        Provider::Copilot => (&COPILOT, icon_bytes!("icons/providers/copilot.png")),
    };
    unsafe {
        let icon = if let Some(&handle) = cache.get() {
            HICON(handle as *mut _)
        } else {
            let Ok(icon) = CreateIconFromResourceEx(png, true, 0x00030000, 64, 64, LR_DEFAULTCOLOR) else {
                return false;
            };
            let handle = *cache.get_or_init(|| icon.0 as isize);
            if handle != icon.0 as isize {
                let _ = DestroyIcon(icon);
            }
            HICON(handle as *mut _)
        };
        if let Some(tint) = tint {
            draw_tinted(hdc, x, y, size, icon, tint)
        } else {
            DrawIconEx(hdc, x, y, icon, size, size, 0, HBRUSH::default(), DI_NORMAL).is_ok()
        }
    }
}

/// Preserve the artwork's alpha coverage while recoloring its visible pixels.
unsafe fn draw_tinted(hdc: HDC, x: i32, y: i32, size: i32, icon: HICON, [r, g, b]: [u8; 3]) -> bool {
    if !(1..=256).contains(&size) {
        return false;
    }
    let dc = CreateCompatibleDC(hdc);
    if dc.is_invalid() {
        return false;
    }
    let info = BITMAPINFO {
        bmiHeader: BITMAPINFOHEADER {
            biSize: std::mem::size_of::<BITMAPINFOHEADER>() as u32,
            biWidth: size,
            biHeight: -size,
            biPlanes: 1,
            biBitCount: 32,
            ..Default::default()
        },
        ..Default::default()
    };
    let mut bits = std::ptr::null_mut();
    let bitmap =
        CreateDIBSection(dc, &info, DIB_RGB_COLORS, &mut bits, None, 0).unwrap_or_default();
    let drawn = (|| {
        if bitmap.is_invalid() || bits.is_null() || SelectObject(dc, bitmap).is_invalid() {
            return false;
        }
        let count = (size * size) as usize;
        std::ptr::write_bytes(bits.cast::<u32>(), 0, count);
        let drawn = DrawIconEx(dc, 0, 0, icon, size, size, 0, HBRUSH::default(), DI_NORMAL).is_ok();
        if !GdiFlush().as_bool() || !drawn {
            return false;
        }
        // Only borrow the DIB while GDI is not accessing it.
        for pixel in std::slice::from_raw_parts_mut(bits.cast::<u32>(), count) {
            let alpha = *pixel >> 24;
            *pixel = (alpha << 24)
                | ((u32::from(r) * alpha / 255) << 16)
                | ((u32::from(g) * alpha / 255) << 8)
                | (u32::from(b) * alpha / 255);
        }
        let blended = GdiAlphaBlend(
            hdc,
            x,
            y,
            size,
            size,
            dc,
            0,
            0,
            size,
            size,
            BLENDFUNCTION {
                BlendOp: 0,
                BlendFlags: 0,
                SourceConstantAlpha: 255,
                AlphaFormat: 1,
            },
        ).as_bool();
        GdiFlush().as_bool() && blended
    })();
    let _ = DeleteDC(dc);
    if !bitmap.is_invalid() {
        crate::native_interop::release_paint_object(bitmap);
    }
    crate::native_interop::retry_paint_cleanup();
    drawn
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn tinted_marks_keep_visible_coverage_and_use_the_selected_rgb() {
        unsafe {
            let dc = CreateCompatibleDC(HDC::default());
            assert!(!dc.is_invalid());
            let info = BITMAPINFO {
                bmiHeader: BITMAPINFOHEADER {
                    biSize: std::mem::size_of::<BITMAPINFOHEADER>() as u32,
                    biWidth: 16,
                    biHeight: -16,
                    biPlanes: 1,
                    biBitCount: 32,
                    ..Default::default()
                },
                ..Default::default()
            };
            let mut bits = std::ptr::null_mut();
            let bitmap = CreateDIBSection(dc, &info, DIB_RGB_COLORS, &mut bits, None, 0).unwrap();
            let old = SelectObject(dc, bitmap);
            assert!(!old.is_invalid() && !bits.is_null());
            for provider in [
                Provider::Claude,
                Provider::Codex,
                Provider::Antigravity,
                Provider::OpenCode,
                Provider::Cursor,
                Provider::Grok,
                Provider::Copilot,
            ] {
                std::ptr::write_bytes(bits.cast::<u32>(), 0, 256);
                assert!(draw(dc, 0, 0, 16, provider, Some([255, 0, 255])));
                assert!(GdiFlush().as_bool());
                let pixels = std::slice::from_raw_parts(bits.cast::<u32>(), 256);
                assert!(pixels.iter().any(|pixel| pixel & 0x00ffffff != 0));
                for pixel in pixels.iter() {
                    assert_eq!(pixel & 0x0000ff00, 0);
                    assert_eq!((pixel >> 16) & 255, pixel & 255);
                }
            }
            SelectObject(dc, old);
            let _ = DeleteObject(bitmap);
            let _ = DeleteDC(dc);
        }
    }
}
