use objc2_core_graphics::{
    CGDirectDisplayID, CGDisplayCopyAllDisplayModes, CGDisplayCopyDisplayMode, CGDisplayMode,
};
use winit::platform::macos::MonitorHandleExtMacOS;
use winit::window::Window;

/// IOGraphicsTypes.h kDisplayModeNativeFlag: the mode of the panel's own pixels.
const NATIVE_MODE: u32 = 0x0200_0000;

/// A display set to more space than its panel has pixels for ("More Space") is drawn larger and shrunk by the system:
/// the panel's share of those pixels, per axis.
pub(crate) fn panel_scale(window: &Window) -> f64 {
    window
        .current_monitor()
        .and_then(|monitor| display_scale(monitor.native_id()))
        .unwrap_or(1.0)
}

/// None: no such display, or one that names no native mode (virtual displays).
fn display_scale(display: CGDirectDisplayID) -> Option<f64> {
    let drawn = pixels(&*CGDisplayCopyDisplayMode(display)?);
    // SAFETY: no options are passed.
    let modes = unsafe { CGDisplayCopyAllDisplayModes(display, None) }?;
    // SAFETY: the array holds CGDisplayModes only.
    let modes = unsafe { modes.cast_unchecked::<CGDisplayMode>() };
    let native = modes
        .iter()
        .filter(|mode| CGDisplayMode::io_flags(Some(mode)) & NATIVE_MODE != 0)
        .map(|mode| pixels(&mode));
    largest_share(drawn, native)
}

fn pixels(mode: &CGDisplayMode) -> [usize; 2] {
    [
        CGDisplayMode::pixel_width(Some(mode)),
        CGDisplayMode::pixel_height(Some(mode)),
    ]
}

/// Of several native modes the one that keeps the most; at most 1.
fn largest_share(drawn: [usize; 2], native: impl Iterator<Item = [usize; 2]>) -> Option<f64> {
    if drawn.contains(&0) {
        return None;
    }
    native
        .filter(|panel| !panel.contains(&0))
        .map(|panel| {
            let share = |axis: usize| panel[axis] as f64 / drawn[axis] as f64;
            share(0).max(share(1))
        })
        .reduce(f64::max)
        .map(|share| share.min(1.0))
}

#[cfg(test)]
mod tests {
    use super::*;

    fn share(drawn: [usize; 2], native: &[[usize; 2]]) -> Option<f64> {
        largest_share(drawn, native.iter().copied())
    }

    #[test]
    fn more_space_gives_the_panels_share() {
        let scale = share([4112, 2658], &[[3456, 2234]]).unwrap();
        assert_eq!((4112.0 * scale).round(), 3456.0);
        assert_eq!(share([5120, 2880], &[[3840, 2160]]), Some(0.75));
    }

    #[test]
    fn a_display_at_or_below_its_panel_stays_at_one() {
        assert_eq!(share([3456, 2234], &[[3456, 2234]]), Some(1.0));
        assert_eq!(share([3024, 1964], &[[3456, 2234]]), Some(1.0));
    }

    #[test]
    fn several_native_modes_keep_the_most_pixels() {
        assert_eq!(
            share([5120, 2880], &[[3840, 2160], [4096, 2160]]),
            Some(0.8)
        );
    }

    #[test]
    fn no_native_mode_gives_none() {
        assert_eq!(share([3840, 2160], &[]), None);
        assert_eq!(share([0, 0], &[[3840, 2160]]), None);
        assert_eq!(share([3840, 2160], &[[0, 0]]), None);
    }
}
