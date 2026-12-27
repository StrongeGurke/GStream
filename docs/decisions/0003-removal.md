# 0003 – Removing the app from within the app

**Decision:** GStream hands removal to the mechanism that installed it, and only deletes what it can name.

- Installed: starts Inno Setup's own uninstaller with `/WAITPID=<pid>` and, for a complete uninstall, `/PURGE=1`.
  The uninstaller runs `GStream.exe --wait <pid>` and stops if the app does not close within 30 seconds.
  Nothing is killed, and the registry entry and shortcuts go the regular way.
- Portable: a hidden `cmd.exe` waits in the same way and deletes the files listed in `local.rs`. Other files in
  the folder stay, and then the folder stays too. The path is passed as an environment variable, so special
  characters are harmless.
- `GStream.exe --reset` deletes settings, cache, log and all `GStream/*` credentials. Development builds refuse
  without `GSTREAM_PROFILE`, so tests can't wipe a real installation.
- If starting the removal fails, nothing has been deleted.
