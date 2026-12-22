//! What the server says to each kind of account. Everything it says that isn't here suits both.

use model::Audience;

pub struct Words {
    /// At sign-up, by the kind in the request. The rest go by the account.
    pub email_taken: &'static str,
    /// Asked to draft again while the draft is being made.
    pub still_drafting: &'static str,
    /// Asked to save the profile at that time.
    pub save_too_soon: &'static str,
    pub already_set_up: &'static str,
    pub drafted_often: &'static str,
    pub item_gone: &'static str,
    /// The profile being saved has too little to search with.
    pub nothing_to_search: &'static str,
    /// The same, found out when a search starts.
    pub too_empty: &'static str,
    pub no_key: &'static str,
    pub account_problem: &'static str,
    /// The day's spending limit, when the search tries again by itself...
    pub limit_waits: &'static str,
    /// ...when nothing does...
    pub limit_asked: &'static str,
    /// ...and when it stopped the draft.
    pub limit_draft: &'static str,
    /// Someone's own searches for today are used up.
    pub searched_often: &'static str,
    pub draft_failed: &'static str,
    pub draft_ready: &'static str,
    /// How a discovery ends, by how many finds are new.
    pub found: fn(i64) -> String,
    /// The page's label when the model gives none.
    pub page_label: &'static str,
}

pub fn words(kind: Audience) -> &'static Words {
    match kind {
        Audience::Business => &BUSINESS,
        Audience::Individual => &PERSON,
    }
}

const BUSINESS: Words = Words {
    email_taken: "An account with this email already exists. Try signing in instead.",
    still_drafting: "We're already researching your business. This takes a minute or two.",
    save_too_soon: "We're still looking you up. This takes about a minute.",
    already_set_up: "Your business is already set up. Refresh its intelligence from your page instead.",
    drafted_often: "You've researched your business a few times today. Fill in the profile instead, or try again tomorrow.",
    item_gone: "We couldn't find that opportunity.",
    nothing_to_search: "Tell us a little about yourself: a headline, a few interests, or what you're looking for.",
    too_empty: "Your profile is too empty to search with. Add a headline, a few interests or what you're looking for.",
    no_key: "AI isn't configured on this server yet, so we can't search for you right now.",
    account_problem: "The AI service needs attention (its key or credit), so this update couldn't run. Your opportunities are safe, and we'll try again later.",
    limit_waits: "We've reached today's spending limit for searches. We'll pick this up automatically within a day.",
    limit_asked: "We've reached today's spending limit for searches. Please try again tomorrow.",
    limit_draft: "We've reached today's spending limit for searches. Fill in your profile yourself, or try again tomorrow.",
    searched_often: "You've refreshed a lot today. Your page also refreshes on its own; try again tomorrow.",
    draft_failed: "We couldn't finish looking you up just now. You can try again, or fill in your profile yourself.",
    draft_ready: "Your business profile is ready",
    found: |new| match new {
        0 => "Your opportunities are up to date".to_string(),
        1 => "Found 1 new opportunity".to_string(),
        n => format!("Found {n} new opportunities"),
    },
    page_label: "Business",
};

const STILL_READING: &str =
    "We're still reading what you gave us. This usually takes under a minute.";
const TOO_LITTLE: &str = "We need a little more to go on. Fill in \"Who are you, in a line?\" or tick something under \"What would help?\".";

const PERSON: Words = Words {
    email_taken: "That email already has an account. Sign in, or use a different email for this one.",
    still_drafting: STILL_READING,
    save_too_soon: STILL_READING,
    already_set_up: "Your profile is already set up. You can change it in Settings.",
    drafted_often: "We've drafted your profile a few times today. Fill it in below instead, or try again tomorrow.",
    item_gone: "We couldn't find that one.",
    nothing_to_search: TOO_LITTLE,
    too_empty: TOO_LITTLE,
    no_key: "We can't search right now because this server isn't fully set up. Your profile is saved.",
    account_problem: "The search service needs attention, so this update couldn't run. Everything on your page is safe, and we'll try again later.",
    limit_waits: "We've done all the searching we can for today. We'll look again within a day, and you don't have to do anything.",
    limit_asked: "We've done all the searching we can for today. Please try again tomorrow.",
    limit_draft: "We've done all the searching we can for today, so we couldn't draft your profile. What you wrote is still here, further down.",
    searched_often: "You've looked again a few times today. You can look again tomorrow.",
    draft_failed: "We couldn't finish drafting your profile. What you wrote is still here, further down.",
    draft_ready: "Your profile is ready",
    found: |new| match new {
        0 => "Your page is up to date".to_string(),
        1 => "1 new find for you".to_string(),
        n => format!("{n} new finds for you"),
    },
    page_label: "Your page",
};
