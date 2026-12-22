//! What a business gets, pinned byte for byte: every request the engine sends for it, and
//! everything it returns, against the mock upstream server. Individuals share this pipeline, so
//! this file is what proves they changed nothing.
//!
//! `GOLDEN=record cargo test -p engine --test golden_business` rewrites the golden file. Do that
//! only for a change that is meant to alter what businesses get, and read the diff.

use std::sync::Mutex;
use std::sync::atomic::AtomicBool;

mod common;

use common::Mock;
use engine::{BusinessInput, Ctx, DiscoverInput};
use model::{KnownOpportunity, Profile, Progress, Steering};
use serde_json::{Value, json};

const GOLDEN: &str = concat!(env!("CARGO_MANIFEST_DIR"), "/tests/golden/business.json");

fn steelmaker() -> Profile {
    Profile {
        headline: "Family-run steel fabrication company with 45 staff".into(),
        industry: "Steel fabrication".into(),
        stage: "established".into(),
        organization: "Khumalo Precision".into(),
        website: "https://www.khumaloprecision.example".into(),
        location: "Durban, South Africa".into(),
        reach: "national".into(),
        seeking: vec!["sales".into(), "funding".into(), "partners".into()],
        interests: vec!["mining".into(), "ports".into()],
        skills: vec!["steel fabrication".into(), "CNC machining".into()],
        goals: "Two maintenance contracts at the port".into(),
        avoid: "Once-off residential jobs".into(),
        ..Default::default()
    }
}

fn wellness_startup() -> Profile {
    Profile {
        headline: "Mobile massage for homes and offices".into(),
        industry: "Wellness services".into(),
        stage: "startup".into(),
        organization: "Calm Hands".into(),
        location: "Cape Town, South Africa".into(),
        reach: "international".into(),
        languages: vec!["English".into(), "Afrikaans".into()],
        ..Default::default()
    }
}

/// Everything one call sent and returned, in an order that doesn't depend on timing.
fn capture(mock: &Mock, run: impl FnOnce(&Ctx) -> Value) -> Value {
    mock.reset();
    let client = mock.client(3);
    let feed: Mutex<Vec<String>> = Mutex::new(Vec::new());
    let cancel = AtomicBool::new(false);
    let progress = |p: Progress| {
        feed.lock()
            .unwrap()
            .push(format!("{}: {}", p.stage, p.message))
    };
    let out = run(&Ctx {
        ai: &client,
        progress: &progress,
        today: "2026-11-26".into(),
        localization: Some("102.65.1.2".into()),
        cancel: &cancel,
    });
    let mut requests: Vec<String> = mock
        .log()
        .iter()
        .map(|e| {
            format!(
                "{} {} {}",
                e["path"].as_str().unwrap_or(""),
                e["stage"].as_str().unwrap_or(""),
                e["body"].as_str().unwrap_or("")
            )
        })
        .collect();
    requests.sort();
    let mut feed = feed.into_inner().unwrap();
    feed.sort();
    json!({ "requests": requests, "feed": feed, "result": out })
}

fn everything() -> Value {
    let mock = Mock::start();
    let discover = |profile: Profile, second_wave: bool| {
        capture(&mock, |ctx| {
            let mut input = DiscoverInput {
                profile,
                steering: Steering {
                    notes: vec!["more maintenance contracts".into()],
                    liked: vec!["Port maintenance tender".into()],
                    disliked: vec!["Residential fencing".into()],
                },
                known: vec![KnownOpportunity {
                    key: "old.example/stale".into(),
                    title: "Old tender".into(),
                    category: "sales".into(),
                    status: "active".into(),
                    ..Default::default()
                }],
                ..Default::default()
            };
            if second_wave {
                input.limits.max_queries = 1;
                input.limits.results_per_query = 2;
            }
            let mut out = engine::discover(ctx, &input).expect("discovery works against the mock");
            out.stats.elapsed_ms = 0;
            json!({ "opportunities": out.opportunities, "stale": out.stale, "stats": out.stats })
        })
    };
    json!({
        "discover": discover(steelmaker(), false),
        "discover_startup": discover(wellness_startup(), false),
        "discover_thin": discover(steelmaker(), true),
        "research": capture(&mock, |ctx| {
            let input = BusinessInput {
                business_name: "Acme Cleaning".into(),
                website: "www.acmeclean.example".into(),
                hints: "Cape Town".into(),
            };
            let (mut profile, mut intel) = engine::research_business(ctx, &input).expect("research works");
            intel.updated_at = 0;
            if let Some(r) = profile.research.as_mut() {
                r.researched_at = 0;
            }
            json!({ "profile": profile, "intel": intel })
        }),
        "theme": capture(&mock, |ctx| json!(engine::theme_hint(ctx, &steelmaker()))),
        "theme_fallback": json!(engine::fallback_theme(&Profile::default())),
    })
}

#[test]
fn a_business_gets_exactly_what_it_got_before() {
    let now = everything();
    if std::env::var("GOLDEN").as_deref() == Ok("record") {
        std::fs::create_dir_all(concat!(env!("CARGO_MANIFEST_DIR"), "/tests/golden")).unwrap();
        std::fs::write(GOLDEN, serde_json::to_string_pretty(&now).unwrap()).unwrap();
        return;
    }
    let text = std::fs::read_to_string(GOLDEN).expect("record the golden file first");
    let golden: Value = serde_json::from_str(&text).unwrap();
    for (part, want) in golden.as_object().unwrap() {
        for key in ["requests", "feed", "result"] {
            assert_eq!(
                now[part][key], want[key],
                "{part}: {key} changed for businesses"
            );
        }
        assert_eq!(&now[part], want, "{part} changed for businesses");
    }
}
