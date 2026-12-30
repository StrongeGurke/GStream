# 0013 Best version, two subtitles, songs without a gap

**Versions** (`source.rs`): the server lists all files, GStream gives points for what is known (decoder, lines of the screen, HDR,
languages, sound, limits, measured speed) and plays the first. Unknown counts as nothing. The reasons are shown. It never asks
for conversion, and a version picked by hand stays.

**Two subtitles:** checked with the bundled libmpv (0.42, `secondary-sub-*`): text, PGS and VobSub are drawn as second track at
the top, with their own delay, size and height. Pictures keep their font and color. Both places work with any mix.

**Songs without a gap:** the next song is appended to mpv's playlist 25 seconds ahead (`gapless-audio=weak`). Measured on
samples: two tones of 2 s give 4 s without silence. Between different sample formats Windows opens the output again, which can be
heard.

**Fading** needs two songs at once, and mpv plays one. So a second engine without a window opens the next song, waits, and takes
over while the volumes cross with constant power. Not with passthrough, where a receiver gets one untouched stream, nor in
exclusive mode, where the output can't be opened twice. GStream says so instead of offering it.

Only songs do any of this. Films, episodes, audiobooks and groups are opened as before.
