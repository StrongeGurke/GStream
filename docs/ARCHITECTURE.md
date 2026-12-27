# Architecture and development notes

## Project map
- `crates/api` – Jellyfin REST + WebSocket, no UI. `client.rs` transport/auth, `library.rs` queries, `playback.rs` device profile/stream negotiation, `socket.rs` events, `models.rs` DTOs.
- `crates/player` – libmpv. `ffi.rs` loads the DLL, `player.rs` worker thread + state, `options.rs` settings → mpv properties, `host.rs` child window.
- `crates/app` – `app.rs` main loop/shortcuts/actions, `session.rs` page stack + server events, `playback.rs` queue/reporting, `sync.rs` SyncPlay, `cx.rs` what pages may use, `ui/*` one file per page, `ui/widgets.rs` shared controls, `ui/island.rs` navigation, `theme.rs` colors/fonts.
- `crates/app`, this PC – `hardware.rs` GPU/decoder detection and profiles, `local.rs` stored data, diagnostics and removal, `system.rs` Windows calls, `config.rs` settings, `secrets.rs` tokens.
- `crates/app/src/ui` – `island.rs` shape and modes, `dashboard.rs` its panels, `setup.rs` first run, `settings.rs` + `privacy.rs` settings pages.
- Playback problems: `caps.rs` what libmpv can decode, `recovery.rs` causes and steps, `analyzer.rs` server check, `resolve.rs` queue and version choice.
- `finder.rs` progressive search with cache, `book.rs` EPUB/PDF/CBZ/CBR, `ui/viewer.rs` books and photos, `ui/motion.rs` every menu, dialog and transition.
- Sound: `crates/player/src/equalizer.rs` bands → FFmpeg filters, `ui/equalizer.rs` its dialog. `taskbar.rs` progress on the taskbar button. `ui/collection.rs` editing collections.
- Languages: `i18n.rs` with `tr`, `tr_with`, `tr_count` and `mark`, tables in `crates/app/lang/*.json`. The English text is the key. A test fails if a table misses a text, has an unused one or other placeholders.
- What exists and what doesn't: `docs/FEATURES.md`. Decisions: `docs/decisions/`. Release: bump version + `CHANGELOG.md`, push tag `vX.Y.Z` (CI builds installer, zip, checksums).

## Commands
- Local GNU toolchain: `. scripts/env.sh` first (Git Bash), then `cargo clippy --workspace --all-targets`, `cargo test --workspace`, `cargo build`.
- `scripts/fetch-mpv.ps1` gets the pinned libmpv, `scripts/package.ps1` builds `dist/`.
- `scripts/perf.sh [label]` measures CPU, GPU, memory and frames in fixed situations. Compare before and after changes to rendering.
- Look at the real app: `scripts/drive.sh start|do …|stop` (debug builds, separate profile in `target/`). `scripts/mock_server.py` adds subtitles, segments and Live TV to the public demo server.
- `scripts/test_server.py` runs a real Jellyfin with generated media on port 8098 (users `full`, `direct` without conversion, `limited`; `--many` for search). Then `cargo test --workspace -- --ignored`. It also emulates an HDHomeRun tuner with a guide.
- `scripts/test_plugins.py [--direct]` is the same server with TorBoxfin and Protonfin, for `relayed_media_plays`. `scripts/taskbar.ps1` and `scripts/pick.ps1` look at the taskbar and fill file dialogs.

## Rules learned the hard way
- Never translate what goes to the server (`"Leave"`, `"Video"`, `"Playlist"`), and don't search in translated text. Try new things once in another language.
- egui keeps arrow keys for a control only once a frame has seen its focus: `request_repaint` after `request_focus`.
- Files from plugins say `SupportsDirectPlay: false` although their static stream works. Try it before believing the flag.
- An idle app draws no frames, so elapsed time says nothing about whether something was visible. Compare frame numbers.
- Automatic egui ids contain the position. Anything dragged or reordered needs `Id::unique` with the item's id.
- Open menus with `motion::menu`, not `egui::Popup`. Dropped `task::Load`s from `Rt::fetch` cancel their request; `Rt::load` lets changes finish.
- Never call mpv synchronously on the UI thread, never request repaints while idle.
- Read scroll input for the island before the page consumes it. Popups with a `ScrollArea` need `min_scrolled_height`.
- Animate only while something changes: `request_repaint` inside a transition, `request_repaint_after` for clocks. `RUST_LOG=GStream=trace` prints what causes frames.
- After 8 s hidden, `App::save_resources` frees textures; 30 s after playback the player goes. Don't hold textures elsewhere.
- `Ui::set_max_width` can also widen: pass `available_width().min(…)`. Use `Ui::place`, not `put`, when space is allocated already.
- Scrolling pages end with `widgets::page_end`, or the mini player hides their last rows.
- Clicks outside drop a text field's focus in the same frame, so request focus after drawing it.
- Test installers need another AppId than `installer/gstream.iss`, or they replace a real installation.
- Work that must continue while minimized belongs in `App::tick` (`eframe::App::logic`), not in `ui`.
