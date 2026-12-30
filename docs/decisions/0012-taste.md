# 0012 Suggestions

**Choice:** `crates/api/src/taste.rs` weighs genres, people and decades of what was watched (half as much after twelve
titles), favourites and what the user said. Candidates come from the server's "similar" answers and unwatched titles of
liked genres. A row avoids the genre it just showed, and no title is in two rows.

**Why here and not on a service:** a history says a lot about somebody. Everything is worked out on the PC from what the
server has anyway. Opinions are in the settings file, by server and account, and stay out of reports and exports.

**Same title or not:** a number of IMDb or TMDB in common decides, also against the name. Only without one do name, kind and
year (±1) count.

**Not claimed:** resolution, HDR and languages of titles that aren't on the server. Jellyfin can't filter by HDR, so GStream looks
at the video streams of the 600 best rated matches and says so.

**Searching elsewhere:** Seerr is asked when it is connected. Cinemeta would learn every search term, so it is off until
somebody turns it on.
