//! iOS / iPadOS. Apps built with the iOS 27 SDK must adopt the scene life cycle (TN3187) but winit 0.30 has no scenes
//! (UIApplicationMain without a delegate, a UIWindow from initWithFrame:): the Info.plist's scene manifest names
//! BsrSceneDelegate, which keeps the UIWindowScene, and winit's window is put into it once both exist. The scene's URLs
//! go to the same queues as macOS' Apple events. Also the container's folders, UIPasteboard, openURL, the audio
//! session, the document picker, memory and the system fonts (CoreText).

use std::cell::RefCell;
use std::path::PathBuf;
use std::ptr::NonNull;

use objc2::rc::Retained;
use objc2::{define_class, ClassType, MainThreadMarker, MainThreadOnly, Message};
use objc2_foundation::{
    NSNotification, NSNotificationCenter, NSObject, NSObjectProtocol, NSSet, NSString, NSURL,
};
use objc2_ui_kit::{
    UIApplication, UIDocumentPickerDelegate, UIOpenURLContext, UIResponder, UIScene,
    UISceneConnectionOptions, UISceneDelegate, UISceneSession, UIView, UIWindow, UIWindowScene,
    UIWindowSceneDelegate,
};

/// Ms since the process started, for the event log.
fn ms() -> f64 {
    let start = crate::app::PROCESS_START.get_or_init(std::time::Instant::now);
    (start.elapsed().as_secs_f64() * 10000.0).round() / 10.0
}

thread_local! {
    /// Main thread only, as everything UIKit.
    static SCENE: RefCell<Option<Retained<UIWindowScene>>> = const { RefCell::new(None) };
    /// winit's UIWindow, once made.
    static WINDOW: RefCell<Option<Retained<UIWindow>>> = const { RefCell::new(None) };
}

fn state_name(scene: &UIScene) -> &'static str {
    use objc2_ui_kit::UISceneActivationState as S;
    match scene.activationState() {
        S::Unattached => "unattached",
        S::ForegroundActive => "foregroundActive",
        S::ForegroundInactive => "foregroundInactive",
        S::Background => "background",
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
    pub struct SceneDelegate;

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
            if let Ok(ws) = Retained::downcast::<UIWindowScene>(scene.retain()) {
                SCENE.with(|s| *s.borrow_mut() = Some(ws));
            }
            // the launch's own links / files; nil on a plain launch, which the binding's URLContexts() takes for
            // non-null and panics on
            // SAFETY: -[UISceneConnectionOptions URLContexts], a nullable NSSet
            let contexts: Option<Retained<NSSet<UIOpenURLContext>>> =
                unsafe { objc2::msg_send![options, URLContexts] };
            if let Some(c) = contexts {
                take_url_contexts(&c, "launch");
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

        // a link or a file while the app runs
        #[unsafe(method(scene:openURLContexts:))]
        fn scene_open_url_contexts(&self, _scene: &UIScene, contexts: &NSSet<UIOpenURLContext>) {
            take_url_contexts(contexts, "running");
        }
    }

    unsafe impl UIWindowSceneDelegate for SceneDelegate {}
);

/// Links go to the links' queue, file URLs to the files' queue.
fn take_url_contexts(contexts: &NSSet<UIOpenURLContext>, when: &str) {
    for ctx in contexts.iter() {
        let url = ctx.URL();
        let in_place = ctx.options().openInPlace();
        if url.isFileURL() {
            match opened_file(&url) {
                Some(p) => {
                    println!(
                        "{}",
                        serde_json::json!({"event": "sceneFile", "when": when, "inPlace": in_place, "path": p.display().to_string(), "ms": ms()})
                    );
                    if let Ok(mut o) = super::OPENED.lock() {
                        o.push(p);
                    }
                }
                None => eprintln!(
                    "scene: a file URL that could not be read ({})",
                    url.absoluteString()
                        .map(|s| s.to_string())
                        .unwrap_or_default()
                ),
            }
        } else if let Some(s) = url.absoluteString() {
            let link = s.to_string();
            println!(
                "{}",
                serde_json::json!({"event": "sceneUrl", "when": when, "link": crate::instance::short(&link), "ms": ms()})
            );
            if let Ok(mut q) = super::OPENED_URLS.lock() {
                q.push(link);
            }
        }
    }
}

/// A security-scoped file (opened in place) is copied into tmp/Opened under a new name while its access is open, so the
/// loads (later, on their threads) read a file of the app's own; any other file is read where it is.
fn opened_file(url: &NSURL) -> Option<PathBuf> {
    let path = PathBuf::from(url.path()?.to_string());
    // SAFETY: balanced by stopAccessingSecurityScopedResource below when it returned true
    let scoped = unsafe { url.startAccessingSecurityScopedResource() };
    if !scoped {
        return Some(path);
    }
    let dir = std::env::temp_dir().join("Opened");
    let _ = std::fs::create_dir_all(&dir);
    let name = path
        .file_name()
        .map(|n| n.to_string_lossy().into_owned())
        .unwrap_or_else(|| "file".into());
    let mut dest = dir.join(&name);
    let mut n = 1;
    while dest.exists() {
        n += 1;
        dest = dir.join(format!("{n}-{name}"));
    }
    let copied = std::fs::copy(&path, &dest);
    // SAFETY: the access opened above
    unsafe { url.stopAccessingSecurityScopedResource() };
    match copied {
        Ok(bytes) => {
            println!(
                "{}",
                serde_json::json!({"event": "openedCopy", "from": path.display().to_string(), "to": dest.display().to_string(), "bytes": bytes})
            );
            Some(dest)
        }
        Err(e) => {
            eprintln!("{}: {e}", path.display());
            None
        }
    }
}

/// winit's window put into the connected scene once both exist: a window without a scene is not shown in a scene app.
fn attach() {
    let Some(scene) = SCENE.with(|s| s.borrow().clone()) else {
        return;
    };
    let Some(window) = WINDOW.with(|w| w.borrow().clone()) else {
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

/// Right after winit made its window.
pub fn attach_window(window: &winit::window::Window) {
    use winit::raw_window_handle::{HasWindowHandle, RawWindowHandle};
    let Ok(handle) = window.window_handle() else {
        return;
    };
    let RawWindowHandle::UiKit(h) = handle.as_raw() else {
        return;
    };
    // SAFETY: winit's own UIView (alive as long as its window), used on the main thread
    let view: &UIView = unsafe { h.ui_view.cast::<UIView>().as_ref() };
    let Some(uiwindow) = view.window() else {
        eprintln!("scene: winit's view has no window yet");
        return;
    };
    let had_scene = uiwindow.windowScene().is_some();
    WINDOW.with(|w| *w.borrow_mut() = Some(uiwindow));
    let connected = SCENE.with(|s| s.borrow().is_some());
    println!(
        "{}",
        serde_json::json!({"event": "winitWindow", "sceneConnected": connected, "windowHadScene": had_scene, "ms": ms()})
    );
    attach();
}

/// Before the event loop: registers the scene delegate's class (UIKit looks it up by name) and logs the UIApplication
/// notifications.
pub fn install() {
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
        let block = block2::RcBlock::new(move |_n: NonNull<NSNotification>| {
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

/// The logs go to Documents/Logs, which the Files app shows (UIFileSharingEnabled).
pub fn user_dirs() -> super::UserDirs {
    let home = std::env::var_os("HOME").map(PathBuf::from);
    super::UserDirs {
        config: home
            .as_ref()
            .map(|h| h.join("Library").join("Application Support")),
        cache: home.as_ref().map(|h| h.join("Library").join("Caches")),
        logs: home.as_ref().map(|h| h.join("Documents").join("Logs")),
    }
}

/// The general pasteboard's text (UIPasteboard; iOS may ask the user once per app before a paste from another app).
pub fn clipboard_text() -> Option<String> {
    let board = objc2_ui_kit::UIPasteboard::generalPasteboard();
    // SAFETY: a property read on the shared pasteboard
    unsafe { board.string() }.map(|s| s.to_string())
}

pub fn set_clipboard_text(text: &str) {
    let board = objc2_ui_kit::UIPasteboard::generalPasteboard();
    // SAFETY: as above
    unsafe { board.setString(Some(&NSString::from_str(text))) };
}

/// An https link in Safari (or the app that claims it), through UIApplication openURL.
pub fn open_url(url: &str) {
    if !url.starts_with("https://") {
        return;
    }
    let Some(mtm) = MainThreadMarker::new() else {
        return;
    };
    let Some(u) = NSURL::URLWithString(&NSString::from_str(url)) else {
        return;
    };
    let app = UIApplication::sharedApplication(mtm);
    let options = objc2_foundation::NSDictionary::new();
    // SAFETY: an empty options dictionary, no completion handler
    unsafe { app.openURL_options_completionHandler(&u, &options, None) };
}

/// iPadOS 26 windowing: the safe area (top, left, bottom, right, points) with the window controls' corner cleared by
/// vertical adaptation (a left inset would push every row right). None before iOS 26 or before the window exists.
pub fn corner_safe_insets() -> Option<[f32; 4]> {
    use objc2::runtime::{AnyClass, AnyObject};
    use objc2_ui_kit::UIEdgeInsets;
    thread_local! {
        static LAST: std::cell::Cell<[f32; 4]> = const { std::cell::Cell::new([-1.0; 4]) };
    }
    let class = AnyClass::get(c"UIViewLayoutRegion")?;
    let window = WINDOW.with(|w| w.borrow().clone())?;
    let at = |axis: usize| -> Option<UIEdgeInsets> {
        // SAFETY: iOS 26's +[UIViewLayoutRegion safeAreaLayoutRegionWithCornerAdaptation:] (axis 0 none, 1 horizontal,
        // 2 vertical) and -[UIView edgeInsetsForLayoutRegion:] on the main thread; the class's presence checked above
        unsafe {
            let region: Option<Retained<AnyObject>> =
                objc2::msg_send![class, safeAreaLayoutRegionWithCornerAdaptation: axis];
            let region = region?;
            Some(objc2::msg_send![&*window, edgeInsetsForLayoutRegion: &*region])
        }
    };
    let v = at(2)?;
    let out = [v.top as f32, v.left as f32, v.bottom as f32, v.right as f32];
    if LAST.with(|l| l.replace(out)) != out {
        let plain = window.safeAreaInsets();
        let h = at(1);
        println!(
            "{}",
            serde_json::json!({"event": "cornerInsets", "vertical": out, "horizontal": h.map(|h| [h.top, h.left, h.bottom, h.right]), "plain": [plain.top, plain.left, plain.bottom, plain.right]})
        );
    }
    Some(out)
}

/// The app's own link handed to openURL as another app would; it comes back through the scene's openURLContexts
/// (simctl openurl makes iPadOS 26 ask for a confirmation first).
pub fn open_own_link(url: &str) {
    if !url.starts_with("beatleader-replays://") {
        return;
    }
    let Some(mtm) = MainThreadMarker::new() else {
        return;
    };
    let Some(u) = NSURL::URLWithString(&NSString::from_str(url)) else {
        return;
    };
    let app = UIApplication::sharedApplication(mtm);
    let options = objc2_foundation::NSDictionary::new();
    // SAFETY: as open_url
    unsafe { app.openURL_options_completionHandler(&u, &options, None) };
}

/// A pause the system asked for, from the session's threads: "interruption" (a call, Siri, another app's audio) or
/// "headphones" (the route's old device went away: iOS's rule for media apps).
static PAUSE_REQUEST: std::sync::Mutex<Option<&'static str>> = std::sync::Mutex::new(None);

pub fn take_pause_request() -> Option<&'static str> {
    PAUSE_REQUEST.lock().ok().and_then(|mut p| p.take())
}

/// Before the audio device opens: the playback category (plays with the silent switch on; Now Playing needs it), the
/// session active, its interruption / route-change notifications watched. cpal's iOS host sets neither.
pub fn audio_session_start() {
    use objc2_avf_audio::{
        AVAudioSession, AVAudioSessionCategoryPlayback, AVAudioSessionInterruptionNotification,
        AVAudioSessionInterruptionTypeKey, AVAudioSessionRouteChangeNotification,
        AVAudioSessionRouteChangeReasonKey,
    };
    static WATCHED: std::sync::Once = std::sync::Once::new();
    // SAFETY: the shared session; the category is AVFAudio's constant
    let (category, active) = unsafe {
        let s = AVAudioSession::sharedInstance();
        let c = match AVAudioSessionCategoryPlayback {
            Some(cat) => s
                .setCategory_error(cat)
                .map_err(|e| e.localizedDescription().to_string()),
            None => Err("no playback category".into()),
        };
        (
            c,
            s.setActive_error(true)
                .map_err(|e| e.localizedDescription().to_string()),
        )
    };
    println!(
        "{}",
        serde_json::json!({"event": "audioSession", "category": category.err().unwrap_or_else(|| "playback".into()), "active": active.err().map_or(serde_json::Value::Bool(true), serde_json::Value::from)})
    );
    WATCHED.call_once(|| {
        let center = NSNotificationCenter::defaultCenter();
        // the notification's userInfo[key] as an unsigned number
        fn number(n: NonNull<NSNotification>, key: Option<&'static NSString>) -> Option<usize> {
            // SAFETY: the posted notification, alive through the block; a dictionary read
            let info = unsafe { n.as_ref() }.userInfo()?;
            let v = info.objectForKey(key?)?;
            v.downcast_ref::<objc2_foundation::NSNumber>()
                .map(|n| n.unsignedIntegerValue())
        }
        let route = block2::RcBlock::new(|n: NonNull<NSNotification>| {
            // SAFETY: AVFAudio's constant key
            let reason = number(n, unsafe { AVAudioSessionRouteChangeReasonKey });
            println!(
                "{}",
                serde_json::json!({"event": "audioRoute", "reason": reason})
            );
            // AVAudioSessionRouteChangeReasonOldDeviceUnavailable: headphones out, a Bluetooth device gone
            if reason == Some(2) {
                if let Ok(mut p) = PAUSE_REQUEST.lock() {
                    *p = Some("headphones");
                }
            }
        });
        let interruption = block2::RcBlock::new(|n: NonNull<NSNotification>| {
            // SAFETY: as above
            let kind = number(n, unsafe { AVAudioSessionInterruptionTypeKey });
            println!(
                "{}",
                serde_json::json!({"event": "audioInterruption", "type": kind})
            );
            // AVAudioSessionInterruptionTypeBegan; the end resumes nothing: the user presses play
            if kind == Some(1) {
                if let Ok(mut p) = PAUSE_REQUEST.lock() {
                    *p = Some("interruption");
                }
            }
        });
        // SAFETY: AVFAudio's constant names; the observers (kept for the process) run the blocks on the posting threads
        unsafe {
            for (name, block) in [
                (AVAudioSessionRouteChangeNotification, &route),
                (AVAudioSessionInterruptionNotification, &interruption),
            ] {
                if let Some(name) = name {
                    std::mem::forget(center.addObserverForName_object_queue_usingBlock(
                        Some(name),
                        None,
                        None,
                        block,
                    ));
                }
            }
        }
    });
}

/// Asks the scene for "portrait", "landscape" (right) or "any" orientation (iOS 16+ requestGeometryUpdate).
pub fn request_orientation(which: &str) {
    use objc2::AllocAnyThread;
    use objc2_ui_kit::{UIInterfaceOrientationMask as M, UIWindowSceneGeometryPreferencesIOS};
    let mask = match which {
        "portrait" => M::Portrait,
        "landscape" => M::LandscapeRight,
        _ => M::All,
    };
    let Some(scene) = WINDOW.with(|w| w.borrow().as_ref().and_then(|w| w.windowScene())) else {
        eprintln!("orientation: no scene");
        return;
    };
    let prefs = UIWindowSceneGeometryPreferencesIOS::initWithInterfaceOrientations(
        UIWindowSceneGeometryPreferencesIOS::alloc(),
        mask,
    );
    let handler = block2::RcBlock::new(|e: NonNull<objc2_foundation::NSError>| {
        // SAFETY: the error UIKit hands the block
        println!(
            "{}",
            serde_json::json!({"event": "orientationRefused", "error": unsafe { e.as_ref() }.localizedDescription().to_string()})
        );
    });
    scene.requestGeometryUpdateWithPreferences_errorHandler(&prefs, Some(&handler));
    println!(
        "{}",
        serde_json::json!({"event": "orientationRequest", "which": which, "ms": ms()})
    );
}

/// The on-screen keyboard's height over the window in points (f32 bits; 0: none).
static KEYBOARD: std::sync::atomic::AtomicU32 = std::sync::atomic::AtomicU32::new(0);

pub fn keyboard_height() -> f32 {
    f32::from_bits(KEYBOARD.load(std::sync::atomic::Ordering::Relaxed))
}

/// Watches the keyboard's end frame against the window's, keeping the overlap's height.
pub fn watch_keyboard() {
    use objc2_core_foundation::CGRect;
    let block = block2::RcBlock::new(|n: NonNull<NSNotification>| {
        // SAFETY: the posted notification; userInfo's end frame is an NSValue holding a CGRect (UIKit's documented
        // payload, read with -CGRectValue)
        let end: Option<CGRect> = unsafe {
            n.as_ref()
                .userInfo()
                .and_then(|info| info.objectForKey(objc2_ui_kit::UIKeyboardFrameEndUserInfoKey))
                .map(|v| objc2::msg_send![&*v, CGRectValue])
        };
        let Some(end) = end else { return };
        let height = WINDOW.with(|w| {
            let w = w.borrow();
            let Some(w) = w.as_ref() else { return 0.0 };
            // the keyboard's top in the window's points (its frame is in the screen's coordinate space)
            let space = w.screen().coordinateSpace();
            // SAFETY: -[UIView convertRect:fromCoordinateSpace:] (UICoordinateSpace) with the screen's space
            let r: CGRect =
                unsafe { objc2::msg_send![&**w, convertRect: end, fromCoordinateSpace: &*space] };
            let bottom = w.bounds().size.height;
            (bottom - r.origin.y).clamp(0.0, bottom) as f32
        });
        KEYBOARD.store(height.to_bits(), std::sync::atomic::Ordering::Relaxed);
        println!(
            "{}",
            serde_json::json!({"event": "keyboard", "height": height, "ms": ms()})
        );
    });
    let center = NSNotificationCenter::defaultCenter();
    // SAFETY: UIKit's constant name; the observer (kept for the process) runs on the main thread
    unsafe {
        std::mem::forget(center.addObserverForName_object_queue_usingBlock(
            Some(objc2_ui_kit::UIKeyboardWillChangeFrameNotification),
            None,
            None,
            &block,
        ));
    }
}

/// Types text as the on-screen keyboard does: -[UIKeyInput insertText:] on winit's view; "\u{8}" deleteBackward.
pub fn type_text(window: &winit::window::Window, text: &str) {
    use winit::raw_window_handle::{HasWindowHandle, RawWindowHandle};
    let Ok(handle) = window.window_handle() else {
        return;
    };
    let RawWindowHandle::UiKit(h) = handle.as_raw() else {
        return;
    };
    // SAFETY: winit's own UIView (it implements UIKeyInput), on the main thread
    let view: &UIView = unsafe { h.ui_view.cast::<UIView>().as_ref() };
    for c in text.chars() {
        // SAFETY: the UIKeyInput methods winit's view implements
        unsafe {
            if c == '\u{8}' {
                let _: () = objc2::msg_send![view, deleteBackward];
            } else {
                let _: () =
                    objc2::msg_send![view, insertText: &*NSString::from_str(&c.to_string())];
            }
        }
    }
}

thread_local! {
    /// The picker on screen: its delegate (the picker holds it weakly) and where its answer goes.
    static PICKER: RefCell<Option<(Retained<PickerDelegate>, std::sync::mpsc::Sender<Vec<PathBuf>>)>> = const { RefCell::new(None) };
    /// The last picker made, for dismiss_picker.
    static PICKER_VC: RefCell<Option<Retained<objc2_ui_kit::UIDocumentPickerViewController>>> = const { RefCell::new(None) };
}

define_class!(
    #[unsafe(super(NSObject))]
    #[thread_kind = MainThreadOnly]
    #[name = "BsrPickerDelegate"]
    pub struct PickerDelegate;

    unsafe impl NSObjectProtocol for PickerDelegate {}

    unsafe impl UIDocumentPickerDelegate for PickerDelegate {
        #[unsafe(method(documentPicker:didPickDocumentsAtURLs:))]
        fn picked(
            &self,
            _controller: &objc2_ui_kit::UIDocumentPickerViewController,
            urls: &objc2_foundation::NSArray<NSURL>,
        ) {
            let paths: Vec<PathBuf> = urls.iter().filter_map(|u| picked_path(&u)).collect();
            println!(
                "{}",
                serde_json::json!({"event": "documentPicker", "picked": paths.iter().map(|p| p.display().to_string()).collect::<Vec<_>>()})
            );
            answer(paths);
        }

        #[unsafe(method(documentPickerWasCancelled:))]
        fn cancelled(&self, _controller: &objc2_ui_kit::UIDocumentPickerViewController) {
            println!(
                "{}",
                serde_json::json!({"event": "documentPicker", "picked": [], "cancelled": true})
            );
            answer(Vec::new());
        }
    }
);

fn answer(paths: Vec<PathBuf>) {
    if let Some((_, tx)) = PICKER.with(|p| p.borrow_mut().take()) {
        let _ = tx.send(paths);
    }
}

/// A picked URL as a path the loads read: a file copied into tmp/Opened while its security scope is open (opened_file);
/// a folder (a map's) keeps its scope open for the session (its files are read later, by the load's threads).
fn picked_path(url: &NSURL) -> Option<PathBuf> {
    let path = PathBuf::from(url.path()?.to_string());
    if path.is_dir() || url.hasDirectoryPath() {
        // SAFETY: the folder's scope stays open (never stopped) while the app runs
        let scoped = unsafe { url.startAccessingSecurityScopedResource() };
        println!(
            "{}",
            serde_json::json!({"event": "pickedFolder", "path": path.display().to_string(), "scoped": scoped})
        );
        return Some(path);
    }
    opened_file(url)
}

/// Types from the panel's spec, presented over winit's view controller; the answer on `tx` (empty: cancelled). A save
/// has no picker: the file goes into the app's Documents folder.
pub fn document_picker(
    kind: super::FileDialog,
    name: &str,
    tx: std::sync::mpsc::Sender<Vec<PathBuf>>,
) {
    use objc2_uniform_type_identifiers::UTType;
    let spec = super::panel_spec(kind, name);
    if spec.save {
        let dir = std::env::var_os("HOME").map(|h| PathBuf::from(h).join("Documents"));
        let path = dir.map(|d| d.join(spec.name.clone().unwrap_or_else(|| "export.json".into())));
        println!(
            "{}",
            serde_json::json!({"event": "documentPicker", "kind": format!("{kind:?}"), "saveTo": path.as_ref().map(|p| p.display().to_string())})
        );
        let _ = tx.send(path.into_iter().collect());
        return;
    }
    let mut types: Vec<Retained<UTType>> = spec
        .types
        .iter()
        .filter(|e| **e != "dat")
        .filter_map(|e| UTType::typeWithFilenameExtension(&NSString::from_str(e)))
        .collect();
    if spec.dirs {
        types.extend(UTType::typeWithIdentifier(&NSString::from_str(
            "public.folder",
        )));
    }
    present_picker(&format!("{kind:?}"), types, spec.multiple, tx);
}

/// public.folder only; the folder's scope stays open for the session (picked_path).
pub fn folder_picker(tx: std::sync::mpsc::Sender<Option<PathBuf>>) {
    let (inner, rx) = std::sync::mpsc::channel::<Vec<PathBuf>>();
    let types = objc2_uniform_type_identifiers::UTType::typeWithIdentifier(&NSString::from_str(
        "public.folder",
    ))
    .into_iter()
    .collect();
    present_picker("Folder", types, false, inner);
    let _ = std::thread::Builder::new()
        .name("folder picker".into())
        .spawn(move || {
            let _ = tx.send(rx.recv().ok().and_then(|v| v.into_iter().next()));
        });
}

fn present_picker(
    kind: &str,
    types: Vec<Retained<objc2_uniform_type_identifiers::UTType>>,
    multiple: bool,
    tx: std::sync::mpsc::Sender<Vec<PathBuf>>,
) {
    let Some(mtm) = MainThreadMarker::new() else {
        let _ = tx.send(Vec::new());
        return;
    };
    let array = objc2_foundation::NSArray::from_retained_slice(&types);
    let picker = objc2_ui_kit::UIDocumentPickerViewController::initForOpeningContentTypes_asCopy(
        mtm.alloc(),
        &array,
        false,
    );
    picker.setAllowsMultipleSelection(multiple);
    // SAFETY: +new on the delegate's class (no ivars), on the main thread
    let delegate: Retained<PickerDelegate> =
        unsafe { objc2::msg_send![PickerDelegate::class(), new] };
    picker.setDelegate(Some(objc2::runtime::ProtocolObject::from_ref(&*delegate)));
    let ids: Vec<String> = types.iter().map(|t| t.identifier().to_string()).collect();
    if let Some(answer) = super::dialog_proof() {
        println!(
            "{}",
            serde_json::json!({"event": "dialogProof", "dialog": kind, "picker": "UIDocumentPickerViewController", "types": ids, "multiple": picker.allowsMultipleSelection(), "shown": false, "answer": answer.iter().map(|p| p.display().to_string()).collect::<Vec<_>>()})
        );
        let _ = tx.send(answer);
        PICKER_VC.with(|p| *p.borrow_mut() = Some(picker));
        return;
    }
    PICKER.with(|p| *p.borrow_mut() = Some((delegate, tx)));
    let root = WINDOW.with(|w| w.borrow().as_ref().and_then(|w| w.rootViewController()));
    match root {
        Some(vc) => {
            vc.presentViewController_animated_completion(&picker, true, None);
            println!(
                "{}",
                serde_json::json!({"event": "documentPicker", "kind": kind, "types": ids, "multiple": multiple, "shown": true})
            );
        }
        None => {
            eprintln!("document picker: no view controller to present it from");
            answer(Vec::new());
        }
    }
    PICKER_VC.with(|p| *p.borrow_mut() = Some(picker));
}

/// Dismisses the picker on screen as a cancel.
pub fn dismiss_picker() {
    if let Some(p) = PICKER_VC.with(|p| p.borrow_mut().take()) {
        p.dismissViewControllerAnimated_completion(true, None);
        answer(Vec::new());
        println!(
            "{}",
            serde_json::json!({"event": "documentPicker", "dismissed": true})
        );
    }
}

/// task_vm_info up to phys_footprint (mach/task_info.h, TASK_VM_INFO_REV1_COUNT; packed by 4, which this layout keeps).
#[repr(C)]
#[derive(Default)]
struct TaskVmInfo {
    virtual_size: u64,
    region_count: i32,
    page_size: i32,
    /// resident_size .. compressed_lifetime
    rest: [u64; 16],
    phys_footprint: u64,
}

/// The process' phys_footprint in MB: what jetsam measures against the memory limit.
pub fn phys_footprint_mb() -> Option<f64> {
    extern "C" {
        static mach_task_self_: libc::mach_port_t;
    }
    const TASK_VM_INFO: libc::task_flavor_t = 22;
    let mut info = TaskVmInfo::default();
    let mut count = (std::mem::size_of::<TaskVmInfo>() / 4) as libc::mach_msg_type_number_t;
    // SAFETY: the task's own port; the out struct's size in natural_t units as the count
    let r = unsafe {
        libc::task_info(
            mach_task_self_,
            TASK_VM_INFO,
            (&mut info as *mut TaskVmInfo).cast(),
            &mut count,
        )
    };
    (r == 0).then(|| (info.phys_footprint as f64 / 1048576.0 * 10.0).round() / 10.0)
}

/// Posts UIKit's memory warning (winit turns it into MemoryWarning).
pub fn post_memory_warning() {
    let Some(mtm) = MainThreadMarker::new() else {
        return;
    };
    let app = UIApplication::sharedApplication(mtm);
    let obj: &objc2::runtime::AnyObject = &app;
    // SAFETY: UIKit's constant name, the application as its object, on the main thread
    unsafe {
        NSNotificationCenter::defaultCenter().postNotificationName_object(
            objc2_ui_kit::UIApplicationDidReceiveMemoryWarningNotification,
            Some(obj),
        )
    };
}

/// os_proc_available_memory() in MB: how much more the app may use before the system ends it (0 where no limit applies,
/// as on the simulators).
pub fn available_memory_mb() -> f64 {
    extern "C" {
        fn os_proc_available_memory() -> usize;
    }
    // SAFETY: a plain query of the process' limit
    let b = unsafe { os_proc_available_memory() };
    (b as f64 / 1048576.0 * 10.0).round() / 10.0
}

mod ct {
    use std::ffi::c_void;
    #[link(name = "CoreText", kind = "framework")]
    extern "C" {
        pub static kCTFontURLAttribute: *const c_void;
        pub fn CTFontCreateUIFontForLanguage(
            ui_type: u32,
            size: f64,
            language: *const c_void,
        ) -> *const c_void;
        pub fn CTFontCreateWithName(
            name: *const c_void,
            size: f64,
            matrix: *const c_void,
        ) -> *const c_void;
        pub fn CTFontCopyAttribute(font: *const c_void, attribute: *const c_void) -> *const c_void;
        pub fn CTFontCopyPostScriptName(font: *const c_void) -> *const c_void;
    }
    #[link(name = "CoreFoundation", kind = "framework")]
    extern "C" {
        pub fn CFStringCreateWithBytes(
            alloc: *const c_void,
            bytes: *const u8,
            len: isize,
            encoding: u32,
            external: u8,
        ) -> *const c_void;
        pub fn CFStringGetCString(s: *const c_void, buf: *mut u8, size: isize, encoding: u32)
            -> u8;
        pub fn CFURLGetFileSystemRepresentation(
            url: *const c_void,
            resolve: u8,
            buf: *mut u8,
            max: isize,
        ) -> u8;
        pub fn CFRelease(cf: *const c_void);
    }
    pub const UTF8: u32 = 0x0800_0100;
    /// CTFontUIFontType: kCTFontUIFontSystem, kCTFontUIFontEmphasizedSystem.
    pub const UI_SYSTEM: u32 = 2;
    pub const UI_EMPHASIZED: u32 = 3;
}

/// A CoreText font's file and PostScript name (released here).
fn font_file_of(font: *const std::ffi::c_void) -> Option<(PathBuf, String)> {
    if font.is_null() {
        return None;
    }
    // SAFETY: a CTFont created by the caller (released here); the copied attribute / name are released after their read
    unsafe {
        let url = ct::CTFontCopyAttribute(font, ct::kCTFontURLAttribute);
        let name = ct::CTFontCopyPostScriptName(font);
        let mut path = None;
        if !url.is_null() {
            let mut buf = vec![0u8; 4096];
            if ct::CFURLGetFileSystemRepresentation(url, 1, buf.as_mut_ptr(), buf.len() as isize)
                != 0
            {
                let n = buf.iter().position(|&b| b == 0).unwrap_or(0);
                path = Some(PathBuf::from(
                    String::from_utf8_lossy(&buf[..n]).into_owned(),
                ));
            }
            ct::CFRelease(url);
        }
        let mut ps = String::new();
        if !name.is_null() {
            let mut buf = vec![0u8; 512];
            if ct::CFStringGetCString(name, buf.as_mut_ptr(), buf.len() as isize, ct::UTF8) != 0 {
                let n = buf.iter().position(|&b| b == 0).unwrap_or(0);
                ps = String::from_utf8_lossy(&buf[..n]).into_owned();
            }
            ct::CFRelease(name);
        }
        ct::CFRelease(font);
        path.map(|p| (p, ps))
    }
}

/// The system UI font's file and PostScript name (CoreText's kCTFontUIFontSystem; `bold`: the emphasized one).
pub fn system_font_file(bold: bool) -> Option<(PathBuf, String)> {
    // SAFETY: a new CTFont (no language: the user's), released by font_file_of
    font_file_of(unsafe {
        ct::CTFontCreateUIFontForLanguage(
            if bold {
                ct::UI_EMPHASIZED
            } else {
                ct::UI_SYSTEM
            },
            13.0,
            std::ptr::null(),
        )
    })
}

/// A font by its PostScript name: its file, None when CoreText gave another font instead (it never fails: a missing name
/// falls back to a default face).
pub fn named_font_file(ps_name: &str) -> Option<PathBuf> {
    // SAFETY: a CFString made from the UTF-8 bytes (released after the font is made), a new CTFont released by
    // font_file_of
    let font = unsafe {
        let s = ct::CFStringCreateWithBytes(
            std::ptr::null(),
            ps_name.as_ptr(),
            ps_name.len() as isize,
            ct::UTF8,
            0,
        );
        if s.is_null() {
            return None;
        }
        let f = ct::CTFontCreateWithName(s, 13.0, std::ptr::null());
        ct::CFRelease(s);
        f
    };
    font_file_of(font)
        .filter(|(_, got)| got == ps_name)
        .map(|(p, _)| p)
}

/// The face of a font file whose PostScript name (the name table's id 6) is `ps_name`: 0 for a single font, the
/// collection's index in a .ttc (iOS keeps PingFang, Hiragino and SF's faces in collections).
pub fn face_index(bytes: &[u8], ps_name: &str) -> Option<u32> {
    let be16 = |o: usize| {
        bytes
            .get(o..o + 2)
            .map(|b| u16::from_be_bytes([b[0], b[1]]) as usize)
    };
    let be32 = |o: usize| {
        bytes
            .get(o..o + 4)
            .map(|b| u32::from_be_bytes([b[0], b[1], b[2], b[3]]) as usize)
    };
    let faces: Vec<usize> = if bytes.get(0..4) == Some(b"ttcf") {
        (0..be32(8)?).filter_map(|i| be32(12 + 4 * i)).collect()
    } else {
        vec![0]
    };
    for (index, &at) in faces.iter().enumerate() {
        let tables = be16(at + 4)?;
        let Some(name) = (0..tables)
            .map(|t| at + 12 + 16 * t)
            .find(|&r| bytes.get(r..r + 4) == Some(b"name"))
            .and_then(|r| be32(r + 8))
        else {
            continue;
        };
        let (count, strings) = (be16(name + 2)?, name + be16(name + 4)?);
        for k in 0..count {
            let rec = name + 6 + 12 * k;
            let (platform, id, len, off) =
                (be16(rec)?, be16(rec + 6)?, be16(rec + 8)?, be16(rec + 10)?);
            if id != 6 {
                continue;
            }
            let Some(raw) = bytes.get(strings + off..strings + off + len) else {
                continue;
            };
            let text = if platform == 3 || platform == 0 {
                String::from_utf16_lossy(
                    &raw.chunks_exact(2)
                        .map(|c| u16::from_be_bytes([c[0], c[1]]))
                        .collect::<Vec<_>>(),
                )
            } else {
                raw.iter().map(|&c| c as char).collect()
            };
            if text == ps_name {
                return Some(index as u32);
            }
        }
    }
    None
}

/// Whether face `index` has outlines egui draws (`glyf`, `CFF ` or `CFF2`): iOS 26's PingFang has only Apple's `hvgl`
/// outlines, which egui (picking fallbacks by character map alone) draws as nothing.
pub fn has_outlines(bytes: &[u8], index: u32) -> bool {
    let be16 = |o: usize| {
        bytes
            .get(o..o + 2)
            .map(|b| u16::from_be_bytes([b[0], b[1]]) as usize)
    };
    let be32 = |o: usize| {
        bytes
            .get(o..o + 4)
            .map(|b| u32::from_be_bytes([b[0], b[1], b[2], b[3]]) as usize)
    };
    let at = if bytes.get(0..4) == Some(b"ttcf") {
        match be32(8) {
            Some(n) if (index as usize) < n => be32(12 + 4 * index as usize),
            _ => None,
        }
    } else {
        Some(0)
    };
    let Some((at, tables)) = at.and_then(|a| Some((a, be16(a + 4)?))) else {
        return false;
    };
    (0..tables).any(|t| {
        matches!(
            bytes.get(at + 12 + 16 * t..at + 16 + 16 * t),
            Some(b"glyf" | b"CFF " | b"CFF2")
        )
    })
}
