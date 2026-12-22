//! A deleted account's words are gone from every database file on disk, the write-ahead log
//! included, while the server keeps running.

mod common;

use std::time::Duration;

use common::{Env, settle, signup};
use serde_json::json;

#[test]
fn nothing_of_a_deleted_account_stays_on_disk() {
    let env = Env::start(&[("DEEPSEEK_API_KEY", "")]);
    let mut c = env.client();
    signup(&mut c, "Acme", "gone@acme.example");
    settle(&mut c);
    let words = "zebra lantern pilot for my neighbours";
    let saved = c.put(
        "/api/profile",
        &json!({ "profile": { "goals": words, "location": "Cape Town, South Africa" } }),
    );
    assert_eq!(saved.status, 200, "{}", saved.text());
    settle(&mut c);

    let copies = || -> usize {
        let files = std::fs::read_dir(env.dir.join("data")).unwrap().flatten();
        files
            .filter(|f| f.file_name().to_string_lossy().starts_with("prospect.db"))
            .map(|f| {
                let bytes = std::fs::read(f.path()).unwrap_or_default();
                String::from_utf8_lossy(&bytes).matches(words).count()
            })
            .sum()
    };
    assert!(copies() > 0, "the test can see stored words");
    let gone = c.delete(
        "/api/account",
        &json!({ "password": "correct horse battery" }),
    );
    assert!(gone.status < 300, "{}", gone.text());
    // Something reading at that moment can hold the log back for an instant.
    for _ in 0..20 {
        if copies() == 0 {
            break;
        }
        std::thread::sleep(Duration::from_millis(100));
    }
    assert_eq!(copies(), 0, "copies left on disk");
}
