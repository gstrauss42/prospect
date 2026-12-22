# Prospect — HTTP API

The contract between `crates/server` and `web/`. JSON in, JSON out, UTF-8. Times are Unix
seconds (integers). Dates are `YYYY-MM-DD` strings. Field names are snake_case. Types named in
`code` are the serde forms of `crates/model` types — the Rust source is the reference for their
exact fields.

## Accounts for businesses

An account is for one business or for one person. The kind is chosen at sign-up and never changes;
there are no members and no roles. This part is about businesses. What differs for a person is in
the next one, and everything after that holds for both.

A business gives its name and website. Research builds its profile and the sourced intelligence
dossier (`model::Intel`, the tabs), and opportunities are found from that.

**Account** (the JSON key is `user`):
```json
{ "id": 1, "email": "ops@acme.example", "business_name": "Acme Cleaning", "website": "https://acme.example",
  "created_at": 1795682592, "onboarding": "researching" }
```
`onboarding`: `researching` (research run active) → `review` (profile + intel drafted; confirm) →
`ready`. If research fails: `review` with whatever exists plus the run's `error` (the form lets them
fill in the profile by hand).

`POST /api/auth/signup` `{ "business_name", "website", "email", "password", "hints"? }` → 201
`{ "user": Account }` + cookie, and a `research` run starts immediately (trigger `signup`).
`business_name` 1–120 chars; `website` must be http(s) (add `https://` if the scheme is missing);
`hints` optional (≤ 300 chars: country, what they do). Valid email ≤ 254; password 8–200 chars.
`409 conflict` (field `email`) if taken. A missing `kind`, or `"kind": "business"`, means this one.

🔒 `GET /api/me` → `{ "user": Account, "profile": Profile, "intel": Intel, "settings": Settings,
"theme": Theme, "ai": AiSettings, "run": Run|null, "last_run": Run|null }`. `profile` is the business
profile (`model::Profile`: `organization` = business name, `website`, `industry`, `headline` = what it
does, `seeking` = focus areas…). `intel` is `model::Intel` — the web client shows a tab per non-empty
section (Overview, Products & services, Customers (segments), Competitors, Market, Regulation, News)
and never shows placeholders for empty ones.

🔒 `POST /api/onboarding/research` `{ "hints": "…" }` (optional, ≤ 300 chars) → 202 `{ "run": Run }`:
researches again. Only in `review` (else `409`); 4 per day, the first one included.
🔒 `PUT /api/account` `{ "business_name", "website" }` → 200 `{ "user": Account }`.
🔒 `POST /api/intel/refresh` `{}` → 202 `{ "run": Run }` (kind `research`; re-researches the business
and replaces the intel; fills profile fields only where empty). 3 per day.

Categories are the business focus areas in `/api/meta.opportunity_types` (sales, partners,
funding, regulation, market, visibility, talent, operations, other). Items may have `source` set to a
connector ("slack", "microsoft", "confluence") — internal opportunities, linked to the item in that tool.

### AI model (the model selector)
**AiSettings** (never contains a secret):
```json
{ "provider": "deepseek", "model": "deepseek-flash",
  "bedrock": { "region": "us-east-1", "model": "arn:aws:bedrock:…", "auth": "api_key", "key_hint": "••••7Q2c" } | null }
```
🔒 `GET /api/settings/ai` → AiSettings. 🔒 `PUT /api/settings/ai`
`{ "provider": "deepseek", "model": "deepseek-v4-pro" }` or
`{ "provider": "bedrock", "bedrock": { "region": "us-east-1", "model": "<model id or ARN>", "api_key": "…" } }`
(or `access_key_id` + `secret_access_key` (+ `session_token`) instead of `api_key`; omit secrets to keep
the stored ones) → 200 AiSettings. Secrets are sealed with the vault. `422` with `field` on bad input.
🔒 `POST /api/settings/ai/test` `{}` → 200 `{ "ok": true, "message": "Bedrock answered in 1.2 s" }` or
`{ "ok": false, "message": "…" }`. Runs use the account's model for every chat step; web search always
uses DeepSeek's Search API.

### Connectors (hard read-only)
🔒 `GET /api/connectors` →
```json
{ "available": [ { "provider": "slack", "label": "Slack", "oauth": false, "token": true, "reads": "…", "scopes": ["search:read"] } ],
  "connections": [ { "provider": "slack", "account": { "name": "Acme", "user": "Gabriel", "url": "https://acme.slack.com" },
      "mode": "token", "enforcement": "provider", "status": "ok", "connected_at": 1795682592, "last_used_at": null, "error": null } ] }
```
`available` comes from `connectors::Connectors::availability()`. `enforcement`: `provider` (token scopes
verified read-only) or `app` (only Prospect's own GET-only enforcement, e.g. a Confluence API token).
`status`: `ok`, `needs_reconnect`, `error`.
🔒 `POST /api/connectors/{provider}/start` `{}` → 200 `{ "url": "https://…" }` — the browser goes there
(OAuth). State + PKCE verifier are stored server-side for 10 minutes.
`GET /api/connectors/{provider}/callback?code=…&state=…` (no JSON; cookie session) → completes and
redirects to `/?connected={provider}` or `/?connector_error={message}`.
🔒 `POST /api/connectors/{provider}/token` `{ "token", "email"?, "site"? }` → 201 `{ "connection": … }`.
🔒 `DELETE /api/connectors/{provider}` → 204 (credentials deleted).
🔒 `GET /api/connectors/audit?limit=100` → `{ "events": [connectors::AuditEvent…] }` newest first.
Credentials are sealed with the vault, never returned. Discovery fetches recent items from every `ok`
connection (`connectors::FetchQuery::default()`) and passes them to the engine as `context`.

## Accounts for people

A person gives a first name and says what they are working on or what would help. A `research` run
drafts their profile from those words and from the links in them. **Nobody is looked up by name.** When
nobody could work out a draft, that run fails: the profile then holds only what they wrote.

**Account**
```json
{ "id": 41, "kind": "individual", "email": "kagiso@mail.example", "first_name": "Kagiso",
  "created_at": 1798000000, "onboarding": "researching" }
```
Only a person's account has `kind`. `onboarding` moves as it does for a business.

| Endpoint | For a person |
|---|---|
| `POST /api/auth/signup` | Its own body, below |
| `GET /api/me` | `guide` and `left_out` in place of `intel` and `ai` |
| `POST /api/onboarding/research` | Drafts again from the stored words. Never overwrites what was typed. 4 per day |
| `PUT /api/profile` | Also takes `first_name`, and `facts` and `registered` in the profile |
| `POST /api/guide/refresh` | Rebuilds the guide. `404` for a business |
| `GET /api/account/export` | Everything stored about them. `404` for a business |
| `PUT /api/account`, `POST /api/intel/refresh`, `/api/settings/ai…`, `/api/connectors…` | `404` |

`POST /api/auth/signup`
`{ "kind": "individual", "first_name", "about", "email", "password" }` → 201 `{ "user": Account }` +
cookie. `first_name`: 1–40 characters, no digits, dots, slashes, colons or other signs a link needs,
because the welcome email goes to an address nobody has confirmed. `about`: 1–1000 characters.

🔒 `GET /api/me` → `{ "user", "profile", "guide", "left_out", "settings", "theme", "run", "last_run" }`.

* `profile` also has `"kind": "individual"`, `registered` (`true` or `false`; missing until they
  answer), `facts` (missing while the switch is off) and `research.missed` (sites they linked to that we
  couldn't read). `goals` holds their own words.
* `guide` is `model::Guide`: `people`, `claims`, `dates`, each item with its `source`. It is `null`
  until the first one is built, and an object from then on, even with empty lists. A missing guide while
  a `discover` or `guide` run is active is being built; without one it failed.
* `left_out`: how many things were left out because they are only open to certain groups and the
  person hasn't said whether they belong to one. 0 once `facts` is set.

🔒 `PUT /api/profile` `{ "first_name"?, "profile": Profile }`. `facts` works like this:

| `facts` | Meaning |
|---|---|
| missing | No change |
| `null` | The switch is off. The ticks are deleted, and so is what they brought in: guide items at once, finds unless they are saved |
| `[]` | On, nothing ticked |
| `["youth"]` | On. The ids are in `/api/meta.individual.facts` |

`422` on `location` when it is empty, a link, an email address or only a number, on `website` when it
isn't a web address, on `goals` past 1000 characters, and on `headline` when there is too little to
search with (a name or a project doesn't count). `409` while a draft is being written. A search starts when something it uses has
changed, or a tick was added. A new first name, project name, website or link doesn't start one, because
no search uses them. The answer also has `search_later`: `true` when a search should have started but
today's are used up, so the change counts from the next one. A key that is missing keeps what is stored,
so send only what the person changed on this form: an older tab would overwrite newer text, and bring
back ticks they have deleted since.

🔒 `POST /api/guide/refresh` `{}` → 202 `{ "run": Run }` (kind `guide`; 3 per day), or 200 with the run
already under way. `409` before the profile is confirmed; `503` without an API key.

🔒 `GET /api/account/export` → 200, a JSON file (`Content-Disposition: attachment`): account, consent,
profile with ticks, guide, every find whatever its status, notes, page, settings, searches and emails.
`sent_at` is `null` for an email that couldn't be sent. Never the password hash, sessions or reset
tokens. 10 per hour. A link can't send `X-Account`, so it takes `?account=<id>` instead.

An **Item** for a person has a focus area id from `/api/meta.individual` as its `category`, an empty
`site_icon` (loading it would tell that site who has the page open), and `"official": true` when its
address belongs to a public body. Who a page is limited to (`only_for`) is never sent, only exported.

`/api/meta.individual` has the lists their form uses: `headings`, `focus_areas`, `stages`, `no_stage`
(the focus areas a draft begins with when it finds no stage), `reach`, `facts` and `places`, by which
both the form and the searches tell what is in South Africa. The web client's dev mock reads the same
lists from `web/dev/individual.json`, which a test in `crates/model` keeps up to date.

## Conventions

* **Auth**: a session cookie `opp_session` (HttpOnly). Endpoints marked 🔒 answer `401` without
  a valid session.
* **CSRF**: every `POST`/`PUT`/`DELETE` under `/api` must send `Content-Type: application/json`
  (send `{}` when there is nothing to say). If an `Origin` header is present it must match the
  host. Otherwise `403 forbidden`.
* **Account**: the web client sends the id of the account it shows as `X-Account`. When the session
  belongs to another one by now (someone signed in to it in another tab), the answer is
  `409 other_account` and nothing is changed. Without it nothing is compared.
* **Body limit**: 64 KiB → `413 payload_too_large`.
* **Errors** always look like:

  ```json
  { "error": { "code": "validation", "message": "Enter a valid email address.", "field": "email" } }
  ```

  `message` is written for people and safe to show as-is. `field` is present when one input is to
  blame. Codes: `bad_request` 400, `unauthorized` 401, `forbidden` 403, `not_found` 404,
  `method_not_allowed` 405, `conflict` 409, `payload_too_large` 413, `unsupported_media_type` 415,
  `validation` 422, `rate_limited` 429 (with `Retry-After`), `server_error` 500,
  `ai_unavailable` 503.
* Unknown JSON fields in requests are ignored. Missing optional fields keep their current value.

## Objects

**Profile** — `model::Profile`:
```json
{ "headline": "Office cleaning for mid-sized firms", "stage": "growth",
  "organization": "Acme Cleaning", "website": "https://acme.example", "industry": "Commercial cleaning",
  "location": "Cape Town, South Africa", "reach": "national",
  "seeking": ["sales", "partners"], "interests": ["facilities management"],
  "skills": ["office cleaning"], "goals": "Win two more long contracts", "avoid": "",
  "links": [], "languages": ["English"],
  "research": { "confidence": 0.8, "summary": "…", "sources": ["https://…"], "researched_at": 1795682592 } }
```
`research` is `null` for a profile filled in by hand.

**Settings**
```json
{ "frequency": "weekly", "email_digest": true, "next_run_at": 1796287392, "last_run_at": 1795682592 }
```

**Theme**
```json
{ "label": "Cooking", "accent": "#c2410c", "image_url": "/api/theme/image?v=3",
  "credit": "Photo: Jane Doe · CC0 · via Openverse", "source_url": "https://…", "status": "ready" }
```
`status`: `none` (not built yet), `building`, `ready`. `image_url`/`credit`/`source_url` are
`null` without a photo — use a gradient of `accent`.

**Run**
```json
{ "id": 7, "kind": "discover", "status": "running", "trigger": "signup",
  "created_at": 1795682592, "started_at": 1795682593, "finished_at": null,
  "progress": { "stage": "searching", "message": "Searching for culinary grants in Cape Town", "percent": 35 },
  "log": [ { "stage": "planning", "message": "Planning 14 searches", "percent": 10 } ],
  "error": null,
  "summary": null }
```
`kind`: `discover` | `research` | `theme` | `guide`. `status`: `queued` | `running` | `done` | `failed`.
`log` is the last ≤16 progress steps, oldest first. `summary` (when done, discover only):
`{ "new": 5, "refreshed": 9, "expired": 2, "total": 18 }`. `error` is a human message when failed.

**Item** — an opportunity on the page: every `model::Opportunity` field plus bookkeeping:
```json
{ "id": 42, "url": "https://…", "title": "…", "organization": "…", "category": "funding",
  "summary": "…", "why": "…", "action": "…", "location": "Cape Town", "deadline": "2027-01-15",
  "value": "R35 000", "score": 92, "published": "2026-11-02", "site_name": "SA Chefs",
  "site_icon": "https://…", "verified": true,
  "status": "active", "is_new": true, "vote": 0, "first_seen_at": 1795682592 }
```
`status`: `active` | `saved` (dismissed/expired items are never listed).

## Meta

`GET /api/meta` → 200
```json
{ "opportunity_types": [{ "id": "sales", "label": "Sales & customers", "hint": "…" }],
  "stages": [{ "id": "startup", "label": "Startup" }],
  "reach": [{ "id": "local", "label": "Local" }],
  "individual": { "headings": […], "focus_areas": […], "stages": […], "reach": […], "facts": […] },
  "frequencies": [{ "id": "weekly", "label": "Every week" }],
  "ai_ready": true, "email_live": false, "email_digests": false, "version": "0.1.0" }
```
`email_digests`: whether emails about new finds are sent at all (`EMAIL_DIGESTS`). While it is false,
an account's `email_digest` is kept but nothing goes out.

`GET /healthz` → 200 `{ "ok": true, "version": "0.1.0" }` (503 if the database is unusable).

## Auth

`POST /api/auth/signup` is described above, once for each kind. It sends the welcome email.

`POST /api/auth/login` `{ "email", "password" }` → 200 `{ "user": Account }` + cookie;
`401 unauthorized` "Email or password is incorrect."; `429` when rate-limited.

`POST /api/auth/logout` → 204, cookie cleared (works without a session too).

`POST /api/auth/forgot` `{ "email" }` → 202 `{}` always (no enumeration). Emails a link
`PUBLIC_URL/reset?token=…` valid for 1 hour if the account exists.

`POST /api/auth/reset` `{ "token", "password" }` → 200 `{ "user": Account }` + cookie (all other
sessions revoked); `400 bad_request` "This link has expired or was already used."

## Profile

🔒 `PUT /api/profile` `{ "profile": Profile }` → 200
`{ "profile": Profile, "user": Account, "run": Run | null }`.
The profile is sanitized (`Profile::sanitized`) and stored. The client can't change `research` or
`kind`. In `review` it becomes `ready` and a discovery run starts (trigger `signup`). If it was `ready`
and the profile changed, a discovery run starts (trigger `profile`), and the theme is rebuilt within it
when the subject changed. `409` while it is being researched; `422` if there is too little in it to
search with.

In `GET /api/me`, `run` is the active (queued or running) run and `last_run` the most recent finished one.

## Opportunities

🔒 `GET /api/opportunities` → 200
```json
{ "items": [Item], "counts": { "active": 18, "saved": 3, "new": 5 },
  "last_refresh": 1795682592, "next_refresh": 1796287392 }
```
Order: new first, then score, then most recently seen. Optional `?view=saved` lists only saved.

🔒 `POST /api/opportunities/{id}/save` `{ "saved": true }` → 200 `{ "item": Item }`
🔒 `POST /api/opportunities/{id}/vote` `{ "vote": 1 }` (1, 0 or -1) → 200 `{ "item": Item }`
🔒 `POST /api/opportunities/{id}/dismiss` `{}` → 200 `{ "ok": true }` — hidden for good; feeds
steering as "disliked".
🔒 `POST /api/opportunities/{id}/restore` `{ "saved"?: bool }` → 200 `{ "item": Item }` — undo a dismiss.
With `"saved": true` it comes back saved.
Another user's id → `404`.

## Runs

🔒 `POST /api/runs` `{ "kind": "discover" }` → 202 `{ "run": Run }` (trigger `manual`). If a run
is already active → 200 `{ "run": <that run> }`. `429` past the daily manual limit; `503
ai_unavailable` without an API key. Only `discover` is accepted here.

🔒 `GET /api/runs/current` → 200 `{ "run": Run | null, "last_run": Run | null }` — poll every
~1.5 s while a run is active; stop when `run` is null.

## Steering

🔒 `GET /api/steering` → 200 `{ "notes": [ { "id": 3, "text": "More remote roles", "created_at": 1795682592 } ] }`
(newest first, at most 20 kept).

🔒 `POST /api/steering` `{ "text": "…", "refresh": true }` (1–300 chars) → 201
`{ "note": Note, "run": Run | null }` — with `refresh`, a discovery run starts (trigger `steer`).

🔒 `DELETE /api/steering/{id}` → 204.

## Settings

🔒 `PUT /api/settings` `{ "frequency": "daily", "email_digest": false }` (either optional) →
200 `{ "settings": Settings }`. `422` for an unknown frequency.

## Theme

🔒 `GET /api/theme/image` → the photo bytes with its `Content-Type`,
`Cache-Control: private, max-age=31536000, immutable` (the `v` query changes with each new photo).
`404` without one.

🔒 `POST /api/theme/refresh` `{}` → 202 `{ "run": Run }` (kind `theme`; 5 per day).

## Account

🔒 `POST /api/account/password` `{ "current_password", "new_password" }` → 204 (other sessions
revoked); `401` if `current_password` is wrong.
🔒 `DELETE /api/account` `{ "password" }` → 204, everything deleted, cookie cleared.

## Static

`GET /`, `/reset`, and any other non-`/api` path that isn't a file → `index.html` (the client
routes). `/app.js`, `/app.css`, `/favicon.svg` → the files, with an `ETag` and
`Cache-Control: no-cache` (304 on `If-None-Match`).
