//! A person's draft, discovery and guide, checked for what leaves the building.

use std::sync::Mutex;
use std::sync::atomic::AtomicBool;

mod common;

use common::Mock;
use engine::{Ctx, DiscoverInput, DiscoverOutput, Guard, GuideInput, PersonInput};
use model::{Audience, Facts, KnownOpportunity, Profile, Steering};
use serde_json::Value;

fn founder(ticks: Option<&[&str]>) -> Profile {
    Profile {
        kind: Audience::Individual,
        headline: "Naledi Khoza, building KasiRoute, trip planning for taxi commuters".into(),
        stage: "building".into(),
        organization: "KasiRoute".into(),
        website: "https://kasiroute.example".into(),
        links: vec!["https://github.com/naledik".into()],
        industry: "Transport technology".into(),
        location: "12 Vilakazi Street, Soweto 1804, South Africa".into(),
        reach: "national".into(),
        seeking: vec!["backing".into(), "programmes".into()],
        registered: Some(false),
        skills: vec!["Python".into(), "route mapping".into()],
        goals: "First pilot with a taxi association. Reach me on 082 123 4567 or \
                n.khoza88@mail.example. ID 9202204720082."
            .into(),
        facts: ticks.map(Facts::new),
        ..Default::default()
    }
    .sanitized()
}

struct Seen {
    /// (path, stage, body) of every request.
    requests: Vec<(String, String, String)>,
    feed: Vec<String>,
    out: DiscoverOutput,
}

impl Seen {
    fn of(&self, stage: &str) -> Vec<&str> {
        let mut v: Vec<&str> = self
            .requests
            .iter()
            .filter(|r| r.1 == stage)
            .map(|r| r.2.as_str())
            .collect();
        v.sort();
        v
    }

    fn queries(&self) -> Vec<String> {
        self.requests
            .iter()
            .filter(|r| r.0.ends_with("/search"))
            .map(|r| {
                let v: Value = serde_json::from_str(&r.2).unwrap();
                v["query"].as_str().unwrap().to_string()
            })
            .collect()
    }
}

/// `again`: a later, thin run, with group finds already on their page, liked and dismissed.
fn run(mock: &Mock, ticks: Option<&[&str]>, again: bool) -> Seen {
    run_with(mock, ticks, again, None)
}

/// `ordinary`: the key of a find already on their page from an ordinary search.
fn run_with(mock: &Mock, ticks: Option<&[&str]>, again: bool, ordinary: Option<String>) -> Seen {
    mock.reset();
    let client = mock.client(3);
    let cancel = AtomicBool::new(false);
    let feed: Mutex<Vec<String>> = Mutex::new(Vec::new());
    let progress = |p: model::Progress| feed.lock().unwrap().push(p.message);
    let (profile, guard) =
        engine::private_copy(&founder(ticks), "Naledi", "n.khoza88@mail.example");
    let ctx = Ctx {
        ai: &client,
        progress: &progress,
        today: "2026-12-22".into(),
        localization: None,
        cancel: &cancel,
    };
    assert!(!engine::theme_hint(&ctx, &profile).label.is_empty());
    let mut input = DiscoverInput {
        profile,
        guard,
        steering: Steering {
            notes: vec!["More like what Naledi asked KasiRoute for: pilots".into()],
            ..Default::default()
        },
        ..Default::default()
    };
    if again {
        input.limits.max_queries = 3;
        input.limits.results_per_query = 2;
        for (title, status, private) in [
            ("Open pilot challenge", "active", false),
            ("Womandla founders fund", "active", true),
            ("Youth ventures prize", "saved", true),
            ("Township traders grant", "dismissed", true),
        ] {
            input.known.push(KnownOpportunity {
                key: format!("{}.example/a", title.replace(' ', "-").to_lowercase()),
                title: title.into(),
                category: "backing".into(),
                status: status.into(),
                deadline: None,
            });
            if private {
                let k = input.known.last().unwrap();
                input.hidden.push((k.key.clone(), k.title.clone()));
            }
        }
        input.steering.liked = vec![
            "Open pilot challenge".into(),
            "Youth ventures prize".into(),
            "Vukani youth league".into(), // expired since, so not in `known`
        ];
        input
            .hidden
            .push(("vukani.example/a".into(), "Vukani youth league".into()));
        input.steering.disliked = vec!["Township traders grant".into()];
    }
    if let Some(key) = ordinary {
        input.known.push(KnownOpportunity {
            key,
            title: "On their page already".into(),
            category: "backing".into(),
            status: "active".into(),
            deadline: None,
        });
    }
    let out = engine::discover(&ctx, &input).unwrap();
    Seen {
        requests: requests(mock),
        feed: feed.into_inner().unwrap(),
        out,
    }
}

/// What a draft or a guide sent and showed.
fn seen(mock: &Mock, work: impl FnOnce(&Ctx)) -> Seen {
    mock.reset();
    let feed: Mutex<Vec<String>> = Mutex::new(Vec::new());
    work(&Ctx {
        ai: &mock.client(3),
        progress: &|p| feed.lock().unwrap().push(p.message),
        today: "2026-12-22".into(),
        // Not something a person's run is ever given; the guide wouldn't pass it on either.
        localization: Some("102.65.1.2".into()),
        cancel: &AtomicBool::new(false),
    });
    Seen {
        requests: requests(mock),
        feed: feed.into_inner().unwrap(),
        out: DiscoverOutput::default(),
    }
}

/// Every request since the last reset.
fn requests(mock: &Mock) -> Vec<(String, String, String)> {
    mock.log()
        .iter()
        .map(|e| {
            let s = |k: &str| e[k].as_str().unwrap_or("").to_string();
            (s("path"), s("stage"), s("body"))
        })
        .collect()
}

#[test]
fn nothing_about_the_person_leaves() {
    let mock = Mock::start();
    let ticks: &[&str] = &[
        "youth",
        "woman",
        "equity",
        "disability",
        "township_or_rural",
    ];
    let plain = run(&mock, None, false);
    let ticked = run(&mock, Some(ticks), false);

    // Nothing that names them, their project, their pages, their street or their numbers.
    let secrets = [
        "naledi",
        "khoza",
        "kasiroute",
        "naledik",
        "082 123 4567",
        "9202204720082",
        "vilakazi",
        "1804",
        "mail.example",
        "localization\":\"",
    ];
    for (path, stage, body) in plain.requests.iter().chain(&ticked.requests) {
        let low = body.to_lowercase();
        for s in secrets {
            assert!(!low.contains(s), "{s} left in {path} {stage}: {body}");
        }
    }

    // Ticks never change a request made with their words in it, never add a search, never show.
    assert_eq!(plain.of("plan"), ticked.of("plan"));
    assert_eq!(plain.of("theme"), ticked.of("theme"));
    let (a, b) = (plain.queries(), ticked.queries());
    let extra: Vec<&String> = b.iter().filter(|q| !a.contains(q)).collect();
    println!("searches that only ran with ticks: {extra:?}");
    assert_eq!((a.len(), b.len(), extra.len()), (14, 14, 2));
    for q in &b {
        let q = q.to_lowercase();
        assert!(
            !["disab", "black", "b-bbee"].iter().any(|w| q.contains(w)),
            "{q}"
        );
    }
    for line in plain.feed.iter().chain(&ticked.feed) {
        let l = line.to_lowercase();
        assert!(
            !["women", "youth", "disab", "township"]
                .iter()
                .any(|w| l.contains(w)),
            "{line}"
        );
    }
    // People have finds; "opportunities" is the business page's word.
    for run in [&plain, &ticked] {
        let ours = |start: &str, end: &str| {
            let mut lines = run.feed.iter();
            lines.any(|l| l.starts_with(start) && l.ends_with(end))
        };
        assert!(ours("Picked ", " finds worth your time"), "{:?}", run.feed);
        assert!(ours("", " finds ready"), "{:?}", run.feed);
    }

    // What only the group searches found is read apart, without anything they wrote.
    let own_words = [
        "taxi",
        "route mapping",
        "Python",
        "Transport technology",
        "pilots",
    ];
    let reviews = ticked.of("evaluate");
    let (quiet, theirs): (Vec<&str>, Vec<&str>) = reviews
        .iter()
        .partition(|b| !own_words.iter().any(|w| b.contains(w)));
    assert_eq!(
        (plain.of("evaluate").len(), quiet.len(), theirs.len()),
        (1, 1, 1)
    );
    for page in plain.of("verify").into_iter().chain(ticked.of("verify")) {
        // The stage comes from a list of ours, so it says nothing in their words.
        let who =
            "It's for: Soweto, South Africa; building a startup, with a product or first users";
        assert!(page.contains(who), "{page}");
        assert!(
            !page.contains("trip planning"),
            "a page check needs only the place and how far along they are"
        );
    }
    println!(
        "{} finds without ticks, {} with",
        plain.out.opportunities.len(),
        ticked.out.opportunities.len()
    );

    // A find that only a group's search turned up belongs to that group, though its page is open to
    // all, and has no reason to show.
    let mine = Facts::new(ticks);
    let via = |s: &Seen| -> Vec<(String, bool)> {
        let finds = s.out.opportunities.iter().filter(|o| o.for_group());
        let finds: Vec<_> = finds.collect();
        assert!(finds.iter().all(|o| o.fits(Some(&mine)) && !o.fits(None)));
        let finds = finds.into_iter();
        finds
            .map(|o| (o.key().unwrap(), o.why.is_empty()))
            .collect()
    };
    assert!(via(&plain).is_empty());
    let found = via(&ticked);
    assert!(!found.is_empty() && found.iter().all(|(_, quiet)| *quiet));
    // One they already had from an ordinary search stays an ordinary find, when its page is open to
    // all.
    let open = |o: &&model::Opportunity| o.title.starts_with("Open to everyone");
    let had = ticked.out.opportunities.iter().find(open);
    let had = had.and_then(model::Opportunity::key).expect("found");
    let kept = run_with(&mock, Some(ticks), false, Some(had.clone()));
    assert!(via(&kept).iter().all(|(key, _)| *key != had));
    let same = |o: &&model::Opportunity| o.key().as_ref() == Some(&had);
    let again = kept
        .out
        .opportunities
        .iter()
        .find(same)
        .expect("still found");
    assert!(!again.why.is_empty());

    // A later run knows more: what is on their page, what they liked, what was searched already.
    let later = run(&mock, Some(ticks), true);
    assert_eq!(later.of("plan_more").len(), 1, "a thin run looks wider");
    let general = ["plan", "plan_more", "evaluate", "theme"];
    for body in general.iter().flat_map(|stage| later.of(stage)) {
        if !own_words.iter().any(|w| body.contains(w)) {
            continue; // the group results, reviewed without their words
        }
        let low = body.to_lowercase();
        // The rules and the list of groups are the same for everyone and name every group.
        let theirs = low.replace(&rules(&low), "");
        for w in [
            "womandla",
            "youth ventures",
            "vukani",
            "township traders",
            "women founders",
            "youth enterprise",
            "rural entrepreneurs",
        ] {
            assert!(!theirs.contains(w), "{w} left in: {theirs}");
        }
    }
    assert!(
        later
            .of("evaluate")
            .iter()
            .any(|b| b.contains("Open pilot challenge"))
    );

    // The draft: their words may name what they're building, and their links have to be opened to
    // be read. Nothing else may say who they are, and nobody is looked up.
    let words = "I'm Naledi Khoza, building KasiRoute, trip planning for taxi commuters. \
                 kasiroute.example https://github.com/naledik naledikhoza.example/about \
                 Reach me on 082 123 4567 or n.khoza88@mail.example. ID 9202204720082.";
    let drafted = seen(&mock, |ctx| {
        let input = PersonInput {
            profile: Profile {
                kind: Audience::Individual,
                goals: words.into(),
                links: engine::links_in(words, 5),
                ..Default::default()
            },
            guard: Guard::for_draft("Naledi", "n.khoza88@mail.example"),
        };
        let p = engine::draft_person(ctx, &input).unwrap();
        assert_eq!(p.goals, words);
        let read = p.research.unwrap().sources;
        assert_eq!(
            read.len(),
            6,
            "their links, and more of the first site: {read:?}"
        );
    });
    assert!(drafted.queries().is_empty());
    let request = drafted.of("person_profile");
    assert_eq!(request.len(), 1);
    // "Route", after her handle, could be a surname, so it went too.
    assert!(request[0].contains("KasiRoute") && request[0].contains("planners in Python"));
    let low = request[0].to_lowercase();
    for s in secrets.iter().filter(|s| **s != "kasiroute") {
        assert!(!low.contains(s), "{s} left in the draft: {}", request[0]);
    }

    // The guide: the same as a discovery.
    let built = |ticks: Option<&[&str]>| {
        seen(&mock, |ctx| {
            let (profile, guard) =
                engine::private_copy(&founder(ticks), "Naledi", "n.khoza88@mail.example");
            let guide = engine::build_guide(ctx, &GuideInput { profile, guard }).unwrap();
            assert!(!guide.is_empty());
        })
    };
    let (plain, ticked) = (built(None), built(Some(ticks)));
    for (path, stage, body) in plain.requests.iter().chain(&ticked.requests) {
        let low = body.to_lowercase();
        for s in secrets.iter().chain(&["102.65"]) {
            assert!(!low.contains(s), "{s} left in {path} {stage}: {body}");
        }
    }
    assert_eq!(plain.of("guide_plan"), ticked.of("guide_plan"));
    let (a, b) = (plain.queries(), ticked.queries());
    let extra: Vec<&String> = b.iter().filter(|q| !a.contains(q)).collect();
    assert_eq!((a.len(), b.len(), extra.len()), (10, 10, 2), "{extra:?}");
    for line in plain.feed.iter().chain(&ticked.feed) {
        let l = line.to_lowercase();
        let group = ["women", "youth", "disab", "township", "black"];
        assert!(!group.iter().any(|w| l.contains(w)), "{line}");
    }
    let (quiet, theirs): (Vec<&str>, Vec<&str>) = ticked
        .of("guide")
        .into_iter()
        .partition(|b| !own_words.iter().any(|w| b.contains(w)));
    assert_eq!(
        (plain.of("guide").len(), quiet.len(), theirs.len()),
        (1, 1, 1)
    );
    for q in &extra {
        let title = q.split(' ').next().unwrap().to_lowercase();
        let beside = theirs[0]
            .to_lowercase()
            .replace(&rules(&theirs[0].to_lowercase()), "");
        assert!(!beside.contains(&title), "{title} is beside their words");
    }
}

/// The system message of a chat request, as it appears in the body.
fn rules(body: &str) -> String {
    let v: Value = serde_json::from_str(body).unwrap();
    let text = v["messages"][0]["content"]
        .as_str()
        .unwrap_or("")
        .to_string();
    let quoted = serde_json::to_string(&text).unwrap();
    quoted.trim_matches('"').to_string()
}
