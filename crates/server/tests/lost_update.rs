//! Does an edit made while an intelligence refresh runs survive it?

mod common;

use common::{Env, ready_account, settle, wait_for};
use serde_json::json;

#[test]
fn an_edit_made_during_a_refresh_survives_it() {
    let env = Env::start(&[]);
    let mut c = env.client();
    ready_account(&mut c, "Acme Cleaning", "owner@acme.example");

    // Hold the refresh at its first model call, after it has read the account.
    env.mock_post(
        "/_fail",
        &json!({ "prefix": "/v1/chat", "status": 200, "times": 1, "delay": 2.0 }),
    );
    env.mock_post(
        "/_fail",
        &json!({ "prefix": "/chat", "status": 200, "times": 1, "delay": 2.0 }),
    );
    let r = c.post("/api/intel/refresh", &json!({}));
    assert_eq!(r.status, 202, "{}", r.text());
    wait_for(20, || {
        let me = c.get("/api/me").json();
        (me["run"]["status"] == "running").then_some(())
    });
    std::thread::sleep(std::time::Duration::from_millis(400));
    let r = c.put(
        "/api/profile",
        &json!({ "profile": { "goals": "Win two hospital contracts" } }),
    );
    assert_eq!(r.status, 200, "{}", r.text());
    let r = c.put("/api/account", &json!({ "business_name": "Acme Hygiene" }));
    assert_eq!(r.status, 200, "{}", r.text());
    let mid = c.get("/api/me").json();
    println!(
        "while it runs: goals={} organization={} name={} run={}",
        mid["profile"]["goals"],
        mid["profile"]["organization"],
        mid["user"]["business_name"],
        mid["run"]["kind"]
    );
    let me = settle(&mut c);
    println!(
        "after it:      goals={} organization={} name={}",
        me["profile"]["goals"], me["profile"]["organization"], me["user"]["business_name"]
    );
    assert_eq!(me["profile"]["goals"], "Win two hospital contracts");
    assert_eq!(me["profile"]["organization"], "Acme Hygiene");
}
