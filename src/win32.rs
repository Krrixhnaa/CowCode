#[cfg(windows)]
use std::ffi::c_void;

#[cfg(windows)]
#[repr(C)]
struct SystemTime {
    w_year: u16,
    w_month: u16,
    w_day_of_week: u16,
    w_day: u16,
    w_hour: u16,
    w_minute: u16,
    w_second: u16,
    w_milliseconds: u16,
}

#[cfg(windows)]
#[link(name = "kernel32")]
unsafe extern "system" {
    fn GetLocalTime(lp_system_time: *mut SystemTime);
    fn GetCurrentProcess() -> isize;
    fn SetProcessWorkingSetSize(
        h_process: isize,
        dw_minimum_working_set_size: usize,
        dw_maximum_working_set_size: usize,
    ) -> i32;
}

#[cfg(windows)]
#[repr(C)]
struct Margins {
    cx_left_width: i32,
    cx_right_width: i32,
    cy_top_height: i32,
    cy_bottom_height: i32,
}

#[cfg(windows)]
#[link(name = "dwmapi")]
unsafe extern "system" {
    fn DwmSetWindowAttribute(
        hwnd: isize,
        dw_attribute: u32,
        pv_attribute: *const c_void,
        cb_attribute: u32,
    ) -> i32;
    fn DwmExtendFrameIntoClientArea(hwnd: isize, p_mar_inset: *const Margins) -> i32;
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
#[allow(dead_code)]
pub enum GlassBackdropMode {
    Opaque,
    Mica,
    Acrylic,
}

/// Apply native Windows 11 DWM rounded corners, immersive theme mode, and optional
/// Liquid Glass backdrop (Acrylic / Mica) to the frameless window.
pub fn configure_window_glass(
    hwnd_raw: Option<isize>,
    dark_mode: bool,
    backdrop: GlassBackdropMode,
) {
    #[cfg(windows)]
    {
        let Some(hwnd) = hwnd_raw else {
            return;
        };
        if hwnd == 0 {
            return;
        }
        const DWMWA_USE_IMMERSIVE_DARK_MODE: u32 = 20;
        const DWMWA_WINDOW_CORNER_PREFERENCE: u32 = 33;
        const DWMWA_SYSTEMBACKDROP_TYPE: u32 = 38;
        const DWMWCP_ROUND: i32 = 2;
        const DWMSBT_NONE: i32 = 1;
        const DWMSBT_MAINWINDOW: i32 = 2; // Mica
        const DWMSBT_TRANSIENTWINDOW: i32 = 3; // Acrylic frosted glass

        unsafe {
            let dark_val: i32 = if dark_mode { 1 } else { 0 };
            let _ = DwmSetWindowAttribute(
                hwnd,
                DWMWA_USE_IMMERSIVE_DARK_MODE,
                (&raw const dark_val).cast(),
                size_of::<i32>() as u32,
            );

            let corner_val: i32 = DWMWCP_ROUND;
            let _ = DwmSetWindowAttribute(
                hwnd,
                DWMWA_WINDOW_CORNER_PREFERENCE,
                (&raw const corner_val).cast(),
                size_of::<i32>() as u32,
            );

            let margins = match backdrop {
                GlassBackdropMode::Opaque => Margins {
                    cx_left_width: 0,
                    cx_right_width: 0,
                    cy_top_height: 0,
                    cy_bottom_height: 1, // preserves subtle DWM drop shadow on frameless window
                },
                GlassBackdropMode::Mica | GlassBackdropMode::Acrylic => Margins {
                    cx_left_width: -1,
                    cx_right_width: -1,
                    cy_top_height: -1,
                    cy_bottom_height: -1,
                },
            };
            let _ = DwmExtendFrameIntoClientArea(hwnd, &raw const margins);

            let sb_val: i32 = match backdrop {
                GlassBackdropMode::Opaque => DWMSBT_NONE,
                GlassBackdropMode::Mica => DWMSBT_MAINWINDOW,
                GlassBackdropMode::Acrylic => DWMSBT_TRANSIENTWINDOW,
            };
            let _ = DwmSetWindowAttribute(
                hwnd,
                DWMWA_SYSTEMBACKDROP_TYPE,
                (&raw const sb_val).cast(),
                size_of::<i32>() as u32,
            );
        }
    }
    #[cfg(not(windows))]
    {
        let _ = (hwnd_raw, dark_mode, backdrop);
    }
}

pub fn extract_hwnd(cc: &eframe::CreationContext<'_>) -> Option<isize> {
    #[cfg(windows)]
    {
        use raw_window_handle::{HasWindowHandle, RawWindowHandle};
        if let Ok(handle) = cc.window_handle()
            && let RawWindowHandle::Win32(win32) = handle.as_raw()
        {
            return Some(win32.hwnd.get());
        }
    }
    #[cfg(not(windows))]
    let _ = cc;
    None
}

/// Returns formatted local date/time (`dd Mon HH:MM:SS`, e.g. `30 Dec 18:33:26`),
/// short time (`HH:MM:SS`), and milliseconds remaining until the next whole second.
pub fn local_datetime_and_next_ms() -> (String, String, u64) {
    #[cfg(windows)]
    unsafe {
        let mut st = SystemTime {
            w_year: 0,
            w_month: 0,
            w_day_of_week: 0,
            w_day: 0,
            w_hour: 0,
            w_minute: 0,
            w_second: 0,
            w_milliseconds: 0,
        };
        GetLocalTime(&raw mut st);
        const MONTHS: [&str; 12] = [
            "Jan", "Feb", "Mar", "Apr", "May", "Jun", "Jul", "Aug", "Sep", "Oct", "Nov", "Dec",
        ];
        let mon = MONTHS
            .get((st.w_month as usize).saturating_sub(1))
            .copied()
            .unwrap_or("Jan");
        let full = format!(
            "{:02} {} {:02}:{:02}:{:02}",
            st.w_day, mon, st.w_hour, st.w_minute, st.w_second
        );
        let short = format!("{:02}:{:02}:{:02}", st.w_hour, st.w_minute, st.w_second);
        let ms_next = (1000u64)
            .saturating_sub(st.w_milliseconds as u64)
            .clamp(50, 1000);
        (full, short, ms_next)
    }
    #[cfg(not(windows))]
    {
        #[cfg(unix)]
        {
            use std::ffi::{c_char, c_int, c_long};
            use std::time::{SystemTime, UNIX_EPOCH};

            #[repr(C)]
            struct Tm {
                tm_sec: c_int,
                tm_min: c_int,
                tm_hour: c_int,
                tm_mday: c_int,
                tm_mon: c_int,
                tm_year: c_int,
                tm_wday: c_int,
                tm_yday: c_int,
                tm_isdst: c_int,
                tm_gmtoff: c_long,
                tm_zone: *const c_char,
            }

            unsafe extern "C" {
                fn localtime_r(timep: *const c_long, result: *mut Tm) -> *mut Tm;
            }

            const MONTHS: [&str; 12] = [
                "Jan", "Feb", "Mar", "Apr", "May", "Jun", "Jul", "Aug", "Sep", "Oct", "Nov", "Dec",
            ];
            let dur = SystemTime::now()
                .duration_since(UNIX_EPOCH)
                .unwrap_or_default();
            let secs = dur.as_secs() as c_long;
            let ms = dur.subsec_millis() as u64;
            let mut tm = Tm {
                tm_sec: 0,
                tm_min: 0,
                tm_hour: 0,
                tm_mday: 1,
                tm_mon: 0,
                tm_year: 0,
                tm_wday: 0,
                tm_yday: 0,
                tm_isdst: 0,
                tm_gmtoff: 0,
                tm_zone: std::ptr::null(),
            };
            let ok = unsafe { !localtime_r(&raw const secs, &raw mut tm).is_null() };
            if ok {
                let mon = MONTHS.get(tm.tm_mon as usize).copied().unwrap_or("Jan");
                let full = format!(
                    "{:02} {} {:02}:{:02}:{:02}",
                    tm.tm_mday, mon, tm.tm_hour, tm.tm_min, tm.tm_sec
                );
                let short = format!("{:02}:{:02}:{:02}", tm.tm_hour, tm.tm_min, tm.tm_sec);
                let ms_next = (1000u64).saturating_sub(ms).clamp(50, 1000);
                return (full, short, ms_next);
            }
        }
        ("01 Jan 00:00:00".to_string(), "00:00:00".to_string(), 1000)
    }
}

/// Hint Windows memory manager to page out cold working-set pages when CowCode sits idle.
pub fn trim_process_working_set() {
    #[cfg(windows)]
    unsafe {
        let proc = GetCurrentProcess();
        let _ = SetProcessWorkingSetSize(proc, usize::MAX, usize::MAX);
    }
}

#[cfg(test)]
mod tests {
    use super::local_datetime_and_next_ms;

    #[test]
    fn local_datetime_formats_cleanly() {
        let (full, short, ms_next) = local_datetime_and_next_ms();
        assert_eq!(full.len(), 15);
        assert_eq!(short.len(), 8);
        assert!((50..=1000).contains(&ms_next));
    }
}
