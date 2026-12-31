# Who asked for a title

**Decision:** the title page reads the requests with the reader's own Seerr session (`GET /api/v1/movie|tv/{id}`,
`mediaInfo.requests`). GStream stores nothing, and there is no new service on the server.

**Why:** Seerr already records who asked and who approved, filters addresses and tokens out of its answers, and is the
only place that knows. A service of our own, or tags written into Jellyfin's items, would duplicate that data, need
administrator rights and change the server.

**Consequences**
- Seerr refuses the requests of others (`GET /request/{id}`, 403) to accounts without "View Requests" or "Manage
  Requests", but its answer for a title holds all of them. GStream applies Seerr's rule itself (`/auth/me`), so an
  administrator decides who sees what. To show requests to everybody, give users "View Requests" in Seerr.
- Only accounts that connected Seerr in GStream see it. Seerr signs a Jellyfin user in without a password through
  Quick Connect.
- "Approved automatically" means Seerr named the requester as the one who approved. An approver is shown only if it is
  somebody else with the right to approve; otherwise nobody is named.
- Gelato records no requester. A Gelato entry without a request says so.
- Pictures come from Jellyfin (`/UserImage` with the id Seerr keeps), names from Seerr, never an e-mail address.
