## Summary

<!-- What this changes and why. Link the issue if there is one ("Fixes #123"). -->

## Checklist

See [CONTRIBUTING.md](https://github.com/0xsharkboy/Oxyfin/blob/main/CONTRIBUTING.md#before-opening-a-pull-request).

- [ ] `cargo fmt --all --check`
- [ ] `cargo clippy --workspace --all-targets -- -D warnings`
- [ ] `cargo test --workspace`
- [ ] Commits follow the message format and each one builds on its own.
- [ ] Public items are documented, comments are minimal.
- [ ] User-facing strings use `@tr(...)` and the catalogs are updated.
- [ ] `ROADMAP.md` is updated if a roadmap item is completed.
