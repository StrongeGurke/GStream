# 0007 – Updates inside the app

**Decision:** GStream loads, checks and installs new versions itself. The source is GitHub Releases, the package is the
portable archive, for installed copies too.

- **Trust:** every release has `SHA256SUMS.txt` and an Ed25519 signature of it. The public key is part of the program
  (`assets/update.pub`), the private one a secret of the environment `release`,
  limited to tags `v*` (`docs/RELEASING.md`). The job that signs runs nothing of the repository. Checksums alone would come from the same place as the file
  and prove nothing. The signed name contains the version, so an old archive can't pose as a new one. Without a key
  in the build, updates are shown but not installed.
- **Why the archive and not the installer:** one way for both kinds, nothing to click, no elevation, and every step can be undone.
- **Steps** (`crates/app/src/update.rs`): load into `.update` next to the program, check signature and checksum, unpack, start the
  new program as helper. It waits for GStream to end, moves each old file to `.update/old`, puts the new one in place and
  starts it. Only when the new version has shown its window are the old files deleted. If anything fails, they all return and
  the old version starts with a note.
- **Interrupted halfway**, by a power cut for example: the next start finds the backup and restores it.
- **Not touched:** settings, sign-ins, caches and Tor data live elsewhere, unknown files in the folder stay.
- **Consent:** looking for versions can be switched off. Loading needs a click, or the switch "Get updates ready by themselves",
  which is off by default. Installing always needs a click.
- **Network:** the same client as everything else, so Tor mode and its kill switch apply. If the route changes, the download ends.
- **No admin rights:** if the folder isn't writable, GStream says so instead of asking for them.

**Limits:** versions up to 0.4.0 have no updater and need the installer once more. Files aren't signed for Windows, which is
separate from this and needs a paid certificate. A lost private key means that installed versions need the installer again.
