//! Usage: ca_bundle PATH
//!
//! Exports the certificate authorities the Keychain trusts for TLS to PATH, as Oxyfin does for
//! mpv on macOS. CI checks with it that a root trusted on the runner verifies a stream.

use std::process::ExitCode;

fn main() -> ExitCode {
    let Some(path) = std::env::args_os().nth(1) else {
        eprintln!("usage: ca_bundle PATH");
        return ExitCode::from(2);
    };
    export(std::path::Path::new(&path))
}

#[cfg(target_os = "macos")]
fn export(path: &std::path::Path) -> ExitCode {
    match oxyfin_player::ca_bundle::refresh(path) {
        Ok(()) => ExitCode::SUCCESS,
        Err(error) => {
            eprintln!("error: {error}");
            ExitCode::FAILURE
        }
    }
}

#[cfg(not(target_os = "macos"))]
fn export(_path: &std::path::Path) -> ExitCode {
    eprintln!("error: the Keychain export only exists on macOS");
    ExitCode::FAILURE
}
