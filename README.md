<p align="center">
  <img src="assets/logo-full.png" alt="GStream" width="300">
</p>

<p align="center"><b>A fast, native Jellyfin client for Windows, written in Rust.</b></p>

<p align="center">
  <a href="https://github.com/StrongeGurke/GStream/releases/latest">Download</a> ·
  <a href="CHANGELOG.md">Changelog</a> ·
  <a href="https://github.com/StrongeGurke/GStream/issues">Report a problem</a>
</p>

![Home in GStream](docs/images/home.webp)

No browser engine inside: the interface is drawn on the GPU, and video goes straight from the decoder to
the screen. True black for OLED displays, with a navigation island that grows, shrinks and shows what is playing.

| Search | A title | Player with its queue |
| --- | --- | --- |
| ![Search with the top result](docs/images/search.webp) | ![Details of a movie](docs/images/detail.webp) | ![Player with the list of episodes](docs/images/player.webp) |

**Android (early access):** [GStream for Android 1.0.0](https://github.com/StrongeGurke/GStream/releases/tag/android-v1.0.0), see [docs/ANDROID.md](docs/ANDROID.md).

## Install

**[⬇ Download GStream for Windows](https://github.com/StrongeGurke/GStream/releases/latest/download/GStream-setup-x64.exe)**,
then run it. No administrator rights needed.

Or paste this into PowerShell. It downloads the newest release, checks it, installs and starts it:

```powershell
irm https://raw.githubusercontent.com/StrongeGurke/GStream/main/install.ps1 | iex
```

On first start GStream connects to your Jellyfin server, checks your graphics card and suggests settings.
It updates itself under **Settings → Updates** (0.4.0 and older need the installer once more).
There is also a portable zip in the [latest release](https://github.com/StrongeGurke/GStream/releases/latest):
unpack it and start `GStream.exe`.

The files are not code-signed yet, so Windows SmartScreen may warn on first start. You can compare the
download with `SHA256SUMS.txt` in the release.

**Requirements:** Windows 10 (1809) or later, 64-bit, and a GPU with DirectX 12. Tested with Jellyfin 12.4.

## Features

**Video**
- Plays the original file and decodes it on your PC, even if your server has transcoding and remuxing switched off
- Plays what plugins such as TorBoxfin and Protonfin relay through the server
- **Playback recovery** finds out why something doesn't play, tries what this PC can do about it and tells you what helped
- **Analyze & Optimize Server** checks what your account may do and picks matching settings, without administrator rights
- GPU decoding through D3D11VA, NVDEC or Vulkan, with software decoding as fallback
- **Detect & Optimize** asks the graphics driver what it can decode and picks a profile: Power Efficient, Balanced or Quality
- HDR output, high-quality scaling, optional NVIDIA and Intel driver upscaling
- Picks the best of several versions for your screen, graphics card, languages and connection, and says why
- Audio and subtitle tracks, two subtitles at once, pictures included, style and delay, playback speed, chapters, sleep timer
- Ten band equalizer with presets
- Timeline previews, skip intro and credits, next episode with a preview, the queue over the video
- Picture-in-picture, mini-player, playback statistics

**Library**
- Movies, shows, music, collections, playlists, people, genres, favorites
- Reader for books (EPUB, PDF) and comics (CBZ, CBR), audiobooks, photos with slideshow
- Recommendations, watch history, statistics
- Search that puts what you mean on top, sorting and filters, resume, watched state, editing of playlists and collections
- Music queue with shuffle, repeat and lyrics, songs without a gap or fading into each other
- Live TV with guide and recordings

**Together and everywhere**
- SyncPlay groups
- Control other Jellyfin apps, or let them control GStream
- **Trakt** through the plugin of your server: settings, sync, ratings and recommendations
- Windows media keys, media overlay, taskbar progress and menu, optional notifications
- Xbox and PlayStation controllers
- English, German, French and Spanish
- Several servers and accounts

**Beyond your library**
- Rows like in a streaming service, in your order, with suggestions worked out on your PC. Tell it what you like and what to hide
- A Discover page with filters, and one search for your library and beyond
- Streams what the [Gelato](https://github.com/lostb1t/Gelato) plugin finds, and requests the rest through [Seerr](https://seerr.dev), which connects by itself. Both are optional server-side additions

**Yours**
- Three themes: AMOLED true black, Nekora in pink with cat ears, Biscuit in brown with dog ears
- A search for the settings that also understands other words, like *GPU* or *cat*
- Films that aren't out yet show their day and can be requested, instead of playing something else
- A pixel art cat, or Poring, that you can carry, throw and play with. The Pet Studio shows every animation and takes [packs of your own](docs/PETS.md). It has shortcuts and status, and can ask a local or online model, if you turn that on
- An app lock with a PIN

**Private if you want**
- **Tor mode** sends everything GStream loads through the Tor network, films included. A kill switch keeps it offline while Tor doesn't work. Other programs aren't touched
- **Discord status** with your own texts, templates and covers. Off by default, never with your server's address

**Light on your PC**
- No drawing while nothing moves, no background service
- Artwork leaves memory when the window is hidden, the player when nothing plays
- Respects reduced motion and text size from Windows

The defaults are meant to be right: GStream picks the decoder and the rendering quality for your graphics
card. Everything can be changed under **Settings → Video & GPU**.

### What it does not do

- Windows only for now.
- No offline downloads and no server administration.
- GStream decodes video but converts nothing. A lower quality for slow connections needs a server that may transcode.

The full list is in [docs/FEATURES.md](docs/FEATURES.md). GStream is developed by StrongeGurke. It was built on an NVIDIA GPU; AMD and Intel use the same D3D11VA path but have
not been tested yet, and neither have HDR displays and controllers ([what was tested](docs/TESTING.md)). Live TV was tested with an emulated tuner only. Reports are welcome.

## Android

The same app from the same code, out as an **early-access** pre-release of its own (`android-v…`), apart from
the Windows releases. It is not a stable version and has mostly been tried in emulators. It has no built-in pet, and popular titles from Cinemeta are off until switched on. What
works, what was checked how, and how to build it: [docs/ANDROID.md](docs/ANDROID.md).

## Shortcuts

| Key | Action | Key | Action |
| --- | --- | --- | --- |
| `Space` / `K` | Play, pause | `Ctrl+F` or `/` | Search |
| `←` `→` / `J` `L` | Seek | `Ctrl+H` | Home |
| `↑` `↓` | Volume | `Ctrl+,` | Settings, `Ctrl+F` there searches them |
| `M` | Mute | `Esc`, `Backspace`, `Alt+←` | Back |
| `F` / `F11` | Fullscreen | `N` / `B` | Next, previous |
| `C` / `A` | Next subtitle, audio track | `S` | Skip intro or credits |
| `G` / `H` | Subtitle delay | `[` / `]` | Speed |
| `P` | Picture-in-picture | `I` | Statistics |
| `R` | Repeat a section | `T` | Save the picture |
| `Ctrl+P` | Menu of the pet | `Ctrl+L` | Lock (with a PIN set) |
| `Ctrl+Z` | Take back what you said about a title | | |

## Privacy

GStream talks to your Jellyfin server and, if update checks are on or you install an update, to GitHub. There is no
telemetry. For rows of popular titles GStream loads lists and posters from Stremio's Cinemeta (on Windows; on Android only once switched on), which you can turn off under
**Settings → Discovery**. Your search terms only go there if you allow it in the same place. Suggestions are worked out on your PC. GStream looks for a Seerr beside your Jellyfin server, at a handful of addresses on your own domain and without sending anything of you, and connects it with your Jellyfin account through Quick Connect. **Disconnect** under **Settings → Requests** turns that off. In Tor mode both go through the Tor network, and check.torproject.org confirms that it works. The Discord status is
handed to the Discord app on your PC, if you turn it on.
The pet's assistant is off until you turn it on; then your questions go to the model you chose. **Report a problem**
opens GitHub, Telegram, Signal or your mail program and sends nothing by itself. What both cover and what not is in [docs/FEATURES.md](docs/FEATURES.md#tor-mode). Access tokens are kept in the Windows Credential Manager and never written to the log. Passwords
are not stored.

Settings are in `%APPDATA%\GStream`, image cache and log in `%LOCALAPPDATA%\GStream`.

**Settings → Data** shows what is stored and clears it. From there you can also remove only the app, or the app
with everything it has stored. The diagnostic report for bug reports leaves out names, addresses and ids, and you
see it before you share it.

## Build

You need [Rust](https://rustup.rs) 1.96 or later and a C compiler, which the Visual Studio build tools include.

```powershell
./scripts/fetch-mpv.ps1        # pinned libmpv, checksum verified
cargo run -p gstream           # development build
cargo test --workspace
./scripts/package.ps1          # installer and zip, after: cargo build --release -p gstream
```

The cats aren't in the repository because of their licence, so your own Windows build has Poring alone ([why](docs/PETS.md)).

`package.ps1` needs Python 3 and [Inno Setup 6](https://jrsoftware.org/isinfo.php). How the parts fit together is described in
[docs/ARCHITECTURE.md](docs/ARCHITECTURE.md) and
[docs/decisions/0001-stack.md](docs/decisions/0001-stack.md).

## License

[MIT](LICENSE). GStream uses libmpv (LGPL) and other open-source components, see [THIRD_PARTY.md](THIRD_PARTY.md).
GStream is an independent project and is not affiliated with Jellyfin. Screenshots show content from the public
Jellyfin demo server.
