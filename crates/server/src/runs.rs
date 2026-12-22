//! Background runs: a queue in the `runs` table, `MAX_CONCURRENT_RUNS` worker threads claiming
//! from it, and the four kinds of run:
//!
//! * `discover`: engine::discover with what the account already has and its steering, then the
//!   merge/prune rules of docs/ARCHITECTURE.md ("Applying a discovery") in one transaction with
//!   the run's completion; the page theme and a person's guide are built in parallel when missing
//!   or outdated; a digest email goes out when there are new finds.
//! * `research`: researches the business and drafts its profile and intel dossier (onboarding
//!   `researching` → `review`, also on failure, with the reason); later runs refresh the intel.
//!   For a person it drafts the profile from what they wrote ([`draft`]).
//! * `guide`: builds a person's guide again, and nothing else.
//! * `theme`: engine::theme_hint + imagery::find_background, bytes stored in `DATA_DIR/themes/`.
//!
//! What a run may know about an account is a [`Subject`]: searches and prompts never see who a
//! person is.
//!
//! Progress is kept in memory and written to the run row at most every ~300 ms by a small flusher
//! thread, so the web client can poll it. Panics are caught per run. At start-up, runs a crash left
//! `running` are queued again (attempts + 1) and fail for good after three attempts; a graceful
//! shutdown puts unfinished runs back without counting an attempt.

use std::collections::{HashMap, HashSet, VecDeque};
use std::panic::{AssertUnwindSafe, catch_unwind};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Condvar, Mutex};
use std::thread::JoinHandle;
use std::time::{Duration, Instant};

use model::{Audience, Guide, KnownOpportunity, Opportunity, Profile, Progress, Steering};
use rusqlite::{Connection, OptionalExtension, Row};
use serde_json::{Value, json};

use crate::users::{GuideRecord, ThemeRecord, User, default_accent, guide_key, subject_key};
use crate::util::{self, lock};
use crate::words::words;
use crate::{app, db, mail};

const MAX_ATTEMPTS: i64 = 3;
const LOG_LEN: usize = 16;
const FLUSH_EVERY: Duration = Duration::from_millis(300);
/// A run still `running` after this long is stopped and failed by the scheduler's watchdog.
pub const RUN_TIMEOUT_SECS: i64 = 45 * 60;
/// Opportunities kept active per person (the rest are pruned, lowest score first).
const MAX_ACTIVE: i64 = 40;
/// A discovery that failed for a passing reason is tried again after this long, however it was started.
/// When that is a `retry` which fails as well, the ordinary schedule goes on.
pub const RETRY_AFTER_SECS: i64 = 2 * 3600;
/// Runs waiting for the daily spend guard are pushed back this long.
pub const BUDGET_DELAY_SECS: i64 = 3600;

const MSG_AI_FAILED: &str = "We couldn't reach the search service just now. We'll try again soon.";
const MSG_GUIDE_FAILED: &str =
    "We couldn't refresh your guide this time. What you had is still here.";
const MSG_THEME_FAILED: &str =
    "We couldn't refresh the look of your page just now. Please try again later.";
const MSG_INTERNAL: &str =
    "Something went wrong on our side while working on this. We'll try again later.";
pub const MSG_TIMEOUT: &str =
    "This took far longer than it should, so we stopped it. We'll try again later.";
const MSG_ABANDONED: &str =
    "This was interrupted too many times, so we stopped trying. Please start it again.";

// ---------------------------------------------------------------------------------------------
// Rows and JSON
// ---------------------------------------------------------------------------------------------

#[derive(Clone, Debug)]
pub struct RunRow {
    pub id: i64,
    pub user_id: i64,
    pub kind: String,
    pub status: String,
    pub trigger: String,
    pub attempts: i64,
    pub created_at: i64,
    pub started_at: Option<i64>,
    pub finished_at: Option<i64>,
    pub progress_json: Option<String>,
    pub log_json: Option<String>,
    pub stats_json: Option<String>,
    pub input_json: Option<String>,
    pub error: Option<String>,
}

const COLS: &str = "id, user_id, kind, status, trigger, attempts, created_at, started_at, finished_at, progress_json, log_json, stats_json, input_json, error";

fn from_row(r: &Row) -> rusqlite::Result<RunRow> {
    Ok(RunRow {
        id: r.get(0)?,
        user_id: r.get(1)?,
        kind: r.get(2)?,
        status: r.get(3)?,
        trigger: r.get(4)?,
        attempts: r.get(5)?,
        created_at: r.get(6)?,
        started_at: r.get(7)?,
        finished_at: r.get(8)?,
        progress_json: r.get(9)?,
        log_json: r.get(10)?,
        stats_json: r.get(11)?,
        input_json: r.get(12)?,
        error: r.get(13)?,
    })
}

impl RunRow {
    /// The API's Run object.
    pub fn json(&self) -> Value {
        let parse = |s: &Option<String>| {
            s.as_deref()
                .and_then(|s| serde_json::from_str::<Value>(s).ok())
        };
        let summary = (self.kind == "discover" && self.status == "done")
            .then(|| parse(&self.stats_json))
            .flatten()
            .map(|s| json!({ "new": s["new"], "refreshed": s["refreshed"], "expired": s["expired"], "total": s["total"] }));
        json!({
            "id": self.id,
            "kind": self.kind,
            "status": self.status,
            "trigger": self.trigger,
            "created_at": self.created_at,
            "started_at": self.started_at,
            "finished_at": self.finished_at,
            "progress": parse(&self.progress_json).unwrap_or(Value::Null),
            "log": parse(&self.log_json).filter(Value::is_array).unwrap_or_else(|| json!([])),
            "error": self.error,
            "summary": summary,
        })
    }
}

pub fn get(c: &Connection, id: i64) -> rusqlite::Result<Option<RunRow>> {
    c.prepare_cached(&format!("SELECT {COLS} FROM runs WHERE id = ?1"))?
        .query_row([id], from_row)
        .optional()
}

/// The user's queued or running run.
pub fn active(c: &Connection, user_id: i64) -> rusqlite::Result<Option<RunRow>> {
    c.prepare_cached(&format!("SELECT {COLS} FROM runs WHERE user_id = ?1 AND status IN ('queued', 'running') ORDER BY id DESC LIMIT 1"))?
        .query_row([user_id], from_row)
        .optional()
}

/// The user's most recently finished run, of any kind.
pub fn last_finished(c: &Connection, user_id: i64) -> rusqlite::Result<Option<RunRow>> {
    c.prepare_cached(&format!("SELECT {COLS} FROM runs WHERE user_id = ?1 AND status IN ('done', 'failed') ORDER BY id DESC LIMIT 1"))?
        .query_row([user_id], from_row)
        .optional()
}

fn progress_text(p: &Progress) -> String {
    serde_json::to_string(p).unwrap_or_else(|_| "null".into())
}

// ---------------------------------------------------------------------------------------------
// Queue
// ---------------------------------------------------------------------------------------------

pub enum Enqueued {
    New(RunRow),
    /// The user already had an active run (one at a time); this is it.
    Existing(RunRow),
}

impl Enqueued {
    pub fn into_run(self) -> RunRow {
        match self {
            Enqueued::New(r) | Enqueued::Existing(r) => r,
        }
    }
}

/// Queue a run, or return the user's active one. Wakes the workers unless called inside a
/// transaction (the caller wakes them after committing).
pub fn enqueue(
    c: &Connection,
    user_id: i64,
    kind: &str,
    trigger: &str,
    input: Option<&Value>,
) -> rusqlite::Result<Enqueued> {
    if let Some(r) = active(c, user_id)? {
        return Ok(Enqueued::Existing(r));
    }
    let progress = progress_text(&Progress::new("queued", "Waiting to start", 0));
    let inserted = c.execute(
        &format!(
            "INSERT INTO runs(id, user_id, kind, status, trigger, created_at, progress_json, log_json, input_json) VALUES({}, ?1, ?2, 'queued', ?3, ?4, ?5, '[]', ?6)",
            db::next_id("runs")
        ),
        (user_id, kind, trigger, util::now(), progress, input.map(Value::to_string)),
    );
    match inserted {
        Ok(_) => {
            let id = c.last_insert_rowid();
            if c.is_autocommit() {
                wake_workers();
            }
            get(c, id)?
                .map(Enqueued::New)
                .ok_or(rusqlite::Error::QueryReturnedNoRows)
        }
        // The partial unique index caught a concurrent enqueue for the same user.
        Err(e) if db::is_constraint(&e) => active(c, user_id)?.map(Enqueued::Existing).ok_or(e),
        Err(e) => Err(e),
    }
}

/// How many runs of `kind` (optionally only these triggers) the user started in the last 24 h,
/// and when the oldest of them leaves the window: Some(seconds) when `limit` is reached.
pub fn daily_limit(
    c: &Connection,
    user_id: i64,
    kind: &str,
    triggers: &[&str],
    limit: i64,
) -> rusqlite::Result<Option<i64>> {
    let now = util::now();
    let mut sql = String::from(
        "SELECT COUNT(*), MIN(created_at) FROM runs WHERE user_id = ?1 AND kind = ?2 AND created_at > ?3",
    );
    if !triggers.is_empty() {
        let list: Vec<String> = triggers
            .iter()
            .map(|t| format!("'{}'", t.replace('\'', "")))
            .collect();
        sql.push_str(&format!(" AND trigger IN ({})", list.join(", ")));
    }
    let (count, oldest): (i64, Option<i64>) =
        c.query_row(&sql, (user_id, kind, now - 86_400), |r| {
            Ok((r.get(0)?, r.get(1)?))
        })?;
    Ok((count >= limit).then(|| oldest.map_or(3600, |o| o + 86_400 - now).max(1)))
}

/// Estimated AI spend of all runs in the last 24 hours, in USD, those of deleted accounts included.
pub fn spent_last_day(c: &Connection) -> rusqlite::Result<f64> {
    c.query_row(
        "SELECT COALESCE((SELECT SUM(json_extract(stats_json, '$.cost_usd')) FROM runs WHERE stats_json IS NOT NULL AND COALESCE(finished_at, started_at, created_at) > ?1), 0.0) \
         + COALESCE((SELECT SUM(json_extract(value, '$.usd')) FROM meta WHERE key LIKE 'spent_%' AND json_extract(value, '$.at') > ?1), 0.0)",
        [util::now() - 86_400],
        |r| r.get(0),
    )
}

/// An account is about to go, and its runs with it: what they cost in the last day still counts,
/// or deleting an account would lift the limit. Nothing in it says whose it was.
pub fn keep_spent(c: &Connection, user_id: i64) -> rusqlite::Result<()> {
    let now = util::now();
    c.execute(
        "DELETE FROM meta WHERE key LIKE 'spent_%' AND json_extract(value, '$.at') <= ?1",
        [now - 86_400],
    )?;
    c.execute(
        "INSERT INTO meta(key, value) SELECT 'spent_' || hex(randomblob(8)), json_object('usd', SUM(json_extract(stats_json, '$.cost_usd')), 'at', ?2) \
         FROM runs WHERE user_id = ?1 AND stats_json IS NOT NULL AND COALESCE(finished_at, started_at, created_at) > ?3 HAVING COUNT(*) > 0",
        (user_id, now, now - 86_400),
    )?;
    Ok(())
}

/// True when the daily spend guard says new AI work must wait.
pub fn over_budget(c: &Connection) -> rusqlite::Result<bool> {
    Ok(spent_last_day(c)? >= app().cfg.daily_spend_limit_usd)
}

// ---------------------------------------------------------------------------------------------
// Registry: cancel flags, follow-ups, worker wake-ups
// ---------------------------------------------------------------------------------------------

#[derive(Default)]
pub struct Registry {
    /// run id → (user id, cancel flag) for every run executing in this process.
    running: Mutex<HashMap<i64, (i64, Arc<AtomicBool>)>>,
    /// user id → trigger of a discovery to start as soon as their current run finishes.
    followups: Mutex<HashMap<i64, &'static str>>,
    generation: Mutex<u64>,
    wake: Condvar,
}

impl Registry {
    fn register(&self, run_id: i64, user_id: i64) -> Arc<AtomicBool> {
        let flag = Arc::new(AtomicBool::new(app().stopping()));
        lock(&self.running).insert(run_id, (user_id, Arc::clone(&flag)));
        flag
    }

    fn unregister(&self, run_id: i64) {
        lock(&self.running).remove(&run_id);
    }

    /// Ask every executing run to stop at its next step (shutdown).
    pub fn cancel_all(&self) {
        for (_, flag) in lock(&self.running).values() {
            flag.store(true, Ordering::SeqCst);
        }
    }

    pub fn cancel_run(&self, run_id: i64) {
        if let Some((_, flag)) = lock(&self.running).get(&run_id) {
            flag.store(true, Ordering::SeqCst);
        }
    }

    pub fn cancel_user(&self, user_id: i64) {
        for (uid, flag) in lock(&self.running).values() {
            if *uid == user_id {
                flag.store(true, Ordering::SeqCst);
            }
        }
        lock(&self.followups).remove(&user_id);
    }

    /// Start a discovery for this user right after their current run (their profile or steering
    /// changed while it was already under way).
    pub fn want_followup(&self, user_id: i64, trigger: &'static str) {
        lock(&self.followups).insert(user_id, trigger);
    }

    fn take_followup(&self, user_id: i64) -> Option<&'static str> {
        lock(&self.followups).remove(&user_id)
    }
}

fn generation() -> u64 {
    *lock(&app().runs.generation)
}

/// Tell idle workers there may be something to claim.
pub fn wake_workers() {
    let r = &app().runs;
    *lock(&r.generation) += 1;
    r.wake.notify_all();
}

fn wait_for_work(seen: u64, timeout: Duration) {
    let r = &app().runs;
    let guard = lock(&r.generation);
    let _ = r
        .wake
        .wait_timeout_while(guard, timeout, |g| *g == seen && !app().stopping());
}

// ---------------------------------------------------------------------------------------------
// Workers, recovery, shutdown
// ---------------------------------------------------------------------------------------------

pub fn start_workers(n: usize) -> Vec<JoinHandle<()>> {
    (0..n.max(1))
        .filter_map(|i| {
            match std::thread::Builder::new()
                .name(format!("run-{i}"))
                .spawn(worker)
            {
                Ok(h) => Some(h),
                Err(e) => {
                    error!("couldn't start a run worker: {e}");
                    None
                }
            }
        })
        .collect()
}

fn worker() {
    while !app().stopping() {
        let seen = generation();
        match claim() {
            Ok(Some(run)) => execute(run),
            Ok(None) => wait_for_work(seen, Duration::from_secs(5)),
            Err(e) => {
                error!("run queue: {e}");
                std::thread::sleep(Duration::from_secs(1));
            }
        }
    }
}

/// Atomically take the oldest queued run.
fn claim() -> rusqlite::Result<Option<RunRow>> {
    let c = db::conn()?;
    let progress = progress_text(&Progress::new("starting", "Getting started", 1));
    c.prepare_cached(&format!(
        "UPDATE runs SET status = 'running', started_at = ?1, progress_json = ?2 \
         WHERE id = (SELECT id FROM runs WHERE status = 'queued' ORDER BY id LIMIT 1) AND status = 'queued' RETURNING {COLS}"
    ))?
    .query_row((util::now(), progress), from_row)
    .optional()
}

/// At start-up: runs a crash left `running` go back to the queue (attempts + 1); after three
/// attempts they fail. Accounts left `researching` without a research run move on to `review`.
pub fn recover() -> rusqlite::Result<()> {
    let c = db::conn()?;
    let tx = db::write_tx(&c)?;
    let progress = progress_text(&Progress::new("queued", "Picking up where we left off", 0));
    let requeued = tx.execute(
        "UPDATE runs SET status = 'queued', attempts = attempts + 1, started_at = NULL, progress_json = ?1 WHERE status = 'running'",
        [&progress],
    )?;
    let given_up: Vec<(i64, String, String)> = tx
        .prepare(
            "UPDATE runs SET status = 'failed', finished_at = ?1 WHERE status = 'queued' AND attempts >= ?2 \
             RETURNING id, kind, (SELECT u.kind FROM users u WHERE u.id = user_id)",
        )?
        .query_map((util::now(), MAX_ATTEMPTS), |r| {
            Ok((r.get(0)?, r.get(1)?, r.get(2)?))
        })?
        .collect::<rusqlite::Result<_>>()?;
    for (id, kind, account) in &given_up {
        // After research or a draft comes the form, which has nothing to start again.
        let message = match Audience::parse(account) {
            Some(account) if kind == "research" => words(account).draft_failed,
            _ => MSG_ABANDONED,
        };
        tx.execute(
            "UPDATE runs SET error = ?2, progress_json = ?3 WHERE id = ?1",
            (
                id,
                message,
                progress_text(&Progress::new("failed", message, 0)),
            ),
        )?;
        clear_earlier_feeds(&tx, *id)?;
    }
    tx.execute(
        "UPDATE users SET onboarding = 'review' WHERE onboarding = 'researching' AND NOT EXISTS \
         (SELECT 1 FROM runs WHERE runs.user_id = users.id AND runs.kind = 'research' AND runs.status IN ('queued', 'running'))",
        [],
    )?;
    tx.commit()?;
    if requeued > 0 {
        info!(
            "recovered {requeued} interrupted run(s) ({} gave up after {MAX_ATTEMPTS} attempts)",
            given_up.len()
        );
    }
    Ok(())
}

/// On shutdown: whatever is still running goes back to the queue, without counting an attempt.
pub fn requeue_unfinished() -> rusqlite::Result<usize> {
    let c = db::conn()?;
    let progress = progress_text(&Progress::new("queued", "Picking up where we left off", 0));
    c.execute("UPDATE runs SET status = 'queued', started_at = NULL, progress_json = ?1 WHERE status = 'running'", [progress])
}

/// Why a run didn't complete.
enum RunError {
    /// Asked to stop: shutting down (the run is requeued) or stopped by the watchdog.
    Cancelled,
    /// The account was deleted while the run was under way.
    Gone,
    /// Fail with a message for the person.
    Failed { message: String, retry: Retry },
}

/// What a failed discovery means for the schedule.
#[derive(Clone, Copy, PartialEq)]
enum Retry {
    /// Nothing: wait for the next regular refresh.
    No,
    /// A scheduled run failed for a passing reason: try once more in a couple of hours.
    Soon,
    /// The spend guard: try again in an hour.
    Budget,
}

impl RunError {
    fn failed(message: &str, retry: Retry) -> RunError {
        RunError::Failed {
            message: message.to_string(),
            retry,
        }
    }
}

impl From<rusqlite::Error> for RunError {
    fn from(e: rusqlite::Error) -> RunError {
        error!("run: database: {e}");
        RunError::failed(MSG_INTERNAL, Retry::Soon)
    }
}

/// What an engine error means for the run. `stage`: how far it was, for the log.
fn engine_error(
    e: engine::Error,
    user: &User,
    run: &RunRow,
    stage: &str,
    failed_message: &str,
) -> RunError {
    let words = words(user.kind);
    match e {
        engine::Error::Cancelled => RunError::Cancelled,
        engine::Error::EmptyProfile => RunError::failed(words.too_empty, Retry::No),
        engine::Error::Ai(e) => {
            log_ai_error(&e, user, run, stage);
            // It says we'll try again, and of what a person starts only a search is.
            if e.is_account_problem() && (user.kind.is_business() || run.kind == "discover") {
                RunError::failed(words.account_problem, Retry::No)
            } else {
                RunError::failed(failed_message, Retry::Soon)
            }
        }
    }
}

/// The service's reply can repeat what someone wrote about themselves, so for a person the log only
/// says where it happened and the status.
fn log_ai_error(e: &deepseek::Error, user: &User, run: &RunRow, stage: &str) {
    let what = match user.kind {
        Audience::Business => e.to_string(),
        Audience::Individual => {
            format!(
                "run {} ({}), {stage}: status {}",
                run.id,
                run.kind,
                e.status()
            )
        }
    };
    if e.is_account_problem() {
        error!("AI account problem: {what}");
    } else {
        warn!("AI error: {what}");
    }
}

fn execute(run: RunRow) {
    let started = Instant::now();
    let cancel = app().runs.register(run.id, run.user_id);
    let sink = Sink::new(run.id);
    debug!(
        "run {} started: {} ({}) for user {}, attempt {}",
        run.id,
        run.kind,
        run.trigger,
        run.user_id,
        run.attempts + 1
    );
    let outcome = catch_unwind(AssertUnwindSafe(|| match run.kind.as_str() {
        "discover" => discover(&run, &sink, &cancel),
        "research" => research(&run, &sink, &cancel),
        "theme" => theme(&run, &sink, &cancel),
        "guide" => guide(&run, &sink, &cancel),
        other => Err(RunError::failed(
            &format!("Unknown kind of run: {other}"),
            Retry::No,
        )),
    }));
    app().runs.unregister(run.id);
    let result = outcome.unwrap_or_else(|_| {
        error!("run {} ({}) panicked", run.id, run.kind);
        Err(RunError::failed(MSG_INTERNAL, Retry::Soon))
    });
    let secs = started.elapsed().as_secs_f32();
    match result {
        Ok(()) => info!(
            "run {} ({} {}, user {}) done in {secs:.1}s",
            run.id, run.kind, run.trigger, run.user_id
        ),
        Err(RunError::Cancelled) if app().stopping() => {
            let requeued = db::conn().and_then(|c| {
                let progress = progress_text(&Progress::new("queued", "Picking up where we left off", 0));
                c.execute("UPDATE runs SET status = 'queued', started_at = NULL, progress_json = ?2 WHERE id = ?1 AND status = 'running'", (run.id, progress))
            });
            match requeued {
                Ok(_) => info!(
                    "run {} paused for shutdown; it resumes on the next start",
                    run.id
                ),
                Err(e) => error!("couldn't requeue run {}: {e}", run.id),
            }
        }
        Err(RunError::Cancelled) => fail(&run, &sink, MSG_TIMEOUT, Retry::Soon),
        Err(RunError::Gone) => debug!("run {}: the account is gone", run.id),
        Err(RunError::Failed { message, retry }) => {
            info!(
                "run {} ({} {}, user {}) failed after {secs:.1}s: {message}",
                run.id, run.kind, run.trigger, run.user_id
            );
            fail(&run, &sink, &message, retry);
        }
    }
}

/// Mark a run failed and undo what its kind started: research goes on to `review`, and a discovery is
/// tried again later.
fn fail(run: &RunRow, sink: &Sink, message: &str, retry: Retry) {
    let result = (|| -> rusqlite::Result<bool> {
        let c = db::conn()?;
        let tx = db::write_tx(&c)?;
        let message = failure_text(&tx, run.user_id, &run.kind, message)?;
        sink.finish(Progress::new("failed", message.clone(), sink.percent()));
        if !finish_row(&tx, run.id, "failed", sink, None, Some(&message))? {
            return Ok(false); // already finished by the watchdog or requeued by a shutdown
        }
        let now = util::now();
        if run.kind == "research" {
            tx.execute("UPDATE users SET onboarding = 'review' WHERE id = ?1 AND onboarding = 'researching'", [run.user_id])?;
        }
        if run.kind == "discover" {
            match retry {
                Retry::Budget => {
                    tx.execute(
                        "UPDATE users SET next_run_at = ?2 WHERE id = ?1 AND onboarding = 'ready'",
                        (run.user_id, now + BUDGET_DELAY_SECS),
                    )?;
                }
                // Unless they turned the schedule off while this ran.
                Retry::Soon if run.trigger != "retry" => {
                    tx.execute(
                        "UPDATE users SET next_run_at = ?2 WHERE id = ?1 AND onboarding = 'ready' AND frequency != 'off'",
                        (run.user_id, now + RETRY_AFTER_SECS),
                    )?;
                }
                _ => {}
            }
        }
        let follow = start_followup(&tx, run.user_id)?;
        tx.commit()?;
        Ok(follow)
    })();
    match result {
        Ok(true) => wake_workers(),
        Ok(false) => {}
        Err(e) => error!("couldn't record the failure of run {}: {e}", run.id),
    }
}

/// What a failed run says. Only a search on a schedule is tried again by itself, so nothing else may
/// promise that.
pub fn failure_text(
    c: &Connection,
    user_id: i64,
    kind: &str,
    message: &str,
) -> rusqlite::Result<String> {
    let scheduled = "SELECT frequency != 'off' FROM users WHERE id = ?1";
    let by_itself = kind == "discover"
        && c.query_row(scheduled, [user_id], |r| r.get(0))
            .optional()?
            .unwrap_or(false);
    if by_itself {
        return Ok(message.to_string());
    }
    let ask = "Please try again later.";
    Ok(message
        .replace("We'll try again soon.", ask)
        .replace("We'll try again later.", ask)
        .replace(", and we'll try again later.", &format!(". {ask}")))
}

/// Complete a run row (only if it is still `running`: the watchdog or a shutdown may have taken
/// it back). Returns true when the row was updated.
fn finish_row(
    c: &Connection,
    run_id: i64,
    status: &str,
    sink: &Sink,
    stats: Option<&Value>,
    error: Option<&str>,
) -> rusqlite::Result<bool> {
    let (progress, log) = sink.snapshot();
    let n = c.execute(
        "UPDATE runs SET status = ?2, finished_at = ?3, progress_json = ?4, log_json = ?5, stats_json = COALESCE(?6, stats_json), error = ?7 \
         WHERE id = ?1 AND status = 'running'",
        (run_id, status, util::now(), progress, log, stats.map(Value::to_string), error),
    )?;
    if n == 1 {
        clear_earlier_feeds(c, run_id)?;
    }
    Ok(n == 1)
}

/// Of a person's finished runs only the latest of each kind keeps its feed: ninety days of
/// "Searching: …" lines would be a diary of what they needed. `run_id` is the one that just
/// finished.
pub fn clear_earlier_feeds(c: &Connection, run_id: i64) -> rusqlite::Result<()> {
    c.prepare_cached(
        "UPDATE runs SET progress_json = NULL, log_json = NULL WHERE id < ?1 AND log_json IS NOT NULL \
         AND user_id = (SELECT r.user_id FROM runs r JOIN users u ON u.id = r.user_id WHERE r.id = ?1 AND u.kind = 'individual') \
         AND kind = (SELECT kind FROM runs WHERE id = ?1)",
    )?
    .execute([run_id])?;
    Ok(())
}

/// Queue the discovery someone asked for while their previous run was under way.
pub fn start_followup(c: &Connection, user_id: i64) -> rusqlite::Result<bool> {
    let Some(trigger) = app().runs.take_followup(user_id) else {
        return Ok(false);
    };
    let ready = c
        .query_row(
            "SELECT onboarding = 'ready' FROM users WHERE id = ?1",
            [user_id],
            |r| r.get::<_, bool>(0),
        )
        .optional()?
        .unwrap_or(false);
    if !ready {
        return Ok(false);
    }
    Ok(matches!(
        enqueue(c, user_id, "discover", trigger, None)?,
        Enqueued::New(_)
    ))
}

// ---------------------------------------------------------------------------------------------
// Progress
// ---------------------------------------------------------------------------------------------

/// The live progress of one run: the latest step and the last few, flushed to the run row.
struct Sink {
    run_id: i64,
    state: Mutex<SinkState>,
    /// The run's AI client, to record the spend so far with each flush (for the spend guard).
    ai: Mutex<Option<deepseek::Client>>,
}

struct SinkState {
    current: Progress,
    /// The step the run itself is at; `current` can be a side note.
    stage: String,
    log: VecDeque<Progress>,
    dirty: bool,
    last_write: Option<Instant>,
}

impl Sink {
    fn new(run_id: i64) -> Sink {
        Sink {
            run_id,
            state: Mutex::new(SinkState {
                current: Progress::new("starting", "Getting started", 1),
                stage: "starting".to_string(),
                log: VecDeque::new(),
                dirty: false,
                last_write: None,
            }),
            ai: Mutex::new(None),
        }
    }

    fn set_client(&self, ai: &deepseek::Client) {
        *lock(&self.ai) = Some(ai.clone());
    }

    fn percent(&self) -> u8 {
        lock(&self.state).current.percent
    }

    fn stage(&self) -> String {
        lock(&self.state).stage.clone()
    }

    /// A step of the main pipeline.
    fn report(&self, p: Progress) {
        lock(&self.state).stage = p.stage.clone();
        self.show(p);
    }

    /// The percentage only moves forward.
    fn show(&self, p: Progress) {
        let mut s = lock(&self.state);
        let percent = p.percent.max(s.current.percent).min(99);
        let p = Progress {
            percent,
            message: model::text::truncate(&model::text::squash(&p.message), 200),
            stage: p.stage,
        };
        push_log(&mut s.log, &p);
        s.current = p;
        s.dirty = true;
    }

    /// A side note from a parallel step (the theme): shown in the feed, keeps the percentage.
    fn note(&self, stage: &str, message: impl Into<String>) {
        let percent = self.percent();
        self.show(Progress::new(stage, message, percent));
    }

    /// The final step (done/failed), which may say 100%.
    fn finish(&self, p: Progress) {
        let mut s = lock(&self.state);
        push_log(&mut s.log, &p);
        s.current = p;
        s.dirty = true;
    }

    fn snapshot(&self) -> (String, String) {
        let s = lock(&self.state);
        (
            progress_text(&s.current),
            serde_json::to_string(&s.log).unwrap_or_else(|_| "[]".into()),
        )
    }

    /// Write the progress to the run row if it changed and the last write was long enough ago.
    fn flush_if_due(&self) {
        {
            let s = lock(&self.state);
            if !s.dirty || s.last_write.is_some_and(|t| t.elapsed() < FLUSH_EVERY) {
                return;
            }
        }
        let (progress, log) = self.snapshot();
        let cost = lock(&self.ai).as_ref().map(|ai| ai.usage().cost_usd);
        let written = db::conn().and_then(|c| {
            c.execute(
                "UPDATE runs SET progress_json = ?2, log_json = ?3, stats_json = COALESCE(?4, stats_json) WHERE id = ?1 AND status = 'running'",
                (self.run_id, progress, log, cost.map(|c| json!({ "cost_usd": c }).to_string())),
            )
        });
        let mut s = lock(&self.state);
        match written {
            Ok(_) => {
                s.dirty = false;
                s.last_write = Some(Instant::now());
            }
            Err(e) => debug!("run {}: couldn't write progress: {e}", self.run_id),
        }
    }
}

fn push_log(log: &mut VecDeque<Progress>, p: &Progress) {
    if p.message.is_empty() || log.back().is_some_and(|last| last.message == p.message) {
        return;
    }
    if log.len() >= LOG_LEN {
        log.pop_front();
    }
    log.push_back(p.clone());
}

/// Sets a flag when dropped, also while unwinding from a panic.
struct SetOnDrop<'a>(&'a AtomicBool);

impl Drop for SetOnDrop<'_> {
    fn drop(&mut self) {
        self.0.store(true, Ordering::SeqCst);
    }
}

/// Run `f` while a helper thread flushes the sink's progress to the database.
fn with_flusher<T>(sink: &Sink, f: impl FnOnce() -> T) -> T {
    let done = AtomicBool::new(false);
    std::thread::scope(|s| {
        s.spawn(|| {
            while !done.load(Ordering::SeqCst) {
                std::thread::sleep(Duration::from_millis(100));
                sink.flush_if_due();
            }
        });
        let _stop = SetOnDrop(&done);
        f()
    })
}

/// The run's AI client: this server's DeepSeek connection with the account's chosen model, or
/// with chat on the account's Bedrock (fresh usage counters either way).
fn ai_client(sink: &Sink, user: &User) -> Result<deepseek::Client, RunError> {
    let base = app()
        .ai
        .as_ref()
        .ok_or_else(|| RunError::failed(words(user.kind).no_key, Retry::No))?;
    let ai = crate::ai::client_for(base, user).map_err(|e| RunError::Failed {
        message: format!("Your AI model settings need attention: {e}."),
        retry: Retry::No,
    })?;
    sink.set_client(&ai);
    Ok(ai)
}

fn usage_json(u: &deepseek::Usage) -> Value {
    json!({
        "chat_calls": u.chat_calls,
        "input_tokens": u.input_tokens,
        "cached_tokens": u.cached_tokens,
        "output_tokens": u.output_tokens,
        "searches": u.searches,
        "fetches": u.fetches,
        "failed_calls": u.failed_calls,
    })
}

/// Without `call.note`, which holds the words searched for.
fn log_calls(run_id: i64, u: &deepseek::Usage) {
    if util::debug_enabled() {
        for call in &u.calls {
            debug!(
                "run {run_id}: {} {} status {} attempts {} {}ms in {} out {}",
                call.kind,
                call.stage,
                call.status,
                call.attempts,
                call.ms,
                call.tokens_in,
                call.tokens_out
            );
        }
    }
}

// ---------------------------------------------------------------------------------------------
// What a run may know
// ---------------------------------------------------------------------------------------------

/// What a run may know about an account. Every difference between the two kinds is a value that is
/// simply empty for a business.
struct Subject {
    /// For prompts and searches: `engine::private_copy`. A person's has no name, project, links
    /// or street address.
    profile: Profile,
    guard: engine::Guard,
    /// Finds whose titles must stay out of prompts.
    hidden: Vec<(String, String)>,
    /// Fingerprints of the profile as stored. Made from the private copy they would never match,
    /// and the theme and the guide would be built again by every run.
    theme_key: String,
    guide_key: String,
}

impl Subject {
    fn of(c: &Connection, user: &User) -> rusqlite::Result<Subject> {
        let stored = user.profile().sanitized();
        let (profile, guard) = engine::private_copy(&stored, &user.first_name, &user.email);
        Ok(Subject {
            profile,
            guard,
            hidden: group_finds(c, user.id, user.kind)?,
            theme_key: subject_key(&stored),
            guide_key: guide_key(&stored),
        })
    }

    fn for_guide(&self) -> engine::GuideInput {
        engine::GuideInput {
            profile: self.profile.clone(),
            guard: self.guard.clone(),
        }
    }
}

// ---------------------------------------------------------------------------------------------
// Discover
// ---------------------------------------------------------------------------------------------

fn discover(run: &RunRow, sink: &Sink, cancel: &AtomicBool) -> Result<(), RunError> {
    let c = db::conn()?;
    let user = User::load(&c, run.user_id)?.ok_or(RunError::Gone)?;
    let ai = ai_client(sink, &user)?;
    if over_budget(&c)? {
        return Err(RunError::failed(
            words(user.kind).limit_waits,
            Retry::Budget,
        ));
    }
    let words = words(user.kind);
    let subject = Subject::of(&c, &user)?;
    if subject.profile.is_empty() {
        return Err(RunError::failed(words.too_empty, Retry::No));
    }
    let mut input = engine::DiscoverInput {
        profile: subject.profile.clone(),
        steering: load_steering(&c, user.id)?,
        known: load_known(&c, user.id)?,
        limits: engine::Limits::default(),
        intel: user.intel(),
        context: Vec::new(),
        guard: subject.guard.clone(),
        hidden: subject.hidden.clone(),
    };
    let has_connections = c.query_row(
        "SELECT EXISTS(SELECT 1 FROM connections WHERE user_id = ?1 AND status = 'ok')",
        [user.id],
        |r| r.get::<_, bool>(0),
    )?;
    if has_connections {
        sink.report(Progress::new(
            "planning",
            "Reading recent activity in your connected tools",
            2,
        ));
        let context = crate::conns::fetch_context(user.id);
        debug!(
            "run {}: {} item(s) from connected tools",
            run.id,
            context.len()
        );
        input.context = context;
    }
    let theme_needed = user
        .theme()
        .is_none_or(|t| t.built_for != subject.theme_key || t.fallback || t.image.is_none());
    let guide_needed = guide_due(user.guide().as_ref(), &subject.guide_key, util::now());
    let today = model::date::today();
    sink.report(Progress::new("planning", "Getting ready to search", 2));

    let report = |p: Progress| sink.report(p);
    let ctx = engine::Ctx {
        ai: &ai,
        progress: &report,
        today: today.clone(),
        localization: user.last_ip.clone(),
        cancel,
    };
    let started = Instant::now();
    let (result, theme, guide) = with_flusher(sink, || {
        std::thread::scope(|s| {
            let theme = theme_needed.then(|| {
                s.spawn(|| build_theme_safely(&ai, sink, &user, &subject, &today, cancel))
            });
            let guide = guide_needed.then(|| {
                s.spawn(|| build_guide_safely(&ai, sink, run, &user, &subject, &today, cancel))
            });
            let result = engine::discover(&ctx, &input);
            let theme = theme.map(|h| h.join().unwrap_or("failed"));
            let guide = guide.map(|h| h.join().unwrap_or("failed"));
            (result, theme, guide)
        })
    });
    let output = result.map_err(|e| engine_error(e, &user, run, &sink.stage(), MSG_AI_FAILED))?;

    sink.report(Progress::new("saving", "Saving what we found", 97));
    let tx = db::write_tx(&c)?;
    let still_ours = tx
        .query_row("SELECT status FROM runs WHERE id = ?1", [run.id], |r| {
            r.get::<_, String>(0)
        })
        .optional()?;
    if still_ours.as_deref() != Some("running") {
        return Err(RunError::Cancelled);
    }
    // Read again under the lock: ticks, the schedule and the emails can have changed meanwhile.
    let user = User::load(&tx, user.id)?.ok_or(RunError::Gone)?;
    let merge = apply_discovery(&tx, run.id, &user, &output, &today)?;
    let usage = ai.usage();
    let mut stats = json!({
        "new": merge.new,
        "refreshed": merge.refreshed,
        "expired": merge.expired,
        "total": merge.total,
        "engine": serde_json::to_value(&output.stats).unwrap_or(Value::Null),
        "usage": usage_json(&usage),
        "cost_usd": usage.cost_usd,
        "theme": theme.unwrap_or("kept"),
        "seconds": started.elapsed().as_secs(),
    });
    // A business has no guide, and no key for one.
    if !subject.guide_key.is_empty() {
        stats["guide"] = json!(guide.unwrap_or("kept"));
    }
    sink.finish(Progress::new("done", (words.found)(merge.new), 100));
    finish_row(&tx, run.id, "done", sink, Some(&stats), None)?;
    let now = util::now();
    let next = user.frequency().interval_secs().map(|i| now + i);
    tx.execute(
        "UPDATE users SET last_run_at = ?2, next_run_at = ?3 WHERE id = ?1",
        (user.id, now, next),
    )?;
    let follow = start_followup(&tx, user.id)?;
    tx.commit()?;
    if follow {
        wake_workers();
    }
    info!(
        "run {}: {} new, {} refreshed, {} expired, {} listed; {} searches, {} fetches, {} chat calls, ${:.4}",
        run.id,
        merge.new,
        merge.refreshed,
        merge.expired,
        merge.total,
        usage.searches,
        usage.fetches,
        usage.chat_calls,
        usage.cost_usd
    );
    log_calls(run.id, &usage);

    let digest_trigger = matches!(run.trigger.as_str(), "schedule" | "manual" | "retry");
    if merge.new > 0
        && app().mailer.config().digests
        && user.email_digest
        && digest_trigger
        && let Err(e) = send_digest(&c, &user, run.id, merge.total)
    {
        warn!("couldn't prepare the digest for user {}: {e}", user.id);
    }
    Ok(())
}

/// What the person already has, for the engine: active, saved and dismissed opportunities.
fn load_known(c: &Connection, user_id: i64) -> rusqlite::Result<Vec<KnownOpportunity>> {
    let mut stmt = c.prepare_cached(
        "SELECT url_key, data_json, status, deadline FROM opportunities WHERE user_id = ?1 AND status IN ('active', 'saved', 'dismissed') \
         ORDER BY status = 'dismissed', updated_at DESC LIMIT 600",
    )?;
    let rows = stmt.query_map([user_id], |r| {
        let data: String = r.get(1)?;
        let opp: Opportunity = serde_json::from_str(&data).unwrap_or_default();
        Ok(KnownOpportunity {
            key: r.get(0)?,
            title: opp.title,
            category: opp.category,
            status: r.get(2)?,
            deadline: r.get(3)?,
        })
    })?;
    rows.collect()
}

/// The finds a person was shown because of a group they ticked (`Opportunity::for_group`), as SQL.
/// Their titles stay out of prompts. None for a business.
fn group_finds(
    c: &Connection,
    user_id: i64,
    kind: model::Audience,
) -> rusqlite::Result<Vec<(String, String)>> {
    if kind.is_business() {
        return Ok(Vec::new());
    }
    c.prepare_cached(
        "SELECT url_key, COALESCE(json_extract(data_json, '$.title'), '') FROM opportunities WHERE user_id = ?1 \
         AND json_extract(data_json, '$.only_for') IS NOT NULL",
    )?
    .query_map([user_id], |r| Ok((r.get(0)?, r.get(1)?)))?
    .collect()
}

/// The person's notes and likes/dislikes, most recent first.
fn load_steering(c: &Connection, user_id: i64) -> rusqlite::Result<Steering> {
    let notes = c
        .prepare_cached("SELECT text FROM steering WHERE user_id = ?1 ORDER BY id DESC LIMIT 20")?
        .query_map([user_id], |r| r.get::<_, String>(0))?
        .collect::<rusqlite::Result<Vec<_>>>()?;
    let titles = |condition: &str| -> rusqlite::Result<Vec<String>> {
        let sql = format!(
            "SELECT json_extract(data_json, '$.title') FROM opportunities WHERE user_id = ?1 AND ({condition}) ORDER BY updated_at DESC LIMIT 20"
        );
        let mut stmt = c.prepare(&sql)?;
        let rows = stmt.query_map([user_id], |r| r.get::<_, Option<String>>(0))?;
        Ok(rows
            .filter_map(|t| t.ok().flatten())
            .filter(|t| !t.is_empty())
            .collect())
    };
    Ok(Steering {
        notes,
        liked: titles("status = 'saved' OR (vote = 1 AND status != 'dismissed')")?,
        disliked: titles("status = 'dismissed' OR vote = -1")?,
    })
}

struct Merge {
    new: i64,
    refreshed: i64,
    expired: i64,
    total: i64,
}

/// Upsert the engine's finds and prune, per docs/ARCHITECTURE.md ("Applying a discovery").
/// `user` as it is now: a tick can have gone while the search ran, and what it brought in must not
/// arrive after that.
fn apply_discovery(
    c: &Connection,
    run_id: i64,
    user: &User,
    out: &engine::DiscoverOutput,
    today: &str,
) -> rusqlite::Result<Merge> {
    let user_id = user.id;
    let business = user.kind.is_business();
    let ticks = user.profile().facts;
    let now = util::now();
    // Empty for a business.
    let limited: HashSet<String> = group_finds(c, user_id, user.kind)?
        .into_iter()
        .map(|(key, _)| key)
        .collect();
    let mut returned: HashSet<String> = HashSet::new();
    for opp in &out.opportunities {
        let Some(mut opp) = opp.clone().sanitized(today) else {
            continue;
        };
        let Some(key) = opp.key() else { continue };
        // A limit stays once it is known, also when this reading of the page missed it: it keeps
        // the title out of prompts and emails, and takes the find away with the tick.
        if !opp.for_group() && limited.contains(&key) {
            let stored: String = c
                .prepare_cached(
                    "SELECT data_json FROM opportunities WHERE user_id = ?1 AND url_key = ?2",
                )?
                .query_row((user_id, &key), |r| r.get(0))?;
            opp.only_for = serde_json::from_str::<Opportunity>(&stored)
                .unwrap_or_default()
                .only_for;
        }
        if !(business || opp.fits(ticks.as_ref())) {
            continue;
        }
        if !returned.insert(key.clone()) {
            continue;
        }
        let data = serde_json::to_string(&opp).unwrap_or_else(|_| "{}".into());
        let existing: Option<(i64, String)> = c
            .prepare_cached(
                "SELECT id, status FROM opportunities WHERE user_id = ?1 AND url_key = ?2",
            )?
            .query_row((user_id, &key), |r| Ok((r.get(0)?, r.get(1)?)))
            .optional()?;
        match existing {
            None => {
                c.prepare_cached(
                    &format!("INSERT INTO opportunities(id, user_id, url_key, data_json, score, category, deadline, status, first_seen_run, last_seen_run, first_seen_at, last_seen_at, updated_at) \
                     VALUES({}, ?1, ?2, ?3, ?4, ?5, ?6, 'active', ?7, ?7, ?8, ?8, ?8)", db::next_id("opportunities")),
                )?
                .execute((user_id, &key, &data, opp.score, &opp.category, &opp.deadline, run_id, now))?;
            }
            Some((id, status)) if status == "active" || status == "saved" => {
                c.prepare_cached(
                    "UPDATE opportunities SET data_json = ?2, score = ?3, category = ?4, deadline = ?5, last_seen_run = ?6, last_seen_at = ?7, updated_at = ?7 WHERE id = ?1",
                )?
                .execute((id, &data, opp.score, &opp.category, &opp.deadline, run_id, now))?;
            }
            // Expired comes back when the engine finds it open again with a future deadline
            // (sanitized() already dropped past deadlines). A person's needs none: many good
            // programmes are open all year. Dismissed never comes back.
            Some((id, status)) if status == "expired" && (opp.deadline.is_some() || !business) => {
                c.prepare_cached(
                    "UPDATE opportunities SET status = 'active', data_json = ?2, score = ?3, category = ?4, deadline = ?5, last_seen_run = ?6, last_seen_at = ?7, updated_at = ?7 WHERE id = ?1",
                )?
                .execute((id, &data, opp.score, &opp.category, &opp.deadline, run_id, now))?;
            }
            Some(_) => {}
        }
    }

    // Prune active ones (never saved): past deadline, stale, unseen for a while, beyond the best 40.
    let mut expired = c.execute(
        "UPDATE opportunities SET status = 'expired', updated_at = ?3 WHERE user_id = ?1 AND status = 'active' AND deadline IS NOT NULL AND deadline < ?2",
        (user_id, today, now),
    )?;
    for key in out.stale.iter().filter(|k| !returned.contains(*k)) {
        expired += c.execute(
            "UPDATE opportunities SET status = 'expired', updated_at = ?3 WHERE user_id = ?1 AND url_key = ?2 AND status = 'active'",
            (user_id, key, now),
        )?;
    }
    let previous: Vec<i64> = c
        .prepare_cached("SELECT id FROM runs WHERE user_id = ?1 AND kind = 'discover' AND status = 'done' AND id != ?2 ORDER BY id DESC LIMIT 2")?
        .query_map((user_id, run_id), |r| r.get(0))?
        .collect::<rusqlite::Result<_>>()?;
    if let Some(&third_latest) = previous.get(1) {
        expired += c.execute(
            "UPDATE opportunities SET status = 'expired', updated_at = ?4 WHERE user_id = ?1 AND status = 'active' \
             AND COALESCE(last_seen_run, 0) < ?2 AND first_seen_at < ?3",
            (user_id, third_latest, now - 21 * 86_400, now),
        )?;
    }
    expired += c.execute(
        "UPDATE opportunities SET status = 'expired', updated_at = ?3 WHERE id IN \
         (SELECT id FROM opportunities WHERE user_id = ?1 AND status = 'active' ORDER BY score DESC, last_seen_at DESC, id DESC LIMIT -1 OFFSET ?2)",
        (user_id, MAX_ACTIVE, now),
    )?;

    let (new, refreshed, total) = c.query_row(
        "SELECT COALESCE(SUM(first_seen_run = ?2), 0), COALESCE(SUM(last_seen_run = ?2 AND first_seen_run != ?2), 0), COUNT(*) \
         FROM opportunities WHERE user_id = ?1 AND status IN ('active', 'saved')",
        (user_id, run_id),
        |r| Ok((r.get(0)?, r.get(1)?, r.get(2)?)),
    )?;
    Ok(Merge {
        new,
        refreshed,
        expired: expired as i64,
        total,
    })
}

fn send_digest(c: &Connection, user: &User, run_id: i64, total: i64) -> rusqlite::Result<()> {
    let items: Vec<Opportunity> = c
        .prepare_cached("SELECT data_json FROM opportunities WHERE user_id = ?1 AND first_seen_run = ?2 AND status IN ('active', 'saved') ORDER BY score DESC, id")?
        .query_map((user.id, run_id), |r| r.get::<_, String>(0))?
        .filter_map(|d| d.ok().and_then(|d| serde_json::from_str(&d).ok()))
        .collect();
    if items.is_empty() {
        return Ok(());
    }
    let theme = user.theme().unwrap_or_default();
    let accent = model::sanitize_hex_color(&theme.accent, default_accent(user.kind));
    let total = total.max(0) as usize;
    let cfg = app().mailer.config();
    let email = match user.kind {
        Audience::Business => {
            let label = if theme.label.is_empty() {
                words(user.kind).page_label
            } else {
                &theme.label
            };
            mailer::digest(
                cfg,
                &user.business_name,
                &user.email,
                &items,
                total,
                label,
                &accent,
            )
        }
        // Other people see inboxes: what says something about them is counted and never named.
        Audience::Individual => {
            let (personal, shown): (Vec<_>, Vec<_>) =
                items.into_iter().partition(Opportunity::is_personal);
            mailer::digest_person(cfg, &user.email, &shown, personal.len(), total, &accent)
        }
    };
    app().mail.send(mail::Job {
        user_id: Some(user.id),
        audience: user.kind,
        kind: "digest",
        email,
    });
    Ok(())
}

// ---------------------------------------------------------------------------------------------
// Guide
// ---------------------------------------------------------------------------------------------

/// Whether a discovery builds the guide as well: there is none yet, what it depends on changed, it
/// is a month old, or it came out empty a week ago. `key` is empty for a business, which has none.
fn guide_due(stored: Option<&GuideRecord>, key: &str, now: i64) -> bool {
    !key.is_empty()
        && stored.is_none_or(|r| {
            let age = now - r.guide.updated_at;
            r.built_for != key || age > 30 * 86_400 || (r.guide.is_empty() && age > 6 * 86_400)
        })
}

/// What goes into `users.guide_json`.
fn guide_text(guide: Guide, built_for: &str) -> String {
    let record = GuideRecord {
        guide: Guide {
            updated_at: util::now(),
            ..guide.sanitized()
        },
        built_for: built_for.to_string(),
    };
    serde_json::to_string(&record).unwrap_or_else(|_| "{}".into())
}

/// A guide that was built with a tick which has gone since keeps nothing of it.
fn drop_lost_ticks(c: &Connection, started: &User) -> rusqlite::Result<()> {
    let Some(user) = User::load(c, started.id)? else {
        return Ok(());
    };
    let (then, now) = (started.profile().facts, user.profile().facts);
    let gone = |id: &String| !now.as_ref().is_some_and(|ticks| ticks.has(id));
    if then.iter().flat_map(|ticks| ticks.ids()).any(gone) {
        crate::users::fit_guide(c, started.id, now.as_ref())?;
    }
    Ok(())
}

/// Build and store the guide beside a discovery, never panicking: "built" or "failed" (for the
/// stats). It is saved as soon as it is there, so a search that fails afterwards doesn't lose it,
/// and only while the run is still going.
fn build_guide_safely(
    ai: &deepseek::Client,
    sink: &Sink,
    run: &RunRow,
    user: &User,
    subject: &Subject,
    today: &str,
    cancel: &AtomicBool,
) -> &'static str {
    const STAGE: &str = "guide";
    sink.note(
        STAGE,
        "Building your guide: who can help, what to claim, key dates",
    );
    let ctx = engine::Ctx {
        ai,
        // The steps in the feed are the search's.
        progress: &|_| {},
        today: today.to_string(),
        localization: user.last_ip.clone(),
        cancel,
    };
    let built = catch_unwind(AssertUnwindSafe(|| {
        engine::build_guide(&ctx, &subject.for_guide())
    }));
    let guide = match built {
        Ok(Ok(guide)) => guide,
        Ok(Err(e)) => {
            if let engine::Error::Ai(e) = &e {
                log_ai_error(e, user, run, STAGE);
            }
            return "failed";
        }
        Err(_) => {
            error!("guide for user {} panicked", user.id);
            return "failed";
        }
    };
    let saved = db::conn().and_then(|c| {
        let tx = db::write_tx(&c)?;
        let n = tx.execute(
            "UPDATE users SET guide_json = ?3 WHERE id = ?2 AND EXISTS (SELECT 1 FROM runs WHERE id = ?1 AND status = 'running')",
            (run.id, user.id, guide_text(guide, &subject.guide_key)),
        )?;
        drop_lost_ticks(&tx, user)?;
        tx.commit()?;
        Ok(n)
    });
    match saved {
        Ok(1) => "built",
        Ok(_) => "failed",
        Err(e) => {
            warn!("guide for user {}: {e}", user.id);
            "failed"
        }
    }
}

/// Build the guide again because the person asked, due or not.
fn guide(run: &RunRow, sink: &Sink, cancel: &AtomicBool) -> Result<(), RunError> {
    let c = db::conn()?;
    let user = User::load(&c, run.user_id)?.ok_or(RunError::Gone)?;
    let ai = ai_client(sink, &user)?;
    if over_budget(&c)? {
        return Err(RunError::failed(MSG_GUIDE_FAILED, Retry::No));
    }
    let subject = Subject::of(&c, &user)?;
    let report = |p: Progress| sink.report(p);
    let ctx = engine::Ctx {
        ai: &ai,
        progress: &report,
        today: model::date::today(),
        localization: user.last_ip.clone(),
        cancel,
    };
    let result = with_flusher(sink, || engine::build_guide(&ctx, &subject.for_guide()));
    let guide = result.map_err(|e| engine_error(e, &user, run, &sink.stage(), MSG_GUIDE_FAILED))?;
    sink.report(Progress::new("saving", "Saving your guide", 97));
    let usage = ai.usage();
    let stats = json!({ "usage": usage_json(&usage), "cost_usd": usage.cost_usd });
    sink.finish(Progress::new("done", "Your guide is up to date", 100));
    let tx = db::write_tx(&c)?;
    if !finish_row(&tx, run.id, "done", sink, Some(&stats), None)? {
        return Err(RunError::Cancelled);
    }
    tx.execute(
        "UPDATE users SET guide_json = ?2 WHERE id = ?1",
        (user.id, guide_text(guide, &subject.guide_key)),
    )?;
    drop_lost_ticks(&tx, &user)?;
    let follow = start_followup(&tx, user.id)?;
    tx.commit()?;
    if follow {
        wake_workers();
    }
    log_calls(run.id, &usage);
    Ok(())
}

// ---------------------------------------------------------------------------------------------
// Theme
// ---------------------------------------------------------------------------------------------

/// Build and store a theme, never panicking: "photo", "gradient" or "failed" (for the stats).
fn build_theme_safely(
    ai: &deepseek::Client,
    sink: &Sink,
    user: &User,
    subject: &Subject,
    today: &str,
    cancel: &AtomicBool,
) -> &'static str {
    match catch_unwind(AssertUnwindSafe(|| {
        build_theme(ai, sink, user, subject, today, cancel)
    })) {
        Ok(Ok(true)) => "photo",
        Ok(Ok(false)) => "gradient",
        Ok(Err(e)) => {
            warn!("theme for user {}: {e}", user.id);
            "failed"
        }
        Err(_) => {
            error!("theme for user {} panicked", user.id);
            "failed"
        }
    }
}

/// Label, accent and photo for the profile; returns whether a photo was found.
fn build_theme(
    ai: &deepseek::Client,
    sink: &Sink,
    user: &User,
    subject: &Subject,
    today: &str,
    cancel: &AtomicBool,
) -> Result<bool, String> {
    let note = |p: Progress| sink.note(&p.stage, p.message);
    let ctx = engine::Ctx {
        ai,
        progress: &note,
        today: today.to_string(),
        localization: user.last_ip.clone(),
        cancel,
    };
    sink.note("theming", "Choosing a look for your page");
    let hint = engine::theme_hint(&ctx, &subject.profile);
    let label = model::text::truncate(&model::text::squash(&hint.label), 40);
    let label = if label.is_empty() {
        words(user.kind).page_label.to_string()
    } else {
        label
    };
    let accent = model::sanitize_hex_color(&hint.accent, default_accent(user.kind));
    sink.note("theming", "Looking for a background photo");
    // Never a page without a photo: a live, credited one whenever at all possible, and the
    // built-in photo that fits best only when every attempt failed (the next run tries again).
    // Except on a page about where someone lives: a built-in photo would show another place.
    let live = find_live_photo(ai, user.id, &subject.profile, &hint, cancel);
    let (background, fallback) = match live {
        Some(bg) => (Ok(bg), false),
        None if engine::is_place_page(&subject.profile) => {
            let has_photo = |t: ThemeRecord| t.image.is_some() && t.built_for == subject.theme_key;
            if user.theme().is_some_and(has_photo) {
                return Err("no new photo of the place; it keeps the one it has".into());
            }
            (Err(imagery::Error::NothingSuitable), false)
        }
        None => {
            warn!(
                "theme for user {}: using a built-in photo until the next run",
                user.id
            );
            (Ok(imagery::fallback_background(&hint)), true)
        }
    };
    let photo = store_theme(
        user.id,
        label,
        accent,
        background,
        subject.theme_key.clone(),
        fallback,
    )?;
    sink.note(
        "theming",
        if photo {
            "Your page has a new background"
        } else {
            "Your page has a new colour scheme"
        },
    );
    Ok(photo)
}

/// Attempts at a live photo, and how long a theme keeps starting new ones (it runs alongside
/// discovery, which waits for it).
const PHOTO_ATTEMPTS: u64 = 3;
const PHOTO_DEADLINE: Duration = Duration::from_secs(60);

/// A live, credited photo for the theme, trying hard before giving up. A source that is down or
/// rate-limiting gets a short pause and the same searches again; when the AI's photo searches find
/// nothing usable, broader searches for the industry are tried. Every attempt is logged with how it
/// ended, never with what was searched for: that can be the town someone lives in.
fn find_live_photo(
    ai: &deepseek::Client,
    user_id: i64,
    profile: &Profile,
    hint: &model::ThemeHint,
    cancel: &AtomicBool,
) -> Option<imagery::Background> {
    let started = Instant::now();
    let broad = engine::fallback_theme(profile).image_queries;
    let mut current = hint.clone();
    let mut broadened = false;
    for attempt in 1..=PHOTO_ATTEMPTS {
        if cancel.load(Ordering::Relaxed) {
            return None;
        }
        let result = imagery::find_background(&app().imagery, ai, &current);
        let source_trouble = match result {
            Ok(bg) if sniff_image(&bg.bytes).is_some() => {
                info!("theme for user {user_id}: photo found on attempt {attempt}");
                return Some(bg);
            }
            Ok(_) => {
                warn!("theme for user {user_id}: attempt {attempt} found an unusable image");
                true
            }
            Err(imagery::Error::Network(_)) => {
                warn!("theme for user {user_id}: attempt {attempt}, image sources unreachable");
                true
            }
            Err(imagery::Error::NothingSuitable) => {
                warn!("theme for user {user_id}: attempt {attempt}, nothing suitable");
                false
            }
        };
        if attempt == PHOTO_ATTEMPTS || started.elapsed() >= PHOTO_DEADLINE {
            break;
        }
        if source_trouble {
            if !pause(Duration::from_secs(5 * attempt), cancel) {
                return None;
            }
        } else if !broadened && !broad.is_empty() && broad != current.image_queries {
            broadened = true;
            current = model::ThemeHint {
                image_queries: broad.clone(),
                ..current
            };
        } else {
            break;
        }
    }
    None
}

/// Sleep for `d`, returning false early if the run is cancelled or the server is stopping.
fn pause(d: Duration, cancel: &AtomicBool) -> bool {
    let until = Instant::now() + d;
    loop {
        if cancel.load(Ordering::Relaxed) || app().stopping() {
            return false;
        }
        let left = until.saturating_duration_since(Instant::now());
        if left.is_zero() {
            return true;
        }
        std::thread::sleep(left.min(Duration::from_millis(250)));
    }
}

/// The image type from its first bytes (trusting the bytes, not the declared type).
fn sniff_image(bytes: &[u8]) -> Option<(&'static str, &'static str)> {
    if bytes.starts_with(&[0xFF, 0xD8, 0xFF]) {
        Some(("image/jpeg", "jpg"))
    } else if bytes.starts_with(b"\x89PNG\r\n\x1a\n") {
        Some(("image/png", "png"))
    } else if bytes.len() > 12 && &bytes[0..4] == b"RIFF" && &bytes[8..12] == b"WEBP" {
        Some(("image/webp", "webp"))
    } else {
        None
    }
}

fn store_theme(
    user_id: i64,
    label: String,
    accent: String,
    background: Result<imagery::Background, imagery::Error>,
    built_for: String,
    fallback: bool,
) -> Result<bool, String> {
    let c = db::conn().map_err(|e| e.to_string())?;
    let previous = User::load(&c, user_id)
        .map_err(|e| e.to_string())?
        .ok_or("the account is gone")?
        .theme();
    let version = previous.as_ref().map_or(0, |t| t.version) + 1;
    let dir = app().cfg.data_dir.join("themes");
    let (image, file) = match background {
        Ok(bg) => match sniff_image(&bg.bytes) {
            Some((mime, ext)) if bg.bytes.len() <= 15 * 1024 * 1024 => {
                let name = format!("{user_id}-{version}.{ext}");
                let tmp = dir.join(format!("{name}.tmp"));
                std::fs::write(&tmp, &bg.bytes)
                    .and_then(|_| std::fs::rename(&tmp, dir.join(&name)))
                    .map_err(|e| format!("couldn't save the photo: {e}"))?;
                (
                    Some(model::ThemeImage {
                        mime: mime.to_string(),
                        ..bg.image
                    }),
                    Some(name),
                )
            }
            _ => {
                warn!(
                    "theme for user {user_id}: the photo isn't a usable JPEG, PNG or WebP; using a gradient"
                );
                (None, None)
            }
        },
        Err(e) => {
            debug!("theme for user {user_id}: {e}; using a gradient");
            (None, None)
        }
    };
    let photo = image.is_some();
    let record = ThemeRecord {
        label,
        accent,
        image,
        file: file.clone(),
        version,
        built_for,
        fallback,
    };
    let n = c
        .execute(
            "UPDATE users SET theme_json = ?2 WHERE id = ?1",
            (user_id, serde_json::to_string(&record).unwrap_or_default()),
        )
        .map_err(|e| e.to_string())?;
    if n == 0 {
        if let Some(f) = &file {
            let _ = std::fs::remove_file(dir.join(f));
        }
        return Err("the account is gone".into());
    }
    if let Some(old) = previous
        .and_then(|p| p.file)
        .filter(|old| Some(old) != file.as_ref())
    {
        let _ = std::fs::remove_file(dir.join(old));
    }
    Ok(photo)
}

fn theme(run: &RunRow, sink: &Sink, cancel: &AtomicBool) -> Result<(), RunError> {
    let c = db::conn()?;
    let user = User::load(&c, run.user_id)?.ok_or(RunError::Gone)?;
    let ai = ai_client(sink, &user)?;
    if over_budget(&c)? {
        return Err(RunError::failed(words(user.kind).limit_asked, Retry::No));
    }
    let subject = Subject::of(&c, &user)?;
    let today = model::date::today();
    sink.report(Progress::new("theming", "Choosing a look for your page", 5));
    let result = with_flusher(sink, || {
        build_theme(&ai, sink, &user, &subject, &today, cancel)
    });
    let photo = match result {
        Ok(photo) => photo,
        Err(e) if e == "the account is gone" => return Err(RunError::Gone),
        Err(e) => {
            warn!("theme for user {}: {e}", user.id);
            return Err(RunError::failed(MSG_THEME_FAILED, Retry::No));
        }
    };
    let usage = ai.usage();
    let stats = json!({ "photo": photo, "usage": usage_json(&usage), "cost_usd": usage.cost_usd });
    sink.finish(Progress::new(
        "done",
        if photo {
            "Your page has a fresh look"
        } else {
            "Your page has fresh colours"
        },
        100,
    ));
    let tx = db::write_tx(&c)?;
    finish_row(&tx, run.id, "done", sink, Some(&stats), None)?;
    let follow = start_followup(&tx, user.id)?;
    tx.commit()?;
    if follow {
        wake_workers();
    }
    log_calls(run.id, &usage);
    Ok(())
}

// ---------------------------------------------------------------------------------------------
// Research
// ---------------------------------------------------------------------------------------------

/// Research the business. During onboarding (`researching`) the drafted profile and intel are
/// stored and the account moves to `review`; afterwards (an intel refresh) the intel is replaced
/// and the profile only filled where empty.
fn research(run: &RunRow, sink: &Sink, cancel: &AtomicBool) -> Result<(), RunError> {
    let c = db::conn()?;
    let user = User::load(&c, run.user_id)?.ok_or(RunError::Gone)?;
    if !user.kind.is_business() {
        return draft(run, sink, cancel, user);
    }
    let ai = ai_client(sink, &user)?;
    let words = words(user.kind);
    if over_budget(&c)? {
        return Err(RunError::failed(words.limit_draft, Retry::No));
    }
    let hints = run
        .input_json
        .as_deref()
        .and_then(|s| serde_json::from_str::<Value>(s).ok())
        .and_then(|v| v["hints"].as_str().map(str::to_string))
        .unwrap_or_default();
    sink.report(Progress::new(
        "researching",
        format!("Reading about {}", user.business_name),
        3,
    ));
    let input = engine::BusinessInput {
        business_name: user.business_name.clone(),
        website: user.website.clone(),
        hints,
    };
    let report = |p: Progress| sink.report(p);
    let ctx = engine::Ctx {
        ai: &ai,
        progress: &report,
        today: model::date::today(),
        localization: user.last_ip.clone(),
        cancel,
    };
    let result = with_flusher(sink, || engine::research_business(&ctx, &input));
    let (found, intel) =
        result.map_err(|e| engine_error(e, &user, run, &sink.stage(), words.draft_failed))?;
    let mut found = found.sanitized();
    if found.organization.is_empty() {
        found.organization = user.business_name.clone();
    }
    if found.website.is_empty() {
        found.website = user.website.clone();
    }
    if let Some(r) = found.research.as_mut()
        && r.researched_at <= 0
    {
        r.researched_at = util::now();
    }
    let mut intel = intel.sanitized();
    if intel.updated_at <= 0 {
        intel.updated_at = util::now();
    }
    let usage = ai.usage();
    let stats = json!({ "confidence": intel.confidence, "usage": usage_json(&usage), "cost_usd": usage.cost_usd });
    let intel_text = serde_json::to_string(&intel).unwrap_or_else(|_| "{}".into());
    sink.finish(Progress::new("done", words.draft_ready, 100));
    let tx = db::write_tx(&c)?;
    if !finish_row(&tx, run.id, "done", sink, Some(&stats), None)? {
        return Err(RunError::Cancelled);
    }
    // Read again under the lock: they may have edited the profile while this ran.
    let current = User::load(&tx, user.id)?.ok_or(RunError::Gone)?;
    let profile = if current.onboarding == "researching" {
        found
    } else {
        fill_empty(current.profile(), found)
    };
    let profile_text = serde_json::to_string(&profile).unwrap_or_else(|_| "{}".into());
    tx.execute(
        "UPDATE users SET profile_json = ?2, intel_json = ?3, onboarding = CASE WHEN onboarding = 'researching' THEN 'review' ELSE onboarding END WHERE id = ?1",
        (user.id, &profile_text, &intel_text),
    )?;
    let follow = start_followup(&tx, user.id)?;
    tx.commit()?;
    if follow {
        wake_workers();
    }
    log_calls(run.id, &usage);
    Ok(())
}

/// Draft a person's profile from what they wrote and the pages they linked to, for them to check.
/// Nobody is looked up by name, and nothing they typed is overwritten.
fn draft(run: &RunRow, sink: &Sink, cancel: &AtomicBool, user: User) -> Result<(), RunError> {
    let c = db::conn()?;
    let ai = ai_client(sink, &user)?;
    let words = words(user.kind);
    if over_budget(&c)? {
        return Err(RunError::failed(words.limit_draft, Retry::No));
    }
    sink.report(Progress::new("researching", "Reading what you wrote", 3));
    let input = engine::PersonInput {
        profile: user.profile(),
        guard: engine::Guard::for_draft(&user.first_name, &user.email),
    };
    let report = |p: Progress| sink.report(p);
    let ctx = engine::Ctx {
        ai: &ai,
        progress: &report,
        today: model::date::today(),
        localization: user.last_ip.clone(),
        cancel,
    };
    let result = with_flusher(sink, || engine::draft_person(&ctx, &input));
    let mut found = result
        .map_err(|e| engine_error(e, &user, run, &sink.stage(), words.draft_failed))?
        .sanitized();
    if let Some(r) = found.research.as_mut()
        && r.researched_at <= 0
    {
        r.researched_at = util::now();
    }
    let usage = ai.usage();
    let stats = json!({ "usage": usage_json(&usage), "cost_usd": usage.cost_usd });
    sink.finish(Progress::new("done", words.draft_ready, 100));
    let tx = db::write_tx(&c)?;
    if !finish_row(&tx, run.id, "done", sink, Some(&stats), None)? {
        return Err(RunError::Cancelled);
    }
    let current = User::load(&tx, user.id)?.ok_or(RunError::Gone)?;
    // What the draft read is about this draft, so an earlier note doesn't stand in its way.
    let current = Profile {
        research: None,
        ..current.profile()
    };
    let profile = fill_empty(current, found);
    tx.execute(
        "UPDATE users SET profile_json = ?2, onboarding = 'review' WHERE id = ?1 AND onboarding = 'researching'",
        (
            user.id,
            serde_json::to_string(&profile).unwrap_or_else(|_| "{}".into()),
        ),
    )?;
    let follow = start_followup(&tx, user.id)?;
    tx.commit()?;
    if follow {
        wake_workers();
    }
    log_calls(run.id, &usage);
    Ok(())
}

/// `current` with every empty field taken from `found` (an intel refresh never overwrites what
/// the business entered or confirmed).
fn fill_empty(current: Profile, found: Profile) -> Profile {
    fn text(a: String, b: String) -> String {
        if a.trim().is_empty() { b } else { a }
    }
    fn list(a: Vec<String>, b: Vec<String>) -> Vec<String> {
        if a.is_empty() { b } else { a }
    }
    Profile {
        headline: text(current.headline, found.headline),
        stage: text(current.stage, found.stage),
        organization: text(current.organization, found.organization),
        website: text(current.website, found.website),
        industry: text(current.industry, found.industry),
        location: text(current.location, found.location),
        reach: text(current.reach, found.reach),
        seeking: list(current.seeking, found.seeking),
        interests: list(current.interests, found.interests),
        skills: list(current.skills, found.skills),
        goals: text(current.goals, found.goals),
        avoid: text(current.avoid, found.avoid),
        links: list(current.links, found.links),
        languages: list(current.languages, found.languages),
        research: current.research.or(found.research),
        kind: current.kind,
        registered: current.registered.or(found.registered),
        facts: current.facts,
    }
    .sanitized()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn sniffing() {
        assert_eq!(
            sniff_image(&[0xFF, 0xD8, 0xFF, 0xE0, 0]),
            Some(("image/jpeg", "jpg"))
        );
        assert_eq!(
            sniff_image(b"\x89PNG\r\n\x1a\n...."),
            Some(("image/png", "png"))
        );
        assert_eq!(
            sniff_image(b"RIFF\0\0\0\0WEBPVP8 "),
            Some(("image/webp", "webp"))
        );
        assert_eq!(sniff_image(b"<html>"), None);
        assert_eq!(sniff_image(b""), None);
    }

    #[test]
    fn log_keeps_the_last_distinct_steps() {
        let mut log = VecDeque::new();
        for i in 0..20 {
            push_log(
                &mut log,
                &Progress::new("searching", format!("step {i}"), i),
            );
            push_log(
                &mut log,
                &Progress::new("searching", format!("step {i}"), i),
            );
        }
        assert_eq!(log.len(), LOG_LEN);
        assert_eq!(log.front().unwrap().message, "step 4");
        assert_eq!(log.back().unwrap().message, "step 19");
    }

    #[test]
    fn a_guide_is_built_when_it_is_missing_outdated_old_or_empty_for_a_week() {
        const DAY: i64 = 86_400;
        let now = 100 * DAY;
        let guide = |days: i64, empty: bool| GuideRecord {
            guide: Guide {
                updated_at: now - days * DAY,
                people: if empty {
                    Vec::new()
                } else {
                    vec![model::life::Helper::default()]
                },
                ..Guide::default()
            },
            built_for: "here".to_string(),
        };
        assert!(guide_due(None, "here", now));
        for (days, empty, key, due) in [
            (30, false, "here", false),
            (31, false, "here", true),
            (0, false, "elsewhere", true),
            (6, true, "here", false),
            (7, true, "here", true),
        ] {
            let stored = guide(days, empty);
            assert_eq!(
                guide_due(Some(&stored), key, now),
                due,
                "{days} {empty} {key}"
            );
        }
        assert!(!guide_due(None, "", now), "a business has none");
    }

    fn account(c: &Connection, kind: &str) -> User {
        let id = c
            .query_row(
                "INSERT INTO users(email, password_hash, business_name, kind, created_at) VALUES(hex(randomblob(8)), 'x', '', ?1, 1) RETURNING id",
                [kind],
                |r| r.get(0),
            )
            .unwrap();
        User::load(c, id).unwrap().unwrap()
    }

    /// A search that finds this one page.
    fn finds(c: &Connection, user: &User, page: Value) {
        let out = engine::DiscoverOutput {
            opportunities: vec![serde_json::from_value(page).unwrap()],
            ..engine::DiscoverOutput::default()
        };
        apply_discovery(c, 1, user, &out, "2026-12-22").unwrap();
    }

    #[test]
    fn what_expired_without_a_date_comes_back_for_a_person_only() {
        let c = db::in_memory();
        let page = |deadline: Option<&str>| json!({ "url": "https://fund.example/apply", "title": "Open all year", "deadline": deadline });
        for (kind, deadline, status) in [
            ("individual", None, "active"),
            ("individual", Some("2099-01-01"), "active"),
            ("business", None, "expired"),
            ("business", Some("2099-01-01"), "active"),
        ] {
            let user = account(&c, kind);
            finds(&c, &user, page(None));
            c.execute("UPDATE opportunities SET status = 'expired'", [])
                .unwrap();
            finds(&c, &user, page(deadline));
            let after: String = c
                .query_row(
                    "SELECT status FROM opportunities WHERE user_id = ?1",
                    [user.id],
                    |r| r.get(0),
                )
                .unwrap();
            assert_eq!(after, status, "{kind} {deadline:?}");
        }
    }

    #[test]
    fn a_limit_stays_whatever_a_later_reading_of_the_page_says() {
        let c = db::in_memory();
        let page = |title: &str| json!({ "url": "https://fund.example/apply", "title": title });
        for (status, facts, title) in [
            // Saved, and the switch is off now: it stays as they saved it.
            ("saved", Value::Null, "First reading"),
            // Still ticked: it is brought up to date like any other.
            ("active", json!(["equity"]), "Second reading"),
        ] {
            let mut user = account(&c, "individual");
            user.profile_json = json!({ "facts": facts }).to_string();
            finds(&c, &user, page("First reading"));
            c.execute(
                "UPDATE opportunities SET status = ?2, data_json = json_set(data_json, '$.only_for', json('[[\"equity\"]]')) WHERE user_id = ?1",
                (user.id, status),
            )
            .unwrap();
            finds(&c, &user, page("Second reading"));
            let hidden = group_finds(&c, user.id, user.kind).unwrap();
            assert_eq!(hidden.len(), 1, "{status}");
            assert_eq!(hidden[0].1, title);
        }
    }
}
