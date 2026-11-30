//! Daily on/off window for the bypass ("включать обход с 18:00 до 02:00").

#[repr(C)]
#[derive(Default)]
struct SystemTime {
    year: u16,
    month: u16,
    day_of_week: u16,
    day: u16,
    hour: u16,
    minute: u16,
    second: u16,
    milliseconds: u16,
}

#[link(name = "kernel32")]
unsafe extern "system" {
    fn GetLocalTime(out: *mut SystemTime);
}

/// Minutes since local midnight, 0..=1439.
pub fn local_minutes() -> u32 {
    let mut st = SystemTime::default();
    unsafe { GetLocalTime(&mut st) };
    (st.hour as u32 % 24) * 60 + (st.minute as u32 % 60)
}

/// Parses "HH:MM" (or "H:MM") into minutes since midnight.
pub fn parse_hhmm(text: &str) -> Option<u32> {
    let (h, m) = text.trim().split_once(':')?;
    let h: u32 = h.trim().parse().ok()?;
    let m: u32 = m.trim().parse().ok()?;
    if h > 23 || m > 59 {
        return None;
    }
    Some(h * 60 + m)
}

pub fn fmt_hhmm(minutes: u32) -> String {
    format!("{:02}:{:02}", (minutes / 60) % 24, minutes % 60)
}

/// True when `now` is inside the [on, off) window. Windows may wrap midnight
/// (18:00 → 02:00); equal ends mean the whole day.
pub fn in_window(on: u32, off: u32, now: u32) -> bool {
    if on == off {
        return true;
    }
    if on < off {
        now >= on && now < off
    } else {
        now >= on || now < off
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn parses_and_formats() {
        assert_eq!(parse_hhmm("18:00"), Some(18 * 60));
        assert_eq!(parse_hhmm(" 2:5 "), Some(125));
        assert_eq!(parse_hhmm("24:00"), None);
        assert_eq!(parse_hhmm("12:60"), None);
        assert_eq!(parse_hhmm("noon"), None);
        assert_eq!(fmt_hhmm(18 * 60 + 5), "18:05");
    }

    #[test]
    fn windows() {
        let on = 18 * 60;
        let off = 2 * 60;
        assert!(in_window(on, off, 20 * 60));
        assert!(in_window(on, off, 1 * 60));
        assert!(!in_window(on, off, 12 * 60));
        assert!(!in_window(on, off, 2 * 60));
        assert!(in_window(on, off, 18 * 60));
        // Daytime window, same-day.
        assert!(in_window(9 * 60, 17 * 60, 12 * 60));
        assert!(!in_window(9 * 60, 17 * 60, 18 * 60));
        // Equal ends = all day.
        assert!(in_window(600, 600, 0));
        assert!(in_window(600, 600, 1439));
    }

    #[test]
    fn local_time_is_sane() {
        assert!(local_minutes() < 24 * 60);
    }
}
