# AGENTS.md

Instructions for AI coding agents working on Oxyfin. Human contributors follow [CONTRIBUTING.md](CONTRIBUTING.md); everything in it applies to agents too. This file adds the rules agents most often get wrong.

## Project

Oxyfin is a native Jellyfin desktop client written in Rust, with a Slint UI and libmpv for playback. No web rendering of any kind.

| Path | Role |
|---|---|
| `crates/oxyfin-api` | Typed Jellyfin HTTP client. No UI code. |
| `crates/oxyfin-player` | Safe libmpv wrapper, OpenGL video rendering and the Windows and macOS media controls. The only crate allowed to use `unsafe`. |
| `crates/oxyfin-core` | Application logic: session, use cases, progress sync, caching. |
| `crates/oxyfin` | Binary: Slint UI wired to `oxyfin-core`. |
| `integrations/discord` | Discord Rich Presence: IPC client, activity and TMDB posters, behind the `discord` feature of the binary. |
| `integrations/seerr` | Typed Seerr client, behind the `seerr` feature of the binary. |
| `spikes/` | Throwaway prototypes, outside the workspace. Reference only. Exempt from the `unsafe`, `println!` and test rules. |
| `vendor/glutin-winit` | Patched copy of glutin-winit (EGL before GLX on X11), wired through `[patch.crates-io]`. Outside the workspace; change nothing but the patch, and drop it once Slint prefers EGL on X11 (see its README). |
| `ROADMAP.md` | Planned work and progress. |

The UI never talks to HTTP or mpv directly: it goes through `oxyfin-core`, or through the crate of an integration. `oxyfin-api`, `oxyfin-core` and `oxyfin-player` never depend on an integration, and only `src/integrations/mod.rs` and `build.rs` know whether one is built in (see "Adding an integration" in CONTRIBUTING.md).

## Commands

```sh
nix develop                                        # toolchain, libmpv, hooks
cargo fmt --all
cargo clippy --workspace --all-targets -- -D warnings
cargo test --workspace
cargo run -p oxyfin
```

Before a commit, run only what the change needs, and do not commit if it fails:

- Markdown only: nothing, the git hooks are enough.
- Code: clippy and the tests of the crates you touched (`cargo clippy -p oxyfin-core --all-targets -- -D warnings`, `cargo test -p oxyfin-core`), and of the crates that depend on them when a public API changed.
- Shared files (`Cargo.toml`, `Cargo.lock`, toolchain): the whole workspace.

The `pre-push` hook runs clippy and the tests of the whole workspace once: do not run them by hand just before a push, and never skip the hook.

To look at the interface yourself, run `scripts/headless-app.sh` in the background and drive it with `scripts/mcp-call.sh` (see "Headless app" in CONTRIBUTING.md): screenshots, element tree, clicks, typing. Use it to check layouts, overflow, translations and HiDPI against the reference design. Keep screenshots in your scratch space, and never commit them, server addresses other than localhost, or credentials.

## Rules

1. **English only**, in every file, identifier, comment, commit message and branch name, regardless of the language the user writes in.
2. **Never use the em dash character (U+2014)**, anywhere. Use a colon, comma, parentheses or a plain hyphen.
3. **Comments are minimal.** Document public items with rustdoc (`///`, `//!`). Write an inline `//` comment only to explain a non-obvious reason, in one short line. Never narrate what the code does, never leave notes addressed to the user or the reviewer, never leave commented-out code.
4. **Never commit `docs/superpowers/` or `.superpowers/`.** They hold working documents and stay local.
5. **Never push, open, merge or close a pull request** unless the user explicitly asks for it in the current conversation.
6. **Commits follow CONTRIBUTING.md**: Conventional Commits with a scope, one self-contained change per commit, each commit building and passing tests. Do not add `Co-authored-by` or any other attribution trailer unless the user asks for it.
7. **No `unwrap()` or `expect()` outside tests**, no `unsafe` outside `oxyfin-player`, no `println!` outside the binary's entry point.
8. **Do not add dependencies casually.** Prefer what is already in `Cargo.toml`. If a new crate is needed, say why in the commit body.
9. **Follow the reference design** (https://www.figma.com/design/KjhDn8ypMS0CP6UQNP5Lbv). Use the `Theme` global for colors, spacing and radii, and `@tr(...)` for every user-facing string.
10. **Keep `ROADMAP.md` honest.** Check an item only when it is implemented and tested.

## Comment examples

```rust
// Acceptable: a constraint the code cannot express.
// mpv resolves all GL symbols during context creation, so the loader is not kept.

// Not acceptable:
// Create the render context
// TODO: maybe refactor this later?
// Changed this to fix the bug you mentioned
```
