# Testing by hand, and what was tested on what

Automated tests: `cargo test --workspace`. With the engine and a disposable real server: `scripts/test_server.py`, then
`cargo test --workspace -- --ignored`. `scripts/test_gelato.py` adds Gelato, a stand-in for Seerr and a history to make
suggestions from.

## Compatibility

| | Tested | How |
| --- | --- | --- |
| Windows 11, NVIDIA RTX 5060 Ti, SDR displays | yes | Everything below |
| Jellyfin 12.4 | yes | Real server, generated media |
| Gelato 0.26.33.0 | partly | Real plugin, stand-in addon. 0.26.32.0 recognized on a real server |
| Seerr 3.5.2 | partly | Found, signed in to through Quick Connect and searched on a real server. Requesting with a stand-in that answers like its API |
| Cinemeta | partly | Real answers for popular titles and search, seen once by hand |
| AMD and Intel graphics | **no** | Unit tests of the choice of decoder. Same D3D11VA path |
| HDR displays | **no** | Tone mapping to SDR only |
| Xbox and PlayStation controllers | **no** | Unit tests of the mapping. No controller was at hand |
| Notifications of Windows | **no** | Their XML is checked by Windows' own parser; none was shown |
| Taskbar menu | partly | Written and removed through the shell; not clicked |

Android is listed on its own in [ANDROID.md](ANDROID.md), with what CI checks and a checklist for a real
device.

Reports about the bold rows help most. Attach **Playback info → Report…**.

## Steps

**Graphics and HDR (AMD, Intel, NVIDIA)**
1. Settings → Video & GPU → Detect. Note the decoders it lists.
2. Play H.264, HEVC 10-bit and AV1. Press `I`: *Decoder* should say `d3d11va (GPU)`, *Dropped* stay near 0.
3. With HDR on in Windows, play an HDR10 film: *Color range* is `HDR (PQ)` and *Output* too. Turn HDR off: *Output* is SDR and
   colors look natural.

**Versions:** open a title with several files. The menu of the player → Version shows the reasons. Pick another one, then *Best version*.

**Two subtitles:** choose one at the bottom, another at the top. Try PGS with PGS, PGS with text, and change delay, size and distance.

**Music:** play an album made without pauses. No click or silence between songs. Set *Fade songs into each other* to 6 s: both songs
sound. Pause in the middle, change the volume, seek, skip. Then turn on exclusive mode: the setting explains why it can't fade.

**Controller:** connect it while GStream runs. Reach every page, open a menu, play a film, seek, get into the controls with Menu and
back with B. Put another window in front: GStream must not react.

**Taskbar menu:** pin GStream, right-click it. *Continue watching* opens the title in the running window. Set a PIN: titles disappear.

**Notifications:** Settings → Windows → turn on, *Show one*. Put another window in front and add a film to the library: one message after
about two minutes.

**Pets:** drag, throw softly and hard, against every edge, shake, stroke, leave it alone for two minutes with a pointer that stands still, minimize and
restore. In a debug build `scripts/pet_frames.py target/drive/pet` tells how evenly it moves. In the studio add a pack, use it, remove it.

**Search of the settings:** Ctrl+F, `HDR`, Enter: the row is in view and marked. Try a setting that is hidden, such as *Lock when idle* without a PIN.

**Seerr:** press *Connect*, then *Disconnect* and restart: it stays disconnected. With a fresh profile it connects by itself. Stop the stand-in between finding and signing in: the card on Home says so. Then connect with a password.

**Unreleased films:** open one from *Coming soon* and from the search. Both show the day and *Request movie*, and nothing searches for sources.

**Island:** request something with a stand-in (`scripts/test_gelato.py`, search for `wish`). *Wish Refused* shows how a refusal looks.

**Tor mode:** turn it on, then use Discover, the search with Seerr, music with fading. `scripts/connections.sh HOST` must show no
connection past the Tor gateway.
