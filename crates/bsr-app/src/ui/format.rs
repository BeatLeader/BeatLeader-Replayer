use bsr_shell_core::settings::Settings;

pub fn format_seconds(time: f64) -> String {
    let time = if time.is_finite() && time >= 0.0 {
        time
    } else {
        0.0
    };
    let hrs = (time / 3600.0) as u64;
    let mins = ((time % 3600.0) / 60.0) as u64;
    let secs = time as u64 % 60;
    let mut s = String::new();
    if hrs > 0 {
        s += &format!("{hrs}:{}", if mins < 10 { "0" } else { "" });
    }
    s += &format!("{mins}:{}{secs}", if secs < 10 { "0" } else { "" });
    s
}

pub fn format_seconds_precise(time: f64) -> String {
    let t = if time.is_finite() && time >= 0.0 {
        time
    } else {
        0.0
    };
    format!(
        "{}.{:03}",
        format_seconds(t),
        ((t - t.floor()) * 1000.0).round() as u64
    )
}

pub(super) fn beats_shown(s: &Settings, map_view: bool) -> bool {
    s.is("beatTime", "always") || (s.is("beatTime", "mapView") && map_view)
}

/// Rounded to the thousandth first: a beat on a grid line reads x.000, never x.999.
pub(super) fn format_beat(beat: f64) -> String {
    let r = (beat * 1000.0).round() / 1000.0;
    format!("{:.3}", if r == 0.0 { 0.0 } else { r })
}

pub(super) fn finite(v: f64) -> f64 {
    if v.is_finite() {
        v
    } else {
        0.0
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn formats_seconds_as_timeline_js() {
        assert_eq!(format_seconds(0.0), "0:00");
        assert_eq!(format_seconds(65.9), "1:05");
        assert_eq!(format_seconds(3725.0), "1:02:05");
        assert_eq!(format_seconds(f64::NAN), "0:00");
    }
}
