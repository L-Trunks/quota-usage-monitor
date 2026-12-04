//! Fixed-column typography for the compact quota display.
use windows::core::PCWSTR;
use windows::Win32::Foundation::{COLORREF, RECT};
use windows::Win32::Graphics::Gdi::*;

use crate::native_interop::{self, Color};

const DIGIT_CELL: i32 = 8;
const PERCENT_CELL: i32 = 12;
const COLUMN_GAP: i32 = 8;
/// Cell widths are tuned for 12 px text and grow with larger text.
const BASE_FONT_PX: i32 = 12;

fn cell(width: i32, font_px: i32) -> i32 {
    (width * font_px + BASE_FONT_PX - 1) / BASE_FONT_PX
}

pub fn percent_width(font_px: i32) -> i32 {
    cell(DIGIT_CELL, font_px) * 3 + cell(PERCENT_CELL, font_px)
}

/// Logical offset of the reset column from the start of the quota text.
pub fn reset_offset(font_px: i32) -> i32 {
    percent_width(font_px) + COLUMN_GAP
}

/// `height` is in physical pixels.
pub unsafe fn create_reset_font(height: i32) -> HFONT {
    let face = native_interop::wide_str("Microsoft YaHei UI");
    CreateFontW(
        -height,
        0,
        0,
        0,
        FW_NORMAL.0 as i32,
        0,
        0,
        0,
        DEFAULT_CHARSET.0 as u32,
        OUT_TT_PRECIS.0 as u32,
        CLIP_DEFAULT_PRECIS.0 as u32,
        CLEARTYPE_QUALITY.0 as u32,
        (DEFAULT_PITCH.0 | FF_DONTCARE.0) as u32,
        PCWSTR(face.as_ptr()),
    )
}

pub(crate) fn parts(text: &str) -> (&str, &str) {
    if let Some(end) = text.find('%') {
        if text[..end].chars().all(|c| c.is_ascii_digit()) && end > 0 {
            return (
                &text[..=end],
                text[end + 1..].trim_start_matches([' ', '·']),
            );
        }
    }
    (text, "")
}

fn percentage_cells(text: &str) -> Option<String> {
    let digits = text.strip_suffix('%')?;
    if digits.is_empty() || digits.len() > 3 || !digits.chars().all(|c| c.is_ascii_digit()) {
        return None;
    }
    Some(format!("{digits:>3}%"))
}

pub(crate) unsafe fn with_font<T>(
    hdc: HDC,
    font: HFONT,
    draw: impl FnOnce() -> Option<T>,
) -> Option<T> {
    if font.is_invalid() {
        return None;
    }
    let old = SelectObject(hdc, font);
    if old.is_invalid() {
        native_interop::release_paint_object(font);
        return None;
    }
    let result = draw();
    let restored = !SelectObject(hdc, old).is_invalid();
    if !restored {
        let _ = SelectObject(hdc, GetStockObject(SYSTEM_FONT));
    }
    let deleted = native_interop::release_paint_object(font);
    if restored && deleted { result } else { None }
}

pub(crate) unsafe fn set_color(hdc: HDC, color: &Color) -> Option<()> {
    (SetTextColor(hdc, COLORREF(color.to_colorref())).0 != u32::MAX).then_some(())
}

fn text(hdc: HDC, value: &str, mut rect: RECT, flags: DRAW_TEXT_FORMAT) -> Option<()> {
    if value.is_empty() {
        return Some(());
    }
    let mut wide: Vec<u16> = value.encode_utf16().collect();
    unsafe {
        (DrawTextW(
            hdc,
            &mut wide,
            &mut rect,
            flags | DT_VCENTER | DT_SINGLELINE | DT_NOPREFIX,
        ) != 0)
            .then_some(())
    }
}

/// Each digit occupies a fixed cell; reset text starts at the same x for
/// 0%, 9%, 99% and 100%. Status labels remain in the percentage column.
/// `x`, `y`, `height` and `width` are physical pixels; `font_px` is logical.
pub fn draw(
    hdc: HDC,
    x: i32,
    y: i32,
    height: i32,
    width: i32,
    value: &str,
    primary: &Color,
    secondary: &Color,
    font_px: i32,
    show_percentage: bool,
    show_reset_time: bool,
    scale: impl Fn(i32) -> i32,
) -> Option<()> {
    let (percentage, reset) = parts(value);
    let rect = RECT {
        left: x,
        top: y,
        right: x + scale(percent_width(font_px)),
        bottom: y + height,
    };
    if show_percentage {
        unsafe { set_color(hdc, primary)? };
    }
    if !show_percentage {
        // The reset column moves to the start; hidden values reserve no cells.
    } else if let Some(cells) = percentage_cells(percentage) {
        for (index, glyph) in cells.chars().enumerate() {
            if glyph == ' ' {
                continue;
            }
            let left = x + scale(index as i32 * cell(DIGIT_CELL, font_px));
            let cell_width = cell(
                if glyph == '%' {
                    PERCENT_CELL
                } else {
                    DIGIT_CELL
                },
                font_px,
            );
            text(
                hdc,
                &glyph.to_string(),
                RECT {
                    left,
                    right: left + scale(cell_width),
                    ..rect
                },
                DT_CENTER,
            )?;
        }
    } else {
        // Connection failures use a single-character status marker. Center it
        // in the percentage column instead of pinning it to the provider's
        // trailing edge, where it can visually touch the next provider logo
        // when the inter-provider gap is set to None.
        text(
            hdc,
            percentage,
            rect,
            if percentage == "!" {
                DT_CENTER
            } else {
                DT_RIGHT
            },
        )?;
    }
    if reset.is_empty() || !show_reset_time {
        return Some(());
    }

    let reset_x = x + if show_percentage {
        scale(reset_offset(font_px))
    } else {
        0
    };
    unsafe {
        with_font(hdc, create_reset_font(scale(font_px)), || {
            set_color(hdc, secondary)?;
            text(
                hdc,
                reset,
                RECT {
                    left: reset_x,
                    right: x + width,
                    ..rect
                },
                DT_LEFT,
            )
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn larger_text_widens_cells_without_moving_standard_columns() {
        assert_eq!(reset_offset(12), 8 * 3 + 12 + 8);
        assert_eq!(cell(DIGIT_CELL, 13), 9);
        assert_eq!(reset_offset(13), 9 * 3 + 13 + 8);
    }

    #[test]
    fn percentages_keep_the_same_digit_and_percent_slots() {
        assert_eq!(percentage_cells("2%"), Some("  2%".into()));
        assert_eq!(percentage_cells("87%"), Some(" 87%".into()));
        assert_eq!(percentage_cells("100%"), Some("100%".into()));
        assert_eq!(percentage_cells("--"), None);
    }

    #[test]
    fn separates_percentage_from_reset_without_changing_status_labels() {
        assert_eq!(parts("2%  01:59重置"), ("2%", "01:59重置"));
        assert_eq!(parts("87%  10/08重置"), ("87%", "10/08重置"));
        assert_eq!(parts("18% · 2h 34m"), ("18%", "2h 34m"));
        assert_eq!(parts("--"), ("--", ""));
        assert_eq!(parts("网络"), ("网络", ""));
        assert_eq!(parts("error% details"), ("error% details", ""));
        assert_eq!(parts("18% • 2h"), ("18%", "• 2h"));
    }
}
