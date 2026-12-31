# 0017 Seerr is connected without asking

**Decision:** when a Seerr answers beside the Jellyfin server, GStream signs in there with the Jellyfin account through Quick
Connect, once per start. A card on Home appears only if that fails. A sign-in that has ended is renewed the same way.

**Why:** everybody who uses the server is meant to use its Seerr, and the card before was one more thing to answer.

**What keeps it safe:** only addresses that belong to the server are tried (`services::beside`): its own host, or usual names on the
domain it is registered under, outside of the home network only over HTTPS. No password and no Jellyfin token goes there. Quick
Connect gives that Seerr a session of its own in Jellyfin, as signing in there by hand does. Whoever runs something on those
addresses could get such a session, which is why nothing outside of the server's own domain is ever tried.

**A no stays a no:** *Not now* and *Disconnect* are kept (`services::refuse`) and nothing connects by itself again until somebody
does it in the settings. A "not now" from before 3.6 counts as well.
