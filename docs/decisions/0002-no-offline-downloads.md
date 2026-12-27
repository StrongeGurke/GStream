# 0002 – No offline downloads

**Decision:** GStream does not store videos or music on the PC.

- Files would have to be encrypted at rest to match how the app treats other private data. mpv would then need
  a custom stream protocol, which is a lot of code on the most fragile path, playback.
- Many Jellyfin libraries are backed by remote storage. A download would silently copy data the owner streams
  on purpose, and could be far larger than expected.
- Jellyfin lets administrators forbid downloads per user, and watched state would have to be merged after
  being offline. Both need real design, not a "save file" button.

The stream buffer lives in memory only. Reconsider when there is demand, with a size limit, explicit selection
and encryption from the start.
