//! Step 5 of discovery: read the top picks' pages with the Fetch API and confirm each is real,
//! open as of today and as described; correct the deadline, value and details from the page.
//!
//! Each page is checked in its own small call (fetch, then check, on one thread; up to six at
//! once), so one slow or odd page never holds up or spoils the others. Pages that can't be read
//! keep their pick, unverified. Closed or wrong ones are dropped.

use std::sync::atomic::{AtomicBool, AtomicUsize, Ordering};

use deepseek::{ChatRequest, Thinking};
use model::{OnlyFor, Opportunity, Profile};
use serde_json::Value;

use crate::evaluate::{DATE_WORDS, Pick};
use crate::util::{Reporter, clip, excerpt, number, parallel_map, short_date, text};
use crate::voice::voice;
use crate::{Ctx, DiscoverStats, Error, person, safety};

/// Characters of each page given to the model.
const PAGE_CHARS: usize = 9000;

/// Fewer readable characters than this is a cookie wall or an empty shell, not a page.
const MIN_PAGE_CHARS: usize = 250;

/// Pages read at once.
const PARALLEL: usize = 6;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum Verdict {
    Open,
    Closed,
    Different,
    Unclear,
}

/// What the page said.
#[derive(Clone, Debug, PartialEq)]
pub(crate) struct Check {
    pub verdict: Verdict,
    pub deadline: Option<String>,
    pub value: String,
    pub location: String,
    pub title: String,
    pub summary: String,
    pub action: String,
    /// For a person: who the page is limited to; `None` when it wasn't asked.
    pub only_for: Option<OnlyFor>,
    /// For a founder: what the page asks of a company that theirs doesn't have yet, or "".
    pub asks_for: String,
    /// The same opening on the site of whoever runs it, when that page was read too and is open.
    pub own_page: Option<String>,
}

impl Check {
    /// What this page says that may go along to the one it leads to, at `url`. Its phone numbers and
    /// addresses stay behind: there they would pass for those of whoever runs it.
    fn leading_to(mut self, url: String) -> Check {
        for line in [
            &mut self.value,
            &mut self.location,
            &mut self.title,
            &mut self.summary,
            &mut self.action,
        ] {
            *line = safety::without_contacts_but(line, &url);
        }
        self.own_page = Some(url);
        self
    }

    /// The check of the page `said` leads to, with what only `said` has.
    fn over(self, said: Check) -> Check {
        let or = |own: String, said: String| if own.is_empty() { said } else { own };
        Check {
            deadline: self.deadline.or(said.deadline),
            value: or(self.value, said.value),
            location: or(self.location, said.location),
            title: or(self.title, said.title),
            summary: or(self.summary, said.summary),
            action: or(self.action, said.action),
            only_for: stricter(self.only_for, said.only_for),
            own_page: said.own_page,
            ..self
        }
    }
}

/// Who it is for, when two pages say so: what its own says, unless only the other one limits it.
fn stricter(own: Option<OnlyFor>, other: Option<OnlyFor>) -> Option<OnlyFor> {
    match (own, other) {
        (Some(own), Some(other)) if own.is_empty() => Some(other),
        (own, other) => own.or(other),
    }
}

/// Two checks as one: `first`, of the page a find was picked from, and `own`, of the page of whoever
/// runs it. `said` is what goes along from the first. `dated`: we have a closing date still ahead, so
/// an own page that has closed is about an earlier round.
fn both(first: &Check, said: Check, own: Check, dated: bool) -> Check {
    match own.verdict {
        Verdict::Open => own.over(said),
        Verdict::Different => first.clone(),
        _ if !own.asks_for.is_empty() => own,
        Verdict::Closed if !dated => own,
        // It doesn't help with when, but it can say who it is for. That it names nobody means little.
        _ => Check {
            only_for: (own.only_for.filter(|g| !g.is_empty())).or(first.only_for.clone()),
            ..first.clone()
        },
    }
}

#[derive(Debug)]
enum Outcome {
    Checked(Check),
    /// It asks for money first, or is worded like a scam.
    Refused,
    Unreadable,
    Skipped,
    Account(deepseek::Error),
}

const SYSTEM: &str = r#"You check one opportunity against the text of its web page, for someone who wants to act on it. Reply in json.

Decide the verdict:
- "open": the page is this opportunity (or its official page) and it is open now, or opens later with its dates still ahead.
- "closed": its deadline or event date has passed, the page says applications are closed or the position is filled, or it is a past edition with no current round.
- "different": the page is not an actionable opportunity (news, advice, a directory with nothing specific) or is about something else entirely.
- "unclear": the text doesn't show enough to tell (a cookie wall, a login page, a cut-off page) and nothing suggests it has closed.
Compare every date with today's date. Recurring programmes whose current round isn't announced yet are "closed" unless the page gives dates ahead.

Then correct the details from the page. Write "" to keep what we already have, and never invent:
- deadline: the closing date for applications as YYYY-MM-DD (for an event without one, the event date), only when the page states it.
- value: money or other value stated on the page ("R35 000 bursary", "$10,000 prize", "€70–85k", "Fully funded", "Free").
- location: where it happens or who may apply ("Cape Town, South Africa", "Remote (EU)", "Online").
- title: a better title when the page gives specifics: at most 90 characters, the opportunity's real name and its key hook.
- summary: one or two sentences, only if ours is wrong or vague.
- action: the concrete next step with its date ("Apply on the portal by 15 January 2027").

Reply with json only, in exactly this shape, evidence first:
{"evidence": "the words on the page about dates or status, at most 25 words", "verdict": "open", "deadline": "", "value": "", "location": "", "title": "", "summary": "", "action": ""}"#;

/// Who a page is checked for, for a business.
pub(crate) fn who(p: &Profile) -> String {
    [p.headline.trim(), p.location.trim()]
        .iter()
        .filter(|s| !s.is_empty())
        .copied()
        .collect::<Vec<_>>()
        .join(", ")
}

/// The check request for one pick and its page text. `links`: other sites the page leads to.
pub(crate) fn request(
    today: &str,
    profile: &Profile,
    opp: &Opportunity,
    page_title: &str,
    page_text: &str,
    links: &[String],
) -> ChatRequest {
    let who = (voice(profile.kind).who)(profile);
    let user = format!(
        "Today is {today}.{who_line}\n\nThe opportunity as we described it:\nTitle: {title}\nOrganisation: {org}\nCategory: {cat}\nDeadline: {deadline}\nValue: {value}\nLocation: {location}\nSummary: {summary}\n\nIts page, {url}, titled \"{page_title}\":\n\"\"\"\n{page_text}\n\"\"\"",
        who_line = if who.is_empty() {
            String::new()
        } else {
            format!(" It's for: {who}.")
        },
        title = opp.title,
        org = opp.organization,
        cat = profile.kind.type_label(&opp.category),
        deadline = opp.deadline.as_deref().unwrap_or("unknown"),
        value = if opp.value.is_empty() {
            "unknown"
        } else {
            &opp.value
        },
        location = if opp.location.is_empty() {
            "unknown"
        } else {
            &opp.location
        },
        summary = opp.summary,
        url = opp.url,
        page_title = model::text::truncate(&model::text::squash(page_title), 160),
    );
    let numbered = links.iter().enumerate();
    let links: String = numbered
        .map(|(i, url)| format!("\n{}. {url}", i + 1))
        .collect();
    let user = if links.is_empty() {
        user
    } else {
        format!("{user}\n\nLinks on it:{links}")
    };
    let extra = person::with_groups(voice(profile.kind).verify_extra);
    ChatRequest::new("verify", format!("{SYSTEM}{extra}"), user)
        .json()
        .thinking(Thinking::Off)
        .temperature(0.1)
        .max_tokens(1200)
}

/// The check from the model's reply. A deadline before today closes it whatever the verdict.
pub(crate) fn parse(v: &Value, today: &str) -> Check {
    let mut verdict = match text(v, "verdict").to_ascii_lowercase().as_str() {
        "open" | "opens" | "upcoming" => Verdict::Open,
        "closed" | "expired" | "past" | "filled" => Verdict::Closed,
        "different" | "not_an_opportunity" | "not an opportunity" | "wrong" | "irrelevant" => {
            Verdict::Different
        }
        _ => Verdict::Unclear,
    };
    let deadline = model::date::ymd_prefix(&text(v, "deadline"));
    if let (Some(d), Some(t)) = (
        deadline.as_deref().and_then(model::date::parse_ymd),
        model::date::parse_ymd(today),
    ) && d < t
    {
        verdict = Verdict::Closed;
    }
    Check {
        verdict,
        deadline,
        value: clip(&text(v, "value"), 80),
        location: clip(&text(v, "location"), 100),
        title: clip(&text(v, "title"), 140),
        summary: clip(&text(v, "summary"), 420),
        action: clip(&text(v, "action"), 200),
        // Only a list, also an empty one, replaces the limits the review found. `null` doesn't.
        only_for: v
            .get("only_for")
            .filter(|x| x.is_array())
            .map(OnlyFor::from_json),
        asks_for: String::new(),
        own_page: None,
    }
}

/// Apply the page's corrections to an open pick.
pub(crate) fn apply(opp: &mut Opportunity, check: &Check) {
    if check.deadline.is_some() {
        opp.deadline = check.deadline.clone();
    }
    if let Some(groups) = &check.only_for {
        opp.only_for = groups.clone();
    }
    if let Some(url) = &check.own_page {
        // A number from the page it was found on mustn't pass for one of theirs.
        for line in [
            &mut opp.title,
            &mut opp.organization,
            &mut opp.value,
            &mut opp.location,
            &mut opp.summary,
            &mut opp.why,
            &mut opp.action,
        ] {
            *line = safety::without_contacts_but(line, url);
        }
        opp.url = url.clone();
        opp.site_name = model::links::host(url).unwrap_or_default();
        opp.site_icon = String::new();
        opp.published = None;
    }
    for (field, new) in [
        (&mut opp.value, &check.value),
        (&mut opp.location, &check.location),
        (&mut opp.title, &check.title),
        (&mut opp.summary, &check.summary),
        (&mut opp.action, &check.action),
    ] {
        if !new.is_empty() {
            *field = new.clone();
        }
    }
}

/// Checks a pick's page. A person's pick from someone else's page about an opening is checked on the
/// page of whoever runs it too, and leads there when that one is open. When that one can't be read,
/// the first page stands.
fn check_one(ctx: &Ctx, profile: &Profile, opp: &Opportunity) -> Outcome {
    let (first, own_page) = check_page(ctx, profile, opp);
    let (Outcome::Checked(check), Some(url)) = (&first, own_page) else {
        return first;
    };
    let said = check.clone().leading_to(url);
    let mut theirs = opp.clone();
    apply(&mut theirs, &said);
    if theirs.title.is_empty() {
        // Its title was a phone number or an address, and nothing else is left to call it.
        return first;
    }
    let dated = theirs.deadline.is_some();
    match check_page(ctx, profile, &theirs).0 {
        Outcome::Checked(own) => Outcome::Checked(both(check, said, own, dated)),
        stop @ (Outcome::Refused | Outcome::Account(_)) => stop,
        _ => first,
    }
}

/// Reads one page and has it checked. Also returns the page of whoever runs the opening, when this
/// one is open, is someone else's and leads there.
fn check_page(ctx: &Ctx, profile: &Profile, opp: &Opportunity) -> (Outcome, Option<String>) {
    if ctx.cancel.load(Ordering::Relaxed) {
        return (Outcome::Skipped, None);
    }
    let page = match ctx.ai.fetch(&opp.url) {
        Ok(p) => p,
        Err(e) if e.is_account_problem() => return (Outcome::Account(e), None),
        Err(_) => return (Outcome::Unreadable, None),
    };
    let body = excerpt(&page.content, PAGE_CHARS, DATE_WORDS);
    if body.chars().count() < MIN_PAGE_CHARS {
        return (Outcome::Unreadable, None);
    }
    if ctx.cancel.load(Ordering::Relaxed) {
        return (Outcome::Skipped, None);
    }
    // The search result we picked it from can be honest while the page itself asks for a fee.
    let host = model::links::host(&opp.url).unwrap_or_default();
    let doubt = !profile.kind.is_business() && !safety::is_official(&host);
    if doubt && safety::is_trap(&page.content) {
        return (Outcome::Refused, None);
    }
    let links = if doubt {
        person::links_out(&page.content, &opp.url)
    } else {
        Vec::new()
    };
    let req = request(&ctx.today, profile, opp, &page.title, &body, &links);
    let v = match ctx.ai.chat_json_value(&req) {
        Ok(v) if doubt && person::is_risky(&v, &opp.category) => return (Outcome::Refused, None),
        Ok(v) => v,
        Err(e) if e.is_account_problem() => return (Outcome::Account(e), None),
        Err(_) => return (Outcome::Unreadable, None),
    };
    let mut check = parse(&v, &ctx.today);
    if !profile.kind.is_business() {
        check.asks_for = person::out_of_reach(&v, profile);
        let limits = |said| person::limits(said, &opp.category, &body);
        check.only_for = check.only_for.map(limits);
    }
    let open = check.verdict == Verdict::Open && check.asks_for.is_empty();
    let own_page = number(&v, "own_page")
        .filter(|_| open)
        .and_then(|n| links.get((n as usize).checked_sub(1)?).cloned());
    (Outcome::Checked(check), own_page)
}

fn short_title(t: &str) -> String {
    model::text::truncate(t, 56)
}

/// Verify the first `top` picks (they must be sorted, the ones to read first). Closed or wrong ones
/// are removed; open ones are corrected and marked verified; unreadable ones stay unverified, unless
/// the voice says otherwise.
/// `unnamed`: candidates whose titles stay out of the feed.
pub(crate) fn verify(
    ctx: &Ctx,
    rep: &Reporter,
    profile: &Profile,
    picks: &mut Vec<Pick>,
    unnamed: &[usize],
    top: usize,
    stats: &mut DiscoverStats,
) -> Result<(), Error> {
    let n = top.min(picks.len());
    if n == 0 {
        return Ok(());
    }
    let (from, to) = (rep.percent().clamp(76, 90), 95u8);
    rep.report(
        "verifying",
        format!("Reading {n} top picks to check they're still open"),
        from,
    );
    let abort = AtomicBool::new(false);
    let done = AtomicUsize::new(0);
    // The feed is seen and stored, so it never names what a person was shown because of a group.
    let keep_unread = voice(profile.kind).keep_unread;
    let targets: Vec<(Opportunity, bool, bool)> = picks[..n]
        .iter()
        .map(|p| {
            let named = p.opp.only_for.is_empty() && !unnamed.contains(&p.cand);
            (p.opp.clone(), named, keep_unread(p))
        })
        .collect();
    let outcomes = parallel_map(&targets, PARALLEL, &abort, |_, (opp, named, keep)| {
        let out = check_one(ctx, profile, opp);
        if matches!(out, Outcome::Account(_)) {
            abort.store(true, Ordering::Relaxed);
        }
        let k = done.fetch_add(1, Ordering::Relaxed) + 1;
        let pct = from + ((to - from) as usize * k / n) as u8;
        let t = if *named {
            short_title(&opp.title)
        } else {
            "one more".into()
        };
        let msg = match &out {
            Outcome::Checked(c) if !c.asks_for.is_empty() && c.verdict != Verdict::Different => {
                format!("Set aside {t}: it asks for {}", c.asks_for)
            }
            Outcome::Checked(c) if c.verdict == Verdict::Closed => {
                format!("Set aside {t}: it has closed")
            }
            Outcome::Checked(c) if c.verdict == Verdict::Different => {
                format!("Set aside {t}: not what it seemed")
            }
            Outcome::Refused => format!("Set aside {t}: not what it seemed"),
            Outcome::Checked(c) if c.verdict == Verdict::Open => {
                match c.deadline.as_deref().or(opp.deadline.as_deref()) {
                    Some(d) => format!("Checked {t}: open until {}", short_date(d)),
                    None => format!("Checked {t}: open"),
                }
            }
            Outcome::Checked(_) => format!("Checked {t}: no dates on the page, keeping it"),
            Outcome::Unreadable if !keep => {
                format!("Set aside {t}: we couldn't check that it's still open")
            }
            _ => format!("Couldn't open {t}; keeping it unverified"),
        };
        rep.report("verifying", msg, pct);
        out
    });
    let mut drop = vec![false; picks.len()];
    for (i, outcome) in outcomes.into_iter().enumerate() {
        match outcome {
            Some(Outcome::Account(e)) => return Err(Error::Ai(e)),
            Some(Outcome::Refused) => {
                drop[i] = true;
                stats.rejected_on_verify += 1;
            }
            Some(Outcome::Checked(c)) if !c.asks_for.is_empty() => {
                drop[i] = true;
                stats.rejected_on_verify += 1;
            }
            Some(Outcome::Checked(c)) => match c.verdict {
                Verdict::Open => {
                    apply(&mut picks[i].opp, &c);
                    picks[i].opp.verified = true;
                    stats.verified += 1;
                }
                Verdict::Closed | Verdict::Different => {
                    drop[i] = true;
                    stats.rejected_on_verify += 1;
                }
                Verdict::Unclear => {
                    // A page that says nothing about when can still say who it is for.
                    if let Some(groups) = c.only_for.filter(|g| !g.is_empty()) {
                        picks[i].opp.only_for = groups;
                    }
                    picks[i].opp.score = picks[i].opp.score.saturating_sub(4);
                    stats.unverified += 1;
                }
            },
            Some(Outcome::Unreadable) if !targets[i].2 => {
                drop[i] = true;
                stats.rejected_on_verify += 1;
            }
            Some(Outcome::Unreadable) => stats.unverified += 1,
            Some(Outcome::Skipped) | None => {}
        }
    }
    ctx.check_cancel()?;
    let mut i = 0;
    picks.retain(|_| {
        let keep = !drop[i];
        i += 1;
        keep
    });
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    #[test]
    fn parse_reads_verdicts_and_guards_dates() {
        let c = parse(
            &json!({"evidence": "Closing date 18 December 2026", "verdict": "open", "deadline": "2026-12-18", "value": "R20 000", "location": "", "title": "", "summary": "", "action": "Email your CV by 18 December"}),
            "2026-11-26",
        );
        assert_eq!(c.verdict, Verdict::Open);
        assert_eq!(c.deadline.as_deref(), Some("2026-12-18"));
        assert_eq!(c.value, "R20 000");
        let past = parse(
            &json!({"verdict": "open", "deadline": "2026-10-15"}),
            "2026-11-26",
        );
        assert_eq!(
            past.verdict,
            Verdict::Closed,
            "a past deadline closes it whatever the model says"
        );
        assert_eq!(
            parse(&json!({"verdict": "EXPIRED"}), "2026-11-26").verdict,
            Verdict::Closed
        );
        assert_eq!(
            parse(&json!({"verdict": "not_an_opportunity"}), "2026-11-26").verdict,
            Verdict::Different
        );
        assert_eq!(
            parse(&json!({"verdict": "maybe"}), "2026-11-26").verdict,
            Verdict::Unclear
        );
        assert_eq!(parse(&json!({}), "2026-11-26").verdict, Verdict::Unclear);
    }

    #[test]
    fn a_find_that_moves_to_its_own_page_takes_nothing_doubtful_along() {
        let page = |v: Value| parse(&v, "2026-12-22");
        let first = page(json!({"verdict": "open", "value": "Grant, up to R250 000",
            "title": "Money for you. WhatsApp 082 555 0142.", "location": "Online, apply@mail.example",
            "summary": "A fund for new ideas. Call 082 555 0142.", "action": "WhatsApp 082 555 0142.",
            "only_for": [["woman"]]}));
        let found = Opportunity {
            url: "https://news.example/fund".into(),
            site_name: "News".into(),
            title: "The fund".into(),
            organization: "The Fund, WhatsApp 082 555 0142".into(),
            value: "R5 000. Call 082 555 0142.".into(),
            why: "It backs early products. Mail us at help@mail.example.".into(),
            action: "Call 082 555 0142.".into(),
            published: Some("2026-12-01".into()),
            ..Default::default()
        };
        let said = first
            .clone()
            .leading_to("https://www.fund.gov.za/apply".into());
        // Not in the question about their page either: the answer would pass for theirs.
        let mut theirs = found.clone();
        apply(&mut theirs, &said);
        let asked = request("2026-12-22", &Profile::default(), &theirs, "", "", &[]);
        let deepseek::Part::Text(asked) = &asked.user[0] else {
            panic!("text")
        };
        let gone = |text: &str| !text.contains("555") && !text.contains('@');
        assert!(gone(asked) && asked.contains("fund.gov.za"), "{asked}");
        let own = page(json!({"verdict": "open", "deadline": "2027-03-01", "only_for": []}));
        let mut o = found.clone();
        apply(&mut o, &own.over(said));
        assert!(gone(&format!("{o:?}")), "{o:?}");
        assert_eq!(
            (o.url.as_str(), o.site_name.as_str()),
            ("https://www.fund.gov.za/apply", "fund.gov.za")
        );
        assert_eq!(
            (o.title.as_str(), o.location.as_str()),
            ("Money for you.", "")
        );
        assert_eq!(o.summary, "A fund for new ideas.");
        assert_eq!(o.why, "It backs early products.");
        assert_eq!((o.action.as_str(), o.published.as_deref()), ("", None));
        assert_eq!(o.deadline.as_deref(), Some("2027-03-01"));
        assert_eq!(o.value, "Grant, up to R250 000");
        assert_eq!(o.only_for, OnlyFor::group("woman"), "the stricter page");

        // The site it leads to may be named, and money is no phone number.
        let named = page(
            json!({"verdict": "open", "title": "Booking.com Startup Programme",
            "value": "EUR 50 000-100 000"}),
        );
        let said = named
            .clone()
            .leading_to("https://www.booking.com/startups".into());
        assert_eq!((&said.title, &said.value), (&named.title, &named.value));
    }

    #[test]
    fn what_its_own_page_says_counts_as_far_as_it_is_about_it() {
        let page = |v: Value| parse(&v, "2026-12-22");
        let first = page(json!({"verdict": "open", "title": "First", "only_for": [["woman"]]}));
        let asking = |verdict: &str, asks: &str, only_for: Value, dated: bool| {
            let mut own = page(json!({"verdict": verdict, "title": "Own", "only_for": only_for}));
            own.asks_for = asks.into();
            let said = first
                .clone()
                .leading_to("https://fund.example/apply".into());
            both(&first, said, own, dated)
        };
        // It is open: the find leads there, and what it says itself counts.
        let c = asking("open", "", json!([["youth"]]), false);
        assert_eq!((c.title.as_str(), c.own_page.is_some()), ("Own", true));
        assert_eq!(c.only_for, Some(OnlyFor::group("youth")));
        let c = asking("open", "", json!([]), false);
        assert_eq!(c.only_for, Some(OnlyFor::group("woman")));
        // It has closed: an earlier round when we have a date still ahead, the end of it when not.
        assert_eq!(asking("closed", "", json!([]), true), first);
        assert_eq!(
            asking("closed", "", json!([]), false).verdict,
            Verdict::Closed
        );
        // It says nothing about when, but only it says who it is for.
        let c = asking("unclear", "", json!([["youth"]]), false);
        assert_eq!((c.verdict, c.own_page.is_some()), (Verdict::Open, false));
        assert_eq!(c.only_for, Some(OnlyFor::group("youth")));
        // That it names nobody doesn't open it to everyone.
        let silent = Check {
            only_for: None,
            ..first.clone()
        };
        let own = page(json!({"verdict": "unclear", "only_for": []}));
        assert_eq!(both(&silent, silent.clone(), own, false).only_for, None);
        // What it demands counts too, unless it is about something else.
        for (verdict, counts) in [
            ("open", true),
            ("unclear", true),
            ("closed", true),
            ("different", false),
        ] {
            let c = asking(verdict, "R1 million in yearly revenue", json!([]), true);
            assert_eq!(!c.asks_for.is_empty(), counts, "{verdict}");
        }
        assert_eq!(asking("different", "", json!([["youth"]]), true), first);
    }

    #[test]
    fn apply_only_overwrites_with_real_values() {
        let mut o = Opportunity {
            title: "Old".into(),
            value: "R1".into(),
            deadline: Some("2027-01-01".into()),
            ..Default::default()
        };
        let c = parse(
            &json!({"verdict": "open", "deadline": "2027-02-02", "value": "unknown", "title": "New title"}),
            "2026-11-26",
        );
        apply(&mut o, &c);
        assert_eq!(o.title, "New title");
        assert_eq!(o.value, "R1", "a placeholder never overwrites");
        assert_eq!(o.deadline.as_deref(), Some("2027-02-02"));

        // `null` doesn't open to everyone what the review found to be for some; an empty list does.
        o.only_for = OnlyFor::group("woman");
        for (answer, want) in [
            (json!(null), OnlyFor::group("woman")),
            (json!([]), OnlyFor::default()),
        ] {
            let check = parse(
                &json!({"verdict": "open", "only_for": answer}),
                "2026-11-26",
            );
            apply(&mut o, &check);
            assert_eq!(o.only_for, want);
        }
    }

    #[test]
    fn request_carries_today_and_page() {
        let o = Opportunity {
            url: "https://x.org/a".into(),
            title: "T".into(),
            ..Default::default()
        };
        let r = request(
            "2026-11-26",
            &Profile {
                headline: "Chef".into(),
                location: "Cape Town".into(),
                ..Default::default()
            },
            &o,
            "Page",
            "Body text",
            &[],
        );
        let user = match &r.user[0] {
            deepseek::Part::Text(t) => t.clone(),
            _ => String::new(),
        };
        assert_eq!(r.stage, "verify");
        assert!(r.system.contains("json"));
        assert!(user.starts_with("Today is 2026-11-26. It's for: Chef, Cape Town."));
        assert!(user.contains("Deadline: unknown"));
        assert!(user.contains("\"\"\"\nBody text\n\"\"\""));
    }
}
