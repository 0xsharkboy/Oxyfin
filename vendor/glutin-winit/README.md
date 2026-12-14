# glutin-winit (patched for Oxyfin)

A copy of [glutin-winit](https://github.com/rust-windowing/glutin) 0.5.0 from crates.io, wired in through `[patch.crates-io]` in the workspace `Cargo.toml`, with one change in `create_display` (`src/lib.rs`): on X11, `ApiPreference::FallbackEgl` maps to `DisplayApiPreference::EglThenGlx` instead of `GlxThenEgl`.

Slint 1.18 always asks for `FallbackEgl`, so on X11 it draws through GLX, and mpv can only import VAAPI frames into an EGL context: video then falls back to `vaapi-copy`. With this change the window uses EGL when the X server and driver provide it, and GLX otherwise. Wayland, Windows and macOS are not affected.

Drop this copy, and the `[patch.crates-io]` entry, once a Slint release prefers EGL on X11 by itself (done upstream on the winit 0.31 branch).

The upstream license is in `LICENSE`.
