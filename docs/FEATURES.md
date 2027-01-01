# Feature overview

State of the current code, compared with the official Jellyfin web client and the server's API. Server administration is out of scope.

| Area | Works | Missing or limited |
| --- | --- | --- |
| Accounts | Password, Quick Connect, several servers and accounts, password and picture, language and subtitle preferences | Display preferences of the web client |
| Video | Direct play, remux and transcoding by permission, choice of the best version with reasons, chapters, timeline previews, media segments, next episode with a pause if nobody seems to watch, resuming a few seconds early, speed, section repeat, picture saving, sleep timer | Disc folders need a converting server |
| Troubleshooting | Playback recovery, server analysis for every account, playback info. Files relayed by TorBoxfin and Protonfin | |
| Audio | Track choice, output device, exclusive mode, passthrough, downmix, loudness, ten band equalizer with preamp and own presets, delay | No equalizer with passthrough |
| Subtitles | Embedded and external, a second track at the top with its own delay, size and distance, text and pictures (PGS, VobSub) in any mix, style, search and download through the server | Pictures keep their font and color. No teletext, the engine has no decoder for it |
| Library | Movies, shows, collections, playlists, people, genres, favorites, recommendations, history, statistics, filters, sorting | Editing metadata other than that of collections, deleting media. Name, description, order and picture of a collection need an administrator, that is a rule of the server |
| Music | Queue, shuffle, Shuffle all over a whole library without end, repeat, lyrics, instant mix, continues with similar music, gapless, crossfade | No crossfade with passthrough or exclusive mode. Between different sample formats Windows may open the output again |
| Books | EPUB, PDF, CBZ, CBR, audiobooks, position shared with the web client | CB7, MOBI. PDF without search and outline. PDF and CBR with a password, CBR in several parts or with RAR 7 compression. Reading needs the download permission |
| Photos | Viewer, zoom, slideshow, videos | |
| Live TV | Channels, guide, recordings, timers, deinterlacing | Not tested with a real tuner |
| Together | SyncPlay with named groups and one-click joining into what the group watches, everybody with their picture, remote control in both directions, volume, messages | Renaming only while alone in the group, the server has no command for it |
| Windows | Media controls, taskbar progress and menu, controllers, optional notifications, picture-in-picture, reduced motion and text size | No code signature yet |
| Tor mode | One switch for everything GStream loads, playback included. Kill switch, check of the real exit, new route, onion addresses | Servers in the home network can't be reached through Tor. Slow start of films. No bridges, so it doesn't work where Tor is blocked |
| Updates | Inside the app: check, signature and checksum, installation, restart, return to the old version if it fails. Version history | Versions up to 0.4.0 need the installer once. Only complete packages, about the size of the portable zip |
| Trakt | Through the plugin of the server: connect, scrobbling, sync, libraries, schedule, ratings, recommendations | Everything but ratings and recommendations needs an administrator. No lists, comments or check-ins, the plugin has none |
| Discord status | Movies, series, music, live TV, own texts with placeholders, templates, covers, links, privacy per kind and library | Needs an application ID that you create at Discord |
| Interface | English, German, French, Spanish, home rows, poster size, scale, keyboard control | Translations not yet reviewed by native speakers. Titles, descriptions and track names come from the server in its language |

**Not planned:** offline downloads ([why](decisions/0002-no-offline-downloads.md)) · server administration ·
plugins that change the web interface, which no native client can run · deleting media files, which is too easy to regret.

## Thumbs and motion
- Thumbs of library titles are Jellyfin's likes (`/UserItems/{id}/Rating`), stored on the server and also noted on this PC for suggestions. Titles that aren't in the library only get the note.
- A clicked cover travels from its card to the title page and back (`ui/cover.rs`). Blur is a tiny picture drawn large, not a shader. Reduced motion switches it off.
- "Still watching?" counts episodes that follow by themselves without pointer or key input; groups that watch together are never asked.

## Themes, pet and reporting

- **App lock and protection:** PIN, only encrypted connections, hidden from screen capture, sign-out and clean-up on exit.
- **Themes:** AMOLED (default), Nekora and Biscuit. Colors come from one palette in `theme.rs`.
- **Pet:** three cats and Poring from sprite packs ([PETS.md](PETS.md), none built in on Android), more can be added. Each theme has its own, or pick one. Carried and
  thrown with physics, smooth while walking, naps, dancing to music, reactions, shortcuts and status, all without network. A repaint only when the next frame is
  due: about three per second on average while the window is in front, one while it sleeps, none behind another window, minimized or with
  reduced motion.
- **Assistant (optional, off):** a server with the OpenAI chat protocol (`/chat/completions`), on this PC or online over
  HTTPS, or an `.exe` that reads the question and prints the answer. One question at a time, no history, no control of the app.
  Keys are in the Windows Credential Manager, bound to the address. Tested with a stand-in model, not with a real service.
- **Report a problem:** category, text and optional cleaned diagnostics, all shown first. Opens a GitHub issue form,
  Telegram, Signal or a mail; GStream sends nothing itself.

## Discover

- **Suggestions** come from genres, people and decades of what you watched, favorites and what you said about titles ([how](decisions/0012-taste.md)).
  They are worked out on the PC and can be switched off. Opinions are kept by server and account in the settings file.
- **Saved views:** a filtered or newly sorted library view can be kept as a row (up to 12 per account). The row asks the server again when the library changes.
- **Rows** can be chosen and ordered. Empty ones disappear. A title can be taken off *Continue watching* and *Next up*: GStream keeps its position, and it is back once that changes. Nothing on the server changes. No title is in two personal rows.
- **Availability:** in the library, through Gelato, available, partly there, on its way, requested, can be requested, not available. Without
  a sure answer nothing is shown. The list of what the server has is loaded once and again after 20 minutes or a change.
- **Release:** the day comes from TMDB through Seerr, from Jellyfin or from Cinemeta. A year alone only counts if it isn't this one. Before that day an entry of Gelato counts as nothing and Seerr's *available* isn't believed, as Seerr takes Gelato's entries for files. Without a day and without Seerr, a film of this year is searched for as before.
- **Matching:** a shared TMDB or IMDb number decides. Without one, kind, name and year have to be equal.
- **Filters:** HDR is looked up in the 600 best rated matches, as the server has no filter for it. Resolution, HDR and languages leave
  titles from elsewhere out, because nobody knows them.
- **Search:** every title from outside carries its sources, also after the same ones were put together. The server first, Seerr and the public catalogue (off by default) after a short pause. A new term ends the old requests. A result whose name starts with what was typed is shown large on top, and Enter opens it.

## Streaming and requests

- **Both are optional.** GStream asks the server for Gelato's own route and Seerr for the signed-in user, once per start, when the Seerr address changes and on **Check again**. What is missing is named once on Home and can be dismissed. Without a kept address it looks for Seerr once: on port 5055 of the Jellyfin host, and as `seerr`, `request`, `requests`, `jellyseerr` or `overseerr` beside its name, never above the domain somebody can register ([Public Suffix List](https://publicsuffix.org)). Outside of the home network only over HTTPS with a valid certificate. The request for the version contains nothing of the user and follows no redirect to another host.
- **Gelato** (server plugin): its search results and stand-ins appear like other titles, and GStream shows that sources are being looked for. Tested with the released plugin 0.26.33.0 and a stand-in addon, not with AIOStreams itself.
- **Seerr connects by itself**, once per start, through Quick Connect with the Jellyfin account. A card on Home appears only if that failed. *Not now* and *Disconnect* are kept. Why and what keeps it safe: [0017](decisions/0017-seerr-by-itself.md).
- **Seerr:** sign in with the Jellyfin account or a local one, search, request films and whole series, trending and upcoming rows. Or without a password through Quick Connect: Seerr asks Jellyfin for a code, and GStream allows it with the session it has. Only the session cookie is kept, in the Windows Credential Manager. Finding it is tested with a real Seerr 3.5.2 behind a proxy, signing in through Quick Connect, coming back after a restart and searching as well. Requesting only with a stand-in. If Seerr thinks that the server has a title already, it closes a request for it at once; GStream says so beside the button.
- **Without Seerr** the popular rows come from Cinemeta, Stremio's public catalogue. Such titles are matched against your server, and requesting them needs Seerr.

## Who asked for it
- The page of a film or series, in the library or not out yet, lists up to three requests from Seerr: who asked, who approved it or that it was approved as asked, how far it is and the seasons. Declined ones only while there is no other.
- Read with the reader's own Seerr session. Seerr's own rule applies: the requests of others only with "View Requests" or "Manage Requests" (or as administrator), otherwise only one's own, and then nothing is called unassigned. Seerr's answer for a title holds all requests regardless, so GStream filters them. Seerr's answer carries no e-mail addresses; GStream shows names and Jellyfin pictures only, and keeps nothing.
- Entries of Gelato often carry only the number of IMDb; Seerr's search resolves it. Gelato records nobody who asked, and a Gelato entry without a request says so.
- Tested with a stand-in that answers like Seerr, and with real requests on one real server (approved as asked). An approval by somebody else was not seen on a real server.

## Privacy
- No telemetry. Requests carry `GStream` as their name, without version or Windows details; your server gets the version as part of signing in.
- The server lists this device as "Windows PC" unless you share the PC name or give it your own (new installations; existing ones keep their setting).
- **Settings → Privacy** lists where else GStream connects: Seerr, Stremio's catalogue, poster hosts, GitHub, Tor, the assistant, Discord.

## Watch together and Stupid Mode
- What a group plays is only visible before joining to administrators and accounts that may control other users' sessions: the server tells nobody else.
- Joining, films, episodes, pause, seek and leaving playback are tested with two accounts against a real server on one PC, not over a slow network.
- Stupid Mode covers the explanations, errors and analyzer results listed in `crates/app/lang/stupid.json`; texts without an entry stay as they are. Nothing is generated or sent anywhere.

## Tor mode

**Settings → Tor**, the panel of your account, or the button on the sign-in page.

- **What goes through Tor:** sign-in, libraries, pictures, films, music, subtitles, remote control, watching together and the
  update check. That includes redirects to other servers, which never get your token. Names are resolved inside of Tor.
- **Kill switch** (on by default): while Tor doesn't work, GStream stays offline until it works again or you turn Tor mode off.
  Without it, Tor mode turns itself off after 90 seconds and says so.
- **"Connected"** only appears after an answer has come back through a Tor exit, not when Tor has merely started.
- **Unencrypted servers** are refused, because the exit could read your password. Onion addresses are fine. You can allow it.
- **Not covered:** links that open in your browser, the Discord app, your server's own connections, other programs.
  GStream changes no proxy, route, VPN or firewall setting of Windows.
- **Not anonymity:** your server still knows your account. Tor hides your address from it, and the server from your provider.

## Updates

**Settings → Updates.** GStream looks for a new version once per start, if you allow it, and shows it there and in the navigation.

- **One click** loads the package, checks it, replaces the program and starts it again. "Get updates ready by themselves" is off
  by default and only loads in advance. Installing always needs a click.
- **Checked twice:** an Ed25519 signature, whose key is part of the program, and a SHA-256 checksum. Without both nothing is installed.
- **Way back:** the old files stay until the new version has shown its window. After a failure or a power cut they return.
- **Stays:** settings, sign-ins, caches, Tor data and templates, as well as files of yours in the program's folder.
- **Tor mode:** updates take the same way as everything else. If the way changes, the download ends.

Why it works like this: [decisions/0007-updates.md](decisions/0007-updates.md).

## Trakt

**Settings → Trakt.** GStream uses the official [Trakt plugin](https://github.com/jellyfin/jellyfin-plugin-trakt) of your server and never talks
to Trakt itself. Watching with GStream counts because the server tells Trakt about it.

| | Who | What |
| --- | --- | --- |
| Your account | Everybody connected | Rate titles, recommendations |
| Your account | Administrators | Connect and disconnect, scrobbling, what is sent and taken over, collection, excluded libraries |
| The whole server | Administrators | Run import and export, progress, last run, a run every night |

- The plugin keeps the settings of all accounts in one place that only administrators can open. Without that right GStream can only
  tell whether the plugin exists and answers for your account.
- Import and export have no schedule after the plugin is installed. Run them by hand or switch on the nightly run.
- Access keys of Trakt stay on the server. GStream never shows, logs or saves them.

## Discord status

Off until you turn it on. Discord accepts programs only with an application ID, and GStream doesn't come with one:

1. Sign in at [discord.com/developers/applications](https://discord.com/developers/applications) and choose **New Application**. Its name is what Discord shows, so call it GStream.
2. Copy the **Application ID** from **General Information**. It is public, not a password.
3. Paste it under **Settings → Discord**.

Whoever builds GStream can include an ID by setting `GSTREAM_DISCORD_APP` at build time.

- **Texts** take placeholders such as `{title}`, `{series}`, `{code}`, `{artist}`, `{quality}` or `{remaining}`. Text in `[square brackets]`
  disappears if a value in it is missing.
- **Covers** are public addresses from databases your server knows (TMDB, TheTVDB, fanart.tv, Cover Art Archive, TheAudioDB, TVmaze).
  Discord loads them itself. Pictures from your server are never used.
- **Never sent:** server address, file paths, tokens, private links. Own texts and links are checked as well.
- **Hiding:** everything, per kind of media, single details, whole libraries, titles rated 18 and up, or "Keep it private for now".

## How it was tested

**On real hardware:** NVIDIA GeForce RTX 5060 Ti, three SDR displays with 60 and 165 Hz, Windows 11. All eight decoders,
playback of every generated format, deinterlacing, tone mapping of HDR10 to SDR, taskbar, equalizer (measured level).

**With a real Jellyfin 12.4 and generated files** (`scripts/test_server.py`): everything in the table, with accounts
without administrator rights, one of them without transcoding and remuxing.

**With the real Tor network and the public Jellyfin demo server:** exit confirmed by the Tor project's check service, sign-in,
pictures, films with seeking, WebSocket, switching on and off during playback. No connection of GStream went past Tor
(`scripts/connections.sh`). Windows proxy, routes, DNS, VPN and firewall were the same before and during it, and other
programs kept their direct connection.

**Waiting times,** direct play, median of three, with a line of 60 ms and 100 Mbit/s in front of the test server (`scripts/latency.py`),
films of 20 Mbit/s:

| In ms | Before | Now | Tor gateway before | Tor gateway now |
| --- | --- | --- | --- | --- |
| Start, MKV | 920 | 543 | 815 | 484 |
| Start, MP4 | 813 | 781–813 | 765 | 748 |
| Resume, MKV | 923 | 793–817 | 860 | 732 |
| Resume, MP4 | 825 | 720 | 780 | 653 |
| Jump far ahead | 650–664 | 340–350 | 608–657 | 299–385 |
| Jump back | 594–604 | 343 | 592–599 | 341–359 |

"Tor gateway" is the way films take in Tor mode without the Tor network behind it, which adds its own delay.

**Updates** (`scripts/test_update.py`): real processes in a portable folder with a test key and a local stand-in for GitHub. Update with
restart, a broken new version, a changed archive, a missing and a foreign signature. With real Tor connected, no request
reached the stand-in directly.

**With stand-ins:**
- Trakt uses the released plugin 33 on a real Jellyfin, but trakt.tv is replaced by a small local server (`scripts/test_trakt.py`).
- TorBoxfin 1.3.1.1 and Protonfin 1.3.0.1 are the released plugins, but TorBox and Proton Drive are replaced by small
  local servers (`scripts/test_plugins.py`). Relaying and redirects are both covered.
- Live TV uses an emulated HDHomeRun network tuner behind Jellyfin's own tuner driver: 1080i H.264, 576i MPEG-2, no signal,
  recording. No antenna, cable or satellite, and no encrypted channels.
- Tor outages are simulated by letting every connection fail. TorBoxfin and Protonfin through the Tor gateway use a stand-in
  for the network behind it, because the plugins run on this PC and Tor can't reach it.
- Discord is a stand-in on a named pipe that writes down what it gets (`scripts/discord.ps1`). The real Discord app was only
  asked with an invalid ID, which it refused as documented.
- AMD and Intel are covered by unit tests of the detection and the choice of the decoder only. They use the same D3D11VA
  path as NVIDIA.

**Symbols:** `scripts/symbols.py` measures on screenshots how far each symbol is from its center. All pages at 100, 125, 150 and
175 % interface scale stay within about one pixel. The Windows display setting itself wasn't changed, it leads to the same factor.

**3.0:** taste, filters and search with a real Jellyfin and Gelato, Seerr as a stand-in. Two PGS subtitles at once in the running player, VobSub and
text in the engine alone. Gapless on samples, gapless and fading with a real server. What needs hardware is in [TESTING.md](TESTING.md).

**3.2:** the real window without the test driver and with a pointer that stands still: the longest time without a visible change of the pet was 1.1 s
(12.9 s in 3.1.0), none behind another window, and 0.1 s after coming back it goes on. The page of an unreleased film with real data.

**3.1:** finding Seerr 3.5.2 and Gelato 0.26.32.0 on a real server behind a proxy. How evenly pets move with a pointer that stands still, in the window, in the studio, behind
another window and after minimizing (`scripts/pet_frames.py`): pictures are at most 2 ms late, and while walking there is one per refresh of a 165 Hz screen.

**Not tested:** controllers, notifications of Windows, requesting something in a real Seerr, a real Trakt account, an update from a real GitHub release and of a copy made by the installer, how Discord shows the status on a real profile, Tor in networks that block it, AMD and Intel graphics, HDR displays, a real tuner, real TorBox and Proton Drive accounts.
