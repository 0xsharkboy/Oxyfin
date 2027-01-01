//! Keeps the screen and the computer awake, on Windows and macOS.

/// The system refused to keep the screen awake.
#[derive(Debug, thiserror::Error)]
#[error("{0}")]
pub struct KeepAwakeError(String);

/// Keeps the screen awake until it is dropped, from any thread.
pub struct KeepAwake {
    _held: platform::Held,
}

impl KeepAwake {
    /// Keeps the screen awake, telling the system `reason`.
    pub fn start(reason: &str) -> Result<Self, KeepAwakeError> {
        Ok(Self {
            _held: platform::Held::new(reason)?,
        })
    }
}

#[cfg(target_os = "macos")]
mod platform {
    use core_foundation::base::TCFType;
    use core_foundation::string::{CFString, CFStringRef};

    use super::KeepAwakeError;

    const LEVEL_ON: u32 = 255;

    #[link(name = "IOKit", kind = "framework")]
    unsafe extern "C" {
        fn IOPMAssertionCreateWithName(
            kind: CFStringRef,
            level: u32,
            name: CFStringRef,
            id: *mut u32,
        ) -> i32;
        fn IOPMAssertionRelease(id: u32) -> i32;
    }

    pub(super) struct Held(u32);

    impl Held {
        pub(super) fn new(reason: &str) -> Result<Self, KeepAwakeError> {
            let kind = CFString::from_static_string("PreventUserIdleDisplaySleep");
            let name = CFString::new(reason);
            let mut id = 0;
            // SAFETY: both strings and `id` outlive the call, which keeps none of the pointers.
            let result = unsafe {
                IOPMAssertionCreateWithName(
                    kind.as_concrete_TypeRef(),
                    LEVEL_ON,
                    name.as_concrete_TypeRef(),
                    &mut id,
                )
            };
            if result == 0 {
                Ok(Self(id))
            } else {
                Err(KeepAwakeError(format!("IOKit error {result:#x}")))
            }
        }
    }

    impl Drop for Held {
        fn drop(&mut self) {
            // SAFETY: the identifier comes from a successful creation and is released once.
            let result = unsafe { IOPMAssertionRelease(self.0) };
            if result != 0 {
                log::warn!("cannot let the screen sleep again: IOKit error {result:#x}");
            }
        }
    }
}

#[cfg(target_os = "windows")]
mod platform {
    use std::os::windows::io::{AsRawHandle, FromRawHandle, OwnedHandle};

    use windows::Win32::Foundation::HANDLE;
    use windows::Win32::System::Power::{
        PowerClearRequest, PowerCreateRequest, PowerRequestDisplayRequired,
        PowerRequestSystemRequired, PowerSetRequest,
    };
    use windows::Win32::System::SystemServices::POWER_REQUEST_CONTEXT_VERSION;
    use windows::Win32::System::Threading::{
        POWER_REQUEST_CONTEXT_SIMPLE_STRING, REASON_CONTEXT, REASON_CONTEXT_0,
    };
    use windows::core::{HSTRING, PWSTR};

    use super::KeepAwakeError;

    impl From<windows::core::Error> for KeepAwakeError {
        fn from(error: windows::core::Error) -> Self {
            Self(error.to_string())
        }
    }

    // A power request rather than SetThreadExecutionState, which is tied to the calling thread.
    pub(super) struct Held(OwnedHandle);

    impl Held {
        pub(super) fn new(reason: &str) -> Result<Self, KeepAwakeError> {
            let reason = HSTRING::from(reason);
            let context = REASON_CONTEXT {
                Version: POWER_REQUEST_CONTEXT_VERSION,
                Flags: POWER_REQUEST_CONTEXT_SIMPLE_STRING,
                Reason: REASON_CONTEXT_0 {
                    SimpleReasonString: PWSTR(reason.as_ptr().cast_mut()),
                },
            };
            // SAFETY: the context and its string outlive the call, which copies them.
            let request = unsafe { PowerCreateRequest(&context) }?;
            // SAFETY: the handle was just created and nothing else owns it.
            let held = Self(unsafe { OwnedHandle::from_raw_handle(request.0) });
            for kind in [PowerRequestDisplayRequired, PowerRequestSystemRequired] {
                // SAFETY: `held` keeps the handle open.
                unsafe { PowerSetRequest(held.handle(), kind) }?;
            }
            Ok(held)
        }

        fn handle(&self) -> HANDLE {
            HANDLE(self.0.as_raw_handle())
        }
    }

    impl Drop for Held {
        fn drop(&mut self) {
            for kind in [PowerRequestDisplayRequired, PowerRequestSystemRequired] {
                // SAFETY: the handle closes only after this. Clearing a kind never set just fails.
                let _ = unsafe { PowerClearRequest(self.handle(), kind) };
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_screen_can_be_kept_awake_from_any_thread() {
        let held = KeepAwake::start("Oxyfin test").unwrap();
        std::thread::spawn(move || drop(held)).join().unwrap();
    }

    #[cfg(target_os = "macos")]
    #[test]
    fn the_system_lists_the_assertion_until_it_is_dropped() {
        let reason = format!("Oxyfin test {}", std::process::id());
        let listed = || {
            let output = std::process::Command::new("pmset")
                .args(["-g", "assertions"])
                .output()
                .unwrap();
            String::from_utf8_lossy(&output.stdout)
                .lines()
                .any(|line| line.contains("PreventUserIdleDisplaySleep") && line.contains(&reason))
        };
        let held = KeepAwake::start(&reason).unwrap();
        assert!(listed());
        drop(held);
        assert!(!listed());
    }
}
