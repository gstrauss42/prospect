//! What keeps a person out of searches, and scams and invented dates out of results. No request is
//! made here; every rule is a plain function.

use std::ops::Range;

use model::life::{SOUTH_AFRICA, TOWNS, in_south_africa};
use model::{Profile, date, links, text::squash};

// ---------------------------------------------------------------------------------------------
// Words
// ---------------------------------------------------------------------------------------------

/// A word of a text, and where it is. `lower` is what rules compare: small letters, no accents.
struct Word<'t> {
    at: Range<usize>,
    raw: &'t str,
    lower: String,
}

fn words(text: &str) -> Vec<Word<'_>> {
    let mut out = Vec::new();
    let mut start = None;
    let ends = text
        .char_indices()
        .map(|(i, c)| (i, c.is_alphanumeric()))
        .chain([(text.len(), false)]);
    for (i, inside) in ends {
        match (inside, start) {
            (true, None) => start = Some(i),
            (false, Some(s)) => {
                let raw = &text[s..i];
                out.push(Word {
                    at: s..i,
                    raw,
                    lower: plain(raw),
                });
                start = None;
            }
            _ => {}
        }
    }
    out
}

/// "André" and "Andre" are one name.
fn plain(word: &str) -> String {
    let bare = |c| match c {
        'à'..='å' => 'a',
        'ç' => 'c',
        'è'..='ë' => 'e',
        'ì'..='ï' => 'i',
        'ñ' => 'n',
        'ò'..='ö' | 'ø' => 'o',
        'ù'..='ü' => 'u',
        'ý' | 'ÿ' => 'y',
        'š' => 's',
        'ž' => 'z',
        c => c,
    };
    word.to_lowercase().chars().map(bare).collect()
}

pub(crate) fn lower_words(text: &str) -> Vec<String> {
    words(text).into_iter().map(|w| w.lower).collect()
}

/// The word `by` places from `i`, or "".
fn beside<'w>(seen: &'w [Word], i: usize, by: isize) -> &'w str {
    let word = i.checked_add_signed(by).and_then(|k| seen.get(k));
    word.map_or("", |w| w.lower.as_str())
}

/// What stands between a word and the next one.
fn gap<'t>(text: &'t str, seen: &[Word], i: usize) -> &'t str {
    let next = seen.get(i + 1).map_or(text.len(), |w| w.at.start);
    &text[seen[i].at.end..next]
}

/// The sentence a word stands in, and its place there. "R1.5 million" doesn't end one.
fn sentence<'s, 't>(text: &str, seen: &'s [Word<'t>], i: usize) -> (&'s [Word<'t>], usize) {
    let ends = |k: &usize| {
        let gap = gap(text, seen, *k);
        gap.contains(". ") || gap.contains(['!', '?', '\n'])
    };
    let from = (0..i).rev().find(ends).map_or(0, |k| k + 1);
    let to = (i..seen.len()).find(ends).map_or(seen.len(), |k| k + 1);
    (&seen[from..to], i - from)
}

// ---------------------------------------------------------------------------------------------
// Who they are
// ---------------------------------------------------------------------------------------------

/// Health, as people write it about themselves, in English and Afrikaans. Like race, it is special
/// personal information in law. The ticks for it never leave, so what someone says of their own
/// doesn't either.
const CONDITIONS: &[&str] = &[
    "hiv",
    "aids",
    "arv",
    "arvs",
    "epilepsy",
    "diabetes",
    "cancer",
    "disability",
    "disabilities",
    "wheelchair",
    "autism",
    "adhd",
    "depression",
    "anxiety",
    "schizophrenia",
    "dementia",
    "alzheimer",
    "alzheimers",
    "strokes",
    "dialysis",
    "tuberculosis",
    "pregnancy",
    "addiction",
    "illness",
    "diagnosis",
    "asthma",
    "arthritis",
    "hypertension",
    "dyslexia",
    "albinism",
    "miv",
    "vigs",
    "kanker",
    "suikersiekte",
    "epilepsie",
    "bloeddruk",
    "beroerte",
    "asma",
    "artritis",
    "depressie",
    "demensie",
    "tuberkulose",
    "outisme",
    "gestremdheid",
    "rolstoel",
];
/// Health as a word for a person. Whatever follows, "a deaf teacher" is about the teacher.
const TRAITS: &[&str] = &[
    "epileptic",
    "diabetic",
    "disabled",
    "autistic",
    "bipolar",
    "deaf",
    "blind",
    "pregnant",
    "addict",
    "diagnosed",
    "gestremd",
    "gestremde",
    "outisties",
    "doof",
    "swanger",
];
const RACE: &[&str] = &["black", "coloured", "indian", "white", "african", "asian"];
/// "Black" counts beside one of these: "Black woman", "Black-owned". Not in "black soap".
const PEOPLE: &[&str] = &[
    "woman",
    "women",
    "man",
    "men",
    "lady",
    "girl",
    "guy",
    "female",
    "male",
    "owned",
    "founder",
    "founders",
    "person",
    "people",
    "youth",
    "student",
    "graduate",
    "farmer",
    "professional",
    "entrepreneur",
    "mother",
    "father",
    "single",
    "family",
    "south",
];

/// Work and products: "HIV nurse", "diabetes app". In an address they say what someone does, not
/// who they are: "siphoplumber@".
const TRADES: &[&str] = &[
    "app",
    "apps",
    "software",
    "platform",
    "startup",
    "tool",
    "tools",
    "tech",
    "project",
    "campaign",
    "research",
    "researcher",
    "nurse",
    "nursing",
    "counsellor",
    "counselling",
    "teacher",
    "teaching",
    "tutor",
    "coach",
    "student",
    "carer",
    "worker",
    "specialist",
    "driver",
    "plumber",
    "plumbing",
    "builder",
    "building",
    "construction",
    "electrician",
    "mechanic",
    "engineer",
    "farmer",
    "farming",
    "cleaner",
    "cleaning",
    "baker",
    "bakery",
    "cakes",
    "catering",
    "kitchen",
    "salon",
    "hair",
    "beauty",
    "nails",
    "sewing",
    "design",
    "designs",
    "artist",
    "music",
    "photography",
    "studio",
    "transport",
    "trading",
    "projects",
    "services",
    "business",
];
/// What people use as well as run. "I run an HIV clinic" is work; "I need an HIV clinic" isn't.
const THINGS: &[&str] = &[
    "clinic",
    "clinics",
    "hospital",
    "hospice",
    "ward",
    "unit",
    "centre",
    "school",
    "home",
    "ngo",
    "charity",
    "group",
    "screening",
    "testing",
    "test",
    "tests",
    "education",
    "device",
    "devices",
    "ramp",
    "ramps",
    "repair",
    "repairs",
];
const SELF: &[&str] = &[
    "i", "im", "my", "me", "mine", "we", "us", "our", "ek", "ons",
];
const FAMILY: &[&str] = &[
    "son",
    "daughter",
    "child",
    "grandson",
    "granddaughter",
    "grandchild",
    "husband",
    "wife",
    "partner",
    "mother",
    "father",
    "mom",
    "mum",
    "dad",
    "sister",
    "brother",
    "aunt",
    "uncle",
    "niece",
    "nephew",
    "cousin",
    "gogo",
    "granny",
    "grandmother",
    "grandfather",
];
const OTHERS: &[&str] = &[
    "people",
    "patients",
    "those",
    "anyone",
    "everyone",
    "someone",
    "others",
    "users",
    "clients",
    "customers",
    "learners",
    "students",
    "families",
    "parents",
    "adults",
    "survivors",
    "women",
    "children",
    "kids",
    "mense",
    "pasiente",
    "kinders",
];
/// The start of what people make, or do for others: "build" is "builds" and "building" too.
const MAKING: &[&str] = &[
    "build",
    "built",
    "mak",
    "sell",
    "design",
    "designed",
    "develop",
    "creat",
    "created",
    "invent",
    "invented",
    "founded",
    "provid",
    "supply",
    "offer",
    "teach",
    "train",
    "coach",
    "hir",
    "run",
    "runn",
    "open",
    "repair",
    "install",
    "deliver",
    "research",
    "study",
    "writ",
    "detect",
    "detection",
    "track",
    "predict",
    "prevent",
    "prevention",
    "monitor",
    "screen",
    "treat",
];
/// These say it only beside one of [`THINGS`]: "I work with epilepsy" may be about their own.
const WORKING: &[&str] = &["work", "worked", "volunteer", "manag", "do", "own"];
/// A new thought starts here: "I bake bread but have diabetes" isn't about bread.
const JOINS: &[&str] = &[
    "and", "or", "but", "so", "as", "with", "from", "because", "since", "until", "while", "before",
    "after", "when", "who", "despite", "have", "has", "had", "pay", "en", "met", "het", "maar",
    "omdat",
];

/// True for a word that is about health or race where it stands.
fn is_special(text: &str, seen: &[Word], i: usize) -> bool {
    is_health(seen, i) || is_race(text, seen, i)
}

/// Blood counts only with its pressure, and "2 TB" is a measure.
fn is_health(seen: &[Word], i: usize) -> bool {
    let before = beside(seen, i, -1);
    match beside(seen, i, 0) {
        "blood" => beside(seen, i, 1) == "pressure",
        "pressure" => before == "blood",
        "tb" | "stroke" => before.parse::<u8>().is_err(),
        word => CONDITIONS.contains(&word) || TRAITS.contains(&word),
    }
}

/// "South African" says where someone is from.
fn is_race_word(seen: &[Word], i: usize) -> bool {
    RACE.contains(&beside(seen, i, 0)) && beside(seen, i, -1) != "south"
}

fn is_race(text: &str, seen: &[Word], i: usize) -> bool {
    if !is_race_word(seen, i) {
        return false;
    }
    let (seen, i) = sentence(text, seen, i);
    // "Black, 28, from Soweto": a list about someone, unless it is in small letters.
    let alone = seen[i].raw.starts_with(char::is_uppercase)
        && (is_cut_off(text, seen, i) || JOINS.contains(&beside(seen, i, 1)))
        && (i == 0 || is_cut_off(text, seen, i - 1));
    alone || PEOPLE.contains(&beside(seen, i, 1)) || is_said_to_be(seen, i)
}

/// "I'm a young Black graduate", "as disabled people": what comes after "am" describes someone,
/// unless a small word or a verb leads on to something else: "I'm learning Indian dance".
fn is_said_to_be(seen: &[Word], i: usize) -> bool {
    const BE: &[&str] = &["am", "m", "im", "are", "re", "is", "was", "as"];
    const ASIDE: &[&str] = &[
        "in", "on", "at", "for", "to", "by", "from", "with", "who", "that", "which",
    ];
    let before = seen[..i].iter().rev().take(5).map(|w| w.lower.as_str());
    before
        .take_while(|w| !ASIDE.contains(w) && !w.ends_with("ing"))
        .any(|w| BE.contains(&w))
}

/// "Build" is also "builds" and "building". Not "trained": that can be done to someone.
fn is_verb(word: &str, stems: &[&str]) -> bool {
    let ends = |end: &str| ["", "e", "s", "es", "ing"].contains(&end);
    stems
        .iter()
        .any(|stem| word.strip_prefix(stem).is_some_and(ends))
}

/// "We help with HIV testing" is work; "I need help with" isn't.
fn helps(seen: &[Word], k: usize) -> bool {
    match beside(seen, k, 0) {
        "help" | "support" => ["i", "we"].contains(&beside(seen, k, -1)),
        word => is_verb(word, &["help", "support"]),
    }
}

/// True when the word at `k` is for the people someone serves. Not in "my two children", "mother
/// of 3 kids" or "I'm one of the people with", which are looked for before the word at `from`.
fn are_others(seen: &[Word], k: usize, from: usize) -> bool {
    const OWN: &[&str] = &["my", "our", "ons", "both", "two", "three"];
    let word = beside(seen, k, 0);
    let near = |n: isize, list: &[&str]| (1..=n).any(|by| list.contains(&beside(seen, from, -by)));
    let theirs = ["children", "kids", "parents", "kinders"].contains(&word)
        && (near(2, OWN) || near(3, FAMILY));
    OTHERS.contains(&word) && !theirs && !is_said_to_be(seen, from)
}

/// A word for a person, rather than for what they have.
fn is_trait(seen: &[Word], i: usize) -> bool {
    TRAITS.contains(&beside(seen, i, 0)) || is_race_word(seen, i)
}

/// Where the word is that a condition belongs to: "app" in "dementia care app", "patients" in "TB
/// and HIV patients". The end of the list when it stands by itself.
fn belongs_to(text: &str, seen: &[Word], i: usize) -> usize {
    let close = |k| gap(text, seen, k).chars().all(|c| " -/'’".contains(c));
    let mut k = i;
    loop {
        let next = beside(seen, k, 1);
        let listed = |k| k < seen.len() && is_health(seen, k);
        if listed(k + 1) || (close(k) && ["care", "s"].contains(&next)) {
            k += 1;
        } else if ["and", "or", "en"].contains(&next) && listed(k + 2) {
            k += 2;
        } else {
            return if close(k) { k + 1 } else { seen.len() };
        }
    }
}

/// True when a comma, a bracket or the end comes after this word.
fn is_cut_off(text: &str, seen: &[Word], k: usize) -> bool {
    k + 1 == seen.len() || gap(text, seen, k).contains([',', ';', ':', '(', ')', '–', '—'])
}

/// True when the thought before a word ends here. A list goes on: "HIV testing and TB screening".
fn ends_clause(text: &str, seen: &[Word], k: usize) -> bool {
    let last = if is_cut_off(text, seen, k) {
        Some(k)
    } else if JOINS.contains(&beside(seen, k, 0)) {
        k.checked_sub(1)
    } else {
        return false;
    };
    !last.is_some_and(|k| {
        is_health(seen, k) || helps(seen, k) || THINGS.contains(&beside(seen, k, 0))
    })
}

/// The nearest word before a condition that says whose it is: Some(true) for theirs or their
/// family's, Some(false) for the people they serve and for their work. `thing`: it stands beside
/// one of [`THINGS`].
fn whose(text: &str, seen: &[Word], i: usize, thing: bool) -> Option<bool> {
    let mut same_clause = true;
    for k in (0..i).rev() {
        let word = beside(seen, k, 0);
        same_clause &= !ends_clause(text, seen, k);
        if SELF.contains(&word) {
            return Some(true);
        }
        // "Developing dementia" is no work, "developing an app for dementia" is.
        let making = is_verb(word, MAKING) && (thing || k + 1 < i || !word.starts_with("develop"));
        let working = thing && (TRADES.contains(&word) || is_verb(word, WORKING));
        if are_others(seen, k, k) || (same_clause && (making || working || helps(seen, k))) {
            return Some(false);
        }
    }
    None
}

/// Said about themselves or their family, and when in doubt: "I have epilepsy", "my son is
/// autistic", "Deaf, looking for work". What they make, run or do for others stays: "an app for
/// people who have epilepsy", "I run a school for autistic children".
fn is_said_of_self(text: &str, seen: &[Word], i: usize) -> bool {
    if !is_special(text, seen, i) {
        return false;
    }
    let (seen, i) = sentence(text, seen, i);
    let (before, person) = (beside(seen, i, -1), is_trait(seen, i));
    let owner = belongs_to(text, seen, i);
    let next = seen.get(owner).map_or("", |w| w.lower.as_str());
    let work = !person && TRADES.contains(&next);
    let served = are_others(seen, owner, i) && !["we", "us"].contains(&before);
    if work || served {
        return false;
    }
    // When nobody is named: "a school for the blind" and "an app for epilepsy" are for others,
    // "being treated for cancer" isn't.
    let for_others = match before {
        "the" => person,
        "for" | "against" => !person && TRADES.contains(&beside(seen, i, -2)),
        _ => false,
    };
    whose(text, seen, i, THINGS.contains(&next)).unwrap_or(!for_others)
}

/// The health and race words a text says about its writer or their family.
fn told_in(text: &str) -> Vec<String> {
    let seen = words(text);
    let own = (0..seen.len()).filter(|&i| is_said_of_self(text, &seen, i));
    own.map(|i| seen[i].lower.clone()).collect()
}

/// What someone believes, who they love and where they stand with money or the law. The start of a
/// word is enough: "religio" covers "religious".
const PRIVATE: &[&str] = &[
    "religio",
    "church",
    "mosque",
    "synagogue",
    "muslim",
    "islam",
    "christian",
    "catholic",
    "jewish",
    "judaism",
    "hindu",
    "buddhis",
    "atheis",
    "sexual",
    "lgbt",
    "gay",
    "lesbian",
    "bisexual",
    "transgender",
    "queer",
    "ethnic",
    "racial",
    "political party",
    "democrat",
    "republican",
    "conservative party",
    "labour party",
    "trade union",
    "union member",
    "shop steward",
    "refugee",
    "asylum",
    "undocumented",
    "criminal record",
    "ex offender",
    "parole",
    "debt",
    "bankrupt",
    "divorce",
];

/// True for a topic or skill that says something private about someone. A draft never suggests
/// one; what people type themselves is theirs to keep.
pub(crate) fn is_sensitive(item: &str) -> bool {
    // A debtors clerk does the books, and Christiana is a town.
    const FINE: &[&str] = &["debtor", "debtors", "christiana"];
    let seen = words(item);
    let flat: String = seen
        .iter()
        .filter(|w| !FINE.contains(&w.lower.as_str()))
        .map(|w| format!(" {}", w.lower))
        .collect();
    let work = |i: usize| {
        let next = beside(&seen, i, 1);
        !is_trait(&seen, i) && (TRADES.contains(&next) || THINGS.contains(&next))
    };
    PRIVATE.iter().any(|w| flat.contains(&format!(" {w}")))
        || (0..seen.len()).any(|i| is_special(item, &seen, i) && !work(i))
}

/// Sites where the first part of the path is a person's own name for themselves.
const PROFILE_HOSTS: &[&str] = &[
    "github.com",
    "gitlab.com",
    "linkedin.com",
    "x.com",
    "twitter.com",
    "instagram.com",
    "facebook.com",
    "tiktok.com",
    "threads.net",
    "medium.com",
    "dev.to",
    "behance.net",
    "dribbble.com",
    "youtube.com",
];

/// Also the country and phone versions: "za.linkedin.com", "m.facebook.com".
fn is_profile_host(host: &str) -> bool {
    let version = host.split_once('.').filter(|(sub, _)| sub.len() <= 3);
    PROFILE_HOSTS.contains(&host) || version.is_some_and(|(_, site)| PROFILE_HOSTS.contains(&site))
}

/// True for a page about someone on a site that isn't theirs.
pub(crate) fn is_profile_page(link: &str) -> bool {
    links::host(link).is_some_and(|h| is_profile_host(&h))
}

fn handle(link: &str) -> Option<String> {
    if !is_profile_page(link) {
        return None;
    }
    let key = links::normalize_url(link)?;
    key.split(['/', '?'])
        .skip(1)
        .map(|p| p.trim_start_matches('@'))
        .find(|p| !["in", "company", "user", "c", "channel", ""].contains(p))
        .filter(|p| p.chars().count() >= 4)
        .map(str::to_string)
}

/// Names that are also ordinary words: these count only when written like a name. Every other name
/// counts in any case, because people type "kagiso" too.
const WORD_NAMES: &[&str] = &[
    "angel",
    "april",
    "august",
    "baker",
    "beauty",
    "bill",
    "black",
    "blessing",
    "bright",
    "brilliant",
    "brown",
    "charity",
    "comfort",
    "cook",
    "dawn",
    "dean",
    "doctor",
    "faith",
    "fisher",
    "fortune",
    "frank",
    "general",
    "gift",
    "given",
    "goodness",
    "grace",
    "grant",
    "green",
    "happy",
    "hope",
    "hunter",
    "innocent",
    "joy",
    "june",
    "justice",
    "king",
    "knowledge",
    "love",
    "lovely",
    "lucky",
    "major",
    "mark",
    "may",
    "memory",
    "mercy",
    "miracle",
    "patience",
    "peace",
    "pearl",
    "perfect",
    "precious",
    "pretty",
    "price",
    "prince",
    "princess",
    "privilege",
    "progress",
    "promise",
    "queen",
    "rich",
    "rose",
    "small",
    "smart",
    "special",
    "stone",
    "success",
    "summer",
    "sunny",
    "surprise",
    "talent",
    "thankful",
    "trust",
    "victory",
    "white",
    "will",
    "wisdom",
    "wonder",
    "wood",
    "young",
];
/// Between a first name and the rest: "van der Merwe", "da Silva", "al-Rashid".
const PARTICLES: &[&str] = &[
    "van", "von", "der", "den", "de", "du", "le", "la", "da", "das", "dos", "do", "di", "del",
    "della", "al", "el", "bin", "ter",
];
/// What stands before a name when someone gives it, in English, Afrikaans, isiZulu and isiXhosa.
const INTRO: &[&str] = &[
    "am", "m", "im", "is", "s", "name", "naam", "lami", "ngu", "ngingu", "ndingu", "mr", "mrs",
    "ms", "miss", "dr", "prof",
];

/// A name as people write it, also behind the small words isiZulu and isiXhosa join to it:
/// "uThandi", "nguThandi". `small` says whether it counts without its capital too, but "ubuntu"
/// is never Buntu.
fn is_name(w: &Word, name: &str, small: bool) -> bool {
    const JOINED: &[&str] = &["", "u", "no", "ka", "ku", "ngu", "ngingu", "ndingu"];
    w.lower.strip_suffix(name).is_some_and(|before| {
        let first = w.raw.chars().nth(before.chars().count());
        JOINED.contains(&before)
            && (first.is_some_and(char::is_uppercase)
                || (small && (before.is_empty() || before.len() > 2)))
    })
}

/// "Child Support Grant", "31 May": a name used as the word it also is.
fn is_ordinary(seen: &[Word], i: usize) -> bool {
    let number = |by| beside(seen, i, by).parse::<u16>().is_ok();
    // The first capital of a text, one after "I'm" and those of someone who types in capitals say
    // nothing.
    let titled = i.checked_sub(1).is_some_and(|k| {
        let before = seen[k].raw;
        before.starts_with(char::is_uppercase)
            && (k > 0 || before.chars().all(char::is_uppercase))
            && before.chars().count() > 1
            && seen[i].raw.contains(char::is_lowercase)
            && !(k.saturating_sub(1)..=k).any(|k| INTRO.contains(&beside(seen, k, 0)))
    });
    let thing = ["a", "an", "the"].contains(&beside(seen, i, -1));
    WORD_NAMES.contains(&beside(seen, i, 0)) && (titled || thing || number(-1) || number(1))
}

/// How many words after a first name are the rest of it: "Khoza", "van der Merwe", "Dlamini-Zuma".
fn surname(text: &str, seen: &[Word], at: usize) -> usize {
    let first = seen[at].raw;
    let written = first.contains(char::is_uppercase) && first.contains(char::is_lowercase);
    let introduced = INTRO.contains(&beside(seen, at, -1));
    let mut n = 0;
    for k in at + 1..seen.len().min(at + 5) {
        let (word, before, after) = (&seen[k], gap(text, seen, k - 1), gap(text, seen, k));
        let joined = ["-", "'", "’"].contains(&before);
        let initial = before == ". " && k > at + 1 && seen[k - 1].raw.chars().count() == 1;
        // Someone who types "thandi dlamini" or "THANDI DLAMINI" gets one word, not the whole line.
        if !(before == " " || joined || initial) || (n > 0 && !written && !joined) {
            break;
        }
        let pause = k + 1 == seen.len() || !after.trim().is_empty();
        let capital = written && word.raw.starts_with(char::is_uppercase);
        if capital || ((!written || introduced || pause) && may_be_surname(word)) {
            n = k - at;
        } else if !PARTICLES.contains(&word.lower.as_str()) {
            break;
        }
    }
    n
}

/// True for a word people don't go on with after their name.
fn may_be_surname(word: &Word) -> bool {
    const GOES_ON: &[&str] = &[
        "a", "an", "the", "in", "at", "on", "of", "to", "for", "by", "is", "are", "was", "not",
        "no", "here", "now", "also", "still", "that", "this", "uit",
    ];
    let w = word.lower.as_str();
    let listed = |list: &&[&str]| list.contains(&w);
    ![GOES_ON, JOINS, SELF, PARTICLES].iter().any(listed) && !w.ends_with("ing")
}

/// A name given right there: "my grandson Arjun Pillay", "my name is Kagiso Mokoena". How many
/// words it is. A capital on the word before makes it a title: "Child Support Grant".
fn named_here(text: &str, seen: &[Word], i: usize) -> Option<usize> {
    const KNOWN: &[&str] = &["friend", "neighbour", "neighbor", "founder"];
    const NOT_NAMES: &[&str] = &[
        "grade",
        "matric",
        "university",
        "college",
        "school",
        "english",
        "maths",
        "south",
        "cape",
    ];
    let prev = i.checked_sub(1)?;
    let before = |by: isize| beside(seen, i, -by);
    let who = |by| FAMILY.contains(&before(by)) || KNOWN.contains(&before(by));
    let called = ["called", "named"].contains(&before(1)) && (who(2) || who(3));
    let mine = ["is", "s"].contains(&before(1))
        && ["name", "surname", "naam"].contains(&before(2))
        && before(3) == "my";
    let name = seen[i].raw.starts_with(char::is_uppercase) && !NOT_NAMES.contains(&before(0));
    let follows = seen[prev].raw.starts_with(char::is_lowercase)
        && !gap(text, seen, prev).contains(['.', '!', '?']);
    (name && follows && (who(1) || called || mine)).then(|| 1 + surname(text, seen, i))
}

/// The surname inside an address or a handle: "mokoena" from "kagisomokoena", "kmokoena" or
/// "kagiso-mokoena-4b1a2c12", where LinkedIn added a code.
fn rest_of_name(first: &str, handle: &str) -> Option<String> {
    let code = |p: &&str| p.len() >= 8 && p.chars().all(|c| c.is_ascii_hexdigit());
    let parts: String = handle.split('-').filter(|p| !code(p)).collect();
    let letters: String = plain(&parts)
        .chars()
        .filter(|c| c.is_alphabetic())
        .collect();
    let rest = letters
        .strip_prefix(first)
        .or_else(|| letters.strip_suffix(first))
        .or_else(|| letters.strip_prefix(first.chars().next()?))?;
    (rest.chars().count() >= 4 && !is_common(rest)).then(|| rest.to_string())
}

/// A place or a trade in an address says nothing about who someone is: "melissa.africa@".
fn is_common(word: &str) -> bool {
    let mut places = SOUTH_AFRICA.iter().chain(TOWNS).flat_map(|p| p.split(' '));
    TRADES.contains(&word) || places.any(|w| w == word)
}

/// True when a handle or an address has one of these names inside it. Two letters are anywhere.
fn holds_any(address: &str, names: &[String]) -> bool {
    let flat = address.to_lowercase();
    let mut names = names.iter().filter(|n| n.chars().count() >= 3);
    names.any(|n| flat.contains(n.as_str()))
}

/// A town and country without a street address, a building or a postal code.
pub(crate) fn place(location: &str) -> String {
    const UNITS: &[&str] = &[
        "flat",
        "unit",
        "apartment",
        "suite",
        "stand",
        "erf",
        "plot",
        "house",
        "room",
        "zone",
        "ext",
        "extension",
        "phase",
        "block",
        "blok",
        "corner",
        "cnr",
    ];
    const HOMES: &[&str] = &[
        "hostel",
        "home",
        "village",
        "flats",
        "estate",
        "residence",
        "lodge",
    ];
    let kept: Vec<String> = location
        .split(',')
        .map(|p| past_street(&squash(p)))
        .filter(|p| !p.starts_with(|c: char| c.is_ascii_digit()))
        .map(|p| {
            p.split(' ')
                .filter(|w| !w.contains(|c: char| c.is_ascii_digit()))
                .collect::<Vec<_>>()
                .join(" ")
        })
        .filter(|p| {
            let w = lower_words(p);
            let is =
                |x: Option<&String>, list: &[&str]| x.is_some_and(|x| list.contains(&x.as_str()));
            !w.is_empty() && !is(w.last(), STREETS) && !is(w.first(), UNITS)
        })
        .collect();
    let named: Vec<String> = kept
        .iter()
        .filter(|p| {
            !lower_words(p)
                .last()
                .is_some_and(|w| HOMES.contains(&w.as_str()))
        })
        .cloned()
        .collect();
    let out = if named.is_empty() { kept } else { named }.join(", ");
    if !out.is_empty() {
        return out;
    }
    let rest = words(location).into_iter().filter(|w| {
        !w.raw.contains(|c: char| c.is_ascii_digit())
            && !UNITS.contains(&w.lower.as_str())
            && !STREETS.contains(&w.lower.as_str())
    });
    rest.map(|w| w.raw).collect::<Vec<_>>().join(" ")
}

const STREETS: &[&str] = &[
    "street", "st", "road", "rd", "avenue", "ave", "drive", "lane", "crescent", "close", "way",
    "court", "straat", "weg", "laan",
];

/// "Soweto" from "12 Vilakazi Street Soweto". Without a number it may be a name: "Port St Johns".
fn past_street(part: &str) -> String {
    let seen = words(part);
    let street = seen
        .iter()
        .rposition(|w| STREETS.contains(&w.lower.as_str()));
    match street.and_then(|k| seen.get(k + 1)) {
        Some(town) if part.contains(|c: char| c.is_ascii_digit()) => part[town.at.start..].into(),
        _ => part.into(),
    }
}

/// "Soweto" as "Soweto, South Africa"; anything with its own country stays as it is.
pub(crate) fn complete_place(location: &str) -> String {
    let l = squash(location);
    if in_south_africa(&l) && !l.to_lowercase().contains("south africa") {
        format!("{l}, South Africa")
    } else {
        l
    }
}

/// How many words from here are a listed place: 2 for "Port Elizabeth".
fn town_at(seen: &[Word], i: usize) -> usize {
    let one = beside(seen, i, 0);
    let two = format!("{one} {}", beside(seen, i, 1));
    let listed = |name: &str| TOWNS.contains(&name) || SOUTH_AFRICA.contains(&name);
    if listed(&two) {
        2
    } else {
        usize::from(listed(one))
    }
}

/// Keeps a person out of searches and prompts. Built once from their name, address and profile;
/// after that it can only say whether a text gives them away, or take them out of one. There is no
/// way to read the name back, and printing it shows nothing. The default guards nothing: a
/// business's name and website are checked where they always were (`plan::leaks_identity`).
#[derive(Clone, Default)]
pub struct Guard(Option<Private>);

/// Checking and removing match the same way, so whatever one refuses the other takes out.
#[derive(Clone)]
struct Private {
    /// Lowercase word sequences: the full name, the handle, the address before the @.
    phrases: Vec<Vec<String>>,
    /// The startup's or organisation's name, as words.
    project: Vec<String>,
    /// Hosts of the pages they gave us.
    hosts: Vec<String>,
    /// The words of the place they live in. Some people are called what a town is.
    near: Vec<String>,
    /// The words of their name, without "van", "der" and the like.
    name: Vec<String>,
    /// Names from their address and handles: "khoza" from "n.khoza88@". Sign-up asks for a first
    /// name only, so this is how a surname in a headline is known for one.
    aka: Vec<String>,
    /// Health and race words they told us about themselves and don't ask for. No query may hold one
    /// of these. "Free TB screening" is fine for anyone who never mentioned TB.
    told: Vec<String>,
}

impl std::fmt::Debug for Guard {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str(if self.0.is_some() {
            "Guard(on)"
        } else {
            "Guard(off)"
        })
    }
}

/// The profile as searches and prompts may see it, and the guard for the queries they produce. For
/// a business: the same profile, and a guard that does nothing.
pub fn private_copy(p: &Profile, name: &str, email: &str) -> (Profile, Guard) {
    if p.kind.is_business() {
        return (p.clone(), Guard::default());
    }
    let guard = Guard::person(name, email, p);
    // What they say of their own health or race stays here. Topics, skills and their field are what
    // they ask for, so those go on as typed.
    let asked = |items: &[String]| items.iter().map(|s| guard.request(s)).collect();
    let copy = Profile {
        headline: guard.scrub(&p.headline),
        organization: String::new(),
        website: String::new(),
        links: Vec::new(),
        research: None,
        industry: guard.request(&p.industry),
        location: complete_place(&place(&p.location)),
        interests: asked(&p.interests),
        skills: asked(&p.skills),
        goals: guard.scrub(&p.goals),
        avoid: guard.scrub(&p.avoid),
        ..p.clone()
    };
    (copy.sanitized(), guard)
}

/// The words of their project's name, unless that is only what it is. Many have no name for it yet
/// and type "Hair salon", which as a name would take their trade out of everything. `theirs`: the
/// words of their own name.
fn project_name(p: &Profile, theirs: &[String]) -> Vec<String> {
    let name = lower_words(&p.organization);
    let typed = name.join(" ");
    let story = [&p.headline, &p.goals].map(|t| {
        let raw: Vec<&str> = words(t).iter().map(|w| w.raw).collect();
        format!(" {} ", raw.join(" "))
    });
    let said = |a: &str| story.iter().any(|t| t.contains(&format!(" {a} {typed} ")));
    let is_kind = name == lower_words(&p.industry) || ["a", "an", "my own"].into_iter().any(said);
    if is_kind || typed.chars().filter(|c| *c != ' ').count() < 3 {
        name_of_site(p, theirs)
    } else {
        name
    }
}

/// The name of a project they didn't fill in, as after a draft that failed: what the address of
/// their own site spells, if their words do too. "Clinic Queue is a booking app, clinicqueue.co.za".
fn name_of_site(p: &Profile, theirs: &[String]) -> Vec<String> {
    let story = [&p.headline, &p.goals];
    let written = story
        .into_iter()
        .flat_map(|t| crate::draft::links_in(t, 20));
    // A page on a bigger site isn't theirs to be named after.
    let own = p.links.iter().chain([&p.website]).cloned().chain(written);
    let own = own.filter_map(|l| links::normalize_url(&l).filter(|key| !key.contains(['/', '?'])));
    let labels: Vec<String> = own
        .filter(|h| !is_profile_host(h) && !is_official(h))
        .flat_map(|h| {
            let (front, _ending) = h.rsplit_once('.').unwrap_or_default();
            let labels = front.split('.').map(|l| l.replace('-', ""));
            labels.collect::<Vec<_>>()
        })
        .filter(|l| l.chars().count() >= 3)
        .collect();
    let spelled = |t: &String| {
        let seen = words(t);
        (0..seen.len()).find_map(|i| {
            (1..=4.min(seen.len() - i)).find_map(|n| {
                let run = &seen[i..i + n];
                let name: Vec<String> = run.iter().map(|w| w.lower.clone()).collect();
                let before = beside(&seen, i, -1);
                let is_kind =
                    name.iter().all(|w| is_common(w)) || ["a", "an", "own"].contains(&before);
                // One word has to be used as a name: "Glow is a booking app", "we call it Glow".
                let is_a = ["a", "an", "the", "my", "our"].contains(&beside(&seen, i, 2));
                let capital = run[0].raw.starts_with(char::is_uppercase);
                let used = n > 1
                    || (beside(&seen, i, 1) == "is" && is_a)
                    || (capital && sentence(t, &seen, i).1 > 0);
                let theirs = name.iter().any(|w| theirs.contains(w));
                (labels.contains(&name.concat()) && used && !is_kind && !theirs).then_some(name)
            })
        })
    };
    story.into_iter().find_map(spelled).unwrap_or_default()
}

impl Guard {
    /// For the first draft, which may mention what they're building: only their name and address
    /// are kept out.
    pub fn for_draft(name: &str, email: &str) -> Guard {
        Guard::person(name, email, &Profile::default())
    }

    pub(crate) fn person(name: &str, email: &str, p: &Profile) -> Guard {
        // A plain word before the @ ("founder", "student") says nothing about anyone; "n.khoza88"
        // does.
        let local = email.trim().split('@').next().unwrap_or("");
        let telling = local.chars().count() >= 5 && local.chars().any(|c| !c.is_alphabetic());
        let address = if telling { plain(local) } else { String::new() };
        let full = lower_words(name);
        let first = full.first().cloned().unwrap_or_default();
        let near = lower_words(&p.location);
        let handles: Vec<String> = p.links.iter().filter_map(|l| handle(l)).collect();
        let rests: Vec<String> = [local]
            .into_iter()
            .chain(handles.iter().map(String::as_str))
            .filter_map(|h| rest_of_name(&first, h))
            .collect();
        let aka = address
            .split(|c: char| !c.is_alphabetic())
            .filter(|w| w.chars().count() >= 4 && !is_common(w))
            .map(str::to_string)
            .chain(rests.clone())
            .collect();
        let known = |w: &&String| w.chars().count() >= 2 && !PARTICLES.contains(&w.as_str());
        let name: Vec<String> = full.iter().filter(known).cloned().collect();
        let phrases = [lower_words(&address)]
            .into_iter()
            .chain(handles.iter().map(|h| lower_words(h)))
            .chain(rests.iter().map(|r| vec![first.clone(), r.clone()]))
            .chain((full.len() > 1).then_some(full))
            .filter(|w| !w.is_empty())
            .collect();
        let written = [&p.goals, &p.headline, &p.avoid]
            .into_iter()
            .flat_map(|t| crate::draft::links_in(t, 20));
        let given = p.links.iter().chain([&p.website]).cloned();
        // Naming a public body is asking about it.
        let hosts = given
            .chain(written)
            .filter_map(|l| links::host(&l))
            .filter(|h| !is_official(h))
            .collect();
        let story = [&p.headline, &p.goals, &p.avoid];
        let mut guard = Private {
            phrases,
            project: project_name(p, &name),
            hosts,
            near,
            name,
            aka,
            told: story.into_iter().flat_map(|t| told_in(t)).collect(),
        };
        guard.allow(p.interests.iter().chain(&p.skills).chain([&p.industry]));
        Guard(Some(guard))
    }

    /// The same guard, which also knows the handles made from their name in the links they gave us.
    /// Any other handle may be what they're building, which a draft can mention.
    pub(crate) fn with_handles(&self, links: &[String]) -> Guard {
        let mut guard = self.clone();
        if let Some(p) = guard.0.as_mut() {
            let first = p.name.first().cloned().unwrap_or_default();
            for h in links.iter().filter_map(|l| handle(l)) {
                if holds_any(&h, &p.name) {
                    p.phrases.push(lower_words(&h));
                }
                p.aka.extend(rest_of_name(&first, &h));
            }
        }
        guard
    }

    /// The same steering without anything that names the person, and a guard that lets through what
    /// they ask for in it.
    pub(crate) fn steering(&self, s: &model::Steering) -> (model::Steering, Guard) {
        let mut guard = self.clone();
        if let Some(p) = guard.0.as_mut() {
            p.allow(s.notes.iter());
        }
        let notes = s.notes.iter().map(|n| self.request(n)).collect();
        (model::Steering { notes, ..s.clone() }, guard)
    }

    /// True when an address holds their name: "github.com/naledik", "kagisomokoena.co.za".
    pub(crate) fn is_in_address(&self, address: &str) -> bool {
        self.0.as_ref().is_some_and(|p| {
            p.leaks(address) || holds_any(address, &p.name) || holds_any(address, &p.aka)
        })
    }

    /// True when a query, or the line shown while it runs, would give the person away.
    pub(crate) fn leaks(&self, text: &str) -> bool {
        self.0.as_ref().is_some_and(|p| p.leaks(text))
    }

    /// Their story without anything that names the person or their project, or says something about
    /// their own health or race.
    pub(crate) fn scrub(&self, text: &str) -> String {
        let told = |p: &Private| [p.told.clone(), told_in(text)].concat();
        let clean = |p: &Private| p.scrub(text, &told(p));
        self.0.as_ref().map_or_else(|| text.to_string(), clean)
    }

    /// Something they ask for, as they typed it: only what names them or their project goes.
    pub(crate) fn request(&self, text: &str) -> String {
        let clean = |p: &Private| p.scrub(text, &[]);
        self.0.as_ref().map_or_else(|| text.to_string(), clean)
    }
}

impl Private {
    /// What someone asks for is searched for, also when it is in their story.
    fn allow<'a>(&mut self, asked: impl Iterator<Item = &'a String>) {
        let asked: Vec<String> = asked.flat_map(|t| lower_words(t)).collect();
        self.told.retain(|w| !asked.contains(w));
    }

    /// How many words here are the project's name, however it is spaced: "Clinic Queue",
    /// "ClinicQueue".
    fn project_at(&self, from: &[Word]) -> Option<usize> {
        let name = self.project.concat();
        (1..=from.len().min(self.project.len().max(4))).find(|n| {
            !name.is_empty()
                && from[..*n]
                    .iter()
                    .map(|w| w.lower.as_str())
                    .collect::<String>()
                    == name
        })
    }

    /// How many words here are one of the phrases.
    fn phrase_at(&self, from: &[Word]) -> Option<usize> {
        let starts = |p: &&Vec<String>| {
            from.len() >= p.len() && from.iter().zip(p.iter()).all(|(w, x)| w.lower == *x)
        };
        self.phrases.iter().find(starts).map(Vec::len)
    }

    /// One of their names, unless it is part of a town's: "Port Elizabeth", "Naledi municipality".
    fn is_named(&self, seen: &[Word], i: usize) -> bool {
        let small = |n: &str| n.chars().count() >= 4 && !WORD_NAMES.contains(&n);
        let known = self.name.iter().any(|n| is_name(&seen[i], n, small(n)))
            || self.aka.iter().any(|n| is_name(&seen[i], n, false));
        let town = (i > 0 && town_at(seen, i - 1) == 2) || beside(seen, i, 1) == "municipality";
        known && !town && !is_ordinary(seen, i)
    }

    /// One of the words they told us, whatever stands beside it.
    fn is_told(seen: &[Word], i: usize, told: &[String]) -> bool {
        told.contains(&seen[i].lower) && (is_health(seen, i) || is_race_word(seen, i))
    }

    fn leaks(&self, text: &str) -> bool {
        let lower = text.to_lowercase();
        let seen = words(text);
        lower.contains('@')
            || !phone_ranges(text, true).is_empty()
            || self.hosts.iter().any(|h| lower.contains(h.as_str()))
            || (0..seen.len()).any(|i| {
                self.project_at(&seen[i..]).is_some()
                    || self.phrase_at(&seen[i..]).is_some()
                    || Self::is_told(&seen, i, &self.told)
                    || (self.is_named(&seen, i) && !self.near.contains(&seen[i].lower))
            })
    }

    /// How many words here give them away, and what stands there instead.
    fn cut(&self, text: &str, seen: &[Word], i: usize, told: &[String]) -> Option<(usize, &str)> {
        if let Some(n) = self.project_at(&seen[i..]) {
            return Some((n, "my project"));
        }
        if Self::is_told(seen, i, told) {
            // "Positive", "-owned" and the end of "Alzheimer's" would still say it.
            let more = ["positive", "owned", "s"].contains(&beside(seen, i, 1));
            return Some((1 + usize::from(more), ""));
        }
        if let Some(n) = named_here(text, seen, i) {
            return Some((n, ""));
        }
        // Kimberley may live in Kimberley.
        let town = town_at(seen, i) > 0
            && ["in", "from", "at", "near", "to"].contains(&beside(seen, i, -1));
        let name = (self.is_named(seen, i) && !town).then_some(1);
        let whole = self.phrase_at(&seen[i..]);
        let n = whole.or(name)?;
        // A full name in small letters is complete; a word after it is no part of it.
        let last = i + n - 1;
        let more = whole.is_none() || seen[last].raw.contains(char::is_uppercase);
        let rest = if more { surname(text, seen, last) } else { 0 };
        Some((n + rest, ""))
    }

    /// Line by line, because a name on one line doesn't go on in the next: "Kagiso", "Randburg".
    fn scrub(&self, text: &str, told: &[String]) -> String {
        let lines = text.lines().map(|line| self.scrub_line(line, told));
        let kept: Vec<String> = lines.filter(|l| !l.is_empty()).collect();
        kept.join(" ")
    }

    fn scrub_line(&self, line: &str, told: &[String]) -> String {
        // Addresses, links and long numbers go first, token by token.
        let kept: Vec<&str> = line
            .split_whitespace()
            .filter(|t| {
                let l = t.to_lowercase();
                !(l.contains("://")
                    || l.starts_with("www.")
                    || l.contains('@')
                    || self.hosts.iter().any(|h| l.contains(h.as_str())))
            })
            .collect();
        let text = without_phones(&kept.join(" "));
        let seen = words(&text);
        let (mut out, mut from, mut i) = (String::new(), 0, 0);
        while i < seen.len() {
            let Some((n, with)) = self.cut(&text, &seen, i, told) else {
                i += 1;
                continue;
            };
            out.push_str(&text[from..seen[i].at.start]);
            out.push_str(with);
            i += n;
            from = seen[i - 1].at.end;
        }
        out.push_str(&text[from..]);
        squash(&out).replace(" ,", ",").replace(" .", ".")
    }
}

/// Words and letters beside an amount of money.
#[rustfmt::skip]
pub(crate) const CURRENCIES: &[&str] = &[
    "r", "rand", "zar", "usd", "dollar", "dollars", "eur", "euro", "euros", "gbp", "pound", "pounds",
    "ngn", "naira", "kes", "ksh", "kshs", "tzs", "ugx", "shilling", "shillings", "ghs", "cedi", "cedis",
    "rwf", "xof", "xaf", "fcfa", "cfa", "bwp", "pula", "nad", "zmw", "kwacha", "mwk", "mzn", "szl", "lsl",
    "etb", "birr", "egp", "inr", "rupees", "aud", "cad", "nzd", "chf", "sek", "nok", "dkk", "pln", "jpy",
    "yen", "cny", "brl",
];

/// Where phone and ID numbers are: seven digits in a row, or nine split by single spaces or dashes.
/// `loose` also takes "(082) 123.4567", and leaves amounts of money ("R1 200 000 000", "EUR 50 000-
/// 100 000") and the years before a number ("2026/2027 12-month learnership") alone.
pub(crate) fn phone_ranges(s: &str, loose: bool) -> Vec<Range<usize>> {
    let chars: Vec<(usize, char)> = s.char_indices().collect();
    let digit = |i: usize| chars.get(i).is_some_and(|c| c.1.is_ascii_digit());
    let is = |i: usize, marks: &str| chars.get(i).is_some_and(|c| marks.contains(c.1));
    let marks = if loose { " -./()" } else { " -" };
    // How many characters stand between two digits of one number.
    let split = |i: usize| {
        let two = loose && is(i + 1, " -(") && !(is(i, " ") && is(i + 1, "-"));
        match is(i, marks) {
            true if digit(i + 1) => 1,
            true if two && digit(i + 2) => 2,
            _ => 0,
        }
    };
    let run = |i: usize| (i..chars.len()).take_while(|&k| digit(k)).count();
    let number = |i: usize| -> usize {
        let digits = chars[i.min(chars.len())..]
            .iter()
            .map_while(|c| c.1.to_digit(10));
        digits.take(4).fold(0, |n, d| n * 10 + d as usize)
    };
    // How long "2026/2027", "2026/27" or "2027-01-31" is, when one stands here.
    let years = |i: usize| {
        let is_year = |i: usize| run(i) == 4 && (1900..2100).contains(&number(i));
        if !is_year(i) || !is(i + 4, "/-") {
            return 0;
        }
        let (next, digits) = (number(i + 5), run(i + 5));
        let month = digits == 2 && (1..=12).contains(&next);
        let year = is_year(i + 5) || (digits == 2 && next == (number(i) + 1) % 100);
        if month && is(i + 7, "/-") && run(i + 8) == 2 {
            10
        } else if month || year {
            5 + digits
        } else {
            0
        }
    };
    // A currency beside a number makes it money, unless it starts as only a phone number does.
    let money = |start: usize, end: usize| {
        let at = |i: usize| chars.get(i).map_or(s.len(), |c| c.0);
        let (before, after) = (s[..at(start)].trim_end(), s[at(end)..].trim_start());
        let word = |w: Option<&str>| CURRENCIES.contains(&w.unwrap_or("").to_lowercase().as_str());
        let letters = |c: char| !c.is_alphabetic();
        before.ends_with(['$', '€', '£', '₦', '₹', '¥'])
            || word(before.rsplit(letters).next())
            || word(after.split(letters).next().filter(|w| w.len() > 1))
    };
    let mut out = Vec::new();
    let mut i = 0;
    while i < chars.len() {
        if loose && (i == 0 || !digit(i - 1)) && years(i) > 0 {
            i += years(i);
            continue;
        }
        let start = i;
        let (mut longest, mut total) = (0, 0);
        while digit(i) {
            let run = run(i);
            (longest, total) = (longest.max(run), total + run);
            i += run + split(i + run);
        }
        let dialled = is(start, "0") || (start > 0 && is(start - 1, "+("));
        let money =
            loose && ((start > 0 && is(start - 1, "Rr$€£₦₹¥")) || (!dialled && money(start, i)));
        if !money && (longest >= 7 || total >= 9) {
            out.push(chars[start].0..chars.get(i).map_or(s.len(), |c| c.0));
        }
        i = i.max(start + 1);
    }
    out
}

pub(crate) fn without_phones(s: &str) -> String {
    let mut out = String::new();
    let mut from = 0;
    for r in phone_ranges(s, true) {
        out.push_str(&s[from..r.start]);
        from = r.end;
    }
    out.push_str(&s[from..]);
    out
}

// ---------------------------------------------------------------------------------------------
// Who a page belongs to
// ---------------------------------------------------------------------------------------------

/// Public bodies whose site isn't on a government domain.
const PUBLIC_BODIES: &[&str] = &[
    "nsfas.org.za",
    "sedfa.org.za",
    "tia.org.za",
    "idc.co.za",
    "nhfc.co.za",
    "cipc.co.za",
    "ncr.org.za",
    "thencc.org.za",
    "inforegulator.org.za",
    "resbank.co.za",
    "sayouth.mobi",
    "theinnovationhub.com",
    "sarsefiling.co.za",
    "joburg.org.za",
    "legal-aid.co.za",
    "ccma.org.za",
    "nhbrc.org.za",
    "gepf.co.za",
    "pprotect.org",
];

/// A government or public body's own site. `host` as `model::links::host` gives it.
pub(crate) fn is_official(host: &str) -> bool {
    let labels: Vec<&str> = host.split('.').collect();
    match labels.as_slice() {
        [.., "gov"] | [.., "gc", "ca"] | [.., "europa", "eu"] | [.., "nhs", "uk"] => true,
        [.., "gov" | "gob" | "gouv" | "govt", cc] if cc.len() == 2 => true,
        [.., "go", "ke" | "tz" | "ug" | "jp" | "kr" | "id" | "th"] => true,
        _ => is_under(host, PUBLIC_BODIES),
    }
}

/// One of `sites`, or a part of one ("app.tracxn.com").
fn is_under(host: &str, sites: &[&str]) -> bool {
    sites.iter().any(|s| {
        host.strip_suffix(s)
            .is_some_and(|h| h.is_empty() || h.ends_with('.'))
    })
}

/// True when a search names whoever runs the site: "Grindstone accelerator applications" is about
/// grindstonexl.com, "SAB Foundation awards" about sabfoundation.co.za. Only words that begin with a
/// capital or a digit can be a name, and never a place or an everyday word.
pub(crate) fn is_named_in(query: &str, host: &str) -> bool {
    let seen = words(query);
    let labels: Vec<String> = host.split('.').map(|l| l.replace('-', "")).collect();
    let is_place = |name: &str| {
        let mut places = SOUTH_AFRICA.iter().chain(TOWNS);
        places.any(|p| p.replace([' ', '-'], "") == name)
    };
    let everyday = |name: &str| {
        crate::guide::ORDINARY.contains(&name)
            || crate::person::infer(name).is_some()
            || is_place(name)
    };
    (0..seen.len()).any(|i| {
        let mut name = String::new();
        seen[i..]
            .iter()
            .take_while(|w| {
                w.raw
                    .starts_with(|c: char| c.is_uppercase() || c.is_ascii_digit())
            })
            .any(|w| {
                name.push_str(&w.lower);
                let is_label = |l: &String| {
                    (name.len() >= 4 && *l == name) || (name.len() >= 8 && l.starts_with(&name))
                };
                labels.iter().any(is_label) && !everyday(&name)
            })
    })
}

/// Sites that sell facts about companies and investors. Never the page of a programme, and mostly
/// behind a login.
pub(crate) fn is_database(host: &str) -> bool {
    const DATABASES: &[&str] = &[
        "pitchbook.com",
        "cbinsights.com",
        "crunchbase.com",
        "tracxn.com",
        "dealroom.co",
        "crustdata.com",
        "parsers.vc",
        "startuplist.africa",
        "zoominfo.com",
        "rocketreach.co",
    ];
    is_under(host, DATABASES)
}

/// Sites that repeat other people's calls. Honest, but the page they repeat is the one to show.
pub(crate) fn is_lead(host: &str) -> bool {
    const LEADS: &[&str] = &[
        "grantza.org.za",
        "studentroom.co.za",
        "youthscope.co.za",
        "fundiconnect.co.za",
        "briefly.co.za",
        "smesouthafrica.co.za",
        "opportunitiesforafricans.com",
        "opportunitydesk.org",
        "fundsforngos.org",
        "getvuza.com",
    ];
    LEADS.contains(&host)
}

/// A host dressed up as a public body: anyone can register `.co.za` and `.org.za`.
pub(crate) fn is_lookalike(host: &str) -> bool {
    /// Nothing honest begins or ends with these.
    const NAMES: &[&str] = &[
        "sassa",
        "nsfas",
        "nyda",
        "sedfa",
        "gepf",
        "sarsefiling",
        "sayouth",
        "nhbrc",
    ];
    /// Whole words only: "equifax" and "sarsaparilla" are honest.
    const WORDS: &[&str] = &["uif", "sars", "rdp", "cipc"];
    let za = host.ends_with(".za") || host.contains("-za.") || host.contains(".za.");
    !is_official(host)
        && host.split(['.', '-']).any(|part| {
            let named = |n: &&str| part.starts_with(n) || part.ends_with(n);
            WORDS.contains(&part)
                || (part != "sassafras" && NAMES.iter().any(named))
                || (part.ends_with("gov") && (za || NAMES.iter().any(|n| part.contains(n))))
                // Gauteng's own job site is "GPG Professional Job Centre".
                || (za && part.starts_with("gpg"))
        })
}

// ---------------------------------------------------------------------------------------------
// Scams
// ---------------------------------------------------------------------------------------------

/// Wording honest programmes don't use. Checked only on pages that aren't official, because
/// official pages quote these to warn people.
const TRAPS: &[&str] = &[
    "blacklisted welcome",
    "blacklisted clients welcome",
    "bad credit welcome",
    "loans for blacklisted",
    "no credit check",
    "debt review welcome",
    "forex signals",
    "trade forex",
    "forex trading account",
    "crypto signals",
    "binary options",
    "double your money",
    "online casino",
    "free spins",
    "betting tips",
    "multi level marketing",
    "network marketing opportunity",
    "recruit others and earn",
    "you have been selected to receive",
];

/// What scams promise and ask for, and what honest pages say they don't.
const ASKS: &[&str] = &[
    "guaranteed approval",
    "guaranteed loan",
    "guaranteed return",
    "guaranteed profit",
    "guaranteed income",
    "guaranteed grant",
    "guaranteed job",
    "guaranteed placement",
    "guaranteed employment",
    "pay a processing fee",
    "pay a release fee",
    "pay to apply",
    "upfront fee",
    "send your pin",
    "your otp",
    "the otp",
    "one time pin",
];

/// How scams here take money, and what they ask for. An honest page has none of these beside an
/// application.
const TELLS: &[&str] = &[
    "ewallet",
    "e wallet",
    "cash send",
    "cashsend",
    "instant money",
    "via capitec",
    "money market account",
    "blacklisted people",
    "for the blacklisted",
    "for blacklisted",
    "itc clear",
    "same day payout",
    "without a test",
    "in 24 hours and get",
    "back every month",
    "back every week",
    "forex mentorship",
];

/// A fee somebody must pay to apply, to be placed or to be paid out.
const FEES: &[&str] = &[
    "application fee",
    "admin fee",
    "administration fee",
    "processing fee",
    "release fee",
    "clearance fee",
    "activation fee",
    "facilitation fee",
    "placement fee",
    "verification fee",
    "delivery only",
    "title deed",
];

/// These are honest for a race, a course or a conference, so they count only beside money or work
/// that should be free to apply for.
const FEES_FOR_FREE_THINGS: &[&str] = &[
    "registration fee",
    "joining fee",
    "programme fee",
    "training fee",
];
const FREE_THINGS: &[&str] = &[
    "grant",
    "bursary",
    "bursaries",
    "learnership",
    "internship",
    "vacancy",
    "job",
    "loan",
    "funding",
];

/// Line by line, because a menu that says "Bursaries" has nothing to do with a fee further down.
pub(crate) fn is_trap(text: &str) -> bool {
    text.lines().any(is_trap_line)
}

fn is_trap_line(line: &str) -> bool {
    // Prefix match, so "guaranteed returns" and "no credit checks" count too.
    let flat = |t: &str| format!(" {} ", lower_words(t).join(" "));
    let has = |flat: &str, list: &[&str]| list.iter().any(|t| flat.contains(&format!(" {t}")));
    let whole = flat(line);
    // Only what comes before a fee says what it is for: a summit's talks are about funding too.
    let mut free = false;
    let mut asks = |clause: &str| {
        free |= has(&flat(clause), FREE_THINGS);
        asks_for_fee(clause, free)
            || sends_papers(clause)
            || clause.split([',', ':']).any(asks_for_money)
    };
    has(&whole, TRAPS)
        || has(&whole, TELLS)
        || sentences(line).flat_map(|s| s.split(';')).any(&mut asks)
}

/// "Send your ID and bank statement on WhatsApp", or to a free mailbox. At a counter or on the
/// programme's own form the same papers are normal, and so is asking on WhatsApp which to bring.
fn sends_papers(clause: &str) -> bool {
    const SENDS: &[&str] = &["send", "submit", "forward", "email", "share"];
    const PAPERS: &[&str] = &["id", "bank", "documents", "payslip", "statement"];
    let w = lower_words(clause);
    let is = |i: usize, list: &[&str]| w.get(i).is_some_and(|x| list.contains(&x.as_str()));
    let any = |list: &[&str]| (0..w.len()).any(|i| is(i, list));
    let sends = |i: usize| {
        (is(i, SENDS) || (is(i, &["whatsapp"]) && is(i + 1, &["your"])))
            && (i..i + 8).any(|k| is(k, PAPERS))
    };
    (any(&["whatsapp", "gmail", "yahoo", "hotmail"]) || clause.contains("outlook.com"))
        && (0..w.len()).any(sends)
        && !any(&["never", "not", "t"])
}

/// "Registration fee R150", "admin fee of R200": a fee with an amount beside it. "There is no
/// application fee" and "the fee is waived" say no.
fn asks_for_fee(clause: &str, free: bool) -> bool {
    const NO: &[&str] = &[
        "no",
        "not",
        "never",
        "t",
        "without",
        "nobody",
        "cannot",
        "waived",
        "free",
        "refunded",
        "covers",
        "covered",
        "pays",
        "includes",
        "including",
    ];
    let w = lower_words(clause);
    if w.iter().any(|x| NO.contains(&x.as_str())) {
        return false;
    }
    let flat = format!(" {} ", w.join(" "));
    let extra = if free { FEES_FOR_FREE_THINGS } else { &[] };
    FEES.iter().chain(extra).any(|f| {
        flat.find(&format!(" {f}")).is_some_and(|at| {
            let near: Vec<&str> = flat[at..]
                .split(' ')
                .take(9)
                .chain(flat[..at].split(' ').rev().take(4))
                .collect();
            near.iter().any(|x| is_amount(x))
        })
    })
}

/// "r150", "us25" from "US$25", "r12" from "R12 000", or a bare number after "$".
pub(crate) fn is_amount(word: &str) -> bool {
    let digits = word.trim_start_matches(|c: char| c.is_alphabetic());
    let unit = &word[..word.len() - digits.len()];
    !digits.is_empty()
        && digits.chars().all(|c| c.is_ascii_digit())
        && (["r", "us", "zar"].contains(&unit) || (unit.is_empty() && digits.len() < 4))
}

/// "Pay to apply", but not "you never have to pay to apply". Apostrophes split words here, so
/// "won't" ends in "t".
fn asks_for_money(clause: &str) -> bool {
    const NO: &[&str] = &["no", "not", "never", "t", "without", "nobody", "cannot"];
    let flat = format!(" {} ", lower_words(clause).join(" "));
    ASKS.iter()
        .filter_map(|a| flat.find(&format!(" {a}")))
        .any(|at| !flat[..at].split(' ').any(|w| NO.contains(&w)))
}

/// `text` without any sentence that gives a phone number, an email address or a web address. On a
/// page that isn't official those are where a scam, or a page written to steer the model, sends
/// people. The card's own link is the way in.
pub(crate) fn without_contacts(text: &str) -> String {
    without_contacts_but(text, "")
}

/// The same for a line written from an official page: the numbers and addresses in `page` may stay,
/// and one from anywhere else goes.
pub(crate) fn without_contacts_but(text: &str, page: &str) -> String {
    let page = page.to_lowercase();
    let theirs = phones(&page);
    // "+27 82 …" and "082 …" are one number. A longer run is several of them.
    let own = |number: &str| match number.len() {
        10..=12 => number[number.len() - 9..].to_string(),
        _ => number.to_string(),
    };
    let is_theirs = |number: &String| {
        theirs.iter().any(|t| {
            // "0800 00 7277 24 hours a day": too few digits are left for another number.
            let more = number.len().saturating_sub(t.len()) < 7 && number.contains(&own(t));
            t.contains(&own(number)) || more
        })
    };
    let strange = |s: &str| {
        !phones(s).iter().all(is_theirs)
            || s.split_whitespace().any(|raw| {
                let w = raw
                    .trim_matches(|c: char| !c.is_alphanumeric())
                    .to_lowercase();
                let address = raw.contains('@')
                    || w.contains("://")
                    || w.starts_with("www.")
                    || !crate::draft::links_in(&w, 1).is_empty();
                address && (w.is_empty() || !page.contains(&w))
            })
    };
    sentences(text)
        .filter(|s| !strange(s))
        .collect::<String>()
        .trim()
        .to_string()
}

/// The digits of every phone number in a text.
fn phones(text: &str) -> Vec<String> {
    let mut out = Vec::new();
    for range in phone_ranges(text, true) {
        out.push(text[range].chars().filter(char::is_ascii_digit).collect());
    }
    out
}

// ---------------------------------------------------------------------------------------------
// Saying sensitive things about the reader
// ---------------------------------------------------------------------------------------------

/// `text` without any sentence that tells the reader something sensitive about themselves ("as a
/// young Black woman…") or decides for them ("you qualify"). "People over 60 may apply" and "if
/// you're over 60" say who a page is for, so they stay.
pub(crate) fn without_echo(text: &str) -> String {
    sentences(text)
        .filter(|s| !echoes(s))
        .collect::<String>()
        .trim()
        .to_string()
}

pub(crate) fn sentences(text: &str) -> impl Iterator<Item = &str> {
    let mut from = 0;
    text.char_indices()
        .filter(|(i, c)| {
            // Not inside "R1.5 million" or "sars.gov.za".
            matches!(c, '.' | '!' | '?')
                && text[i + c.len_utf8()..]
                    .chars()
                    .next()
                    .is_none_or(char::is_whitespace)
        })
        .map(|(i, c)| i + c.len_utf8())
        .chain([text.len()])
        .filter_map(move |end| {
            let part = (end > from).then(|| &text[from..end]);
            from = end.max(from);
            part
        })
}

fn echoes(sentence: &str) -> bool {
    const TRAITS: &[&str] = &[
        "woman",
        "women",
        "female",
        "man",
        "male",
        "young",
        "youth",
        "youthful",
        "old",
        "older",
        "elderly",
        "senior",
        "pensioner",
        "aged",
        "age",
        "black",
        "white",
        "coloured",
        "indian",
        "african",
        "race",
        "disabled",
        "disability",
        "citizen",
        "resident",
        "foreigner",
        "poor",
        "income",
        "township",
        "rural",
        "christian",
        "muslim",
        "pregnant",
        "ill",
        "sick",
        "under",
        "over",
    ];
    let w = lower_words(&sentence.replace(['’', '\''], ""));
    let near = |from: usize, n: usize| {
        w.iter()
            .skip(from)
            .take(n)
            .any(|x| TRAITS.contains(&x.as_str()))
    };
    // "Proof of your income" and "your old card" are about papers.
    let is_plain = |i: usize| w.get(i).is_some_and(|x| x == "income" || x == "old");
    (0..w.len()).any(|i| {
        let after = |marker: &[&str]| w[i..].iter().take(marker.len()).eq(marker.iter());
        let iffy =
            i > 0 && ["if", "when", "whether", "unless", "once"].contains(&w[i - 1].as_str());
        if iffy {
            return false;
        }
        let decides = [
            &["you", "qualify"][..],
            &["you", "are", "eligible"],
            &["youre", "eligible"],
            &["you", "meet", "the"],
        ];
        decides.iter().any(|d| after(d))
            || (after(&["youre"]) && near(i + 1, 4))
            || (after(&["you", "are"]) && near(i + 2, 4))
            || (after(&["as", "a"]) && near(i + 2, 3))
            || (after(&["as", "an"]) && near(i + 2, 3))
            || (after(&["your"]) && near(i + 1, 1) && !is_plain(i + 1))
    })
}

// ---------------------------------------------------------------------------------------------
// Dates a page really gives
// ---------------------------------------------------------------------------------------------

/// True when `ymd` is written in `text`: "2027-01-22", "22 January 2027", "January 22nd, 2027",
/// "22/01/2027", or in another language with the day and year around one word. A day and month
/// without a year count only when the page was `published` in the twelve months before.
pub(crate) fn states_date(text: &str, ymd: &str, published: Option<&str>) -> bool {
    const MONTHS: [&str; 12] = [
        "january",
        "february",
        "march",
        "april",
        "may",
        "june",
        "july",
        "august",
        "september",
        "october",
        "november",
        "december",
    ];
    let Some(day_no) = date::parse_ymd(ymd) else {
        return false;
    };
    let part = |r: Range<usize>| ymd[r].parse::<u32>().unwrap_or(0);
    let (y, m, d) = (part(0..4), part(5..7), part(8..10));
    let mut w = lower_words(text);
    // "The 28th of February".
    w.retain(|x| x != "of");
    let num = |i: usize| -> Option<u32> {
        let t = w.get(i)?;
        let t = ["st", "nd", "rd", "th"]
            .iter()
            .find_map(|s| t.strip_suffix(s))
            .unwrap_or(t);
        t.parse().ok()
    };
    // Some(true) for the right month, Some(false) for another one, None for any other word.
    let month = |i: usize| -> Option<bool> {
        let t = w.get(i)?;
        let hit = MONTHS
            .iter()
            .position(|n| *n == t || (t.len() >= 3 && t.len() <= 4 && n.starts_with(t.as_str())))?;
        Some(hit as u32 + 1 == m)
    };
    let word = |i: usize| w.get(i).is_some_and(|t| t.chars().all(char::is_alphabetic));
    let recent = published
        .and_then(date::parse_ymd)
        .is_some_and(|p| (0..=366).contains(&(day_no - p)));
    (0..w.len()).any(|i| {
        // 2027-01-22, 22/01/2027
        let numeric = (num(i) == Some(y) && num(i + 1) == Some(m) && num(i + 2) == Some(d))
            || (num(i) == Some(d) && num(i + 1) == Some(m) && num(i + 2) == Some(y));
        // 22 January 2027, 22 janvier 2027
        let day_first = num(i) == Some(d)
            && word(i + 1)
            && num(i + 2) == Some(y)
            && month(i + 1) != Some(false);
        // January 22, 2027
        let month_first = month(i) == Some(true) && num(i + 1) == Some(d) && num(i + 2) == Some(y);
        // 22 January, with no year after it
        let no_year = |at: usize| num(at).is_none_or(|n| n < 1000);
        let bare = recent
            && ((num(i) == Some(d) && month(i + 1) == Some(true) && no_year(i + 2))
                || (month(i) == Some(true) && num(i + 1) == Some(d) && no_year(i + 2)));
        numeric || day_first || month_first || bare
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use model::Audience;

    fn founder() -> Profile {
        Profile {
            kind: Audience::Individual,
            organization: "KasiRoute".into(),
            website: "https://kasiroute.example/".into(),
            links: vec!["https://github.com/naledik".into()],
            ..Default::default()
        }
    }

    fn guard(name: &str, email: &str) -> Guard {
        Guard::person(name, email, &founder())
    }

    fn story(goals: &str) -> Profile {
        Profile {
            kind: Audience::Individual,
            goals: goals.into(),
            ..Default::default()
        }
    }

    /// "I have [HIV] and a job": the text, what must be left of it, and what must go.
    fn row(marked: &str) -> (String, String, Vec<&str>) {
        let parts: Vec<&str> = marked.split(['[', ']']).collect();
        let left: String = parts.iter().step_by(2).copied().collect();
        let left = squash(&left).replace(" ,", ",").replace(" .", ".");
        let gone = parts.into_iter().skip(1).step_by(2).collect();
        (marked.replace(['[', ']'], ""), left, gone)
    }

    fn fields<const N: usize>(line: &str) -> [&str; N] {
        let parts: Vec<&str> = line.splitn(N, " | ").collect();
        parts.try_into().expect("a field for each")
    }

    #[test]
    fn a_draft_never_suggests_what_is_private() {
        for item in [
            "LGBT activism",
            "Church choir",
            "Living with HIV",
            "Wheelchair basketball",
            "Bipolar support",
            "Refugee rights",
            "Finding work with a criminal record",
            "Trade union organising",
            "Black women in tech",
            "Getting out of debt",
        ] {
            assert!(is_sensitive(item), "{item}");
        }
        for item in [
            "health tech",
            "political science",
            "machine learning",
            "medical diagnostics",
            "Diabetes app",
            "credit unions",
            "Installing blinds",
            "Black soap",
            "engaging teaching",
            "Debtors clerk with six years behind me",
            "Nurse in Christiana",
        ] {
            assert!(!is_sensitive(item), "{item}");
        }
    }

    #[test]
    fn nothing_that_names_them_gets_into_a_search() {
        let g = guard("Naledi van der Khoza", "n.khoza88@mail.example");
        for q in [
            "Naledi Khoza founder grants",
            "khoza, naledi startup",
            "KasiRoute competitors",
            "site:kasiroute.example funding",
            "naledik github",
            "n.khoza88 startup",
            "n khoza88",
            "naledi.k@mail.example grants",
            "0821234567 grant",
            "082 123 4567 grant",
        ] {
            assert!(g.leaks(q), "{q}");
        }
        for q in [
            "minibus taxi technology startup grants Gauteng 2027",
            "Naledi municipality small business support",
            "women founders accelerator South Africa 2027",
            "R1 200 000 seed grant call for proposals 2026 2027",
        ] {
            assert!(!g.leaks(q), "{q}");
        }
    }

    #[test]
    fn names_that_are_ordinary_words_dont_block_ordinary_searches() {
        let g = guard("Grant Naidoo", "founder@mail.example");
        assert!(!g.leaks("startup grant South Africa founder programmes"));
        assert!(g.leaks("Grant Naidoo startup"));
        assert_eq!(
            g.scrub("I need a grant for my app"),
            "I need a grant for my app"
        );
        let one = guard("Lucky", "student@mail.example");
        assert!(!one.leaks("lucky draw rules student bursary"));
        assert!(one.leaks("Lucky student bursary"));
    }

    #[test]
    fn a_surname_we_were_never_told() {
        let g = guard("Naledi", "n.khoza88@mail.example");
        for (text, want) in [
            (
                "Naledi Khoza, building a trip planner",
                ", building a trip planner",
            ),
            ("Naledi van der Merwe from Soweto", "from Soweto"),
            ("I'm Naledi. Soweto born", "I'm. Soweto born"),
            ("Built by Khoza and friends", "Built by and friends"),
            ("ID 9202204720082, no company yet", "ID, no company yet"),
        ] {
            assert_eq!(g.scrub(text), want);
        }
        assert!(g.leaks("Khoza startup") && g.leaks("9202204720082"));
        let plain = guard("Sam", "grant.writer@mail.example");
        assert_eq!(
            plain.scrub("I need a grant and a writer"),
            "I need a grant and a writer"
        );
    }

    #[test]
    fn scrubbing_keeps_the_sense_and_removes_the_person() {
        let g = guard("Naledi Khoza", "n.khoza88@mail.example");
        let out = g.scrub(
            "I'm Naledi Khoza and I'm building KasiRoute (https://kasiroute.example), a trip \
             planner for taxi commuters. Mail n.khoza88@mail.example or call 082 123 4567. \
             I need R1 200 000 before 2027.",
        );
        assert_eq!(
            out,
            "I'm and I'm building my project a trip planner for taxi commuters. Mail or call. \
             I need R1 200 000 before 2027."
        );
        assert!(!g.leaks(&out), "{out}");
        assert_eq!(g.scrub("Naledi wants customers"), "wants customers");
    }

    #[test]
    fn a_guard_says_nothing_when_printed_and_a_business_has_none() {
        assert_eq!(
            format!("{:?}", guard("Naledi Khoza", "n@mail.example")),
            "Guard(on)"
        );
        assert!(!guard("", "").leaks("startup grants South Africa"));
        let acme = Profile {
            headline: "Office cleaning, call 082 123 4567".into(),
            organization: "Acme Cleaning".into(),
            website: "https://acme.example".into(),
            ..Default::default()
        };
        let (copy, g) = private_copy(&acme, "Acme Cleaning", "hello@acme.example");
        assert_eq!(copy, acme, "a business's profile is passed on untouched");
        assert_eq!(format!("{g:?}"), "Guard(off)");
        assert!(!g.leaks("Acme Cleaning hello@acme.example"));
    }

    #[test]
    fn prompts_get_a_copy_without_the_person_in_it() {
        let me = Profile {
            headline: "Building KasiRoute, trip planning for taxi commuters".into(),
            stage: "building".into(),
            location: "12 Vilakazi Street, Soweto 1804, South Africa".into(),
            goals: "Naledi Khoza here. First pilot with a taxi association.".into(),
            interests: vec!["KasiRoute".into(), "public transport".into()],
            facts: Some(model::Facts::new(&["youth", "woman"])),
            ..founder()
        };
        let (copy, g) = private_copy(&me, "Naledi Khoza", "n.khoza88@mail.example");
        assert_eq!(
            copy.headline,
            "Building my project, trip planning for taxi commuters"
        );
        assert_eq!(copy.location, "Soweto, South Africa");
        let bare = Profile {
            location: "Randburg".into(),
            ..me.clone()
        };
        let (bare, _) = private_copy(&bare, "Naledi Khoza", "n.khoza88@mail.example");
        assert_eq!(bare.location, "Randburg, South Africa");
        assert_eq!(copy.goals, "here. First pilot with a taxi association.");
        assert_eq!(copy.interests, ["my project", "public transport"]);
        assert_eq!(
            copy.facts, me.facts,
            "kept for matching; no prompt prints them"
        );
        let all = format!("{} {:?} {}", copy.organization, copy.links, copy.website);
        assert!(!g.leaks(&all) && copy.organization.is_empty() && copy.links.is_empty());
    }

    #[test]
    fn places() {
        assert_eq!(complete_place("Soweto"), "Soweto, South Africa");
        assert_eq!(
            complete_place("Durban, South Africa"),
            "Durban, South Africa"
        );
        assert_eq!(complete_place("Berlin"), "Berlin");
        for (raw, want) in [
            ("Paris 11e, France", "Paris, France"),
            ("Gqeberha", "Gqeberha"),
            ("12 Vilakazi Street Soweto", "Soweto"),
            ("Port St Johns", "Port St Johns"),
            (
                "Flat 3, 9 Long St, Cape Town, 8001, South Africa",
                "Cape Town, South Africa",
            ),
        ] {
            assert_eq!(place(raw), want);
        }
    }

    #[test]
    fn official_sites_and_their_imitations() {
        for h in [
            "sars.gov.za",
            "gov.za",
            "gov.uk",
            "service.gov.uk",
            "usa.gov",
            "nsfas.org.za",
            "my.nsfas.org.za",
            "govt.nz",
            "ird.govt.nz",
            "service-public.gouv.fr",
            "kra.go.ke",
            "nhs.uk",
        ] {
            assert!(is_official(h), "{h}");
            assert!(!is_lookalike(h), "{h}");
        }
        for h in [
            "srd-sassa.org.za",
            "srdsassagov.co.za",
            "nsfas-apply.co.za",
            "sassagov.com",
        ] {
            assert!(is_lookalike(h) && !is_official(h), "{h}");
        }
        for h in [
            "sunnydale.co.za",
            "equifax.co.za",
            "sassafras.co.za",
            "mygov.scot",
            "mygov.in",
            "go.com",
            "studentroom.co.za",
        ] {
            assert!(!is_lookalike(h) && !is_official(h), "{h}");
        }
        assert!(is_lead("studentroom.co.za") && !is_lead("sars.gov.za"));
    }

    #[test]
    fn a_search_for_an_organisation_finds_its_own_site() {
        for (query, host) in [
            (
                "Grindstone accelerator applications 2027",
                "grindstonexl.com",
            ),
            ("Riversands I-Hub applications open", "riversandsihub.co.za"),
            (
                "SAB Foundation social innovation awards",
                "sabfoundation.co.za",
            ),
            ("apply to 22 On Sloane residency", "22onsloane.co"),
            (
                "The Innovation Hub incubation Gauteng",
                "theinnovationhub.com",
            ),
            ("Injini education accelerator", "injini.africa"),
            ("Black Sash free paralegal advice", "blacksash.org.za"),
        ] {
            assert!(is_named_in(query, host), "{query} {host}");
        }
        for (query, host) in [
            ("Grindstone accelerator applications", "businesschain.us"),
            ("startup incubator applications", "incubatorlist.com"),
            ("Scholarships for teachers", "scholarshipset.com"),
            ("Johannesburg startup incubator", "johannesburgtoday.co.za"),
            ("South Africa founders fund", "southafricangrants.co.za"),
            ("KwaZulu-Natal bursaries", "kwazulunatalnews.co.za"),
            ("Health technology pilots", "health24.com"),
        ] {
            assert!(!is_named_in(query, host), "{query} {host}");
        }
    }

    #[test]
    fn scam_wording_is_caught_and_honest_wording_is_not() {
        for t in [
            "Personal loans, guaranteed approval in 5 minutes",
            "Blacklisted? Welcome: no credit checks",
            "Join our multi-level marketing team",
            "Learn to trade forex and quit your job",
            "Guaranteed returns of 20% a month",
            "No paperwork. Pay a processing fee of R350 and get your money today",
            "Pay to apply before Friday",
        ] {
            assert!(is_trap(t), "{t}");
        }
        for t in [
            "Gambling Board bursary for unemployed graduates",
            "There is no application fee",
            "Applications are free and close on 22 January 2027",
            "Accelerator for payments and crypto infrastructure startups",
            "Credit: up to R50 000 in cloud credits",
            "You never have to pay to apply for this bursary.",
            "There are no upfront fees",
            "We won't ask you to pay a processing fee or send your PIN.",
        ] {
            assert!(!is_trap(t), "{t}");
        }
    }

    #[test]
    fn nothing_sensitive_is_said_about_the_reader() {
        for t in [
            "As a young founder in Soweto, this fits you.",
            "Because you're a woman in tech, this suits you.",
            "Your age qualifies you.",
            "You are over 60, so this applies.",
            "As a Black-owned business you score higher.",
            "You qualify for this women-only grant.",
            "You're eligible for the rebate.",
        ] {
            assert_eq!(without_echo(t), "", "{t}");
        }
        for t in [
            "Open to women-led startups, paid as a grant of up to R100 000.",
            "The page says homeowners over 60 may apply.",
            "If you're over 60, the metro takes the full rebate off.",
            "It backs early transport products, which is what you're building.",
            "Your project fits its focus on public transport.",
            "Check on sars.gov.za whether you qualify for the R1.5 million limit.",
            "Take your ID and proof of your income to the municipal office.",
            "Hand in your old card at the counter.",
        ] {
            assert_eq!(without_echo(t), t, "{t}");
        }
        assert_eq!(
            without_echo("It backs transport startups. As a young woman you stand out."),
            "It backs transport startups."
        );
        assert_eq!(
            without_echo("As a young founder you could get R1.5 million. It is a grant."),
            "It is a grant."
        );
    }

    #[test]
    fn a_date_counts_only_when_the_page_gives_it() {
        let d = "2027-01-22";
        for t in [
            "Closes 2027-01-22 at noon",
            "Applications close on 22 January 2027.",
            "Closing date: January 22nd, 2027",
            "Closes 22/01/2027",
            "Date limite : 22 janvier 2027",
            "Closes 22 Jan 2027",
            "On or before the 22nd of January 2027",
        ] {
            assert!(states_date(t, d, None), "{t}");
        }
        for t in [
            "Closes 22 February 2027",
            "Closes 23 January 2027",
            "Closes 22 January 2026",
            "Closes in January 2027",
            "22 startups, founded 2027",
            "Closes 22 January",
        ] {
            assert!(!states_date(t, d, None), "{t}");
        }
        assert!(states_date("Closes 22 January", d, Some("2026-12-01")));
        assert!(
            !states_date("Closes 22 January", d, Some("2025-01-05")),
            "last year's page"
        );
        assert!(!states_date(
            "Closes 22 January 2026",
            d,
            Some("2026-12-01")
        ));
    }

    #[test]
    fn a_name_in_any_case_and_inside_an_address() {
        for (name, email, text, want) in [
            (
                "kagiso",
                "kagisomokoena@mail.example",
                "Kagiso Mokoena, engineer",
                ", engineer",
            ),
            (
                "Kagiso",
                "kagisomokoena@mail.example",
                "I am kagiso mokoena, engineer",
                "I am, engineer",
            ),
            (
                "Kagiso",
                "kmokoena@mail.example",
                "Built by K. Mokoena at night",
                "Built by K. at night",
            ),
            ("Jo", "joanna@mail.example", "Jo Dlamini, tutor", ", tutor"),
            (
                "Thandeka Zinhle",
                "tz@mail.example",
                "Thandeka Zinhle Dube, nurse",
                ", nurse",
            ),
            (
                "Nomsa",
                "nomsa@mail.example",
                "Nomsa K. Zulu, spaza owner",
                ", spaza owner",
            ),
        ] {
            let g = Guard::person(name, email, &Profile::default());
            assert_eq!(g.scrub(text), want, "{name} {email}");
            assert!(g.leaks(text), "{text}");
        }
        let grace = Guard::person("Grace", "grace@mail.example", &Profile::default());
        assert!(!grace.leaks("three months grace period on student fees"));
    }

    #[test]
    fn a_handle_made_from_their_name() {
        let plain = Guard::for_draft("Naledi", "nk@mail.example");
        let links = [
            "https://github.com/naledi-khoza9",
            "https://github.com/kasiroute",
        ];
        let guard = plain.with_handles(&links.map(String::from));
        assert!(!plain.leaks("route planners by Khoza"), "nothing told us");
        for t in ["route planners by Khoza", "fork of naledi-khoza9"] {
            assert!(guard.leaks(t), "{t}");
        }
        assert_eq!(
            guard.scrub("Planners by naledi-khoza9 and K. Khoza"),
            "Planners by and K."
        );
        // Any other handle may be what they're building.
        assert_eq!(guard.scrub("kasiroute for taxis"), "kasiroute for taxis");
        for (address, theirs) in [
            ("https://github.com/naledi-khoza9", true),
            ("https://khozadesigns.example/about", true),
            ("https://kasiroute.example/about", false),
            ("https://github.com/kasiroute", false),
        ] {
            assert_eq!(guard.is_in_address(address), theirs, "{address}");
        }
        // Two letters are anywhere, and a business has no guard.
        let short = Guard::for_draft("Bo", "x@mail.example");
        assert!(!short.is_in_address("https://roboworks.example"));
        assert!(!Guard::default().is_in_address("https://github.com/naledi"));
    }

    #[test]
    fn someone_elses_name_after_a_word_for_them() {
        let g = Guard::person("Saroj", "saroj54@mail.example", &Profile::default());
        assert_eq!(
            g.scrub("Fees for my grandson Arjun Pillay at varsity"),
            "Fees for my grandson at varsity"
        );
        for t in [
            "help my daughter Grade 10 maths",
            "my friend at the University of Pretoria, my sister in Durban",
        ] {
            assert_eq!(g.scrub(t), t);
        }
    }

    #[test]
    fn a_project_however_it_is_spaced() {
        for (org, text) in [
            ("ClinicQueue", "Clinic Queue is a booking app"),
            ("Clinic Queue", "ClinicQueue is a booking app"),
            ("Clinic Queue", "clinicqueue is a booking app"),
        ] {
            let p = Profile {
                organization: org.into(),
                ..founder()
            };
            let g = Guard::person("Sam", "sam@mail.example", &p);
            assert_eq!(g.scrub(text), "my project is a booking app");
            assert!(g.leaks(text));
        }
        let cleared = Profile {
            goals: "A booking app, clinicqueue.example".into(),
            ..Default::default()
        };
        let g = Guard::person("Sam", "sam@mail.example", &cleared);
        assert_eq!(g.scrub(&cleared.goals), "A booking app,");
    }

    #[test]
    fn numbers_and_streets_however_they_are_written() {
        let g = Guard::person("Sam", "sam@mail.example", &Profile::default());
        for t in [
            "(082) 123-4567",
            "082.123.4567",
            "082/123/4567",
            "+27 (0)82 123 4567",
            "call us 27 82 123 4567",
            "R 082 123 4567",
            "082 123 4567 rand",
            "2027/2028 082 123 4567",
            "2019/123456/07",
            "2027-82 555 0142",
            "9001015800087",
        ] {
            assert!(g.leaks(t), "{t}");
        }
        for t in [
            "2027/01/22",
            "R1 200 000",
            "50 000 - 100 000 people",
            "R 250 000 000",
            "EUR 50 000-100 000",
            "ZAR 50 000-250 000",
            "50 000-100 000 euros",
            "KES 5000000",
            "the 2026/2027 12-month learnership",
            "2027/2028 100 placements",
            "by 2027-01-31 12:00",
        ] {
            assert!(!g.leaks(t), "{t}");
        }
        for (raw, want) in [
            ("Vilakazi Street 12, Soweto", "Soweto"),
            ("Zone 3, Diepkloof, Soweto", "Diepkloof, Soweto"),
            ("Stand 1187, Tembisa", "Tembisa"),
            ("Room 12, Denver Hostel, Johannesburg", "Johannesburg"),
            (
                "Sunrise Retirement Village, Pietermaritzburg",
                "Pietermaritzburg",
            ),
            ("Plot 14 Bapsfontein", "Bapsfontein"),
        ] {
            assert_eq!(place(raw), want, "{raw}");
        }
    }

    #[test]
    fn what_scams_here_ask_for() {
        for t in [
            "NYDA grant R50 000 available. Registration fee R150 to secure your spot",
            "Learnership 2027 apply now! Admin fee of R200 payable on application",
            "Seed funding for African startups. Application fee: $25",
            "Send a copy of your ID and bank statement on WhatsApp",
            "Unlock your R350 grant: enter your OTP to confirm",
            "Loans from R5000, blacklisted people welcome, same day payout",
            "Guaranteed job placement after a R950 training fee",
            "Guaranteed approval, blacklisted welcome. WhatsApp your ID and bank statement.",
            "Learnership 2027. Training fee: R850 before you start",
            "WhatsApp your ID and bank statement to get paid today",
            "Submit your payslip to loans4u@outlook.com",
        ] {
            assert!(is_trap(t), "{t}");
        }
        for t in [
            "The R150 application fee is waived for bursary applicants",
            "Full tuition R58 000 a year, registration fee R7 000 due in January",
            "Bursary covers tuition, registration fees and R12 000 for books",
            "Half marathon, R250 registration fee",
            "Rates rebate: bring your ID and a bank statement to the counter",
            "Bring your title deed or lease to apply for the rates rebate",
            "NSFAS will never ask you for your OTP",
            "WhatsApp 0600 123 456 for clinic times",
            "Fees: registration fee R1 500, tuition R38 000 a year.\n\n[Bursaries](/bursaries) [Contact](/contact)",
            "[Home](/) [Bursaries](/bursaries)\n\nFees: registration fee R1 500, tuition R38 000 a year.",
            "Registration fee: R950 for two days. Talks on hiring, sales and funding.",
            "Never send your ID or bank statement on WhatsApp.",
            "Training fee: R850, certificate included.",
            "Please note that this is not a guaranteed job after the twelve months.",
            "Lost your papers? WhatsApp us and we tell you which documents to bring.",
            "The African Development Bank's economic outlook for 2027",
        ] {
            assert!(!is_trap(t), "{t}");
        }
    }

    #[test]
    fn imitations_at_either_end_of_a_name() {
        for h in [
            "srdsassa.co.za",
            "sassastatuscheck.co.za",
            "nsfasapplication.co.za",
            "nydagrant.co.za",
            "sars-refund.co.za",
            "sarsefiling-login.co.za",
            "cipc-registration.co.za",
            "labour-gov.co.za",
            "gpgprofessional-jobcentre.co.za",
            "gepfclaims.co.za",
        ] {
            assert!(is_lookalike(h), "{h}");
        }
        for h in [
            "joburg.org.za",
            "sarsefiling.co.za",
            "legal-aid.co.za",
            "ccma.org.za",
            "gepf.co.za",
            "pprotect.org",
            "jobs.gauteng.gov.za",
        ] {
            assert!(is_official(h) && !is_lookalike(h), "{h}");
        }
        // uFiling's address isn't confirmed, so it is treated like any other site.
        for h in [
            "cipconsulting.co.za",
            "sarson.co.za",
            "ufiling.co.za",
            "gpgtools.org",
        ] {
            assert!(!is_lookalike(h) && !is_official(h), "{h}");
        }
    }

    #[test]
    fn the_link_is_the_only_way_out_of_a_card() {
        for t in [
            "WhatsApp your details to 081 234 5678.",
            "Email your CV to grants.office@mail.example today.",
            "Apply at bit.ly/zz-grant before Friday.",
        ] {
            assert_eq!(without_contacts(t), "", "{t}");
        }
        assert_eq!(
            without_contacts("A grant of up to R1.5 million. Call 081 234 5678 now."),
            "A grant of up to R1.5 million."
        );
        let degrees = "Full-cost bursary for B.Com, B.Sc, B.Ed and B.Tech students.";
        assert_eq!(without_contacts(degrees), degrees);

        // An official page's own ways to reach it stay, however they are written.
        let page = "https://www.fund.gov.za/apply Call 0800 60 10 11 or +27 (0)33 394 2190 / 082 555 0142. \
                    Mail Grants@fund.gov.za.";
        for t in [
            "Call 080 060 1011 on weekdays.",
            "Call 0800601011.",
            "WhatsApp +27 82 555 0142.",
            "Mail grants@fund.gov.za, or go to www.fund.gov.za/apply.",
            "Call 0800 60 10 11 24 hours a day.",
        ] {
            assert_eq!(without_contacts_but(t, page), t);
            assert_eq!(without_contacts(t), "", "{t}");
        }
        for t in [
            "Call 081 234 5678.",
            "Call 0800 60 10 11 or 081 234 5678.",
            "Call 0800 60 10 11/081 234 5678.",
            "Mail grants@fund.example.",
            "Mail grants @ fund.example.",
            "Apply at bit.ly/zz-grant.",
        ] {
            assert_eq!(without_contacts_but(t, page), "", "{t}");
        }
    }

    #[test]
    fn race_and_health_said_of_themselves_stay_here() {
        let g = Guard::person("Sam", "sam@mail.example", &Profile::default());
        for (text, want) in [
            (
                "I have epilepsy and look for work from home",
                "I have and look for work from home",
            ),
            (
                "My son is autistic. He starts school in January",
                "My son is. He starts school in January",
            ),
            (
                "Caring for my mother, who has dementia",
                "Caring for my mother, who has",
            ),
            (
                "I was recently diagnosed with cancer",
                "I was recently with",
            ),
            (
                "I'm a Black woman building a booking app",
                "I'm a woman building a booking app",
            ),
            ("Free check-ups for my diabetes", "Free check-ups for my"),
        ] {
            assert_eq!(g.scrub(text), want);
        }
        for t in [
            "An app for diabetes patients at rural clinics",
            "We're building an app for people who have epilepsy",
            "I help people with cancer get to hospital",
            "We build wheelchair ramps",
            "My diabetes app has 40 users",
            "We train Black youth to code",
            "I sell black soap at the market",
            "I'm building an HIV screening tool",
        ] {
            assert_eq!(g.scrub(t), t);
        }
        assert!(
            !g.leaks("free TB screening Durban"),
            "they never mentioned TB"
        );
    }

    #[test]
    fn no_query_holds_what_they_told_us_about_their_health() {
        let guard = |p: &Profile| private_copy(p, "Sam", "sam@mail.example");
        let carer = Profile {
            kind: Audience::Individual,
            stage: "caring".into(),
            headline: "Looking after my mother, who has dementia".into(),
            goals: "I'm a Black woman and I have HIV".into(),
            interests: vec!["epilepsy".into(), "gardening".into()],
            ..Default::default()
        };
        let (copy, g) = guard(&carer);
        assert_eq!(
            copy.interests, carer.interests,
            "a topic is what she asks for"
        );
        for q in [
            "dementia day care Durban",
            "HIV clinics Durban",
            "grants for Black women",
            "black friday stall permits",
        ] {
            assert!(g.leaks(q), "{q}");
        }
        assert!(!g.leaks("free TB screening Durban") && !g.leaks("epilepsy support"));
        let nurse = Profile {
            stage: "job".into(),
            headline: "HIV nurse in Soweto".into(),
            goals: "Night shifts, I have epilepsy in the family".into(),
            interests: vec!["HIV".into()],
            skills: vec!["HIV counselling".into(), "wheelchair repairs".into()],
            ..carer.clone()
        };
        let (copy, g) = guard(&nurse);
        assert_eq!(
            (copy.interests.len(), copy.skills.len()),
            (1, 2),
            "her work"
        );
        assert!(!g.leaks("HIV nurse vacancy Soweto") && g.leaks("epilepsy clinic Soweto"));
        let founder = Profile {
            stage: "building".into(),
            industry: "Health tech".into(),
            headline: "Building an HIV self-testing app".into(),
            goals: "I have epilepsy, so I work from home".into(),
            interests: vec!["HIV".into(), "clinics".into()],
            ..carer
        };
        let (copy, g) = guard(&founder);
        assert_eq!(copy.interests, ["HIV", "clinics"], "what they build");
        assert!(!g.leaks("HIV self-testing innovation challenge 2027"));
        assert!(g.leaks("epilepsy innovation challenge 2027"));
    }

    #[test]
    fn what_they_say_of_their_own_goes_and_isnt_searched_for() {
        for marked in [
            "I have [HIV] and I collect my [ARVs] at the [HIV] clinic in Umlazi",
            "I stopped working three years ago because of [diabetes]",
            "I have [asthma]",
            "I have high [blood pressure]",
            "Ngine-[HIV] futhi ngifuna umsebenzi",
            "Ek het [epilepsie]",
            "Ek het [diabetes] en soek werk",
            "I worked as a driver for Putco until [cancer] took my voice",
            "I'm studying but have [epilepsy]",
            "I am living openly and positively, since 2015, with [HIV]",
            "I go to the [diabetes] clinic at Edendale",
            "I need an [HIV] clinic close to home",
            "I need a [wheelchair] ramp at my house",
            "My [cancer] screening was in May",
            "I'm [Black], 28, from Soweto",
            "I'm a young [Black] graduate",
            "I am a [black] farmer in Limpopo",
            "I'm a [Coloured] mother of two",
            // Said without "I", or beside work.
            "[Deaf], looking for work",
            "Being treated for [cancer], looking for remote work",
            "On the waiting list for [dialysis]",
            "Need money for [cancer] treatment",
            "Looking for a support group for [depression]",
            "Retired teacher with [diabetes]",
            "Off work after a [stroke]",
            "In 2015 [TB] took my father",
            "On a [disability] grant, looking for piece jobs",
            "[HIV positive] mother of two",
            "[Coloured] guy from Mitchells Plain",
            "Young, [Black] and gifted",
            "[Black-owned] cleaning company in Midrand",
            "I run a spaza shop and have [diabetes]",
            "I bake and sell cakes but [arthritis] slows me down",
            "I have [diabetes], app developer by trade",
            "I sell clothes, [disabled] since birth",
            "I design jewellery from a [wheelchair]",
            "I sell vetkoek to pay for [dialysis]",
            "I manage [diabetes] with diet",
            "I had [cancer] and now I help people with [cancer]",
            // Their family, and people like them.
            "My mother has [Alzheimer's]",
            "My mother is developing [dementia]",
            "I'm not [disabled] but my wife is [blind]",
            "My two [autistic] children need a school",
            "Mother of two [autistic] children",
            "Father of 3 kids, one with [epilepsy]",
            "Both kids have [asthma]",
            "My wife and kids have [asthma]",
            "Both my parents have [diabetes]",
            "My neighbour helps me with [dialysis]",
            "I'm looking for [autism] education near us, my son is [autistic]",
            "We are [disabled] people looking for work",
            "I'm one of the few [Black] women in my field",
            "As [Black] women we struggle to get loans",
            "It's hard for us [Black] women to get loans",
            "I have [diabetes] and people say I should rest",
        ] {
            let (text, left, gone) = row(marked);
            let (copy, g) = private_copy(&story(&text), "Sam", "sam@mail.example");
            assert_eq!(copy.goals, left);
            let draft = Guard::for_draft("Sam", "sam@mail.example");
            assert_eq!(draft.scrub(&text), left, "in a draft");
            for word in gone {
                assert!(g.leaks(&format!("{word} support group Durban")), "{word}");
            }
        }
    }

    #[test]
    fn what_they_make_run_or_do_for_others_stays() {
        for text in [
            "I'm a South African student",
            "I run a school for autistic children",
            "I run a disability NGO",
            "I own a wheelchair repair shop",
            "Our school for deaf learners",
            "I manage a dialysis unit",
            "I volunteer at a cancer hospice",
            "I'm a nurse in an HIV ward",
            "I coach blind runners",
            "I work with stroke survivors",
            "We need a 2 TB server",
            "I repair two-stroke engines",
            // What they make.
            "I have a diabetes app",
            "We detect TB from a cough",
            "Early detection of cervical cancer using phone cameras",
            "Dementia care platform for families",
            "I'm developing a platform for dementia care",
            "My app helps with diabetes",
            "My dementia care app has 40 users",
            "An app for epilepsy",
            "A campaign against TB",
            "I want to start a school for autistic kids",
            "Ek bou 'n app vir mense met epilepsie",
            // What they do.
            "We offer free HIV testing and TB screening",
            "We offer HIV and TB screening",
            "We help with HIV testing",
            "I'm an HIV counsellor",
            "Anxiety coach for teenagers",
            "I'm a driver for the TB clinic",
            "I teach epilepsy first aid",
            "I study diabetes at UKZN",
            // Whom they do it for.
            "I do home-based care for TB and HIV patients",
            "I counsel HIV/TB patients",
            "I look after Alzheimer's patients",
            "A school for the blind in Worcester",
            "My school for autistic kids",
            "I'm a mom who runs a school for autistic kids",
            "A support group for mothers of children with autism",
            "My patients are children with cancer",
            "Our crèche takes children with disabilities",
            "I'm a mentor to Black women",
            "I sell clothes for pregnant women",
            "Ek werk met kinders wat outisties is",
            // Words for race that aren't about race.
            "I cook Indian and Thai food in Phoenix",
            "I'm learning Indian dance",
            "I need a second-hand bakkie, white, with a canopy",
        ] {
            let (copy, _) = private_copy(&story(text), "Sam", "sam@mail.example");
            assert_eq!(copy.goals, text);
            assert_eq!(told_in(text), [""; 0], "{text}");
        }
    }

    #[test]
    fn a_word_they_told_us_is_never_searched_for_unless_they_ask() {
        let private = |p: &Profile| private_copy(p, "Sam", "sam@mail.example");
        let hiv = "I have HIV and I collect my ARVs at the HIV clinic in Umlazi";
        let mother = "I look after my mother, who has dementia";
        for (goals, query, blocked) in [
            (hiv, "HIV clinic Umlazi", true),
            (hiv, "HIV support group Durban", true),
            (mother, "dementia support group Bellville", true),
            (
                "I run a school for autistic children",
                "funding for autistic learners schools Gauteng",
                false,
            ),
            (
                "I'm a South African student",
                "South African student bursaries engineering",
                false,
            ),
        ] {
            assert_eq!(private(&story(goals)).1.leaks(query), blocked, "{query}");
        }

        // A note is a request, for that search only.
        let (_, g) = private(&story(mother));
        let note = "dementia support group near Bellville".to_string();
        let asked = model::Steering {
            notes: vec![note.clone()],
            ..Default::default()
        };
        let (steering, asking) = g.steering(&asked);
        assert_eq!(steering.notes, [note]);
        assert!(!asking.leaks("dementia support group Bellville"));
        assert!(g.leaks("dementia support group Bellville"));

        // So are topics and skills. The story itself still loses the word.
        let topic = Profile {
            interests: vec!["dementia day care".into()],
            ..story(mother)
        };
        let (copy, g) = private(&topic);
        assert_eq!(copy.interests, topic.interests);
        assert_eq!(copy.goals, "I look after my mother, who has");
        assert!(!g.leaks("dementia day care Durban"));
    }

    /// "name | address before the @ | text": what stands in brackets goes, and nothing else.
    #[test]
    fn a_name_goes_and_what_only_looks_like_one_stays() {
        for line in [
            // In any language, in any case, with everything that belongs to it.
            "Thandi | x | Igama lami [nguThandi Dlamini], ngibhaka amakhekhe eMlazi",
            "Thandi | x | igama lami [nguthandi dlamini] ngibhaka",
            "Thandi | x | Ngingu-[Thandi Dlamini]",
            "Thandi | x | [UThandi]",
            "Thandi | x | Ek is [Thandi] en ek bak",
            "Thandi | x | I AM [THANDI DLAMINI] FROM UMLAZI",
            "Thandi | x | [THANDI DLAMINI] CLEANER IN DURBAN",
            "Thandi | x | my name is [thandi dlamini] and i bake cakes in umlazi",
            "Thandi | x | My name is [Thandi dlamini] and I bake",
            "Thandi | x | [Thandi dlamini], 34, baker",
            "Thandi | x | i am [thandi] i bake cakes in soweto",
            "Thandi | x | i am [thandi] looking for work",
            "Thandi Dlamini | x | [thandi dlamini] cleaner in durban",
            "Thandi | dlaminithandi | [Dlamini], cleaner",
            "Andre | x | I'm [André du Toit], a welder in Paarl.",
            "André | x | [Andre du Toit] | Software engineer in Paarl",
            "Carla | x | I'm [Carla da Silva], a baker",
            "Maria | x | I'm [Maria dos Santos], a baker",
            "Nomsa | x | I'm [Nomsa Dlamini-Zuma], a nurse",
            "Sean | x | I'm [Sean O'Brien], a plumber",
            "Fatima | x | I'm [Fatima al-Rashid], a tutor",
            "Pieter | x | [PIETER VAN DER MERWE] FROM PAARL",
            "Thandeka Zinhle | x | I'm [Zinhle Dube], a nurse",
            "Thandeka Zinhle | x | I'm [Thandeka] and I nurse",
            "Kagiso | x | [Kagiso]\nRandburg\nBooking app for clinics",
            // A name we were never told.
            "KG | x | My name is [Kagiso Mokoena] and I code",
            "Saroj | x | help for my son called [Arjun] at school",
            "Saroj | x | fees for my son ([Arjun]) at school",
            // Names that are also words or towns.
            "Grant | x | I'm [Grant Smith] from Paarl",
            "Grant | x | [Grant] here, looking for work",
            "Grant | x | I look after two kids and need the Child Support Grant",
            "Grace | x | Contact [Grace] for cakes",
            "Grace | x | I [Grace Mokoena] sew uniforms",
            "Grace | x | NURSE [GRACE MOKOENA] IN DURBAN",
            "Grace | gracemokoena | [grace mokoena], tutor",
            "Grace Mokoena | x | [grace mokoena], tutor",
            "Hope | x | I'm Thandi [Hope Dlamini]",
            "Hope | x | I hope to open the Hope Centre",
            "May | x | My results come out on 31 May",
            "Will | x | I will work anywhere",
            "Max | x | I take max 10 kids a day",
            "Buntu | x | We live by ubuntu",
            "Kimberley | x | I'm [Kimberley Jacobs] from Kimberley",
            "Elizabeth | x | [Elizabeth Khumalo], nurse in Port Elizabeth",
            "R Naidoo | x | Grade R teacher in Durban",
            "Pieter van der Merwe | x | Van and driver for hire",
            // What an address says about a trade or a place names nobody.
            "Sipho | siphoplumber | Plumber from Umlazi, looking for contracts",
            "Thandi | thandi.nurse | Nurse looking for night shifts",
            "Sipho | sipho.durban | Durban taxi driver with ten years behind me",
            "Melissa | melissa.africa | A learnership in South Africa, or trade across Africa",
            // Nobody's name.
            "Sam | x | I'm applying for the Child Support Grant for my two kids",
            "Sam | x | I'm building an app called Clinic Queue. The name is Clinic Queue",
            "Sam | x | I live with my daughter. She sews",
        ] {
            let [name, address, marked] = fields(line);
            let (text, left, _) = row(marked);
            let g = Guard::for_draft(name, &format!("{address}@mail.example"));
            assert_eq!(g.scrub(&text), left, "{line}");
        }
    }

    /// "name | address before the @ | town | search".
    #[test]
    fn a_name_never_blocks_a_search_for_something_else() {
        let blocked = |line: &str| {
            let [name, address, town, query] = fields(line);
            let p = Profile {
                location: town.into(),
                ..story("")
            };
            let (_, g) = private_copy(&p, name, &format!("{address}@mail.example"));
            g.leaks(query)
        };
        for line in [
            "Kimberley | x | Durban | Kimberley bursaries",
            "Kimberley Jacobs | x | Kimberley, South Africa | Jacobs bursaries",
            "Sipho | siphoplumber | Umlazi | Sipho plumber",
            "Grant | gsmith | Paarl | Smith baker Paarl",
            "Thabo White | x | Soweto | Thabo White repairs",
        ] {
            assert!(blocked(line), "{line}");
        }
        for line in [
            "Kimberley | x | Kimberley, South Africa | Kimberley bursaries",
            "Sipho | siphoplumber | Umlazi | Plumber contracts Durban",
            "Sipho | sipho.durban | Durban | Durban rates rebate",
            "Melissa | melissa.africa | Paarl | learnership South Africa",
            "Elizabeth | x | Gqeberha | nurse vacancies Port Elizabeth",
            "Grant | gsmith | Paarl | Child Support Grant how to apply",
            "May | x | Paarl | bursaries closing 31 May 2027",
            "Thabo White | x | Soweto | white goods repair course",
        ] {
            assert!(!blocked(line), "{line}");
        }
    }

    /// After a draft that failed the name of the project is still open, but their words and the
    /// address of their site give it.
    #[test]
    fn a_project_they_didnt_fill_in_but_named() {
        let copy = |goals: &str, link: &str| {
            let mut p = Profile {
                organization: String::new(),
                website: String::new(),
                links: Vec::new(),
                ..story(goals)
            };
            p.links.extend((!link.is_empty()).then(|| link.to_string()));
            private_copy(&p, "Kagiso Mokoena", "km@mail.example")
        };
        for (goals, link) in [
            ("Clinic Queue is a booking app. clinicqueue.example", ""),
            (
                "Clinic Queue is a booking app",
                "https://www.clinicqueue.co.za/",
            ),
            (
                "clinic queue is a booking app",
                "https://clinic-queue.co.za",
            ),
            (
                "ClinicQueue is a booking app",
                "https://app.clinicqueue.africa",
            ),
            ("Glow is a booking app", "https://glow.example"),
            ("glow is a booking app", "https://glow.example"),
        ] {
            let (copy, g) = copy(goals, link);
            let said = copy.goals.trim_end_matches([' ', '.']);
            assert_eq!(said, "my project is a booking app", "{goals} {link}");
            let name = goals.split(" is").next().unwrap();
            for query in ["competitors", "mentors South Africa"] {
                assert!(g.leaks(&format!("{name} {query}")), "{name} {query}");
            }
        }
        // What isn't theirs to be named after, what they do, where they live and who they are.
        for (goals, link, search) in [
            (
                "Tutoring is what I do",
                "https://tutoring.co.za",
                "tutoring jobs",
            ),
            (
                "Hair Salon in Soweto",
                "https://hairsalon.co.za",
                "hair salon grants",
            ),
            (
                "I'm a maths tutor",
                "https://mathstutor.co.za",
                "maths tutor jobs",
            ),
            (
                "I live in Cape Town",
                "https://capetown.travel",
                "Cape Town bursaries",
            ),
            (
                "A shop in Cape Town",
                "https://shop.capetown",
                "Cape Town markets",
            ),
            (
                "I sell on Takealot",
                "https://takealot.com/seller/1",
                "Takealot sellers",
            ),
            (
                "My LinkedIn is new",
                "https://linkedin.com/in/km",
                "LinkedIn courses",
            ),
            ("I called the NYDA", "https://nyda.gov.za", "NYDA grants"),
            (
                "A booking app",
                "https://clinicqueue.example",
                "clinic booking apps",
            ),
        ] {
            let (copy, g) = copy(goals, link);
            assert_eq!(copy.goals, goals);
            assert!(!g.leaks(search), "{search}");
        }
        let (copy, g) = copy("I am Kagiso Mokoena", "https://kagisomokoena.co.za");
        assert!(!copy.goals.contains("project") && !copy.goals.contains("Kagiso"));
        assert!(g.leaks("Kagiso Mokoena"));
    }

    #[test]
    fn what_a_project_is_isnt_its_name() {
        let project = |name: &str, field: &str, goals: &str| {
            let p = Profile {
                organization: name.into(),
                industry: field.into(),
                ..story(goals)
            };
            private_copy(&p, "Sam", "sam@mail.example")
        };
        for (name, field, goals) in [
            ("Hair salon", "Hair salon", "My hair salon needs a chair"),
            ("Car wash", "", "Three friends starting a car wash"),
            ("Catering", "Catering", "Catering for funerals"),
            ("Bakery", "", "I'm starting a bakery"),
            ("Go", "", "I go door to door"),
        ] {
            let (copy, g) = project(name, field, goals);
            assert_eq!(
                (copy.industry.as_str(), copy.goals.as_str()),
                (field, goals)
            );
            assert!(!g.leaks(&format!("{name} equipment grants")), "{name}");
        }
        let (copy, g) = project("Glow", "Hair salon", "Glow needs a Glow chair");
        assert_eq!(copy.goals, "my project needs a my project chair");
        assert!(g.leaks("Glow funding"));
    }

    #[test]
    fn links_that_name_them_and_links_that_dont() {
        let g = guard("Kagiso", "km@mail.example");
        let theirs = [
            "https://za.linkedin.com/in/kagiso-mokoena-4b1a2c12",
            "https://www.gov.za/services",
        ];
        let p = Profile {
            links: theirs.map(String::from).into(),
            ..story("")
        };
        let known = Guard::person("Kagiso", "km@mail.example", &p);
        let clean = known.scrub("Mokoena, engineer");
        assert_eq!(
            (clean.as_str(), g.leaks("Mokoena engineer")),
            (", engineer", false)
        );
        assert!(known.leaks("kagiso-mokoena-4b1a2c12") && known.leaks("Mokoena engineer"));
        assert!(
            !known.leaks("site:gov.za small business support"),
            "a public body"
        );
    }
}
