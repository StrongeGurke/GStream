# 0006 – Discord status over the local pipe

**Decision:** GStream speaks Discord's documented local protocol (`discord-ipc-0` to `9`, `SET_ACTIVITY`) itself, in
one file.

- **Why not a library:** the protocol is a handful of frames, and the original `discord-rpc` is archived.
- **Why not the Social SDK**, which Discord recommends for new projects: it is a closed C++ library that signs users in and
  brings friends lists and voice chat. A status needs none of that. If Discord ends the local protocol, only `discord.rs` changes.
- **Application ID:** Discord requires one, and only a person can create it. GStream has no invented ID. Users enter theirs,
  or a build includes one through `GSTREAM_DISCORD_APP`.
- **Two halves:** `presence.rs` turns what is playing into an activity without any I/O and is tested as such. `discord.rs`
  only sends. Everything passes one check for private data, own texts included.
- **Covers** come from the public addresses the server lists for a title. Uploading pictures somewhere or showing the server's
  own address was never an option.
- **Quiet:** one update per four seconds at most, none while nothing changes. The time runs in Discord itself. Hiding is
  immediate. Without Discord it looks again every 30 seconds, only while something plays.

**Limits:** Discord decides what it shows. It may ignore the own name, and it hides buttons on one's own profile.
