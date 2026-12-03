//! The OS's media controls (extras.js MediaSession): the buttons as the page's action handlers, the display (title,
//! artist, album, the cover from the bytes the bar shows), the playback status and the timeline with the song's rate,
//! sent when they change and every second while playing. Windows: the window's SystemMediaTransportControls (events
//! come on the system's threads, queued for the frame loop); Apple: MPRemoteCommandCenter and MPNowPlayingInfoCenter
//! (handlers on the main thread's run loop); Linux: an MPRIS player on the session bus (media_linux.rs).

use std::sync::mpsc::{channel, Receiver};

/// extras.js MediaSession's action handlers.
#[derive(Clone, Copy, Debug, PartialEq)]
#[cfg_attr(not(any(windows, target_vendor = "apple")), allow(dead_code))]
pub enum Command {
    /// play and pause both toggle, as on the page
    TogglePlay,
    /// seekforward (1) / seekbackward (-1)
    Step(i32),
    Next,
    Previous,
    /// seekto (seconds)
    SeekTo(f64),
}

/// What the controls show (MediaMetadata + the position state).
#[derive(Clone, Debug, Default, PartialEq)]
pub struct State {
    pub title: String,
    pub artist: String,
    pub album: String,
    pub cover: Option<std::sync::Arc<Vec<u8>>>,
    pub time: f64,
    pub duration: f64,
    pub playing: bool,
    pub speed: f64,
}

#[cfg(target_vendor = "apple")]
use mac as sys;
#[cfg(target_os = "linux")]
use mpris as sys;
#[cfg(windows)]
use win as sys;

#[cfg(windows)]
type Backend = windows::Media::SystemMediaTransportControls;
#[cfg(target_vendor = "apple")]
type Backend = mac::Mac;
#[cfg(target_os = "linux")]
type Backend = mpris::Mpris;

#[cfg(target_os = "linux")]
#[path = "media_linux.rs"]
mod mpris;

#[cfg_attr(
    not(any(windows, target_vendor = "apple", target_os = "linux")),
    allow(dead_code)
)]
pub struct Media {
    rx: Receiver<Command>,
    #[cfg(any(windows, target_vendor = "apple", target_os = "linux"))]
    sys: Option<Backend>,
    meta_key: Option<String>,
    status: Option<bool>,
    timeline_at: Option<std::time::Instant>,
    timeline_key: (i64, i64, bool),
    pub available: bool,
}

impl Media {
    /// `available` is false when the system has no controls or `enabled` is false.
    pub fn new(window: &winit::window::Window, enabled: bool) -> Media {
        let (tx, rx) = channel();
        #[cfg(any(windows, target_vendor = "apple", target_os = "linux"))]
        {
            let sys = if enabled {
                sys::open(window, tx)
                    .map_err(|e| eprintln!("media controls: {e}"))
                    .ok()
            } else {
                None
            };
            let available = sys.is_some();
            Media {
                rx,
                sys,
                meta_key: None,
                status: None,
                timeline_at: None,
                timeline_key: (0, 0, false),
                available,
            }
        }
        #[cfg(not(any(windows, target_vendor = "apple", target_os = "linux")))]
        {
            let _ = (window, tx, enabled);
            Media {
                rx,
                meta_key: None,
                status: None,
                timeline_at: None,
                timeline_key: (0, 0, false),
                available: false,
            }
        }
    }

    /// The buttons pressed since the last frame.
    pub fn commands(&self) -> Vec<Command> {
        self.rx.try_iter().collect()
    }

    /// What the system holds now (Apple: the now-playing info read back; Linux: the MPRIS bus name).
    pub fn readback(&self) -> Option<serde_json::Value> {
        #[cfg(target_vendor = "apple")]
        {
            self.sys.as_ref().map(mac::readback)
        }
        #[cfg(target_os = "linux")]
        {
            self.sys
                .as_ref()
                .map(|m| serde_json::json!({"bus": m.name}))
        }
        #[cfg(not(any(target_vendor = "apple", target_os = "linux")))]
        {
            None
        }
    }

    /// This frame's state (None: nothing loaded); sends only what changed and returns it.
    pub fn update(&mut self, state: Option<&State>) -> Option<serde_json::Value> {
        #[cfg(any(windows, target_vendor = "apple", target_os = "linux"))]
        {
            let b = self.sys.as_ref()?;
            let mut news = serde_json::Map::new();
            let Some(s) = state else {
                if self.meta_key.take().is_some() {
                    let _ = sys::clear(b);
                    news.insert("cleared".into(), true.into());
                }
                self.status = None;
                return (!news.is_empty()).then(|| news.into());
            };
            let key = format!(
                "{}\n{}\n{}\n{}",
                s.title,
                s.artist,
                s.album,
                s.cover
                    .as_ref()
                    .map_or(0, |c| std::sync::Arc::as_ptr(c) as usize)
            );
            if self.meta_key.as_deref() != Some(key.as_str()) {
                self.meta_key = Some(key);
                match sys::metadata(b, s) {
                    Ok(cover) => {
                        news.insert("title".into(), s.title.clone().into());
                        news.insert("artist".into(), s.artist.clone().into());
                        news.insert("album".into(), s.album.clone().into());
                        news.insert("cover".into(), cover.into());
                    }
                    Err(e) => eprintln!("media controls: {e}"),
                }
            }
            if self.status != Some(s.playing) {
                self.status = Some(s.playing);
                let _ = sys::status(b, s.playing, s.speed);
                news.insert("playing".into(), s.playing.into());
            }
            // the timeline: on a change of the duration or the state, a jump, and every second while playing
            let ticks = |t: f64| (t.max(0.0) * 1e7) as i64;
            let tk = (ticks(s.duration), ticks(s.time), s.playing);
            let due = self
                .timeline_at
                .is_none_or(|at| at.elapsed().as_secs_f64() >= 1.0);
            let jumped = (tk.1 - self.timeline_key.1).abs() > 20_000_000 && !s.playing;
            if s.duration > 0.0
                && (tk.0 != self.timeline_key.0
                    || tk.2 != self.timeline_key.2
                    || jumped
                    || (s.playing && due))
            {
                self.timeline_key = tk;
                self.timeline_at = Some(std::time::Instant::now());
                let _ = sys::timeline(b, s.time.clamp(0.0, s.duration), s.duration);
            }
            (!news.is_empty()).then(|| news.into())
        }
        #[cfg(not(any(windows, target_vendor = "apple", target_os = "linux")))]
        {
            let _ = state;
            None
        }
    }
}

/// The now-playing info is one dictionary, set again whole whenever a part changes (the system runs the clock on from
/// the elapsed time and the rate).
#[cfg(target_vendor = "apple")]
mod mac {
    use super::{Command, State};
    use block2::RcBlock;
    use objc2::rc::Retained;
    use objc2::runtime::AnyObject;
    use objc2::AllocAnyThread;
    #[cfg(target_os = "macos")]
    use objc2_app_kit::NSImage;
    use objc2_core_foundation::CGSize;
    use objc2_foundation::{NSData, NSMutableDictionary, NSNumber, NSObjectProtocol, NSString};
    use objc2_media_player::{
        MPChangePlaybackPositionCommandEvent, MPMediaItemArtwork, MPMediaItemPropertyAlbumTitle,
        MPMediaItemPropertyArtist, MPMediaItemPropertyArtwork, MPMediaItemPropertyPlaybackDuration,
        MPMediaItemPropertyTitle, MPNowPlayingInfoCenter,
        MPNowPlayingInfoPropertyElapsedPlaybackTime, MPNowPlayingInfoPropertyPlaybackRate,
        MPNowPlayingPlaybackState, MPRemoteCommand, MPRemoteCommandCenter, MPRemoteCommandEvent,
        MPRemoteCommandHandlerStatus,
    };

    /// playbackState is macOS / Mac Catalyst API (iOS takes the state from the info's rate): set only where the center
    /// answers it.
    fn set_state(center: &MPNowPlayingInfoCenter, state: MPNowPlayingPlaybackState) {
        if center.respondsToSelector(objc2::sel!(setPlaybackState:)) {
            // SAFETY: the info center on the main thread; the selector checked
            unsafe { center.setPlaybackState(state) };
        }
    }

    /// The artwork and its size; None: not an image the system reads. iOS takes a UIImage (objc2-media-player binds
    /// only the NSImage form, so it is sent by hand).
    #[cfg(target_os = "macos")]
    fn artwork(data: &NSData) -> Option<(Retained<MPMediaItemArtwork>, CGSize)> {
        let image = NSImage::initWithData(NSImage::alloc(), data)?;
        let size = image.size();
        let keep = image.clone();
        let handler = RcBlock::new(move |_size: CGSize| NonNull::from(&*keep));
        // SAFETY: the handler returns the image it keeps alive
        let a = unsafe {
            MPMediaItemArtwork::initWithBoundsSize_requestHandler(
                MPMediaItemArtwork::alloc(),
                size,
                &handler,
            )
        };
        Some((a, size))
    }

    #[cfg(target_os = "ios")]
    fn artwork(data: &NSData) -> Option<(Retained<MPMediaItemArtwork>, CGSize)> {
        let image = objc2_ui_kit::UIImage::imageWithData(data)?;
        // SAFETY: a property read on the main thread
        let size = unsafe { image.size() };
        let keep = image.clone();
        let handler = RcBlock::new(move |_size: CGSize| -> NonNull<objc2_ui_kit::UIImage> {
            NonNull::from(&*keep)
        });
        // SAFETY: -[MPMediaItemArtwork initWithBoundsSize:requestHandler:] (iOS 10+) with a block returning the UIImage it
        // keeps alive
        let a: Retained<MPMediaItemArtwork> = unsafe {
            objc2::msg_send![MPMediaItemArtwork::alloc(), initWithBoundsSize: size, requestHandler: &*handler]
        };
        Some((a, size))
    }
    use std::cell::RefCell;
    use std::ptr::NonNull;

    pub struct Mac {
        center: Retained<MPNowPlayingInfoCenter>,
        info: RefCell<Retained<NSMutableDictionary<NSString, AnyObject>>>,
        _targets: Vec<Retained<AnyObject>>,
    }

    pub fn open(
        _window: &winit::window::Window,
        tx: std::sync::mpsc::Sender<Command>,
    ) -> Result<Mac, String> {
        if objc2::MainThreadMarker::new().is_none() {
            return Err("not on the main thread".into());
        }
        // SAFETY: the shared command center and info center, used on the main thread; each handler block returns a
        // status and only queues a command
        unsafe {
            let cc = MPRemoteCommandCenter::sharedCommandCenter();
            let mut targets = Vec::new();
            let add =
                |cmd: &MPRemoteCommand, c: Command, targets: &mut Vec<Retained<AnyObject>>| {
                    cmd.setEnabled(true);
                    let tx = tx.clone();
                    let block = RcBlock::new(move |_e: NonNull<MPRemoteCommandEvent>| {
                        let _ = tx.send(c);
                        MPRemoteCommandHandlerStatus::Success
                    });
                    targets.push(cmd.addTargetWithHandler(&block));
                };
            // play and pause both toggle, as on the page
            add(
                &cc.togglePlayPauseCommand(),
                Command::TogglePlay,
                &mut targets,
            );
            add(&cc.playCommand(), Command::TogglePlay, &mut targets);
            add(&cc.pauseCommand(), Command::TogglePlay, &mut targets);
            add(&cc.nextTrackCommand(), Command::Next, &mut targets);
            add(&cc.previousTrackCommand(), Command::Previous, &mut targets);
            add(&cc.skipForwardCommand(), Command::Step(1), &mut targets);
            add(&cc.skipBackwardCommand(), Command::Step(-1), &mut targets);
            let seek = cc.changePlaybackPositionCommand();
            seek.setEnabled(true);
            let t = tx.clone();
            let block = RcBlock::new(move |e: NonNull<MPRemoteCommandEvent>| {
                let e = e.cast::<MPChangePlaybackPositionCommandEvent>();
                let _ = t.send(Command::SeekTo(e.as_ref().positionTime()));
                MPRemoteCommandHandlerStatus::Success
            });
            targets.push(seek.addTargetWithHandler(&block));
            let center = MPNowPlayingInfoCenter::defaultCenter();
            set_state(&center, MPNowPlayingPlaybackState::Stopped);
            Ok(Mac {
                center,
                info: RefCell::new(NSMutableDictionary::new()),
                _targets: targets,
            })
        }
    }

    fn set(m: &Mac, key: &NSString, value: Option<&AnyObject>) {
        let info = m.info.borrow();
        match value {
            Some(v) => {
                // SAFETY: an NSString key and an object value in the info dictionary
                unsafe { info.setObject_forKey(v, objc2::runtime::ProtocolObject::from_ref(key)) };
            }
            None => info.removeObjectForKey(key),
        }
    }

    fn publish(m: &Mac) {
        let info = m.info.borrow();
        // SAFETY: the info dictionary of NSString keys and the documented value kinds
        unsafe { m.center.setNowPlayingInfo(Some(&info)) };
    }

    fn num(v: f64) -> Retained<NSNumber> {
        NSNumber::new_f64(v)
    }

    /// Returns the cover's state for the log (NSImage decodes JPEG / PNG / GIF).
    pub fn metadata(m: &Mac, s: &State) -> Result<String, String> {
        // SAFETY: MediaPlayer's constant keys
        let (title, artist, album, art) = unsafe {
            (
                MPMediaItemPropertyTitle,
                MPMediaItemPropertyArtist,
                MPMediaItemPropertyAlbumTitle,
                MPMediaItemPropertyArtwork,
            )
        };
        set(m, title, Some(&NSString::from_str(&s.title)));
        set(m, artist, Some(&NSString::from_str(&s.artist)));
        set(m, album, Some(&NSString::from_str(&s.album)));
        let mut cover = "none".to_owned();
        let mut artwork = None;
        if let Some(bytes) = s.cover.as_ref().filter(|b| !b.is_empty()) {
            let data = NSData::with_bytes(bytes);
            match self::artwork(&data) {
                Some((a, size)) => {
                    cover = format!("set {}x{}", size.width, size.height);
                    artwork = Some(a);
                }
                None => cover = "error: not an image the system reads".into(),
            }
        }
        set(m, art, artwork.as_deref().map(|a| a.as_ref()));
        publish(m);
        Ok(cover)
    }

    pub fn clear(m: &Mac) -> Result<(), String> {
        m.info.borrow().removeAllObjects();
        // SAFETY: the info center on the main thread
        unsafe { m.center.setNowPlayingInfo(None) };
        set_state(&m.center, MPNowPlayingPlaybackState::Stopped);
        Ok(())
    }

    pub fn status(m: &Mac, playing: bool, speed: f64) -> Result<(), String> {
        set_state(
            &m.center,
            if playing {
                MPNowPlayingPlaybackState::Playing
            } else {
                MPNowPlayingPlaybackState::Paused
            },
        );
        // SAFETY: the rate key is MediaPlayer's constant
        unsafe {
            set(
                m,
                MPNowPlayingInfoPropertyPlaybackRate,
                Some(&num(if playing { speed.max(0.0) } else { 0.0 })),
            );
        }
        publish(m);
        Ok(())
    }

    pub fn timeline(m: &Mac, t: f64, duration: f64) -> Result<(), String> {
        // SAFETY: MediaPlayer's constant keys
        unsafe {
            set(m, MPMediaItemPropertyPlaybackDuration, Some(&num(duration)));
            set(
                m,
                MPNowPlayingInfoPropertyElapsedPlaybackTime,
                Some(&num(t)),
            );
        }
        publish(m);
        Ok(())
    }

    /// The now-playing info and state as the system holds them.
    pub fn readback(m: &Mac) -> serde_json::Value {
        // SAFETY: the info center's own dictionary, read on the main thread; its values' kinds checked by downcasts
        unsafe {
            let state = if m.center.respondsToSelector(objc2::sel!(playbackState)) {
                m.center.playbackState()
            } else {
                MPNowPlayingPlaybackState::Unknown
            };
            let info = m.center.nowPlayingInfo();
            let text = |k: &NSString| {
                info.as_ref()
                    .and_then(|d| d.objectForKey(k))
                    .and_then(|o| o.downcast_ref::<NSString>().map(|s| s.to_string()))
            };
            let number = |k: &NSString| {
                info.as_ref()
                    .and_then(|d| d.objectForKey(k))
                    .and_then(|o| o.downcast_ref::<NSNumber>().map(|n| n.doubleValue()))
            };
            let artwork = info.as_ref().and_then(|d| d.objectForKey(MPMediaItemPropertyArtwork)).and_then(|o| o.downcast::<MPMediaItemArtwork>().ok()).map(|a| {
                let b = a.bounds();
                #[cfg(target_os = "macos")]
                let image = a.imageWithSize(b.size).map(|i| i.size());
                // iOS: -[MPMediaItemArtwork imageWithSize:] answers a UIImage
                #[cfg(target_os = "ios")]
                let image: Option<CGSize> = {
                    let i: Option<Retained<objc2_ui_kit::UIImage>> = objc2::msg_send![&*a, imageWithSize: b.size];
                    i.map(|i| i.size())
                };
                serde_json::json!({"bounds": [b.size.width, b.size.height], "image": image.map(|s| [s.width, s.height])})
            });
            serde_json::json!({
                "state": match state { MPNowPlayingPlaybackState::Playing => "playing", MPNowPlayingPlaybackState::Paused => "paused", MPNowPlayingPlaybackState::Stopped => "stopped", _ => "other" },
                "title": text(MPMediaItemPropertyTitle), "artist": text(MPMediaItemPropertyArtist), "album": text(MPMediaItemPropertyAlbumTitle),
                "duration": number(MPMediaItemPropertyPlaybackDuration), "elapsed": number(MPNowPlayingInfoPropertyElapsedPlaybackTime), "rate": number(MPNowPlayingInfoPropertyPlaybackRate),
                "artwork": artwork,
            })
        }
    }
}

#[cfg(windows)]
mod win {
    use super::{Command, State};
    use windows::core::HSTRING;
    use windows::Foundation::{TimeSpan, TypedEventHandler};
    use windows::Media::{
        MediaPlaybackStatus, MediaPlaybackType, PlaybackPositionChangeRequestedEventArgs,
        SystemMediaTransportControls, SystemMediaTransportControlsButton,
        SystemMediaTransportControlsButtonPressedEventArgs,
        SystemMediaTransportControlsTimelineProperties,
    };
    use windows::Storage::Streams::{IRandomAccessStream, RandomAccessStreamReference};
    use windows::Win32::Foundation::HWND;
    use windows::Win32::System::WinRT::ISystemMediaTransportControlsInterop;

    pub fn open(
        window: &winit::window::Window,
        tx: std::sync::mpsc::Sender<Command>,
    ) -> Result<SystemMediaTransportControls, String> {
        use winit::raw_window_handle::{HasWindowHandle, RawWindowHandle};
        let hwnd = match window.window_handle().map_err(|e| e.to_string())?.as_raw() {
            RawWindowHandle::Win32(h) => HWND(h.hwnd.get() as *mut core::ffi::c_void),
            _ => return Err("not a Win32 window".into()),
        };
        let interop = windows::core::factory::<
            SystemMediaTransportControls,
            ISystemMediaTransportControlsInterop,
        >()
        .map_err(|e| e.to_string())?;
        // SAFETY: the window's handle, alive while the app runs; the interface the interop gives back is the type's
        let smtc: SystemMediaTransportControls =
            unsafe { interop.GetForWindow(hwnd) }.map_err(|e| e.to_string())?;
        (|| -> windows::core::Result<()> {
            smtc.SetIsEnabled(true)?;
            smtc.SetIsPlayEnabled(true)?;
            smtc.SetIsPauseEnabled(true)?;
            smtc.SetIsNextEnabled(true)?;
            smtc.SetIsPreviousEnabled(true)?;
            smtc.SetIsFastForwardEnabled(true)?;
            smtc.SetIsRewindEnabled(true)?;
            smtc.SetPlaybackStatus(MediaPlaybackStatus::Closed)?;
            let t = tx.clone();
            smtc.ButtonPressed(&TypedEventHandler::<
                SystemMediaTransportControls,
                SystemMediaTransportControlsButtonPressedEventArgs,
            >::new(move |_, args| {
                if let Some(a) = args.as_ref() {
                    let c = match a.Button()? {
                        SystemMediaTransportControlsButton::Play
                        | SystemMediaTransportControlsButton::Pause => Some(Command::TogglePlay),
                        SystemMediaTransportControlsButton::Next => Some(Command::Next),
                        SystemMediaTransportControlsButton::Previous => Some(Command::Previous),
                        SystemMediaTransportControlsButton::FastForward => Some(Command::Step(1)),
                        SystemMediaTransportControlsButton::Rewind => Some(Command::Step(-1)),
                        _ => None,
                    };
                    if let Some(c) = c {
                        let _ = t.send(c);
                    }
                }
                Ok(())
            }))?;
            smtc.PlaybackPositionChangeRequested(&TypedEventHandler::<
                SystemMediaTransportControls,
                PlaybackPositionChangeRequestedEventArgs,
            >::new(move |_, args| {
                if let Some(a) = args.as_ref() {
                    let _ = tx.send(Command::SeekTo(
                        a.RequestedPlaybackPosition()?.Duration as f64 / 1e7,
                    ));
                }
                Ok(())
            }))?;
            Ok(())
        })()
        .map_err(|e| e.to_string())?;
        Ok(smtc)
    }

    /// Returns the cover's state for the log: "none", "set" or the error.
    pub fn metadata(smtc: &SystemMediaTransportControls, s: &State) -> Result<String, String> {
        let du = smtc.DisplayUpdater().map_err(|e| e.to_string())?;
        let mut cover = "none".to_owned();
        (|| -> windows::core::Result<()> {
            du.ClearAll()?;
            du.SetType(MediaPlaybackType::Music)?;
            let m = du.MusicProperties()?;
            m.SetTitle(&HSTRING::from(s.title.as_str()))?;
            m.SetArtist(&HSTRING::from(s.artist.as_str()))?;
            m.SetAlbumTitle(&HSTRING::from(s.album.as_str()))?;
            if let Some(bytes) = s.cover.as_ref().filter(|b| !b.is_empty()) {
                cover = match thumbnail(bytes) {
                    Ok(r) => {
                        du.SetThumbnail(&r)?;
                        "set".into()
                    }
                    Err(e) => format!("error: {e}"),
                };
            }
            du.Update()?;
            Ok(())
        })()
        .map_err(|e| e.to_string())?;
        Ok(cover)
    }

    /// A COM memory stream seen as a WinRT stream: no async call, no file.
    fn thumbnail(bytes: &[u8]) -> windows::core::Result<RandomAccessStreamReference> {
        use windows::Win32::System::WinRT::{CreateRandomAccessStreamOverStream, BSOS_DEFAULT};
        // SAFETY: the bytes are copied into the new stream; the stream object is reference-counted by its wrappers
        let mem = unsafe { windows::Win32::UI::Shell::SHCreateMemStream(Some(bytes)) }
            .ok_or_else(|| windows::core::Error::from(windows::Win32::Foundation::E_OUTOFMEMORY))?;
        // SAFETY: as above
        let stream: IRandomAccessStream =
            unsafe { CreateRandomAccessStreamOverStream(&mem, BSOS_DEFAULT) }?;
        RandomAccessStreamReference::CreateFromStream(&stream)
    }

    pub fn clear(smtc: &SystemMediaTransportControls) -> windows::core::Result<()> {
        smtc.DisplayUpdater()?.ClearAll()?;
        smtc.SetPlaybackStatus(MediaPlaybackStatus::Closed)
    }

    pub fn status(
        smtc: &SystemMediaTransportControls,
        playing: bool,
        speed: f64,
    ) -> windows::core::Result<()> {
        smtc.SetPlaybackStatus(if playing {
            MediaPlaybackStatus::Playing
        } else {
            MediaPlaybackStatus::Paused
        })?;
        if speed > 0.0 {
            smtc.SetPlaybackRate(speed)?;
        }
        Ok(())
    }

    pub fn timeline(
        smtc: &SystemMediaTransportControls,
        t: f64,
        duration: f64,
    ) -> windows::core::Result<()> {
        let span = |s: f64| TimeSpan {
            Duration: (s * 1e7) as i64,
        };
        let tl = SystemMediaTransportControlsTimelineProperties::new()?;
        tl.SetStartTime(span(0.0))?;
        tl.SetEndTime(span(duration))?;
        tl.SetMinSeekTime(span(0.0))?;
        tl.SetMaxSeekTime(span(duration))?;
        tl.SetPosition(span(t))?;
        smtc.UpdateTimelineProperties(&tl)
    }
}
