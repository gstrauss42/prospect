//! Which finds are kept and which pages are opened. That must not depend on race or disability:
//! whoever opens a page can see it was opened.

use std::sync::atomic::AtomicBool;

mod common;

use common::{Mock, fetched_urls};
use engine::{Ctx, DiscoverInput, DiscoverOutput};
use model::{Audience, Facts, Profile};

fn discover(mock: &Mock, skill: &str, ticks: Option<&[&str]>) -> DiscoverOutput {
    mock.reset();
    let cancel = AtomicBool::new(false);
    let ctx = Ctx {
        ai: &mock.client(3),
        progress: &|_| {},
        today: "2026-12-22".into(),
        localization: None,
        cancel: &cancel,
    };
    let profile = Profile {
        kind: Audience::Individual,
        headline: "Building trip planning for taxi commuters".into(),
        stage: "building".into(),
        location: "Soweto, South Africa".into(),
        seeking: vec!["backing".into(), "programmes".into()],
        skills: vec![skill.into()],
        facts: ticks.map(Facts::new),
        ..Default::default()
    };
    let (profile, guard) = engine::private_copy(&profile, "Naledi", "naledi@mail.example");
    let input = DiscoverInput {
        profile,
        guard,
        ..Default::default()
    };
    engine::discover(&ctx, &input).unwrap()
}

#[test]
fn which_pages_are_opened_and_kept() {
    let mock = Mock::start();
    let opened = || fetched_urls(&mock.log());

    // The mock limits its first three picks when it sees "limited finds".
    for ticks in [&["equity"][..], &["disability"], &["equity", "woman"]] {
        let out = discover(&mock, "limited finds", Some(ticks));
        let opened = opened();
        let special = |o: &&model::Opportunity| {
            !o.fits(Some(&Facts::new(&["woman"]))) && !o.only_for.is_empty()
        };
        let limited: Vec<_> = out.opportunities.iter().filter(special).collect();
        assert!(!limited.is_empty(), "{ticks:?}: they are still shown");
        for o in limited {
            assert!(
                !o.verified && !opened.contains(&o.url),
                "{ticks:?}: {}",
                o.url
            );
            assert!(
                o.score > 45,
                "being for a group never costs a find its place"
            );
        }
        assert!(out.opportunities.iter().any(|o| o.verified), "others are");
    }

    // "paid finds": one wants money first, one only a message, and the page of a third asks a fee.
    // What a search itself turns up is dropped in every run, so it is counted apart.
    let usual = discover(&mock, "Python", None).stats.trapped;
    let out = discover(&mock, "paid finds", None);
    assert_eq!(
        out.stats.trapped - usual,
        2,
        "known before a page is opened"
    );
    for title in ["Pay first", "Only a message", "A fee on its page"] {
        assert!(
            out.opportunities.iter().all(|o| o.title != title),
            "{title}"
        );
    }
    assert_eq!(opened().len(), 12, "a person's run reads more pages");
    assert!(
        out.opportunities
            .iter()
            .all(|o| o.verified || o.score <= 45),
        "a page we couldn't check comes last"
    );
}
