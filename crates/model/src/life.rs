//! Individuals: who an account is for, what a person can look for, and the guide built for them.
//!
//! The business lists stay in the crate root, untouched. [`Audience`] is how shared code picks the
//! right list, so nothing else has to ask "is this a person?".

use serde::{Deserialize, Serialize};
use serde_json::{Value, json};

use crate::text::{squash, truncate};
use crate::{
    OPPORTUNITY_TYPES, REACH, STAGES, Source, date, is_opportunity_type, is_stage, one_of,
};

/// Who an account is for. Chosen at sign-up and never changed. It travels inside
/// [`crate::Profile`], so whatever is handed a profile knows which words and which lists to use.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum Audience {
    #[default]
    Business,
    Individual,
}

impl Audience {
    /// As stored in `users.kind` and sent by the API.
    pub fn id(self) -> &'static str {
        match self {
            Audience::Business => "business",
            Audience::Individual => "individual",
        }
    }

    pub fn parse(s: &str) -> Option<Audience> {
        [Audience::Business, Audience::Individual]
            .into_iter()
            .find(|a| a.id() == s)
    }

    /// For `skip_serializing_if`: a business profile's JSON never mentions a kind.
    pub fn is_business(&self) -> bool {
        *self == Audience::Business
    }

    pub fn is_type(self, id: &str) -> bool {
        match self {
            Audience::Business => is_opportunity_type(id),
            Audience::Individual => LIFE_AREAS.iter().any(|a| a.id == id),
        }
    }

    pub fn type_label(self, id: &str) -> &'static str {
        match self {
            Audience::Business => crate::opportunity_type_label(id),
            Audience::Individual => LIFE_AREAS
                .iter()
                .find(|a| a.id == id)
                .map_or("Worth a look", |a| a.label),
        }
    }

    pub fn is_stage(self, id: &str) -> bool {
        match self {
            Audience::Business => is_stage(id),
            Audience::Individual => LIFE_STAGES.iter().any(|s| s.id == id),
        }
    }

    /// The stage as prompts say it, or "" when unknown.
    pub fn stage_words(self, id: &str) -> &'static str {
        match self {
            Audience::Business => STAGES.iter().find(|(s, _)| *s == id).map_or("", |s| s.1),
            Audience::Individual => life_stage(id).map_or("", |s| s.words),
        }
    }

    /// The focus areas as prompts list them, one per line.
    pub fn types_block(self) -> String {
        let line = |id: &str, label: &str, hint: &str| format!("- {id}: {label} ({hint})");
        let lines: Vec<String> = match self {
            Audience::Business => OPPORTUNITY_TYPES
                .iter()
                .map(|t| line(t.id, t.label, t.hint))
                .collect(),
            Audience::Individual => LIFE_AREAS
                .iter()
                .map(|a| line(a.id, a.label, a.hint))
                .collect(),
        };
        lines.join("\n")
    }
}

// ---------------------------------------------------------------------------------------------
// Taxonomy
// ---------------------------------------------------------------------------------------------

/// Headings the focus areas are shown under: (id, label). Never stored.
pub const LIFE_HEADINGS: &[(&str, &str)] = &[
    ("venture", "For what you’re building"),
    ("career", "For work and study"),
    ("everyday", "For everyday life"),
];

/// A focus area for an individual. Ids are stored in the database: never rename or reuse one. None
/// but "other" is also a business id, so an item's category says whose list it came from.
#[derive(Clone, Copy, Debug, Serialize)]
pub struct LifeArea {
    pub id: &'static str,
    pub label: &'static str,
    /// What it covers, for the form and for the prompts.
    pub hint: &'static str,
    /// On filter chips.
    pub short: &'static str,
    /// A [`LIFE_HEADINGS`] id; "" for "other", which is never offered as a choice.
    pub heading: &'static str,
}

const fn area(
    heading: &'static str,
    id: &'static str,
    label: &'static str,
    short: &'static str,
    hint: &'static str,
) -> LifeArea {
    LifeArea {
        id,
        label,
        hint,
        short,
        heading,
    }
}

#[rustfmt::skip]
pub const LIFE_AREAS: &[LifeArea] = &[
    area("venture", "backing", "Grants & backers", "Grants", "Grants, competitions and investors for an idea or a young company"),
    area("venture", "programmes", "Programmes", "Programmes", "Accelerators, incubators, fellowships, mentors and pitch events"),
    area("venture", "tools", "Free tools", "Free tools", "Cloud credits, software and workspace that builders get free"),
    area("venture", "customers", "New customers", "Customers", "Pilots, small tenders and buyers who take on new suppliers"),
    area("career", "work", "Jobs & side work", "Jobs", "Roles, contracts, freelance briefs and part-time work"),
    area("career", "study", "Study & bursaries", "Study", "Bursaries, scholarships, learnerships and short courses, for you or your family"),
    area("everyday", "claims", "Money to claim", "Claims", "Refunds, rebates, public grants and benefits you may be owed"),
    area("everyday", "home", "Home & energy", "Home", "Housing help, rates rebates, solar and electricity schemes"),
    area("everyday", "health", "Health & care", "Health", "Free check-ups, clinics and support for carers"),
    area("everyday", "community", "Community", "Community", "Volunteering, clubs, arts, sport and small grants for local projects"),
    area("", "other", "Worth a look", "Worth a look", "Anything else worth acting on"),
];

/// Where a person is, in building something or in life. Ids are stored in the database.
#[derive(Clone, Copy, Debug)]
pub struct LifeStage {
    pub id: &'static str,
    pub label: &'static str,
    pub hint: &'static str,
    /// In prompts, about them.
    pub words: &'static str,
    /// The focus areas ticked for them to start with.
    pub focus: &'static [&'static str],
    /// The [`LIFE_HEADINGS`] in the order they matter at this stage.
    pub headings: [&'static str; 3],
    /// Building something new: they start out looking everywhere, their guide starts with funds and
    /// programmes, and their page is about their field.
    pub founder: bool,
}

const BUILDING: [&str; 3] = ["venture", "career", "everyday"];
const WORKING: [&str; 3] = ["career", "everyday", "venture"];
const LIVING: [&str; 3] = ["everyday", "career", "venture"];

#[rustfmt::skip]
pub const LIFE_STAGES: &[LifeStage] = &[
    LifeStage { id: "idea", label: "Working on an idea", hint: "Nights and weekends, nothing sold yet", words: "working on an idea in their own time, nothing sold yet", focus: &["backing", "programmes", "tools"], headings: BUILDING, founder: true },
    LifeStage { id: "building", label: "Building a startup", hint: "There’s a product, or people trying it", words: "building a startup, with a product or first users", focus: &["customers", "backing", "programmes", "tools"], headings: BUILDING, founder: true },
    LifeStage { id: "raising", label: "Raising money for a startup", hint: "Talking to investors, or applying for startup funding", words: "raising money for a startup", focus: &["backing", "programmes", "customers"], headings: BUILDING, founder: true },
    LifeStage { id: "self", label: "Working for myself", hint: "Freelance, consulting, a trade or a side business", words: "self-employed: freelance, consulting, a trade or a side business", focus: &["customers", "work", "claims"], headings: BUILDING, founder: false },
    LifeStage { id: "job", label: "In a job", hint: "Full-time, part-time or shifts", words: "employed", focus: &["work", "study", "claims"], headings: WORKING, founder: false },
    LifeStage { id: "jobseeking", label: "Looking for work", hint: "Between jobs, or after your first", words: "looking for work", focus: &["work", "study", "claims"], headings: WORKING, founder: false },
    LifeStage { id: "studying", label: "Studying", hint: "College, university or training", words: "studying", focus: &["study", "work", "community"], headings: WORKING, founder: false },
    LifeStage { id: "caring", label: "Looking after family", hint: "Raising children or caring for someone", words: "looking after family at home", focus: &["claims", "study", "health", "home"], headings: LIVING, founder: false },
    LifeStage { id: "retired", label: "Retired", hint: "Or nearly there", words: "retired, or nearly", focus: &["claims", "health", "home", "community"], headings: LIVING, founder: false },
];

pub fn life_stage(id: &str) -> Option<&'static LifeStage> {
    LIFE_STAGES.iter().find(|s| s.id == id)
}

/// How far to look, in a person's words. The ids are the business ones ([`REACH`]).
pub const LIFE_REACH: &[(&str, &str)] = &[
    ("local", "Near me"),
    ("national", "Across the country"),
    ("international", "Anywhere"),
];

/// Where a person's reach starts: programmes for founders cross borders, most others don't.
pub fn first_reach(stage: &str) -> &'static str {
    if life_stage(stage).is_some_and(|s| s.founder) {
        "international"
    } else {
        "national"
    }
}

/// The focus areas ticked to begin with for a stage; a broad mix when the stage is unknown.
pub fn suggested(stage: &str) -> &'static [&'static str] {
    life_stage(stage).map_or(&["work", "study", "claims", "community"], |s| s.focus)
}

// ---------------------------------------------------------------------------------------------
// Where they are
// ---------------------------------------------------------------------------------------------

/// South Africa and its provinces, as people write them.
pub const SOUTH_AFRICA: &[&str] = &[
    "south africa",
    "rsa",
    "mzansi",
    "gauteng",
    "western cape",
    "eastern cape",
    "northern cape",
    "kwazulu natal",
    "kzn",
    "limpopo",
    "mpumalanga",
    "free state",
];

/// Its larger places, which many people type alone. Not East London, George or Bethlehem: those
/// are elsewhere too, so the form asks for the country.
pub const TOWNS: &[&str] = &[
    "johannesburg",
    "joburg",
    "jozi",
    "soweto",
    "pretoria",
    "tshwane",
    "cape town",
    "durban",
    "ethekwini",
    "gqeberha",
    "port elizabeth",
    "bloemfontein",
    "polokwane",
    "mbombela",
    "nelspruit",
    "kimberley",
    "rustenburg",
    "pietermaritzburg",
    "stellenbosch",
    "khayelitsha",
    "tembisa",
    "midrand",
    "sandton",
    "mthatha",
    "randburg",
    "roodepoort",
    "centurion",
    "kempton park",
    "benoni",
    "boksburg",
    "germiston",
    "krugersdorp",
    "vereeniging",
    "vanderbijlpark",
    "emalahleni",
    "witbank",
    "secunda",
    "potchefstroom",
    "klerksdorp",
    "mahikeng",
    "mdantsane",
    "botshabelo",
    "tzaneen",
    "welkom",
    "upington",
    "richards bay",
    "umlazi",
    "umhlanga",
    "mamelodi",
    "soshanguve",
    "katlehong",
    "mitchells plain",
    "bellville",
    "somerset west",
    "paarl",
    "makhanda",
    "knysna",
];

/// What may follow one of [`TOWNS`] and still be South Africa. Alone these say too little: other
/// countries have a north west, too.
const AFTER_TOWN: &[&str] = &[
    "north west",
    "sa",
    "za",
    "gp",
    "wc",
    "ec",
    "nc",
    "nw",
    "fs",
    "lp",
    "mp",
];

/// True for a place in South Africa: named so, in one of its provinces, or one of its larger
/// places with no other country after it. "Umlazi, Durban" is, "Kimberley, Canada" isn't. The form
/// follows the same rule with the same lists.
pub fn in_south_africa(location: &str) -> bool {
    let words = |text: &str| -> String {
        let words = text.split(|c: char| !c.is_alphanumeric());
        let words = words.filter(|w| !w.is_empty()).map(str::to_lowercase);
        words.collect::<Vec<_>>().join(" ")
    };
    let flat = format!(" {} ", words(location));
    let has = |list: &[&str]| list.iter().any(|p| flat.contains(&format!(" {p} ")));
    let last = words(location.rsplit(',').next().unwrap_or(""));
    let ends_here = !location.contains(',')
        || TOWNS.contains(&last.as_str())
        || AFTER_TOWN.contains(&last.as_str());
    has(SOUTH_AFRICA) || (has(TOWNS) && ends_here)
}

// ---------------------------------------------------------------------------------------------
// Eligibility
// ---------------------------------------------------------------------------------------------

/// A group some programmes are limited to. People may tick the ones that apply to them.
#[derive(Clone, Copy, Debug)]
pub struct Fact {
    pub id: &'static str,
    /// Label and hint on the form, in South Africa.
    pub here: (&'static str, &'static str),
    /// The same anywhere else.
    pub elsewhere: (&'static str, &'static str),
    /// Special personal information in law (race, health). It only decides what is kept: a tick
    /// here never causes a search.
    pub special: bool,
    /// How prompts describe a page limited to this group. Says nothing about any person.
    pub limits: &'static str,
}

const SENIOR: (&str, &str) = (
    "60 or older",
    "Older persons’ grants, rebates and concessions",
);
const WOMAN: (&str, &str) = (
    "Woman",
    "Programmes for women, and for businesses women own",
);
const DISABILITY: (&str, &str) = (
    "Living with a disability",
    "Programmes, equipment and tax relief for people with disabilities",
);

#[rustfmt::skip]
pub const FACTS: &[Fact] = &[
    Fact { id: "youth", special: false, limits: "young people only, whatever the exact ages (18 to 35, under 30)",
        here: ("Under 35", "Youth grants, learnerships and first-job programmes mostly stop at 34 or 35"),
        elsewhere: ("Under 35", "Youth programmes often stop somewhere between 25 and 35") },
    Fact { id: "senior", special: false, limits: "older people only, whatever the exact age (over 60, pensioners)",
        here: SENIOR, elsewhere: SENIOR },
    Fact { id: "woman", special: false, limits: "women only, or businesses owned by women",
        here: WOMAN, elsewhere: WOMAN },
    Fact { id: "equity", special: true, limits: "Black people or Black-owned businesses only (B-BBEE), or another under-represented ethnic group",
        here: ("African, Coloured or Indian (B\u{2011}BBEE)", "For South African citizens, as the B\u{2011}BBEE Act defines it"),
        elsewhere: ("From an under-represented group", "Programmes for groups that have been shut out before") },
    Fact { id: "disability", special: true, limits: "people with a disability only",
        here: DISABILITY, elsewhere: DISABILITY },
    Fact { id: "township_or_rural", special: false, limits: "people or businesses in townships, villages or rural areas only",
        here: ("Living in a township or rural area", "Programmes for townships, villages and small towns"),
        elsewhere: ("Living in a rural or low-income area", "Programmes for places with fewer services") },
    Fact { id: "income", special: false, limits: "people or households under an income limit only",
        here: ("Household income under R350\u{a0}000 a year", "Before tax, everyone at home together. Bursaries and housing help use limits like this"),
        elsewhere: ("On a lower income", "Bursaries and help with an income limit") },
];

fn is_fact(id: &str) -> bool {
    FACTS.iter().any(|f| f.id == id)
}

/// Known group ids only, each once.
fn known_facts<S: AsRef<str>>(ids: &[S]) -> Vec<String> {
    let mut out: Vec<String> = Vec::new();
    for id in ids {
        let id = id.as_ref().trim().to_ascii_lowercase();
        if is_fact(&id) && !out.contains(&id) {
            out.push(id);
        }
    }
    out
}

/// The groups a person ticked. They stay in `profile_json` and are compared in this process: they
/// never enter a prompt, a search, an email or a log. `Debug` says how many, never which.
#[derive(Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(transparent)]
pub struct Facts(Vec<String>);

impl std::fmt::Debug for Facts {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        write!(f, "Facts({} ticked)", self.0.len())
    }
}

impl Facts {
    pub fn new<S: AsRef<str>>(ids: &[S]) -> Facts {
        Facts(known_facts(ids))
    }

    pub fn has(&self, id: &str) -> bool {
        self.0.iter().any(|f| f == id)
    }

    /// The ticks that aren't special personal information (race, disability).
    pub fn without_special(&self) -> Facts {
        let special = |id: &String| FACTS.iter().any(|f| f.id == *id && f.special);
        Facts(self.0.iter().filter(|id| !special(id)).cloned().collect())
    }

    pub fn ids(&self) -> &[String] {
        &self.0
    }
}

/// Who a page turns everyone else away from: alternatives, each a set of [`FACTS`] ids that must
/// all apply. `[["youth"], ["woman"]]` is "youth or women"; `[["equity", "woman"]]` is "Black
/// women". Empty: anyone may apply. What only a group's search found gets that group, so it goes
/// with the tick that brought it in.
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(transparent)]
pub struct OnlyFor(Vec<Vec<String>>);

/// How an item's limits compare with what a person ticked.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Fit {
    /// Anyone may apply.
    Open,
    /// Limited, and they ticked everything one of the alternatives needs.
    Yours,
    /// Limited, and they haven't told us about any group. Left out, and counted.
    Unsaid,
    /// Limited to groups they didn't tick. Left out.
    NotYours,
}

impl OnlyFor {
    /// From `[["youth"], ["equity", "woman"]]`, or a plain list, whose entries are alternatives.
    /// A limit we don't ask about (citizens, matric) is dropped: the card's text says it. When that
    /// empties an alternative, someone we can't rule out may apply, so the item is open to all.
    pub fn from_json(v: &Value) -> OnlyFor {
        let one = |v: &Value| -> Option<Vec<String>> {
            match v {
                Value::String(s) if !s.trim().is_empty() => Some(vec![s.clone()]),
                Value::Array(a) if !a.is_empty() => Some(
                    a.iter()
                        .filter_map(|x| x.as_str().map(str::to_string))
                        .collect(),
                ),
                _ => None,
            }
        };
        let sets = v
            .as_array()
            .map(|a| a.iter().filter_map(one).collect())
            .unwrap_or_default();
        OnlyFor(sets).sanitized()
    }

    /// Limited to one group.
    pub fn group(id: &str) -> OnlyFor {
        OnlyFor(vec![vec![id.to_string()]]).sanitized()
    }

    pub fn is_empty(&self) -> bool {
        self.0.is_empty()
    }

    /// Without one group. An alternative that asked for nothing else opens the item to all.
    pub fn without(mut self, id: &str) -> OnlyFor {
        for set in &mut self.0 {
            set.retain(|x| x != id);
        }
        self.sanitized()
    }

    pub(crate) fn sanitized(self) -> OnlyFor {
        let mut out: Vec<Vec<String>> = Vec::new();
        for set in &self.0 {
            let mut set = known_facts(set);
            if set.is_empty() {
                return OnlyFor::default();
            }
            set.sort();
            if !out.contains(&set) && out.len() < FACTS.len() {
                out.push(set);
            }
        }
        OnlyFor(out)
    }

    /// `ticks`: `None` while the person hasn't chosen to say.
    pub fn fit(&self, ticks: Option<&Facts>) -> Fit {
        match ticks {
            _ if self.is_empty() => Fit::Open,
            None => Fit::Unsaid,
            Some(t) if self.0.iter().any(|set| set.iter().all(|id| t.has(id))) => Fit::Yours,
            Some(_) => Fit::NotYours,
        }
    }
}

// ---------------------------------------------------------------------------------------------
// The guide
// ---------------------------------------------------------------------------------------------

/// What stays useful around a person when calls close: who to go back to, what follows a rule and
/// which dates matter. Every item comes from a page we read. The individual's counterpart of
/// [`crate::Intel`], built once the profile is confirmed.
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct Guide {
    pub people: Vec<Helper>,
    pub claims: Vec<Claim>,
    pub dates: Vec<KeyDate>,
    /// Unix seconds; 0 until the first build.
    pub updated_at: i64,
}

/// An organisation or person to go back to.
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct Helper {
    /// As its source names it.
    pub name: String,
    /// What people call it, for the chart: at most 20 characters.
    pub short: String,
    /// What it is, in a few words: "Public fund, Gauteng", "Free advice office".
    pub kind: String,
    /// "now", "next" or "later": when to approach it (the bullseye's rings).
    pub when: String,
    /// What it does and for whom, in the page's own terms.
    pub summary: String,
    /// The first step.
    pub start: String,
    #[serde(skip_serializing_if = "OnlyFor::is_empty")]
    pub only_for: OnlyFor,
    pub source: Source,
}

/// Money or help that follows a rule: meet it and it's yours.
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct Claim {
    pub title: String,
    /// What it is worth as the page states it, or "".
    pub value: String,
    /// The rule in the page's terms: "For homeowners over 60". Never "you qualify".
    pub who: String,
    pub summary: String,
    /// The first step, on the official page or at the counter.
    pub how: String,
    #[serde(skip_serializing_if = "OnlyFor::is_empty")]
    pub only_for: OnlyFor,
    pub source: Source,
}

/// A date that matters to them.
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct KeyDate {
    pub title: String,
    /// "opens", "closes", "due", "happens" or "rule".
    pub kind: String,
    /// YYYY-MM-DD, or none while this year's isn't announced.
    pub date: Option<String>,
    /// When it was last time, YYYY-MM-DD. An item needs this or `date`.
    pub last: Option<String>,
    pub place: String,
    pub summary: String,
    #[serde(skip_serializing_if = "OnlyFor::is_empty")]
    pub only_for: OnlyFor,
    pub source: Source,
}

fn line(s: &str, max: usize) -> String {
    truncate(&squash(s), max)
}

/// Checked items, the first of each title and kind: a programme opens and closes under one title.
fn checked<T>(
    items: Vec<T>,
    key: impl Fn(&T) -> [&str; 2],
    check: impl Fn(T) -> Option<T>,
) -> Vec<T> {
    let mut seen: Vec<[String; 2]> = Vec::new();
    items
        .into_iter()
        .filter_map(check)
        .filter(|item| {
            let key = key(item).map(str::to_lowercase);
            let new = !key[0].is_empty() && !seen.contains(&key);
            seen.push(key);
            new
        })
        .collect()
}

impl Guide {
    /// At most this many people per ring: more would make the chart's labels collide.
    const RINGS: [(&str, usize); 3] = [("now", 3), ("next", 3), ("later", 2)];
    const CLAIMS: usize = 8;
    const DATES: usize = 10;

    /// The same guide with every item checked: unsourced and undated items dropped, text trimmed
    /// and capped, enums normalised, repeats removed. Apply to everything the engine produces
    /// before storing it. Lists are cut to length in [`Guide::view`], after limited items are out.
    pub fn sanitized(self) -> Guide {
        let ymd = |d: Option<String>| d.as_deref().and_then(date::ymd_prefix);
        let mut people = checked(
            self.people,
            |x: &Helper| [&x.name, ""],
            |mut x| {
                x.source = x.source.clean()?;
                x.name = line(&x.name, 100);
                x.short = line(
                    if x.short.trim().is_empty() {
                        &x.name
                    } else {
                        &x.short
                    },
                    20,
                );
                x.kind = line(&x.kind, 60);
                x.when = one_of(&x.when, &["now", "next", "later"], "next");
                x.summary = line(&x.summary, 300);
                x.start = line(&x.start, 200);
                x.only_for = x.only_for.sanitized();
                Some(x)
            },
        );
        let ring = |when: &str| Guide::RINGS.iter().position(|(r, _)| *r == when);
        people.sort_by_key(|p| ring(&p.when));
        let claims = checked(
            self.claims,
            |x: &Claim| [&x.title, ""],
            |mut x| {
                x.source = x.source.clean()?;
                x.title = line(&x.title, 140);
                x.value = line(&x.value, 60);
                x.who = line(&x.who, 200);
                x.summary = line(&x.summary, 400);
                x.how = line(&x.how, 200);
                x.only_for = x.only_for.sanitized();
                Some(x)
            },
        );
        let mut dates = checked(
            self.dates,
            |x: &KeyDate| [&x.title, &x.kind],
            |mut x| {
                x.source = x.source.clean()?;
                x.title = line(&x.title, 140);
                x.kind = one_of(
                    &x.kind,
                    &["opens", "closes", "due", "happens", "rule"],
                    "due",
                );
                x.date = ymd(x.date);
                x.last = ymd(x.last);
                // A changed rule without its date is news, not a date to keep.
                if x.date.is_none() && (x.last.is_none() || x.kind == "rule") {
                    return None;
                }
                x.place = line(&x.place, 100);
                x.summary = line(&x.summary, 300);
                x.only_for = x.only_for.sanitized();
                Some(x)
            },
        );
        // Soonest first; not announced yet goes last.
        dates.sort_by(|a, b| {
            (a.date.is_none(), &a.date, &a.last).cmp(&(b.date.is_none(), &b.date, &b.last))
        });
        Guide {
            people,
            claims,
            dates,
            updated_at: self.updated_at.max(0),
        }
    }

    pub fn is_empty(&self) -> bool {
        self.people.is_empty() && self.claims.is_empty() && self.dates.is_empty()
    }

    /// What to show `today`, and how many items were left out because the person hasn't said which
    /// groups apply. Past dates go, then items for other groups, then what is over each list's
    /// length. Applied on every read, so changed ticks take effect at once and nothing goes stale.
    pub fn view(mut self, today: &str, ticks: Option<&Facts>) -> (Guide, usize) {
        let mut unsaid = 0;
        let mut keep = |limits: &OnlyFor| match limits.fit(ticks) {
            Fit::Open | Fit::Yours => true,
            Fit::Unsaid => {
                unsaid += 1;
                false
            }
            Fit::NotYours => false,
        };
        self.dates
            .retain(|d| d.date.as_deref().is_none_or(|x| x >= today) && keep(&d.only_for));
        self.people.retain(|p| keep(&p.only_for));
        self.claims.retain(|c| keep(&c.only_for));
        let mut room = Guide::RINGS;
        self.people.retain(|p| {
            room.iter_mut()
                .find(|(ring, left)| *ring == p.when && *left > 0)
                .map(|(_, left)| *left -= 1)
                .is_some()
        });
        self.claims.truncate(Guide::CLAIMS);
        self.dates.truncate(Guide::DATES);
        // Matching is done, so who an item is limited to stays on the server.
        for limits in (self.people.iter_mut().map(|x| &mut x.only_for))
            .chain(self.claims.iter_mut().map(|x| &mut x.only_for))
            .chain(self.dates.iter_mut().map(|x| &mut x.only_for))
        {
            *limits = OnlyFor::default();
        }
        (self, unsaid)
    }
}

/// The `individual` object of GET /api/meta.
pub(crate) fn meta_json() -> Value {
    let pairs = |list: &[(&str, &str)]| -> Vec<Value> {
        list.iter()
            .map(|(id, label)| json!({ "id": id, "label": label }))
            .collect()
    };
    let words = |(label, hint): (&str, &str)| json!({ "label": label, "hint": hint });
    debug_assert!(LIFE_REACH.iter().map(|r| r.0).eq(REACH.iter().map(|r| r.0)));
    json!({
        "headings": pairs(LIFE_HEADINGS),
        "focus_areas": LIFE_AREAS,
        "stages": LIFE_STAGES.iter().map(|s| json!({
            "id": s.id, "label": s.label, "hint": s.hint, "focus": s.focus,
            "headings": s.headings, "founder": s.founder,
        })).collect::<Vec<_>>(),
        "no_stage": suggested(""),
        "reach": pairs(LIFE_REACH),
        "facts": FACTS.iter().map(|f| json!({
            "id": f.id, "south_africa": words(f.here), "elsewhere": words(f.elsewhere),
        })).collect::<Vec<_>>(),
        "places": { "south_africa": SOUTH_AFRICA, "towns": TOWNS, "after_town": AFTER_TOWN },
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{Opportunity, Profile};

    fn src() -> Source {
        Source {
            url: "https://fund.example/apply".into(),
            title: "Apply".into(),
            date: None,
        }
    }

    fn limits(sets: &[&[&str]]) -> OnlyFor {
        OnlyFor(
            sets.iter()
                .map(|s| s.iter().map(|x| x.to_string()).collect())
                .collect(),
        )
    }

    #[test]
    fn places_in_south_africa() {
        for p in [
            "Soweto",
            "Gqeberha, Eastern Cape",
            "Durban, South Africa",
            "KwaZulu-Natal",
            "Umlazi, Durban",
            "Umlazi Durban",
            "Soweto, Johannesburg",
            "Khayelitsha, Cape Town",
            "Rustenburg, North West",
            "Pretoria, GP",
            "Cape Town, SA",
        ] {
            assert!(in_south_africa(p), "{p}");
        }
        for p in [
            "East London, United Kingdom",
            "London",
            "Kimberley, Canada",
            "Kimberley, BC",
            "Bethlehem",
            "Berlin",
            "",
        ] {
            assert!(!in_south_africa(p), "{p}");
        }
    }

    /// The dev mock (`web/dev/mock_api.py`) reads this file, so its lists can't drift from these.
    /// `GOLDEN=record cargo test -p model` rewrites it.
    #[test]
    fn the_dev_mock_has_the_same_lists() {
        let path = concat!(env!("CARGO_MANIFEST_DIR"), "/../../web/dev/individual.json");
        let ours = meta_json();
        if std::env::var("GOLDEN").is_ok_and(|v| v == "record") {
            let text = serde_json::to_string_pretty(&ours).unwrap();
            std::fs::write(path, text + "\n").unwrap();
        }
        let theirs: Value = serde_json::from_str(&std::fs::read_to_string(path).unwrap()).unwrap();
        assert_eq!(theirs, ours);
    }

    #[test]
    fn every_id_is_unique_plain_and_points_somewhere() {
        let areas: Vec<&str> = LIFE_AREAS.iter().map(|a| a.id).collect();
        let stages: Vec<&str> = LIFE_STAGES.iter().map(|s| s.id).collect();
        let facts: Vec<&str> = FACTS.iter().map(|f| f.id).collect();
        let headings: Vec<&str> = LIFE_HEADINGS.iter().map(|h| h.0).collect();
        for h in &headings {
            assert!(
                !areas.contains(h) && !stages.contains(h),
                "{h} means two things"
            );
        }
        for list in [&areas, &stages, &facts] {
            for (i, id) in list.iter().enumerate() {
                let plain = |b: u8| b.is_ascii_lowercase() || b == b'_';
                assert!(id.bytes().all(plain), "{id}");
                assert!(!list[..i].contains(id), "{id} twice");
            }
        }
        for a in LIFE_AREAS.iter().filter(|a| a.id != "other") {
            assert!(headings.contains(&a.heading), "{}", a.id);
            assert!(
                !crate::is_opportunity_type(a.id),
                "{} is a business id",
                a.id
            );
        }
        for s in LIFE_STAGES {
            assert!((3..=4).contains(&s.focus.len()), "{}", s.id);
            assert!(s.focus.iter().all(|a| areas.contains(a)), "{}", s.id);
            assert!(s.headings.iter().all(|h| headings.contains(h)), "{}", s.id);
            assert!(!crate::is_stage(s.id), "{} is a business stage", s.id);
        }
        assert!(LIFE_REACH.iter().all(|r| crate::is_reach(r.0)));
        assert_eq!(
            (first_reach("idea"), first_reach("retired")),
            ("international", "national")
        );
        assert_eq!(first_reach(""), "national");
    }

    #[test]
    fn a_profile_is_cleaned_with_its_own_lists() {
        let raw = Profile {
            kind: Audience::Individual,
            stage: "self".into(),
            reach: "international".into(),
            seeking: vec!["claims".into(), "sales".into(), "backing".into()],
            registered: Some(false),
            facts: Some(Facts(vec![
                "youth".into(),
                "nonsense".into(),
                "youth".into(),
            ])),
            ..Default::default()
        };
        let p = raw.clone().sanitized();
        assert_eq!(
            (p.stage.as_str(), p.reach.as_str()),
            ("self", "international")
        );
        assert_eq!(p.seeking, ["claims", "backing"]);
        assert_eq!(p.registered, Some(false));
        assert_eq!(p.facts.unwrap().ids(), ["youth"]);
        let b = Profile {
            kind: Audience::Business,
            ..raw
        }
        .sanitized();
        assert_eq!((b.stage.as_str(), b.reach.as_str()), ("", "international"));
        assert_eq!(b.seeking, ["sales"]);
        assert!(
            b.facts.is_none() && b.registered.is_none(),
            "not asked of a business"
        );
    }

    #[test]
    fn a_business_profile_never_mentions_the_new_fields() {
        let json = serde_json::to_string(&Profile::default()).unwrap();
        for field in ["kind", "facts", "registered"] {
            assert!(!json.contains(field), "{json}");
        }
        let p: Profile = serde_json::from_str(r#"{"headline":"x"}"#).unwrap();
        assert_eq!(p.kind, Audience::Business);
        let me = Profile {
            kind: Audience::Individual,
            facts: Some(Facts::new(&["woman"])),
            ..Default::default()
        };
        let json = serde_json::to_string(&me).unwrap();
        assert!(json.contains(r#""kind":"individual""#) && json.contains(r#""facts":["woman"]"#));
        assert_eq!(serde_json::from_str::<Profile>(&json).unwrap(), me);
        assert!(
            !format!("{me:?}").contains("woman"),
            "ticks never reach a log"
        );
        for (body, want) in [
            (r#"{"facts":null}"#, None),
            (r#"{"facts":[]}"#, Some(Facts::default())),
        ] {
            assert_eq!(
                serde_json::from_str::<Profile>(body).unwrap().facts,
                want,
                "{body}"
            );
        }
    }

    #[test]
    fn opportunities_keep_ids_of_either_list() {
        for (id, want) in [("home", "home"), ("sales", "sales"), ("bogus", "other")] {
            let o = Opportunity {
                url: "https://x.example/a".into(),
                title: "T".into(),
                category: id.into(),
                ..Default::default()
            };
            let o = o.sanitized("2026-12-22").unwrap();
            assert_eq!(o.category, want);
            assert!(!serde_json::to_string(&o).unwrap().contains("only_for"));
        }
    }

    #[test]
    fn limits_are_read_generously() {
        let read = |s: &str| OnlyFor::from_json(&serde_json::from_str(s).unwrap());
        assert_eq!(
            read(r#"[["equity","woman"]]"#),
            limits(&[&["equity", "woman"]])
        );
        assert_eq!(
            read(r#"[["Youth"],["woman"],["youth"]]"#),
            limits(&[&["youth"], &["woman"]])
        );
        assert_eq!(
            read(r#"["youth","woman"]"#),
            limits(&[&["youth"], &["woman"]])
        );
        assert_eq!(
            read(r#"[["youth","citizen"]]"#),
            limits(&[&["youth"]]),
            "the card says the rest"
        );
        for open in [
            r#"[["youth"],["citizen"]]"#,
            r#"[["citizen"]]"#,
            "[]",
            "[[]]",
            r#""youth""#,
            "null",
            r#"[3]"#,
        ] {
            assert!(read(open).is_empty(), "{open}");
        }
    }

    #[test]
    fn ticks_decide_what_is_kept() {
        let either = limits(&[&["youth"], &["woman"]]);
        let both = limits(&[&["equity", "woman"]]);
        let ticks = |ids: &[&str]| Some(Facts::new(ids));
        for (limit, who, want) in [
            (OnlyFor::default(), None, Fit::Open),
            (OnlyFor::default(), ticks(&[]), Fit::Open),
            (either.clone(), None, Fit::Unsaid),
            (either.clone(), ticks(&[]), Fit::NotYours),
            (either.clone(), ticks(&["woman"]), Fit::Yours),
            (either, ticks(&["senior"]), Fit::NotYours),
            (both.clone(), ticks(&["woman"]), Fit::NotYours),
            (both, ticks(&["woman", "equity", "youth"]), Fit::Yours),
        ] {
            assert_eq!(limit.fit(who.as_ref()), want, "{limit:?} {who:?}");
        }
    }

    #[test]
    fn a_find_knows_who_may_have_it() {
        let find = |category: &str, only: &[&[&str]]| Opportunity {
            category: category.into(),
            only_for: limits(only),
            ..Default::default()
        };
        let ticks = Facts::new(&["senior"]);
        for (o, off, on, for_group, personal) in [
            (find("backing", &[]), true, true, false, false),
            (find("claims", &[]), true, true, false, true),
            (find("home", &[]), true, true, false, true),
            (find("study", &[&["senior"]]), false, true, true, true),
            (find("study", &[&["youth"]]), false, false, true, true),
        ] {
            assert_eq!(o.fits(None), off, "{o:?}");
            assert_eq!(o.fits(Some(&ticks)), on, "{o:?}");
            assert_eq!(
                (o.for_group(), o.is_personal()),
                (for_group, personal),
                "{o:?}"
            );
        }
        assert_eq!(OnlyFor::group("woman"), limits(&[&["woman"]]));
        assert!(OnlyFor::group("citizen").is_empty());
    }

    fn date_of(title: &str, kind: &str, date: &str, last: &str) -> KeyDate {
        let d = |s: &str| (!s.is_empty()).then(|| s.to_string());
        KeyDate {
            title: title.into(),
            kind: kind.into(),
            date: d(date),
            last: d(last),
            source: src(),
            ..Default::default()
        }
    }

    #[test]
    fn unsourced_and_undated_guide_items_never_survive() {
        let person = |name: &str, when: &str| Helper {
            name: name.into(),
            when: when.into(),
            source: src(),
            ..Default::default()
        };
        let g = Guide {
            people: vec![
                person("Later on", "LATER"),
                person("Start with the Highveld Innovation Fund", "now"),
                person("later on", "now"),
                Helper {
                    name: "No source".into(),
                    ..Default::default()
                },
                person("", "now"),
            ],
            claims: vec![Claim {
                title: "No source".into(),
                ..Default::default()
            }],
            dates: vec![
                date_of("Not announced", "opens", "", "2026-07-13"),
                date_of("Second", "closes", "2027-02-26", ""),
                date_of("Second", "opens", "2027-01-30", ""),
                date_of("second", "closes", "2027-02-27", ""),
                date_of("", "closes", "2027-02-26", ""),
                date_of("First", "sometime", "2027-01-22T00:00", ""),
                date_of("No date at all", "opens", "soon", ""),
                date_of("Old rule", "rule", "", "2026-03-01"),
            ],
            updated_at: -5,
        }
        .sanitized();
        let names: Vec<(&str, &str)> = g
            .people
            .iter()
            .map(|p| (p.name.as_str(), p.when.as_str()))
            .collect();
        assert_eq!(
            names,
            [
                ("Start with the Highveld Innovation Fund", "now"),
                ("Later on", "later")
            ]
        );
        assert!(g.people[0].short.chars().count() <= 20);
        assert!(g.claims.is_empty());
        let dates: Vec<(&str, &str)> = g
            .dates
            .iter()
            .map(|d| (d.title.as_str(), d.kind.as_str()))
            .collect();
        assert_eq!(
            dates,
            [
                ("First", "due"),
                ("Second", "opens"),
                ("Second", "closes"),
                ("Not announced", "opens")
            ]
        );
        assert_eq!(g.updated_at, 0);
    }

    #[test]
    fn the_guide_is_filtered_every_time_it_is_read() {
        let claim = |title: String, only: &[&[&str]]| Claim {
            title,
            only_for: limits(only),
            source: src(),
            ..Default::default()
        };
        let mut claims: Vec<Claim> = (0..9).map(|i| claim(format!("Open {i}"), &[])).collect();
        claims.insert(0, claim("Pensioner rebate".into(), &[&["senior"]]));
        let people = [
            "now", "now", "now", "now", "next", "later", "later", "later",
        ]
        .iter()
        .enumerate()
        .map(|(i, w)| Helper {
            name: format!("P{i}"),
            when: w.to_string(),
            source: src(),
            ..Default::default()
        })
        .collect();
        let g = Guide {
            people,
            claims,
            dates: vec![
                date_of("Tax return", "due", "2026-12-21", "2025-12-20"),
                date_of("Closes tonight", "closes", "2026-12-22", ""),
                date_of("Bursary", "opens", "", "2026-09-16"),
                date_of("Provisional tax", "due", "2027-02-26", ""),
            ],
            updated_at: 5,
        }
        .sanitized();
        let (off, unsaid) = g.clone().view("2026-12-22", None);
        assert_eq!(
            (unsaid, off.claims.len(), off.claims[0].title.as_str()),
            (1, 8, "Open 0")
        );
        assert_eq!(off.people.len(), 6, "3 now, 1 next, 2 later");
        let d: Vec<(&str, Option<&str>, Option<&str>)> = off
            .dates
            .iter()
            .map(|d| (d.title.as_str(), d.date.as_deref(), d.last.as_deref()))
            .collect();
        assert_eq!(
            d,
            [
                ("Closes tonight", Some("2026-12-22"), None),
                ("Provisional tax", Some("2027-02-26"), None),
                ("Bursary", None, Some("2026-09-16")),
            ],
            "a date that passed goes, today still counts, and one not announced yet comes last"
        );
        let (mine, unsaid) = g.clone().view("2026-12-22", Some(&Facts::new(&["senior"])));
        assert_eq!(
            (unsaid, mine.claims[0].title.as_str()),
            (0, "Pensioner rebate")
        );
        assert!(!serde_json::to_string(&mine).unwrap().contains("only_for"));
        let (other, unsaid) = g.view("2026-12-22", Some(&Facts::new(&["youth"])));
        assert_eq!((unsaid, other.claims[0].title.as_str()), (0, "Open 0"));
    }

    #[test]
    fn meta_lists_everything_the_form_needs() {
        let m = meta_json();
        assert_eq!(m["focus_areas"][0]["short"], "Grants");
        assert_eq!(
            m["stages"][0]["focus"],
            json!(["backing", "programmes", "tools"])
        );
        assert_eq!(
            m["stages"][8]["headings"],
            json!(["everyday", "career", "venture"])
        );
        assert_eq!(
            m["facts"][3]["south_africa"]["label"],
            "African, Coloured or Indian (B\u{2011}BBEE)"
        );
        assert_eq!(m["facts"].as_array().unwrap().len(), 7);
        let fact = m["facts"][3].as_object().unwrap();
        assert_eq!(
            fact.len(),
            3,
            "the id and two sets of words; the rest is for prompts"
        );
        assert!(crate::meta_json()["individual"] == m);
    }
}
