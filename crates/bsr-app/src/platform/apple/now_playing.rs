use std::cell::RefCell;
use std::ptr::NonNull;
use std::sync::mpsc::Sender;

use block2::RcBlock;
use objc2::rc::Retained;
use objc2::runtime::{AnyObject, ProtocolObject};
use objc2::AllocAnyThread;
use objc2_core_foundation::CGSize;
use objc2_foundation::{NSData, NSMutableDictionary, NSNumber, NSObjectProtocol, NSString};
use objc2_media_player::{
    MPChangePlaybackPositionCommandEvent, MPMediaItemArtwork, MPMediaItemPropertyAlbumTitle,
    MPMediaItemPropertyArtist, MPMediaItemPropertyArtwork, MPMediaItemPropertyPlaybackDuration,
    MPMediaItemPropertyTitle, MPNowPlayingInfoCenter, MPNowPlayingInfoPropertyElapsedPlaybackTime,
    MPNowPlayingInfoPropertyPlaybackRate, MPNowPlayingPlaybackState, MPRemoteCommand,
    MPRemoteCommandCenter, MPRemoteCommandEvent, MPRemoteCommandHandlerStatus,
};

use crate::platform::media_controls::{Command, State};

/// The now-playing info is one dictionary, set again whole whenever a part changes (the system runs the clock on from
/// the elapsed time and the rate).
pub(crate) struct MediaControls {
    center: Retained<MPNowPlayingInfoCenter>,
    info: RefCell<Retained<NSMutableDictionary<NSString, AnyObject>>>,
    _targets: Vec<Retained<AnyObject>>,
}

/// playbackState is macOS / Mac Catalyst API (iOS takes the state from the info's rate).
fn set_state(center: &MPNowPlayingInfoCenter, state: MPNowPlayingPlaybackState) {
    if center.respondsToSelector(objc2::sel!(setPlaybackState:)) {
        // SAFETY: the info center on the main thread; the selector checked
        unsafe { center.setPlaybackState(state) };
    }
}

#[cfg(target_os = "macos")]
fn artwork(data: &NSData) -> Option<(Retained<MPMediaItemArtwork>, CGSize)> {
    use objc2_app_kit::NSImage;
    let image = NSImage::initWithData(NSImage::alloc(), data)?;
    let size = image.size();
    let keep = image.clone();
    let handler = RcBlock::new(move |_size: CGSize| NonNull::from(&*keep));
    // SAFETY: the handler returns the image it keeps alive
    let artwork = unsafe {
        MPMediaItemArtwork::initWithBoundsSize_requestHandler(
            MPMediaItemArtwork::alloc(),
            size,
            &handler,
        )
    };
    Some((artwork, size))
}

/// objc2-media-player binds only the NSImage form, so the UIImage one is sent by hand.
#[cfg(target_os = "ios")]
fn artwork(data: &NSData) -> Option<(Retained<MPMediaItemArtwork>, CGSize)> {
    use objc2_ui_kit::UIImage;
    let image = UIImage::imageWithData(data)?;
    // SAFETY: a property read on the main thread
    let size = unsafe { image.size() };
    let keep = image.clone();
    let handler = RcBlock::new(move |_size: CGSize| -> NonNull<UIImage> { NonNull::from(&*keep) });
    // SAFETY: -[MPMediaItemArtwork initWithBoundsSize:requestHandler:] (iOS 10+) with a block returning the UIImage it
    // keeps alive
    let artwork: Retained<MPMediaItemArtwork> = unsafe {
        objc2::msg_send![MPMediaItemArtwork::alloc(), initWithBoundsSize: size, requestHandler: &*handler]
    };
    Some((artwork, size))
}

#[cfg(target_os = "macos")]
fn artwork_image_size(artwork: &MPMediaItemArtwork, bounds: CGSize) -> Option<CGSize> {
    // SAFETY: the artwork's own image request, on the main thread
    unsafe { artwork.imageWithSize(bounds) }.map(|image| image.size())
}

/// -[MPMediaItemArtwork imageWithSize:] answers a UIImage on iOS.
#[cfg(target_os = "ios")]
fn artwork_image_size(artwork: &MPMediaItemArtwork, bounds: CGSize) -> Option<CGSize> {
    // SAFETY: the artwork's own image request, on the main thread; the result is a UIImage
    unsafe {
        let image: Option<Retained<objc2_ui_kit::UIImage>> =
            objc2::msg_send![artwork, imageWithSize: bounds];
        image.map(|image| image.size())
    }
}

fn number(value: f64) -> Retained<NSNumber> {
    NSNumber::new_f64(value)
}

impl MediaControls {
    pub(crate) fn open(
        _window: &winit::window::Window,
        commands: Sender<Command>,
    ) -> Result<MediaControls, String> {
        if objc2::MainThreadMarker::new().is_none() {
            return Err("not on the main thread".into());
        }
        // SAFETY: the shared command center and info center, used on the main thread; each handler block returns a
        // status and only queues a command
        unsafe {
            let command_center = MPRemoteCommandCenter::sharedCommandCenter();
            let mut targets = Vec::new();
            let add = |remote: &MPRemoteCommand,
                       command: Command,
                       targets: &mut Vec<Retained<AnyObject>>| {
                remote.setEnabled(true);
                let commands = commands.clone();
                let block = RcBlock::new(move |_event: NonNull<MPRemoteCommandEvent>| {
                    let _ = commands.send(command);
                    MPRemoteCommandHandlerStatus::Success
                });
                targets.push(remote.addTargetWithHandler(&block));
            };
            add(
                &command_center.togglePlayPauseCommand(),
                Command::TogglePlay,
                &mut targets,
            );
            add(
                &command_center.playCommand(),
                Command::TogglePlay,
                &mut targets,
            );
            add(
                &command_center.pauseCommand(),
                Command::TogglePlay,
                &mut targets,
            );
            add(
                &command_center.nextTrackCommand(),
                Command::Next,
                &mut targets,
            );
            add(
                &command_center.previousTrackCommand(),
                Command::Previous,
                &mut targets,
            );
            add(
                &command_center.skipForwardCommand(),
                Command::Step(1),
                &mut targets,
            );
            add(
                &command_center.skipBackwardCommand(),
                Command::Step(-1),
                &mut targets,
            );
            let seek = command_center.changePlaybackPositionCommand();
            seek.setEnabled(true);
            let seeks = commands.clone();
            let block = RcBlock::new(move |event: NonNull<MPRemoteCommandEvent>| {
                let event = event.cast::<MPChangePlaybackPositionCommandEvent>();
                let _ = seeks.send(Command::SeekTo(event.as_ref().positionTime()));
                MPRemoteCommandHandlerStatus::Success
            });
            targets.push(seek.addTargetWithHandler(&block));
            let center = MPNowPlayingInfoCenter::defaultCenter();
            set_state(&center, MPNowPlayingPlaybackState::Stopped);
            Ok(MediaControls {
                center,
                info: RefCell::new(NSMutableDictionary::new()),
                _targets: targets,
            })
        }
    }

    fn set(&self, key: &NSString, value: Option<&AnyObject>) {
        let info = self.info.borrow();
        match value {
            Some(value) => {
                // SAFETY: an NSString key and an object value in the info dictionary
                unsafe { info.setObject_forKey(value, ProtocolObject::from_ref(key)) };
            }
            None => info.removeObjectForKey(key),
        }
    }

    fn publish(&self) {
        let info = self.info.borrow();
        // SAFETY: the info dictionary of NSString keys and the documented value kinds
        unsafe { self.center.setNowPlayingInfo(Some(&info)) };
    }

    /// Returns the cover's state for the log.
    pub(crate) fn show(&self, state: &State) -> Result<String, String> {
        // SAFETY: MediaPlayer's constant keys
        let (title, artist, album, artwork_key) = unsafe {
            (
                MPMediaItemPropertyTitle,
                MPMediaItemPropertyArtist,
                MPMediaItemPropertyAlbumTitle,
                MPMediaItemPropertyArtwork,
            )
        };
        self.set(title, Some(&NSString::from_str(&state.title)));
        self.set(artist, Some(&NSString::from_str(&state.artist)));
        self.set(album, Some(&NSString::from_str(&state.album)));
        let mut cover = "none".to_owned();
        let mut shown_artwork = None;
        if let Some(bytes) = state.cover.as_ref().filter(|b| !b.is_empty()) {
            let data = NSData::with_bytes(bytes);
            match artwork(&data) {
                Some((artwork, size)) => {
                    cover = format!("set {}x{}", size.width, size.height);
                    shown_artwork = Some(artwork);
                }
                None => cover = "error: not an image the system reads".into(),
            }
        }
        self.set(artwork_key, shown_artwork.as_deref().map(|a| a.as_ref()));
        self.publish();
        Ok(cover)
    }

    pub(crate) fn clear(&self) {
        self.info.borrow().removeAllObjects();
        // SAFETY: the info center on the main thread
        unsafe { self.center.setNowPlayingInfo(None) };
        set_state(&self.center, MPNowPlayingPlaybackState::Stopped);
    }

    pub(crate) fn set_playing(&self, playing: bool, speed: f64) {
        set_state(
            &self.center,
            if playing {
                MPNowPlayingPlaybackState::Playing
            } else {
                MPNowPlayingPlaybackState::Paused
            },
        );
        // SAFETY: the rate key is MediaPlayer's constant
        let rate_key = unsafe { MPNowPlayingInfoPropertyPlaybackRate };
        self.set(
            rate_key,
            Some(&number(if playing { speed.max(0.0) } else { 0.0 })),
        );
        self.publish();
    }

    pub(crate) fn set_timeline(&self, time: f64, duration: f64) {
        // SAFETY: MediaPlayer's constant keys
        let (duration_key, elapsed_key) = unsafe {
            (
                MPMediaItemPropertyPlaybackDuration,
                MPNowPlayingInfoPropertyElapsedPlaybackTime,
            )
        };
        self.set(duration_key, Some(&number(duration)));
        self.set(elapsed_key, Some(&number(time)));
        self.publish();
    }

    pub(crate) fn readback(&self) -> Option<serde_json::Value> {
        // SAFETY: the info center's own dictionary, read on the main thread; its values' kinds checked by downcasts
        unsafe {
            let state = if self.center.respondsToSelector(objc2::sel!(playbackState)) {
                self.center.playbackState()
            } else {
                MPNowPlayingPlaybackState::Unknown
            };
            let info = self.center.nowPlayingInfo();
            let text = |key: &NSString| {
                info.as_ref()
                    .and_then(|d| d.objectForKey(key))
                    .and_then(|o| o.downcast_ref::<NSString>().map(|s| s.to_string()))
            };
            let number = |key: &NSString| {
                info.as_ref()
                    .and_then(|d| d.objectForKey(key))
                    .and_then(|o| o.downcast_ref::<NSNumber>().map(|n| n.doubleValue()))
            };
            let artwork = info
                .as_ref()
                .and_then(|d| d.objectForKey(MPMediaItemPropertyArtwork))
                .and_then(|o| o.downcast::<MPMediaItemArtwork>().ok())
                .map(|artwork| {
                    let bounds = artwork.bounds();
                    let image = artwork_image_size(&artwork, bounds.size);
                    serde_json::json!({"bounds": [bounds.size.width, bounds.size.height], "image": image.map(|s| [s.width, s.height])})
                });
            let state = match state {
                MPNowPlayingPlaybackState::Playing => "playing",
                MPNowPlayingPlaybackState::Paused => "paused",
                MPNowPlayingPlaybackState::Stopped => "stopped",
                _ => "other",
            };
            Some(serde_json::json!({
                "state": state,
                "title": text(MPMediaItemPropertyTitle), "artist": text(MPMediaItemPropertyArtist), "album": text(MPMediaItemPropertyAlbumTitle),
                "duration": number(MPMediaItemPropertyPlaybackDuration), "elapsed": number(MPNowPlayingInfoPropertyElapsedPlaybackTime), "rate": number(MPNowPlayingInfoPropertyPlaybackRate),
                "artwork": artwork,
            }))
        }
    }
}
