# Selected references

What GStream took from the [UI Catalogue](https://github.com/Bryancez/ui-catalogue-claude) and why. The catalogue is a source of
ideas, not of templates: GStream reuses principles, never pictures, code or branding. The designs belong to the people and companies
named here. App screens belong to the company that makes the app.

**How to use the catalogue:** it is about 15 GB, so never clone it. Load `data/designs.jsonl` and `data/screens.jsonl` alone, filter
them with a short script, then fetch only the few files a hit names (`media.poster` for a video, or the video for its motion). Paths
are relative to `https://raw.githubusercontent.com/Bryancez/ui-catalogue-claude/HEAD/`. The ID of a screen is the app's ID and the position.

## Built

| Reference | By | What is good about it | In GStream |
| --- | --- | --- | --- |
| [Spotify web](https://pixlpin.com/apps/spotify-web) `01M80NDTT5K64NEV2EC8JQ0J53` #37, search results | Spotify | One large *Top result* before the rows: most searches are for one thing | 3.6.0, `ui/search.rs` `top_result` |
| [Apple Music web](https://pixlpin.com/apps/apple-music-web) `01M89ZPMTBVBVWRW9BSE354GEB` #77, search results | Apple | The same idea across kinds: an artist, an album or a song can be on top | 3.6.0, `best` looks at films, shows, people, artists, albums and collections |
| [Dark Command Palette and Global Search Modal](https://x.com/huge_icons/status/1997550874122703032) `01M4ZYDNXR89H20N6NAVWWDNQ7` | Hugeicons | The key that opens the marked result is written beside it, quietly | 3.6.0, Enter in the search field opens the top result |
| [Dark Mode Command Palette and File Search Modal](https://x.com/emirayaz) `01M4ZN4SQ5QYZDAZ9S5X1KDJEA` | Emir Ayaz | The same hint at the lower edge, away from the name | 3.6.0, place of the hint |
| [Netflix web](https://pixlpin.com/apps/netflix-web) `01M82B3HNMVVR8QAY9NWR0H1A5` #66, next episode | Netflix | Pointing at *Next* shows which episode that is, with its still | 3.6.0, `ui/video.rs` `next_up` |
| Netflix web #68, episodes over the video | Netflix | Another episode without leaving the video, the current one marked | 3.6.0, *Queue* in the player |

## Looked at, already there

| Reference | By | GStream has |
| --- | --- | --- |
| [Interactive Video Player Scrubber Animation](https://x.com/Gur__vi/status/1998330123754569907) `01M50BTBN71X14MM0PZ9ECCFP9` (video) | Guri | The bar grows under the pointer (`widgets::bar`). Its full height would cover the chapter marks |
| Netflix web #64, preview at the timeline | Netflix | Trickplay pictures with chapter and time |
| [Minimal Dark Mode Music Player Widget](https://x.com/tutundzhian/status/2059643643925819708) `01M4Y1VX1N6V2FXPSX131G6DV7` | Levon Tutundzhian | The player panel of the island |
| Apple Music web #35, lyrics beside the cover | Apple | The full-page player with lyrics |

## For later

| Reference | By | Idea | Component |
| --- | --- | --- | --- |
| Netflix web #46, preview card | Netflix | A card that grows after a moment and shows facts and actions. Would need care to stay out of the way of the keyboard | `widgets::card` |
| Netflix web #120, title that isn't there | Netflix | Similar titles instead of an empty page | *No results* in `ui/search.rs` |
| Spotify web #167, empty page | Spotify | One sentence and one button that leads out of the empty page | `widgets::empty` |
| [Mac Menu Bar Dynamic Notch Widget Interaction](https://x.com/Aurelien_Gz/status/2007922325208088772) `01M4ZG7MDFXGTYFDD2MB9G649S` (video) | Aurelien | A panel opens from the symbol it belongs to | `ui/island.rs` |
| [Fluid Dynamic Island Morphing Interaction](https://x.com/mikkmartin/status/2077059630664999119) `01M4XSFAK286SFHSJK4A8PJPHD` (video) | Mikk Martin | A second message splits off the pill instead of replacing the first | `ui/errand.rs` |
