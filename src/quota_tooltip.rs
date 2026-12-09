//! Native tooltips for freshness, update failures and unavailable quota windows.
use std::sync::Mutex;

use windows::core::{w, PWSTR};
use windows::Win32::Foundation::*;
use windows::Win32::UI::Controls::*;
use windows::Win32::UI::WindowsAndMessaging::*;

#[derive(Default)]
struct State {
    window: isize,
    owner: isize,
    obsidian: bool,
    key: String,
    texts: Vec<Vec<u16>>,
}

static STATE: Mutex<State> = Mutex::new(State {
    window: 0,
    owner: 0,
    obsidian: false,
    key: String::new(),
    texts: Vec::new(),
});

// The app has no comctl32 v6 manifest. Exclude the v6-only reserved field so
// the standard tooltip control accepts these TOOLINFO structures.
const TOOL_INFO_SIZE: u32 = std::mem::offset_of!(TTTOOLINFOW, lpReserved) as u32;

pub fn message(chinese: bool, weekly: bool) -> &'static str {
    match (chinese, weekly) {
        (true, false) => "账号未提供 5 小时限额；-- 表示无该窗口的数据，并非剩余 100%。",
        (true, true) => "账号未提供每周限额；-- 表示无该窗口的数据，并非剩余 100%。",
        (false, false) => {
            "The account does not report a 5-hour quota. -- means unavailable, not 100% remaining."
        }
        (false, true) => {
            "The account does not report a weekly quota. -- means unavailable, not 100% remaining."
        }
    }
}

pub fn antigravity_details(groups: &[crate::models::QuotaGroup], chinese: bool) -> String {
    use std::fmt::Write;

    if groups.is_empty() {
        return String::new();
    }
    let mut text = if chinese { "\n分组剩余" } else { "\nUsage by group" }.to_owned();
    for group in groups {
        let session = format_group_window(&group.session, chinese);
        let weekly = format_group_window(&group.weekly, chinese);
        let weekly_label = if chinese { "周" } else { "weekly" };
        let _ = write!(text, "\n{}: 5h {session} | {weekly_label} {weekly}", group.name);
    }
    text
}

fn format_group_window(section: &crate::models::UsageSection, chinese: bool) -> String {
    if !section.percentage.is_finite() {
        return "--".into();
    }
    let percentage = if chinese {
        crate::poller::remaining_percentage(section.percentage)
    } else {
        section.percentage
    };
    let Some(reset) = section.resets_at.and_then(crate::native_interop::system_time_to_local) else {
        return format!("{percentage:.0}%");
    };
    let time = format!("{:02}/{:02} {:02}:{:02}", reset.wMonth, reset.wDay, reset.wHour, reset.wMinute);
    if chinese {
        format!("{percentage:.0}% · {time} 重置")
    } else {
        format!("{percentage:.0}% · resets {time}")
    }
}

#[cfg(test)]
mod antigravity_tests {
    use super::*;
    use crate::models::{QuotaGroup, UsageSection};
    use std::time::{Duration, UNIX_EPOCH};

    #[test]
    fn antigravity_tooltip_labels_group_values_missing_windows_and_reset_time() {
        let reset = UNIX_EPOCH + Duration::from_secs(1_800_000_000);
        let groups = [QuotaGroup {
            name: "Gemini Models".into(),
            session: UsageSection { percentage: 12.0, resets_at: Some(reset) },
            weekly: UsageSection { percentage: f64::NAN, resets_at: None },
        }, QuotaGroup {
            name: "Claude and GPT models".into(),
            session: UsageSection { percentage: 0.0, resets_at: None },
            weekly: UsageSection { percentage: 50.0, resets_at: None },
        }];
        let chinese = antigravity_details(&groups, true);
        let english = antigravity_details(&groups, false);
        let local = crate::native_interop::system_time_to_local(reset).unwrap();
        let time = format!("{:02}/{:02} {:02}:{:02}", local.wMonth, local.wDay, local.wHour, local.wMinute);
        assert!(chinese.contains(&format!("Gemini Models: 5h 88% · {time} 重置 | 周 --")));
        assert!(chinese.contains("Claude and GPT models: 5h 100% | 周 50%"));
        assert!(english.contains(&format!("Gemini Models: 5h 12% · resets {time} | weekly --")));
        assert!(english.contains("Claude and GPT models: 5h 0% | weekly 50%"));
        assert!(antigravity_details(&[], true).is_empty());
    }
}

/// Called on the UI thread as displayed data and freshness change. Rects
/// are widget-client coordinates, so the tips also work when it is dragged.
pub fn sync(owner: HWND, regions: Vec<(RECT, String)>, obsidian: bool) {
    let mut state = STATE.lock().unwrap_or_else(|e| e.into_inner());
    let key = regions
        .iter()
        .map(|(r, t)| format!("{},{},{},{}:{t}", r.left, r.top, r.right, r.bottom))
        .collect::<Vec<_>>()
        .join("|");
    if state.owner == owner.0 as isize && state.key == key && state.obsidian == obsidian {
        return;
    }
    unsafe {
        let old = HWND(state.window as *mut _);
        if state.window != 0 {
            for index in 0..state.texts.len() {
                let info = TTTOOLINFOW {
                    cbSize: TOOL_INFO_SIZE,
                    hwnd: HWND(state.owner as *mut _),
                    uId: index + 1,
                    ..Default::default()
                };
                SendMessageW(
                    old,
                    TTM_DELTOOLW,
                    WPARAM(0),
                    LPARAM(&info as *const _ as isize),
                );
            }
            if state.owner != owner.0 as isize || state.obsidian != obsidian {
                let _ = DestroyWindow(old);
                state.window = 0;
            }
        }
        state.owner = owner.0 as isize;
        state.key = key;
        state.obsidian = obsidian;
        state.texts.clear();
        if regions.is_empty() {
            return;
        }
        if state.window == 0 {
            let controls = INITCOMMONCONTROLSEX {
                dwSize: std::mem::size_of::<INITCOMMONCONTROLSEX>() as u32,
                dwICC: ICC_WIN95_CLASSES,
            };
            let _ = InitCommonControlsEx(&controls);
            let Ok(window) = CreateWindowExW(
                WS_EX_TOPMOST,
                w!("tooltips_class32"),
                w!(""),
                WS_POPUP | WINDOW_STYLE(TTS_ALWAYSTIP | TTS_NOPREFIX),
                CW_USEDEFAULT,
                CW_USEDEFAULT,
                CW_USEDEFAULT,
                CW_USEDEFAULT,
                owner,
                None,
                None,
                None,
            ) else {
                state.key.clear();
                return;
            };
            if obsidian {
                let bg = crate::native_interop::colorref(13, 16, 23);
                let fg = crate::native_interop::colorref(244, 247, 252);
                SendMessageW(window, TTM_SETTIPBKCOLOR, WPARAM(bg as usize), LPARAM(0));
                SendMessageW(window, TTM_SETTIPTEXTCOLOR, WPARAM(fg as usize), LPARAM(0));
                let margin = RECT {
                    left: 8,
                    top: 5,
                    right: 8,
                    bottom: 5,
                };
                SendMessageW(
                    window,
                    TTM_SETMARGIN,
                    WPARAM(0),
                    LPARAM(&margin as *const _ as isize),
                );
            }
            state.window = window.0 as isize;
            SendMessageW(window, TTM_SETMAXTIPWIDTH, WPARAM(0), LPARAM(420));
        }
        for (index, (rect, text)) in regions.into_iter().enumerate() {
            let mut wide: Vec<u16> = text.encode_utf16().chain(Some(0)).collect();
            let info = TTTOOLINFOW {
                cbSize: TOOL_INFO_SIZE,
                uFlags: TTF_SUBCLASS,
                hwnd: owner,
                uId: index + 1,
                rect,
                lpszText: PWSTR(wide.as_mut_ptr()),
                ..Default::default()
            };
            SendMessageW(
                HWND(state.window as *mut _),
                TTM_ADDTOOLW,
                WPARAM(0),
                LPARAM(&info as *const _ as isize),
            );
            state.texts.push(wide);
        }
    }
}

pub fn clear() {
    let mut state = STATE.lock().unwrap_or_else(|e| e.into_inner());
    if state.window != 0 {
        unsafe {
            let _ = DestroyWindow(HWND(state.window as *mut _));
        }
    }
    *state = State::default();
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn native_tooltips_follow_available_regions() {
        unsafe {
            let owner = CreateWindowExW(
                WINDOW_EX_STYLE(0),
                w!("STATIC"),
                w!("quota-tip-test"),
                WS_POPUP,
                0,
                0,
                600,
                60,
                None,
                None,
                None,
                None,
            )
            .unwrap();
            let rect = RECT {
                left: 200,
                top: 0,
                right: 400,
                bottom: 20,
            };
            sync(
                owner,
                vec![
                    (rect, message(true, false).into()),
                    (rect, message(true, true).into()),
                ],
                true,
            );
            let tooltip = HWND(STATE.lock().unwrap().window as *mut _);
            assert_eq!(
                SendMessageW(tooltip, TTM_GETTOOLCOUNT, WPARAM(0), LPARAM(0)).0,
                2
            );
            sync(owner, vec![(rect, message(false, false).into())], true);
            assert_eq!(
                SendMessageW(tooltip, TTM_GETTOOLCOUNT, WPARAM(0), LPARAM(0)).0,
                1
            );
            sync(owner, Vec::new(), true);
            assert_eq!(
                SendMessageW(tooltip, TTM_GETTOOLCOUNT, WPARAM(0), LPARAM(0)).0,
                0
            );
            clear();
            let _ = DestroyWindow(owner);
        }
    }
}
