//! `/api/me` describes one moment. Read in pieces, a run that finished in between left an account
//! "researching" with no run, and the page, which only asks again while there is one, stayed on
//! the research screen until it was reloaded.

mod common;

use common::{Env, settle, signup};
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, Ordering};

#[test]
fn me_never_says_researching_without_a_run() {
    let env = Env::start(&[("DEEPSEEK_API_KEY", "")]);
    let mut c = env.client();
    signup(&mut c, "Acme", "torn@acme.example");
    let run = settle(&mut c)["last_run"]["id"].as_i64().unwrap();

    // The run starts and finishes over and over, each time in one step, as the server does it.
    let stop = Arc::new(AtomicBool::new(false));
    let db = env.db();
    let writer = std::thread::spawn({
        let stop = Arc::clone(&stop);
        move || {
            while !stop.load(Ordering::Relaxed) {
                for (onboarding, status) in [("researching", "running"), ("review", "failed")] {
                    let tx = db.unchecked_transaction().unwrap();
                    tx.execute("UPDATE users SET onboarding = ?1", [onboarding])
                        .unwrap();
                    tx.execute(
                        "UPDATE runs SET status = ?1, started_at = unixepoch() WHERE id = ?2",
                        (status, run),
                    )
                    .unwrap();
                    tx.commit().unwrap();
                }
            }
        }
    });
    let mut torn = 0;
    for _ in 0..1500 {
        let me = c.get("/api/me").json();
        let researching = me["user"]["onboarding"] == "researching";
        torn += i32::from(researching == me["run"].is_null());
    }
    stop.store(true, Ordering::Relaxed);
    writer.join().unwrap();
    assert_eq!(torn, 0, "{torn} of 1500 answers mixed two moments");
}
