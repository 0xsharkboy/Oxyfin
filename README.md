<div align="center">

<img src="data/io.github._0xsharkboy.Oxyfin.svg" width="112" alt="Oxyfin logo">

# Oxyfin

**A native Jellyfin desktop client, written in Rust.**

The interface is built with [Slint](https://slint.dev) and playback goes through [libmpv](https://mpv.io). No web view, no Electron, no embedded browser.

[![CI](https://img.shields.io/github/actions/workflow/status/0xsharkboy/Oxyfin/ci.yml?branch=main&label=CI)](https://github.com/0xsharkboy/Oxyfin/actions/workflows/ci.yml)
[![Release](https://img.shields.io/github/v/release/0xsharkboy/Oxyfin?include_prereleases&sort=semver)](https://github.com/0xsharkboy/Oxyfin/releases)
[![License](https://img.shields.io/github/license/0xsharkboy/Oxyfin)](LICENSE)
[![Jellyfin](https://img.shields.io/badge/Jellyfin-10.10%2B-00a4dc)](#requirements)

[Install](#install) · [Features](#features) · [Usage](#usage) · [Roadmap](ROADMAP.md) · [Contributing](CONTRIBUTING.md)

</div>

> [!WARNING]
> **Early pre-release.** Oxyfin 0.1.0 is the first release, for Linux. Expect missing features, bugs and breaking changes. There are no prebuilt binaries yet: it runs through the Nix flake, as a Flatpak you build yourself, or from source.

## Screenshots

![Home screen with a featured movie, Continue Watching and Next Up](data/screenshots/home.png)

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

## Features

**Browsing**
- Sign in with a password or Quick Connect, with Jellyfin servers on the local network found for you; the session is remembered.
- Home screen with a featured banner, Continue Watching, Next Up and Recently Added.
- Movie and show libraries as a poster grid, with sorting and filters (genre, watch state), plus favorites and collections.
- Search, movie and series pages (seasons, episodes, "More like this"), cast and crew pages.
- Details on hover, and a context menu to play, resume, mark as watched or remove from Continue Watching.

**Playback**
- Direct play through libmpv with hardware decoding when available, or a server transcode at the quality you pick.
- Resume and progress sync with the server, next episode with a countdown and autoplay.
- Audio and subtitle menu, choices remembered per series, subtitle and audio delay, subtitle style settings.
- Subtitle search and download through the server's subtitle providers.
- Chapters on the seek bar and in a menu, trickplay thumbnails, intro, recap and credits skipping (manual or automatic).
- Playback statistics (`I`), playback speed, time remaining.

**Desktop integration**
- Media keys and system media controls: MPRIS on Linux, the media flyout on Windows, Now Playing and the Control Center on macOS (Windows and macOS untested on real machines).
- Keeps the screen awake during playback (Linux).
- Fullscreen launch option (`--fullscreen`), keyboard navigation and a shortcuts overlay (`?`).
- Authorize another device by typing its Quick Connect code.
- Optional Discord Rich Presence, off by default.

**Privacy**
- No telemetry and no analytics. See [Privacy and security](#privacy-and-security).

**Languages**
- English and French, picked from the system locale or chosen in the settings. [Translations are welcome](#contributing).

## Install

### Nix

On Linux, the flake builds and runs the app without cloning the repository:

```sh
nix run github:0xsharkboy/Oxyfin          # latest main
nix run github:0xsharkboy/Oxyfin/v0.1.0   # pinned to the 0.1.0 release
```

From a clone, `nix build` puts the app in `result/bin/oxyfin`, with its desktop entry, icon and metainfo under `result/share/`.

### Flatpak

Oxyfin is not on Flathub yet. The manifest in [`flatpak/`](flatpak/) builds it from a clone, on the freedesktop 25.08 runtime, with its own libmpv:

```sh
flatpak-builder --user --install --force-clean --install-deps-from=flathub \
  --state-dir=/tmp/oxyfin-flatpak/state \
  /tmp/oxyfin-flatpak/build flatpak/io.github._0xsharkboy.Oxyfin.yml
flatpak run io.github._0xsharkboy.Oxyfin
```

It needs `flatpak-builder` and `appstream`; see [CONTRIBUTING.md](CONTRIBUTING.md#flatpak) for the full instructions.

### Arch Linux

A `PKGBUILD` for `oxyfin-git` lives in [`packaging/aur/oxyfin-git/`](packaging/aur/oxyfin-git/), but the package is not published on the AUR yet. You can build it locally with `makepkg -si` from that directory.

### Windows and macOS (experimental)

Download the packages from the latest release on the [Releases page](https://github.com/0xsharkboy/Oxyfin/releases), under Assets:

- `oxyfin-VERSION-windows-x86_64.zip`: extract the folder and run `oxyfin.exe`, keeping `libmpv-2.dll` next to it. The build is not signed: if SmartScreen warns, choose "More info", then "Run anyway".
- `oxyfin-VERSION-macos-universal.dmg`, for Apple Silicon and Intel Macs on macOS 11 or later: open it and drag Oxyfin to Applications. The app is signed ad hoc but not notarized, so the first time, right-click (or Control-click) Oxyfin in Applications and choose Open, then Open again in the dialog. On recent macOS versions, if no Open button shows, go to System Settings › Privacy & Security and choose "Open Anyway".

Because the packages are unsigned, the browser or SmartScreen may flag the download as dangerous and hold it, incomplete, until you choose to keep it. Keep it, then compare its SHA-256 with the line for it in the release's `SHA256SUMS` file (`sha256sum -c SHA256SUMS --ignore-missing` on Linux, `shasum -a 256 -c SHA256SUMS --ignore-missing` on macOS, `Get-FileHash` in PowerShell on Windows).

To try unreleased changes, each run of the [CI workflow](https://github.com/0xsharkboy/Oxyfin/actions/workflows/ci.yml) on `main` also builds both packages: download them from the run's Artifacts section (a GitHub account is needed) and compare their SHA-256 with the digest shown next to each artifact.

### From source

You need:
- the stable Rust toolchain (edition 2024), via [rustup](https://rustup.rs);
- `pkg-config` and a C compiler;
- the development packages of libmpv, fontconfig, xkbcommon and D-Bus;
- at runtime, the Wayland or X11 and OpenGL libraries, which the window loads dynamically.

On Debian or Ubuntu, for example:

```sh
sudo apt install build-essential pkg-config libmpv-dev libfontconfig-dev libxkbcommon-dev libdbus-1-dev
cargo build --release -p oxyfin
./target/release/oxyfin
```

The desktop entry, icon and AppStream metainfo are in [`data/`](data/). The Nix dev shell (`nix develop`) provides all of the above for development.

## Requirements

| | |
|---|---|
| **Jellyfin server** | 10.10 or later. Tested against 10.10, 10.11 and 12.4. Older servers are refused when connecting. |
| **Linux** | Supported. Wayland, including HiDPI; X11 works, in copy mode (no direct VAAPI yet). |
| **Windows, macOS** | Experimental. CI builds, tests and packages the app with libmpv on Windows 10 or later (x86_64) and macOS (Apple Silicon and Intel), but it is not tested on real machines yet. The screen inhibition is Linux only. |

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

### Files

Oxyfin follows the XDG base directories on Linux:

| What | Where |
|---|---|
| Settings and saved session (`config.json`) | `~/.config/oxyfin/` |
| Logs (`logs/oxyfin.log`), token file fallback | `~/.local/share/oxyfin/` |
| Image cache, last answers of the server | `~/.cache/oxyfin/` |

The Flatpak keeps them under `~/.var/app/io.github._0xsharkboy.Oxyfin/`. On Windows, settings and logs are under `%APPDATA%\Oxyfin\oxyfin\` and the cache under `%LOCALAPPDATA%\Oxyfin\oxyfin\`; on macOS, under `~/Library/Application Support/org.Oxyfin.oxyfin/` and `~/Library/Caches/org.Oxyfin.oxyfin/`. The access token goes to the Windows Credential Manager or the macOS Keychain. Settings › Diagnostics shows the cache size, clears it, opens the log folder and copies recent logs for a bug report.

### mpv options

Power users can tune playback with an `mpv.conf` in the settings directory, read each time playback starts:

| System | File |
|---|---|
| Linux | `~/.config/oxyfin/mpv.conf` |
| Flatpak | `~/.var/app/io.github._0xsharkboy.Oxyfin/config/oxyfin/mpv.conf` |
| Windows | `%APPDATA%\Oxyfin\oxyfin\config\mpv.conf` |
| macOS | `~/Library/Application Support/org.Oxyfin.oxyfin/mpv.conf` |

It uses the [mpv option syntax](https://mpv.io/manual/stable/#configuration-files), one `option=value` per line, and its options override Oxyfin's defaults, such as `hwdec`, `video-sync` or `tone-mapping`. The video output and `keep-open` stay as Oxyfin needs them. Without the file, Oxyfin reads no mpv configuration at all, not even the one of a standalone mpv. The log says when the file is used. On Windows, Oxyfin sets `correct-downscaling=no`, because video decoded there is copied back to memory and the full downscaling pass then drops frames on integrated GPUs; `correct-downscaling=yes` restores it.

## Privacy and security

- **Credentials.** Oxyfin keeps the access token issued by the server, never your password. The token goes to the system keyring (Secret Service on Linux). Without a keyring, it falls back to `tokens.json` in the data directory, readable by your user only, and the settings say where it is stored.
- **Logs.** The log file is readable by your user only, capped at about 2 MB, and scrubbed of tokens, API keys and passwords. "Copy logs" also replaces every server address with `<server>`.
- **No telemetry.** Oxyfin talks to your Jellyfin server and to nothing else by default. Server discovery sends a broadcast on the local network only.
- **Discord** (opt-in): shows the title and progress of what plays through the local Discord app, with its poster when that is a public TMDb image. It never sends the server address, item ids or user names.
- **Online subtitles** are searched and downloaded by your server, through the providers it has installed (such as OpenSubtitles). Oxyfin does not contact them itself.

## Status and roadmap

Oxyfin covers movies and shows on a single server. Multiple servers and users, remote control, Windows and macOS packages, music and offline downloads are planned. See [ROADMAP.md](ROADMAP.md) for progress and known limits, and [CHANGELOG.md](CHANGELOG.md) for what each release contains.

## Contributing

Contributions are welcome. Read [CONTRIBUTING.md](CONTRIBUTING.md) first: it covers the dev setup, commit format, code standards and tests against a disposable Jellyfin server.

Translations live in [`crates/oxyfin/po/`](crates/oxyfin/po/) as gettext catalogs. To add a language, follow the steps in [CONTRIBUTING.md](CONTRIBUTING.md#code-standards).

Bugs and ideas go to the [issue tracker](https://github.com/0xsharkboy/Oxyfin/issues); attach the logs copied from Settings › Diagnostics.

## Acknowledgements

Oxyfin stands on the work of:
- [Jellyfin](https://jellyfin.org), the free software media server it talks to;
- [Slint](https://slint.dev), the native UI toolkit;
- [mpv](https://mpv.io), through libmpv and the [`libmpv2`](https://crates.io/crates/libmpv2) crate;
- [Inter](https://rsms.me/inter/), the interface typeface, under the SIL Open Font License;
- [Tokio](https://tokio.rs), [reqwest](https://crates.io/crates/reqwest) and [keyring](https://crates.io/crates/keyring), among many other crates.

## License

Oxyfin is licensed under the [GNU General Public License v3.0](LICENSE) (GPL-3.0-only).
