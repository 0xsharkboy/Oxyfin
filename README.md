# Oxyfin

Oxyfin is a native Jellyfin desktop client written in Rust, with no web rendering of any kind: the interface is built with Slint and playback goes through libmpv.

> [!WARNING]
> **Work in progress.** Oxyfin is in early development and not ready for everyday use. Expect missing features, bugs and breaking changes. There are no prebuilt packages yet: it runs from source, through the Nix flake, or as a Flatpak you build yourself.

What works today: sign in (password or Quick Connect), home, movie and show libraries, search, movie and series pages, playback, settings, in English and French. See [ROADMAP.md](ROADMAP.md) for what comes next.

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

## Running with Nix

On Linux, the flake builds and runs the app without cloning the repository:

```sh
nix run github:0xsharkboy/Oxyfin
```

From a clone, `nix build` puts the app in `result/bin/oxyfin`, with its desktop entry, icon and metainfo under `result/share/`.

## Running as a Flatpak

The manifest in `flatpak/` builds the app as a Flatpak from a clone. It is not on Flathub yet; see [CONTRIBUTING.md](CONTRIBUTING.md#flatpak) to build and install it locally.

## Development

The Nix dev shell provides the Rust toolchain, libmpv and every system library the app needs:

```sh
nix develop
cargo run -p oxyfin
```

Building without Nix and the contribution rules are described in [CONTRIBUTING.md](CONTRIBUTING.md).

## Roadmap

Planned work and progress are tracked in [ROADMAP.md](ROADMAP.md).

## License

Oxyfin is licensed under the [GNU General Public License v3.0](LICENSE).
