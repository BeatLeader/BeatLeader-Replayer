use bsr_shell_core::settings::Settings;

/// The bar's beat readout: the beatTime setting ("always", or "mapView" in the map view).
pub(super) fn beats_shown(s: &Settings, map_view: bool) -> bool {
    bsr_shell_play::mapview::beats_shown(s.get("beatTime").and_then(|v| v.as_str()), map_view)
}

pub(super) fn finite(v: f64) -> f64 {
    if v.is_finite() {
        v
    } else {
        0.0
    }
}
