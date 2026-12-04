use std::sync::mpsc::Sender;

use windows::core::HSTRING;
use windows::Foundation::{TimeSpan, TypedEventHandler};
use windows::Media::{
    MediaPlaybackStatus, MediaPlaybackType, PlaybackPositionChangeRequestedEventArgs,
    SystemMediaTransportControls, SystemMediaTransportControlsButton,
    SystemMediaTransportControlsButtonPressedEventArgs,
    SystemMediaTransportControlsTimelineProperties,
};
use windows::Storage::Streams::{IRandomAccessStream, RandomAccessStreamReference};
use windows::Win32::Foundation::{E_OUTOFMEMORY, HWND};
use windows::Win32::System::WinRT::{
    CreateRandomAccessStreamOverStream, ISystemMediaTransportControlsInterop, BSOS_DEFAULT,
};
use windows::Win32::UI::Shell::SHCreateMemStream;
use winit::raw_window_handle::{HasWindowHandle, RawWindowHandle};

use crate::platform::media_controls::{Command, State};

const TICKS_PER_SECOND: f64 = 1e7;

pub(crate) struct MediaControls {
    transport: SystemMediaTransportControls,
}

impl MediaControls {
    pub(crate) fn open(
        window: &winit::window::Window,
        commands: Sender<Command>,
    ) -> Result<MediaControls, String> {
        let hwnd = match window.window_handle().map_err(|e| e.to_string())?.as_raw() {
            RawWindowHandle::Win32(handle) => HWND(handle.hwnd.get() as *mut core::ffi::c_void),
            _ => return Err("not a Win32 window".into()),
        };
        let interop = windows::core::factory::<
            SystemMediaTransportControls,
            ISystemMediaTransportControlsInterop,
        >()
        .map_err(|e| e.to_string())?;
        // SAFETY: the window's handle, alive while the app runs; the interface the interop gives back is the type's
        let transport: SystemMediaTransportControls =
            unsafe { interop.GetForWindow(hwnd) }.map_err(|e| e.to_string())?;
        enable(&transport, commands).map_err(|e| e.to_string())?;
        Ok(MediaControls { transport })
    }

    /// Returns the cover's state for the log: "none", "set" or the error.
    pub(crate) fn show(&self, state: &State) -> Result<String, String> {
        let updater = self.transport.DisplayUpdater().map_err(|e| e.to_string())?;
        let mut cover = "none".to_owned();
        (|| -> windows::core::Result<()> {
            updater.ClearAll()?;
            updater.SetType(MediaPlaybackType::Music)?;
            let music = updater.MusicProperties()?;
            music.SetTitle(&HSTRING::from(state.title.as_str()))?;
            music.SetArtist(&HSTRING::from(state.artist.as_str()))?;
            music.SetAlbumTitle(&HSTRING::from(state.album.as_str()))?;
            if let Some(bytes) = state.cover.as_ref().filter(|b| !b.is_empty()) {
                cover = match thumbnail(bytes) {
                    Ok(reference) => {
                        updater.SetThumbnail(&reference)?;
                        "set".into()
                    }
                    Err(e) => format!("error: {e}"),
                };
            }
            updater.Update()?;
            Ok(())
        })()
        .map_err(|e| e.to_string())?;
        Ok(cover)
    }

    pub(crate) fn clear(&self) {
        let _ = (|| -> windows::core::Result<()> {
            self.transport.DisplayUpdater()?.ClearAll()?;
            self.transport
                .SetPlaybackStatus(MediaPlaybackStatus::Closed)
        })();
    }

    pub(crate) fn set_playing(&self, playing: bool, speed: f64) {
        let _ = (|| -> windows::core::Result<()> {
            self.transport.SetPlaybackStatus(if playing {
                MediaPlaybackStatus::Playing
            } else {
                MediaPlaybackStatus::Paused
            })?;
            if speed > 0.0 {
                self.transport.SetPlaybackRate(speed)?;
            }
            Ok(())
        })();
    }

    pub(crate) fn set_timeline(&self, time: f64, duration: f64) {
        let span = |seconds: f64| TimeSpan {
            Duration: (seconds * TICKS_PER_SECOND) as i64,
        };
        let _ = (|| -> windows::core::Result<()> {
            let timeline = SystemMediaTransportControlsTimelineProperties::new()?;
            timeline.SetStartTime(span(0.0))?;
            timeline.SetEndTime(span(duration))?;
            timeline.SetMinSeekTime(span(0.0))?;
            timeline.SetMaxSeekTime(span(duration))?;
            timeline.SetPosition(span(time))?;
            self.transport.UpdateTimelineProperties(&timeline)
        })();
    }

    pub(crate) fn readback(&self) -> Option<serde_json::Value> {
        None
    }
}

fn enable(
    transport: &SystemMediaTransportControls,
    commands: Sender<Command>,
) -> windows::core::Result<()> {
    transport.SetIsEnabled(true)?;
    transport.SetIsPlayEnabled(true)?;
    transport.SetIsPauseEnabled(true)?;
    transport.SetIsNextEnabled(true)?;
    transport.SetIsPreviousEnabled(true)?;
    transport.SetIsFastForwardEnabled(true)?;
    transport.SetIsRewindEnabled(true)?;
    transport.SetPlaybackStatus(MediaPlaybackStatus::Closed)?;
    let buttons = commands.clone();
    transport.ButtonPressed(&TypedEventHandler::<
        SystemMediaTransportControls,
        SystemMediaTransportControlsButtonPressedEventArgs,
    >::new(move |_, args| {
        if let Some(args) = args.as_ref() {
            let command = match args.Button()? {
                SystemMediaTransportControlsButton::Play
                | SystemMediaTransportControlsButton::Pause => Some(Command::TogglePlay),
                SystemMediaTransportControlsButton::Next => Some(Command::Next),
                SystemMediaTransportControlsButton::Previous => Some(Command::Previous),
                SystemMediaTransportControlsButton::FastForward => Some(Command::Step(1)),
                SystemMediaTransportControlsButton::Rewind => Some(Command::Step(-1)),
                _ => None,
            };
            if let Some(command) = command {
                let _ = buttons.send(command);
            }
        }
        Ok(())
    }))?;
    transport.PlaybackPositionChangeRequested(&TypedEventHandler::<
        SystemMediaTransportControls,
        PlaybackPositionChangeRequestedEventArgs,
    >::new(move |_, args| {
        if let Some(args) = args.as_ref() {
            let _ = commands.send(Command::SeekTo(
                args.RequestedPlaybackPosition()?.Duration as f64 / TICKS_PER_SECOND,
            ));
        }
        Ok(())
    }))?;
    Ok(())
}

/// A COM memory stream seen as a WinRT stream: no async call, no file.
fn thumbnail(bytes: &[u8]) -> windows::core::Result<RandomAccessStreamReference> {
    // SAFETY: the bytes are copied into the new stream; the stream object is reference-counted by its wrappers
    let memory = unsafe { SHCreateMemStream(Some(bytes)) }
        .ok_or_else(|| windows::core::Error::from(E_OUTOFMEMORY))?;
    // SAFETY: as above
    let stream: IRandomAccessStream =
        unsafe { CreateRandomAccessStreamOverStream(&memory, BSOS_DEFAULT) }?;
    RandomAccessStreamReference::CreateFromStream(&stream)
}
