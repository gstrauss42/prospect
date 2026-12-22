//! A person's account after its first day: searches that fail or have to wait, restarts, the sweep
//! that comes with every start and every ten minutes, and what is left when an account goes.

mod common;

use std::time::Duration;

use common::person::*;
use common::{Client, Env, ready_account, settle, signup, wait_for};
use serde_json::{Value, json};

/// Kagiso with some fields of his own.
fn kagiso_with(fields: Value) -> Value {
    let mut profile = kagiso();
    for (field, value) in fields.as_object().unwrap() {
        profile[field] = value.clone();
    }
    profile
}

/// The next model call of this stage takes that long, and the mock forgets what it saw before.
fn hold_next(env: &Env, stage: &str, secs: f64) {
    env.mock_post("/_reset", &json!({}));
    hold(env, stage, secs);
}

/// Wait until the service was asked for this.
fn asked(env: &Env, stage: &str) {
    wait_for(20, || {
        let log = env.mock_get("/_log");
        let mut calls = log.as_array().unwrap().iter();
        calls.any(|call| call["stage"] == stage).then_some(())
    });
}

/// Stop the server and start it on the same database, and give its first sweep time.
fn restart(env: &mut Env, c: &mut Client, meanwhile: &str) {
    assert!(env.stop_server());
    if !meanwhile.is_empty() {
        set(env, meanwhile);
    }
    env.start_server();
    c.port = env.port;
    std::thread::sleep(Duration::from_secs(2));
}

fn leave(c: &mut Client) {
    let r = c.delete("/api/account", &json!({ "password": PASSWORD }));
    assert_eq!(r.status, 204, "{}", r.text());
}

/// The kind and end of every run after this one.
fn runs_after(env: &Env, last: i64) -> String {
    let runs = format!(
        "SELECT COALESCE(group_concat(kind || ' ' || status, ', '), '') FROM (SELECT * FROM runs WHERE id > {last} ORDER BY id)"
    );
    get(env, &runs)
}

// ---------------------------------------------------------------------------------------------
// Searches that fail or have to wait
// ---------------------------------------------------------------------------------------------

/// Refused, the account has a problem, or it hangs: each time the page says that we'll try again.
#[test]
fn a_first_search_that_fails_is_tried_again() {
    let env = Env::start(&[]);
    for (i, how) in ["refused", "account", "hangs"].iter().enumerate() {
        let mut c = env.client();
        join(&mut c, "Kagiso", &format!("p{i}@mail.example"), KAGISO);
        settle(&mut c);
        match *how {
            "refused" => break_stage(&env, "evaluate", 400),
            "account" => break_stage(&env, "evaluate", 402),
            _ => hold(&env, "evaluate", 3.0),
        }
        save(&mut c, kagiso());
        if *how == "hangs" {
            wait_running(&mut c, "discover");
            let old = "UPDATE runs SET started_at = started_at - 46 * 60 WHERE status = 'running'";
            set(&env, old);
        }
        let me = settle(&mut c);
        env.mock_post("/_reset", &json!({}));
        assert_eq!(me["last_run"]["status"], "failed", "{how}");
        let next = me["settings"]["next_run_at"].as_i64().expect(how);
        let now: i64 = get(&env, "SELECT unixepoch()");
        assert!((next - now) <= 7200, "{how}: within two hours");
    }
}

#[test]
fn a_search_by_hand_that_fails_is_tried_again() {
    let env = Env::start(&[("MANUAL_RUNS_PER_DAY", "50")]);
    let mut c = ready(&env, "kagiso@mail.example", kagiso());
    let monthly = json!({ "frequency": "monthly" });
    assert_eq!(c.put("/api/settings", &monthly).status, 200);
    break_stage(&env, "evaluate", 400);
    assert_eq!(search(&mut c)["status"], "failed");
    let hours = "SELECT (next_run_at - unixepoch()) / 3600 FROM users";
    assert!(get::<i64>(&env, hours) <= 2, "soon, and not in a month");
    // Whoever turned the schedule off is left alone.
    env.mock_post("/_reset", &json!({}));
    assert_eq!(
        c.put("/api/settings", &json!({ "frequency": "off" }))
            .status,
        200
    );
    // So nothing promises them another try.
    for (status, says) in [
        (
            400,
            "We couldn't reach the search service just now. Please try again later.",
        ),
        (
            402,
            "The search service needs attention, so this update couldn't run. Everything on your page is safe. Please try again later.",
        ),
    ] {
        env.mock_post("/_reset", &json!({}));
        break_stage(&env, "evaluate", status);
        let run = search(&mut c);
        assert_eq!(
            (&run["status"], &run["error"]),
            (&json!("failed"), &json!(says))
        );
        assert_eq!(run["progress"]["message"], says);
        let next: Option<i64> = get(&env, "SELECT next_run_at FROM users");
        assert_eq!(next, None);
    }
}

/// Someone moves while their guide is being built again: the search for the new place follows, also
/// when the server restarts first or the guide hangs. Once, not twice.
#[test]
fn a_search_that_was_to_follow_is_not_lost() {
    let mut env = Env::start(&[]);
    let mut c = ready(&env, "kagiso@mail.example", kagiso());
    for (town, how) in [("Durban", "restart"), ("Soweto", "hang")] {
        let last: i64 = get(&env, "SELECT MAX(id) FROM runs");
        hold_next(&env, "guide", 3.0);
        assert_eq!(c.post("/api/guide/refresh", &json!({})).status, 202);
        asked(&env, "guide");
        save(
            &mut c,
            json!({ "location": format!("{town}, South Africa") }),
        );
        let guide = if how == "restart" {
            restart(&mut env, &mut c, "");
            "done"
        } else {
            let old = "UPDATE runs SET started_at = started_at - 46 * 60 WHERE status = 'running'";
            set(&env, old);
            "failed"
        };
        let expected = format!("guide {guide}, discover done");
        wait_for(30, || (runs_after(&env, last) == expected).then_some(()));
        // Time for one too many.
        std::thread::sleep(Duration::from_secs(3));
        assert_eq!(runs_after(&env, last), expected);
    }
}

#[test]
fn the_days_limits_say_what_happens_next() {
    let env = Env::start(&[("DAILY_SPEND_LIMIT_USD", "0")]);
    let mut c = env.client();
    join(&mut c, "Kagiso", "kagiso@mail.example", KAGISO);
    let draft = settle(&mut c);
    assert_eq!(draft["user"]["onboarding"], "review");
    assert_eq!(
        draft["last_run"]["error"],
        "We've done all the searching we can for today, so we couldn't draft your profile. What you wrote is still here, further down."
    );
    // The first search waits, and starts by itself.
    save(&mut c, kagiso());
    let me = settle(&mut c);
    assert_eq!(
        me["last_run"]["error"],
        "We've done all the searching we can for today. We'll look again within a day, and you don't have to do anything."
    );
    let next = "SELECT next_run_at - unixepoch() BETWEEN 0 AND 3600 FROM users";
    assert!(get::<bool>(&env, next));
    // Nothing follows one they ask for themselves, nor a new photo.
    let tomorrow = "We've done all the searching we can for today. Please try again tomorrow.";
    is_problem(&c.post("/api/runs", &json!({})), 503, tomorrow);
    assert_eq!(c.post("/api/theme/refresh", &json!({})).status, 202);
    assert_eq!(settle(&mut c)["last_run"]["error"], tomorrow);
    // A business is told about the limit as well, and what it can do meanwhile.
    let mut business = env.client();
    signup(&mut business, "Acme", "ops@acme.example");
    assert_eq!(
        settle(&mut business)["last_run"]["error"],
        "We've reached today's spending limit for searches. Fill in your profile yourself, or try again tomorrow."
    );
}

#[test]
fn a_draft_that_failed_says_so_and_guesses_nothing() {
    let env = Env::start(&[]);
    for (name, status) in [("Kagiso", 402), ("Saroj", 500)] {
        break_stage(&env, "person_profile", status);
        let mut c = env.client();
        let words = "My name is Clinic Queue sells bookings to clinics.";
        join(&mut c, name, &format!("{name}@mail.example"), words);
        let me = settle(&mut c);
        assert_eq!(
            me["last_run"]["error"],
            "We couldn't finish drafting your profile. What you wrote is still here, further down."
        );
        let p = &me["profile"];
        assert_eq!((&p["goals"], &p["headline"]), (&json!(words), &json!("")));
        assert_eq!(p["seeking"], json!([]), "nothing is ticked for them");
        assert_eq!(me["user"]["onboarding"], "review");
    }
}

/// The form that is left after it has no project on it, only their words and the address of its site.
/// The mock's plan always asks for the project by its name.
#[test]
fn a_project_nobody_filled_in_is_not_searched_for() {
    let env = Env::start(&[]);
    break_stage(&env, "person_profile", 500);
    let mut c = env.client();
    let words = "Clinic Queue is a booking app for clinics. clinicqueue.example";
    join(&mut c, "Kagiso", "kagiso@mail.example", words);
    assert_eq!(settle(&mut c)["profile"]["organization"], "");
    env.mock_post("/_reset", &json!({}));
    save(&mut c, json!({ "location": "Randburg, South Africa" }));
    assert_eq!(settle(&mut c)["last_run"]["status"], "done");
    let sent = env.mock_get("/_log").to_string().to_lowercase();
    assert!(sent.contains("booking app"), "what it is may be told");
    for name in ["clinic queue", "clinicqueue"] {
        assert!(!sent.contains(name), "{name} was sent");
    }
}

#[test]
fn a_change_that_has_to_wait_says_so() {
    let env = Env::start(&[("MANUAL_RUNS_PER_DAY", "1")]);
    let mut c = ready(&env, "kagiso@mail.example", kagiso());
    let r = save(&mut c, json!({ "location": "Durban, South Africa" }));
    assert_eq!(
        (r["run"].is_object(), &r["search_later"]),
        (true, &json!(false))
    );
    settle(&mut c);
    let r = save(&mut c, json!({ "location": "Soweto, South Africa" }));
    assert_eq!(
        (r["run"].is_null(), &r["search_later"]),
        (true, &json!(true))
    );
    let r = save(&mut c, json!({ "organization": "Clinic Queue Two" }));
    assert_eq!(r["search_later"], false, "no search uses the name");
    let message = "You've looked again a few times today. You can look again tomorrow.";
    is_problem(&c.post("/api/runs", &json!({})), 429, message);
}

// ---------------------------------------------------------------------------------------------
// What goes, and what stays
// ---------------------------------------------------------------------------------------------

#[test]
fn what_has_closed_leaves_on_the_day_unless_they_saved_it() {
    let mut env = Env::start(&[]);
    let mut c = ready(&env, "kagiso@mail.example", kagiso());
    let mut business = env.client();
    ready_account(&mut business, "Acme", "ops@acme.example");
    let closed = "UPDATE opportunities SET deadline = date('now', '-1 day'), \
         data_json = json_set(data_json, '$.deadline', date('now', '-1 day')) \
         WHERE id IN (SELECT MIN(id) FROM opportunities GROUP BY user_id UNION SELECT MAX(id) FROM opportunities GROUP BY user_id); \
         UPDATE opportunities SET deadline = date('now') WHERE deadline IS NULL OR deadline > date('now'); \
         UPDATE opportunities SET status = 'saved' WHERE id IN (SELECT MAX(id) FROM opportunities GROUP BY user_id);";
    let before = c.get("/api/opportunities").json()["counts"].clone();
    restart(&mut env, &mut c, closed);
    let states = |kind: &str| -> String {
        let of = format!(
            "SELECT group_concat(status, ' ') FROM (SELECT status FROM opportunities o JOIN users u ON u.id = o.user_id \
             WHERE u.kind = '{kind}' AND deadline < date('now') ORDER BY status)"
        );
        get(&env, &of)
    };
    assert_eq!(states("individual"), "expired saved");
    assert_eq!(
        states("business"),
        "active saved",
        "marked closed on its page"
    );
    let after = c.get("/api/opportunities").json();
    // One closed, one was saved; what closes today is still open.
    let open = before["active"].as_i64().unwrap() - 2;
    assert_eq!(after["counts"]["active"], open);
    assert_eq!(after["items"].as_array().unwrap().len() as i64, open + 1);
}

/// How often the stored guide names this group.
fn in_guide(env: &Env, tick: &str) -> usize {
    get::<Option<String>>(env, "SELECT guide_json FROM users")
        .map_or(0, |guide| guide.matches(&format!("[\"{tick}\"]")).count())
}

#[test]
fn the_guide_forgets_a_group_with_its_tick() {
    let env = Env::start(&[("MANUAL_RUNS_PER_DAY", "50")]);
    let mut c = ready(
        &env,
        "kagiso@mail.example",
        kagiso_with(json!({ "facts": ["woman"] })),
    );
    assert!(in_guide(&env, "woman") > 0, "the mock's guide has some");
    save(&mut c, json!({ "facts": null }));
    assert_eq!(in_guide(&env, "woman"), 0);
    let built_for: String = get(
        &env,
        "SELECT json_extract(guide_json, '$.built_for') FROM users",
    );
    assert_eq!(
        built_for, "",
        "a fingerprint can be tried against every combination"
    );

    // And one that is still being built when the switch goes off.
    save(&mut c, json!({ "facts": ["woman"] }));
    settle(&mut c);
    hold_next(&env, "guide", 2.0);
    assert_eq!(c.post("/api/guide/refresh", &json!({})).status, 202);
    asked(&env, "guide");
    save(&mut c, json!({ "facts": null }));
    settle(&mut c);
    assert_eq!(in_guide(&env, "woman"), 0);
}

#[test]
fn a_group_find_goes_when_it_is_no_longer_saved() {
    let mut env = Env::start(&[("MANUAL_RUNS_PER_DAY", "50")]);
    // The mock answers "limited finds" with pages that turn everyone else away.
    let ticks = json!({ "facts": ["equity", "disability"], "skills": ["limited finds"] });
    let mut c = ready(&env, "kagiso@mail.example", kagiso_with(ticks));
    let limited = "json_extract(data_json, '$.only_for') IS NOT NULL";
    let ids: String = get(
        &env,
        &format!("SELECT group_concat(id) FROM opportunities WHERE {limited}"),
    );
    let ids: Vec<&str> = ids.split(',').collect();
    assert!(ids.len() >= 2, "{ids:?}");
    for id in &ids {
        let r = c.post(&format!("/api/opportunities/{id}/save"), &json!({}));
        assert_eq!(r.status, 200, "{}", r.text());
    }
    save(&mut c, json!({ "facts": null }));
    let left = format!("SELECT COUNT(*) FROM opportunities WHERE {limited}");
    let all = ids.len() as i64;
    assert_eq!(get::<i64>(&env, &left), all, "they saved these");
    let not_saved = json!({ "saved": false });
    c.post(&format!("/api/opportunities/{}/save", ids[0]), &not_saved);
    for id in &ids[1..] {
        c.post(&format!("/api/opportunities/{id}/dismiss"), &json!({}));
    }
    assert_eq!(get::<i64>(&env, &left), all, "time for an Undo");
    restart(&mut env, &mut c, "");
    assert_eq!(get::<i64>(&env, &left), 0);
}

#[test]
fn an_id_is_not_given_out_twice() {
    let mut env = Env::start(&[("MANUAL_RUNS_PER_DAY", "50")]);
    let mut c = ready(&env, "kagiso@mail.example", kagiso());
    // Finds that went with a tick: an old tab still acts on their ids.
    save(
        &mut c,
        json!({ "facts": ["equity", "disability"], "skills": ["limited finds"] }),
    );
    settle(&mut c);
    let old_tab = c.get("/api/opportunities").json();
    save(&mut c, json!({ "facts": null }));
    save(
        &mut c,
        json!({ "location": "Durban, South Africa", "interests": ["drones"], "skills": ["welding"] }),
    );
    settle(&mut c);
    for item in old_tab["items"].as_array().unwrap() {
        let now = format!(
            "SELECT COALESCE((SELECT json_extract(data_json, '$.title') FROM opportunities WHERE id = {}), '')",
            item["id"]
        );
        let now: String = get(&env, &now);
        assert!(
            now.is_empty() || item["title"] == now.as_str(),
            "{item}: {now}"
        );
    }
    // Runs that were swept after a quarter: finds go by the number of the run that found them.
    let last: i64 = get(&env, "SELECT MAX(id) FROM runs");
    restart(
        &mut env,
        &mut c,
        "UPDATE runs SET finished_at = finished_at - 91 * 86400, created_at = created_at - 91 * 86400; \
         UPDATE users SET next_run_at = NULL;",
    );
    assert_eq!(get::<i64>(&env, "SELECT COUNT(*) FROM runs"), 0, "swept");
    search(&mut c);
    let first: i64 = get(&env, "SELECT MIN(id) FROM runs");
    assert!(first > last, "the last was {last}, the next is {first}");
}

#[test]
fn the_days_limit_counts_who_left() {
    let spent = "SELECT COALESCE(SUM(json_extract(stats_json, '$.cost_usd')), 0.0) FROM runs";
    let env = Env::start(&[]);
    ready(&env, "one@mail.example", kagiso());
    let one: f64 = get(&env, spent);
    drop(env);
    // Room for one person a day.
    let limit = format!("{:.6}", one * 0.9);
    let env = Env::start(&[("DAILY_SPEND_LIMIT_USD", &limit)]);
    let mut total = 0.0;
    for _ in 0..3 {
        let mut c = ready(&env, "same@mail.example", kagiso());
        total += get::<f64>(&env, spent);
        leave(&mut c);
    }
    assert!(total < one * 1.5, "limit {limit}, spent {total:.4}");
    let kept: String = get(
        &env,
        "SELECT group_concat(key || value) FROM meta WHERE key LIKE 'spent_%'",
    );
    assert!(
        !kept.contains("mail.example") && !kept.contains("user"),
        "{kept}"
    );
}

/// The photo is cached for a year, and two people can share a browser. Until there is one, their
/// page keeps the green they signed up in.
#[test]
fn a_page_shows_its_own_photo_and_colour() {
    let env = Env::start(&[]);
    let mut photos = Vec::new();
    for email in ["one@mail.example", "two@mail.example"] {
        let mut c = env.client();
        let joined = join(&mut c, "Kagiso", email, KAGISO);
        assert_eq!(joined["user"]["kind"], "individual");
        assert_eq!(me(&mut c)["theme"]["accent"], mailer::PERSON_ACCENT);
        settle(&mut c);
        save(&mut c, kagiso());
        let theme = settle(&mut c)["theme"].clone();
        let address = theme["image_url"].as_str().unwrap().to_string();
        assert_eq!(c.get(&address).status, 200);
        photos.push(address);
    }
    assert_ne!(photos[0], photos[1]);
}

// ---------------------------------------------------------------------------------------------
// The email about new finds
// ---------------------------------------------------------------------------------------------

/// It is off until `EMAIL_DIGESTS` is on. An account that has it on in its settings (every business
/// does from the start) keeps that, and gets nothing.
#[test]
fn nobody_is_emailed_about_new_finds_in_the_demo() {
    let env = Env::start(&[]);
    let mut person = ready(&env, "kagiso@mail.example", kagiso());
    let mut business = env.client();
    ready_account(&mut business, "Acme", "ops@acme.example");
    assert_eq!(person.get("/api/meta").json()["email_digests"], false);
    for c in [&mut person, &mut business] {
        c.put("/api/settings", &json!({ "email_digest": true }));
        set(&env, "DELETE FROM opportunities");
        assert!(search(c)["summary"]["new"].as_i64().unwrap() > 0);
        assert_eq!(me(c)["settings"]["email_digest"], true);
    }
    std::thread::sleep(Duration::from_millis(500));
    let sent: String = get(
        &env,
        "SELECT group_concat(kind, ', ') FROM (SELECT kind FROM emails ORDER BY id)",
    );
    assert_eq!(sent, "welcome, welcome");
}
