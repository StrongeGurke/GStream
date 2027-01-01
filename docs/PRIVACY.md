# Privacy

GStream is a client for a Jellyfin server that you or somebody you know runs. The project runs no server of
its own. **Its developer receives nothing from the app:** no analytics, no crash reports, no identifiers, no
advertising.

This page describes GStream for Android and for Windows. The same list is in the app under
**Settings → Privacy**.

## What is kept on your device

| What | Where | Gone with |
| --- | --- | --- |
| Server address, user name, settings | the app's own files | uninstalling, or **Settings → Data** |
| Sign-in token | encrypted with the Android Keystore (Windows: Credential Manager). The password is not kept | signing out, uninstalling |
| Cover pictures | a cache with a size limit you choose | **Settings → Data**, uninstalling |
| A random device id and a device name | settings; the server lists devices by it | uninstalling |

Android's backup is switched off for GStream, so none of this is copied to a Google account.

The app asks for `INTERNET`, and for what music that goes on with the app out of sight needs:
`FOREGROUND_SERVICE`, `FOREGROUND_SERVICE_MEDIA_PLAYBACK` and `WAKE_LOCK`. None of these asks you anything.
The notification and lock screen show the title and cover of what plays, unless **Show titles** is off.
A file you pick yourself (a picture, a pet pack) is read through the system's file picker.

## What leaves your device

| To | What | When |
| --- | --- | --- |
| Your Jellyfin server | sign-in, what you browse, search and play, playback position, the device name (by default just "Android" or "Windows PC") | always: it is what the app is for |
| Seerr, if one runs beside your server | a sign-in with your Jellyfin account, searches, requests | found and connected by itself; **Disconnect** under Settings → Requests ends it |
| `image.tmdb.org` | requests for posters of titles that Seerr names | while Seerr is connected |
| Stremio's Cinemeta, `v3-cinemeta.strem.io` | requests for popular titles and, if chosen, what you type into the search | **Android: off until you switch it on** (Settings → Discovery). Windows: popular titles on |
| Tor network, `check.torproject.org` | the connections of the app | only with Tor mode on |
| A language model at an address you give | your questions to the pet's assistant | only if switched on |
| GitHub | a request for the latest version number | Windows only; can be switched off. Android is updated by the store |
| Discord on your PC | what is playing | Windows only, off until switched on |

Links such as a trailer, trakt.tv or "Report a problem" open in another app, and only when you press them.
What those services do is theirs: see their own privacy notices. Your server's operator can see what any
Jellyfin client does there.

## Questions

Open an [issue](https://github.com/StrongeGurke/GStream/issues), or report a security problem privately, see
[SECURITY.md](../SECURITY.md).
