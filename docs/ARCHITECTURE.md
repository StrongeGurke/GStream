# Architecture and development notes

## Project map
- `crates/api` – Jellyfin REST + WebSocket, no UI. `client.rs` transport/auth, `library.rs` queries, `playback.rs` device profile/stream negotiation, `socket.rs` events, `models.rs` DTOs. `net.rs` is the only way to the network: every request, socket and stream starts there. `relay.rs` hands media to mpv in Tor mode.
- `crates/player` – libmpv. `ffi.rs` loads the DLL, `player.rs` worker thread + state, `options.rs` settings → mpv properties, `host.rs` child window.
- `crates/tor` – Arti inside of the app. `lib.rs` decides the route in `net`, `gateway.rs` is a SOCKS5 proxy on this PC that needs a password. Why: `docs/decisions/0005-tor.md`.
- `crates/app` – `app.rs` main loop/shortcuts/actions, `session.rs` page stack + server events, `playback.rs` queue/reporting, `sync.rs` SyncPlay, `cx.rs` what pages may use, `ui/*` one file per page, `ui/widgets.rs` shared controls, `ui/island.rs` navigation, `theme.rs` colors/fonts.
- `crates/app`, this PC – `hardware.rs` GPU/decoder detection and profiles, `local.rs` stored data, diagnostics and removal, `system.rs` Windows calls, `config.rs` settings, `secrets.rs` tokens.
- `crates/app/src/ui` – `island.rs` shape and modes, `dashboard.rs` its panels, `setup.rs` first run, `settings.rs` + `privacy.rs` settings pages.
- Playback problems: `caps.rs` what libmpv can decode, `recovery.rs` causes and steps, `analyzer.rs` server check, `resolve.rs` queue and version choice.
- Which file plays: `source.rs` (points and reasons, no I/O). Songs without a gap and fading: `playback/ahead.rs`. Tracks: `playback/tracks.rs`. Playback info and its report: `ui/diagnostics.rs`. Menus of the player: `ui/video/menus.rs`. Why: `docs/decisions/0013-sources-and-sound.md`.
- `ui/finder.rs` the search of the settings. A new row or heading there needs an entry in `ENTRIES`, a test tells.
- What was asked for in Seerr: `asking.rs`, once per title for the whole app. Signing in: `services::Link`. Pages only send `Action::Request` and `Action::ConnectSeerr` with the place of the button; `Island::send` and `answer` show how it goes (`ui/errand.rs`, pictures depend only on the time).
- `pins.rs` filtered library views kept as rows of Home (`config.pins`, `RowKind::Pinned`). `unlisted.rs` titles taken off the resume rows (`config.unlisted`).
- Who asked: `Seerr::asked_by` (api `discover.rs`), `ui/asked.rs` on the title page and the Find page. `people.rs` the server's accounts (`/Users`) for pictures, loaded when something shows one (`w::avatar`, `w::members`, `w::faces`). Why: `docs/decisions/0016-who-asked.md`.
- Design references, what was built from them and ideas for later: `design-research/selected-references.md`.
- `ui/motion.rs`: `spring` for anything that travels, `layers` for texts that replace each other. Numbers and titles go through them, so changes can interrupt each other.
- `ui/cover.rs`: the cover from a card to the title page and back. A card calls `take_off` on a click and `card` to stay empty while it returns; the page calls `page` with where the picture belongs; `session` draws it after the page.
- What belongs to the user (favorite, watched, thumb) changes through `Session::mark`: shown at once, sent in order, taken back on failure.
- `ui/poring.rs` the wait for pages (`widgets::spinner`), `ui/offer.rs` the reminder if Seerr couldn't be connected by itself (`services::Link::automatic`, `docs/decisions/0017-seerr-by-itself.md`).
- `beyond.rs` Seerr and the public catalogue in the search. `finder.rs` progressive search with cache, `book.rs` EPUB/PDF/CBZ/CBR, `ui/viewer.rs` books and photos, `ui/motion.rs` every menu, dialog and transition.
- Sound: `crates/player/src/equalizer.rs` bands → FFmpeg filters, `ui/equalizer.rs` its dialog. `taskbar.rs` progress on the taskbar button. `ui/collection.rs` editing collections.
- Tor in the app: `tor.rs` setting ↔ `crates/tor`, `ui/tor.rs`. Discord: `presence.rs` texts, templates, privacy (no I/O), `discord.rs` named pipe, `ui/discord.rs`. Both share the card in `ui/status.rs`. Why: `docs/decisions/0006-discord.md`.
- Updates: `crates/api/src/update.rs` releases, signature, checksum; `crates/app/src/update.rs` steps, helper process, way back; `ui/update.rs` page. Why: `docs/decisions/0007-updates.md`.
- Trakt: `crates/api/src/trakt.rs` the plugin's endpoints, `ui/trakt.rs` page and rating. The plugin's configuration holds the tokens of all accounts: read it, change only the own entry, never log it.
- `ui/onion.rs` colours and drawings of Tor mode, used only by `ui/tor.rs`.
- Themes: `theme.rs` holds one palette per theme; colors are functions (`theme::text()`), so never cache them in constants.
- Taste: `crates/api/src/taste.rs` (same title or not, opinions, scores, no I/O), `for_you.rs` rows from it, `discovery.rs` rows and opinions in the settings, `ui/taste.rs` menu, undo and settings, `ui/explore.rs` the page with filters. Why: `docs/decisions/0012-taste.md`.
- What the server has of a title from elsewhere: `discover::Catalogue` and `reach`, through `Cx::held` and `Cx::reach`.
- Home and requests: `ui/home.rs` rows, `discover.rs` (app and api) Cinemeta and Seerr, `ui/discover.rs` their cards and the search animation, `ui/requests.rs`. Why: `docs/decisions/0010-discover.md`.
- Whether Gelato and Seerr are there: `services.rs` (api asks, app keeps the answer and decides the hints), `ui/hints.rs` the card. Outside rows and Seerr calls depend on it.
- Security: `lock.rs` choices and PIN (PBKDF2 in the Credential Manager), `ui/security.rs` page and lock screen, `App::guard` and `App::show_lock` in `app.rs`. Why: `docs/decisions/0009-app-lock.md`.
- `ui/cute.rs` paws, bones, ears and click effects of Nekora and Biscuit. Long menus use `widgets::search_list`.
- Pet: `pet.rs` behaviour, `pet/pack.rs` packs and their checks, `pet/physics.rs` carrying and throwing in steps of 1/240 s (no drawing), `pet/gaze.rs` when it looks to a side, `ui/impact.rs` dust and sparks, `ui/sprite.rs` textures and drawing, `ui/pet.rs` on screen, `ui/studio.rs` settings. Format: `docs/PETS.md`. Why: `docs/decisions/0011-pets.md`. Assistant: `ai.rs` settings, keys and programs,
  `crates/api/src/ai.rs` HTTP through `net`. Why: `docs/decisions/0008-assistant.md`.
- Windows: `desktop/calls.rs` commands from other processes, `jump.rs` taskbar menu, `pad.rs` controllers → keys, `toast.rs` notifications, `ui/desktop.rs` settings. Why: `docs/decisions/0014-desktop.md`.
- Problem reports: `ui/report.rs`, issue form `.github/ISSUE_TEMPLATE/problem.yml`; diagnostics come from `local::report`.
- Symbols: `ui/symbol.rs` draws every icon by the bounds of its glyph.
- Languages: `i18n.rs` with `tr`, `tr_with`, `tr_count` and `mark`, tables in `crates/app/lang/*.json`. The English text is the key. A test fails if a table misses a text, has an unused one or other placeholders.
- Stupid Mode: `stupid.rs` and `lang/stupid.json` (English key → en, de, fr, es), shown through `widgets::wrapped`, tooltips and toasts. Rename a text and its entry has to follow, a test tells.
- SyncPlay: joining and two accounts are tested by `two_accounts_watch_together` in `sync.rs` (`test_server.py`).
- What exists and what doesn't: `docs/FEATURES.md`. Decisions: `docs/decisions/`. Releasing and the signing key: `docs/RELEASING.md`. Testing by hand: `docs/TESTING.md`.

- Android: `android.rs` entry point and the way to `android/…/GStreamActivity.java`, `droid.rs` what shared code asks of
  it, `portable/` stand-ins for the Windows modules. Build: `scripts/build-mpv-android.sh`, `scripts/build-android.sh`.
  See `docs/ANDROID.md`. Gate platform code by target; a text that names Windows needs a pair in `i18n::ON_ANDROID`.

## Commands
- Local GNU toolchain: `. scripts/env.sh` first (Git Bash), then `cargo clippy --workspace --all-targets`, `cargo test --workspace`, `cargo build`.
- `scripts/fetch-mpv.ps1` gets the pinned libmpv, `scripts/package.ps1` builds `dist/`.
- `scripts/perf.sh [label]` measures CPU, GPU, memory and frames in fixed situations. Compare before and after changes to rendering.
- Look at the real app: `scripts/drive.sh start|do …|stop` (debug builds, separate profile in `target/`). `scripts/mock_server.py` adds subtitles, segments and Live TV to the public demo server.
- `scripts/test_server.py` runs a real Jellyfin with generated media on port 8098 (users `full`, `direct` without conversion, `limited`; `--many` for search). Then `cargo test --workspace -- --ignored`. It also emulates an HDHomeRun tuner with a guide.
- `scripts/test_plugins.py [--direct]` is the same server with TorBoxfin and Protonfin, for `relayed_media_plays`. Tests of the relay through the Tor gateway are in the same group. `scripts/test_plugins_paths.py` checks that its requests stay inside their folder.
- Waiting times: `test_server.py --speed`, `scripts/latency.py`, then the ignored test `waiting_times`. It measures and checks nothing.
- `scripts/test_gelato.py` is a real Jellyfin with the Gelato plugin and stand-ins for AIOStreams and Seerr (port 5055, `admin` / `test`).
- `scripts/test_chaos.py` is a proxy that delays, breaks and cuts answers, and random clicks for the app of `drive.sh`.
- `scripts/test_update.py` stands in for GitHub Releases, `scripts/test_trakt.py` is a real Jellyfin with the Trakt plugin and a stand-in for trakt.tv.
- Start the playback tests a few seconds apart if they run side by side: the server fails when two streams create its transcode folder at once.
- Secrets: `gitleaks git --log-opts=--all .`, known false findings are in `.gitleaksignore`.
- Real Tor network: `cargo test -p gstream-tor -- --ignored`. `scripts/connections.sh HOST` lists what a debug GStream is connected to.
- `scripts/discord.ps1 [-Refuse]` stands in for Discord. Always start the app with `GSTREAM_DISCORD_PIPE=gstream-mock`, or the status lands on a real profile.
- `python scripts/symbols.py target/PROFILE shot.png` measures the symbols on a screenshot of `drive.sh`.
- `test_server.py` also uses port 8097, so `mock_server.py` and `perf.sh` can't run at the same time. `scripts/taskbar.ps1` and `scripts/pick.ps1` look at the taskbar and fill file dialogs.

## Rules learned the hard way
- `GStreamActivity` must not have methods named like those of `SurfaceHolder.Callback`: `NativeActivity` hands over its window
  through them, and without a window nothing is ever drawn. Never `exit` from the library's thread, and do nothing slow before
  `run`: Android's main thread waits for the event loop.
- Gelato has entries with the right numbers for films that aren't out, and Seerr calls those available. Ask `Title::release` and `discover::not_yet` before anything else.
- Playing needs `Ident::surely`. `Ident::same` guesses and is only for suggestions.
- Whether the pet looks alive is seen on the screen, not in frame times: perfect timing of a picture that doesn't change is still a standstill.
- Never read `ctx.input` inside of `ctx.data_mut`: both take the same lock, and the window hangs.
- What moves between two frames needs `request_repaint`, not a slower clock. A slower one looks fine only while the pointer moves.
- The cats' pictures must not get into Git (`assets/pets/*.gspet` is ignored), see `docs/PETS.md`.
- A player that took over in a fade has no window: `Playback::load` makes a new one for videos.
- mpv's own screenshots don't show picture subtitles. Look at the window (`screenshot-to-file … window`).
- Debug builds don't touch the taskbar menu unless `GSTREAM_JUMP_LIST` is set.
- Filter what the user hid once per change (`Home::sift`), not per frame. Rows taken off by hand are the exception: they
  come back when the playback position moves, which happens without a reload, so `still_listed` tells them apart as drawn.
- Nothing in a frame reads the credential store (`secrets`, `Requests::session`): ask only when something is loaded.
- Never create a `reqwest::Client`, socket or mpv URL outside of `net` and `relay`, it would go past Tor. mpv gets only loopback addresses in Tor mode.
- Draw icons with `symbol::paint`, `label` or `alone`, never as text. Fonts center by line height, not by shape.
- What goes to Discord passes `presence::compose`, which checks it for private data. Don't send anything else.
- Tests that talk to a server share one runtime. The HTTP client is global, and its connections die with the runtime that opened them.
- Never translate what goes to the server (`"Leave"`, `"Video"`, `"Playlist"`), and don't search in translated text. Try new things once in another language.
- egui keeps arrow keys for a control only once a frame has seen its focus: `request_repaint` after `request_focus`.
- Files from plugins say `SupportsDirectPlay: false` although their static stream works. Try it before believing the flag.
- An idle app draws no frames, so elapsed time says nothing about whether something was visible. Compare frame numbers.
- Automatic egui ids contain the position. Anything dragged or reordered needs `Id::unique` with the item's id.
- A wait belongs to its `Ui`: one spinner state per place, ended by a frame without it. `poring::forget` drops the splash when a wait was left or failed.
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
