# Feature overview

State of 0.3.0, compared with the official Jellyfin web client and the server's API. Server administration is out of scope.

| Area | Works | Missing or limited |
| --- | --- | --- |
| Accounts | Password, Quick Connect, several servers and accounts, password and picture, language and subtitle preferences | Display preferences of the web client |
| Video | Direct play, remux and transcoding by permission, versions, chapters, timeline previews, media segments, next episode, speed, section repeat, picture saving, sleep timer | Disc folders need a converting server |
| Troubleshooting | Playback recovery, server analysis for every account, playback info | |
| Audio | Track choice, output device, exclusive mode, passthrough, downmix, loudness, bass and treble, delay | Full equalizer |
| Subtitles | Embedded and external, second track, style, delay, search and download through the server | Second track only for text subtitles inside the file |
| Library | Movies, shows, collections, playlists, people, genres, favorites, recommendations, history, statistics, filters, sorting | Editing metadata, deleting media |
| Music | Queue, shuffle, repeat, lyrics, instant mix, continues with similar music | Crossfade |
| Books | EPUB, CBZ, audiobooks, position shared with the web client | PDF, CBR, CB7, MOBI. Reading needs the download permission |
| Photos | Viewer, zoom, slideshow, videos | |
| Live TV | Channels, guide, recordings, timers | Not tested with a real tuner |
| Together | SyncPlay, remote control in both directions, volume, messages | |
| Windows | Media controls, picture-in-picture, reduced motion and text size | Taskbar progress, jump list |
| Interface | Home rows, poster size, scale, keyboard control | English only |

**Not planned:** offline downloads ([why](decisions/0002-no-offline-downloads.md)) · server administration ·
plugins that change the web interface, which no native client can run · deleting media files, which is too easy to regret.

## How it was tested

A real Jellyfin 12.4 with generated files (`scripts/test_server.py`) and accounts without administrator rights, one of
them without transcoding and remuxing. Not tested: AMD and Intel graphics, HDR displays, a real tuner.
