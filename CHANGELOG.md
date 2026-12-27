# Changelog

## 0.2.0

**New**
- The island is now a dashboard: accounts, quick settings, devices, watch together, volume and queue open inside it
- "Detect & Optimize" checks graphics card, decoders and screens; profiles Power Efficient, Balanced and Quality
- Setup for the first start, which can be opened again from the settings
- Watch history, recommendations, language and subtitle preferences of your Jellyfin profile
- Libraries remember their sorting
- Settings for privacy and stored data, with a diagnostic report that leaves out private details
- Clear the data, remove only the app or uninstall everything from the settings
- Opening and closing transitions

**Better**
- About 100 MB less memory and video memory. More is released when the window is hidden for a while
- Less work for the processor while video controls are visible or a video plays minimized
- "Automatic" rendering quality is more economical on every graphics card
- Reduced motion and text size are taken over from Windows on the first start

**Fixed**
- Settings were cut off in narrow windows
- The mini player covered the last rows of a page
- Choosing a user on the sign-in page did not move on to the password
- The keyboard focus was invisible while the island was small

## 0.1.0

First release.

- Home, libraries, search, details, seasons, collections, playlists, favorites and people
- Video playback with GPU decoding (D3D11VA, NVDEC, Vulkan), HDR output, direct play first
- Subtitles and audio tracks, chapters, trickplay previews, skip intro and credits, up next
- Picture-in-picture, mini-player, statistics overlay, Windows media keys
- Music with queue, shuffle, repeat and lyrics
- Live TV with guide and recordings
- SyncPlay groups and remote control of and by other Jellyfin apps
- Sign-in with password or Quick Connect, several accounts, tokens in the Windows Credential Manager
- Per-user installer and portable version
