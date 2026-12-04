use std::cell::RefCell;
use std::ptr::NonNull;

use block2::RcBlock;
use objc2::rc::Retained;
use objc2::{define_class, msg_send, ClassType, MainThreadOnly, Message};
use objc2_foundation::{NSNotification, NSNotificationCenter, NSObject, NSObjectProtocol, NSSet};
use objc2_ui_kit::{
    UIOpenURLContext, UIResponder, UIScene, UISceneActivationState, UISceneConnectionOptions,
    UISceneDelegate, UISceneSession, UIView, UIWindow, UIWindowScene, UIWindowSceneDelegate,
};
use winit::raw_window_handle::{HasWindowHandle, RawWindowHandle};

use super::{ms, opened_file};
use crate::platform::apple::{push_files, push_link};

thread_local! {
    static SCENE: RefCell<Option<Retained<UIWindowScene>>> = const { RefCell::new(None) };
    static WINDOW: RefCell<Option<Retained<UIWindow>>> = const { RefCell::new(None) };
}

/// winit's UIWindow, once made (main thread only, as everything UIKit).
pub(super) fn window() -> Option<Retained<UIWindow>> {
    WINDOW.with(|w| w.borrow().clone())
}

fn state_name(scene: &UIScene) -> &'static str {
    match scene.activationState() {
        UISceneActivationState::Unattached => "unattached",
        UISceneActivationState::ForegroundActive => "foregroundActive",
        UISceneActivationState::ForegroundInactive => "foregroundInactive",
        UISceneActivationState::Background => "background",
        _ => "?",
    }
}

fn scene_event(what: &str, scene: &UIScene) {
    println!(
        "{}",
        serde_json::json!({"event": "scene", "what": what, "state": state_name(scene), "ms": ms()})
    );
}

define_class!(
    // UIKit makes it by name (Info.plist UISceneDelegateClassName) on the main thread
    #[unsafe(super(UIResponder, NSObject))]
    #[thread_kind = MainThreadOnly]
    #[name = "BsrSceneDelegate"]
    struct SceneDelegate;

    unsafe impl NSObjectProtocol for SceneDelegate {}

    unsafe impl UISceneDelegate for SceneDelegate {
        #[unsafe(method(scene:willConnectToSession:options:))]
        fn scene_will_connect(
            &self,
            scene: &UIScene,
            _session: &UISceneSession,
            options: &UISceneConnectionOptions,
        ) {
            scene_event("willConnect", scene);
            if let Ok(window_scene) = Retained::downcast::<UIWindowScene>(scene.retain()) {
                SCENE.with(|s| *s.borrow_mut() = Some(window_scene));
            }
            // nil on a plain launch, which the binding's URLContexts() takes for non-null and panics on
            // SAFETY: -[UISceneConnectionOptions URLContexts], a nullable NSSet
            let contexts: Option<Retained<NSSet<UIOpenURLContext>>> =
                unsafe { msg_send![options, URLContexts] };
            if let Some(contexts) = contexts {
                take_url_contexts(&contexts, "launch");
            }
            attach();
        }

        #[unsafe(method(sceneDidDisconnect:))]
        fn scene_did_disconnect(&self, scene: &UIScene) {
            scene_event("didDisconnect", scene);
        }

        #[unsafe(method(sceneDidBecomeActive:))]
        fn scene_did_become_active(&self, scene: &UIScene) {
            scene_event("didBecomeActive", scene);
        }

        #[unsafe(method(sceneWillResignActive:))]
        fn scene_will_resign_active(&self, scene: &UIScene) {
            scene_event("willResignActive", scene);
        }

        #[unsafe(method(sceneWillEnterForeground:))]
        fn scene_will_enter_foreground(&self, scene: &UIScene) {
            scene_event("willEnterForeground", scene);
        }

        #[unsafe(method(sceneDidEnterBackground:))]
        fn scene_did_enter_background(&self, scene: &UIScene) {
            scene_event("didEnterBackground", scene);
        }

        #[unsafe(method(scene:openURLContexts:))]
        fn scene_open_url_contexts(&self, _scene: &UIScene, contexts: &NSSet<UIOpenURLContext>) {
            take_url_contexts(contexts, "running");
        }
    }

    unsafe impl UIWindowSceneDelegate for SceneDelegate {}
);

fn take_url_contexts(contexts: &NSSet<UIOpenURLContext>, when: &str) {
    for context in contexts.iter() {
        let url = context.URL();
        let in_place = context.options().openInPlace();
        if url.isFileURL() {
            match opened_file(&url) {
                Some(path) => {
                    println!(
                        "{}",
                        serde_json::json!({"event": "sceneFile", "when": when, "inPlace": in_place, "path": path.display().to_string(), "ms": ms()})
                    );
                    push_files([path]);
                }
                None => eprintln!(
                    "scene: a file URL that could not be read ({})",
                    url.absoluteString()
                        .map(|s| s.to_string())
                        .unwrap_or_default()
                ),
            }
        } else if let Some(text) = url.absoluteString() {
            let link = text.to_string();
            println!(
                "{}",
                serde_json::json!({"event": "sceneUrl", "when": when, "link": crate::integration::requests::link_for_log(&link), "ms": ms()})
            );
            push_link(link);
        }
    }
}

/// A window without a scene is not shown in a scene app.
fn attach() {
    let Some(scene) = SCENE.with(|s| s.borrow().clone()) else {
        return;
    };
    let Some(window) = window() else {
        return;
    };
    if window
        .windowScene()
        .is_some_and(|ws| Retained::as_ptr(&ws) == Retained::as_ptr(&scene))
    {
        return;
    }
    window.setWindowScene(Some(&scene));
    window.makeKeyAndVisible();
    let frame = window.frame();
    println!(
        "{}",
        serde_json::json!({"event": "sceneAttach", "frame": [frame.size.width, frame.size.height], "ms": ms()})
    );
}

/// winit 0.30 has no scenes: its window goes into the connected scene once both exist.
pub(super) fn attach_window(window: &winit::window::Window) {
    let Ok(handle) = window.window_handle() else {
        return;
    };
    let RawWindowHandle::UiKit(handle) = handle.as_raw() else {
        return;
    };
    // SAFETY: winit's own UIView (alive as long as its window), used on the main thread
    let view: &UIView = unsafe { handle.ui_view.cast::<UIView>().as_ref() };
    let Some(ui_window) = view.window() else {
        eprintln!("scene: winit's view has no window yet");
        return;
    };
    let had_scene = ui_window.windowScene().is_some();
    WINDOW.with(|w| *w.borrow_mut() = Some(ui_window));
    let connected = SCENE.with(|s| s.borrow().is_some());
    println!(
        "{}",
        serde_json::json!({"event": "winitWindow", "sceneConnected": connected, "windowHadScene": had_scene, "ms": ms()})
    );
    attach();
}

/// Before the event loop: the scene delegate's class registered (UIKit looks it up by name), the UIApplication
/// notifications logged.
pub(super) fn install() {
    let class = SceneDelegate::class();
    println!(
        "{}",
        serde_json::json!({"event": "sceneDelegateClass", "name": class.name().to_string_lossy(), "ms": ms()})
    );
    let center = NSNotificationCenter::defaultCenter();
    // SAFETY: UIKit's constant notification names
    let names = unsafe {
        [
            (
                "didFinishLaunching",
                objc2_ui_kit::UIApplicationDidFinishLaunchingNotification,
            ),
            (
                "didBecomeActive",
                objc2_ui_kit::UIApplicationDidBecomeActiveNotification,
            ),
            (
                "willResignActive",
                objc2_ui_kit::UIApplicationWillResignActiveNotification,
            ),
            (
                "willEnterForeground",
                objc2_ui_kit::UIApplicationWillEnterForegroundNotification,
            ),
            (
                "didEnterBackground",
                objc2_ui_kit::UIApplicationDidEnterBackgroundNotification,
            ),
            (
                "willTerminate",
                objc2_ui_kit::UIApplicationWillTerminateNotification,
            ),
            (
                "didReceiveMemoryWarning",
                objc2_ui_kit::UIApplicationDidReceiveMemoryWarningNotification,
            ),
        ]
    };
    for (label, name) in names {
        let block = RcBlock::new(move |_notification: NonNull<NSNotification>| {
            println!(
                "{}",
                serde_json::json!({"event": "uiApp", "what": label, "ms": ms()})
            );
        });
        // SAFETY: the observer (kept for the process) runs the block on the posting (main) thread
        let observer = unsafe {
            center.addObserverForName_object_queue_usingBlock(Some(name), None, None, &block)
        };
        std::mem::forget(observer);
    }
}
