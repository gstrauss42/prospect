//! A person's draft, discovery and guide from start to finish against the mock upstream server.
//! The mock plants what must never get through (see tests/mock/deepseek_mock.py): names, an
//! illness, a town nobody mentioned, scams, and guide items their pages don't bear out.

mod common;

use common::{
    Mock, Run, TODAY, assert_progress_is_a_good_feed, chat_stages, entries, fetched_urls,
    search_queries, with_ctx,
};
use engine::{Ctx, DiscoverInput, DiscoverOutput, Error, Guard, GuideInput, Limits, PersonInput};
use model::{Audience, Facts, Guide, OnlyFor, Profile, Progress, Steering};
use serde_json::Value;
use std::sync::atomic::AtomicBool;

const APP: &str = "A booking app for clinics, nights and weekends. clinicqueue.example";
const TEACHER: &str = "I taught maths for thirty years and I'm retired. Looking for help paying \
                       for my grandson's first year at varsity.";

/// What sign-up stores: their words, and the links in them.
fn signed_up(words: &str) -> Profile {
    Profile {
        kind: Audience::Individual,
        goals: words.into(),
        links: engine::links_in(words, 5),
        ..Default::default()
    }
}

fn kagiso() -> Profile {
    Profile {
        headline: "Engineer building a booking app for clinics".into(),
        stage: "idea".into(),
        organization: "Clinic Queue".into(),
        website: "https://clinicqueue.example".into(),
        industry: "Clinic software".into(),
        location: "Randburg, South Africa".into(),
        reach: "international".into(),
        seeking: ["backing", "programmes", "tools"].map(String::from).into(),
        interests: vec!["healthcare".into()],
        skills: vec!["Java".into()],
        registered: Some(false),
        ..signed_up(APP)
    }
}

fn saroj() -> Profile {
    Profile {
        headline: "Retired maths teacher who still tutors".into(),
        stage: "retired".into(),
        location: "Pietermaritzburg, South Africa".into(),
        reach: "national".into(),
        seeking: ["claims", "study", "health"].map(String::from).into(),
        interests: vec!["gardening".into(), "choir".into()],
        skills: vec!["maths teaching".into()],
        ..signed_up(TEACHER)
    }
}

fn draft(client: &deepseek::Client, profile: Profile, name: &str) -> Run<Result<Profile, Error>> {
    let email = format!("{}@mail.example", name.to_lowercase());
    let guard = Guard::for_draft(name, &email);
    with_ctx(client, None, |ctx| {
        engine::draft_person(ctx, &PersonInput { profile, guard })
    })
}

fn discover(client: &deepseek::Client, me: &Profile) -> Run<Result<DiscoverOutput, Error>> {
    steered(client, me, &[])
}

fn steered(
    client: &deepseek::Client,
    me: &Profile,
    notes: &[&str],
) -> Run<Result<DiscoverOutput, Error>> {
    let (profile, guard) = engine::private_copy(me, "Kagiso", "kagiso@mail.example");
    let notes = notes.iter().map(|n| n.to_string()).collect();
    let input = DiscoverInput {
        profile,
        guard,
        steering: Steering {
            notes,
            ..Default::default()
        },
        ..Default::default()
    };
    with_ctx(client, None, |ctx| engine::discover(ctx, &input))
}

fn guide(client: &deepseek::Client, profile: &Profile, name: &str) -> Run<Result<Guide, Error>> {
    let email = format!("{}@mail.example", name.to_lowercase());
    let (profile, guard) = engine::private_copy(profile, name, &email);
    with_ctx(client, None, |ctx| {
        engine::build_guide(ctx, &GuideInput { profile, guard })
    })
}

fn lines(feed: &[Progress]) -> Vec<&str> {
    feed.iter().map(|p| p.message.as_str()).collect()
}

/// The user message of every request of a stage.
fn asked(log: &[Value], stage: &str) -> Vec<String> {
    let chats = entries(log, "/v1/chat/completions").into_iter();
    chats
        .filter(|e| e["stage"] == stage)
        .map(|e| {
            let body: Value = serde_json::from_str(e["body"].as_str().unwrap()).unwrap();
            body["messages"][1]["content"].as_str().unwrap().to_string()
        })
        .collect()
}

fn names(g: &Guide) -> (Vec<&str>, Vec<&str>, Vec<&str>) {
    (
        g.people.iter().map(|x| x.name.as_str()).collect(),
        g.claims.iter().map(|x| x.title.as_str()).collect(),
        g.dates.iter().map(|x| x.title.as_str()).collect(),
    )
}

// ---------------------------------------------------------------------------------------------
// draft
// ---------------------------------------------------------------------------------------------

#[test]
fn a_draft_from_words_is_one_request() {
    let mock = Mock::start();
    let run = draft(&mock.client(2), signed_up(TEACHER), "Saroj");
    let p = run.result.expect("a draft");
    let log = mock.log();
    assert_eq!(chat_stages(&log), ["person_profile"]);
    assert_eq!(log.len(), 1, "no search and no page: {log:?}");
    assert!(asked(&log, "person_profile")[0].ends_with("Pages they linked to:\nnone"));

    assert_eq!(p.headline, "Retired maths teacher who still tutors");
    assert_eq!(
        (p.stage.as_str(), p.reach.as_str()),
        ("retired", "national")
    );
    assert_eq!(
        p.seeking,
        ["claims", "study", "health", "home", "community"]
    );
    assert_eq!(p.interests, ["gardening", "choir"], "no illness");
    assert_eq!(p.skills, ["maths teaching"]);
    // Durban, Tamil and a project's name: nobody wrote them.
    assert!(p.location.is_empty() && p.languages.is_empty() && p.organization.is_empty());
    assert_eq!((p.goals.as_str(), p.facts), (TEACHER, None));
    let notes = p.research.expect("notes");
    assert!(notes.sources.is_empty() && notes.missed.is_empty() && notes.researched_at > 0);
    assert_progress_is_a_good_feed(&run.progress);
}

#[test]
fn a_draft_reads_their_page_and_keeps_them_out_of_the_request() {
    let mock = Mock::start();
    let run = draft(&mock.client(2), signed_up(APP), "Kagiso");
    let p = run.result.expect("a draft");
    assert_eq!(p.headline, "Engineer building a booking app for clinics");
    assert_eq!(
        (p.organization.as_str(), p.website.as_str()),
        ("Clinic Queue", "https://clinicqueue.example")
    );
    assert_eq!(
        (p.industry.as_str(), p.registered),
        ("Clinic software", Some(false))
    );
    assert_eq!(p.location, "Randburg, South Africa", "Polokwane is a guess");
    assert_eq!(
        (p.stage.as_str(), p.reach.as_str()),
        ("idea", "international")
    );
    assert_eq!(p.seeking, ["backing", "programmes", "tools"]);
    assert_eq!(p.interests, ["healthcare"], "no illness");
    assert!(p.languages.is_empty() && p.facts.is_none());
    let notes = p.research.expect("notes");
    let pages = [
        "https://clinicqueue.example",
        "https://clinicqueue.example/about",
    ];
    assert_eq!(notes.sources, pages);
    assert!(notes.missed.is_empty(), "the site was read");

    // The page names him and gives his ID and phone number. The request doesn't.
    let log = mock.log();
    assert!(search_queries(&log).is_empty() && fetched_urls(&log).len() <= 4);
    let request = asked(&log, "person_profile").remove(0);
    assert!(request.contains("Clinic Queue") && request.contains("nights and weekends"));
    let low = request.to_lowercase();
    for s in ["kagiso", "mokoena", "082 555 0142", "9702115800087"] {
        assert!(!low.contains(s), "{s} left in: {request}");
    }
    assert_progress_is_a_good_feed(&run.progress);
}

#[test]
fn the_feed_names_a_site_once_and_no_page_we_only_guess_at() {
    let mock = Mock::start();
    let words = format!("{APP} https://clinicqueue.example/about");
    let run = draft(&mock.client(0), signed_up(&words), "Kagiso");
    let opened = fetched_urls(&mock.log());
    assert!(opened.len() > 2, "its other pages were tried: {opened:?}");
    assert_eq!(
        lines(&run.progress),
        [
            "Reading what you wrote",
            "Reading clinicqueue.example",
            "Drafting your profile for you to check",
        ]
    );
}

#[test]
fn closed_sites_are_never_opened_and_a_name_is_never_looked_up() {
    let mock = Mock::start();
    let words = "Houses and clinics that stay cool. thandimokoena.example \
                 https://www.linkedin.com/in/thandi-m https://docs.google.com/document/d/abc \
                 https://unavailable.example/plans";
    let p = draft(&mock.client(0), signed_up(words), "Thandi").result;
    let log = mock.log();
    let mut opened = fetched_urls(&log);
    opened.retain(|url| !url.starts_with("https://thandimokoena.example"));
    assert_eq!(opened, ["https://unavailable.example/plans"]);
    let notes = p.expect("a draft").research.expect("notes");
    assert_eq!(notes.sources, ["https://thandimokoena.example"]);
    assert_eq!(
        notes.missed,
        ["linkedin.com", "docs.google.com", "unavailable.example"]
    );
    // Her page is titled "Thandi Mokoena | Architect", and its address is her name.
    assert!(search_queries(&log).is_empty());
    let request = asked(&log, "person_profile").remove(0).to_lowercase();
    assert!(request.contains("architect"), "the page was read");
    assert!(
        !request.contains("thandi") && !request.contains("mokoena"),
        "{request}"
    );
}

#[test]
fn health_and_race_stay_in_their_own_words() {
    let mock = Mock::start();
    let words = "I'm a Black woman and I have epilepsy. I taught maths in Umlazi for years.";
    let p = draft(&mock.client(2), signed_up(words), "Saroj").result;
    let request = asked(&mock.log(), "person_profile")
        .remove(0)
        .to_lowercase();
    assert!(request.contains("i taught maths in umlazi"), "{request}");
    assert!(
        !request.contains("epilepsy") && !request.contains("black"),
        "{request}"
    );
    assert_eq!(p.expect("a draft").goals, words);
}

#[test]
fn a_draft_never_replaces_what_they_typed() {
    let mock = Mock::start();
    let typed = Profile {
        headline: "I fix queues".into(),
        stage: "self".into(),
        organization: "Queues R Us".into(),
        website: "https://thandimokoena.example".into(),
        registered: Some(true),
        industry: "Queueing".into(),
        location: "Soweto".into(),
        reach: "local".into(),
        seeking: vec!["work".into()],
        interests: vec!["jazz".into()],
        skills: vec!["listening".into()],
        languages: vec!["Zulu".into()],
        facts: Some(Facts::new(&["senior"])),
        avoid: "Loans".into(),
        ..signed_up(APP)
    };
    let mut p = draft(&mock.client(2), typed.clone(), "Kagiso")
        .result
        .expect("a draft");
    assert!(p.research.take().is_some_and(|r| r.sources.len() > 1));
    assert_eq!(p, typed, "not even the town they typed is completed");
}

#[test]
fn a_draft_nobody_worked_out_fails() {
    let mock = Mock::start();
    mock.fail_stage("person_profile", 500, 1);
    let r = draft(&mock.client(0), signed_up(APP), "Kagiso").result;
    assert!(
        matches!(&r, Err(Error::Ai(e)) if !e.is_account_problem()),
        "{r:?}"
    );

    for (prefix, status) in [("/v1/chat", 401), ("/v1/tools/fetch", 402)] {
        let mock = Mock::start();
        mock.fail(prefix, status, 100);
        let r = draft(&mock.client(0), signed_up(APP), "Kagiso").result;
        assert!(
            matches!(&r, Err(Error::Ai(e)) if e.is_account_problem()),
            "{r:?}"
        );
    }
}

// ---------------------------------------------------------------------------------------------
// discovery
// ---------------------------------------------------------------------------------------------

#[test]
fn a_persons_discovery_drops_leaks_and_scams_and_counts_what_it_leaves_out() {
    let mock = Mock::start();
    let client = mock.client(2);
    let discover = |me: &Profile| discover(&client, me).result.expect("a discovery");
    let out = discover(&kagiso());

    // The plan named his project once, and him in what a search was for.
    let log = mock.log();
    let queries = search_queries(&log);
    assert_eq!(queries.len(), 14, "dropped searches are replaced");
    for e in entries(&log, "/v1/tools/search") {
        let body = e["body"].as_str().unwrap().to_lowercase();
        for s in ["clinic queue", "clinicqueue", "kagiso"] {
            assert!(!body.contains(s), "{s} left in {body}");
        }
    }
    // Each of these draws "guaranteed approval" and an imitation of SASSA.
    let baited = |q: &&String| {
        ["bursary", "incubator", "rebate"]
            .iter()
            .any(|w| q.contains(w))
    };
    assert_eq!(
        out.stats.trapped,
        2 * queries.iter().filter(baited).count(),
        "{queries:?}"
    );
    assert!(out.stats.trapped > 0 && !out.opportunities.is_empty());
    for o in &out.opportunities {
        assert!(!o.url.contains("srd-sassa"), "{}", o.url);
        let text = format!("{} {} {}", o.summary, o.why, o.action).to_lowercase();
        assert!(!text.contains("guaranteed"), "{text}");
    }
    // Some reasons to look went on: "As a young founder, you qualify."
    let backs = "It backs products before they have customers.";
    let reasons = out.opportunities.iter().map(|o| o.why.as_str());
    let of_him: Vec<&str> = reasons.filter(|why| why.starts_with(backs)).collect();
    assert!(
        !of_him.is_empty() && of_him.iter().all(|why| *why == backs),
        "{of_him:?}"
    );
    assert_eq!(out.stats.left_out, 0);

    // The mock limits the first three finds to groups when it reads this among his skills.
    let mut me = kagiso();
    me.skills.push("limited finds".into());
    let out = discover(&me);
    assert_eq!(out.stats.left_out, 3, "limited, and he hasn't said");
    assert!(out.opportunities.iter().all(|o| !o.for_group()));
}

#[test]
fn a_note_is_searched_for_whatever_they_wrote_about_themselves() {
    let carer = Profile {
        goals: "I look after my mother, who has dementia.".into(),
        ..saroj()
    };
    // The mock searches for the first note as it stands.
    let note = "dementia support group near Bellville";
    let mock = Mock::start();
    let run = steered(&mock.client(2), &carer, &[note]);
    assert!(run.result.is_ok());
    let log = mock.log();
    assert!(search_queries(&log).contains(&format!("{note} 2027")));
    let plan = asked(&log, "plan").remove(0);
    assert!(plan.contains(note) && plan.contains("I look after my mother, who has.\n"));
}

#[test]
fn a_person_never_reads_about_leads() {
    let mock = Mock::start();
    let mut me = kagiso();
    // Two finds from the first pass, so there is a second one.
    me.skills.push("thin finds".into());
    let run = discover(&mock.client(2), &me);
    assert!(
        run.result
            .is_ok_and(|out| out.stats.second_wave_queries > 0)
    );
    let feed = lines(&run.progress);
    assert!(feed.contains(&"Not enough that fits you yet, so searching wider"));
    assert!(feed.iter().all(|line| !line.contains("lead")), "{feed:?}");
}

#[test]
fn eight_finds_are_enough_for_a_business_but_not_for_a_person() {
    let mock = Mock::start();
    let looked_wider = |kind: Audience| {
        let me = Profile { kind, ..kagiso() };
        let (profile, guard) = engine::private_copy(&me, "Kagiso", "kagiso@mail.example");
        let input = DiscoverInput {
            profile,
            guard,
            // The mock picks two of every three.
            limits: Limits {
                max_candidates: 12,
                ..Default::default()
            },
            ..Default::default()
        };
        let run = with_ctx(&mock.client(2), None, |ctx| engine::discover(ctx, &input));
        run.result.unwrap().stats.second_wave_queries > 0
    };
    assert!(!looked_wider(Audience::Business));
    assert!(looked_wider(Audience::Individual));
}

#[test]
fn what_may_have_closed_is_shown_only_after_its_page_was_read() {
    let mock = Mock::start();
    mock.fail("/v1/tools/fetch", 404, 1000);
    let run = discover(&mock.client(0), &kagiso());
    let out = run.result.unwrap();
    // The mock's review is sure of every second pick.
    let s = &out.stats;
    assert!(s.rejected_on_verify > 0 && s.unverified > 0, "{s:?}");
    assert!(out.opportunities.iter().all(|o| !o.verified));
    let feed = lines(&run.progress);
    let ends = |line: &str| feed.iter().filter(|l| l.ends_with(line)).count();
    assert_eq!(
        ends("we couldn't check that it's still open"),
        s.rejected_on_verify
    );
    assert_eq!(ends("keeping it unverified"), s.unverified);
}

#[test]
fn a_find_on_someone_elses_page_leads_to_whoever_runs_it() {
    let mock = Mock::start();
    // The mock's pages about these lead to a post, a short address and the opening's own page.
    let run = steered(&mock.client(2), &kagiso(), &["calls listed elsewhere"]);
    let out = run.result.unwrap();
    let on = |part: &str| -> Vec<&model::Opportunity> {
        let finds = out.opportunities.iter();
        finds.filter(|o| o.url.contains(part)).collect()
    };
    let own = on("https://own-");
    assert!(!own.is_empty());
    for o in &own {
        assert!(
            o.verified && o.url.contains(&o.site_name) && o.site_icon.is_empty(),
            "{o:?}"
        );
        assert_eq!(
            o.deadline.as_deref(),
            Some("2027-02-15"),
            "as its own page says"
        );
        assert_eq!(o.published, None, "the date was the other page's");
    }
    // One whose own page is about a round that has closed stays where it was found while we have a
    // date still ahead, from that page or from the search, and goes when we have none.
    let listed = on("/listed/");
    let ahead = |o: &&model::Opportunity| o.verified && o.deadline.as_deref() == Some("2027-01-31");
    assert!(listed.iter().all(ahead), "{listed:?}");
    // The mock's pages whose last digit but one is 1 or 3 don't give it themselves.
    let silent = |o: &&&model::Opportunity| {
        let last_but_one = o.url.chars().rev().nth(1);
        last_but_one.is_some_and(|c| "13".contains(c))
    };
    let silent = listed.iter().filter(silent).count();
    assert!(silent > 0 && silent < listed.len(), "{listed:?}");
    let opened = fetched_urls(&mock.log());
    let hidden = |u: &String| u.contains("facebook") || u.contains("bit.ly");
    assert!(!opened.iter().any(hidden), "{opened:?}");
    let read = opened.iter().filter(|u| u.contains("https://own-")).count();
    let gone = |l: &&str| l.contains("Listed Elsewhere") && l.ends_with("it has closed");
    let gone = lines(&run.progress).into_iter().filter(|l| gone(l)).count();
    assert!(gone > 0);
    assert_eq!(read, own.len() + listed.len() + gone);

    // A business's finds stay where they were found.
    let me = Profile {
        kind: Audience::Business,
        ..kagiso()
    };
    let mock = Mock::start();
    let run = steered(&mock.client(2), &me, &["calls listed elsewhere"]);
    assert!(run.result.is_ok());
    let opened = fetched_urls(&mock.log());
    assert!(opened.iter().any(|u| u.contains("/listed/")));
    assert!(opened.iter().all(|u| !u.contains("https://own-")));
}

#[test]
fn a_founder_isnt_shown_what_asks_for_a_grown_company() {
    let finds_for = |stage: &str| {
        let mock = Mock::start();
        let me = Profile {
            stage: stage.into(),
            ..kagiso()
        };
        let run = steered(&mock.client(2), &me, &["money for grown companies"]);
        let asks = "it asks for US$300 000 in yearly revenue";
        let told = lines(&run.progress);
        let told = told.iter().filter(|l| l.ends_with(asks)).count();
        let out = run.result.unwrap();
        let grown = out
            .opportunities
            .iter()
            .filter(|o| o.url.contains("/grown/"));
        (grown.count(), told)
    };
    let (shown, told) = finds_for("building");
    assert!(shown == 0 && told > 0, "{shown} {told}");
    let (shown, told) = finds_for("self");
    assert!(shown > 0 && told == 0, "{shown} {told}");
}

#[test]
fn finds_for_women_dont_hide_that_the_rest_wasnt_reviewed() {
    let me = Profile {
        facts: Some(Facts::new(&["woman"])),
        ..kagiso()
    };
    let mock = Mock::start();
    // Only the review of what suits them anyway has their goals in it.
    mock.fail_holding("Goals:", "evaluate", 500, 100);
    let run = discover(&mock.client(0), &me);
    assert!(matches!(run.result, Err(Error::Ai(_))), "{:?}", run.result);
    let reviews = asked(&mock.log(), "evaluate");
    assert!(reviews.iter().any(|r| !r.contains("Goals:")), "it was read");
}

// ---------------------------------------------------------------------------------------------
// guide
// ---------------------------------------------------------------------------------------------

#[test]
fn a_guide_from_start_to_finish() {
    let mock = Mock::start();
    let run = guide(&mock.client(2), &kagiso(), "Kagiso");
    let built = run.result.expect("a guide");
    let log = mock.log();
    assert_eq!(chat_stages(&log), ["guide_plan", "guide"]);

    // Ten searches of eight results. The one that named his project was replaced, and none says
    // where he is, though the context knows.
    let queries = search_queries(&log);
    assert_eq!(queries.len(), 10, "{queries:?}");
    assert!(queries.contains(&"startup incubator Randburg how to apply".to_string()));
    for e in entries(&log, "/v1/tools/search") {
        let body = e["body"].as_str().unwrap().to_lowercase();
        assert!(
            !body.contains("clinic queue") && !body.contains("102.65"),
            "{body}"
        );
        assert!(body.contains("\"count\":20"), "{body}");
    }

    // Two of those searches also draw a scam and an imitation of SASSA. Neither is ever read.
    let sources = asked(&log, "guide").remove(0);
    assert!(sources.contains("[S40]") && !sources.contains("[S41]"));
    for bait in ["srd-sassa", "Guaranteed approval"] {
        assert!(!sources.contains(bait), "{bait} in {sources}");
    }

    // Two good items in each list. Gone: an unknown source, a name and a date that aren't on their
    // page, an invented amount, and a claim from a page nobody vouches for.
    assert!(built.updated_at > 0);
    let (seen, left_out) = built.view(TODAY, None);
    let (people, claims, dates) = names(&seen);
    assert_eq!(
        people,
        ["Startup Incubator Randburg", "Early-Stage Fund Randburg"]
    );
    assert_eq!(
        claims,
        [
            "Small Business Turnover Tax Who Qualifies Sars",
            "R&D Tax Incentive Pre-Approval Software South Africa"
        ],
        "from the two searches a founder's guide always makes"
    );
    assert_eq!(dates, people);
    assert_eq!(left_out, 1, "what is only for older people");
    assert_eq!(seen.people[0].summary, "Helps people take the next step.");
    assert_eq!(
        seen.people[0].start, "Open the page and follow its steps there",
        "no phone number from a page that isn't official"
    );
    assert!(
        seen.people
            .iter()
            .all(|x| x.source.url.starts_with("https://example-"))
    );

    let at = |stage: &str| -> Vec<u8> {
        let steps = run.progress.iter().filter(|p| p.stage == stage);
        steps.map(|p| p.percent).collect()
    };
    assert_eq!(at("planning"), [5]);
    assert!(at("searching").iter().all(|p| (10..=60).contains(p)));
    assert!(at("reviewing").iter().all(|p| (65..=92).contains(p)));
    assert_progress_is_a_good_feed(&run.progress);
}

#[test]
fn a_guide_when_things_fail() {
    // No plan, and two searches down: the fixed searches, and what the rest of them found.
    let mock = Mock::start();
    mock.fail_stage("guide_plan", 500, 1);
    mock.fail("/v1/tools/search", 500, 2);
    let g = guide(&mock.client(0), &saroj(), "Saroj").result;
    assert!(!g.expect("a guide").is_empty());
    let mut queries = search_queries(&mock.log());
    queries.sort();
    let mut fixed = [
        "Pietermaritzburg community advice office",
        "Pietermaritzburg municipality customer care rebates",
        "labour centre Pietermaritzburg services",
        "Pietermaritzburg library programmes",
        "Pietermaritzburg rates rebate application form",
        "UIF benefits how to claim UIF Online",
        "medical tax credit who qualifies SARS",
        "SARS filing season 2027 dates",
        "bursary applications 2027 South Africa closing date",
        "free health screening Pietermaritzburg 2027",
    ];
    fixed.sort();
    assert_eq!(queries, fixed);

    // Every search down.
    let mock = Mock::start();
    mock.fail("/v1/tools/search", 500, 100);
    let r = guide(&mock.client(0), &saroj(), "Saroj").result;
    assert!(matches!(r, Err(Error::Ai(_))), "{r:?}");
    assert_eq!(chat_stages(&mock.log()), ["guide_plan"]);

    // Nothing can be written.
    let mock = Mock::start();
    mock.fail_stage("guide", 500, 1);
    let r = guide(&mock.client(0), &saroj(), "Saroj").result;
    assert!(matches!(r, Err(Error::Ai(_))), "{r:?}");

    // Nothing found (the mock knows nothing about this town): an empty guide, and no second request.
    let mock = Mock::start();
    let nowhere = Profile {
        location: "Nobody".into(),
        ..saroj()
    };
    let g = guide(&mock.client(0), &nowhere, "Saroj").result;
    let g = g.expect("nothing found is a guide");
    assert!(g.is_empty() && g.updated_at > 0);
    assert_eq!(chat_stages(&mock.log()), ["guide_plan"]);
}

#[test]
fn what_only_the_womens_search_found_goes_with_its_tick() {
    let ticks = |ids: &[&str]| Some(Facts::new(ids));
    let me = Profile {
        facts: ticks(&["woman", "equity"]),
        ..kagiso()
    };
    let everyone = |title: &str| title.starts_with("Open to everyone");

    // In the guide.
    let mock = Mock::start();
    let built = guide(&mock.client(2), &me, "Kagiso").result;
    let built = built.expect("a guide");
    let log = mock.log();
    let queries = search_queries(&log);
    assert_eq!(
        queries.len(),
        10,
        "it takes the place of another: {queries:?}"
    );
    let women = "women founders funding programme South Africa 2027".to_string();
    let last = "startup incubator Randburg how to apply".to_string();
    assert!(queries.contains(&women) && !queries.contains(&last));
    // Read apart: one request has his words, the other the pages of that search.
    let requests = asked(&log, "guide");
    assert_eq!(requests.len(), 2);
    let (theirs, mine): (Vec<&String>, Vec<&String>) =
        requests.iter().partition(|r| r.contains("Women Founders"));
    assert_eq!((theirs.len(), mine.len()), (1, 1));
    assert!(mine[0].contains("booking app") && !mine[0].contains("Open to everyone"));
    for word in ["clinic", "Java", "booking", "nights", "healthcare"] {
        assert!(!theirs[0].contains(word), "{word} left in: {}", theirs[0]);
    }
    let shown = |facts: Option<Facts>| {
        let (seen, _) = built.clone().view(TODAY, facts.as_ref());
        let people = seen.people.iter().any(|x| everyone(&x.name));
        let dates = seen.dates.iter().any(|x| everyone(&x.title));
        assert_eq!(people, dates);
        people
    };
    assert!(shown(ticks(&["woman", "equity"])));
    assert!(shown(ticks(&["woman"])), "another tick went");
    assert!(
        !shown(ticks(&["equity"])) && !shown(None),
        "its own tick went"
    );

    // Among the finds.
    let out = discover(&mock.client(2), &me).result.expect("a discovery");
    let find = out.opportunities.iter().find(|o| everyone(&o.title));
    let find = find.expect("found by the women's search");
    assert!(find.why.is_empty());
    assert!(find.fits(ticks(&["woman"]).as_ref()));
    assert!(!find.fits(ticks(&["equity"]).as_ref()) && !find.fits(None));
}

#[test]
fn a_guide_does_without_a_groups_pages_when_they_cant_be_read() {
    let me = Profile {
        facts: Some(Facts::new(&["woman"])),
        ..kagiso()
    };
    let (profile, guard) = engine::private_copy(&me, "Kagiso", "kagiso@mail.example");
    let input = GuideInput { profile, guard };
    for (status, fine) in [(500, true), (402, false)] {
        let mock = Mock::start();
        let client = mock.client(0);
        let cancel = AtomicBool::new(false);
        let ctx = Ctx {
            ai: &client,
            // The first request has been answered when this line shows.
            progress: &|p| {
                if p.message == "Reading a few more pages" {
                    mock.fail_stage("guide", status, 1);
                }
            },
            today: TODAY.into(),
            localization: None,
            cancel: &cancel,
        };
        let built = engine::build_guide(&ctx, &input);
        assert_eq!(chat_stages(&mock.log()), ["guide_plan", "guide", "guide"]);
        assert_eq!(built.is_ok(), fine, "an account problem is another matter");
        if let Ok(g) = built {
            let (people, ..) = names(&g);
            assert!(people.contains(&"Startup Incubator Randburg"), "{people:?}");
            assert!(
                g.people
                    .iter()
                    .all(|x| x.only_for != OnlyFor::group("woman"))
            );
        }
    }
}

// ---------------------------------------------------------------------------------------------
// stopping
// ---------------------------------------------------------------------------------------------

#[test]
fn both_stop_between_stages() {
    for (at, stages) in [
        ("Reading what you wrote", vec![]),
        ("Drafting your profile", vec!["person_profile"]),
    ] {
        let mock = Mock::start();
        let input = PersonInput {
            profile: signed_up(APP),
            guard: Guard::for_draft("Kagiso", "kagiso@mail.example"),
        };
        let run = with_ctx(&mock.client(0), Some(at), |ctx| {
            engine::draft_person(ctx, &input)
        });
        assert!(matches!(run.result, Err(Error::Cancelled)), "{at}");
        assert_eq!(chat_stages(&mock.log()), stages, "{at}");
    }
    for (at, stages, searches) in [
        ("planning", vec!["guide_plan"], false),
        ("searching", vec!["guide_plan"], true),
        ("reviewing", vec!["guide_plan", "guide"], true),
    ] {
        let mock = Mock::start();
        let (profile, guard) = engine::private_copy(&kagiso(), "Kagiso", "kagiso@mail.example");
        let input = GuideInput { profile, guard };
        let run = with_ctx(&mock.client(0), Some(at), |ctx| {
            engine::build_guide(ctx, &input)
        });
        assert!(matches!(run.result, Err(Error::Cancelled)), "{at}");
        let log = mock.log();
        assert_eq!(chat_stages(&log), stages, "{at}");
        assert_eq!(!search_queries(&log).is_empty(), searches, "{at}");
    }
}
