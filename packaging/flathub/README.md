# Flathub submission

This directory holds the manifest to submit to [flathub/flathub](https://github.com/flathub/flathub), for reference. It is `flatpak/io.github._0xsharkboy.Oxyfin.yml` with the app built from a git tag instead of the working tree and without the `update-check` feature, as Flathub updates the app itself; CI fails if the two drift apart, and lints both. `cargo-sources.json` is a link to `flatpak/cargo-sources.json`.

## Before submitting

- **Generative AI policy.** Flathub's [requirements](https://docs.flathub.org/docs/for-app-authors/requirements) say that "Flathub manifests must not contain AI-generated or AI-assisted content", that AI-generated code and documentation in the app must be disclosed, and that AI tools must not open or write the submission pull request, its description or the replies to reviewers. This manifest and this guide were written with an AI agent: read the policy and decide what you submit, and write the pull request yourself.
- **Pin the tag of the release.** The manifest builds `v0.2.1`, the first tag with the metainfo and screenshots that follow the guidelines. Its `commit` is a placeholder until the tag exists: set it to the commit the tag points to (`git rev-parse v0.2.1^{commit}`), and do the same with `tag` and `commit` for each later release.
- **Use the tag's crate list.** `cargo-sources.json` must match the `Cargo.lock` of that tag: copy `flatpak/cargo-sources.json` from the tag, not from `main`.
- **Use the latest runtime.** The linter warns when a newer `org.freedesktop.Platform` exists; Flathub wants the latest one at submission.
- **Build and lint it locally**, from this directory:

  ```sh
  flatpak install -y flathub org.flatpak.Builder
  flatpak run --command=flathub-build org.flatpak.Builder --install io.github._0xsharkboy.Oxyfin.yml
  flatpak run io.github._0xsharkboy.Oxyfin
  flatpak run --command=flatpak-builder-lint org.flatpak.Builder manifest io.github._0xsharkboy.Oxyfin.yml
  flatpak run --command=flatpak-builder-lint org.flatpak.Builder repo repo
  ```

## Submitting

1. Fork flathub/flathub with all its branches (untick "Copy the master branch only"), or `gh repo fork --clone flathub/flathub && cd flathub && git checkout --track origin/new-pr`.
2. Branch from `new-pr`: `git checkout -b oxyfin-submission new-pr`.
3. Copy the files, resolving the link: `cp -L io.github._0xsharkboy.Oxyfin.yml cargo-sources.json ~/flathub/`. Nothing else: no `flathub.json`, so Flathub builds x86_64 and aarch64 (add one with `"only-arches": ["x86_64"]` if aarch64 fails to build), and no metainfo, which comes from the tag.
4. Commit, push, and open the pull request against `new-pr`, never `master`, titled `Add io.github._0xsharkboy.Oxyfin`.
5. In the description, explain each permission (see below) and fill in the checklist of the template.
6. Answer the reviews in the same pull request (never close it or merge `master` into it). Comment `bot, build` to start a test build.

## Permissions to explain

| Permission | Why |
|---|---|
| `--share=network` | Talks to the Jellyfin server and finds servers on the local network. |
| `--socket=wayland`, `--socket=fallback-x11`, `--share=ipc` | The window; IPC is required with X11 for shared memory. |
| `--device=dri` | OpenGL rendering of the interface and of mpv's video. |
| `--socket=pulseaudio` | Audio output of mpv. |
| `--talk-name=org.freedesktop.secrets` | Stores the access token in the Secret Service keyring. |
| `--own-name=org.mpris.MediaPlayer2.oxyfin` | MPRIS media controls. The app claims `oxyfin`, not its app ID, so the name is not granted by default. |
| `--filesystem=xdg-run/discord-ipc-N`, `xdg-run/app/com.discordapp.Discord:create` | Optional Discord Rich Presence, off by default, for native and Flatpak Discord. |

The screen is kept awake during playback through the Inhibit portal, which needs no permission.

## What reviewers usually ask

- Fewer permissions: expect questions on the Discord paths and on the MPRIS name. Renaming the bus name to `org.mpris.MediaPlayer2.io.github._0xsharkboy.Oxyfin` in a release would remove `--own-name`.
- Screenshots: Flathub's [quality guidelines](https://docs.flathub.org/docs/for-app-authors/metainfo-guidelines/quality-guidelines) want the app window with its decorations and shadow, not maximized, at most 1000x700 (2000x1400 on HiDPI). The current ones are a 1272x872 window at scale 1.5 (1998x1398 with its shadow), and 1272x752 for the player so that the video fills it.
- License of the manifest, AI disclosure, and a summary and description that follow the metainfo guidelines.
- Building from a tag with `tag` and `commit`, no network during the build, everything from source.

## After the merge

- Flathub creates `flathub/io.github._0xsharkboy.Oxyfin` and invites you with write access: enable 2FA on GitHub and accept within a week. The first build is published within a few hours.
- Verify the app: sign in to flathub.org with the GitHub account that owns `0xsharkboy/Oxyfin`, open the Developer Portal, select the app, choose Verification and follow the steps. An `io.github` ID needs no token or file.

## Updates

Updates are pull requests to `flathub/io.github._0xsharkboy.Oxyfin`; each push gets a test build, and merging publishes it within a few hours. Flathub's external data checker reads the `x-checker-data` of the git source every few hours: after a new `vX.Y.Z` tag, it opens a pull request that moves `tag` and `commit` to it. If `Cargo.lock` changed in that release, push the tag's `flatpak/cargo-sources.json` to that pull request before merging. The release notes come from the metainfo in the tag. Keep the dependency modules in step with `flatpak/`, where CI builds them.
