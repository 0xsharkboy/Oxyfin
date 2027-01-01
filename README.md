<div align="center">

<img src="data/io.github._0xsharkboy.Oxyfin.svg" width="112" alt="Oxyfin logo">

# Oxyfin

**A native Jellyfin desktop client for Linux, Windows and macOS, written in Rust.**

[![CI](https://img.shields.io/github/actions/workflow/status/0xsharkboy/Oxyfin/ci.yml?branch=main&label=CI)](https://github.com/0xsharkboy/Oxyfin/actions/workflows/ci.yml)
[![Release](https://img.shields.io/github/v/release/0xsharkboy/Oxyfin?include_prereleases&sort=semver)](https://github.com/0xsharkboy/Oxyfin/releases)
[![License](https://img.shields.io/github/license/0xsharkboy/Oxyfin)](LICENSE)
[![Jellyfin](https://img.shields.io/badge/Jellyfin-10.10%2B-00a4dc)](#requirements)
[![Ko-fi](https://img.shields.io/badge/Ko--fi-support-ff5e5b?logo=kofi&logoColor=white)](https://ko-fi.com/0xsharkboy)

[Website](https://oxyfin.0xsharkboy.dev) · [Download](#download) · [Features](#features) · [Usage](#usage) · [Getting help](#getting-help) · [Roadmap](ROADMAP.md) · [Contributing](#contributing)

</div>

Oxyfin browses and plays your Jellyfin movies and shows in a desktop app of its own. The interface is drawn natively with [Slint](https://slint.dev) and video goes through [libmpv](https://mpv.io), with hardware decoding when available: no web view, no Electron, no embedded browser. It follows the keyboard, the media keys and the system media controls of each desktop.

> [!NOTE]
> Oxyfin covers movies and shows on a single Jellyfin server. Offline downloads and SyncPlay may come later; music and a TV mode are out of scope. See the [roadmap](ROADMAP.md) for what is planned, what is not and the known limits.

## Screenshots

![Home screen with the movie to resume and Continue Watching](data/screenshots/home.png)

<p align="center">
  <img src="data/screenshots/movie-details.png" width="32%" alt="Movie page with cast and crew and similar titles">
  <img src="data/screenshots/player.png" width="32%" alt="Player with the audio and subtitle menu open">
  <img src="data/screenshots/movie-library.png" width="32%" alt="Movie library grid with filters and sorting">
</p>
<p align="center">
  <img src="data/screenshots/hover-card.png" width="32%" alt="Details card shown when hovering a movie poster">
  <img src="data/screenshots/context-menu.png" width="32%" alt="Context menu on a movie poster">
</p>

The artwork in these screenshots belongs to its respective owners and was fetched by Jellyfin from TMDb; the media files were placeholders on a demo server.

## Download

The [download page](https://oxyfin.0xsharkboy.dev/download/) of the website has the latest version for your system.

From 0.2.0 on, every release on the [Releases page](https://github.com/0xsharkboy/Oxyfin/releases) has a package for each system under Assets, and a `SHA256SUMS` file to check them.

| System | File | Install |
|---|---|---|
| **Windows** 10 or later, 64-bit | `oxyfin-VERSION-windows-x86_64.zip` | Extract the folder and run `oxyfin.exe`, keeping `libmpv-2.dll` next to it. |
| **macOS** 11 or later, Apple Silicon and Intel | `oxyfin-VERSION-macos-universal.dmg` | Open it and drag Oxyfin to Applications. |
| **Linux**, x86_64 | `oxyfin-VERSION-linux-x86_64.flatpak` | `flatpak install --user oxyfin-*.flatpak` |
| **Linux**, x86_64, glibc 2.35 or later | `oxyfin-VERSION-linux-x86_64.AppImage` | `chmod +x oxyfin-*.AppImage`, then run it. |

The `.zsync` file on the release page is read by AppImage update tools; it is not a download.

**Windows.** The build is not signed: if SmartScreen warns, choose "More info", then "Run anyway".

**macOS.** The app is signed ad hoc but not notarized, so Gatekeeper blocks the first launch. Open Oxyfin once and close the warning, then go to System Settings › Privacy & Security and choose "Open Anyway". On macOS 14 or earlier, you can instead right-click (or Control-click) Oxyfin in Applications and choose Open, then Open again. This is needed once. [Donations](#support-the-project) go first to the Apple Developer Program, which removes this step.

**Linux Flatpak.** The bundle needs [Flatpak](https://flatpak.org/setup/); the first install also downloads the freedesktop runtime from Flathub. Start Oxyfin from the applications menu or with `flatpak run io.github._0xsharkboy.Oxyfin`. The bundle does not update itself: install the one of each new release.

**Linux AppImage.** The AppImage runs on distributions with glibc 2.35 or later (Ubuntu 22.04, Debian 12, Fedora 36 and their successors) and takes its graphics drivers and sound libraries from the system: Mesa or the NVIDIA driver, PulseAudio or PipeWire with its PulseAudio service, D-Bus and fontconfig, which every desktop has. It mounts itself with FUSE; without FUSE, run it with `--appimage-extract-and-run`. It does not add itself to the applications menu; a tool such as AppImageLauncher or Gear Lever can. It carries update information, so AppImageUpdate, `appimageupdatetool` and Gear Lever can update it from the latest stable release, downloading only what changed; the update check, if you enabled it, tells you when a new version is out. Settings and logs go to the same places as a native build (see [Files](#files)).

**Checking a download.** Because the packages are unsigned, the browser or SmartScreen may flag the download and hold it, incomplete, until you choose to keep it. Keep it, then compare its SHA-256 with its line in `SHA256SUMS`: `sha256sum -c SHA256SUMS --ignore-missing` on Linux, `shasum -a 256 -c SHA256SUMS --ignore-missing` on macOS, `Get-FileHash` in PowerShell on Windows.

To try unreleased changes, each run of the [CI workflow](https://github.com/0xsharkboy/Oxyfin/actions/workflows/ci.yml) on `main` builds the same packages: download them from the run's Artifacts section (a GitHub account is needed).

### Other ways to install

**Nix.** On Linux, the flake builds and runs the app without cloning the repository:

```sh
nix run github:0xsharkboy/Oxyfin          # latest main
nix run github:0xsharkboy/Oxyfin/v1.5.0   # pinned to a release
```

**Arch Linux (AUR).** Coming soon. The `oxyfin-git` package is ready in [`packaging/aur/oxyfin-git/`](packaging/aur/oxyfin-git/) but not published yet; you can build it with `makepkg -si` from that directory.

**Flathub.** Not yet. The manifest in [`flatpak/`](flatpak/) builds the same app as the bundle (see [CONTRIBUTING.md](CONTRIBUTING.md#flatpak)), and [`packaging/flathub/`](packaging/flathub/) holds the one meant for Flathub.

**From source.** You need the stable Rust toolchain (edition 2024, via [rustup](https://rustup.rs)), `pkg-config`, a C compiler and libmpv. On Debian or Ubuntu:

```sh
sudo apt install build-essential pkg-config libmpv-dev libfontconfig-dev libxkbcommon-dev libdbus-1-dev
cargo build --release -p oxyfin
./target/release/oxyfin
```

At runtime the window also loads the Wayland or X11 and OpenGL libraries. The desktop entry, icon and AppStream metainfo are in [`data/`](data/). For Windows and macOS, and for the Nix dev shell, see [Getting started](CONTRIBUTING.md#getting-started) in CONTRIBUTING.md.

## Features

**Browsing**
- Sign in with a password or Quick Connect, with Jellyfin servers on the local network found for you; the session is remembered.
- Home screen with a featured banner, Continue Watching, Next Up and Recently Added.
- Movie and show libraries as a poster grid, with sorting and filters (genre, watch state), plus favorites and collections.
- Search, movie and series pages (seasons, episodes, "More like this"), cast and crew pages.
- With a [Seerr](https://seerr.dev) server (formerly Jellyseerr, optional): find titles missing from your library, request them, season by season for a show, follow your requests, cancel them, and delete their media when your account may.
- Details on hover, and a context menu to play, resume, mark as watched or remove from Continue Watching.

**Playback**
- Direct play through libmpv with hardware decoding when available, or a server transcode at the quality you pick. A video mpv cannot decode is offered as a server conversion.
- Resume and progress sync with the server, next episode with a countdown and autoplay.
- Audio and subtitle menu, choices remembered per series, subtitle and audio delay, subtitle style settings. Image subtitles (PGS, VobSub) are drawn into the picture by the server during a conversion.
- Subtitle search and download through the server's subtitle providers.
- Chapters on the seek bar and in a menu, the buffered range on the seek bar, trickplay thumbnails, intro, recap and credits skipping (manual or automatic).
- Playback statistics (`I`), playback speed, time remaining, a buffer size setting and an optional [`mpv.conf`](#mpv-options) for power users.

**Desktop integration**
- Media keys and system media controls: MPRIS on Linux, the media flyout on Windows, Now Playing and the Control Center on macOS.
- Keeps the screen awake during playback.
- Dark and light themes, with six accent colors.
- Fullscreen launch option (`--fullscreen`), keyboard navigation and a shortcuts overlay (`?`).
- Authorize another device by typing its Quick Connect code.
- Optional Discord Rich Presence, off by default, with the title in your status, the poster from TMDB and a button to the Oxyfin page.

**Privacy**
- No telemetry and no analytics. The downloads for Windows, macOS, AppImage and Flatpak can, if you agree at first launch, check once a day for a new version. See [Privacy and security](#privacy-and-security).

**Languages**
- English and French, picked from the system locale or chosen in the settings. [Translations are welcome](#contributing).

## Requirements

| | |
|---|---|
| **Jellyfin server** | 10.10 or later. Tested against 10.10, 10.11 and 12.4. Older servers are refused when connecting. |
| **Linux** | x86_64 for the Flatpak bundle and the AppImage (glibc 2.35 or later). Wayland, including HiDPI, and X11. On X11 the window draws through EGL, which direct VAAPI needs, and falls back to GLX (VAAPI in copy mode) when EGL is unavailable. Direct VAAPI on X11 was tested on AMD through XWayland. |
| **Windows** | Windows 10 or later, x86_64. Built, tested and smoke-tested in CI on every change. |
| **macOS** | macOS 11 or later, Apple Silicon and Intel, in one universal app. Tested on macOS 15 only; macOS 11 to 14 are untested. |

Oxyfin is developed and used mostly on Linux; the Windows and macOS builds are newer and less tried.

## Usage

### First sign-in

Type your server address, or pick a server listed under "On your network". Then sign in with your user name and password, or choose "Use Quick Connect" and approve the code from a device that is already signed in. Oxyfin remembers the session for the next launch.

### Keyboard shortcuts

Press `?` anywhere to show every shortcut. The most useful ones:

| Key | Action | Key | Action |
|---|---|---|---|
| `Space` | Play or pause | `F` / `F11` | Fullscreen |
| `←` `→` | Back or forward 10 s | `↑` `↓` | Volume |
| `M` | Mute | `[` `]` | Speed |
| `P` `N` | Previous or next episode | `S` | Skip intro or credits |
| `PgUp` `PgDn` | Previous or next chapter | `Z` `X` | Subtitle delay |
| `Ctrl -` `Ctrl +` | Audio delay | `I` | Playback statistics |
| `Esc` | Back | `Shift F10` | Item actions |
| `Ctrl F` | Search | | |

On macOS, `Cmd` replaces `Ctrl`.

### Files

Oxyfin follows the XDG base directories on Linux:

| What | Where |
|---|---|
| Settings and saved session (`config.json`) | `~/.config/oxyfin/` |
| Logs (`logs/oxyfin.log`), token file fallback | `~/.local/share/oxyfin/` |
| Image cache, last answers of the server | `~/.cache/oxyfin/` |

The Flatpak keeps them under `~/.var/app/io.github._0xsharkboy.Oxyfin/`. On Windows, settings and logs are under `%APPDATA%\Oxyfin\oxyfin\` and the cache under `%LOCALAPPDATA%\Oxyfin\oxyfin\`; on macOS, under `~/Library/Application Support/org.Oxyfin.oxyfin/` and `~/Library/Caches/org.Oxyfin.oxyfin/`. The access token goes to the Windows Credential Manager or the macOS Keychain. Settings › About shows the cache size, clears it, opens the log folder and copies recent logs for a bug report.

### mpv options

Power users can tune playback with an `mpv.conf` in the settings directory, read each time playback starts:

| System | File |
|---|---|
| Linux, AppImage | `~/.config/oxyfin/mpv.conf` |
| Flatpak | `~/.var/app/io.github._0xsharkboy.Oxyfin/config/oxyfin/mpv.conf` |
| Windows | `%APPDATA%\Oxyfin\oxyfin\config\mpv.conf` |
| macOS | `~/Library/Application Support/org.Oxyfin.oxyfin/mpv.conf` |

It uses the [mpv option syntax](https://mpv.io/manual/stable/#configuration-files), one `option=value` per line, and its options override Oxyfin's defaults, such as `hwdec`, `video-sync`, `tone-mapping` or `sub-font` (Inter, for subtitles that name no font). A `fonts` directory beside the file replaces the font files Oxyfin gives mpv. The video output and `keep-open` stay as Oxyfin needs them. Without the file, Oxyfin reads no mpv configuration at all, not even the one of a standalone mpv. The log says when the file is used. On Windows, Oxyfin sets `correct-downscaling=no`, because video decoded there is copied back to memory and the full downscaling pass then drops frames on integrated GPUs; `correct-downscaling=yes` restores it.

## Privacy and security

- **Credentials.** Oxyfin keeps the access token issued by the server, never your password. The token goes to the system keyring (Secret Service on Linux). Without a keyring, it falls back to `tokens.json` in the data directory, readable by your user only, and the settings say where it is stored.
- **Logs.** The log file is readable by your user only, capped at about 2 MB, and scrubbed of tokens, API keys and passwords. "Copy logs" also replaces every server address with `<server>`.
- **No telemetry.** Oxyfin talks to your Jellyfin server and to nothing else by default. In the Windows, macOS, AppImage and Flatpak downloads, it asks at first launch whether to check for updates; if you agree, it asks GitHub once a day for the latest version. Server discovery sends a broadcast on the local network only.
- **Discord** (opt-in): shows the title and progress of what plays through the local Discord app, with a button to the Oxyfin page that the settings can remove. For the poster, Oxyfin asks TMDB for the public poster of the movie or series, by its TMDB identifier, and Discord shows that TMDB image. It never sends the server address, item ids or user names.
- **Seerr** (opt-in): once you connect a Seerr server in the settings, Oxyfin talks to it, and to nothing of the kind before. It signs in through Quick Connect, or with your Jellyfin password, sent once to that server and never kept; the Seerr session goes to the keyring like the Jellyfin token. Seerr gets access to your Jellyfin account, as when you sign in on its website. Your searches go to that server too, and the posters come from TMDB (`image.tmdb.org`) unless Seerr is set to relay them. Disconnecting signs out and forgets the address.
- **Online subtitles** are searched and downloaded by your server, through the providers it has installed (such as OpenSubtitles). Oxyfin does not contact them itself.

## Getting help

- **Something broken?** Open a [bug report](https://github.com/0xsharkboy/Oxyfin/issues/new/choose). Attach the logs from Settings › About › Copy logs: they are scrubbed of tokens and passwords, and the server address is replaced with `<server>`.
- **A question or an idea?** Start a thread in [Discussions](https://github.com/0xsharkboy/Oxyfin/discussions), or open a feature request after checking the [roadmap](ROADMAP.md).
- **What changed?** See [CHANGELOG.md](CHANGELOG.md) and the notes of each release.

## Contributing

Contributions are welcome, from bug reports to code and translations. [CONTRIBUTING.md](CONTRIBUTING.md) takes you from a fresh clone to a pull request: dev setup on each system, where the code lives, how to pick an issue, the commit format and how CI checks a change.

Translations live in [`crates/oxyfin/po/`](crates/oxyfin/po/) as gettext catalogs. To add a language, follow the steps in [CONTRIBUTING.md](CONTRIBUTING.md#translations).

## Support the project

Oxyfin is free and always will be. If you want to help, you can [donate on Ko-fi](https://ko-fi.com/0xsharkboy). The first goal is the Apple Developer Program, so macOS opens the app without a warning.

## Acknowledgements

Oxyfin stands on the work of:
- [Jellyfin](https://jellyfin.org), the free software media server it talks to;
- [Slint](https://slint.dev), the native UI toolkit;
- [mpv](https://mpv.io), through libmpv and the [`libmpv2`](https://crates.io/crates/libmpv2) crate;
- [Inter](https://rsms.me/inter/), the interface typeface, under the SIL Open Font License;
- [TMDB](https://www.themoviedb.org), for the posters of the Discord activity and of the titles found through Seerr. This product uses the TMDB API but is not endorsed or certified by TMDB;
- [Tokio](https://tokio.rs), [reqwest](https://crates.io/crates/reqwest) and [keyring](https://crates.io/crates/keyring), among many other crates.

## License

Oxyfin is licensed under the [GNU General Public License v3.0](LICENSE) (GPL-3.0-only). The Windows zip, the macOS app, the AppImage and the Flatpak carry the notices of the third-party code they bundle (mpv, FFmpeg and the other libraries of libmpv, the Inter font and the Rust crates) in a `licenses` folder: next to `oxyfin.exe`, in `Contents/Resources/licenses`, in `usr/share/licenses/oxyfin`, and in `/app/share/licenses` of the Flatpak.
