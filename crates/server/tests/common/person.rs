//! A person's account, for the tests that need one: signing up, confirming the profile, and looking
//! into or upsetting what happens behind it.

use serde_json::{Value, json};

use super::{Client, Env, Res, settle, wait_for};

pub const PASSWORD: &str = "correct horse battery";
pub const KAGISO: &str = "A booking app for clinics, nights and weekends. clinicqueue.example";

pub fn join(c: &mut Client, first_name: &str, email: &str, about: &str) -> Value {
    let r = c.post(
        "/api/auth/signup",
        &json!({ "kind": "individual", "first_name": first_name, "about": about, "email": email, "password": PASSWORD }),
    );
    assert_eq!(r.status, 201, "{}", r.text());
    r.json()
}

/// What Kagiso confirms on the form.
pub fn kagiso() -> Value {
    json!({
        "headline": "Engineer building a booking app for clinics", "stage": "idea",
        "organization": "Clinic Queue", "website": "https://clinicqueue.example",
        "industry": "Clinic software", "location": "Randburg, South Africa",
        "reach": "international", "seeking": ["backing", "programmes", "tools"],
        "interests": ["healthcare"], "skills": ["Java"], "registered": false,
    })
}

/// Save some fields of the profile; the answer.
pub fn save(c: &mut Client, fields: Value) -> Value {
    let r = c.put("/api/profile", &json!({ "profile": fields }));
    assert_eq!(r.status, 200, "{}", r.text());
    r.json()
}

/// Someone who signed up and confirmed this profile, with their first search finished.
pub fn ready(env: &Env, email: &str, profile: Value) -> Client {
    let mut c = env.client();
    join(&mut c, "Kagiso", email, KAGISO);
    assert_eq!(settle(&mut c)["user"]["onboarding"], "review");
    save(&mut c, profile);
    settle(&mut c);
    c
}

pub fn me(c: &mut Client) -> Value {
    c.get("/api/me").json()
}

/// Search again by hand and wait for it; the finished run.
pub fn search(c: &mut Client) -> Value {
    let r = c.post("/api/runs", &json!({}));
    assert_eq!(r.status, 202, "{}", r.text());
    settle(c)["last_run"].clone()
}

pub fn is_problem(r: &Res, status: u16, message: &str) {
    let error = r.json()["error"].clone();
    assert_eq!((r.status, &error["message"]), (status, &json!(message)));
}

/// One value from the server's database.
pub fn get<T: rusqlite::types::FromSql>(env: &Env, sql: &str) -> T {
    env.db()
        .query_row(sql, [], |r| r.get(0))
        .unwrap_or_else(|e| panic!("{sql}: {e}"))
}

pub fn set(env: &Env, sql: &str) {
    env.db()
        .execute_batch(sql)
        .unwrap_or_else(|e| panic!("{sql}: {e}"));
}

/// The next model call of this stage takes `secs` longer.
pub fn hold(env: &Env, stage: &str, secs: f64) {
    env.mock_post(
        "/_fail",
        &json!({ "prefix": "/v1/", "stage": stage, "status": 200, "times": 1, "delay": secs }),
    );
}

/// Every model call of this stage fails from now on, until the mock is reset.
pub fn break_stage(env: &Env, stage: &str, status: u16) {
    env.mock_post(
        "/_fail",
        &json!({ "prefix": "/v1/", "stage": stage, "status": status, "times": 1000 }),
    );
}

pub fn wait_running(c: &mut Client, kind: &str) {
    wait_for(20, || {
        let run = me(c)["run"].clone();
        (run["kind"] == kind && run["status"] == "running").then_some(())
    });
}
