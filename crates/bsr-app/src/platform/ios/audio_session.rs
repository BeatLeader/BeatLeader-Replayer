use std::ptr::NonNull;
use std::sync::{Mutex, Once};

use block2::RcBlock;
use objc2_avf_audio::{
    AVAudioSession, AVAudioSessionCategoryPlayback, AVAudioSessionInterruptionNotification,
    AVAudioSessionInterruptionTypeKey, AVAudioSessionRouteChangeNotification,
    AVAudioSessionRouteChangeReasonKey,
};
use objc2_foundation::{NSNotification, NSNotificationCenter, NSNumber, NSString};

use crate::platform::AudioPauseReason;

/// AVAudioSessionRouteChangeReasonOldDeviceUnavailable: headphones out, a Bluetooth device gone. iOS's rule for media
/// apps is to pause then.
const ROUTE_CHANGE_OLD_DEVICE_UNAVAILABLE: usize = 2;
/// AVAudioSessionInterruptionTypeBegan; the end resumes nothing: the user presses play.
const INTERRUPTION_BEGAN: usize = 1;

static PAUSE_REQUEST: Mutex<Option<AudioPauseReason>> = Mutex::new(None);

pub(crate) fn take_audio_pause_request() -> Option<AudioPauseReason> {
    PAUSE_REQUEST.lock().ok().and_then(|mut p| p.take())
}

fn request_pause(reason: AudioPauseReason) {
    if let Ok(mut request) = PAUSE_REQUEST.lock() {
        *request = Some(reason);
    }
}

/// cpal's iOS host sets neither the category nor the activation: the playback category plays with the silent switch on,
/// and Now Playing needs it.
pub(crate) fn prepare_audio_output() {
    static WATCHED: Once = Once::new();
    // SAFETY: the shared session; the category is AVFAudio's constant
    let (category, active) = unsafe {
        let session = AVAudioSession::sharedInstance();
        let category = match AVAudioSessionCategoryPlayback {
            Some(playback) => session
                .setCategory_error(playback)
                .map_err(|e| e.localizedDescription().to_string()),
            None => Err("no playback category".into()),
        };
        (
            category,
            session
                .setActive_error(true)
                .map_err(|e| e.localizedDescription().to_string()),
        )
    };
    println!(
        "{}",
        serde_json::json!({"event": "audioSession", "category": category.err().unwrap_or_else(|| "playback".into()), "active": active.err().map_or(serde_json::Value::Bool(true), serde_json::Value::from)})
    );
    WATCHED.call_once(watch_session);
}

fn user_info_number(
    notification: NonNull<NSNotification>,
    key: Option<&'static NSString>,
) -> Option<usize> {
    // SAFETY: the posted notification, alive through the block; a dictionary read
    let info = unsafe { notification.as_ref() }.userInfo()?;
    let value = info.objectForKey(key?)?;
    value
        .downcast_ref::<NSNumber>()
        .map(|n| n.unsignedIntegerValue())
}

fn watch_session() {
    let center = NSNotificationCenter::defaultCenter();
    let route = RcBlock::new(|notification: NonNull<NSNotification>| {
        // SAFETY: AVFAudio's constant key
        let reason = user_info_number(notification, unsafe { AVAudioSessionRouteChangeReasonKey });
        println!(
            "{}",
            serde_json::json!({"event": "audioRoute", "reason": reason})
        );
        if reason == Some(ROUTE_CHANGE_OLD_DEVICE_UNAVAILABLE) {
            request_pause(AudioPauseReason::HeadphonesRemoved);
        }
    });
    let interruption = RcBlock::new(|notification: NonNull<NSNotification>| {
        // SAFETY: AVFAudio's constant key
        let kind = user_info_number(notification, unsafe { AVAudioSessionInterruptionTypeKey });
        println!(
            "{}",
            serde_json::json!({"event": "audioInterruption", "type": kind})
        );
        if kind == Some(INTERRUPTION_BEGAN) {
            request_pause(AudioPauseReason::Interruption);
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
}
