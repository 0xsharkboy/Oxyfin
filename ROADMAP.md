# Roadmap

This file is the single source of truth for planned work. An item is checked only when it is implemented and tested.

## Milestone 0: Foundations

- [x] Workspace and Nix dev shell
- [x] CI on Linux, Windows and macOS
- [x] Video rendering prototype (Slint + mpv) validated (Wayland, including HiDPI; X11, with direct VAAPI through EGL)

## Milestone 1: Core experience (movies and shows)

- [x] Sign in (password and Quick Connect, session remembered)
- [x] Home (featured banner, Continue Watching, Next Up, Recently Added)
- [x] Libraries (grid, sort, filters)
- [x] Search
- [x] Movie and series details (seasons, episodes)
- [x] Player (direct play, controls, audio and subtitle menu, mpv shortcuts, resume and progress sync, next episode)
- [x] Settings (account, sign out, version)
- [x] English UI with translation support
- [x] Linux packages (Flatpak, Nix)

## Milestone 2: Everyday comfort

- [x] Media keys and MPRIS (Linux)
- [x] Trickplay thumbnails
- [x] Skip intro (media segments)
- [x] Subtitle settings
- [x] Transcoding and quality selection
- [x] Keep the screen awake during playback (Linux)
- [x] Subtitle and audio delay
- [x] Chapters (seek bar markers and menu)
- [x] Remember audio and subtitle choices per series
- [x] Next episode options (countdown, autoplay, automatic segment skipping)
- [x] Subtitle search and download
- [x] Playback statistics
- [x] Buffer size setting and buffered range on the seek bar
- [x] "More like this" on detail pages
- [x] Cast and crew pages
- [x] Collections (box sets)
- [x] Server discovery on the local network
- [x] Authorize another device (Quick Connect code entry)
- [x] Fullscreen launch option
- [x] Discord Rich Presence (opt-in, never sends the server address)
- [x] Dark and light themes
- [x] Accent color
- [x] AUR package (`oxyfin-git`): PKGBUILD in `packaging/aur/`, not published on the AUR yet

## Milestone 3: Robustness and reach

- [x] Windows and macOS packages: a zip and a disk image built by CI and attached to each release, unsigned
- [x] Universal macOS disk image for macOS 11 or later, with libmpv and FFmpeg built from pinned sources (tested on macOS 15; macOS 11 to 14 untested)
- [x] Linux Flatpak bundle built by CI and attached to each release
- [x] Linux AppImage: built, smoke-tested and attached to each release by CI; tested on NixOS (AMD, Wayland) through appimage-run
- [x] Media keys on Windows (SMTC) and macOS (MPNowPlayingInfoCenter)
- [x] Direct VAAPI on X11: the window prefers EGL over GLX through a patched copy of glutin-winit in `vendor/` (GLX stays the fallback); tested on AMD under XWayland (4K HEVC 10-bit, hwdec vaapi, no dropped frames). Drop the copy once a Slint release prefers EGL on X11
- [x] Update notification in the downloadable packages (opt-in at first launch); tested on NixOS with the AppImage, including opening the release page

## Milestone 4: Polish and distribution

- [x] Requests through a Seerr server: search, request, follow, cancel, delete media (checked against a real server; Quick Connect sign-in needs Seerr 3.4.0 or later)
- [x] License notices of the bundled libraries, in the macOS disk image, the AppImage and the Windows zip, with the Rust crates and the Inter font. The prebuilt Windows libmpv lists no component: its list was rebuilt from the recipes of its build and checked against the versions the DLL reports
- [x] Keep the screen awake during playback on macOS (checked with `pmset`)
- [ ] Keep the screen awake during playback on Windows: implemented with a power request, left to check on a real Windows
- [x] Open the search from any screen with Ctrl+F (Cmd+F on macOS)
- [ ] Publish on Flathub: its policy forbids AI-generated or AI-assisted content in the manifest, so the one in `packaging/flathub/` has to be written by hand first, and asks to disclose such content in the app, which reviewers may refuse
- [ ] Publish `oxyfin-git` on the AUR (waiting for AUR registrations to reopen)
- [ ] Sign and notarize the macOS app (needs the Apple Developer Program)

## Later

- [ ] Offline downloads
- [ ] SyncPlay
- [ ] Picture-in-picture: the player window shrinks to a small floating one that shows only the video, with its controls on hover, and stays above the other windows, full-screen apps included. macOS first, then Windows and X11; Wayland gives an application no reliable way to stay on top

## Out of scope

Oxyfin is a light, native desktop client to watch the movies and shows of one Jellyfin server. These are not planned:

- Music and other media types: a music player is an application of its own (queue, gapless playback, albums, lyrics), and dedicated clients exist.
- TV mode, gamepad and remote navigation: they need a second interface to design and maintain. Oxyfin is made for the desktop, with a mouse and a keyboard.
- Multiple servers and users: Oxyfin keeps one remembered session.
- Remote control from other Jellyfin apps: Oxyfin does not take commands from them.

## Known limits

- External VobSub subtitles (`.idx`/`.sub` files beside the video) never reach the player as files: the server does not serve both of them. Picking one, even at Original quality, makes the server convert the file and draw it into the picture, and so does the server picking one as the default subtitle.
- A video mpv cannot decode is detected when mpv has no decoder for it or when its sound plays 3 s without any picture, and the notice then offers a conversion. A video that mpv decodes into a damaged picture is not detected; choosing a quality below the bitrate of the file makes the server convert it. A conversion the server accepts but cannot make (as for a video no decoder reads, such as the scrambled test sample) is told once its stream fails to open, or after 90 s without data while not paused, provided the server still answers (otherwise a network error is told); a conversion whose encoder fails after it sent its first data is not told as such.
- The macOS disk image targets macOS 11 or later but was only tested on macOS 15, in CI and on a real Mac; macOS 11 to 14 are untested. The packages are not signed or notarized, so the browser, SmartScreen or Gatekeeper may warn on first download or launch.
- On macOS, HTTPS streams are verified by OpenSSL against the roots the Keychain trusts for TLS, exported once per launch, so Keychain changes reach playback at the next launch. OpenSSL does not enforce what Apple adds on top: partial distrust of a root, revocation, or trust limited to an application or a host (such trust is left out). A Deny set on an intermediate or a leaf certificate is not honoured, and TrustAsRoot on a certificate that is not self-signed does not make it a root. When the export fails, a warning is logged and playback falls back to `/etc/ssl/cert.pem`, which ignores Keychain denials and custom roots.
- Once on macOS, switching to a lower quality mid-playback left the video drawn wrongly (a black area with stale edges) for the rest of that playback while sound and decoding were fine. It was not reproduced since; the mpv messages now in the log should show what happens if it returns.
- The Flatpak bundle does not update itself: download and install the bundle of each new release. Oxyfin is not on Flathub yet.
- The Linux AppImage needs glibc 2.35 or later, and the PulseAudio, ALSA, D-Bus, fontconfig, Wayland and X11 client libraries of the host. Its libmpv plays through PulseAudio (or PipeWire's PulseAudio service) and ALSA, not through PipeWire directly, whose client library on glibc 2.35 systems is older than mpv needs. VAAPI uses the host's drivers; NVDEC needs the NVIDIA driver 530 or later. CI checks it on Ubuntu 22.04, the ubuntu-latest runner and Fedora 45, without a GPU; VAAPI on AMD was tested on NixOS under Wayland and under X11 through XWayland; NVIDIA is untested.
