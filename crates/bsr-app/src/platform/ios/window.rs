use std::cell::Cell;
use std::ptr::NonNull;
use std::sync::atomic::{AtomicU32, Ordering};

use block2::RcBlock;
use objc2::rc::Retained;
use objc2::runtime::{AnyClass, AnyObject};
use objc2::{msg_send, AllocAnyThread};
use objc2_core_foundation::CGRect;
use objc2_foundation::{NSError, NSNotification, NSNotificationCenter, NSString};
use objc2_ui_kit::{
    UIEdgeInsets, UIInterfaceOrientationMask, UIKeyboardFrameEndUserInfoKey,
    UIKeyboardWillChangeFrameNotification, UIView, UIWindowSceneGeometryPreferencesIOS,
};
use winit::dpi::PhysicalSize;
use winit::platform::ios::{ValidOrientations, WindowAttributesExtIOS};
use winit::raw_window_handle::{HasWindowHandle, RawWindowHandle};
use winit::window::{Window, WindowAttributes};

use super::{ms, scene};

/// UIViewLayoutRegion's corner adaptation axes.
const CORNER_ADAPTATION_HORIZONTAL: usize = 1;
const CORNER_ADAPTATION_VERTICAL: usize = 2;

/// The on-screen keyboard's height over the window in points, as f32 bits.
static KEYBOARD_HEIGHT: AtomicU32 = AtomicU32::new(0);

/// The whole screen, no status bar, every orientation (iPad multitasking resizes the window).
pub(crate) fn window_attributes(
    attributes: WindowAttributes,
    _size: PhysicalSize<u32>,
) -> WindowAttributes {
    attributes
        .with_prefers_status_bar_hidden(true)
        .with_prefers_home_indicator_hidden(true)
        .with_valid_orientations(ValidOrientations::LandscapeAndPortrait)
}

/// winit has no scenes: its window is attached to the app's scene.
pub(crate) fn window_created(window: &Window) {
    scene::attach_window(window);
    watch_keyboard();
}

/// winit's inner size is the safe area; egui keeps its controls inside it.
pub(crate) fn surface_size(window: &Window) -> PhysicalSize<u32> {
    window.outer_size()
}

/// iPadOS 26 windowing: the safe area (top, left, bottom, right, points) with the window controls' corner cleared by
/// vertical adaptation (a left inset would push every row right). None before iOS 26 or before the window exists.
pub(crate) fn corner_safe_insets() -> Option<[f32; 4]> {
    thread_local! {
        static LAST: Cell<[f32; 4]> = const { Cell::new([-1.0; 4]) };
    }
    let class = AnyClass::get(c"UIViewLayoutRegion")?;
    let window = scene::window()?;
    let insets_with = |axis: usize| -> Option<UIEdgeInsets> {
        // SAFETY: iOS 26's +[UIViewLayoutRegion safeAreaLayoutRegionWithCornerAdaptation:] and -[UIView
        // edgeInsetsForLayoutRegion:] on the main thread; the class's presence checked above
        unsafe {
            let region: Option<Retained<AnyObject>> =
                msg_send![class, safeAreaLayoutRegionWithCornerAdaptation: axis];
            let region = region?;
            Some(msg_send![&*window, edgeInsetsForLayoutRegion: &*region])
        }
    };
    let vertical = insets_with(CORNER_ADAPTATION_VERTICAL)?;
    let insets = [
        vertical.top as f32,
        vertical.left as f32,
        vertical.bottom as f32,
        vertical.right as f32,
    ];
    if LAST.with(|last| last.replace(insets)) != insets {
        let plain = window.safeAreaInsets();
        let horizontal = insets_with(CORNER_ADAPTATION_HORIZONTAL);
        println!(
            "{}",
            serde_json::json!({"event": "cornerInsets", "vertical": insets, "horizontal": horizontal.map(|h| [h.top, h.left, h.bottom, h.right]), "plain": [plain.top, plain.left, plain.bottom, plain.right]})
        );
    }
    Some(insets)
}

pub(crate) fn keyboard_height() -> f32 {
    f32::from_bits(KEYBOARD_HEIGHT.load(Ordering::Relaxed))
}

fn watch_keyboard() {
    let block = RcBlock::new(|notification: NonNull<NSNotification>| {
        // SAFETY: the posted notification; userInfo's end frame is an NSValue holding a CGRect (UIKit's documented
        // payload, read with -CGRectValue)
        let end: Option<CGRect> = unsafe {
            notification
                .as_ref()
                .userInfo()
                .and_then(|info| info.objectForKey(UIKeyboardFrameEndUserInfoKey))
                .map(|value| msg_send![&*value, CGRectValue])
        };
        let Some(end) = end else { return };
        let height = scene::window().map_or(0.0, |window| {
            let screen_space = window.screen().coordinateSpace();
            // SAFETY: -[UIView convertRect:fromCoordinateSpace:] (UICoordinateSpace) with the screen's space
            let keyboard: CGRect = unsafe {
                msg_send![&*window, convertRect: end, fromCoordinateSpace: &*screen_space]
            };
            let bottom = window.bounds().size.height;
            (bottom - keyboard.origin.y).clamp(0.0, bottom) as f32
        });
        KEYBOARD_HEIGHT.store(height.to_bits(), Ordering::Relaxed);
        println!(
            "{}",
            serde_json::json!({"event": "keyboard", "height": height, "ms": ms()})
        );
    });
    let center = NSNotificationCenter::defaultCenter();
    // SAFETY: UIKit's constant name; the observer (kept for the process) runs on the main thread
    unsafe {
        std::mem::forget(center.addObserverForName_object_queue_usingBlock(
            Some(UIKeyboardWillChangeFrameNotification),
            None,
            None,
            &block,
        ));
    }
}

/// As the on-screen keyboard does: -[UIKeyInput insertText:] on winit's view; '\u{8}' is deleteBackward.
pub(crate) fn type_text(window: &Window, text: &str) {
    let Ok(handle) = window.window_handle() else {
        return;
    };
    let RawWindowHandle::UiKit(handle) = handle.as_raw() else {
        return;
    };
    // SAFETY: winit's own UIView (it implements UIKeyInput), on the main thread
    let view: &UIView = unsafe { handle.ui_view.cast::<UIView>().as_ref() };
    for character in text.chars() {
        // SAFETY: the UIKeyInput methods winit's view implements
        unsafe {
            if character == '\u{8}' {
                let _: () = msg_send![view, deleteBackward];
            } else {
                let _: () =
                    msg_send![view, insertText: &*NSString::from_str(&character.to_string())];
            }
        }
    }
}

/// "portrait", "landscape" (right) or any other text for every orientation (iOS 16+ requestGeometryUpdate).
pub(crate) fn request_orientation(which: &str) {
    let mask = match which {
        "portrait" => UIInterfaceOrientationMask::Portrait,
        "landscape" => UIInterfaceOrientationMask::LandscapeRight,
        _ => UIInterfaceOrientationMask::All,
    };
    let Some(window_scene) = scene::window().and_then(|window| window.windowScene()) else {
        eprintln!("orientation: no scene");
        return;
    };
    let preferences = UIWindowSceneGeometryPreferencesIOS::initWithInterfaceOrientations(
        UIWindowSceneGeometryPreferencesIOS::alloc(),
        mask,
    );
    let refused = RcBlock::new(|error: NonNull<NSError>| {
        // SAFETY: the error UIKit hands the block
        println!(
            "{}",
            serde_json::json!({"event": "orientationRefused", "error": unsafe { error.as_ref() }.localizedDescription().to_string()})
        );
    });
    window_scene.requestGeometryUpdateWithPreferences_errorHandler(&preferences, Some(&refused));
    println!(
        "{}",
        serde_json::json!({"event": "orientationRequest", "which": which, "ms": ms()})
    );
}
