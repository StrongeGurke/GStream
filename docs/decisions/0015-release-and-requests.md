# 15. The day of release goes before what the services say

**Problem.** Clicking a film that comes out next year played something else. Gelato puts an entry with the right TMDB number into
Jellyfin for everything its catalogues know. The match was correct, the sources behind it weren't. Seerr scans Jellyfin, takes the
entry for a file and calls the film *available*. A request for such a title is closed at once.

**Decision.** `Title::release` decides first, from the day TMDB has. Before it, only a real file on the server counts. Entries of
Gelato and *available* in Seerr are ignored, and no source is looked for. The page offers the request and says that Seerr may close it.

**Not done.** Judging sources by their file names: they are written by strangers, and a wrong guess hides something good. Changing
Seerr or Gelato: that belongs to the owner of the server.

**Requests** live in one place for the whole app (`asking.rs`), keyed by kind and number. So a title can't be asked for twice from
two pages, and an answer arrives after its page is gone.
