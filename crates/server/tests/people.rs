//! Accounts of individuals, end to end: the real server against the mock upstreams.
//!
//! What a search or a draft says is the mock's, so these tests look at runs, stored rows, statuses
//! and shapes. A test that needs a guide with something in it writes one into the database.

mod common;

use std::cmp::Reverse;
use std::time::Duration;

use common::person::*;
use common::{Client, Env, ready_account, settle, signup, wait_for};
use model::Opportunity;
use serde_json::{Value, json};

const SAROJ: &str = "I taught maths for thirty years and I'm retired. Looking for help paying for my grandson's first year at varsity.";
const STILL_READING: &str =
    "We're still reading what you gave us. This usually takes under a minute.";
const TOO_LITTLE: &str = "We need a little more to go on. Fill in \"Who are you, in a line?\" or tick something under \"What would help?\".";
const DAY: i64 = 86_400;

// ---------------------------------------------------------------------------------------------
// Helpers
// ---------------------------------------------------------------------------------------------

/// What Saroj does. Her page is about where she lives.
fn saroj() -> Value {
    json!({
        "headline": "Retired maths teacher who still tutors", "stage": "retired",
        "location": "Pietermaritzburg, South Africa", "reach": "national",
        "seeking": ["claims", "study", "health", "home", "community"],
        "interests": ["gardening", "choir"], "skills": ["maths teaching"],
    })
}

/// What the latest discovery says about the guide: "built", "kept" or "failed".
fn guide_was(env: &Env) -> String {
    get(
        env,
        "SELECT COALESCE(json_extract(stats_json, '$.guide'), '-') FROM runs WHERE kind = 'discover' ORDER BY id DESC LIMIT 1",
    )
}

/// Every request the mock has seen since it was last reset.
fn sent(env: &Env) -> Vec<Value> {
    env.mock_get("/_log").as_array().unwrap().clone()
}

/// How many files the outbox holds: two for each email. There is no folder before the first one.
fn copies(env: &Env) -> usize {
    std::fs::read_dir(env.dir.join("data/outbox")).map_or(0, |files| files.count())
}

fn messages(run: &Value) -> Vec<String> {
    let log = run["log"].as_array().unwrap();
    log.iter()
        .map(|p| p["message"].as_str().unwrap().to_string())
        .collect()
}

fn restart(env: &mut Env, c: &mut Client, meanwhile: &str) {
    env.kill_server();
    set(env, meanwhile);
    env.start_server();
    c.port = env.port;
}

// ---------------------------------------------------------------------------------------------
// Signing up and the first day
// ---------------------------------------------------------------------------------------------

#[test]
fn sign_up_checks_each_field_and_stores_what_was_promised() {
    // Without a key the draft ends at once, which leaves the sign-up itself to look at.
    let env = Env::start(&[("DEEPSEEK_API_KEY", ""), ("SIGNUP_LIMIT_PER_IP", "3")]);
    let mut c = env.client_from("81.2.69.160");
    let about = format!("\n {KAGISO} ");
    let mut user = join(&mut c, " Kagiso ", "kagiso@mail.example", &about)["user"].clone();
    let created = user["created_at"].as_i64().unwrap();
    // The draft can be over before the answer is written. See the next test for this one.
    user.as_object_mut().unwrap().remove("onboarding");
    assert_eq!(
        user,
        json!({ "id": user["id"], "kind": "individual", "email": "kagiso@mail.example", "first_name": "Kagiso", "created_at": created })
    );
    settle(&mut c);
    let row: String = get(
        &env,
        "SELECT json_object('kind', kind, 'first_name', first_name, 'business', business_name || website, 'digest', email_digest, \
         'ip', last_ip, 'intel', intel_json, 'ai', ai_json, 'guide', guide_json, 'seen', seen_at BETWEEN created_at AND created_at + 5, \
         'consent', json(consent_json), 'profile', json(profile_json)) FROM users",
    );
    let row: Value = serde_json::from_str(&row).unwrap();
    assert_eq!(row["profile"]["kind"], "individual");
    assert_eq!(row["profile"]["goals"], KAGISO);
    assert_eq!(
        row["profile"]["links"],
        json!(["https://clinicqueue.example"])
    );
    let mut rest = row.clone();
    rest["profile"] = Value::Null;
    assert_eq!(
        rest,
        json!({
            "kind": "individual", "first_name": "Kagiso", "business": "", "digest": 0, "ip": null, "intel": null, "ai": null,
            "guide": null, "seen": 1, "profile": null,
            "consent": { "notice": 1, "signup_at": created, "facts_at": null, "facts_notice": null, "facts_off_at": null },
        })
    );

    // Every field in the order it is checked: the first problem is the one reported.
    let long = "é".repeat(1600);
    let name = "Just your first name: up to 40 characters, no numbers, dots or web addresses.";
    let one_line = "Tell us what you're working on or what would help. One line is enough.";
    let too_long = "That's 600 characters over. Keep the main points.";
    // The field, what can be wrong with it and what we say then, and a value that is right.
    type Check = (&'static str, Vec<(Value, &'static str)>, Value);
    let checks: Vec<Check> = vec![
        (
            "kind",
            [json!("robot"), json!(""), json!(null), json!(7)]
                .map(|v| (v, "Choose who this account is for."))
                .into(),
            json!("individual"),
        ),
        (
            "first_name",
            [
                (json!(""), "Enter your first name."),
                (json!("  "), "Enter your first name."),
                (json!(null), "Enter your first name."),
                (json!("x".repeat(41)), name),
                (json!("Saroj\u{7}x"), name),
                (json!("Saroj\nhi"), name),
            ]
            .into_iter()
            .chain(
                "./:@<>\\\"#7٣"
                    .chars()
                    .map(|c| (json!(format!("Sa{c}roj")), name)),
            )
            .collect(),
            json!("Saroj"),
        ),
        (
            "about",
            vec![
                (json!(""), one_line),
                (json!(" \n "), one_line),
                (json!(long), too_long),
                (
                    json!(format!(" {} ", "é".repeat(1001))),
                    "That's 1 character over. Keep the main points.",
                ),
            ],
            json!(SAROJ),
        ),
        (
            "email",
            vec![(json!("not an address"), "Enter a valid email address.")],
            json!("saroj@mail.example"),
        ),
        (
            "password",
            vec![(
                json!("short"),
                "Use at least 8 characters for your password.",
            )],
            json!(PASSWORD),
        ),
    ];
    let mut body = json!({});
    for (field, bad, _) in &checks {
        body[*field] = bad[0].0.clone();
    }
    for (field, bad, good) in checks {
        for (value, message) in bad {
            body[field] = value;
            let r = c.post("/api/auth/signup", &body);
            assert_eq!(
                (r.status, r.json()),
                (
                    422,
                    json!({ "error": { "code": "validation", "message": message, "field": field } })
                ),
                "{body}"
            );
        }
        body[field] = good;
    }
    let r = c.post("/api/auth/signup", &body);
    assert_eq!(r.status, 201, "{}", r.text());
    assert_eq!(r.json()["user"]["first_name"], "Saroj");

    // An address belongs to one account, of either kind, and each kind hears it in its own words.
    let taken = c.post("/api/auth/signup", &body);
    is_problem(
        &taken,
        409,
        "That email already has an account. Sign in, or use a different email for this one.",
    );
    assert_eq!(taken.json()["error"]["field"], "email");
    let mut business = json!({ "business_name": "Acme", "website": "acme.example", "email": "saroj@mail.example", "password": PASSWORD });
    let mut other = env.client_from("81.2.69.161");
    let r = other.post("/api/auth/signup", &business);
    is_problem(
        &r,
        409,
        "An account with this email already exists. Try signing in instead.",
    );
    // Too many from one network, as for a business.
    body["email"] = json!("late@mail.example");
    let r = c.post("/api/auth/signup", &body);
    is_problem(
        &r,
        429,
        "Too many attempts. Please wait a few minutes and try again.",
    );

    // A business may say what it is. Its answer never mentions a kind.
    business["email"] = json!("ops@acme.example");
    business["kind"] = json!("business");
    let r = other.post("/api/auth/signup", &business);
    assert_eq!(r.status, 201, "{}", r.text());
    assert!(r.json()["user"].get("kind").is_none());
    assert_eq!(r.json()["user"]["business_name"], "Acme");

    let names = ["Anne-Marie", "O'Brien", "Thandeka Zinhle", "नीलम", "José"];
    for (i, name) in names.into_iter().enumerate() {
        let mut c = env.client_from(&format!("81.2.70.{i}"));
        let words = format!(" {} ", "é".repeat(1000));
        let user = join(&mut c, name, &format!("name{i}@mail.example"), &words);
        assert_eq!(user["user"]["first_name"], name);
        assert_eq!(me(&mut c)["profile"]["goals"], words.trim());
    }
}

#[test]
fn the_first_day_of_two_people() {
    // One worker, held by a business that is being researched: both drafts have to wait.
    let env = Env::start(&[("MAX_CONCURRENT_RUNS", "1")]);
    hold(&env, "business_profile", 6.0);
    signup(&mut env.client(), "Acme", "ops@acme.example");
    let mut people = [
        ("Kagiso", "kagiso@mail.example", KAGISO, kagiso()),
        ("Saroj", "saroj@mail.example", SAROJ, saroj()),
    ]
    .map(|(name, email, about, confirmed)| {
        let mut c = env.client();
        let joined = join(&mut c, name, email, about);
        assert_eq!(joined["user"]["onboarding"], "researching");
        (c, about, confirmed)
    });
    for (c, ..) in &mut people {
        let me = me(c);
        let keys: Vec<&String> = me.as_object().unwrap().keys().collect();
        assert_eq!(
            keys,
            [
                "guide", "last_run", "left_out", "profile", "run", "settings", "theme", "user"
            ]
        );
        assert_eq!(me["user"]["onboarding"], "researching");
        assert_eq!(
            (&me["run"]["kind"], &me["guide"], &me["left_out"]),
            (&json!("research"), &Value::Null, &json!(0))
        );
        let r = c.put("/api/profile", &json!({ "profile": { "goals": "x" } }));
        is_problem(&r, 409, STILL_READING);
        let r = c.post("/api/onboarding/research", &json!({}));
        is_problem(&r, 409, STILL_READING);
    }
    for (c, about, confirmed) in &mut people {
        let drafted = settle(c);
        assert_eq!(drafted["user"]["onboarding"], "review");
        assert_eq!(drafted["profile"]["goals"], *about, "their words are kept");
        let run = &drafted["last_run"];
        assert_eq!(
            run["progress"],
            json!({ "stage": "done", "message": "Your profile is ready", "percent": 100 })
        );
        assert_eq!(messages(run)[0], "Reading what you wrote");

        // Drafted again on request: it still overwrites nothing, and hints are for businesses.
        let r = c.post(
            "/api/onboarding/research",
            &json!({ "hints": "h".repeat(500) }),
        );
        assert_eq!(r.status, 202, "{}", r.text());
        let again = settle(c);
        assert_eq!(again["user"]["onboarding"], "review");
        assert_eq!(again["profile"]["goals"], *about);
        assert!(again["guide"].is_null(), "nothing before they confirm");

        // What stands in the way of confirming, in the order it is checked.
        let nothing = json!({ "headline": "", "industry": "", "seeking": [], "interests": [], "skills": [], "goals": "" });
        let place = "Add your town or city and country, so we only show what's open to you there.";
        let not_a_place = "We need a town or city here, like Soweto, South Africa.";
        let long = "x".repeat(1600);
        for (field, message, body) in [
            (
                "first_name",
                "Enter your first name.",
                json!({ "first_name": "", "profile": { "goals": long } }),
            ),
            (
                "location",
                place,
                json!({ "profile": { "location": " ", "goals": long } }),
            ),
            (
                "location",
                not_a_place,
                json!({ "profile": { "location": "https://soweto.example" } }),
            ),
            (
                "location",
                not_a_place,
                json!({ "profile": { "location": "2194" } }),
            ),
            (
                "website",
                "That doesn't look like a web address. Try something like example.com.",
                json!({ "profile": { "location": "Durban", "website": "https://not a site" } }),
            ),
            (
                "goals",
                "That's 600 characters over. Keep the main points.",
                json!({ "profile": { "location": "Durban", "goals": long } }),
            ),
        ] {
            let r = c.put("/api/profile", &body);
            is_problem(&r, 422, message);
            assert_eq!(r.json()["error"]["field"], field);
        }
        // A name alone is nothing to search with, because no search may use it.
        for headline in ["", "Kagiso Saroj"] {
            let mut little = nothing.clone();
            little["location"] = json!("Durban, South Africa");
            little["headline"] = json!(headline);
            let r = c.put(
                "/api/profile",
                &json!({ "first_name": "Kagiso Saroj", "profile": little }),
            );
            is_problem(&r, 422, TOO_LITTLE);
            assert_eq!(r.json()["error"]["field"], "headline");
        }

        hold(&env, "plan", 1.0);
        let r = c.put(
            "/api/profile",
            &json!({ "first_name": " Kay ", "profile": confirmed, "kind": "business" }),
        );
        let saved = r.json();
        assert_eq!(r.status, 200, "{saved}");
        assert_eq!(
            (&saved["user"]["onboarding"], &saved["user"]["first_name"]),
            (&json!("ready"), &json!("Kay"))
        );
        assert_eq!(
            (&saved["run"]["kind"], &saved["run"]["trigger"]),
            (&json!("discover"), &json!("signup"))
        );
        assert_eq!(saved["profile"]["kind"], "individual");
        // The feed keeps only its latest steps, so the first ones are read as they come.
        let building = "Building your guide: who can help, what to claim, key dates";
        wait_for(10, || {
            let run = me(c)["run"].clone();
            let feed = run["log"].is_array().then(|| messages(&run))?;
            feed.iter().any(|m| m == building).then_some(())
        });
        let me = settle(c);
        assert_eq!(me["last_run"]["status"], "done", "{me}");
        assert_eq!(guide_was(&env), "built");
        for part in ["people", "claims", "dates"] {
            assert!(me["guide"][part].is_array(), "{me}");
        }
        assert!(me["guide"]["updated_at"].as_i64().unwrap() > 0);
        assert_eq!(me["theme"]["status"], "ready");
        let new = me["last_run"]["summary"]["new"].as_i64().unwrap();
        assert!(new > 1, "{me}");
        assert_eq!(
            me["last_run"]["progress"]["message"],
            format!("{new} new finds for you")
        );

        let finds = c.get("/api/opportunities");
        assert!(!finds.text().contains("only_for"));
        for find in finds.json()["items"].as_array().unwrap() {
            assert_eq!(find["site_icon"], "");
        }
        assert_eq!(search(c)["status"], "done");
        assert_eq!(guide_was(&env), "kept", "it isn't built twice");
        let r = c.post("/api/onboarding/research", &json!({}));
        is_problem(
            &r,
            409,
            "Your profile is already set up. You can change it in Settings.",
        );
        let r = c.post("/api/opportunities/999999/save", &json!({}));
        is_problem(&r, 404, "We couldn't find that one.");
    }
}

#[test]
fn a_search_that_fails_leaves_the_guide_and_says_nothing_in_the_log() {
    let env = Env::start(&[]);
    let mut c = env.client();
    join(&mut c, "Kagiso", "kagiso@mail.example", KAGISO);
    settle(&mut c);
    break_stage(&env, "evaluate", 400);
    save(&mut c, kagiso());
    let me = settle(&mut c);
    assert_eq!(me["last_run"]["status"], "failed", "{me}");
    assert_eq!(
        me["last_run"]["error"],
        "We couldn't reach the search service just now. We'll try again soon."
    );
    assert!(me["guide"].is_object(), "three tabs have something: {me}");

    env.mock_post("/_reset", &json!({}));
    break_stage(&env, "evaluate", 402);
    let run = search(&mut c);
    assert_eq!(
        run["error"],
        "The search service needs attention, so this update couldn't run. Everything on your page is safe, and we'll try again later."
    );
    env.mock_post("/_reset", &json!({}));
    assert_eq!(search(&mut c)["status"], "done");
    assert_eq!(guide_was(&env), "kept");

    // The service's reply can repeat what someone wrote, so the log holds where and which status.
    let log = env.log();
    for expected in ["(discover), reviewing: status 400", "status 402"] {
        assert!(log.contains(expected), "{expected} in\n{log}");
    }
    assert!(!log.contains("mock: injected"), "{log}");
}

// ---------------------------------------------------------------------------------------------
// The guide
// ---------------------------------------------------------------------------------------------

#[test]
fn the_guide_shows_each_thing_once_and_counts_what_it_leaves_out() {
    let env = Env::start(&[("DEEPSEEK_API_KEY", "")]);
    let mut c = ready(&env, "saroj@mail.example", saroj());
    assert!(me(&mut c)["guide"].is_null(), "none was ever built");

    let item = |name: &str, only_for: Value| json!({ "name": name, "title": name, "when": "now", "source": { "url": format!("https://www.{name}.example/page?utm_source=x"), "title": name }, "only_for": only_for });
    let date = |name: &str, day: &str, only_for: Value| {
        let mut d = item(name, only_for);
        d["date"] = json!(day);
        d
    };
    let everyone = json!([]);
    let guide = json!({ "guide": {
        "updated_at": 1,
        "people": [item("open", everyone.clone()), item("women", json!([["woman"]])), item("active", everyone.clone()), item("dismissed", everyone.clone())],
        "claims": [item("dismissed", everyone.clone()), item("saved", everyone.clone()), item("expired", everyone.clone())],
        "dates": [date("past", "2020-01-01", everyone.clone()), date("saved", "2099-01-01", everyone.clone()),
                  date("dismissed", "2099-01-02", everyone.clone()), date("youth", "2099-01-03", json!([["youth"]]))],
    }, "built_for": "x" });
    let user: i64 = get(&env, "SELECT id FROM users");
    let db = env.db();
    db.execute("UPDATE users SET guide_json = ?1", [guide.to_string()])
        .unwrap();
    for status in ["active", "saved", "dismissed", "expired"] {
        db.execute(
            "INSERT INTO opportunities(user_id, url_key, data_json, score, category, status, first_seen_at, last_seen_at, updated_at) VALUES(?1, ?2, '{}', 50, 'other', ?3, 1, 1, 1)",
            (user, format!("{status}.example/page"), status),
        )
        .unwrap();
    }
    db.execute(
        "INSERT INTO runs(user_id, kind, status, trigger, created_at, stats_json) VALUES(?1, 'discover', 'done', 'manual', 1, '{\"engine\":{\"left_out\":3}}')",
        [user],
    )
    .unwrap();

    let shown = |me: &Value| {
        ["people", "claims", "dates"].map(|part| {
            let items = me["guide"][part].as_array().unwrap();
            let names: Vec<&str> = items
                .iter()
                .map(|i| i.get("name").unwrap_or(&i["title"]).as_str().unwrap())
                .collect();
            names.join(",")
        })
    };
    let r = c.get("/api/me");
    assert_eq!(shown(&r.json()), ["open,active", "expired", "saved"]);
    assert_eq!(r.json()["left_out"], 3 + 2);
    assert!(!r.text().contains("only_for"));

    save(&mut c, json!({ "facts": ["woman"] }));
    settle(&mut c);
    let r = c.get("/api/me");
    assert_eq!(shown(&r.json()), ["open,women,active", "expired", "saved"]);
    assert_eq!(r.json()["left_out"], 0, "they have said what applies");
    assert!(!r.text().contains("only_for"));
}

#[test]
fn a_change_starts_a_search_only_when_a_search_would_use_it() {
    let env = Env::start(&[("MANUAL_RUNS_PER_DAY", "50")]);
    let mut c = ready(&env, "kagiso@mail.example", kagiso());
    // Their own words name the project, so renaming it changes what is taken out of them.
    let goals = "Clinic Queue is a booking app for clinics. See clinicqueue.example.";
    save(&mut c, json!({ "goals": goals }));
    settle(&mut c);
    // What changes, and what the search it starts does with the guide.
    let town = json!({ "location": "Soweto, South Africa" });
    let steps: [(Value, Option<&str>); 13] = [
        (json!({}), None),
        (json!({ "organization": "Clinic Line" }), None),
        (json!({ "website": "https://clinicline.example" }), None),
        (json!({ "links": ["https://github.com/kagiso"] }), None),
        (json!({ "facts": [] }), None),
        (json!({ "skills": ["Java", "Rust"] }), Some("kept")),
        (town, Some("built")),
        (json!({ "facts": ["youth"] }), Some("built")),
        (json!({ "facts": ["youth", "disability"] }), Some("kept")),
        (json!({ "facts": ["youth"] }), None),
        (json!({ "registered": true }), Some("built")),
        (json!({ "facts": null }), None),
        (json!({ "avoid": "Loans" }), Some("built")),
    ];
    for (change, guide) in steps {
        let run = save(&mut c, change.clone())["run"].clone();
        assert_eq!(!run.is_null(), guide.is_some(), "{change}: {run}");
        if let Some(guide) = guide {
            assert_eq!(run["trigger"], "profile");
            assert_eq!(settle(&mut c)["last_run"]["status"], "done");
            assert_eq!(guide_was(&env), guide, "{change}");
        }
    }
    let r = c.put(
        "/api/profile",
        &json!({ "first_name": "Clinic", "profile": {} }),
    );
    assert_eq!(r.status, 200, "{}", r.text());
    assert!(r.json()["run"].is_null(), "a new first name: {}", r.text());
}

// ---------------------------------------------------------------------------------------------
// Limits, pauses and what each kind can't reach
// ---------------------------------------------------------------------------------------------

#[test]
fn a_day_has_four_drafts_three_guides_and_an_hour_ten_downloads() {
    let env = Env::start(&[]);
    let mut c = env.client();
    join(&mut c, "Kagiso", "kagiso@mail.example", KAGISO);
    settle(&mut c);
    let r = c.post("/api/guide/refresh", &json!({}));
    is_problem(
        &r,
        409,
        "Check your profile first, then we'll build your guide.",
    );
    for _ in 0..3 {
        let r = c.post("/api/onboarding/research", &json!({}));
        assert_eq!(r.status, 202, "{}", r.text());
        settle(&mut c);
    }
    let r = c.post("/api/onboarding/research", &json!({}));
    is_problem(
        &r,
        429,
        "We've drafted your profile a few times today. Fill it in below instead, or try again tomorrow.",
    );
    assert!(r.header("retry-after").is_some());

    hold(&env, "evaluate", 1.0);
    save(&mut c, kagiso());
    let r = c.post("/api/guide/refresh", &json!({}));
    assert_eq!(
        (r.status, &r.json()["run"]["kind"]),
        (200, &json!("discover")),
        "whatever is under way"
    );
    settle(&mut c);
    for _ in 0..3 {
        set(
            &env,
            "UPDATE users SET guide_json = json_set(guide_json, '$.guide.updated_at', 5)",
        );
        let r = c.post("/api/guide/refresh", &json!({}));
        assert_eq!(
            (r.status, &r.json()["run"]["kind"]),
            (202, &json!("guide")),
            "{}",
            r.text()
        );
        let me = settle(&mut c);
        assert_eq!(
            me["last_run"]["progress"],
            json!({ "stage": "done", "message": "Your guide is up to date", "percent": 100 })
        );
        let feed = messages(&me["last_run"]);
        assert!(feed.iter().any(|m| m == "Saving your guide"), "{feed:?}");
        assert!(
            me["guide"]["updated_at"].as_i64().unwrap() > 5,
            "due or not"
        );
    }
    let r = c.post("/api/guide/refresh", &json!({}));
    is_problem(
        &r,
        429,
        "You've refreshed your guide a few times today. Try again tomorrow.",
    );

    for _ in 0..10 {
        assert_eq!(c.get("/api/account/export").status, 200);
    }
    is_problem(
        &c.get("/api/account/export"),
        429,
        "Too many attempts. Please wait a few minutes and try again.",
    );
}

#[test]
fn without_a_key_a_person_gets_the_form_and_a_plain_reason() {
    let env = Env::start(&[("DEEPSEEK_API_KEY", "")]);
    let mut c = env.client();
    join(&mut c, "Saroj", "saroj@mail.example", SAROJ);
    let me = settle(&mut c);
    let no_key =
        "We can't search right now because this server isn't fully set up. Your profile is saved.";
    assert_eq!(me["user"]["onboarding"], "review");
    assert_eq!(me["profile"]["goals"], SAROJ);
    assert_eq!(me["last_run"]["error"], no_key);
    save(&mut c, saroj());
    assert_eq!(settle(&mut c)["last_run"]["error"], no_key);
    for path in ["/api/runs", "/api/guide/refresh", "/api/theme/refresh"] {
        is_problem(&c.post(path, &json!({})), 503, no_key);
    }
}

#[test]
fn people_who_stay_away_are_not_searched_for_and_unconfirmed_ones_go() {
    let mut env = Env::start(&[]);
    let mut away = ready(&env, "away@mail.example", kagiso());
    let mut business = env.client();
    ready_account(&mut business, "Acme", "ops@acme.example");
    wait_for(10, || (copies(&env) == 4).then_some(()));
    set(
        &env,
        "UPDATE users SET seen_at = unixepoch() - 61 * 86400, next_run_at = unixepoch() - 5; \
         UPDATE sessions SET last_seen_at = unixepoch() - 7200;",
    );
    // The business is searched for as ever. A few ticks later the person still isn't.
    let count = "SELECT COUNT(*) FROM runs WHERE trigger = 'schedule' AND user_id = (SELECT id FROM users WHERE kind = ";
    wait_for(20, || {
        (get::<i64>(&env, &format!("{count}'business')")) == 1).then_some(())
    });
    std::thread::sleep(Duration::from_millis(2500));
    let of_the_person = format!("{count}'individual')");
    assert_eq!(get::<i64>(&env, &of_the_person), 0);
    let waiting = "SELECT next_run_at < unixepoch() FROM users WHERE kind = 'individual'";
    assert!(get::<bool>(&env, waiting), "the date stays where it was");
    // Opening the page is all it takes.
    assert_eq!(away.get("/api/me").status, 200);
    wait_for(20, || (get::<i64>(&env, &of_the_person) == 1).then_some(()));
    settle(&mut away);

    // Two people and a business who never confirmed. For one person the thirty days are over.
    for (name, email) in [("Old", "old@mail.example"), ("New", "new@mail.example")] {
        let mut c = env.client();
        join(&mut c, name, email, SAROJ);
        settle(&mut c);
    }
    let mut late = env.client();
    signup(&mut late, "Late", "late@acme.example");
    settle(&mut late);
    wait_for(10, || (copies(&env) == 10).then_some(()));
    env.stop_server();
    set(
        &env,
        "UPDATE users SET created_at = unixepoch() - iif(email = 'new@mail.example', 29, 31) * 86400; \
         UPDATE emails SET created_at = unixepoch() - 181 * 86400 WHERE to_addr = 'ops@acme.example';",
    );
    // The first sweep comes with the start.
    env.start_server();
    let left = "SELECT group_concat(email, ' ') FROM (SELECT email FROM users ORDER BY email)";
    let expected = "away@mail.example late@acme.example new@mail.example ops@acme.example";
    wait_for(20, || (get::<String>(&env, left) == expected).then_some(()));
    // Her email went with her, and an old one with its row; both files of each.
    wait_for(10, || (copies(&env) == 6).then_some(()));
    let outbox = env.outbox().join("\n");
    assert!(!outbox.contains("old@mail.example") && !outbox.contains("ops@acme.example"));
    assert_eq!(get::<i64>(&env, "SELECT COUNT(*) FROM emails"), 3);
}

#[test]
fn each_kind_gets_the_ordinary_404_for_what_only_the_other_has() {
    let env = Env::start(&[("DEEPSEEK_API_KEY", "")]);
    let mut person = env.client();
    join(&mut person, "Kagiso", "kagiso@mail.example", KAGISO);
    let mut business = env.client();
    signup(&mut business, "Acme", "ops@acme.example");
    let json_body = [("Content-Type", "application/json")];
    let nowhere = person.get("/api/nowhere");
    let of_a_business = [
        ("PUT", "/api/account"),
        ("POST", "/api/intel/refresh"),
        ("GET", "/api/settings/ai"),
        ("PUT", "/api/settings/ai"),
        ("POST", "/api/settings/ai/test"),
        ("GET", "/api/connectors"),
        ("GET", "/api/connectors/audit"),
        ("POST", "/api/connectors/slack/start"),
        ("GET", "/api/connectors/slack/callback?code=x&state=y"),
        ("POST", "/api/connectors/slack/token"),
        ("DELETE", "/api/connectors/slack"),
    ];
    let of_a_person = [
        ("POST", "/api/guide/refresh"),
        ("GET", "/api/account/export"),
    ];
    for (method, path) in of_a_business {
        let r = person.request(method, path, &json_body, Some(b"{}"));
        assert_eq!(
            (r.status, r.body),
            (404, nowhere.body.clone()),
            "{method} {path}"
        );
        // Nothing is connected, which makes the last one a 404 of its own.
        if method != "DELETE" {
            let r = business.request(method, path, &json_body, Some(b"{}"));
            assert_ne!(r.text(), nowhere.text(), "{method} {path}");
        }
    }
    for (method, path) in of_a_person {
        let r = business.request(method, path, &json_body, Some(b"{}"));
        assert_eq!(
            (r.status, r.body),
            (404, nowhere.body.clone()),
            "{method} {path}"
        );
        for c in [&mut person, &mut business] {
            assert_eq!(c.put(path, &json!({})).status, 405, "PUT {path}");
        }
        assert_eq!(
            env.client().request(method, path, &json_body, None).status,
            401
        );
    }
    // Signed out, the way back from a service still leads to the page.
    let r = env.client().get("/api/connectors/slack/callback");
    assert_eq!(r.status, 302);

    // Settings are the same for both.
    let r = person.put(
        "/api/settings",
        &json!({ "frequency": "daily", "email_digest": true }),
    );
    assert_eq!(r.json()["settings"]["frequency"], "daily");
    assert_eq!(r.json()["settings"]["email_digest"], true);
}

// ---------------------------------------------------------------------------------------------
// Ticks and what leaves the server
// ---------------------------------------------------------------------------------------------

/// The limits of the finds in the table, with their status, whatever that is.
fn limited(env: &Env) -> Vec<String> {
    let db = env.db();
    let mut rows = db
        .prepare("SELECT status || ' ' || json_extract(data_json, '$.only_for') FROM opportunities WHERE json_extract(data_json, '$.only_for') IS NOT NULL ORDER BY 1")
        .unwrap();
    let rows = rows.query_map([], |r| r.get(0)).unwrap();
    rows.collect::<rusqlite::Result<_>>().unwrap()
}

/// Limit these finds to `groups` and give them a title that can be looked for.
fn limit(env: &Env, ids: &[i64], groups: Value, title: &str) {
    for id in ids {
        env.db()
            .execute(
                "UPDATE opportunities SET data_json = json_set(data_json, '$.only_for', json(?2), '$.title', ?3) WHERE id = ?1",
                (id, groups.to_string(), title),
            )
            .unwrap();
    }
}

#[test]
fn what_a_tick_brought_in_goes_when_the_tick_does() {
    let env = Env::start(&[("MANUAL_RUNS_PER_DAY", "50")]);
    // The mock answers "limited finds" with pages that turn everyone else away.
    let mut profile = kagiso();
    profile["skills"] = json!(["limited finds"]);
    let mut c = ready(&env, "kagiso@mail.example", profile);
    let consent = |env: &Env| -> Value {
        serde_json::from_str(&get::<String>(env, "SELECT consent_json FROM users")).unwrap()
    };
    let before = me(&mut c);
    assert!(before["left_out"].as_i64().unwrap() > 0, "counted");
    assert!(before["profile"].get("facts").is_none());
    assert!(limited(&env).is_empty(), "and not stored");
    assert!(consent(&env)["facts_at"].is_null());

    let saved = save(
        &mut c,
        json!({ "facts": ["equity", "woman", "disability", "nonsense"] }),
    );
    assert_eq!(
        saved["profile"]["facts"],
        json!(["equity", "woman", "disability"])
    );
    let after = settle(&mut c);
    assert_eq!(after["left_out"], 0);
    assert!(!limited(&env).is_empty(), "shown now");
    assert!(consent(&env)["facts_at"].is_i64() && consent(&env)["facts_notice"] == 1);
    assert!(consent(&env)["facts_off_at"].is_null());
    let list = c.get("/api/opportunities");
    assert!(!list.text().contains("only_for"));

    // From here on the test says who each find is for.
    set(
        &env,
        "UPDATE opportunities SET data_json = json_remove(data_json, '$.only_for')",
    );
    let ids: Vec<i64> = {
        let list = list.json();
        let items = list["items"].as_array().unwrap();
        items.iter().map(|i| i["id"].as_i64().unwrap()).collect()
    };
    assert!(ids.len() >= 8, "{ids:?}");
    limit(&env, &ids[..4], json!([["equity"]]), "Zebracorn award");
    limit(&env, &ids[4..5], json!([["equity"], ["woman"]]), "Either");
    limit(&env, &ids[5..6], json!([["disability"]]), "Access fund");
    let act = |c: &mut Client, id: i64, action: &str| {
        let r = c.post(&format!("/api/opportunities/{id}/{action}"), &json!({}));
        assert_eq!(r.status, 200, "{}", r.text());
        assert!(!r.text().contains("only_for"));
    };
    act(&mut c, ids[0], "save");
    act(&mut c, ids[1], "dismiss");
    set(
        &env,
        &format!(
            "UPDATE opportunities SET status = 'expired' WHERE id = {}",
            ids[2]
        ),
    );
    // One an ordinary search found, saved as well.
    act(&mut c, ids[6], "save");

    let r = save(&mut c, json!({ "facts": ["woman", "disability"] }));
    assert!(r["run"].is_null(), "taking a tick away starts nothing");
    assert_eq!(
        limited(&env),
        [
            "active [[\"disability\"]]",
            "active [[\"equity\"],[\"woman\"]]",
            "saved [[\"equity\"]]",
        ],
        "what still fits stays, and what they saved"
    );
    let page = c.get("/api/opportunities").json();
    assert_eq!(page["items"].as_array().unwrap().len(), ids.len() - 3);

    // The switch goes off while a search that began with it on is running.
    hold(&env, "evaluate", 2.0);
    let r = c.post("/api/runs", &json!({}));
    assert_eq!(r.status, 202);
    wait_running(&mut c, "discover");
    let r = save(&mut c, json!({ "facts": null }));
    assert_eq!(r["run"]["status"], "running", "still the same search");
    assert!(r["profile"].get("facts").is_none());
    assert_eq!(limited(&env), ["saved [[\"equity\"]]"]);
    assert_eq!(settle(&mut c)["last_run"]["status"], "done");
    assert_eq!(limited(&env), ["saved [[\"equity\"]]"], "nor afterwards");
    assert!(consent(&env)["facts_off_at"].is_i64());
    let stored: String = get(&env, "SELECT profile_json FROM users");
    assert!(!stored.contains("facts"), "{stored}");

    // The title of the one they saved would still say which group, so it never leaves again.
    assert_eq!(
        get::<i64>(
            &env,
            "SELECT COUNT(*) FROM opportunities WHERE status = 'saved' AND json_extract(data_json, '$.title') = 'Zebracorn award'"
        ),
        1
    );
    set(
        &env,
        &format!(
            "UPDATE opportunities SET data_json = json_set(data_json, '$.title', 'Quillfish prize') WHERE id = {}",
            ids[6]
        ),
    );
    env.mock_post("/_reset", &json!({}));
    search(&mut c);
    let asked = json!(sent(&env)).to_string();
    assert!(asked.contains("Quillfish"), "titles do go into prompts");
    assert!(!asked.contains("Zebracorn"));
}

#[test]
fn nothing_about_a_person_is_left_where_it_should_not_be() {
    let env = Env::start(&[("LOG", "debug"), ("MANUAL_RUNS_PER_DAY", "50")]);
    let mut c = env.client_from("81.2.69.160");
    join(&mut c, "Saroj", "saroj@mail.example", SAROJ);
    settle(&mut c);
    save(&mut c, saroj());
    settle(&mut c);
    for path in ["/api/guide/refresh", "/api/theme/refresh"] {
        for _ in 0..2 {
            let r = c.post(path, &json!({}));
            assert_eq!(r.status, 202, "{}", r.text());
            settle(&mut c);
        }
    }
    let mut again = env.client_from("81.2.69.161");
    let r = again.post(
        "/api/auth/login",
        &json!({ "email": "saroj@mail.example", "password": PASSWORD }),
    );
    assert_eq!(
        r.json()["user"],
        me(&mut c)["user"],
        "signing in answers with the same person"
    );
    search(&mut again);
    let ip = "SELECT last_ip FROM users WHERE kind = 'individual'";
    assert_eq!(get::<Option<String>>(&env, ip), None);

    let queries = |entries: &[Value]| -> Vec<Value> {
        let search = |e: &&Value| e["path"].as_str().unwrap().ends_with("/search");
        let bodies = entries.iter().filter(search);
        bodies
            .map(|e| serde_json::from_str(e["body"].as_str().unwrap()).unwrap())
            .collect()
    };
    let hers = queries(&sent(&env));
    assert!(hers.len() > 5, "{hers:?}");
    assert!(hers.iter().all(|q| q.get("localization").is_none()));
    env.mock_post("/_reset", &json!({}));

    // A business beside her, whose searches are placed by its address as ever.
    let mut business = env.client_from("81.2.69.162");
    ready_account(&mut business, "Acme", "ops@acme.example");
    search(&mut business);
    let theirs = queries(&sent(&env));
    assert!(theirs.iter().any(|q| q["localization"] == "81.2.69.162"));

    // The log says that calls were made and never what they asked, for both kinds.
    let log = env.log();
    assert!(
        log.contains("search") && log.contains("status 200 attempts 1"),
        "{log}"
    );
    assert!(log.contains("photo found") || log.contains("nothing suitable"));
    for words in ["Pietermaritzburg", "grandson", "Saroj", "gardening"] {
        assert!(!log.contains(words), "{words} in\n{log}");
    }
    for q in hers.iter().chain(&theirs) {
        let q = q["query"].as_str().unwrap();
        assert!(!log.contains(q), "{q} in\n{log}");
    }

    // Of her finished searches only the latest of each kind still says what it looked for.
    let feeds = |kind: &str| -> String {
        get(
            &env,
            &format!(
                "SELECT group_concat(kind || ' ' || feeds || '/' || runs, ', ') FROM (SELECT r.kind, COUNT(*) AS runs, \
                 SUM(log_json IS NOT NULL AND progress_json IS NOT NULL) AS feeds, SUM(log_json IS NULL AND progress_json IS NULL) AS empty \
                 FROM runs r JOIN users u ON u.id = r.user_id WHERE u.kind = '{kind}' GROUP BY r.kind HAVING feeds + empty = runs ORDER BY r.kind)"
            ),
        )
    };
    assert_eq!(
        feeds("individual"),
        "discover 1/2, guide 1/2, research 1/1, theme 1/2"
    );
    assert_eq!(feeds("business"), "discover 2/2, research 1/1");
}

// ---------------------------------------------------------------------------------------------
// Crashes and edits
// ---------------------------------------------------------------------------------------------

#[test]
fn a_crash_costs_nobody_their_words_and_nothing_twice() {
    let mut env = Env::start(&[]);
    let mut c = env.client();
    join(&mut c, "Kagiso", "kagiso@mail.example", KAGISO);
    settle(&mut c);
    let attempts =
        |env: &Env| get::<i64>(env, "SELECT attempts FROM runs ORDER BY id DESC LIMIT 1");

    // While drafting: it starts again, from words that were saved before it began.
    let drafting = "UPDATE users SET onboarding = 'researching'; UPDATE runs SET status = 'running', finished_at = NULL";
    restart(&mut env, &mut c, drafting);
    let me = settle(&mut c);
    assert_eq!(
        (&me["user"]["onboarding"], &me["last_run"]["status"]),
        (&json!("review"), &json!("done"))
    );
    assert_eq!(
        (me["profile"]["goals"].as_str(), attempts(&env)),
        (Some(KAGISO), 1)
    );
    // The third time it stops trying and leaves them the form.
    restart(&mut env, &mut c, &format!("{drafting}, attempts = 2"));
    let me = settle(&mut c);
    assert_eq!(
        (&me["user"]["onboarding"], &me["last_run"]["status"]),
        (&json!("review"), &json!("failed"))
    );
    assert_eq!(
        me["last_run"]["error"],
        "We couldn't finish drafting your profile. What you wrote is still here, further down."
    );
    assert_eq!(me["profile"]["goals"], KAGISO);

    // In a search, after its guide was saved: the guide isn't built or paid for again.
    save(&mut c, kagiso());
    settle(&mut c);
    assert_eq!(guide_was(&env), "built");
    let stuck = "UPDATE runs SET status = 'running', finished_at = NULL WHERE id = (SELECT MAX(id) FROM runs)";
    restart(&mut env, &mut c, stuck);
    assert_eq!(settle(&mut c)["last_run"]["status"], "done");
    assert_eq!((guide_was(&env).as_str(), attempts(&env)), ("kept", 1));

    // In a guide run: it goes back to the queue.
    let r = c.post("/api/guide/refresh", &json!({}));
    assert_eq!(r.status, 202, "{}", r.text());
    settle(&mut c);
    restart(
        &mut env,
        &mut c,
        &format!("{stuck}; UPDATE users SET guide_json = NULL"),
    );
    let me = settle(&mut c);
    assert_eq!(
        (&me["last_run"]["kind"], &me["last_run"]["status"]),
        (&json!("guide"), &json!("done"))
    );
    assert!(me["guide"].is_object());
    assert_eq!(attempts(&env), 1);
}

#[test]
fn what_is_changed_during_a_run_counts() {
    // One worker, so a run can be made to wait behind another account's.
    let env = Env::start(&[
        ("MAX_CONCURRENT_RUNS", "1"),
        ("MANUAL_RUNS_PER_DAY", "50"),
        ("EMAIL_DIGESTS", "on"),
    ]);
    let mut person = ready(&env, "kagiso@mail.example", kagiso());
    let mut business = env.client();
    ready_account(&mut business, "Acme", "ops@acme.example");
    let digests = "SELECT COUNT(*) FROM emails WHERE kind = 'digest'";
    let settings = |c: &mut Client, body: Value| {
        let r = c.put("/api/settings", &body);
        assert_eq!(r.status, 200, "{}", r.text());
    };

    // The schedule and the emails turned off during a search stay off, for both kinds.
    for c in [&mut person, &mut business] {
        settings(c, json!({ "frequency": "weekly", "email_digest": true }));
        set(&env, "DELETE FROM opportunities");
        hold(&env, "evaluate", 1.5);
        let r = c.post("/api/runs", &json!({}));
        assert_eq!(r.status, 202, "{}", r.text());
        wait_running(c, "discover");
        settings(c, json!({ "frequency": "off", "email_digest": false }));
        let me = settle(c);
        assert!(me["last_run"]["summary"]["new"].as_i64().unwrap() > 0);
        assert!(me["settings"]["next_run_at"].is_null(), "{me}");
        assert_eq!(me["settings"]["frequency"], "off");

        // Also when that search was a scheduled one and failed, which is tried again otherwise.
        settings(c, json!({ "frequency": "weekly" }));
        env.mock_post(
            "/_fail",
            &json!({ "prefix": "/v1/", "stage": "evaluate", "status": 400, "times": 1000, "delay": 1.5 }),
        );
        let id = me["user"]["id"].as_i64().unwrap();
        set(
            &env,
            &format!("UPDATE users SET next_run_at = unixepoch() - 5 WHERE id = {id}"),
        );
        wait_running(c, "discover");
        settings(c, json!({ "frequency": "off" }));
        let me = settle(c);
        assert_eq!(
            (&me["last_run"]["trigger"], &me["last_run"]["status"]),
            (&json!("schedule"), &json!("failed"))
        );
        assert!(me["settings"]["next_run_at"].is_null(), "{me}");
        env.mock_post("/_reset", &json!({}));
    }
    std::thread::sleep(Duration::from_millis(300));
    assert_eq!(get::<i64>(&env, digests), 0);

    // A new place during a search: that one ends as it began, and another follows with a new guide.
    let runs = "SELECT group_concat(kind || ' ' || trigger, ', ') FROM (SELECT kind, trigger FROM runs WHERE id > ";
    let mut c = person;
    let last: i64 = get(&env, "SELECT MAX(id) FROM runs");
    hold(&env, "evaluate", 1.5);
    assert_eq!(c.post("/api/runs", &json!({})).status, 202);
    wait_running(&mut c, "discover");
    let r = save(&mut c, json!({ "location": "Soweto, South Africa" }));
    assert_eq!(r["run"]["trigger"], "manual", "the one under way");
    // A first name is only theirs: nothing follows it.
    let r = c.put(
        "/api/profile",
        &json!({ "first_name": "Kay", "profile": {} }),
    );
    assert_eq!(r.json()["user"]["first_name"], "Kay");
    let me = settle(&mut c);
    assert_eq!(me["profile"]["location"], "Soweto, South Africa");
    assert_eq!(
        get::<String>(&env, &format!("{runs}{last} ORDER BY id)")),
        "discover manual, discover profile"
    );
    assert_eq!(guide_was(&env), "built");

    // The same during a guide run, here one that still waits for the worker.
    let last: i64 = get(&env, "SELECT MAX(id) FROM runs");
    hold(&env, "business_profile", 3.0);
    signup(&mut env.client(), "Bolt", "ops@bolt.example");
    let r = c.post("/api/guide/refresh", &json!({}));
    assert_eq!(r.status, 202, "{}", r.text());
    let r = save(&mut c, json!({ "location": "Durban, South Africa" }));
    assert_eq!(r["run"]["kind"], "guide");
    settle(&mut c);
    assert_eq!(
        get::<String>(&env, &format!("{runs}{last} ORDER BY id)")),
        "research signup, guide manual, discover profile"
    );
}

// ---------------------------------------------------------------------------------------------
// Download, emails, deletion
// ---------------------------------------------------------------------------------------------

#[test]
fn the_download_holds_everything_but_what_opens_the_account() {
    let env = Env::start(&[]);
    let mut c = ready(&env, "kagiso@mail.example", kagiso());
    let empty = c.get("/api/account/export").json();
    assert_eq!(empty["notes"], json!([]));
    assert!(empty["consent"]["facts_at"].is_null());
    save(&mut c, json!({ "facts": ["youth"] }));
    settle(&mut c);
    let r = c.post("/api/steering", &json!({ "text": "More grants" }));
    assert_eq!(r.status, 201);
    let finds = c.get("/api/opportunities").json();
    let id = |i: usize| finds["items"][i]["id"].as_i64().unwrap();
    limit(&env, &[id(0)], json!([["youth"]]), "Youth prize");
    c.post(&format!("/api/opportunities/{}/save", id(0)), &json!({}));
    c.post(
        &format!("/api/opportunities/{}/vote", id(0)),
        &json!({ "vote": 1 }),
    );
    c.post(&format!("/api/opportunities/{}/dismiss", id(1)), &json!({}));
    let guide = json!({ "guide": { "updated_at": 7, "claims": [{ "title": "Youth fund", "only_for": [["woman"]], "source": { "url": "https://fund.example/a", "title": "Fund" } }] }, "built_for": "x" });
    env.db()
        .execute("UPDATE users SET guide_json = ?1", [guide.to_string()])
        .unwrap();
    c.post(
        "/api/auth/forgot",
        &json!({ "email": "kagiso@mail.example" }),
    );
    wait_for(10, || {
        (get::<i64>(&env, "SELECT COUNT(*) FROM emails") == 2).then_some(())
    });

    let r = c.get("/api/account/export");
    assert_eq!(r.status, 200);
    assert_eq!(r.header("content-type"), Some("application/json"));
    assert_eq!(
        r.header("content-disposition"),
        Some("attachment; filename=\"prospect-my-data.json\"")
    );
    assert_eq!(r.header("cache-control"), Some("no-store"));
    let data = r.json();
    let keys = |v: &Value| -> String {
        let keys: Vec<&str> = v.as_object().unwrap().keys().map(String::as_str).collect();
        keys.join(" ")
    };
    assert_eq!(
        keys(&data),
        "account consent emails exported_at finds guide notes page profile searches settings"
    );
    let stamp = |v: &Value| {
        let s = v.as_str().unwrap_or_default();
        assert!(
            s.len() == 20 && s.ends_with('Z') && s.starts_with("20"),
            "{v}"
        );
    };
    let page = me(&mut c);
    assert_eq!(
        keys(&data["account"]),
        "created_at email first_name seen_at"
    );
    assert_eq!(data["account"]["email"], "kagiso@mail.example");
    assert_eq!(data["account"]["first_name"], "Kagiso");
    assert_eq!(
        keys(&data["consent"]),
        "facts_at facts_notice facts_off_at notice signup_at"
    );
    assert_eq!(
        (&data["consent"]["notice"], &data["consent"]["facts_notice"]),
        (&json!(1), &json!(1))
    );
    assert!(data["consent"]["facts_off_at"].is_null());
    let read_at = |v: &Value| v["profile"]["research"]["researched_at"].clone();
    let mut profile = data["profile"].clone();
    profile["research"]["researched_at"] = read_at(&page);
    assert_eq!(profile, page["profile"], "ticks included");
    assert_eq!(data["profile"]["facts"], json!(["youth"]));
    let claim = &data["guide"]["claims"][0];
    assert_eq!(
        claim["only_for"],
        json!([["woman"]]),
        "also what no tab shows"
    );
    assert_eq!(page["guide"]["claims"], json!([]));
    assert_eq!(data["guide"]["updated_at"], "1970-01-01T00:00:07Z");

    let stored: i64 = get(&env, "SELECT COUNT(*) FROM opportunities");
    let all = data["finds"].as_array().unwrap();
    assert_eq!(all.len() as i64, stored);
    let find = all.iter().find(|f| f["title"] == "Youth prize").unwrap();
    assert_eq!(
        (&find["status"], &find["vote"]),
        (&json!("saved"), &json!(1))
    );
    assert_eq!(find["only_for"], json!([["youth"]]));
    assert!(all.iter().any(|f| f["status"] == "dismissed"));
    assert_eq!(data["notes"][0]["text"], "More grants");
    assert_eq!(keys(&data["page"]), "accent credit label photo");
    assert_eq!(data["page"]["label"], page["theme"]["label"]);
    assert_eq!(data["page"]["photo"], page["theme"]["source_url"]);
    assert_eq!(
        keys(&data["settings"]),
        "email_digest frequency last_run_at next_run_at"
    );
    let searches = data["searches"].as_array().unwrap();
    let kinds: Vec<&str> = searches
        .iter()
        .map(|s| s["kind"].as_str().unwrap())
        .collect();
    assert_eq!(kinds, ["research", "discover", "discover"]);
    assert_eq!(keys(&searches[0]), "error kind started_at status steps");
    let steps = |i: usize| searches[i]["steps"].as_array().unwrap();
    assert!(steps(1).is_empty(), "an earlier search of the same kind");
    let last = steps(2).last().unwrap().as_str().unwrap();
    assert!(
        last.ends_with(" for you") || last == "Your page is up to date",
        "{last}"
    );
    assert_eq!(data["emails"][0]["subject"], "Welcome to Prospect, Kagiso");
    assert_eq!(keys(&data["emails"][1]), "kind sent_at subject");
    for time in [
        &data["exported_at"],
        &read_at(&data),
        &data["account"]["created_at"],
        &data["account"]["seen_at"],
        &data["consent"]["signup_at"],
        &data["consent"]["facts_at"],
        &find["first_seen_at"],
        &data["notes"][0]["created_at"],
        &data["settings"]["last_run_at"],
        &data["settings"]["next_run_at"],
        &searches[0]["started_at"],
        &data["emails"][0]["sent_at"],
    ] {
        stamp(time);
    }

    // What opens the account isn't in it.
    let text = r.text();
    let hash: String = get(&env, "SELECT password_hash FROM users");
    let session: String = get(&env, "SELECT token_hash FROM sessions");
    let reset: String = get(&env, "SELECT token_hash FROM password_resets");
    for secret in [&hash, &session, &reset, &c.cookie.clone().unwrap()] {
        assert!(!text.contains(secret.as_str()));
    }
    assert!(!text.contains("argon2") && !text.contains("cost_usd"));
}

#[test]
fn emails_name_nothing_personal_and_a_persons_are_not_tracked() {
    let env = Env::start(&[
        ("MAILGUN_API_KEY", "key-test"),
        ("MAILGUN_DOMAIN", "mg.example"),
        ("MAILGUN_SENDER_EMAIL", "hello@mg.example"),
        ("EMAIL_DIGESTS", "on"),
    ]);
    // One area an email may name, and one it only counts.
    let mut profile = kagiso();
    profile["seeking"] = json!(["backing", "claims"]);
    let mut c = ready(&env, "kagiso@mail.example", profile);
    let mail = |env: &Env, to: &str, n: usize| -> Vec<Value> {
        wait_for(10, || {
            let sent = env.mock_get("/_mail");
            let theirs: Vec<Value> = sent
                .as_array()
                .unwrap()
                .iter()
                .filter(|m| m["to"].to_string().contains(to))
                .cloned()
                .collect();
            (theirs.len() >= n).then_some(theirs)
        })
    };
    // Off at first: new finds and no email.
    set(&env, "DELETE FROM opportunities");
    assert!(search(&mut c)["summary"]["new"].as_i64().unwrap() > 0);
    std::thread::sleep(Duration::from_millis(500));
    assert_eq!(mail(&env, "kagiso", 1).len(), 1, "only the welcome");

    let r = c.put("/api/settings", &json!({ "email_digest": true }));
    assert_eq!(r.json()["settings"]["email_digest"], true);
    set(&env, "DELETE FROM opportunities");
    let new = search(&mut c)["summary"]["new"].as_i64().unwrap();
    let digest = mail(&env, "kagiso", 2)[1].clone();
    assert_eq!(
        digest["subject"],
        format!("{new} new finds on your Prospect page")
    );
    let text = digest["text"].as_str().unwrap();
    let body = format!("{text}{}", digest["html"].as_str().unwrap());
    let stored: Vec<Opportunity> = {
        let db = env.db();
        let mut rows = db.prepare("SELECT data_json FROM opportunities").unwrap();
        let rows = rows.query_map([], |r| r.get::<_, String>(0)).unwrap();
        rows.map(|r| serde_json::from_str(&r.unwrap()).unwrap())
            .collect()
    };
    assert_eq!(stored.len() as i64, new);
    let (personal, shown): (Vec<_>, Vec<_>) = stored.iter().partition(|o| o.is_personal());
    assert!(!personal.is_empty() && !shown.is_empty());
    for find in personal {
        assert!(!body.contains(&find.title), "{} in\n{text}", find.title);
        assert!(!body.contains(&find.url));
    }
    // The first of the best, as the email lists them.
    let best = shown.iter().min_by_key(|o| Reverse(o.score)).unwrap();
    assert!(text.contains(&best.title), "{} in\n{text}", best.title);

    c.post(
        "/api/auth/forgot",
        &json!({ "email": "kagiso@mail.example" }),
    );
    let reset = mail(&env, "kagiso", 3)[2].clone();
    assert!(
        reset["text"]
            .as_str()
            .unwrap()
            .contains("your Prospect account")
    );
    for m in mail(&env, "kagiso", 3) {
        assert_eq!(m["options"]["o:tracking"], "no", "{}", m["subject"]);
    }
    let mut business = env.client();
    signup(&mut business, "Acme", "ops@acme.example");
    business.post("/api/auth/forgot", &json!({ "email": "ops@acme.example" }));
    for m in mail(&env, "ops@acme", 2) {
        assert!(m["options"].get("o:tracking").is_none(), "{}", m["subject"]);
        assert_eq!(m["options"]["o:tracking-clicks"], "no");
    }
}

#[test]
fn a_deleted_account_leaves_nothing_behind() {
    let env = Env::start(&[]);
    let words = "zebra lantern pilot";
    let in_the_database = || -> usize {
        let files = std::fs::read_dir(env.dir.join("data")).unwrap().flatten();
        let db = files.filter(|f| f.file_name().to_string_lossy().starts_with("prospect.db"));
        db.map(|f| {
            let bytes = std::fs::read(f.path()).unwrap_or_default();
            String::from_utf8_lossy(&bytes).matches(words).count()
        })
        .sum()
    };
    let delete = |c: &mut Client| {
        let r = c.delete("/api/account", &json!({ "password": PASSWORD }));
        assert_eq!(r.status, 204, "{}", r.text());
    };
    let mut stays = ready(&env, "stays@mail.example", kagiso());

    // From the review, during a search, and a business: with two emails each.
    let about = format!("A {words} for my street.");
    let mut review = env.client();
    join(&mut review, "Kagiso", "review@mail.example", &about);
    settle(&mut review);
    let mut profile = kagiso();
    profile["goals"] = json!(about);
    let mut searching = ready(&env, "searching@mail.example", profile);
    let mut business = env.client();
    signup(&mut business, words, "ops@acme.example");
    settle(&mut business);
    for email in [
        "review@mail.example",
        "searching@mail.example",
        "ops@acme.example",
    ] {
        env.client()
            .post("/api/auth/forgot", &json!({ "email": email }));
    }
    wait_for(10, || (copies(&env) == 14).then_some(()));
    assert!(in_the_database() > 0, "the test can see stored words");
    hold(&env, "evaluate", 2.0);
    assert_eq!(searching.post("/api/runs", &json!({})).status, 202);
    wait_running(&mut searching, "discover");
    for c in [&mut review, &mut searching, &mut business] {
        delete(c);
    }
    assert_eq!(copies(&env), 2, "both files of the one who stays");
    let left = env.outbox().join("\n");
    assert!(left.contains("stays@mail.example") && !left.contains(words));
    // Let the search that was running come to its end.
    std::thread::sleep(Duration::from_millis(2500));
    assert_eq!(get::<i64>(&env, "SELECT COUNT(*) FROM users"), 1);
    for table in [
        "runs",
        "opportunities",
        "emails",
        "sessions",
        "password_resets",
    ] {
        let others =
            format!("SELECT COUNT(*) FROM {table} WHERE user_id NOT IN (SELECT id FROM users)");
        assert_eq!(get::<i64>(&env, &others), 0, "{table}");
    }
    let photos = std::fs::read_dir(env.dir.join("data/themes")).unwrap();
    assert!(photos.count() <= 1);
    wait_for(5, || (in_the_database() == 0).then_some(()));
    assert_eq!(me(&mut stays)["user"]["email"], "stays@mail.example");
}

#[test]
fn an_email_that_can_no_longer_be_logged_is_not_kept() {
    let env = Env::start(&[("DEEPSEEK_API_KEY", "")]);
    let mut c = env.client();
    join(&mut c, "Kagiso", "kagiso@mail.example", KAGISO);
    // Its row is written after its copy, and has to be there before rows are refused.
    let logged = || get::<i64>(&env, "SELECT COUNT(*) FROM emails");
    wait_for(10, || (logged() == 1).then_some(()));
    assert_eq!(copies(&env), 2);
    // The account goes while its email is on the way: here, every row for it is refused.
    set(
        &env,
        "CREATE TRIGGER gone BEFORE INSERT ON emails BEGIN SELECT RAISE(ABORT, 'gone'); END",
    );
    let forgot = json!({ "email": "kagiso@mail.example" });
    assert_eq!(c.post("/api/auth/forgot", &forgot).status, 202);
    wait_for(10, || env.log().contains("email reset sent").then_some(()));
    wait_for(10, || (copies(&env) == 2).then_some(()));
    // A database that fails in another way costs nobody their copy.
    set(&env, "DROP TRIGGER gone; ALTER TABLE emails RENAME TO away");
    assert_eq!(c.post("/api/auth/forgot", &forgot).status, 202);
    wait_for(10, || (copies(&env) == 4).then_some(()));
    std::thread::sleep(Duration::from_millis(300));
    assert_eq!(copies(&env), 4);
}

#[test]
fn starting_again_begins_with_nothing_of_the_first_account() {
    // Someone picks the wrong side: a business is being looked up when they delete it and sign up
    // as a person. The first run is still stopping when the second begins.
    let env = Env::start(&[]);
    let mut c = env.client();
    hold(&env, "business_profile", 2.0);
    let first = signup(&mut c, "Acme", "kagiso@mail.example")["user"]["id"].clone();
    wait_running(&mut c, "research");
    wait_for(10, || {
        let asked = sent(&env);
        asked
            .iter()
            .any(|e| e["stage"] == "business_profile")
            .then_some(())
    });
    let run = me(&mut c)["run"]["id"].clone();
    let r = c.delete("/api/account", &json!({ "password": PASSWORD }));
    assert_eq!(r.status, 204);
    let second = join(&mut c, "Kagiso", "kagiso@mail.example", KAGISO)["user"]["id"].clone();
    assert_ne!(first, second, "an id is never given out twice");
    assert_ne!(me(&mut c)["last_run"]["id"], run);
    let drafted = settle(&mut c);
    assert_ne!(drafted["last_run"]["id"], run);
    save(&mut c, kagiso());
    std::thread::sleep(Duration::from_millis(2500));
    let me = settle(&mut c);
    assert_eq!(me["last_run"]["status"], "done", "{me}");
    assert_eq!(me["user"]["onboarding"], "ready");
    assert_eq!(me["profile"]["goals"], KAGISO);
    assert_eq!(me["profile"]["organization"], "Clinic Queue");
}

// ---------------------------------------------------------------------------------------------
// A database from before
// ---------------------------------------------------------------------------------------------

#[test]
fn a_database_from_before_opens_and_takes_a_person() {
    let env = Env::start_on(include_str!("fixtures/v1.sql"));
    let mut c = env.client();
    let r = c.post(
        "/api/auth/login",
        &json!({ "email": "ops@harbourhygiene.example", "password": PASSWORD }),
    );
    assert_eq!(
        (r.status, &r.json()["user"]),
        (
            200,
            &json!({ "id": 1, "email": "ops@harbourhygiene.example", "business_name": "Harbour Hygiene", "website": "https://harbourhygiene.example", "created_at": 1795136000, "onboarding": "ready" })
        )
    );
    let first = me(&mut c);
    assert_eq!(first["profile"]["goals"], "Win two hospital contracts");
    assert!(first["profile"].get("kind").is_none());
    assert_eq!(
        first["intel"]["overview"]["headquarters"],
        "Cape Town, South Africa"
    );
    assert_eq!(first["settings"]["frequency"], "monthly");
    assert_eq!(first["settings"]["email_digest"], true);
    // The refresh that was waiting runs, and what was there before is still there.
    let after = settle(&mut c);
    assert_eq!(
        (&after["last_run"]["id"], &after["last_run"]["status"]),
        (&json!(2), &json!("done"))
    );
    let next = after["settings"]["next_run_at"].as_i64().unwrap();
    assert!(next > after["settings"]["last_run_at"].as_i64().unwrap() + 27 * DAY);
    let list = c.get("/api/opportunities").json();
    let items = list["items"].as_array().unwrap();
    let of = |title: &str| items.iter().find(|i| i["title"] == title).cloned();
    assert_eq!(of("Clinic hygiene partner").unwrap()["status"], "saved");
    assert_eq!(of("Library cleaning tender").unwrap()["status"], "active");
    assert!(
        of("School deep clean").is_none(),
        "dismissed stays dismissed"
    );
    assert!(items.len() > 2, "and there is something new");

    let c = ready(&env, "kagiso@mail.example", kagiso());
    assert_eq!(guide_was(&env), "built");
    assert!(c.cookie.is_some());
    let kinds = "SELECT group_concat(kind, ' ') FROM (SELECT kind FROM users ORDER BY id)";
    assert_eq!(get::<String>(&env, kinds), "business business individual");
}

// ---------------------------------------------------------------------------------------------
// With the finished engine
// ---------------------------------------------------------------------------------------------

#[test]
fn a_guide_that_fails_costs_nobody_their_finds_or_their_old_guide() {
    let env = Env::start(&[("MANUAL_RUNS_PER_DAY", "50")]);
    let mut c = env.client();
    join(&mut c, "Kagiso", "kagiso@mail.example", KAGISO);
    settle(&mut c);

    // Both halves fail.
    break_stage(&env, "guide", 400);
    break_stage(&env, "evaluate", 400);
    save(&mut c, kagiso());
    let me = settle(&mut c);
    assert_eq!(me["last_run"]["status"], "failed");
    assert!(me["guide"].is_null(), "never built: {me}");

    // The search works: it doesn't pay for the guide's failure, and the next one tries again.
    env.mock_post("/_reset", &json!({}));
    break_stage(&env, "guide", 400);
    let run = search(&mut c);
    assert_eq!(run["status"], "done", "{run}");
    assert_eq!(guide_was(&env), "failed");
    assert!(c.get("/api/me").json()["guide"].is_null());
    let log = env.log();
    assert!(log.contains("(discover), guide: status 400"), "{log}");
    assert!(!log.contains("mock: injected"), "{log}");
    env.mock_post("/_reset", &json!({}));
    search(&mut c);
    assert_eq!(guide_was(&env), "built");
    let built: String = get(&env, "SELECT guide_json FROM users");

    // A refresh that fails, for a passing reason and for the account.
    for status in [400, 402] {
        break_stage(&env, "guide", status);
        let r = c.post("/api/guide/refresh", &json!({}));
        assert_eq!(r.status, 202, "{}", r.text());
        let run = settle(&mut c)["last_run"].clone();
        assert_eq!(
            (&run["kind"], &run["error"]),
            (
                &json!("guide"),
                &json!("We couldn't refresh your guide this time. What you had is still here.")
            )
        );
        env.mock_post("/_reset", &json!({}));
    }
    assert_eq!(get::<String>(&env, "SELECT guide_json FROM users"), built);
    // A place that changes and a guide that fails: the old one stays, for its old place.
    break_stage(&env, "guide", 400);
    save(&mut c, json!({ "location": "Soweto, South Africa" }));
    settle(&mut c);
    assert_eq!(guide_was(&env), "failed");
    assert_eq!(get::<String>(&env, "SELECT guide_json FROM users"), built);
}

#[test]
fn what_happens_while_a_guide_is_being_built() {
    let mut env = Env::start(&[("MANUAL_RUNS_PER_DAY", "50")]);
    let mut c = ready(&env, "kagiso@mail.example", kagiso());
    let built_for = "SELECT json_extract(guide_json, '$.built_for') FROM users";
    let randburg: String = get(&env, built_for);
    let last_runs = "SELECT group_concat(kind || ' ' || trigger, ', ') FROM (SELECT kind, trigger FROM runs ORDER BY id DESC LIMIT 2)";

    // A new place during a guide run: what it builds is for the old place, and a search follows.
    hold(&env, "guide", 2.0);
    let r = c.post("/api/guide/refresh", &json!({}));
    assert_eq!(r.status, 202, "{}", r.text());
    wait_running(&mut c, "guide");
    hold(&env, "evaluate", 2.0);
    let r = save(&mut c, json!({ "location": "Soweto, South Africa" }));
    assert_eq!(r["run"]["kind"], "guide", "the one under way");
    wait_running(&mut c, "discover");
    assert_eq!(
        get::<String>(&env, last_runs),
        "discover profile, guide manual"
    );
    settle(&mut c);
    assert_eq!(guide_was(&env), "built");
    let soweto: String = get(&env, built_for);
    assert_ne!(randburg, soweto);
    let run = c.get("/api/me").json()["last_run"].clone();
    assert_eq!(run["kind"], "discover");

    // The same while a search builds it: saved with the place it was built for.
    hold(&env, "guide", 2.0);
    save(&mut c, json!({ "location": "Durban, South Africa" }));
    wait_running(&mut c, "discover");
    save(&mut c, json!({ "location": "Polokwane, South Africa" }));
    settle(&mut c);
    assert_eq!(guide_was(&env), "built");
    let polokwane: String = get(&env, built_for);
    assert!(![&randburg, &soweto].contains(&&polokwane));

    // A crash in the middle: it starts again and says so with its own steps.
    hold(&env, "guide", 3.0);
    let r = c.post("/api/guide/refresh", &json!({}));
    assert_eq!(r.status, 202, "{}", r.text());
    wait_running(&mut c, "guide");
    restart(&mut env, &mut c, "UPDATE users SET guide_json = NULL");
    let me = settle(&mut c);
    assert_eq!(
        (&me["last_run"]["kind"], &me["last_run"]["status"]),
        (&json!("guide"), &json!("done"))
    );
    assert!(me["guide"].is_object());
    let feed = messages(&me["last_run"]);
    for step in [
        "Planning where to look",
        "Writing your guide",
        "Saving your guide",
        "Your guide is up to date",
    ] {
        assert!(feed.iter().any(|m| m == step), "{step} in {feed:?}");
    }
    assert!(
        feed.iter().any(|m| m.starts_with("Searching: ")),
        "{feed:?}"
    );

    // Deleted in the middle: nothing comes back.
    hold(&env, "guide", 2.0);
    let r = c.post("/api/guide/refresh", &json!({}));
    assert_eq!(r.status, 202, "{}", r.text());
    wait_running(&mut c, "guide");
    let r = c.delete("/api/account", &json!({ "password": PASSWORD }));
    assert_eq!(r.status, 204);
    std::thread::sleep(Duration::from_millis(2500));
    assert_eq!(
        get::<i64>(
            &env,
            "SELECT (SELECT COUNT(*) FROM users) + (SELECT COUNT(*) FROM runs)"
        ),
        0
    );
}

#[test]
fn a_draft_that_is_under_way_reads_the_link_and_survives_a_crash() {
    let mut env = Env::start(&[]);
    let mut c = env.client();
    hold(&env, "person_profile", 3.0);
    join(&mut c, "Kagiso", "kagiso@mail.example", KAGISO);
    wait_for(20, || {
        let asked = sent(&env);
        asked
            .iter()
            .any(|e| e["stage"] == "person_profile")
            .then_some(())
    });
    is_problem(
        &c.put("/api/profile", &json!({ "profile": kagiso() })),
        409,
        STILL_READING,
    );
    restart(&mut env, &mut c, "SELECT 1");
    let me = settle(&mut c);
    assert_eq!(me["user"]["onboarding"], "review", "{me}");
    assert_eq!(me["last_run"]["status"], "done");
    assert_eq!(me["profile"]["goals"], KAGISO);
    let feed = messages(&me["last_run"]);
    for step in [
        "Reading what you wrote",
        "Reading clinicqueue.example",
        "Drafting your profile for you to check",
        "Your profile is ready",
    ] {
        assert!(feed.iter().any(|m| m == step), "{step} in {feed:?}");
    }
    assert!(me["profile"]["research"]["researched_at"].as_i64().unwrap() > 0);
}
