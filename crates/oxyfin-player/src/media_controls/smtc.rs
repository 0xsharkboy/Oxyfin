//! The system media transport controls of the app window, on Windows.

use std::sync::Arc;
use std::time::Duration;

use raw_window_handle::{RawWindowHandle, WindowHandle};
use windows::Foundation::{TimeSpan, TypedEventHandler};
use windows::Media::{
    MediaPlaybackStatus, MediaPlaybackType, PlaybackPositionChangeRequestedEventArgs,
    SystemMediaTransportControls, SystemMediaTransportControlsButton,
    SystemMediaTransportControlsButtonPressedEventArgs,
    SystemMediaTransportControlsTimelineProperties,
};
use windows::Storage::Streams::{
    DataWriter, InMemoryRandomAccessStream, RandomAccessStreamReference,
};
use windows::Win32::Foundation::HWND;
use windows::Win32::System::WinRT::ISystemMediaTransportControlsInterop;
use windows::core::{HSTRING, Ref, factory};

use super::{Callback, MediaCommand, MediaControlsError, NowPlaying, PlaybackStatus, same_artwork};

impl From<windows::core::Error> for MediaControlsError {
    fn from(error: windows::core::Error) -> Self {
        Self(error.to_string())
    }
}

pub(super) struct Controls {
    controls: SystemMediaTransportControls,
    buttons: i64,
    position: i64,
    artwork: Option<Arc<[u8]>>,
}

impl Controls {
    pub(super) fn new(
        window: WindowHandle<'_>,
        skip: Duration,
        on_command: Callback,
    ) -> Result<Self, MediaControlsError> {
        let RawWindowHandle::Win32(handle) = window.as_raw() else {
            return Err(MediaControlsError(
                "the window is not a Win32 window".to_owned(),
            ));
        };
        let interop =
            factory::<SystemMediaTransportControls, ISystemMediaTransportControlsInterop>()?;
        let hwnd = HWND(handle.hwnd.get() as *mut core::ffi::c_void);
        // SAFETY: the handle comes from a borrowed `WindowHandle`, so it names a live
        // top-level window of this process for the whole call.
        let controls: SystemMediaTransportControls = unsafe { interop.GetForWindow(hwnd) }?;
        controls.SetIsEnabled(false)?;
        let sender = Arc::clone(&on_command);
        let buttons = controls.ButtonPressed(&TypedEventHandler::new(
            move |_, args: Ref<'_, SystemMediaTransportControlsButtonPressedEventArgs>| {
                if let Some(command) = button_command(args.ok()?.Button()?, skip) {
                    sender(command);
                }
                Ok(())
            },
        ))?;
        let position = controls.PlaybackPositionChangeRequested(&TypedEventHandler::new(
            move |_, args: Ref<'_, PlaybackPositionChangeRequestedEventArgs>| {
                let position = Duration::from(args.ok()?.RequestedPlaybackPosition()?);
                on_command(MediaCommand::SetPosition(position));
                Ok(())
            },
        ))?;
        Ok(Self {
            controls,
            buttons,
            position,
            artwork: None,
        })
    }

    pub(super) fn publish(&mut self, now: Option<&NowPlaying>) -> Result<(), MediaControlsError> {
        let controls = &self.controls;
        let Some(now) = now else {
            self.artwork = None;
            controls.DisplayUpdater()?.ClearAll()?;
            controls.SetPlaybackStatus(MediaPlaybackStatus::Closed)?;
            controls.SetIsEnabled(false)?;
            return Ok(());
        };
        let commands = now.commands;
        controls.SetIsEnabled(true)?;
        controls.SetIsPlayEnabled(commands.play)?;
        controls.SetIsPauseEnabled(commands.pause)?;
        controls.SetIsStopEnabled(commands.play || commands.pause)?;
        controls.SetIsNextEnabled(commands.next)?;
        controls.SetIsPreviousEnabled(commands.previous)?;
        controls.SetIsFastForwardEnabled(commands.seek)?;
        controls.SetIsRewindEnabled(commands.seek)?;
        controls.SetPlaybackStatus(match now.status {
            PlaybackStatus::Playing => MediaPlaybackStatus::Playing,
            PlaybackStatus::Paused => MediaPlaybackStatus::Paused,
        })?;
        controls.SetPlaybackRate(now.rate)?;

        let updater = controls.DisplayUpdater()?;
        let new_artwork = !same_artwork(&self.artwork, &now.artwork);
        if new_artwork {
            updater.ClearAll()?;
        }
        updater.SetType(MediaPlaybackType::Video)?;
        let video = updater.VideoProperties()?;
        video.SetTitle(&HSTRING::from(now.title.as_str()))?;
        video.SetSubtitle(&HSTRING::from(now.subtitle.as_deref().unwrap_or_default()))?;
        if new_artwork {
            if let Some(bytes) = &now.artwork {
                updater.SetThumbnail(&thumbnail(bytes)?)?;
            }
            self.artwork = now.artwork.clone();
        }
        updater.Update()?;

        let timeline = SystemMediaTransportControlsTimelineProperties::new()?;
        let end = now.duration.unwrap_or_default();
        timeline.SetStartTime(TimeSpan::default())?;
        timeline.SetEndTime(TimeSpan::from(end))?;
        timeline.SetMinSeekTime(TimeSpan::default())?;
        timeline.SetMaxSeekTime(TimeSpan::from(if commands.seek {
            end
        } else {
            Duration::ZERO
        }))?;
        timeline.SetPosition(TimeSpan::from(now.position.min(end)))?;
        controls.UpdateTimelineProperties(&timeline)?;
        Ok(())
    }
}

impl Drop for Controls {
    fn drop(&mut self) {
        let _ = self.controls.RemoveButtonPressed(self.buttons);
        let _ = self
            .controls
            .RemovePlaybackPositionChangeRequested(self.position);
        let _ = self.controls.SetIsEnabled(false);
    }
}

/// The command of a pressed button, `skip` being the step of fast forward and rewind.
fn button_command(
    button: SystemMediaTransportControlsButton,
    skip: Duration,
) -> Option<MediaCommand> {
    match button {
        SystemMediaTransportControlsButton::Play => Some(MediaCommand::Play),
        SystemMediaTransportControlsButton::Pause => Some(MediaCommand::Pause),
        SystemMediaTransportControlsButton::Stop => Some(MediaCommand::Stop),
        SystemMediaTransportControlsButton::Next => Some(MediaCommand::Next),
        SystemMediaTransportControlsButton::Previous => Some(MediaCommand::Previous),
        SystemMediaTransportControlsButton::FastForward => Some(MediaCommand::SkipForward(skip)),
        SystemMediaTransportControlsButton::Rewind => Some(MediaCommand::SkipBackward(skip)),
        _ => None,
    }
}

/// A thumbnail holding the encoded image `bytes`.
fn thumbnail(bytes: &[u8]) -> windows::core::Result<RandomAccessStreamReference> {
    let stream = InMemoryRandomAccessStream::new()?;
    let writer = DataWriter::CreateDataWriter(&stream)?;
    writer.WriteBytes(bytes)?;
    // An in-memory store completes at once, so waiting here does not block the window.
    writer.StoreAsync()?.join()?;
    writer.DetachStream()?;
    stream.Seek(0)?;
    RandomAccessStreamReference::CreateFromStream(&stream)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn buttons_map_to_commands() {
        let skip = Duration::from_secs(10);
        let command = |button| button_command(button, skip);
        assert_eq!(
            command(SystemMediaTransportControlsButton::Play),
            Some(MediaCommand::Play)
        );
        assert_eq!(
            command(SystemMediaTransportControlsButton::Pause),
            Some(MediaCommand::Pause)
        );
        assert_eq!(
            command(SystemMediaTransportControlsButton::Next),
            Some(MediaCommand::Next)
        );
        assert_eq!(
            command(SystemMediaTransportControlsButton::Previous),
            Some(MediaCommand::Previous)
        );
        assert_eq!(
            command(SystemMediaTransportControlsButton::FastForward),
            Some(MediaCommand::SkipForward(skip))
        );
        assert_eq!(
            command(SystemMediaTransportControlsButton::Rewind),
            Some(MediaCommand::SkipBackward(skip))
        );
        assert_eq!(command(SystemMediaTransportControlsButton::Record), None);
    }

    #[test]
    fn a_thumbnail_is_made_from_bytes() {
        assert!(thumbnail(&[0x89, b'P', b'N', b'G']).is_ok());
    }
}
