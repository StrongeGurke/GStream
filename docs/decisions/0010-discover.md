# 0010 Titles beyond the library

**Choice:** streaming stays on the server. GStream shows what Gelato puts into Jellyfin's own API and adds nothing
of its own for playback. Requests go to Seerr. Without Seerr, popular titles come from Cinemeta.

**Why:** Gelato already answers search and playback, so GStream needs no addon protocol and no TorBox access, and
watch state stays on the server. TMDB would need an API key in a public program; Cinemeta needs none.

**Limits:** Cinemeta learns the IP address (through Tor in Tor mode) and can be turned off. A title from a list is
looked up on the server by name before it can play.
