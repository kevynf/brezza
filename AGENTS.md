# brezza

Windows desktop Git client written in Rust with Rune.

## Commands
- Build: `cargo build`. Open a repository: `cargo run -- <path>`. Release build: `cargo build --release`.
- Before committing, run `cargo fmt --check` and `cargo clippy --all-targets -- -D warnings`. CI repeats them but does not replace running them locally.

## Conventions
- Check the Rune revision and gix version in `Cargo.toml` and read those crate sources instead of relying on memory; their APIs change between versions.
- Read git with gix in `src/git/repo.rs` and write only through the git CLI in `src/git/cli.rs`, the only place that spawns processes (enforced by `clippy.toml`).
- Read and write working-tree files only in `src/worktree.rs`; `src/tab.rs` owns edit state and policy, not file I/O.
- Keep git, diff and highlighting work off the UI thread: send it to the worker in `src/git/worker.rs` through the messages in `src/git/protocol.rs`.
- Keep shared spacing, sizing, fonts and graph colours in `src/design.rs`; take control colours from the active `rune_kit::Kit`.
- Compose views from Rune and `rune-kit` controls; keep app-specific reuse in `src/app.rs` and its modules.
- Paint custom shapes only in `src/app/graph_view.rs`.
- Use three text roles from `Kit::ty`: caption, body and monospace. Use only regular or medium weight; do not use italics, direct point sizes or uppercase.
- Route user-facing text through `fl!` and add every key to both `i18n/en/brezza.ftl` and `i18n/zh-CN/brezza.ftl`.
- Give icon-only controls a tooltip. Use icon + text only for a view's primary action, dialog buttons and section-wide actions; keep menu items and view tabs text only.
