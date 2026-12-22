-- A database as the version before individuals left it: schema version 1, two businesses, what was found
-- for one of them, and a refresh that was still waiting when the server stopped. Both passwords are
-- "correct horse battery". The schema is SCHEMA_V1 of src/db.rs; never bring it up to date.
CREATE TABLE meta(key TEXT PRIMARY KEY, value TEXT);
INSERT INTO meta(key, value) VALUES('schema_version', '1');

CREATE TABLE IF NOT EXISTS users(
  id INTEGER PRIMARY KEY,
  email TEXT NOT NULL UNIQUE COLLATE NOCASE,
  password_hash TEXT NOT NULL,
  business_name TEXT NOT NULL,
  website TEXT NOT NULL DEFAULT '',
  created_at INTEGER NOT NULL,
  onboarding TEXT NOT NULL DEFAULT 'researching',
  profile_json TEXT NOT NULL DEFAULT '{}',
  intel_json TEXT,
  theme_json TEXT,
  ai_json TEXT,
  frequency TEXT NOT NULL DEFAULT 'weekly',
  email_digest INTEGER NOT NULL DEFAULT 1,
  next_run_at INTEGER,
  last_run_at INTEGER,
  last_ip TEXT
);
CREATE INDEX IF NOT EXISTS users_due ON users(next_run_at) WHERE next_run_at IS NOT NULL;

CREATE TABLE IF NOT EXISTS sessions(
  token_hash TEXT PRIMARY KEY,
  user_id INTEGER NOT NULL REFERENCES users(id) ON DELETE CASCADE,
  created_at INTEGER NOT NULL,
  expires_at INTEGER NOT NULL,
  last_seen_at INTEGER NOT NULL
);
CREATE INDEX IF NOT EXISTS sessions_user ON sessions(user_id);
CREATE INDEX IF NOT EXISTS sessions_expiry ON sessions(expires_at);

CREATE TABLE IF NOT EXISTS password_resets(
  token_hash TEXT PRIMARY KEY,
  user_id INTEGER NOT NULL REFERENCES users(id) ON DELETE CASCADE,
  expires_at INTEGER NOT NULL,
  used INTEGER NOT NULL DEFAULT 0
);
CREATE INDEX IF NOT EXISTS password_resets_user ON password_resets(user_id);

CREATE TABLE IF NOT EXISTS runs(
  id INTEGER PRIMARY KEY,
  user_id INTEGER NOT NULL REFERENCES users(id) ON DELETE CASCADE,
  kind TEXT NOT NULL,
  status TEXT NOT NULL,
  trigger TEXT NOT NULL,
  attempts INTEGER NOT NULL DEFAULT 0,
  created_at INTEGER NOT NULL,
  started_at INTEGER,
  finished_at INTEGER,
  progress_json TEXT,
  log_json TEXT,
  stats_json TEXT,
  input_json TEXT,
  error TEXT
);
CREATE INDEX IF NOT EXISTS runs_user ON runs(user_id, kind, status);
CREATE INDEX IF NOT EXISTS runs_status ON runs(status);
CREATE INDEX IF NOT EXISTS runs_finished ON runs(finished_at);
CREATE UNIQUE INDEX IF NOT EXISTS runs_one_active ON runs(user_id) WHERE status IN ('queued', 'running');

CREATE TABLE IF NOT EXISTS opportunities(
  id INTEGER PRIMARY KEY,
  user_id INTEGER NOT NULL REFERENCES users(id) ON DELETE CASCADE,
  url_key TEXT NOT NULL,
  data_json TEXT NOT NULL,
  score INTEGER NOT NULL,
  category TEXT NOT NULL,
  deadline TEXT,
  status TEXT NOT NULL DEFAULT 'active',
  vote INTEGER NOT NULL DEFAULT 0,
  first_seen_run INTEGER,
  last_seen_run INTEGER,
  first_seen_at INTEGER NOT NULL,
  last_seen_at INTEGER NOT NULL,
  updated_at INTEGER NOT NULL,
  UNIQUE(user_id, url_key)
);
CREATE INDEX IF NOT EXISTS opportunities_user_status ON opportunities(user_id, status);

CREATE TABLE IF NOT EXISTS steering(
  id INTEGER PRIMARY KEY,
  user_id INTEGER NOT NULL REFERENCES users(id) ON DELETE CASCADE,
  text TEXT NOT NULL,
  created_at INTEGER NOT NULL
);
CREATE INDEX IF NOT EXISTS steering_user ON steering(user_id);

CREATE TABLE IF NOT EXISTS emails(
  id INTEGER PRIMARY KEY,
  user_id INTEGER REFERENCES users(id) ON DELETE CASCADE,
  kind TEXT NOT NULL,
  to_addr TEXT NOT NULL,
  subject TEXT NOT NULL,
  delivery TEXT,
  error TEXT,
  created_at INTEGER NOT NULL
);
CREATE INDEX IF NOT EXISTS emails_user ON emails(user_id);
CREATE INDEX IF NOT EXISTS emails_created ON emails(created_at);

CREATE TABLE IF NOT EXISTS oauth_states(
  state TEXT PRIMARY KEY,
  user_id INTEGER NOT NULL REFERENCES users(id) ON DELETE CASCADE,
  provider TEXT NOT NULL,
  verifier TEXT NOT NULL,
  expires_at INTEGER NOT NULL
);

CREATE TABLE IF NOT EXISTS connections(
  id INTEGER PRIMARY KEY,
  user_id INTEGER NOT NULL REFERENCES users(id) ON DELETE CASCADE,
  provider TEXT NOT NULL,
  credential TEXT NOT NULL,
  mode TEXT NOT NULL,
  enforcement TEXT NOT NULL,
  account_json TEXT NOT NULL DEFAULT '{}',
  status TEXT NOT NULL DEFAULT 'ok',
  error TEXT,
  connected_at INTEGER NOT NULL,
  last_used_at INTEGER,
  UNIQUE(user_id, provider)
);

CREATE TABLE IF NOT EXISTS audit_events(
  id INTEGER PRIMARY KEY,
  user_id INTEGER NOT NULL REFERENCES users(id) ON DELETE CASCADE,
  provider TEXT NOT NULL,
  action TEXT NOT NULL,
  method TEXT NOT NULL,
  target TEXT NOT NULL,
  status INTEGER NOT NULL,
  bytes INTEGER NOT NULL,
  ms INTEGER NOT NULL,
  at INTEGER NOT NULL,
  note TEXT NOT NULL DEFAULT ''
);
CREATE INDEX IF NOT EXISTS audit_events_user ON audit_events(user_id, id);

INSERT INTO users(id, email, password_hash, business_name, website, created_at, onboarding, profile_json, intel_json, theme_json, frequency, email_digest, last_run_at, last_ip) VALUES(
  1, 'ops@harbourhygiene.example', '$argon2id$v=19$m=19456,t=2,p=1$qzmkc1s3uRMYMzD1+f3SKg$AFBf6mBUmYnxGB4MrTJqrp8vO+RsZHyRz7I16IhrrTA', 'Harbour Hygiene', 'https://harbourhygiene.example', 1795136000, 'ready', '{"avoid": "", "goals": "Win two hospital contracts", "headline": "Commercial cleaning for offices and clinics", "industry": "Cleaning services", "interests": ["green cleaning"], "languages": ["English"], "links": [], "location": "Cape Town, South Africa", "organization": "Harbour Hygiene", "reach": "national", "research": {"confidence": 0.8, "researched_at": 1795222400, "sources": ["https://harbourhygiene.example"], "summary": "We read the website."}, "seeking": ["sales", "partners"], "skills": ["office cleaning"], "stage": "established", "website": "https://harbourhygiene.example"}', '{"confidence": 0.8, "overview": {"headquarters": "Cape Town, South Africa", "industry": "Commercial cleaning", "summary": "Harbour Hygiene cleans offices in Cape Town."}, "updated_at": 1795222400}', '{"accent": "#0f6b5c", "built_for": "", "fallback": false, "file": null, "image": null, "label": "Cleaning", "version": 1}', 'monthly', 1, 1795827200, '81.2.69.160');
INSERT INTO users(id, email, password_hash, business_name, website, created_at, onboarding, profile_json) VALUES(
  2, 'hello@tidewatertools.example', '$argon2id$v=19$m=19456,t=2,p=1$qzmkc1s3uRMYMzD1+f3SKg$AFBf6mBUmYnxGB4MrTJqrp8vO+RsZHyRz7I16IhrrTA', 'Tidewater Tools', 'https://tidewatertools.example', 1795913600, 'review', '{"headline": "Tool hire in Durban", "organization": "Tidewater Tools", "website": "https://tidewatertools.example"}');
INSERT INTO runs(id, user_id, kind, status, trigger, created_at, started_at, finished_at, progress_json, log_json, stats_json) VALUES(
  1, 1, 'discover', 'done', 'signup', 1795827200, 1795827200, 1795827260, '{"message": "Found 3 new opportunities", "percent": 100, "stage": "done"}', '[{"message": "Searching for tenders", "percent": 20, "stage": "searching"}]', '{"cost_usd": 0.02, "expired": 0, "new": 3, "refreshed": 0, "total": 3}');
INSERT INTO runs(id, user_id, kind, status, trigger, created_at, progress_json, log_json) VALUES(
  2, 1, 'discover', 'queued', 'manual', 1796000000, '{"message": "Waiting to start", "percent": 0, "stage": "queued"}', '[]');
INSERT INTO opportunities(id, user_id, url_key, data_json, score, category, deadline, status, vote, first_seen_run, last_seen_run, first_seen_at, last_seen_at, updated_at) VALUES(
  1, 1, 'tenders.example/libraries', '{"action": "Ask for the tender pack", "category": "sales", "deadline": "2099-01-31", "location": "Cape Town", "organization": "City of Cape Town", "score": 80, "site_icon": "", "source": "tenders.example", "summary": "Cleaning for public buildings.", "title": "Library cleaning tender", "url": "https://tenders.example/libraries", "value": "", "verified": true, "why": "You clean offices nearby."}', 84, 'sales', '2099-01-31', 'active', 0, 1, 1, 1795827200, 1795827200, 1795827200);
INSERT INTO opportunities(id, user_id, url_key, data_json, score, category, deadline, status, vote, first_seen_run, last_seen_run, first_seen_at, last_seen_at, updated_at) VALUES(
  2, 1, 'tenders.example/clinics', '{"action": "Ask for the tender pack", "category": "partners", "deadline": null, "location": "Cape Town", "organization": "City of Cape Town", "score": 80, "site_icon": "", "source": "tenders.example", "summary": "Cleaning for public buildings.", "title": "Clinic hygiene partner", "url": "https://tenders.example/clinics", "value": "", "verified": true, "why": "You clean offices nearby."}', 78, 'partners', NULL, 'saved', 1, 1, 1, 1795827200, 1795827200, 1795827200);
INSERT INTO opportunities(id, user_id, url_key, data_json, score, category, deadline, status, vote, first_seen_run, last_seen_run, first_seen_at, last_seen_at, updated_at) VALUES(
  3, 1, 'tenders.example/schools', '{"action": "Ask for the tender pack", "category": "sales", "deadline": null, "location": "Cape Town", "organization": "City of Cape Town", "score": 80, "site_icon": "", "source": "tenders.example", "summary": "Cleaning for public buildings.", "title": "School deep clean", "url": "https://tenders.example/schools", "value": "", "verified": true, "why": "You clean offices nearby."}', 61, 'sales', NULL, 'dismissed', -1, 1, 1, 1795827200, 1795827200, 1795827200);
INSERT INTO opportunities(id, user_id, url_key, data_json, score, category, deadline, status, vote, first_seen_run, last_seen_run, first_seen_at, last_seen_at, updated_at) VALUES(
  4, 1, 'tenders.example/harbour', '{"action": "Ask for the tender pack", "category": "sales", "deadline": "2026-11-01", "location": "Cape Town", "organization": "City of Cape Town", "score": 80, "site_icon": "", "source": "tenders.example", "summary": "Cleaning for public buildings.", "title": "Harbour office round", "url": "https://tenders.example/harbour", "value": "", "verified": true, "why": "You clean offices nearby."}', 55, 'sales', '2026-11-01', 'expired', 0, 1, 1, 1795827200, 1795827200, 1795827200);
INSERT INTO steering(user_id, text, created_at) VALUES(
  1, 'More public-sector tenders', 1795913600);
