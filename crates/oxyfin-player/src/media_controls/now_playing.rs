//! Now Playing and the remote commands, on macOS.

use std::ptr::NonNull;
use std::sync::Arc;
use std::time::Duration;

use block2::RcBlock;
use objc2::rc::Retained;
use objc2::runtime::AnyObject;
use objc2::{AllocAnyThread, MainThreadMarker};
use objc2_app_kit::NSImage;
use objc2_foundation::{NSArray, NSData, NSMutableDictionary, NSNumber, NSSize, NSString};
use objc2_media_player::{
    MPChangePlaybackPositionCommandEvent, MPMediaItemArtwork, MPMediaItemPropertyAlbumTitle,
    MPMediaItemPropertyArtist, MPMediaItemPropertyArtwork, MPMediaItemPropertyPlaybackDuration,
    MPMediaItemPropertyTitle, MPNowPlayingInfoCenter, MPNowPlayingInfoMediaType,
    MPNowPlayingInfoPropertyDefaultPlaybackRate, MPNowPlayingInfoPropertyElapsedPlaybackTime,
    MPNowPlayingInfoPropertyMediaType, MPNowPlayingInfoPropertyPlaybackRate,
    MPNowPlayingPlaybackState, MPRemoteCommand, MPRemoteCommandCenter, MPRemoteCommandEvent,
    MPRemoteCommandHandlerStatus, MPSkipIntervalCommandEvent,
};
use raw_window_handle::WindowHandle;

use super::{
    Callback, Commands, MediaCommand, MediaControlsError, NowPlaying, PlaybackStatus, same_artwork,
};

/// How a remote command turns into a [`MediaCommand`].
#[derive(Clone, Copy)]
enum Kind {
    Fixed(MediaCommand),
    SkipForward,
    SkipBackward,
    Position,
}

/// A remote command with its handler.
struct Target {
    command: Retained<MPRemoteCommand>,
    target: Retained<AnyObject>,
    enabled: fn(&Commands) -> bool,
}

pub(super) struct Controls {
    targets: Vec<Target>,
    artwork: Option<Arc<[u8]>>,
    image: Option<Retained<MPMediaItemArtwork>>,
}

impl Controls {
    pub(super) fn new(
        _window: WindowHandle<'_>,
        skip: Duration,
        on_command: Callback,
    ) -> Result<Self, MediaControlsError> {
        if MainThreadMarker::new().is_none() {
            return Err(MediaControlsError(
                "Now Playing must be set up on the main thread".to_owned(),
            ));
        }
        let interval = NSNumber::numberWithDouble(skip.as_secs_f64());
        let intervals = NSArray::from_slice(&[&*interval]);
        // SAFETY: the shared command center lives as long as the process, and the
        // preferred intervals are an array of numbers, as the framework expects.
        let commands = unsafe {
            let center = MPRemoteCommandCenter::sharedCommandCenter();
            let forward = center.skipForwardCommand();
            forward.setPreferredIntervals(&intervals);
            let backward = center.skipBackwardCommand();
            backward.setPreferredIntervals(&intervals);
            let can_play: fn(&Commands) -> bool = |c| c.play;
            let can_pause: fn(&Commands) -> bool = |c| c.pause;
            let can_toggle: fn(&Commands) -> bool = |c| c.play || c.pause;
            let can_next: fn(&Commands) -> bool = |c| c.next;
            let can_previous: fn(&Commands) -> bool = |c| c.previous;
            let can_seek: fn(&Commands) -> bool = |c| c.seek;
            [
                (
                    center.playCommand(),
                    Kind::Fixed(MediaCommand::Play),
                    can_play,
                ),
                (
                    center.pauseCommand(),
                    Kind::Fixed(MediaCommand::Pause),
                    can_pause,
                ),
                (
                    center.togglePlayPauseCommand(),
                    Kind::Fixed(MediaCommand::Toggle),
                    can_toggle,
                ),
                (
                    center.stopCommand(),
                    Kind::Fixed(MediaCommand::Stop),
                    can_toggle,
                ),
                (
                    center.nextTrackCommand(),
                    Kind::Fixed(MediaCommand::Next),
                    can_next,
                ),
                (
                    center.previousTrackCommand(),
                    Kind::Fixed(MediaCommand::Previous),
                    can_previous,
                ),
                (Retained::into_super(forward), Kind::SkipForward, can_seek),
                (Retained::into_super(backward), Kind::SkipBackward, can_seek),
                (
                    Retained::into_super(center.changePlaybackPositionCommand()),
                    Kind::Position,
                    can_seek,
                ),
            ]
        };
        let targets = commands
            .into_iter()
            .map(|(command, kind, enabled)| add_target(command, kind, enabled, &on_command))
            .collect();
        Ok(Self {
            targets,
            artwork: None,
            image: None,
        })
    }

    pub(super) fn publish(&mut self, now: Option<&NowPlaying>) -> Result<(), MediaControlsError> {
        let commands = now.map(|now| now.commands).unwrap_or_default();
        for target in &self.targets {
            // SAFETY: enabling a command of the shared command center has no precondition.
            unsafe { target.command.setEnabled((target.enabled)(&commands)) };
        }
        // SAFETY: the default center lives as long as the process.
        let center = unsafe { MPNowPlayingInfoCenter::defaultCenter() };
        let Some(now) = now else {
            self.artwork = None;
            self.image = None;
            // SAFETY: clearing the information and stopping are valid at any time.
            unsafe {
                center.setNowPlayingInfo(None);
                center.setPlaybackState(MPNowPlayingPlaybackState::Stopped);
            }
            return Ok(());
        };
        if !same_artwork(&self.artwork, &now.artwork) {
            self.image = now.artwork.as_deref().and_then(artwork);
            self.artwork = now.artwork.clone();
        }
        let info = NSMutableDictionary::<NSString, AnyObject>::new();
        let number = NSNumber::numberWithDouble;
        let rate = match now.status {
            PlaybackStatus::Playing => now.rate,
            PlaybackStatus::Paused => 0.0,
        };
        // SAFETY: the keys are constant strings of the framework, each given a
        // value of the type its documentation names.
        unsafe {
            info.insert(MPMediaItemPropertyTitle, &*NSString::from_str(&now.title));
            if let Some(subtitle) = &now.subtitle {
                info.insert(MPMediaItemPropertyArtist, &*NSString::from_str(subtitle));
            }
            if let Some(album) = &now.album {
                info.insert(MPMediaItemPropertyAlbumTitle, &*NSString::from_str(album));
            }
            if let Some(duration) = now.duration {
                info.insert(
                    MPMediaItemPropertyPlaybackDuration,
                    &*number(duration.as_secs_f64()),
                );
            }
            info.insert(
                MPNowPlayingInfoPropertyElapsedPlaybackTime,
                &*number(now.position.as_secs_f64()),
            );
            info.insert(MPNowPlayingInfoPropertyPlaybackRate, &*number(rate));
            info.insert(MPNowPlayingInfoPropertyDefaultPlaybackRate, &*number(1.0));
            info.insert(
                MPNowPlayingInfoPropertyMediaType,
                &*NSNumber::numberWithUnsignedInteger(MPNowPlayingInfoMediaType::Video.0),
            );
            if let Some(image) = &self.image {
                info.insert(MPMediaItemPropertyArtwork, &**image);
            }
            center.setNowPlayingInfo(Some(&info));
            center.setPlaybackState(match now.status {
                PlaybackStatus::Playing => MPNowPlayingPlaybackState::Playing,
                PlaybackStatus::Paused => MPNowPlayingPlaybackState::Paused,
            });
        }
        Ok(())
    }
}

impl Drop for Controls {
    fn drop(&mut self) {
        for target in &self.targets {
            // SAFETY: `target.target` was returned by `addTargetWithHandler` on this command.
            unsafe {
                target.command.removeTarget(Some(&target.target));
                target.command.setEnabled(false);
            }
        }
        // SAFETY: the default center lives as long as the process.
        unsafe { MPNowPlayingInfoCenter::defaultCenter().setNowPlayingInfo(None) };
    }
}

/// Adds the handler of `command`, which sends its [`MediaCommand`] to `on_command`.
fn add_target(
    command: Retained<MPRemoteCommand>,
    kind: Kind,
    enabled: fn(&Commands) -> bool,
    on_command: &Callback,
) -> Target {
    let on_command = Arc::clone(on_command);
    let handler = RcBlock::new(
        move |event: NonNull<MPRemoteCommandEvent>| -> MPRemoteCommandHandlerStatus {
            match media_command(kind, event) {
                Some(command) => {
                    on_command(command);
                    MPRemoteCommandHandlerStatus::Success
                }
                None => MPRemoteCommandHandlerStatus::CommandFailed,
            }
        },
    );
    // SAFETY: the handler has the signature the framework calls, and the command
    // copies the block, so dropping ours afterwards is fine.
    let target = unsafe {
        command.setEnabled(false);
        command.addTargetWithHandler(&handler)
    };
    Target {
        command,
        target,
        enabled,
    }
}

/// The [`MediaCommand`] of a remote command event.
fn media_command(kind: Kind, event: NonNull<MPRemoteCommandEvent>) -> Option<MediaCommand> {
    let seconds = |seconds: f64| Duration::try_from_secs_f64(seconds).ok();
    match kind {
        Kind::Fixed(command) => Some(command),
        Kind::SkipForward | Kind::SkipBackward => {
            // SAFETY: skip commands send skip interval events, valid during the handler.
            let interval = unsafe {
                event
                    .cast::<MPSkipIntervalCommandEvent>()
                    .as_ref()
                    .interval()
            };
            let interval = seconds(interval)?;
            Some(match kind {
                Kind::SkipForward => MediaCommand::SkipForward(interval),
                _ => MediaCommand::SkipBackward(interval),
            })
        }
        Kind::Position => {
            // SAFETY: the position command sends change position events, valid during the handler.
            let position = unsafe {
                event
                    .cast::<MPChangePlaybackPositionCommandEvent>()
                    .as_ref()
                    .positionTime()
            };
            Some(MediaCommand::SetPosition(seconds(position)?))
        }
    }
}

/// The artwork of the encoded image `bytes`, or `None` when it does not decode.
fn artwork(bytes: &[u8]) -> Option<Retained<MPMediaItemArtwork>> {
    let image = NSImage::initWithData(NSImage::alloc(), &NSData::with_bytes(bytes))?;
    let size = image.size();
    let handler = RcBlock::new(move |_: NSSize| -> NonNull<NSImage> { NonNull::from(&*image) });
    // SAFETY: the handler returns the image the block owns, which lives as long as
    // the block the artwork keeps.
    Some(unsafe {
        MPMediaItemArtwork::initWithBoundsSize_requestHandler(
            MPMediaItemArtwork::alloc(),
            size,
            &handler,
        )
    })
}
