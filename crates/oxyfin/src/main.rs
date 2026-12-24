//! Oxyfin, a native Jellyfin desktop client.
#![cfg_attr(all(windows, not(debug_assertions)), windows_subsystem = "windows")]

#[cfg(not(target_os = "android"))]
mod desktop;

#[cfg(not(target_os = "android"))]
fn main() -> std::process::ExitCode {
    desktop::main()
}

/// Android starts the app through the library of `oxyfin-android`.
#[cfg(target_os = "android")]
fn main() {}
