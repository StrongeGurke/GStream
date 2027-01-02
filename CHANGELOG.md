# Changelog

## Unreleased

**Everywhere**
- English is the language on a fresh installation, whatever the system speaks; what you choose or had stays
- Scrolling is quicker, with a new **Scroll speed** setting (Settings → Interface). The finger moves a page exactly as before, only the roll after it and the wheel go further

## Android 1.0.0 (early access)

The first version for Android, as a pre-release: `android-v1.0.0`.

- GStream on Android 8 and newer, with the same video engine (libmpv) and its own interface for the hand
- The island at the bottom: a dock that grows into search, libraries and account
- A swipe over a row of covers goes sideways or up and down, by how the finger moves
- Music and a small film in a bar above the dock
- Sign-in kept in the Android Keystore, the back gesture, system bars and keyboard taken care of
- Music plays on with the app in the background, with controls in the notification, on the lock screen and on headsets
- The back gesture shows the page it leads to while your finger is still on the screen
- A cover stays the same picture on its way to the title page
- A quick flick goes its whole way also while the app is busy

## 3.6.0

**Seerr connects itself**
- GStream finds the Seerr of your server and signs in there with your Jellyfin account. No question, no password. You only hear about it if it didn't work
- A sign-in to Seerr that has ended is renewed the same way
- If you said "Not now" before or press **Disconnect**, it stays that way until you connect it in **Settings → Requests**

**Search**
- What you most likely mean is on top, large, with **Play**. Enter opens it straight from the search field

**Player**
- Pointing at *Next* shows which episode that is, with its picture
- The new **Queue** button lists what plays, so you can switch to another episode without leaving the video

## 3.5.0

**Covers that move**
- A cover you click flies into its place on the title page, and back when you go back. Turn around half way and it turns around
- The title page comes into focus behind it, and its title, facts and buttons follow each other in. Empty and error pages rise into place
- With reduced motion, everything is simply there

**Thumbs**
- Thumbs up and down are now kept by your server, so they are the same everywhere you sign in. They fill up when chosen, the other one steps back, and a second click takes it away
- If the server can't save it, you are told and the thumb goes back. **Undo** takes back the server's thumb as well
- Favorites and watched marks now go back too when the server refuses them

**Watching**
- After three episodes without any input the next one waits for you: **Settings → Playback → Ask whether you are still watching**
- Going on where you left off starts five seconds earlier

## 3.4.0

**Who asked for it**
- The page of a film or series shows who asked for it in Seerr, with their picture, and who approved it, or that it was approved as it was asked. Also on the page of a title that isn't out yet
- Only what Seerr records is shown: no address, no name that was never given, no approver nobody was. An entry of Gelato that nobody asked for says so
- For everybody who connected Seerr in GStream. As in Seerr itself, the requests of others need the right **View Requests** there (administrators and request managers have it); without it you see your own

**Watching and listening**
- **Shuffle all** in music libraries plays everything in random order and goes on for as long as you listen
- **Remove from this row** takes a title off *Continue watching* or *Next up*. Nothing changes on the server, and it is back once you watch on
- Groups that watch together show everybody with their picture

**Privacy**
- New installations don't tell the server this PC's name any more, and you can give the device a name of your own. Existing installations keep their setting
- Other servers no longer learn which version of GStream you use
- **Settings → Privacy** lists where else GStream connects and what is on

## 3.3.0

**Motion that stays in one piece**
- The ring around your picture travels with it instead of waiting at the destination. The bar under it stays back while the picture crosses it, and closing with the keyboard returns the focus to the picture
- Titles, numbers and tabs of the libraries turn into each other without cut edges, also when you switch quickly. The covers below no longer float in as if the page had been loaded again
- The highlight of the navigation never hides a word on its way, and buttons, chips and tabs give way under your finger and spring back

**Loading**
- Poring waits for one thing at a time: a short load no longer borrows the time of the one before, and it only pops when what you waited for has arrived, not when you leave the page

**Your own rows on Home**
- Filter a library, for example to unwatched anime, and choose **Keep on Home**. The view becomes a row of the home page that stays current. Up to 12 per account, removed under **Choose the rows**

**Smaller things**
- The player says at which time of day the film will be over, also at other speeds
- A click outside of a menu of the island only closes it, and no longer opens what lies beneath
- The title of the list of all libraries is translated

## 3.2.0

**Films that aren't there yet**
- A film that isn't released leads straight to its page with the day it comes out and a button to request it. Nobody looks for sources any more, which only found something else
- This also holds where Gelato has an entry for it and Seerr calls it available because of that. Such entries say **Not released yet** and have no play button
- Not found, not released, no confirmed source, a search that failed, requested, on its way and partly there are different things now, and are told apart
- Only what is certainly the same title is opened by itself: a number of TMDB or IMDb decides, otherwise kind, name and year have to be equal. Something similar in your library is offered, never opened

**Requests**
- The paper plane leaves its button, flies into the Dynamic Island and turns into a ring, then a check or the reason why not
- Nothing can be requested twice, wherever the button is
- Connecting Seerr is recommended once: in the setup, or on the home page after the update. **Not now** is kept, for every account on its own

**Search**
- Every title from outside says who knows it: Seerr, the public catalogue or both. How many each source found stands above the results
- Your server failing no longer hides what Seerr has found

**Pets**
- The pet breathes while it rests, and has shorter breaks. Before, it could stand still for up to 14 seconds unless the pointer moved
- Behind another window it stops, and goes on where it was
- **Poring** keeps you company while something loads

**Everywhere**
- Going from one library to another, the title turns into the next, the number rolls up and tabs follow
- **More like this** and **Less like this** are buttons on every film and series, and on covers you point at

**Fixed**
- Descriptions no longer show HTML such as `<br>`

## 3.1.0

**Search the settings**
- A field at the top of the settings finds every setting, by its name, its description or other words for it, in all four languages and with small typos. `Ctrl+F` or `/` starts it, arrows and Enter choose, Escape clears it
- A hit opens the section, scrolls to the setting and marks it for a moment

**Seerr and Gelato**
- Your Seerr is found under the usual names beside your Jellyfin server too, for example `request.example.com` next to `media.example.com`, not only on port 5055. Nothing of you is sent while looking, and nobody else's domain is asked
- Connect Seerr with one click and without a password, through Quick Connect of your server. Needs a Seerr that offers it; the password still works
- An error page of a proxy or a refused sign-in no longer says something about Gelato

**Pets**
- Pets walk smoothly without the mouse moving, and go on when another window is in front. They stop while GStream is minimized and continue where they were
- They glance at the pointer only when it stays close, instead of flipping to every side
- Carrying and throwing feel like weight: a small crouch before they come up, a throw that falls, bounces and slides, and dust, a ring or sparks where they hit, as strong as the hit
- *Sleep 5* and the jumps are gone. Poring still hops

**Motion**
- Buttons and switches give way softly, symbols turn into each other, numbers roll, and the edge of a cover catches light at the pointer. **Reduce motion** turns all of it off

**Fixed**
- The first message after a start could be in English

## 3.0.0

**Pets are real pixel art now**
- Three cats with 56 animations each, and Poring. They walk, run, sleep, wash, meow, eat, jump, hiss when shaken, and sit down before they lie down
- **Pet Studio** (Settings): watch every animation, try a pet before you take it, choose what it does on its own, size, speed and effects
- Add packs of your own and remove them. The format is in [docs/PETS.md](docs/PETS.md)
- Poring comes along when you choose **Play together**
- The drawn animals, their coats and accessories are gone. Your choice becomes the closest new pet

**Discover**
- Suggestions follow what you watch, like and mark as favorite, worked out on your PC. New rows: new in your library, more with people you like, hidden gems, requested
- Right-click a title → **Suggestions**: more or less like this, not interested, hide, already watched, hide a genre. With undo
- A **Discover** page with filters for genre, decade, resolution, HDR, audio language, watched and availability
- Every title from outside says whether it is in your library, comes through Gelato, was requested or can be
- Choose and order the rows of the home page under **Settings › Discovery**

**Search**
- Your library, Gelato and Seerr in one search. Every title once, each source as soon as it answers
- Stremio's public catalogue can join in, off by default

**Player**
- Titles with several versions: GStream picks the one that suits your screen, graphics card, languages and connection, and says why
- Two subtitles of any kind, pictures (PGS, VobSub) included, with their own delay, size and distance
- Playback info with more details, which tells unknown from zero, and a report to save
- A version picked on the page of an episode is the one that plays

**Music**
- Songs follow each other without a gap
- Optional fade between songs, 1 to 12 seconds

**Windows**
- Menu of the taskbar button with titles to go on with
- Xbox and PlayStation controllers
- Optional notifications for updates, arrived requests and new titles

## 2.1.0

**Gelato and Seerr are optional**
- GStream checks whether your server has [Gelato](https://github.com/lostb1t/Gelato) and whether [Seerr](https://seerr.dev) answers, and says what they would add. **Don't show again** turns the note off
- Without them nothing is missing from the library, and no rows offer what couldn't be played or requested
- **Settings › Requests** shows the state of both, with **Check again**. A Seerr beside your server is found by itself

**Loading**
- One animation everywhere: dialogs, buttons at work, covers on their way and rows still to come

**Fixed**
- Another account on the same PC no longer uses the Seerr sign-in of the one before
- Searching with an ended Seerr sign-in no longer spins for ever, and offers to sign in again
- One broken entry no longer empties a whole row of popular titles, and a failed row is loaded again with the page

## 2.0.0

**Home**
- New rows: Recommended for you, Trending now as a top ten, Because you watched, rows for your favorite genres, popular films and series, top rated you haven't seen, coming soon and watch again
- Rows also show titles your server doesn't have yet. With the [Gelato](https://github.com/lostb1t/Gelato) plugin they can be streamed, otherwise requested
- The **Libraries** and **Latest** rows are gone. Libraries stay in the navigation at the top

**Streaming and requests**
- Search finds what Gelato offers. While sources are looked for, an animation says so
- Nothing found? **Request it** through [Seerr](https://seerr.dev), connected under **Settings › Requests**
- Without Seerr, popular titles come from Stremio's public catalogue. It can be turned off

**Biscuit**
- A third theme: warm brown, dog ears on the navigation, bones and tennis balls, and a puppy

**Pets**
- AMOLED has a new companion, Lumi the jellyfish. Each theme brings its own animal, or pick one yourself
- Carried pets swing, stretch and trail their ears and tails. Throw them, they bounce
- Double-click or scroll over them for a trick, stroke them, or shake them until they are dizzy

## 1.2.0

**Subtitles**
- Long lists scroll and can be searched: subtitle and audio languages, and the tracks in the player
- **None** above **Any** turns subtitles off for your account

**Pets**
- Drawn to look round: light, shade, a shadow on the ground, and the face turns towards the pointer
- Cat, bunny, dog, fox and panda, with three characters from calm to playful
- New animations: stretching, yawning, washing, jumping, waving and playing with a ball of yarn
- More coats (sakura pink, calico, siamese) and accessories (scarf, flower, headphones, party hat)

**Nekora**
- Pinker, with cat ears on the navigation, paws in switches and spinners, paws and hearts on the background and from every click. **Cat effects** under Settings › Interface turns them off

**Security** (Settings › Security)
- App lock with a PIN: at start, with Ctrl+L, after idle time or when minimized
- Only encrypted connections outside the home network
- Hide the window from screenshots and screen sharing
- Sign out, or delete artwork and log, when closing

## 1.1.0

**Nekora**
- A second theme next to AMOLED: plum black with pink and lavender, under Settings › Interface. AMOLED stays the default and looks as before

**A cat**
- A small black and white companion, with its own look in Nekora. It blinks, walks a little, naps, dances to music and reacts when you pet it
- Its menu (click it, or Ctrl+P) has shortcuts, status and a hint about the open page
- Name, coat, eyes, accessory, size, place and behaviour are yours to change, and it can be sent away. Stands still with "Reduce motion"
- Optionally it answers questions through a model on your PC, an OpenAI-compatible service or a program you name. Off by default

**Updates**
- A new version shows a notification with an Update button: download, signature check, installation and restart in one click

**Problems and privacy**
- **Report a problem** builds a message with optional, cleaned diagnostics, shows all of it and opens GitHub, Telegram, Signal or mail when you say so
- Settings can be exported, without accounts, keys or tokens

**Security**
- Releases carry a build provenance attestation from GitHub, besides the signature
- Dependencies are checked for known vulnerabilities on every change and weekly
- Updated zbus (RUSTSEC-2026-0724, only part of non-Windows builds)

## 1.0.0

The first stable release.

- **Easier to install**: one download button, or one line in PowerShell that downloads, checks and installs
- **Smoother**: menu entries, rows, text fields, the Live TV guide, the letter bar and the home page fade instead of jumping
- **Safer**: links from your server's metadata only open if they are web addresses
- Release builds use pinned build tools, and vulnerabilities can be reported privately

## 0.5.0

**Watch together**
- Groups show their members, their state and, if the server lets your account see it, the title and position. "Join and synchronize" takes you straight into what the others watch, without looking for it
- Running groups also appear on the home page
- A title you can't open, or a closed player, no longer makes the others wait. "Watch along" brings you back, and after a lost connection GStream returns to the group

**Stupid Mode**
- Explains settings, errors and technical words in absurdly simple language, in all four languages. Off by default, under Settings › Interface and in the setup. The plain text stays a click away, and about privacy and safety it stays on screen

**Updates**
- GStream updates itself: one click loads the new version, checks its signature and checksum, installs it and starts again. If anything goes wrong, the old version comes back. For installed and portable copies, without administrator rights
- **Settings → Updates** shows every version with its changes. Nothing is loaded without a click, unless you switch on "Get updates ready by themselves"
- In Tor mode updates go through Tor, and the kill switch applies to them

**Trakt**
- Settings page for the Trakt plugin of your server: connect and disconnect, what is sent and taken over, libraries, import and export with status and schedule. Changing these needs an administrator, that is a rule of the plugin
- Rate titles on Trakt and see its recommendations, with any connected account

**Faster**
- Films start and resume sooner, and jumps on the timeline take about half as long, with and without Tor mode

**Reliability**
- Failed updates retain their rollback backup until the previous version can be restored

**Changed**
- Tor mode has a look of its own: an onion that fills layer by layer while connecting, the way to your server and the state of the kill switch

## 0.4.0

**Playback**
- Plays files that plugins such as TorBoxfin and Protonfin relay through the server, in original quality and without conversion. "Analyze & Optimize Server" recognizes them
- Equalizer with ten bands, preamp, protection against distortion, 14 presets and your own. It replaces bass and treble, whose settings are carried over
- The second subtitle track also works with external files and stays on for the next episode
- Interlaced broadcasts are deinterlaced to their full frame rate
- Live TV says when a tuner delivers no picture, and a failure no longer hides in the mini player

**Tor and Discord**
- Tor mode: everything GStream loads goes through the Tor network, including films, pictures and redirects. With a kill switch, a check that Tor really works, and no changes to Windows or other programs
- Discord status for movies, series, music and live TV, with own texts, templates, covers, links and a preview. Off by default, needs your own application ID. Titles, details and whole libraries can stay private

**New**
- German, French and Spanish interface. New installations follow Windows
- PDF books and CBR comics
- Edit collections: add and remove titles, name, description, order and picture
- Names for watch-together groups can be chosen and changed
- Playback progress on the taskbar button

**Fixed**
- Every symbol is centered by its real shape, at any scale
- A second subtitle track that fails no longer takes the main one with it
- The server analysis checks whether you can seek in repackaged files
- The player stayed open after the last title of a watch-together group
- Creating a watch-together group emptied the queue, so there was nothing to share

## 0.3.0

**Playback**
- Plays originals from servers that don't convert at all. Files are decoded on this PC, and "The server can't deliver a compatible stream" no longer appears just because transcoding is off
- Server conversion only with your permission and only if the account may use it. Choosing a lower quality counts as permission
- Playback recovery: finds the cause of a failure, tries other decoders, audio tracks, subtitles or versions, continues at the same position and tells you what helped. It never changes settings or starts a conversion by itself
- "Analyze & Optimize Server" for every account: version, permissions, limits, libraries, test files, connection and decoders, with a clear result
- Second subtitle track, repeating a section, saving a picture, sleep timer
- Choose the sound output, exclusive mode, bass and treble; font, weight and outline of subtitles

**Search**
- Results appear while others are still loading, movies and shows first. Outdated requests are cancelled, recent ones remembered

**Look and feel**
- Menus, dropdowns and dialogs grow out of what you clicked and shrink back into it
- Highlights of tabs glide, pages and lists move in from where you came from
- All of it respects reduced motion

**New**
- Reader for EPUB books and CBZ comics, with chapters, double pages and reading direction. The position is shared with Jellyfin's web client
- Audiobooks continue where you stopped
- Photo viewer with zoom and slideshow
- Playlists: rename, publish, reorder by dragging, remove, delete. Collections: remove titles, delete
- More filters (in progress, series status, 4K, subtitles, rating, tags, audio language) and sort orders, "Surprise me"
- Statistics about what you watched and listened to
- Change your password and profile picture, and more preferences of your Jellyfin profile
- Similar music keeps playing when the queue ends
- Choose the rows of the home page and the size of posters
- Volume of other devices and messages to them, names for watch-together groups

**Fixed**
- Sign-in details were cut off at the first comma when the engine fetched a file from some servers
- A broken audio track could keep a video from starting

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
