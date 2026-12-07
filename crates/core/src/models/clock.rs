//! The local wall clock: std has no time zones, so `localtime_r` on unix and the system's time
//! zone through `windows-sys` on Windows.

use super::status::clock_text;

/// Local wall-clock `(hour, minute, second)`.
pub fn local_time() -> (u32, u32, u32) {
    hms(now_unix() as i64)
}

/// `HH:MM` local time of a Unix time.
pub fn clock_of(unix: u64) -> String {
    let (h, m, _) = hms(unix as i64);
    clock_text(h, m)
}

/// Elapsed time as `now`, `45s`, `4m`, `2h`, `3d` (one unit; under 5 s is `now`; negative or NaN is
/// `now`). Unlike `workspace::models::short_age` (`42s`, `4m`, `1h 2m`: two units, no `now`/`d`).
pub fn age_short(secs: f64) -> String {
    let s = secs.max(0.0) as u64;
    match s {
        0..=4 => "now".into(),
        5..=59 => format!("{s}s"),
        60..=3599 => format!("{}m", s / 60),
        3600..=86_399 => format!("{}h", s / 3600),
        _ => format!("{}d", s / 86_400),
    }
}

/// Seconds since the Unix epoch (0 before it). Core's one wall clock: `prefs::update_check`
/// re-exports it and the accounts panel calls it.
pub fn now_unix() -> u64 {
    std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map_or(0, |d| d.as_secs())
}

/// Local `(hour, minute, second)` of a Unix time; UTC when the system cannot convert it.
pub fn hms(unix: i64) -> (u32, u32, u32) {
    local::hms(unix)
}

#[cfg(unix)]
mod local {
    //! `localtime_r` from the system C library (always linked on macOS); std has no time zones.
    use std::os::raw::{c_char, c_int, c_long};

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
        tm_zone: *mut c_char,
    }

    extern "C" {
        fn localtime_r(time: *const i64, out: *mut Tm) -> *mut Tm;
    }

    pub fn hms(unix: i64) -> (u32, u32, u32) {
        let mut tm = Tm {
            tm_sec: 0,
            tm_min: 0,
            tm_hour: 0,
            tm_mday: 0,
            tm_mon: 0,
            tm_year: 0,
            tm_wday: 0,
            tm_yday: 0,
            tm_isdst: 0,
            tm_gmtoff: 0,
            tm_zone: std::ptr::null_mut(),
        };
        // SAFETY: both pointers are valid for the call; `Tm` matches Darwin's `struct tm`.
        let ok = unsafe { !localtime_r(&unix, &mut tm).is_null() };
        if !ok {
            let s = unix.rem_euclid(86_400) as u32;
            return (s / 3600, s / 60 % 60, s % 60);
        }
        (tm.tm_hour as u32, tm.tm_min as u32, tm.tm_sec as u32)
    }
}

#[cfg(windows)]
mod local {
    //! Windows: UTC `SYSTEMTIME` from the unix time, then the system's current time zone.
    use windows_sys::Win32::Foundation::{FILETIME, SYSTEMTIME};
    use windows_sys::Win32::System::Time::{FileTimeToSystemTime, SystemTimeToTzSpecificLocalTime};

    pub fn hms(unix: i64) -> (u32, u32, u32) {
        let fallback = || {
            let s = unix.rem_euclid(86_400) as u32;
            (s / 3600, s / 60 % 60, s % 60)
        };
        // 100 ns ticks since 1601-01-01.
        let Some(ticks) = unix
            .checked_add(11_644_473_600)
            .and_then(|s| u64::try_from(s).ok())
            .and_then(|s| s.checked_mul(10_000_000))
        else {
            return fallback();
        };
        let ft = FILETIME {
            dwLowDateTime: ticks as u32,
            dwHighDateTime: (ticks >> 32) as u32,
        };
        // SAFETY: plain out-parameters on the stack; a null zone means the current one.
        unsafe {
            let mut utc: SYSTEMTIME = std::mem::zeroed();
            let mut local: SYSTEMTIME = std::mem::zeroed();
            if FileTimeToSystemTime(&ft, &mut utc) == 0
                || SystemTimeToTzSpecificLocalTime(std::ptr::null(), &utc, &mut local) == 0
            {
                return fallback();
            }
            (
                u32::from(local.wHour),
                u32::from(local.wMinute),
                u32::from(local.wSecond),
            )
        }
    }
}
