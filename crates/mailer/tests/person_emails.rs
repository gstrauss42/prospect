//! The two emails only a person gets. Other people see inboxes, so what matters most here is what
//! they leave out.

use mailer::{Config, DIGEST_MAX_ITEMS, Email, digest_person, welcome_person};
use model::Opportunity;

const TO: &str = "kagiso@mail.example";

fn cfg() -> Config {
    Config {
        api_key: None,
        domain: String::new(),
        sender: String::new(),
        base_urls: Vec::new(),
        outbox_dir: std::env::temp_dir(),
        public_url: "https://prospect.example".into(),
        app_name: "Prospect".into(),
        digests: true,
    }
}

/// Finds an email may name, the best last.
fn finds(n: usize) -> Vec<Opportunity> {
    (0..n)
        .map(|i| Opportunity {
            url: format!("https://fund{i}.example/call?round={i}&lang=en"),
            title: format!("Prototype grant {i}"),
            organization: "Highveld <Innovation> Fund".into(),
            category: "backing".into(),
            why: "It backs clinic software before it has customers.".into(),
            location: "Randburg".into(),
            deadline: Some("2027-02-10".into()),
            value: "Grant, up to R250 000".into(),
            score: 50 + i as u8,
            ..Default::default()
        })
        .collect()
}

fn digest(shown: usize, personal: usize, total: usize) -> Email {
    digest_person(&cfg(), TO, &finds(shown), personal, total, "#0f6b5c")
}

/// In both bodies.
fn says(e: &Email, words: &str) {
    assert!(e.text.contains(words), "text lacks {words:?}:\n{}", e.text);
    assert!(e.html.contains(words), "html lacks {words:?}");
}
fn never_says(e: &Email, words: &str) {
    for body in [&e.subject, &e.text, &e.html] {
        assert!(!body.contains(words), "it says {words:?}:\n{}", e.text);
    }
}

#[test]
fn a_welcome_says_what_happens_next_and_nothing_about_the_person() {
    let e = welcome_person(&cfg(), "Kagiso", TO);
    assert_eq!(e.subject, "Welcome to Prospect, Kagiso");
    assert_eq!((e.to.as_str(), e.tag.as_str()), (TO, "welcome"));
    for words in [
        "Thanks for joining. Prospect looks for what's open to you right now",
        "Check your profile.",
        "We do the looking.",
        "Your page stays current.",
        "Open your page",
        "https://prospect.example",
        "If a page asks for money up front, close it.",
        "an account was created with kagiso@mail.example",
    ] {
        // Apostrophes are escaped in HTML.
        assert!(e.text.contains(words), "{words:?} in\n{}", e.text);
        let html = model::text::escape_html(words);
        assert!(e.html.contains(&html), "{words:?} in the HTML");
    }
    assert!(e.html.contains("Your page is being put together."));
    assert!(e.html.contains("#1d6b57") && !e.html.contains(mailer::DEFAULT_ACCENT));
    never_says(&e, "business");
    never_says(&e, "opportunit");
}

#[test]
fn a_name_is_shown_as_written_and_never_as_markup() {
    let e = welcome_person(&cfg(), "Zoë O'Brien-Nkosi", TO);
    assert_eq!(e.subject, "Welcome to Prospect, Zoë O'Brien-Nkosi");
    let e = welcome_person(&cfg(), "<b>Kagiso</b>", TO);
    assert!(!e.html.contains("<b>Kagiso"));
    assert_eq!(
        welcome_person(&cfg(), " ", TO).subject,
        "Welcome to Prospect"
    );
}

#[test]
fn a_digest_counts_every_new_find_in_words_that_fit() {
    let e = digest(1, 0, 1);
    assert_eq!(e.subject, "A new find on your Prospect page");
    assert!(e.html.contains("Open your page to see what it is."));
    says(&e, "We found one new thing since we last looked.");
    assert!(
        e.text.contains("Your page: https://prospect.example"),
        "{}",
        e.text
    );

    let e = digest(3, 0, 12);
    assert_eq!(e.subject, "3 new finds on your Prospect page");
    assert!(e.html.contains("Open your page to see what they are."));
    says(
        &e,
        "We found 3 new things since we last looked. Here they are, best match first.",
    );
    says(&e, "See all 12 on your page");
    never_says(&e, "more on your page");
    says(
        &digest(1, 5, 9),
        "We found 6 new things since we last looked. Here is one of them.",
    );
    says(&digest(2, 1, 9), "Here are 2 of them, best match first.");

    // Personal ones and those past the eighth are counted together.
    let e = digest(25, 2, 40);
    assert_eq!(e.subject, "27 new finds on your Prospect page");
    says(
        &e,
        &format!("And {} more on your page.", 27 - DIGEST_MAX_ITEMS),
    );
    assert_eq!(
        e.html.matches("Closes 10 Feb 2027").count(),
        DIGEST_MAX_ITEMS
    );
}

#[test]
fn a_digest_shows_the_find_and_not_why_or_where() {
    let e = digest(2, 1, 9);
    says(&e, "Prototype grant 1");
    says(&e, "Grant, up to R250 000");
    says(&e, "Closes 10 Feb 2027");
    assert!(e.text.find("Prototype grant 1") < e.text.find("Prototype grant 0"));
    assert!(e.text.contains("Highveld <Innovation> Fund"));
    assert!(e.html.contains("Highveld &lt;Innovation&gt; Fund"));
    // The focus area, the reason and the town stay on the page.
    for private in [
        "Grants & backers",
        "Grants &amp; backers",
        "clinic software",
        "Randburg",
    ] {
        never_says(&e, private);
    }
    assert!(!e.subject.contains("grant") && !e.html.contains("picked for"));
}

#[test]
fn when_every_new_find_is_personal_none_is_named() {
    let e = digest(0, 3, 9);
    assert_eq!(e.subject, "3 new finds on your Prospect page");
    assert!(
        e.text
            .contains("We found 3 new things since we last looked.\n")
    );
    assert!(e.text.contains(
        "We've left the details out of this email because they're personal. They're on your page."
    ));
    never_says(&e, "best match first");
    never_says(&e, "And 3 more");

    let e = digest(0, 1, 9);
    assert_eq!(e.subject, "A new find on your Prospect page");
    assert!(
        e.text.contains("because it's personal. It's on your page."),
        "{}",
        e.text
    );
}

#[test]
fn it_reads_like_the_rest_of_prospect_and_says_how_to_stop() {
    let all = [
        welcome_person(&cfg(), "Kagiso", TO),
        digest(1, 0, 1),
        digest(7, 0, 7),
        digest(0, 4, 4),
        digest(0, 0, 4),
    ];
    for e in &all {
        assert!(
            !e.text.contains('!') && !e.subject.contains('!'),
            "{}",
            e.text
        );
        assert!(!e.text.contains("  \n") && !e.text.contains("\n\n\n"));
    }
    for e in &all[1..] {
        says(e, "https://prospect.example/settings");
        assert!(
            e.text
                .contains("emails about new finds are on for kagiso@mail.example.")
        );
        assert_eq!(e.tag, "digest");
    }
}
