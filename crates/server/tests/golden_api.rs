//! Every answer a business's page reads, from sign-up to a first set of results, pinned key for
//! key and word for word (times, dates and ids are blanked). People share these endpoints, so this
//! is what proves a business's answers stayed as they were.
//!
//! `GOLDEN=record cargo test -p server --test golden_api` rewrites the golden file. Do that only
//! for a change that is meant to alter what businesses get, and read the diff.

mod common;

use common::{Client, Env, settle, signup};
use serde_json::{Map, Value, json};

const GOLDEN: &str = concat!(
    env!("CARGO_MANIFEST_DIR"),
    "/tests/golden/business_api.json"
);

/// Blanks what differs between two runs of the same story, or from one day to the next. What was
/// found and each line of the feed come from the engine, which has its own golden file: here only
/// their keys count.
fn blank(key: &str, v: &Value) -> Value {
    let varies = key.ends_with("_at")
        || matches!(key, "id" | "last_refresh" | "next_refresh")
        || matches!(key, "new" | "refreshed" | "expired" | "total" | "active");
    match v {
        Value::Number(_) if varies => json!("(varies)"),
        Value::Array(list)
            if matches!(
                key,
                "log" | "items" | "sources" | "competitors" | "trends" | "news" | "regulation"
            ) =>
        {
            let keys = |x: &Value| x.as_object().map(|o| o.keys().cloned().collect::<Vec<_>>());
            json!(list.first().and_then(keys))
        }
        Value::Array(list) => list.iter().map(|x| blank("", x)).collect(),
        Value::Object(map) => {
            Value::Object(map.iter().map(|(k, x)| (k.clone(), blank(k, x))).collect())
        }
        Value::String(s) if key == "message" => {
            let some = |w: &str| {
                if w.bytes().all(|b| b.is_ascii_digit()) {
                    "(some)"
                } else {
                    w
                }
                .to_string()
            };
            json!(s.split(' ').map(some).collect::<Vec<_>>().join(" "))
        }
        Value::String(s) => json!(undated(s)),
        _ => v.clone(),
    }
}

/// "2027-01-04", "31 Jan 2027" and "31 January 2027" → "(date)"; years in titles → "(year)".
fn undated(s: &str) -> String {
    let word = |w: &str| w.trim_matches(|c: char| !c.is_alphanumeric()).to_string();
    let number = |w: &str| !w.is_empty() && w.bytes().all(|b| b.is_ascii_digit());
    let year = |w: &str| w.len() == 4 && w.starts_with("20") && number(w);
    let month = |w: &str| {
        let short = w.get(..3).unwrap_or("");
        "JanFebMarAprMayJunJulAugSepOctNovDec".contains(short) && short.len() == 3
    };
    let words: Vec<&str> = s.split(' ').collect();
    let mut out: Vec<String> = Vec::new();
    let mut i = 0;
    while i < words.len() {
        let w = word(words[i]);
        let next = |n: usize| words.get(i + n).map(|w| word(w)).unwrap_or_default();
        if number(&w) && w.len() < 3 && month(&next(1)) && year(&next(2)) {
            out.push(words[i + 2].replace(&next(2), "(date)"));
            i += 3;
            continue;
        }
        out.push(match model::date::ymd_prefix(&w) {
            Some(d) => words[i].replace(&d, "(date)"),
            None if year(&w) => words[i].replace(&w, "(year)"),
            None => words[i].to_string(),
        });
        i += 1;
    }
    out.join(" ")
}

fn everything() -> Value {
    let env = Env::start(&[("EMAIL_DIGESTS", "on")]);
    let mut c = env.client();
    let mut out = Map::new();
    let mut keep = |what: &str, v: Value| {
        out.insert(what.to_string(), blank("", &v));
    };
    let mut meta = c.get("/api/meta").json();
    for new in ["individual", "email_digests"] {
        meta.as_object_mut().unwrap().remove(new);
    }
    keep("meta", meta);

    let post = |c: &mut Client, path: &str, body: Value| {
        let r = c.post(path, &body);
        json!({ "status": r.status, "body": r.json() })
    };
    let good = json!({ "business_name": "Acme", "website": "acme.example", "email": "g@acme.example", "password": "correct horse battery" });
    for (what, key, value) in [
        ("no name", "business_name", json!("  ")),
        ("name not text", "business_name", json!(7)),
        ("bad website", "website", json!("not a site")),
        ("no website", "website", json!("")),
        ("bad email", "email", json!("nope")),
        ("short password", "password", json!("short")),
    ] {
        let mut body = good.clone();
        body[key] = value;
        body["email"] = if key == "email" {
            body["email"].clone()
        } else {
            json!(format!("{}@acme.example", what.replace(' ', "")))
        };
        keep(
            &format!("signup, {what}"),
            post(&mut env.client(), "/api/auth/signup", body),
        );
    }

    keep(
        "signup",
        signup(&mut c, "Acme Cleaning", "golden@acme.example"),
    );
    keep("signup, taken", {
        let mut body = good.clone();
        body["email"] = json!("golden@acme.example");
        post(&mut env.client(), "/api/auth/signup", body)
    });
    let me = settle(&mut c);
    keep("me, review", me.clone());
    let mut profile = me["profile"].clone();
    keep("profile, no headline", {
        let mut p = profile.clone();
        p["headline"] = json!("");
        let r = c.put("/api/profile", &json!({ "profile": p }));
        json!({ "status": r.status, "body": r.json() })
    });
    profile["headline"] = json!("Commercial cleaning for offices and clinics");
    profile["seeking"] = json!(["sales", "partners"]);
    // Who an account is for is decided at sign-up. Nothing sent later can change it.
    profile["kind"] = json!("individual");
    let saved = c.put("/api/profile", &json!({ "profile": profile })).json();
    keep(
        "profile, saved",
        json!({ "profile": saved["profile"], "user": saved["user"] }),
    );
    keep("me, ready", settle(&mut c));
    keep("opportunities", c.get("/api/opportunities").json());
    keep("saved", c.get("/api/opportunities?view=saved").json());
    keep("steering", c.get("/api/steering").json());
    keep(
        "set up twice",
        post(&mut c, "/api/onboarding/research", json!({})),
    );
    let account = json!({ "business_name": "Acme Cleaners", "website": "acme.example" });
    keep("account", c.put("/api/account", &account).json());
    let settings = json!({ "frequency": "monthly", "email_digest": false });
    keep("settings", c.put("/api/settings", &settings).json());
    let mut mail: Vec<String> = env
        .outbox()
        .iter()
        .filter_map(|m| {
            m.lines()
                .find(|l| l.starts_with("Subject:"))
                .map(str::to_string)
        })
        .collect();
    mail.sort();
    keep("emails", json!(mail));
    Value::Object(out)
}

#[test]
fn a_business_gets_exactly_the_answers_it_got_before() {
    let now = everything();
    if std::env::var("GOLDEN").as_deref() == Ok("record") {
        std::fs::create_dir_all(concat!(env!("CARGO_MANIFEST_DIR"), "/tests/golden")).unwrap();
        std::fs::write(GOLDEN, serde_json::to_string_pretty(&now).unwrap()).unwrap();
        return;
    }
    let text = std::fs::read_to_string(GOLDEN).expect("record the golden file first");
    let golden: Value = serde_json::from_str(&text).unwrap();
    for (what, want) in golden.as_object().unwrap() {
        assert_eq!(&now[what], want, "{what} changed for businesses");
    }
}
