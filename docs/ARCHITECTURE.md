# Architecture and development notes

## Project map
- `crates/api` – Jellyfin REST + WebSocket, no UI. `client.rs` transport/auth, `library.rs` queries, `playback.rs` device profile/stream negotiation, `socket.rs` events, `models.rs` DTOs.
- `crates/player` – libmpv. `ffi.rs` loads the DLL, `player.rs` worker thread + state, `options.rs` settings → mpv properties, `host.rs` child window.
- `crates/app` – `app.rs` main loop/shortcuts/actions, `session.rs` page stack + server events, `playback.rs` queue/reporting, `sync.rs` SyncPlay, `cx.rs` what pages may use, `ui/*` one file per page, `ui/widgets.rs` shared controls, `ui/island.rs` navigation, `theme.rs` colors/fonts.
- Decisions: `docs/decisions/`. Release: bump version + `CHANGELOG.md`, push tag `vX.Y.Z` (CI builds installer, zip, checksums).

## Commands
- Local GNU toolchain: `. scripts/env.sh` first (Git Bash), then `cargo clippy --workspace --all-targets`, `cargo test --workspace`, `cargo build`.
- `scripts/fetch-mpv.ps1` gets the pinned libmpv, `scripts/package.ps1` builds `dist/`.
- Look at the real app: `scripts/drive.sh start|do …|stop` (debug builds, separate profile in `target/`). `scripts/mock_server.py` adds subtitles, segments and Live TV to the public demo server.

## Rules learned the hard way
- Never call mpv synchronously on the UI thread, never request repaints while idle.
- Read scroll input for the island before the page consumes it. Popups with a `ScrollArea` need `min_scrolled_height`.
- Work that must continue while minimized belongs in `App::tick` (`eframe::App::logic`), not in `ui`.
