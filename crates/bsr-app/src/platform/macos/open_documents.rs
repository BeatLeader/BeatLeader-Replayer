use std::path::PathBuf;
use std::ptr::NonNull;

use block2::RcBlock;
use objc2::rc::Retained;
use objc2::{define_class, msg_send, sel, ClassType};
use objc2_app_kit::NSApplicationWillFinishLaunchingNotification;
use objc2_foundation::{
    NSAppleEventDescriptor, NSAppleEventManager, NSNotification, NSNotificationCenter, NSObject,
};

use crate::platform::apple::{push_files, push_link};

/// keyDirectObject ('----'): the event's files, or the link's text.
const DIRECT_OBJECT: u32 = 0x2d2d_2d2d;
/// kCoreEventClass / kAEOpenDocuments ('aevt' / 'odoc').
const CORE_EVENT_CLASS: u32 = 0x6165_7674;
const OPEN_DOCUMENTS: u32 = 0x6f64_6f63;
/// kInternetEventClass / kAEGetURL ('GURL' / 'GURL').
const INTERNET_EVENT_CLASS: u32 = 0x4755_524c;
const GET_URL: u32 = 0x4755_524c;

define_class!(
    // NSAppleEventManager calls the handlers on the main thread
    #[unsafe(super(NSObject))]
    #[name = "BsrOpenDocumentsHandler"]
    struct Handler;

    impl Handler {
        #[unsafe(method(handleOpen:withReply:))]
        fn handle_open(&self, event: &NSAppleEventDescriptor, _reply: &NSAppleEventDescriptor) {
            // SAFETY: the event's direct object (a list of file URLs, or one), read as the selector documents
            let list: Option<Retained<NSAppleEventDescriptor>> =
                unsafe { msg_send![event, paramDescriptorForKeyword: DIRECT_OBJECT] };
            let mut paths = Vec::new();
            if let Some(list) = list {
                let count = list.numberOfItems();
                let items: Vec<Retained<NSAppleEventDescriptor>> = if count > 0 {
                    (1..=count).filter_map(|i| list.descriptorAtIndex(i)).collect()
                } else {
                    vec![list]
                };
                for item in items {
                    if let Some(path) = item.fileURLValue().and_then(|u| u.path()) {
                        paths.push(PathBuf::from(path.to_string()));
                    }
                }
            }
            println!(
                "{}",
                serde_json::json!({"event": "openDocuments", "files": paths.iter().map(|p| p.display().to_string()).collect::<Vec<_>>()})
            );
            push_files(paths);
        }

        #[unsafe(method(handleGetURL:withReply:))]
        fn handle_get_url(&self, event: &NSAppleEventDescriptor, _reply: &NSAppleEventDescriptor) {
            // SAFETY: the event's direct object, a text descriptor, read as the selector documents
            let text: Option<Retained<NSAppleEventDescriptor>> =
                unsafe { msg_send![event, paramDescriptorForKeyword: DIRECT_OBJECT] };
            let link = text.and_then(|d| d.stringValue()).map(|s| s.to_string());
            println!(
                "{}",
                serde_json::json!({"event": "getUrl", "link": link.as_deref().map(crate::integration::requests::link_for_log)})
            );
            if let Some(link) = link {
                push_link(link);
            }
        }
    }
);

/// At the will-finish-launching notification: after NSApplication installs its own handler (which shows "cannot open
/// files in this format" for winit's delegate, lacking application:openURLs:) and before the launch's own
/// open-documents event.
pub(super) fn install() {
    let block = RcBlock::new(|_notification: NonNull<NSNotification>| {
        // SAFETY: a new handler object (kept for the process: the manager does not retain it); the selectors take
        // (event, reply) descriptors; the classes and IDs are four-character codes
        unsafe {
            let handler: Retained<Handler> = msg_send![Handler::class(), new];
            let manager = NSAppleEventManager::sharedAppleEventManager();
            let _: () = msg_send![&*manager, setEventHandler: &*handler, andSelector: sel!(handleOpen:withReply:), forEventClass: CORE_EVENT_CLASS, andEventID: OPEN_DOCUMENTS];
            let _: () = msg_send![&*manager, setEventHandler: &*handler, andSelector: sel!(handleGetURL:withReply:), forEventClass: INTERNET_EVENT_CLASS, andEventID: GET_URL];
            std::mem::forget(handler);
        }
        println!(
            "{}",
            serde_json::json!({"event": "openDocumentsHandler", "installed": true, "getUrl": true})
        );
    });
    // SAFETY: AppKit's constant notification name; the observer (kept for the process) runs the block on the posting
    // (main) thread
    unsafe {
        let observer = NSNotificationCenter::defaultCenter()
            .addObserverForName_object_queue_usingBlock(
                Some(NSApplicationWillFinishLaunchingNotification),
                None,
                None,
                &block,
            );
        std::mem::forget(observer);
    }
}
