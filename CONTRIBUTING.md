# Contributing to Oxyfin

Thanks for helping. This guide takes you from a fresh clone to a merged pull request, then lists the rules every change follows, whether it is written by a human or an AI agent. The CI enforces most of them; the rest is checked in review.

## Language

Everything in the repository is written in English: code, identifiers, comments, documentation, commit messages, branch names, pull requests and issues. No exceptions.

## Getting started

1. [Fork](https://github.com/0xsharkboy/Oxyfin/fork) the repository and clone your fork.
2. Set up the toolchain and libmpv, with Nix or by hand for your system (below).
3. Run the app: `cargo run -p oxyfin`. You need a Jellyfin server to sign in to: your own, or the disposable one of [Testing against a real Jellyfin server](#testing-against-a-real-jellyfin-server).
4. Run the checks CI runs: `cargo fmt --all`, `cargo clippy --workspace --all-targets -- -D warnings` and `cargo test --workspace`. The first build takes several minutes.

`cargo build --no-default-features` builds the app without libmpv nor the integrations on any system, with playback disabled: enough to work on the interface or the API client without setting libmpv up.

### With Nix (recommended on Linux)

```sh
nix develop
```

The dev shell provides the Rust toolchain, libmpv and every system library the app needs, and activates the git hooks automatically.

`nix build` builds the package the flake ships (`packages.default`, run with `nix run`): the release binary in `result/bin/oxyfin` and the files of `data/` under `result/share/`. The package does not run the tests, which CI runs with cargo.

### Linux without Nix

Install the stable Rust toolchain with `rustfmt` and `clippy` (via [rustup](https://rustup.rs)), `pkg-config`, a C compiler, and the development packages of libmpv (`libmpv-dev`, `mpv-devel` or equivalent), fontconfig, xkbcommon and D-Bus. The window loads the Wayland or X11 and OpenGL libraries at runtime. On Debian or Ubuntu:

```sh
sudo apt install build-essential pkg-config libmpv-dev libfontconfig-dev libxkbcommon-dev libdbus-1-dev
```

### Windows

Install [rustup](https://rustup.rs) with the Visual Studio C++ build tools it offers, and [7-Zip](https://www.7-zip.org). Then fetch the libmpv build CI uses, in PowerShell:

```powershell
./packaging/windows/fetch-mpv.ps1 -Destination C:\mpv
$env:LIB = "C:\mpv;$env:LIB"   # mpv.lib, for the linker
$env:PATH = "C:\mpv;$env:PATH" # libmpv-2.dll, to run the app and the tests
cargo run -p oxyfin
```

The script downloads a pinned build, checks its SHA-256 and makes the `mpv.lib` import library the MSVC linker needs. Set `LIB` and `PATH` again in each new shell.

### macOS

Install the Xcode command line tools (`xcode-select --install`) and [rustup](https://rustup.rs). The quickest way to a working libmpv is [Homebrew](https://brew.sh)'s mpv, with the linker pointed at Homebrew's libraries:

```sh
brew install mpv
export LIBRARY_PATH="$(brew --prefix)/lib"
cargo run -p oxyfin
```

CI and the disk image use a libmpv built from pinned sources instead, for macOS 11 or later. To reproduce it, for example when a bug only shows in the packaged app, build it with `packaging/macos/build-libmpv.sh` (it needs meson, ninja, nasm and pkgconf, such as `brew install meson ninja nasm pkgconf`):

```sh
MACOSX_DEPLOYMENT_TARGET=11.0 packaging/macos/build-libmpv.sh ~/oxyfin-libmpv
```

Its install name points into the app bundle, so to link and run from cargo, do what the "Link against the pinned libmpv" step of the `rust` job in `.github/workflows/ci.yml` does: copy `libmpv.2.dylib` to a directory, set its install name to that path with `install_name_tool -id`, sign it again with `codesign --force --sign -`, add a `libmpv.dylib` link to it and set `LIBRARY_PATH` to that directory.

### Activate the git hooks

Without Nix, activate the git hooks once:

```sh
git config core.hooksPath .githooks
```

## Where the code lives

| Path | What |
|---|---|
| `crates/oxyfin-api` | Typed Jellyfin HTTP client. No UI code. |
| `crates/oxyfin-player` | Safe libmpv wrapper, OpenGL video rendering and the Windows and macOS media controls. The only crate allowed to use `unsafe`. |
| `crates/oxyfin-core` | Application logic: session, use cases, progress sync, caching. |
| `crates/oxyfin` | The app: Slint UI (`ui/`), its Rust glue (`src/`), translations (`po/`) and UI flow tests (`tests/`). |
| `integrations/` | One crate per service beside Jellyfin, each behind a Cargo feature of the app. `integrations/seerr` is the typed Seerr client. |
| `data/` | Desktop entry, icon, AppStream metainfo and screenshots. |
| `flatpak/`, `packaging/` | Flatpak manifest, AUR package, Windows and macOS packaging scripts. |
| `scripts/` | Test and demo Jellyfin servers, the headless app, release checks. |
| `.github/` | CI workflow, its composite actions, issue and pull request templates. |
| `spikes/` | Throwaway prototypes, outside the workspace. Reference only. |
| `vendor/glutin-winit` | Patched copy of glutin-winit that prefers EGL on X11, see its README. |

The UI never talks to HTTP or mpv directly: it goes through `oxyfin-core`, or through the crate of an integration. [`ROADMAP.md`](ROADMAP.md) says what is done and planned, and [`AGENTS.md`](AGENTS.md) holds extra rules for AI coding agents.

### Adding an integration

An integration is compiled in, and the app builds and works the same without it. `seerr` shows the pattern:

1. `integrations/<name>`: a crate with the client of the service, typed errors and its tests against a simulated server. It knows nothing of the UI and depends on no other crate of the workspace but `oxyfin-api`, and `oxyfin-api`, `oxyfin-core` and `oxyfin-player` never depend on it.
2. A Cargo feature of `crates/oxyfin` that enables the crate.
3. `src/integrations/<name>/`: a controller with the few hooks the app calls, and `src/integrations/<name>_off.rs`, the same hooks doing nothing. Only `src/integrations/mod.rs` chooses between them.
4. `ui/integrations/<name>/`: its screens, exported by `lib.slint`, and `ui/integrations/<name>_off/lib.slint` with the same names and nothing in them. `build.rs` maps `@<name>` to one of the two.
5. The address and the secret are kept by `SessionManager`, bound to the Jellyfin account.

CI builds and tests the app with and without the integrations.

## Picking an issue

- Issues labelled [`good first issue`](https://github.com/0xsharkboy/Oxyfin/labels/good%20first%20issue) are small and self-contained; [`help wanted`](https://github.com/0xsharkboy/Oxyfin/labels/help%20wanted) ones are open to anyone.
- Say in the issue that you are working on it, so two people do not do the same work. For anything larger than a fix, describe your approach there first.
- Unchecked items of the roadmap are welcome too: open an issue or a discussion before starting one.
- Translations need no issue: see [Translations](#translations).

## Workflow

1. Branch from an up-to-date `main`. Name the branch `<type>/<short-description>`, for example `feat/quick-connect` or `fix/resume-position`.
2. Commit in small, self-contained steps (see below).
3. Rebase on `main` when it moves. Never merge `main` into your branch.
4. Open a pull request against `main` and fill in its checklist. It is merged once the required checks pass and the change is reviewed, using **rebase and merge**: every commit of the branch lands on `main` as is.
5. Because commits are kept, clean up history before merging (`git rebase -i`, `fixup!` commits), never after.

Nobody pushes directly to `main`.

## Commit messages

Commits follow [Conventional Commits](https://www.conventionalcommits.org):

```
<type>(<scope>): <summary>

<body: why the change is needed, when it is not obvious>
```

- **type**: `feat`, `fix`, `refactor`, `perf`, `test`, `docs`, `build`, `ci`, `chore`, `revert`.
- **scope** (required): `api`, `player`, `core`, `seerr`, `ui`, `nix`, `ci`, `docs`, `deps`, `repo`, `spike`. New scopes are added here first.
- **summary**: imperative mood, lowercase, no trailing period, 72 characters at most.
- Breaking changes use `!` after the scope and a `BREAKING CHANGE:` footer.
- Each commit builds and passes the tests on its own.
- Never use the em dash character (U+2014), here or anywhere else in the repository.
- Attribution trailers such as `Co-authored-by` are up to each contributor and never required.

## Git hooks

The hooks in `.githooks/` run the fast checks locally. CI runs the same checks, so skipping the hooks only delays the failure.

| Hook | Checks |
|---|---|
| `pre-commit` | `cargo fmt --check`, no em dash in staged files, no staged file under `docs/superpowers/` or `.superpowers/` |
| `commit-msg` | Conventional Commits format, allowed scope, summary length, no em dash |
| `pre-push` | `cargo clippy --workspace --all-targets -- -D warnings`, `cargo test --workspace` |

## CI and required checks

Every pull request and every push to `main` runs [`.github/workflows/ci.yml`](.github/workflows/ci.yml). A pull request can be merged only when these checks pass:

| Check | What it does |
|---|---|
| Rust (ubuntu-latest, windows-latest, macos-15 arm64, macos-15-intel x86_64) | `cargo fmt --check`, `cargo clippy -D warnings` and `cargo test` with libmpv on each system |
| Package (windows x86_64), Package (macos universal) | Builds the Windows zip and the universal macOS disk image |
| Smoke test (windows x86_64, macos 15 arm64, macos 15 x86_64) | Runs the packaged app with `--version`, then starts it for a few seconds, using only what the package holds |
| Repository hygiene | No em dash, no working documents under `docs/superpowers/` or `.superpowers/` |
| Commit messages | Every commit of the pull request follows the format above |
| cargo-deny | Licenses compatible with GPL-3.0, no crate with a known advisory |
| Nix flake | `nix flake check` |

Other jobs run too without being required: Rust without libmpv and the integrations (`--no-default-features`), the Android crate (compiled only), the per-architecture macOS builds, the Linux Flatpak bundle and the AppImage with their smoke tests. The packages of each run are under Artifacts on its page. A failed job shows its log there; run the same command locally to reproduce it. Since the macOS runners are slow and libmpv for macOS is built from source, the first run after a change to `packaging/macos/build-libmpv.sh` takes much longer than the next ones, which use the cache. The same goes for the AppImage after a change to `packaging/linux/build-libmpv.sh` or `packaging/libmpv/common.sh`.

## Code standards

- `rustfmt` formatting and zero `clippy` warnings.
- No `unwrap()` or `expect()` outside tests.
- Libraries (`oxyfin-api`, `oxyfin-player`, `oxyfin-core` and the integrations) return typed errors built with `thiserror`. Only the `oxyfin` binary uses `anyhow`.
- Logging goes through the `log` facade. No `println!` outside the binary's entry point.
- `unsafe` is only allowed in `oxyfin-player`, around libmpv and the Windows and macOS media APIs. Every `unsafe` block has a `// SAFETY:` comment explaining why it is sound.
- Prototypes under `spikes/` are exempt from the `unsafe`, `println!` and test rules.
- Every user-facing string goes through Slint translations (`@tr(...)`), see [Translations](#translations).
- The UI follows the [reference design](https://www.figma.com/design/KjhDn8ypMS0CP6UQNP5Lbv). Colors, spacing and radii come from the `Theme` global, never from literal values.

## Translations

- Translations are bundled into the binary from `crates/oxyfin/po/<lang>/LC_MESSAGES/oxyfin.po`, gettext catalogs that any PO editor opens.
- After changing a user-facing string, regenerate the catalog with `find crates/oxyfin/ui -name "*.slint" | sort | xargs slint-tr-extractor --package-name oxyfin -o crates/oxyfin/po/oxyfin.pot` (the extractor is in the Nix dev shell), then update each language with `msgmerge --update crates/oxyfin/po/<lang>/LC_MESSAGES/oxyfin.po crates/oxyfin/po/oxyfin.pot` (`msgmerge` comes from gettext) and translate the new and fuzzy entries. The `po_complete` tests fail while a French entry is missing, empty or still flagged fuzzy (Slint drops fuzzy entries).
- To add a language, copy the catalog to `crates/oxyfin/po/<lang>/LC_MESSAGES/oxyfin.po` (`<lang>` is the two-letter code, such as `de`), set `Language` and `Plural-Forms` in its header, translate every entry, and add a completeness test like the French one. Keep `Oxyfin`, `Jellyfin` and `Quick Connect` untranslated and the `{}` and `{n}` placeholders unchanged.
- At startup the app picks the language from `LANGUAGE`, `LC_ALL`, `LC_MESSAGES` and `LANG`, then from the system locale, and falls back to English; Settings can override it.

## Documentation and comments

- Every public item is documented with rustdoc (`///`), and every crate and module starts with a `//!` summary. The `missing_docs` lint is an error.
- Inline `//` comments are rare and short. They explain a non-obvious *why*, never *what* the code does.

```rust
// Good: explains a constraint the code cannot show.
// Jellyfin expects ticks of 100 ns, not milliseconds.
let ticks = position.as_nanos() / 100;

// Bad: restates the code.
// Divide the position by 100 to get ticks.
let ticks = position.as_nanos() / 100;
```

## Tests

- Unit tests live next to the code they test (`#[cfg(test)] mod tests`).
- `oxyfin-api` is tested against a mock HTTP server in CI. Opt-in tests against a real server are described below.
- A new feature comes with tests. A bug fix comes with a test that fails without the fix.

### Testing against a real Jellyfin server

`scripts/jellyfin-test-server.sh` starts a disposable Jellyfin server in Docker, with generated media (a movie and a two-season show). It needs Docker, `ffmpeg`, `curl` and `jq`; when `ffmpeg` is not on the `PATH`, `up` re-runs itself under `nix develop`. The library scan wait defaults to 600 s (`OXYFIN_TEST_SCAN_TIMEOUT`). `OXYFIN_TEST_UNDECODABLE_VIDEO=1` adds two movies to try the conversion of a video mpv cannot decode: "Video Without A Picture" (H.264 whose picture no decoder makes, the server's neither), and "Video Without A Decoder" (HEVC, undecodable once Oxyfin's `mpv.conf` holds `vd=h264,-`, which leaves mpv the H.264 decoder only). Pick a version tag (`10.10.7`, `10.11.11` or `12.4`):

```sh
eval "$(scripts/jellyfin-test-server.sh up 12.4)"   # exports the OXYFIN_TEST_* variables
scripts/jellyfin-test-server.sh down                # removes the container
```

The live tests are `#[ignore]`d, so `cargo test --workspace` skips them. There are two tiers:

```sh
# Read-only: no writes
cargo test -p oxyfin-api --test live_read -- --ignored

# Writes to the server: disposable Docker server only
cargo test -p oxyfin-api --test live_write -- --ignored --test-threads=1
```

`live_conversion` plays "Video Without A Picture" with the real mpv, asks for its conversion and checks that the server's failure ends on an error. It needs a server started with `OXYFIN_TEST_UNDECODABLE_VIDEO=1`, and also refuses to run without `OXYFIN_TEST_DISPOSABLE=1`. `RUST_LOG=info` shows its log:

```sh
cargo test -p oxyfin-core --test live_conversion -- --ignored --nocapture
```

With a variable missing, the tests fail and name it instead of passing silently.

`live_write` marks items played, toggles favorites, reports playback progress and signs out. It refuses to run unless `OXYFIN_TEST_DISPOSABLE=1`, which only the script sets. Never set it by hand and never point `live_write` at a personal server: it would alter your watch history and resume positions.

### Demo server for screenshots

`scripts/jellyfin-demo-server.sh` starts another disposable server ("Oxyfin Demo", port 18097, user `demo`, password `demo`) with a small library of well-known movies and shows, two collections and a watch state (partly played, watched and favorite items) for README and store screenshots. At `up` it downloads metadata and artwork from Jellyfin's online providers (TMDb), so it needs internet access; the media files are tiny placeholders with the real runtimes, and the movie meant for the player shows its backdrop with two audio languages and a subtitle track. Same requirements as the test server; the metadata wait defaults to 900 s (`OXYFIN_DEMO_SCAN_TIMEOUT`).

```sh
eval "$(scripts/jellyfin-demo-server.sh up)"   # exports OXYFIN_DEMO_SERVER, _USER and _PASSWORD
scripts/jellyfin-demo-server.sh down           # removes the container and the media
```

### Update check

The opt-in update check is behind the `update-check` cargo feature of the `oxyfin` crate, off by default. It is enabled only in the builds of the downloadable packages: the Windows zip, the macOS disk image, the AppImage and the Flatpak bundle (the CI jobs and `flatpak/io.github._0xsharkboy.Oxyfin.yml`). Source builds, the Nix flake, the AUR package and any distribution package contact nothing but the server.

Versions from `1.0` on are offered only releases that are not marked as pre-releases; `0.x` versions are offered pre-releases too. Only plain `X.Y.Z` tags are ever announced.

`OXYFIN_RELEASE_FEED` points the check at another release feed, such as a local stub for headless checks. It is read only by builds with the feature: when set, its value is the base address of the feed in place of the GitHub API (an invalid address makes the check fail), and the log says so. It does nothing otherwise.

Its flow tests need the feature, so `cargo test --workspace` does not build them. Run them with:

```sh
cargo test -p oxyfin --features update-check
cargo clippy -p oxyfin --all-targets --features update-check -- -D warnings
```

CI runs both on Linux.

### Headless app

`scripts/headless-app.sh` runs Oxyfin without a window, with Slint's embedded MCP server, so the interface can be driven and captured from the shell (mainly by coding agents checking the design against the reference). It builds into `target/headless` with `slint/mcp` and the software renderer, then runs the app with throwaway config, data and cache directories and tokens kept in memory, so nothing is left behind. It prints `OXYFIN_MCP_URL=...` once the server answers and stops the app when it is stopped.

```sh
scripts/headless-app.sh --size 900x700 --scale 2 --lang fr &   # options: --size, --scale, --lang, --port, --no-build
scripts/mcp-call.sh take_screenshot '{"windowHandle":{"index":"1","generation":"1"}}' /tmp/shot.png
scripts/mcp-call.sh set_element_value "{\"elementHandle\":$(scripts/mcp-call.sh --find 'Server address' TextInput),\"value\":\"http://127.0.0.1:18096\"}"
scripts/mcp-call.sh click_element "{\"elementHandle\":$(scripts/mcp-call.sh --find 'Sign in' Button),\"action\":\"SingleClick\",\"button\":\"Left\"}"
scripts/mcp-call.sh dispatch_key_event '{"windowHandle":{"index":"1","generation":"1"},"text":"\u001b"}'   # Escape (eventType defaults to PressAndRelease)
```

`scripts/mcp-call.sh TOOL [JSON_ARGS] [OUT.png]` calls any tool of the server (`list_windows`, `get_element_tree`, `click_element`, `scroll_element`, ...) and writes the image of an answer to `OUT.png`; `--find LABEL [ROLE]` prints the handle of the first element with that accessible label. Limits: the build has no mpv, so video does not show; the software renderer draws text slightly differently from the app's femtovg renderer; the first build takes several minutes. The app needs a server typed in, like a user would: the disposable server above, or your own.

## Desktop files

`data/` holds the Linux desktop entry, the scalable icon and the AppStream metainfo. Each file is named after the application ID (`oxyfin::APP_ID`, which the window also advertises to the compositor), and a test checks that they agree. After editing them, validate them:

```sh
nix shell nixpkgs#desktop-file-utils -c desktop-file-validate data/*.desktop
nix shell nixpkgs#appstream -c appstreamcli validate --no-net data/*.metainfo.xml
```

## Flatpak

`flatpak/` holds the Flatpak manifest, `io.github._0xsharkboy.Oxyfin.yml`, on the freedesktop 26.08 runtime. It builds libmpv and the libraries the runtime lacks (libplacebo, libass, uchardet), uses the runtime's FFmpeg with its codecs-extra extension, and builds the app from the working tree (without `target/`) with the crates listed in `flatpak/cargo-sources.json`, since the build has no network. Build, install and run it for your user, keeping the build directories outside the repository:

```sh
nix shell nixpkgs#flatpak-builder nixpkgs#appstream -c flatpak-builder --user --install --force-clean \
  --install-deps-from=flathub --state-dir=/tmp/oxyfin-flatpak/state \
  /tmp/oxyfin-flatpak/build flatpak/io.github._0xsharkboy.Oxyfin.yml
flatpak run io.github._0xsharkboy.Oxyfin
flatpak uninstall --user --delete-data io.github._0xsharkboy.Oxyfin
```

`flatpak-builder` runs `appstreamcli` from the host to compose the metainfo. Without Nix, install `flatpak-builder` and `appstream` from your distribution or use `flatpak run org.flatpak.Builder` with the same arguments. Lint the manifest with `flatpak run --command=flatpak-builder-lint org.flatpak.Builder manifest flatpak/io.github._0xsharkboy.Oxyfin.yml`. `packaging/flathub/` holds the manifest meant for Flathub, the same one built from a git tag and without the `update-check` feature (Flathub updates the app itself), and its submission guide.

After any change to `Cargo.lock`, regenerate `flatpak/cargo-sources.json` with [`flatpak-cargo-generator.py`](https://github.com/flatpak/flatpak-builder-tools/tree/master/cargo) and commit it with the lock file:

```sh
nix shell --impure --expr 'with import (builtins.getFlake "nixpkgs") {}; python3.withPackages (p: [p.aiohttp p.tomlkit])' \
  -c python3 flatpak-cargo-generator.py Cargo.lock -o flatpak/cargo-sources.json
```

CI builds the same manifest in the `Package (linux flatpak)` job: `flatpak-builder` from Ubuntu's packages, the runtime and SDK from Flathub, and the builder state cached under a key made from the files of `flatpak/`, so only the app module is rebuilt while they do not change. `flatpak build-bundle` then exports `oxyfin-X.Y.Z-linux-x86_64.flatpak`, which names Flathub as its runtime repository so that `flatpak install` can fetch the runtime, and `Smoke test (linux flatpak)` installs it on a clean runner and runs `--version`. To make the same bundle locally, add `--repo=/tmp/oxyfin-flatpak/repo` to the build command above, then:

```sh
flatpak build-bundle --runtime-repo=https://dl.flathub.org/repo/flathub.flatpakrepo \
  /tmp/oxyfin-flatpak/repo /tmp/oxyfin-flatpak/oxyfin.flatpak io.github._0xsharkboy.Oxyfin
```

## AUR

`packaging/aur/oxyfin-git/` holds the `PKGBUILD` of the `oxyfin-git` package, which builds the latest commit of `main`, and its `.SRCINFO`. After editing the `PKGBUILD`, regenerate `.SRCINFO` on Arch (or in the container below) and commit both:

```sh
cd packaging/aur/oxyfin-git && makepkg --printsrcinfo > .SRCINFO
```

Test it in an Arch Linux container as a non-root user, building from your local commits rather than GitHub. Commit first: the package builds `HEAD`, not the working tree.

```sh
docker run --rm -v "$PWD:/src:ro" archlinux:latest bash -c '
  pacman -Syu --noconfirm --needed base-devel git sudo namcap &&
  useradd -m b && echo "b ALL=(ALL) NOPASSWD: ALL" >> /etc/sudoers &&
  cp -r /src/packaging/aur/oxyfin-git /home/b/p && chown -R b /home/b/p && cd /home/b/p &&
  sed -i "s|git+https://github.com/0xsharkboy/Oxyfin.git|git+file:///src|" PKGBUILD &&
  sudo -u b git config --global safe.directory "*" &&
  sudo -u b makepkg -si --noconfirm && oxyfin --version &&
  namcap PKGBUILD oxyfin-git-*.pkg.tar.zst'
```

Publishing to the AUR is done by the maintainer.

## Android

The Android app is `crates/oxyfin-android` (the entry point) and `packaging/android/` (libmpv, the Gradle project). There is no released APK yet, and the interface is still the desktop one.

You need the Android SDK with the platform 37.0 and the build tools 36.0.0, and the NDK r30 (30.0.16248370). The `android` dev shell brings everything else:

```sh
export ANDROID_HOME=~/Android/Sdk
export ANDROID_NDK_HOME=$ANDROID_HOME/ndk/30.0.16248370
nix develop .#android
rustup toolchain install stable --component clippy --target aarch64-linux-android,x86_64-linux-android
```

Then, in that shell, for `arm64` (phones) or `x86_64` (the emulator):

```sh
packaging/android/build-libmpv.sh arm64     # once, from the sources pinned in sources.txt
packaging/android/build-native.sh arm64     # after each change to the Rust or Slint code
cd packaging/android && ./gradlew assembleDebug
adb install -r app/build/outputs/apk/debug/app-debug.apk
adb logcat -s oxyfin                        # the log of the app
```

The debug app has its own ID, `io.github.x0xsharkboy.oxyfin.debug`. From the emulator, `http://10.0.2.2:18096` is the [local test server](#testing-against-a-real-jellyfin-server).

- The app trusts the certificate authorities of the phone, including those the user installed. They are read at each start.
- Slint does not tell Skia that mpv changed the OpenGL state, which crashes the next frame, so `VideoRenderer` puts that state back on Android.
- CI only compiles this crate; it does not build the APK.

## Dependencies

- Prefer the standard library and the dependencies already in use.
- A new dependency is justified in the commit body.
- Licenses must be compatible with GPL-3.0. `cargo deny check` enforces this and rejects crates with known security advisories.

## Roadmap

[`ROADMAP.md`](ROADMAP.md) is the single source of truth for planned work. A feature is done when it is implemented, tested and checked in the roadmap, in the same pull request.

## Releases

- Versions follow [SemVer](https://semver.org). Oxyfin reached `1.0` with its first release meant for everyday use: a patch version fixes bugs, a minor version adds features, and a major version may change how things work or drop something.
- Each release is an annotated `vX.Y.Z` tag on `main`, with a GitHub release. The releases of `0.x` versions were marked as pre-releases.
- Before tagging, add the release to `<releases>` in `data/io.github._0xsharkboy.Oxyfin.metainfo.xml`, with the tag date, a `<url type="details">` to its GitHub release, and a description made of one paragraph, then a list of highlights. It becomes the release notes on GitHub and in software centers. Keep the screenshot URLs pinned to an existing tag or commit, since Flathub refuses branch URLs, and move the pin only when the images change. The release pull request that changes them pins them to its own tag; until the tag exists, the Flatpak job of CI points them at the commit it builds, since `appstreamcli compose` drops screenshots it cannot download. Validate the file with `appstreamcli validate --no-net`.
- `CHANGELOG.md` is generated from commit messages with `git-cliff` (configured in `cliff.toml`; `nix shell nixpkgs#git-cliff` provides it). Before tagging, run `git cliff --tag vX.Y.Z -o CHANGELOG.md`, commit the result, then tag that commit. Only `feat`, `fix` and `perf` commits are listed, and `spike` commits are left out.

To cut release `X.Y.Z`:

1. In a pull request, set `version` in `[workspace.package]` of `Cargo.toml` (and refresh `Cargo.lock`), add the metainfo `<release>` as the first entry, set the AUR `pkgver` to what `pkgver()` will report from the new tag (`X.Y.Z.r0.g<hash>`, the hash being nominal since merging rewrites it) with its `.SRCINFO`, and regenerate `CHANGELOG.md` last. Merge it.
2. Check the result from the repository root: `scripts/release-version.sh vX.Y.Z` and `scripts/release-notes.sh X.Y.Z`.
3. Tag the merged commit and push the tag: `git tag -a vX.Y.Z -m "Oxyfin X.Y.Z"`, then `git push origin vX.Y.Z`.

Pushing the tag runs the CI workflow on it: every check of a pull request, the four packages below and their smoke tests. When they all pass, the Release job checks that the tag matches `Cargo.toml` and the newest metainfo release, and that the commit is on `main`, then creates the GitHub release "Oxyfin X.Y.Z", a pre-release while the version is `0.x`, with the notes printed by `scripts/release-notes.sh X.Y.Z`: the paragraph of the metainfo release, the default screenshot at the tag, the Download table of the README, the highlights of the metainfo release and links to the known limits and the changelog at the tag. It attaches the packages and a `SHA256SUMS` file. If the release already exists, its title, pre-release flag and files are updated and its notes are kept, so you can write the release notes by hand before or after the tag.

The packages are not signed: the Windows build has no Authenticode signature and the macOS app is signed ad hoc, without notarization. The generated notes say so and link to the Download section of the README.

### Packages

Each CI run builds four packages, the AppImage with a `.zsync` file next to it, which the Release job attaches to the GitHub release of a tag:

| File | Made by |
|---|---|
| `oxyfin-X.Y.Z-windows-x86_64.zip` | `packaging/windows/package.ps1`: `oxyfin.exe`, built with `RUSTFLAGS="-C target-feature=+crt-static"` so no Visual C++ redistributable is needed, `libmpv-2.dll` from `fetch-mpv.ps1`, a README and a `licenses` folder (see [License notices](#license-notices)). |
| `oxyfin-X.Y.Z-macos-universal.dmg` | `packaging/macos/bundle.sh`: `Oxyfin.app` for macOS 11 or later. `packaging/macos/build-libmpv.sh` builds one `libmpv.2.dylib` per architecture from pinned sources (FFmpeg, OpenSSL for TLS 1.3, libplacebo, libass and their dependencies linked in statically, each checked by SHA-256), CI builds `oxyfin` against it on an Apple Silicon and an Intel runner, and `lipo` merges both. OpenSSL cannot read the Keychain, so before it creates a player the app exports the roots the Keychain trusts for TLS, without those it denies, with `/etc/ssl/cert.pem` into `tls-ca.pem` of its cache directory once per launch (or removes the file when the export fails), and passes it to mpv as `tls-ca-file`. The notices of everything it bundles ship in `Contents/Resources/licenses` (see [License notices](#license-notices)). |
| `oxyfin-X.Y.Z-linux-x86_64.flatpak` | The Flatpak manifest, see [Flatpak](#flatpak). |
| `oxyfin-X.Y.Z-linux-x86_64.AppImage` | `packaging/linux/appimage.sh`, in an Ubuntu 22.04 container so that it needs glibc 2.35 at most. `packaging/linux/build-libmpv.sh` builds libmpv from the pinned sources of the macOS build (shared in `packaging/libmpv/common.sh`) plus OpenSSL, libva and the headers of NVDEC, linuxdeploy bundles it with the libraries the binary needs except those of the [AppImage excludelist](https://github.com/AppImageCommunity/pkg2appimage/blob/master/excludelist), D-Bus, PulseAudio and xkbcommon, which come from the host, and appimagetool packs it with a pinned runtime, embeds the update information `gh-releases-zsync|0xsharkboy|Oxyfin|latest|oxyfin-*-linux-x86_64.AppImage.zsync` and, through zsyncmake (the `zsync` package), writes `oxyfin-X.Y.Z-linux-x86_64.AppImage.zsync` next to it. The release attaches both, and `SHA256SUMS` lists both. `latest` is the newest release that is not a pre-release, so the version must not be published as a pre-release once it is stable. `packaging/linux/AppRun` points the bundled OpenSSL at the system certificates. The notices go to `usr/share/licenses/oxyfin` (see [License notices](#license-notices)). |

All four are built with the `update-check` feature (see [Update check](#update-check)).

See the `package`, `macos-build`, `macos-package`, `flatpak` and `appimage` jobs of `.github/workflows/ci.yml` for how they are called, and the smoke test jobs for how each is checked.

### License notices

Every package ships the notices of the third-party code it bundles, as a `licenses` folder (Windows: next to `oxyfin.exe`, macOS: `Contents/Resources/licenses`, AppImage: `usr/share/licenses/oxyfin`) that `packaging/licenses/assemble.sh COMPONENTS_DIR OUT_DIR TARGET...` builds:

- The native libraries: `collect_license` in `packaging/libmpv/common.sh` copies the license files of each pinned source tree during the libmpv build into `PREFIX/share/licenses/NAME`, with a `COMPONENT` line (`name|version|license|url`). Adding a library to the libmpv build means adding that call, which fails when the source has no such file. `packaging/linux/appimage.sh` adds the `copyright` file of the Debian package of every other bundled library.
- Oxyfin's own license, and the license of the Inter font (`crates/oxyfin/ui/fonts/Inter-LICENSE.txt`).
- The Rust crates: `packaging/licenses/crates.sh` lists the crates `cargo tree -e normal` finds for the target triples of the package (with `cargo metadata` and `jq`, no extra dependency) in `rust-crates/INDEX.txt` and copies the license files of each crate's sources. A few crates ship no license file; the index names them, and their SPDX expression stands in.
- `packaging/licenses/notices.sh` writes `THIRD-PARTY-NOTICES.txt`, which lists every component with its version and license.

The Windows zip bundles a prebuilt `libmpv-2.dll` whose archive ships no license text: `fetch-mpv.ps1` downloads mpv's own license files at the commit the DLL reports, checked by SHA-256, and `packaging/windows/licenses/libmpv/NOTICE.txt` says what the DLL is made of and where its other components are documented. In the Flatpak, flatpak-builder installs the license files of the manifest's own modules (libass, libplacebo, libmpv, uchardet, libXpresent) in `/app/share/licenses/APP_ID` by itself, and the `oxyfin` module adds the rest there with `assemble.sh` from `flatpak/licenses` (the Rust crates are listed offline from the vendored sources, `jq` and `cargo` coming from the SDK); a notice there says that FFmpeg and the other libraries are the runtime's. Not covered: the components of that DLL other than mpv, and the pinned AppImage runtime, whose release ships no license files.

The smoke test jobs check that the key files are in each package.

### Attaching the packages again

To attach the packages to an existing tag again, for example after a failed run, start the CI workflow by hand with the tag as input. It builds the commit of the ref it runs on:

```sh
gh workflow run ci.yml --ref vX.Y.Z -f tag=vX.Y.Z
```

A run on a later commit than the tag, such as `main`, also works while that commit still has the tag's version in `Cargo.toml` and the metainfo; the packages then contain that commit, and the run summary gives both commits and how far apart they are. `v0.1.0` predates the Release job and has no packages: its tree holds neither this workflow nor the packaging scripts, and `main` has moved past its version.

## Before opening a pull request

- [ ] `cargo fmt --all --check`
- [ ] `cargo clippy --workspace --all-targets -- -D warnings`
- [ ] `cargo test --workspace`
- [ ] Commits follow the message format and each one builds on its own.
- [ ] Public items are documented, comments are minimal.
- [ ] User-facing strings use `@tr(...)` and the catalogs are updated.
- [ ] `ROADMAP.md` is updated if a roadmap item is completed.
