# 0004 – Original first, conversion only on request

**Decision:** GStream asks for the original file and decodes it on this PC. The server converts only if the user
allows it, the account may use it, and there is a reason for it.

Many servers have no graphics card, and their owners switch transcoding and remuxing off. 0.2.0 reacted to every
playback problem by demanding a transcode, which such a server can only refuse ("no compatible stream").

- **Server's answer is advice.** Jellyfin denies direct play for files it hasn't probed yet (`.strm`) or for an
  external default subtitle, although the file itself can be fetched. `playback::decide` therefore judges with what
  libmpv reports about its own decoders. Permissions and bitrate limits of the account always apply.
- **Transcoding profiles** are only sent when conversion is wanted and permitted. Default per account: remux yes, transcode no.
  Choosing a lower quality is an explicit request for conversion.
- **Playback recovery** (`recovery.rs`) finds the cause of a failure and works through local, reversible steps: another
  hardware decoder, software decoding, another audio track, subtitles off, another version, a lifted local bitrate limit.
  It continues at the same position, says what helped, and changes no saved setting. If only the server could help, it says so.
  It never starts a conversion by itself.
- **Analyze & Optimize** uses what every account may read: `/Users/Me`, `/System/Info/Public`, playback info of samples.
  It names what it can't see, and saves its result per account on this PC. It changes nothing on the server.

**Consequence:** disc folders and codecs without a decoder don't play on a server that doesn't convert. GStream explains
this instead of retrying.
