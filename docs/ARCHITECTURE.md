# Prospect — architecture

Prospect finds what is worth acting on, for a business or for one person. An account is one or the
other (`model::Audience`), chosen at sign-up; there are no teams or roles.

* **A business** signs up with its name and website. Research builds a sourced profile and an
  intelligence dossier (`model::Profile`, `model::Intel`), and discovery finds opportunities across
  eight focus areas from that, on a schedule.
* **A person** says what they are working on or what would help. A draft of their profile is made from
  those words, and discovery finds what is open to them across ten focus areas, with a guide beside it
  (`model::Guide`). See [People](#people).

The HTTP contract is [API.md](API.md).

**A business at a glance:**

* **Onboarding:** sign-up starts a `research` run (`engine::research_business`: the site via the
  Fetch API, news, competitors, market and regulation via the Search API) → review → confirm →
  the first `discover` run.
* **Intel:** every dossier item carries a `Source`; `Intel::sanitized()` drops anything unsourced;
  the web client shows a tab only for non-empty sections.
* **Discovery:** plans searches by business model and focus area, reviews candidates, verifies
  top picks by reading their pages, and runs one bounded second wave when results are thin (fewer than 6
  picks for a business, 10 for a person).
  Connector items become internal opportunities and suppress what the team already knows.
* **AI model:** per account, DeepSeek Flash (default), DeepSeek V4 Pro, or Claude on Amazon
  Bedrock (`crates/bedrock`, Converse API, API key or SigV4) through `deepseek::ChatBackend`; web
  search always uses DeepSeek's Search API. Secrets are sealed with `crates/vault`
  (ChaCha20-Poly1305).
* **Connectors:** `crates/connectors` — Slack, Microsoft 365 and Confluence, hard read-only in four
  layers (read scopes; verified grants; a GET-only allow-listed gateway; no AI tools), audited.
* **Tables added:** `intel_json` and `ai_json` on accounts; `oauth_states`, `connections`,
  `audit_events`.

## Principles

1. **Ultra-lightweight.** One Rust binary, no async runtime, no framework, SQLite in-process,
   the web client is three hand-written files embedded in the binary. Few dependencies (see the
   workspace `Cargo.toml`); add one only when the standard library genuinely can't do the job.
2. **Autonomous.** After onboarding, nothing needs a human: the scheduler refreshes, prunes and
   emails on its own; failures retry or degrade gracefully and never take the server down.
3. **Works for anyone.** Nothing is tied to one country, industry or kind of person. The profile is
   high-level and the engine adapts the search to it. It knows South Africa best.
4. **Real and current.** Every opportunity links to a real page found by search. Nothing past its
   deadline is shown. Top picks are verified by reading their page.
5. **Pure functionality, beautiful design.** No chatbots, no "AI magic" decoration, no clutter.
6. **Frugal with the API.** A discovery run costs roughly US$0.02–0.05. Tests use the mock.

## Layout

```
Cargo.toml              workspace; one place for every dependency
crates/model            shared types (Profile, Opportunity, Intel, Guide, Progress, Frequency…),
                        both kinds' taxonomies, date/URL/text helpers. serde only.
crates/deepseek         DeepSeek v1 client: chat (JSON, thinking, vision), Search API, Fetch API,
                        balance; retries; usage + cost accounting. ureq.
crates/engine           the intelligence: discover(), research_business(), draft_person(), build_guide(),
                        theme_hint(). Prompts live here.
crates/imagery          background photo: Openverse + Wikimedia Commons candidates, vision pick,
                        download, sniffing, credit line.
crates/mailer           Mailgun (US→EU fallback) or local outbox; email templates.
crates/server           the binary `prospect`: config, SQLite, auth, HTTP API, static web
                        client, run queue, workers, scheduler.
web/                    index.html, app.css, app.js (+ favicon.svg): the whole web client.
tests/mock              one mock server for every upstream (DeepSeek, Openverse, Commons, Mailgun).
tests/e2e               Playwright browser tests.
docs/                   this file, API.md (the HTTP contract), DEVELOPMENT.md (how to work here).
```

Dependency direction: `model` ← `deepseek` ← `engine`, `imagery`; `model` ← `mailer`;
`server` → everything. Nothing depends on `server`.

## Runtime

One process:

* **HTTP**: `tiny_http` server; `HTTP_THREADS` worker threads (default 8) each loop on
  `recv()`. Every request is wrapped in `catch_unwind` so a panic answers 500 and the thread lives
  on. Request bodies are capped (64 KiB). Static files are embedded with `include_str!` (or read
  from `WEB_DIR` on every request in development, for live editing).
* **Run workers**: `MAX_CONCURRENT_RUNS` threads (default 8) claim queued runs from SQLite and
  execute them (discovery, research, theme). A run never blocks HTTP.
* **Scheduler**: one thread, wakes every 30 s, enqueues discovery for users whose `next_run_at`
  has passed. At start-up and every ten minutes it sweeps expired sessions and reset tokens, old runs
  and emails, people who never confirmed their profile, a person's finds that have closed, and finds
  limited to a group they no longer tick once those aren't saved any more.
* **SQLite** (rusqlite, bundled): `DATA_DIR/prospect.db`, WAL mode, `busy_timeout` 5 s,
  `foreign_keys=ON`. One connection per thread (thread-local), opened lazily.
* **Shutdown**: on SIGINT/SIGTERM (or stdin EOF is not used), stop accepting, set the engine's
  `cancel` flag, give runs a few seconds, mark unfinished runs `queued` again so they resume on
  the next start.

## Data model (SQLite)

```sql
users(
  id INTEGER PRIMARY KEY,
  email TEXT NOT NULL UNIQUE COLLATE NOCASE,
  password_hash TEXT NOT NULL,              -- argon2id PHC string
  kind TEXT NOT NULL DEFAULT 'business',    -- business | individual
  business_name TEXT NOT NULL, website TEXT NOT NULL,  -- '' for a person
  first_name TEXT NOT NULL DEFAULT '',      -- '' for a business
  created_at INTEGER NOT NULL,              -- unix seconds (all times are)
  onboarding TEXT NOT NULL DEFAULT 'researching', -- researching | review | ready
  profile_json TEXT NOT NULL DEFAULT '{}',  -- model::Profile
  intel_json TEXT, ai_json TEXT,            -- a business's dossier and its AI model
  guide_json TEXT,                          -- a person's guide; NULL until the first one is saved
  consent_json TEXT,                        -- what a person was told, and when
  seen_at INTEGER NOT NULL DEFAULT 0,       -- last sign-in or renewed session
  theme_json TEXT,                          -- {label, accent, image: model::ThemeImage|null, file, version, built_for}
  frequency TEXT NOT NULL DEFAULT 'weekly', -- model::Frequency
  email_digest INTEGER NOT NULL DEFAULT 1,
  next_run_at INTEGER, last_run_at INTEGER,
  last_ip TEXT                              -- last public client IP (search localisation); never set for a person
)
sessions(token_hash TEXT PRIMARY KEY, user_id → users ON DELETE CASCADE,
         created_at, expires_at, last_seen_at)          -- sha256 of a 32-byte random token
password_resets(token_hash TEXT PRIMARY KEY, user_id → users ON DELETE CASCADE,
         expires_at, used INTEGER NOT NULL DEFAULT 0)
runs(
  id INTEGER PRIMARY KEY, user_id → users ON DELETE CASCADE,
  kind TEXT NOT NULL,        -- discover | research | theme | guide
  status TEXT NOT NULL,      -- queued | running | done | failed
  trigger TEXT NOT NULL,     -- signup | manual | schedule | profile | steer | retry
  attempts INTEGER NOT NULL DEFAULT 0,
  created_at, started_at, finished_at,
  progress_json TEXT,        -- latest model::Progress
  log_json TEXT,             -- last ~16 Progress entries (the live feed)
  stats_json TEXT,           -- engine stats + deepseek::Usage summary + merge counts + cost_usd
  input_json TEXT,           -- research hints etc.
  error TEXT                 -- a human message when failed
)
opportunities(
  id INTEGER PRIMARY KEY, user_id → users ON DELETE CASCADE,
  url_key TEXT NOT NULL,     -- model::links::normalize_url(url)
  data_json TEXT NOT NULL,   -- model::Opportunity as last returned by the engine
  score INTEGER NOT NULL, category TEXT NOT NULL, deadline TEXT,
  status TEXT NOT NULL DEFAULT 'active', -- active | saved | dismissed | expired
  vote INTEGER NOT NULL DEFAULT 0,       -- -1 | 0 | 1
  first_seen_run INTEGER, last_seen_run INTEGER,
  first_seen_at INTEGER NOT NULL, last_seen_at INTEGER NOT NULL, updated_at INTEGER NOT NULL,
  UNIQUE(user_id, url_key)
)
steering(id INTEGER PRIMARY KEY, user_id → users ON DELETE CASCADE, text TEXT NOT NULL, created_at)
emails(id INTEGER PRIMARY KEY, user_id, kind, to_addr, subject, delivery, error, created_at)
meta(key TEXT PRIMARY KEY, value TEXT)  -- schema version etc.
```

Migrations are a list of steps in `db.rs`. Each runs once, in a write transaction, and
`meta.schema_version` counts them. Append a step; never edit one that has shipped. `secure_delete` is
on, so deleted text is overwritten and not just unlinked.

## Lifecycle

1. **Sign up** → session cookie, `onboarding = researching`, a welcome email, and a `research` run.
2. **Check the draft.** The run researches a business from its site and public sources, or drafts a
   person's profile from their own words and links. Then `onboarding = review`: they see the form filled
   in, change anything and confirm. If the run fails they get the same form with what there is.
3. **Ready** → confirming queues a `discover` run (trigger `signup`); the theme, and a person's guide, are
   built in parallel inside that run. The page shows a live loading animation fed by run progress, the
   background photo as soon as it's chosen, then the opportunities.
4. **Ongoing**: the scheduler re-runs discovery at the chosen frequency (default weekly; daily,
   fortnightly, monthly or off). New finds are marked new and float to the top; stale ones are
   pruned. With `EMAIL_DIGESTS=on`, new finds are also emailed to those who haven't turned that off.
5. **Steering**: save/dismiss/thumbs on cards and short free-text notes ("more remote roles")
   feed the next run. Editing the profile queues a refresh (and a new theme if its subject
   changed).

## Pipelines (crates/engine)

All model calls use `deepseek-flash` through `crates/deepseek`, JSON mode, `X-Opp-Stage` set to
the step name. The engine reports progress (`ctx.report`) at every step with short, specific,
human messages — they are the loading screen's live feed. A blank reply is asked for again, unless
the model wrote its whole answer where its thinking goes: then that is the answer.

### Discovery — `discover(ctx, input) -> DiscoverOutput`

1. **Plan** (`stage: plan`, thinking off or low): from the profile, steering and today's date,
   write `limits.max_queries` diverse Search API queries spanning the person's `seeking` types
   (all types sensible for them if empty) and interests, local (their city/country, per `reach`)
   and global/remote, in their languages. Use operators where they help: `after:` (recent — e.g.
   the last ~120 days), `lang:`, `-site:` to avoid noise. Each query has the category it targets.
   Steering notes and liked/disliked titles shape the plan. A query never contains the
   business's name, website or contact details, nor anything that names a person (see [People](#people)).
2. **Search** (`/v1/tools/search`, ≤ 8 in parallel, `count = results_per_query`, twice that for a
   person, no content — the 600–800 char `summary` is enough): failed queries are skipped, not fatal, unless every
   query fails or the error is an account problem (401/402).
3. **Shortlist** (no model): dedupe by `normalize_url`, drop dismissed keys, drop obvious noise
   (social media posts, generic Q&A, shopping), prefer higher `rerank_score`/`authority` and
   recent `date`, keep at most `max_candidates`. When the same page comes back with another extract,
   its lines with a date are kept too: the closing date may be in only one of them.
   Each extract is cut to 650 characters for the next step, and a short line with a date that the cut
   would lose goes in front. For a person, up to two lost sentences about who may apply go behind it.
4. **Evaluate** (`stage: evaluate`, thinking low/high): the model reads the numbered candidates
   (title, site, date, summary, url) with the profile, steering and today's date, and returns the
   genuine, currently open, actionable opportunities that fit — referenced **by candidate number**
   so every URL is one search actually returned. For each: title, organization, category, summary,
   why (to the person), action, location, deadline (YYYY-MM-DD if stated), value, score 0–100,
   and whether its status is certain. It also names known active opportunities that no longer fit
   (`stale`). Reject: expired, generic news/listicles with no specific opportunity, irrelevant
   geography (unless remote/global fits), duplicates of known items, anything sketchy (fees to
   apply, MLM, scams). An aggregator page may be kept only when it is a curated, current list
   squarely on target.
5. **Verify** (`/v1/tools/fetch` + `stage: verify`): read the pages of the top `verify_top` picks
   in parallel (truncate each to ~8–10k chars) and confirm each is real, open as of today and as
   described; fix deadline/value/details from the page; drop those that fail. Pages that can't be
   fetched keep their unverified pick (verified = false). A person's pick is dropped then when its
   status wasn't certain, or when it is a weak one from a site nobody vouches for. More is checked for
   a person: see [People](#people).
6. **Rank and return**: final score, sanitized via `Opportunity::sanitized(today)`, unique by key,
   at most `max_results`, best first.

Typical cost: ~14 searches ($0.0105) + ~8 fetches ($0.006) + ~40–70k tokens ($0.01–0.03). A person's
first run, guide included, measured $0.046 and $0.050 in December 2026.

### Business research — `research_business(ctx, input)`

Reads the site and its key pages, searches for news, competitors, market and rules, and writes the
profile and the dossier. Every dossier item names its source or is dropped (`Intel::sanitized`).

### Theme — `theme_hint(ctx, profile) -> ThemeHint` + `imagery::find_background`

* `theme_hint` (`stage: theme`, thinking off): the subject of the page in 1–3 words, an accent
  colour (#rrggbb, readable on white, suits the subject), 2–4 photo searches that would make a
  stunning, atmospheric, landscape background (no text), and a one-line mood. Never fails: a
  deterministic fallback from the profile.
* `imagery::find_background(cfg, ai, hint)`: query Openverse (`aspect_ratio=wide`, `size=large`,
  `mature=false`, prefer photo sources like stocksnap/rawpixel/wikimedia/flickr) and Commons
  (`filetype:bitmap filew:>1800`, quality images first); keep landscape candidates ≥ 1600 px wide;
  download up to ~8 small versions (Commons: a `thumburl` at a standard width such as 960 — Commons
  only serves standard widths; Openverse: `thumbnail`/`url`); validate by sniffing the bytes;
  `stage: curate` vision call with the images inline (base64, detail low) asks for the best index
  or none (penalise text, watermarks, logos, people's faces as the subject, disasters, gore,
  clutter, off-topic, low quality); download the winner at ~1920 px; return bytes + `ThemeImage`
  with a proper credit line ("Photo: <creator> · <license> · via Openverse/Wikimedia Commons").
* The server stores the bytes as `DATA_DIR/themes/<user>-<version>.<ext>` and serves them at
  `GET /api/theme/image`. Without a photo the page uses a gradient built from the accent.

## People

A person's account runs through the same code as a business's. What differs is in a few places, so no
layer is full of `if`:

| Where | What it holds |
|---|---|
| `model::Audience`, inside `Profile` | Which focus areas, stages and words apply (`crates/model/src/life.rs`) |
| `engine/src/voice.rs` | One table per kind: prompts and small rules. A business's holds the prompts it always had |
| `engine/src/person.rs`, `draft.rs`, `guide.rs` | A person's prompts, the draft and the guide |
| `server/src/words.rs` | What the server says to each |
| `isMe()` and `T(business, person)` in `web/app.js` | What the page says to each |

`GOLDEN=record cargo test` rewrites the recordings that pin what a business gets, word for word (its
requests, its API answers, its emails). Record only for a change that is meant for businesses.

**The words.** A *find* is an opportunity in a person's feed. The *guide* is the three tabs beside it: who
can help, what is worth claiming, key dates. A *group* is one of seven that some programmes are limited
to; a *tick* is a group someone says applies to them.

**Keeping the person out of searches.** Emails aren't verified, so looking someone up would give anyone
a profile of anyone else. Four steps, so that one mistake isn't enough:

1. *Private copy* (`engine::private_copy`). All that prompts and searches ever see: no name, email,
   project name or links, a town and not an address, and nothing their story says about their own
   health or race. What they ask for in a topic, a skill or a note is used as they typed it.
2. *Prompts* say never to search for the person or their project.
3. *Guard* (`engine::Guard`) checks every query and drops one that would give them away.
4. *Server*: no IP address goes to the search service, and search words stay out of the logs.

**Ticks never leave the server.** Pages say who they are limited to, and our code compares that with
the ticks (`Opportunity::fits`), when results are stored and again when ticks change. Some ticks add a
fixed, general search. Race and disability never do, and never change which pages are opened. Turning
the switch off deletes the ticks and what they brought in.

**Small programmes nearby** are what a search engine shows last, so three things differ for a person. The
plan comes in three lists: four searches look up an organisation by name, three combine the stage or the
kind of help with the place, and the others use their field (`person::PLAN_LISTS`). Each search asks for 20
results, not 10, at the same price. And when a search names an organisation, the first two pages on its own
site go ahead of what others wrote about it (`safety::is_named_in`).

**Scams** (`engine/src/safety.rs`). Lookalikes of public bodies and pages worded like a scam are dropped
before anyone reads them, and so are company databases such as PitchBook, where nobody can apply. The
model reports whether a page wants money first or can only be reached by message, and our code decides. A page we haven't read ourselves goes last and says so. One that may have closed is left out when we
can't read it. The word list alone is weak; the page check carries this.

**The page check** (`verify.rs`) knows where the person lives and, for a founder, how far along they are
(two choices from our own lists). Nothing in their own words goes beside a stranger's page. It also asks:

* *What does the page demand of a company?* A founder isn't shown what asks for revenue, years of trading
  or matching money they don't have yet (`person::out_of_reach`).
* *Whose page is this?* When someone else writes about an opening and their page links to the opening's
  own page, that one is read and checked too, and the find leads there if it is open. The model picks from
  the links we found in the text (`person::links_out`): it never writes an address. Phone numbers and
  addresses from the first page stay behind, or they would pass for the organiser's. An own page that has
  closed is about an earlier round while we have a closing date still ahead: the find then stays where it was.
* *Is it open now?* A bursary, job or call always has a window, so a page that doesn't mention it leaves
  the find unconfirmed, and the card says so. Such a page still counts for who it is limited to.

**Who a page is limited to** is what the model reads, less two mistakes our code takes out
(`person::limits`): "an African over 18" isn't a limit to Black people, and an age limit on study doesn't
hide a bursary from the parent or grandparent who asked for it.

**Results** lose other people's tracking tags, and in South Africa those in a script the person didn't list
go (`person::screen`).

**The guide** makes ten searches. Two of its three for claims and two of its three for dates are ours
(`guide::fixed`), because left alone the model looks for grants, which the finds are for. A name, a date and
what a claim is worth must be on the page the item cites, or it is dropped. Elsewhere a sentence goes when it
has a number, a phone number or an address that isn't on that page.

It is built inside a discovery when it is missing, when what it depends on has changed, or after 30 days
(`guide_due`). It has its own column and is saved on its own, so a failed search doesn't lose it and it
can't undo a profile edit.

**Keeping and deleting.** Searches pause when someone hasn't been back for 60 days. A profile nobody
confirms is deleted after 30. Of a person's finished runs only the latest of each kind keeps its feed,
because months of "Searching for…" lines would be a diary. Deleting an account removes its row, its emails in the outbox and its
photo, and clears the write-ahead log (`db::forget`).

## Applying a discovery (server)

For each returned opportunity, upsert by `(user_id, url_key)`:

* new → insert `active`, `first_seen_run = last_seen_run = run`; it is **new** (shown with a
  "New" badge, sorted first) while `first_seen_run` is the user's latest completed discover run;
* existing `active`/`saved` → refresh `data_json`, score, deadline, `last_seen_run`;
* existing `dismissed`/`expired` with a dismissed key → never resurrected (expired may come back
  as active if the engine finds it open again with a future deadline; for a person, also without one,
  because many good programmes are open all year).

A person's find that is known to be limited to a group stays limited, also when a later reading of its
page misses it: the limit keeps its title out of prompts and takes it away with the tick.

Then prune (status → `expired`), never touching `saved`:

* deadline before today;
* keys the engine listed in `stale`;
* not seen in the last 3 discover runs and first seen more than 21 days ago;
* beyond the 40 best active (lowest score first).

A person's active finds also expire on the day after their deadline, without waiting for a search.

The run's stats record `new`, `refreshed`, `expired` and the engine/usage numbers.

## Runs, scheduler and budgets

* One active (queued or running) run per user. Asking for another returns the active one.
* Workers claim the oldest queued run atomically (`UPDATE … WHERE id = (SELECT … LIMIT 1)
  AND status = 'queued' RETURNING`). Progress is written to the run row as it happens (throttled
  to at most every ~300 ms) so the web client can poll it.
* On start-up, `running` runs are put back to `queued` (attempts + 1); after 3 attempts → failed.
* Account, run and find ids are never used twice (`db::next_id`), so a run that is still stopping for a
  deleted account can't write into a new one, and an old tab can't dismiss the wrong find.
* Discovery for `ready` users with `frequency != off` and `next_run_at <= now`; after scheduling,
  `next_run_at = now + interval`. Changing the frequency recomputes `next_run_at` from the last run.
  The first search sets a date as it starts, so a failure or a crash can't end the schedule. One that
  fails for a passing reason is tried again after two hours, however it was started, unless the
  schedule is off. A change made during another run gets a search of its own after it, also when the
  server restarts in between (not with the schedule off).
* **Daily spend guard**: if the sum of `cost_usd` over the last 24 h reaches
  `DAILY_SPEND_LIMIT_USD` (default 10.00), new runs wait (scheduled ones are pushed back an hour,
  manual ones fail fast with a clear message, and research or a draft ends at the form, to fill in by
  hand). What a deleted account spent that day still counts, without saying whose it was. Manual refreshes are limited per user per day
  (`MANUAL_RUNS_PER_DAY`, default 6); research runs to 4 at sign-up and 3 refreshes per account per day, guide refreshes to 3.
* Account-level DeepSeek errors (401, 402) fail the run with a plain message ("The AI service
  needs attention…"); the person's existing opportunities are untouched.
* Without `DEEPSEEK_API_KEY` the app runs, but runs fail with "AI isn't configured", and
  `/api/meta` reports `ai_ready: false`.

## Email

* Each kind has its own welcome and digest. A person's digest counts personal finds and doesn't name
  them, and the email service is told not to track opens or clicks.
* **Welcome** after sign-up. **Digest** after a discovery run with new finds (scheduled or
  manual, if `email_digest` is on): the new opportunities, best first, styled with the person's
  accent and theme label, with a link back. **Password reset** with a one-hour link.
* No digest goes out unless `EMAIL_DIGESTS=on`. Without it, as in the demo, the switch in Settings is
  locked, the welcome doesn't promise one, and each account keeps its choice for later.
* Mailgun when `MAILGUN_API_KEY`, `MAILGUN_DOMAIN` and `MAILGUN_SENDER_EMAIL` are set; otherwise
  written to `DATA_DIR/outbox/` (`.eml` + `.html`). Every send is logged in `emails`. A failed
  email never fails a run.

## Security

* Passwords: argon2id (≈19 MiB, t=2, p=1), PHC strings; 8–200 chars.
* Sessions: 32 random bytes (getrandom) in an `opp_session` cookie; only the SHA-256 is stored.
  `HttpOnly; SameSite=Lax; Path=/; Max-Age=30 days`, plus `Secure` when `PUBLIC_URL` is https.
  Sliding expiry. Logout and password change revoke sessions.
* CSRF: every state-changing `/api` request must be `Content-Type: application/json`, and when an
  `Origin` header is present it must match the request's host or `PUBLIC_URL`. Otherwise 403.
* Rate limits (in memory, per IP and per email): sign-in, sign-up, forgot-password.
* Generic auth errors (no account enumeration); constant-time token comparison via hashing.
* Headers on every response: `X-Content-Type-Options: nosniff`, `Referrer-Policy:
  strict-origin-when-cross-origin`, `X-Frame-Options: DENY`, and on HTML a strict CSP:
  `default-src 'self'; img-src 'self' data: https:; style-src 'self'; script-src 'self';
  connect-src 'self'; font-src 'self'; frame-ancestors 'none'; base-uri 'none'; form-action 'self'`.
* The web client never puts untrusted text into `innerHTML`: text via `textContent`, links only
  `http(s)` with `rel="noopener noreferrer"`.
* Outbound fetches: only DeepSeek, the image sources and Mailgun; image downloads are size-capped
  and content-sniffed; nothing user-supplied is fetched by the server except through DeepSeek's
  Fetch API.

## Configuration (environment, or a `.env` file in the working directory)

| Variable | Default | Meaning |
|---|---|---|
| `ADDR` | `127.0.0.1:8080` | listen address (`0.0.0.0:8080` behind a proxy / in Docker) |
| `PUBLIC_URL` | `http://localhost:8080` | the public origin, for links and cookie `Secure` |
| `DATA_DIR` | `./data` | SQLite database, theme images, outbox |
| `DEEPSEEK_API_KEY` | — | required for the AI features |
| `DEEPSEEK_BASE_URL` | `https://api.deepseek.com` | tests point it at the mock |
| `DEEPSEEK_MODEL` | `deepseek-flash` | keep everything on Flash |
| `MAILGUN_API_KEY`, `MAILGUN_DOMAIN`, `MAILGUN_SENDER_EMAIL` | — | real email; outbox otherwise |
| `MAILGUN_BASE_URL` | US then EU | tests point it at the mock |
| `EMAIL_DIGESTS` | off | `on` sends emails about new finds; the welcome and password emails always go out |
| `OPENVERSE_URL`, `COMMONS_API_URL` | public APIs | tests point them at the mock |
| `HTTP_THREADS` | `8` | HTTP worker threads |
| `MAX_CONCURRENT_RUNS` | `8` | run worker threads |
| `DAILY_SPEND_LIMIT_USD` | `10.00` | spend guard across all users |
| `SIGNUP_LIMIT_PER_IP` | `100` | signups per network address per hour |
| `LOGIN_LIMIT_PER_IP` | `200` | sign-in attempts per network address per 10 minutes (10 wrong passwords lock an account for 10 minutes) |
| `MANUAL_RUNS_PER_DAY` | `6` | per-user manual refresh cap |
| `DEFAULT_FREQUENCY` | `weekly` | for new accounts |
| `TRUST_PROXY` | `false` (`true` on Render) | use `X-Forwarded-For` / `X-Forwarded-Proto` |
| `TRUST_PROXY_HOPS` | `1` (`2` on Render) | proxies in front that each add an `X-Forwarded-For` entry |
| `CLIENT_IP_HEADER` | unset (`CF-Connecting-IP` on Render) | edge header holding the visitor's address, used first |
| `WEB_DIR` | — | serve the web client from disk (development) |
| `LOG` | `info` | `debug` adds per-call AI logs |

## Testing

* Unit tests in every crate (`cargo test --workspace`), no network.
* `tests/mock/server.py`: one deterministic mock for DeepSeek (stage-aware chat replies, search,
  fetch, balance), Openverse, Commons, image bytes and Mailgun, plus failure injection.
* Server integration tests start the real binary against the mock with a temp `DATA_DIR`.
* `tests/e2e`: Playwright (pinned `playwright@1.64.1`, Chromium already cached on this machine)
  drives sign-up → onboarding → dashboard on desktop and mobile widths, with screenshots.
* Live checks against the real DeepSeek API are manual, few, and budgeted (see DEVELOPMENT.md).
