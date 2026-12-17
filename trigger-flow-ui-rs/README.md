# trigger-flow-ui-rs

Dioxus (Rust → WebAssembly) front end for the TriggerFlow editor. This is a
rewrite of the Angular `trigger-flow-ui` project with the same behaviour and
the same WebSocket/IPC contract with `kic-trigger-flow`.

## Layout

| Path | Purpose |
| --- | --- |
| `src/models/` | Wire types shared with the server (`wire.rs`), canvas block model (`block.rs`), palette catalog (`palette.rs`), parameter option resolution (`param_helper.rs`). |
| `src/services/store/` | Single `AppState` held in a `Signal` and provided via context. Sub-modules split block, connection, session, resource and template logic. Every mutation Angular followed with `updateAndPrint()` calls `AppState::sync()` itself. |
| `src/services/websocket.rs`, `vscode.rs` | WebSocket client (`ws://localhost:27951/ws`) and the VS Code command envelope. |
| `src/services/svg_cache.rs` | Lazy loader for canvas shape SVGs (fetched on first use and cached). |
| `src/components/canvas/` | Hand-rolled node canvas: pan/zoom, HTML5 drag-drop from the palette, pure layout (`layout.rs`), node rendering (`node.rs`) and SVG connections (`connection.rs`). |
| `src/components/block_parameters/` | Parameter side panel including event blocks and the delay-list modal. |
| `src/components/modals/` | Model, model-settings and template dialogs. |
| `assets/styles.css` | Port of the Angular SCSS; relies on VS Code theme variables. |
| `index.html` | Custom shell. `kic-trigger-flow` rewrites `src=`/`href=` to absolute URLs when it serves the page. |

## Building

```sh
rustup target add wasm32-unknown-unknown
cargo install dioxus-cli --version 0.7.9 --locked
dx build --release          # output: target/dx/trigger-flow-ui-rs/release/web/public
```

The `dx` version must match the `dioxus` crate version pinned in `Cargo.toml`.
The root `justfile` exposes `build-trigger-flow-ui`,
`build-release-trigger-flow-ui`, `lint-trigger-flow-ui`,
`test-trigger-flow-ui` and `pre-package-trigger-flow-ui` (copies the build to
`bin/browser`, where `kic-trigger-flow` expects it).

This crate is excluded from the root Cargo workspace because it targets
`wasm32-unknown-unknown` and has its own dependency tree.

## Developing

`dx serve` serves the UI with hot reload. The app still needs a running
`kic-trigger-flow` on port 27951 for data; without it the loading gate is shown.
