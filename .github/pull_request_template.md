## What changes

<!-- The user-visible change and why, in a sentence or two. Link the issue if there is one. -->

## How it was checked

- [ ] `cargo fmt --all -- --check`
- [ ] `cargo clippy --workspace --all-targets -- -D warnings` (CI uses Rust 1.99.0)
- [ ] `cargo test --workspace --all-targets`
- [ ] Real-tool tests, if media, documents or engines are touched: `cargo test -p file_conversion --test real_tools -- --ignored`
- [ ] Screenshots in light and dark for desktop changes (the `VTK_SCREENSHOT` capture hook in `crates/ui/src/capture.rs` renders them)

## Safety notes

<!-- Anything a reviewer should look at closely: new inputs or paths, overwrites, child processes, network access, model calls or consent wording. Write "None" if nothing applies. -->
