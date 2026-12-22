//! Everything the pipeline says or decides differently for a business and for a person.
//!
//! This is the only place in the pipeline that asks which it is. Every stage takes its words and
//! its few differing rules from here, so a stage reads the same for both and a business's prompts
//! are exactly the constants they always were.

use model::{Audience, Facts, Intel, Profile};

use crate::evaluate::Pick;
use crate::plan::Query;
use crate::shortlist::{Candidate, Hit};
use crate::{DiscoverStats, discover, evaluate, person, plan, prompt, shortlist, theme, verify};

/// A page that is about a place: what to call it and which photos to look for.
#[derive(Debug, PartialEq)]
pub(crate) struct Place {
    pub label: String,
    pub photos: Vec<String>,
}

pub(crate) struct Voice {
    // What it says.
    pub plan: &'static str,
    /// The lists in the plan's reply, by any of these names, and how many each gives.
    pub plan_lists: &'static [(&'static [&'static str], usize)],
    /// The second wave's instruction; `{n}` is the number of queries.
    pub plan_more: &'static str,
    pub evaluate: &'static str,
    /// Added to the page check's prompt; "" for a business.
    pub verify_extra: &'static str,
    pub theme: &'static str,
    /// The heading over the profile: "The business" or "The person".
    pub subject: &'static str,
    /// What a search brings in. A person has never heard of leads.
    pub finds: &'static str,
    /// Shown when the first searches brought too little.
    pub wider: &'static str,
    /// Shown one after another while those are reviewed.
    pub reviewing: &'static [&'static str],
    /// Shown once they are reviewed, and at the end; the number is how many were kept.
    pub picked: fn(usize) -> String,
    pub ready: fn(usize) -> String,
    /// The page's label when nothing in the profile suggests one.
    pub theme_label: &'static str,

    // What it decides.
    /// The profile as every prompt shows it.
    pub describe: fn(&Profile) -> String,
    /// The profile as the theme prompt shows it: a photo search needs less.
    pub describe_page: fn(&Profile) -> String,
    /// Set when their page is about a place instead of a field.
    pub place_page: fn(&Profile) -> Option<Place>,
    /// Who a page is checked for, in a few words.
    pub who: fn(&Profile) -> String,
    /// The line that sets the mix of that many searches, or "".
    pub mix: fn(&Profile, &Intel, usize) -> String,
    /// Local know-how added to the plan and review prompts, or "".
    pub notes: fn(&Profile) -> &'static str,
    /// The focus area a query most likely targets, from its words.
    pub infer: fn(&str) -> Option<&'static str>,
    /// A plan without the model.
    pub fallback: fn(&Profile, &str, usize) -> Vec<Query>,
    /// General searches for groups they ticked, each with its tick. They take the place of the last
    /// planned ones, and what only they find is reviewed without the person's own words. None for
    /// a business.
    pub group: fn(&Profile, &str) -> Vec<(&'static str, Query)>,
    /// How many times `Limits::results_per_query` each search asks for. It costs the same, and the
    /// page of a small programme is seldom near the top.
    pub depth: u32,
    /// Sentences about who may apply shown with each result when its extract has lost them.
    pub rules: usize,
    /// Fewer picks than this after the first searches, and it searches once more, wider.
    pub wider_below: usize,
    /// Results to drop before anyone reads them; returns how many of them were traps.
    pub screen: fn(&Profile, &mut Vec<Hit>) -> usize,
    pub score: fn(&Candidate, Option<i64>) -> f64,
    /// Drops picks that aren't for them. Runs after the review, so no page is read for nothing,
    /// and again after the page check, which can find limits the search result didn't show.
    pub settle: fn(&mut Vec<Pick>, Option<&Facts>, &mut DiscoverStats),
    /// Pages read beyond `Limits::verify_top`, and which are read before the best of the rest.
    pub more_pages: usize,
    pub read_first: fn(&Pick) -> bool,
    /// Whether a find stays when its page can't be read.
    pub keep_unread: fn(&Pick) -> bool,
    /// Runs once, after the page check; the function gives the tick whose search alone found one.
    pub finish: fn(&mut [Pick], &dyn Fn(usize) -> Option<&'static str>),
}

static BUSINESS: Voice = Voice {
    plan: plan::SYSTEM,
    plan_lists: &[(&["queries", "searches", "plan"], usize::MAX)],
    plan_more: plan::MORE,
    evaluate: evaluate::SYSTEM,
    verify_extra: "",
    theme: theme::SYSTEM,
    subject: "The business",
    finds: "leads",
    wider: "Too few strong leads yet, so searching wider",
    reviewing: &evaluate::REVIEWING,
    picked: discover::picked_message,
    ready: discover::ready_message,
    theme_label: "Business",
    describe: prompt::profile_block,
    describe_page: prompt::profile_block,
    place_page: |_| None,
    who: verify::who,
    mix: |p, intel, _| {
        format!(
            "\nBusiness model: {}",
            prompt::business_model(p, intel).describe()
        )
    },
    notes: |_| "",
    infer: plan::infer_category,
    fallback: plan::business_fallback,
    group: |_, _| Vec::new(),
    depth: 1,
    rules: 0,
    wider_below: 6,
    screen: |_, _| 0,
    score: shortlist::score,
    settle: |_, _, _| {},
    more_pages: 0,
    read_first: |_| false,
    keep_unread: |_| true,
    finish: |_, _| {},
};

static PERSON: Voice = Voice {
    plan: person::PLAN,
    plan_lists: person::PLAN_LISTS,
    plan_more: person::MORE,
    evaluate: person::EVALUATE,
    verify_extra: person::VERIFY_EXTRA,
    theme: person::THEME,
    subject: "The person",
    finds: "pages",
    wider: "Not enough that fits you yet, so searching wider",
    reviewing: &person::REVIEWING,
    picked: person::picked,
    ready: person::ready,
    theme_label: "Your page",
    describe: person::block,
    describe_page: person::page_block,
    place_page: person::place_page,
    who: person::who,
    mix: |_, _, n| person::mix(n),
    notes: person::notes,
    infer: person::infer,
    fallback: person::fallback,
    group: person::group_queries,
    depth: 2,
    rules: 2,
    wider_below: 10,
    screen: person::screen,
    score: person::score,
    settle: person::settle,
    more_pages: 4,
    read_first: person::unvouched,
    keep_unread: person::keep_unread,
    finish: person::finish,
};

pub(crate) fn voice(kind: Audience) -> &'static Voice {
    match kind {
        Audience::Business => &BUSINESS,
        Audience::Individual => &PERSON,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_person_never_reads_about_leads() {
        let v = voice(Audience::Individual);
        let counted = (0..3).flat_map(|n| [(v.picked)(n), (v.ready)(n)]);
        let said = [v.finds, v.wider].into_iter().chain(v.reviewing.to_vec());
        for line in said.map(String::from).chain(counted) {
            assert!(!line.contains("lead"), "{line}");
        }
    }
}
