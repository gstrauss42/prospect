//! The three emails a business gets, pinned byte for byte. People get their own templates, so this
//! is what proves a business's stayed as they were.
//!
//! `GOLDEN=record cargo test -p mailer --test golden_emails` rewrites the golden file. Do that only
//! for a change that is meant to alter these emails, and read the diff.

use mailer::{Config, Email};
use model::Opportunity;

const GOLDEN: &str = concat!(
    env!("CARGO_MANIFEST_DIR"),
    "/tests/golden/business_emails.txt"
);

fn finds(n: usize) -> Vec<Opportunity> {
    let areas = [
        "sales",
        "partners",
        "funding",
        "regulation",
        "market",
        "events",
        "talent",
    ];
    (0..n)
        .map(|i| Opportunity {
            url: format!("https://source{i}.example/notice?ref={i}&lang=en"),
            title: format!("Notice {i}: <maintenance> & repairs"),
            organization: if i % 2 == 0 {
                "Harbour Authority".into()
            } else {
                String::new()
            },
            category: areas[i % areas.len()].into(),
            why: format!("It matches what you do, reason {i}."),
            deadline: (i % 3 != 0).then(|| format!("2027-02-{:02}", i + 1)),
            value: if i % 2 == 1 {
                "R250 000".into()
            } else {
                String::new()
            },
            score: 60 + i as u8,
            source: if i == 1 {
                "slack".into()
            } else {
                String::new()
            },
            ..Default::default()
        })
        .collect()
}

fn everything() -> String {
    let cfg = Config {
        api_key: None,
        domain: String::new(),
        sender: String::new(),
        base_urls: Vec::new(),
        outbox_dir: std::env::temp_dir(),
        public_url: "https://prospect.example".into(),
        app_name: "Prospect".into(),
        digests: true,
    };
    let to = "thandi@acmeclean.example";
    let mut all: Vec<(String, Email)> = Vec::new();
    for name in ["Acme <Cleaning> & Sons", ""] {
        all.push((format!("welcome {name:?}"), mailer::welcome(&cfg, name, to)));
        let link = "https://prospect.example/reset?token=abc&x=1";
        all.push((
            format!("reset {name:?}"),
            mailer::password_reset(&cfg, name, to, link),
        ));
        for n in [0, 1, 2, 7, 25] {
            let mail = mailer::digest(&cfg, name, to, &finds(n), n + 3, "Cleaning", "#0c5d56");
            all.push((format!("digest {name:?} {n}"), mail));
        }
    }
    all.push((
        "digest plain".into(),
        mailer::digest(&cfg, "Acme", to, &[], 0, "", "not a colour"),
    ));
    all.iter()
        .map(|(what, m)| {
            format!(
                "######## {what}\nto: {}\ntag: {}\nsubject: {}\n\n{}\n\n{}\n\n",
                m.to, m.tag, m.subject, m.text, m.html
            )
        })
        .collect()
}

#[test]
fn a_business_gets_exactly_the_emails_it_got_before() {
    let now = everything();
    if std::env::var("GOLDEN").as_deref() == Ok("record") {
        std::fs::create_dir_all(concat!(env!("CARGO_MANIFEST_DIR"), "/tests/golden")).unwrap();
        std::fs::write(GOLDEN, now).unwrap();
        return;
    }
    let want = std::fs::read_to_string(GOLDEN).expect("record the golden file first");
    for (a, b) in now.lines().zip(want.lines()) {
        assert_eq!(a, b, "an email changed for businesses");
    }
    assert_eq!(now.len(), want.len());
}
