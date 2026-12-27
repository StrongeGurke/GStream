# Feature overview

State of the current code, compared with the official Jellyfin web client and the server's API. Server administration is out of scope.

| Area | Works | Missing or limited |
| --- | --- | --- |
| Accounts | Password, Quick Connect, several servers and accounts, password and picture, language and subtitle preferences | Display preferences of the web client |
| Video | Direct play, remux and transcoding by permission, versions, chapters, timeline previews, media segments, next episode, speed, section repeat, picture saving, sleep timer | Disc folders need a converting server |
| Troubleshooting | Playback recovery, server analysis for every account, playback info. Files relayed by TorBoxfin and Protonfin | |
| Audio | Track choice, output device, exclusive mode, passthrough, downmix, loudness, ten band equalizer with preamp and own presets, delay | No equalizer with passthrough |
| Subtitles | Embedded and external, second track, style, delay, search and download through the server | Image subtitles can't be the second track. No teletext, the engine has no decoder for it |
| Library | Movies, shows, collections, playlists, people, genres, favorites, recommendations, history, statistics, filters, sorting | Editing metadata other than that of collections, deleting media. Name, description, order and picture of a collection need an administrator, that is a rule of the server |
| Music | Queue, shuffle, repeat, lyrics, instant mix, continues with similar music | Crossfade |
| Books | EPUB, PDF, CBZ, CBR, audiobooks, position shared with the web client | CB7, MOBI. PDF without search and outline. PDF and CBR with a password, CBR in several parts or with RAR 7 compression. Reading needs the download permission |
| Photos | Viewer, zoom, slideshow, videos | |
| Live TV | Channels, guide, recordings, timers, deinterlacing | Not tested with a real tuner |
| Together | SyncPlay with named groups, remote control in both directions, volume, messages | Renaming only while alone in the group, the server has no command for it |
| Windows | Media controls, taskbar progress, picture-in-picture, reduced motion and text size | Jump list |
| Interface | English, German, French, Spanish, home rows, poster size, scale, keyboard control | Translations not yet reviewed by native speakers. Titles, descriptions and track names come from the server in its language |

**Not planned:** offline downloads ([why](decisions/0002-no-offline-downloads.md)) · server administration ·
plugins that change the web interface, which no native client can run · deleting media files, which is too easy to regret.

## How it was tested

**On real hardware:** NVIDIA GeForce RTX 5060 Ti, three SDR displays with 60 and 165 Hz, Windows 11. All eight decoders,
playback of every generated format, deinterlacing, tone mapping of HDR10 to SDR, taskbar, equalizer (measured level).

**With a real Jellyfin 12.4 and generated files** (`scripts/test_server.py`): everything in the table, with accounts
without administrator rights, one of them without transcoding and remuxing.

**With stand-ins:**
- TorBoxfin 1.3.1.1 and Protonfin 1.3.0.1 are the released plugins, but TorBox and Proton Drive are replaced by small
  local servers (`scripts/test_plugins.py`). Relaying and redirects are both covered.
- Live TV uses an emulated HDHomeRun network tuner behind Jellyfin's own tuner driver: 1080i H.264, 576i MPEG-2, no signal,
  recording. No antenna, cable or satellite, and no encrypted channels.
- AMD and Intel are covered by unit tests of the detection and the choice of the decoder only. They use the same D3D11VA
  path as NVIDIA.

**Not tested:** AMD and Intel graphics, HDR displays, a real tuner, real TorBox and Proton Drive accounts.
