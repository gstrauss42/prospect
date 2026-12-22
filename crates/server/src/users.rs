//! The `users` row — one account, of a business or a person — as the rest of the server sees it,
//! its JSON views (Account, Settings, Theme), and what is stored in it: the theme, a person's guide
//! and what they agreed to.

use model::life::Fit;
use model::{Audience, Facts, Frequency, Guide, Intel, OnlyFor, Profile, ThemeImage};
use rusqlite::{Connection, OptionalExtension, Row};
use serde::{Deserialize, Serialize};
use serde_json::{Value, json};

use crate::runs::{self, RunRow};
use crate::{app, db, mail};

/// The accent until a theme is built. A person's is the green they signed up in, so that their page
/// changes colour once and not twice.
pub fn default_accent(kind: Audience) -> &'static str {
    match kind {
        Audience::Business => "#3b5bdb",
        Audience::Individual => mailer::PERSON_ACCENT,
    }
}

#[derive(Clone, Debug)]
pub struct User {
    pub id: i64,
    pub kind: Audience,
    pub email: String,
    /// A person's. Empty for a business.
    pub first_name: String,
    pub business_name: String,
    pub website: String,
    pub created_at: i64,
    pub onboarding: String,
    pub profile_json: String,
    pub intel_json: Option<String>,
    pub theme_json: Option<String>,
    pub ai_json: Option<String>,
    pub frequency: String,
    pub email_digest: bool,
    pub next_run_at: Option<i64>,
    pub last_run_at: Option<i64>,
    /// Always None for a person.
    pub last_ip: Option<String>,
    pub guide_json: Option<String>,
    pub consent_json: Option<String>,
    pub seen_at: i64,
}

const COLS: &str = "id, email, business_name, website, created_at, onboarding, profile_json, intel_json, theme_json, ai_json, \
                    frequency, email_digest, next_run_at, last_run_at, last_ip, kind, first_name, guide_json, consent_json, seen_at";

fn from_row(r: &Row) -> rusqlite::Result<User> {
    Ok(User {
        id: r.get(0)?,
        email: r.get(1)?,
        business_name: r.get(2)?,
        website: r.get(3)?,
        created_at: r.get(4)?,
        onboarding: r.get(5)?,
        profile_json: r.get(6)?,
        intel_json: r.get(7)?,
        theme_json: r.get(8)?,
        ai_json: r.get(9)?,
        frequency: r.get(10)?,
        email_digest: r.get(11)?,
        next_run_at: r.get(12)?,
        last_run_at: r.get(13)?,
        last_ip: r.get(14)?,
        kind: Audience::parse(&r.get::<_, String>(15)?).unwrap_or_default(),
        first_name: r.get(16)?,
        guide_json: r.get(17)?,
        consent_json: r.get(18)?,
        seen_at: r.get(19)?,
    })
}

impl User {
    pub fn load(c: &Connection, id: i64) -> rusqlite::Result<Option<User>> {
        c.prepare_cached(&format!("SELECT {COLS} FROM users WHERE id = ?1"))?
            .query_row([id], from_row)
            .optional()
    }

    pub fn profile(&self) -> Profile {
        Profile {
            kind: self.kind,
            ..serde_json::from_str(&self.profile_json).unwrap_or_default()
        }
    }

    /// The intelligence dossier (empty until research has run).
    pub fn intel(&self) -> Intel {
        self.intel_json
            .as_deref()
            .and_then(|s| serde_json::from_str(s).ok())
            .unwrap_or_default()
    }

    pub fn theme(&self) -> Option<ThemeRecord> {
        self.theme_json
            .as_deref()
            .and_then(|s| serde_json::from_str(s).ok())
    }

    /// A person's guide. None until the first build has been saved.
    pub fn guide(&self) -> Option<GuideRecord> {
        self.guide_json
            .as_deref()
            .and_then(|s| serde_json::from_str(s).ok())
    }

    pub fn consent(&self) -> Consent {
        self.consent_json
            .as_deref()
            .and_then(|s| serde_json::from_str(s).ok())
            .unwrap_or_default()
    }

    pub fn frequency(&self) -> Frequency {
        Frequency::parse(&self.frequency).unwrap_or_default()
    }

    /// The API's Account object (sent under the key `user`).
    pub fn json(&self) -> Value {
        match self.kind {
            Audience::Business => json!({
                "id": self.id,
                "email": self.email,
                "business_name": self.business_name,
                "website": self.website,
                "created_at": self.created_at,
                "onboarding": self.onboarding,
            }),
            Audience::Individual => json!({
                "id": self.id,
                "kind": self.kind.id(),
                "email": self.email,
                "first_name": self.first_name,
                "created_at": self.created_at,
                "onboarding": self.onboarding,
            }),
        }
    }

    /// The API's Settings object.
    pub fn settings_json(&self) -> Value {
        json!({
            "frequency": self.frequency().as_str(),
            "email_digest": self.email_digest,
            "next_run_at": self.next_run_at,
            "last_run_at": self.last_run_at,
        })
    }
}

/// Delete an account with everything kept about it: its rows, the copies of its emails in the
/// outbox and its photos. Nothing else deletes one. `still` is asked under the lock, because a list
/// of accounts to delete can be out of date by then; false when it says no or the account is gone.
pub fn remove(
    c: &Connection,
    id: i64,
    still: impl FnOnce(&User) -> bool,
) -> rusqlite::Result<bool> {
    let tx = db::write_tx(c)?;
    if !User::load(&tx, id)?.is_some_and(|user| still(&user)) {
        return Ok(false);
    }
    app().runs.cancel_user(id);
    let emails: Vec<String> = tx
        .prepare_cached(
            "SELECT delivery FROM emails WHERE user_id = ?1 AND delivery LIKE 'outbox:%'",
        )?
        .query_map([id], |r| r.get(0))?
        .collect::<rusqlite::Result<_>>()?;
    db::keep_ids(&tx)?;
    runs::keep_spent(&tx, id)?;
    // The files first: after a crash in between, the account is still there to be deleted again.
    // The other way round, nothing would know of them any more.
    mail::remove_copies(&emails);
    let prefix = format!("{id}-");
    if let Ok(entries) = std::fs::read_dir(app().cfg.data_dir.join("themes")) {
        for entry in entries.flatten() {
            if entry.file_name().to_string_lossy().starts_with(&prefix) {
                let _ = std::fs::remove_file(entry.path());
            }
        }
    }
    tx.execute("DELETE FROM users WHERE id = ?1", [id])?;
    tx.commit()?;
    db::forget(c);
    info!("account {id} deleted");
    Ok(true)
}

/// Take out of the stored guide what these ticks don't allow, and the fingerprint made with the old
/// ones: the next search builds it again.
pub fn fit_guide(c: &Connection, id: i64, ticks: Option<&Facts>) -> rusqlite::Result<()> {
    let Some(mut record) = User::load(c, id)?.and_then(|user| user.guide()) else {
        return Ok(());
    };
    let fits = |limits: &OnlyFor| matches!(limits.fit(ticks), Fit::Open | Fit::Yours);
    record.guide.people.retain(|x| fits(&x.only_for));
    record.guide.claims.retain(|x| fits(&x.only_for));
    record.guide.dates.retain(|x| fits(&x.only_for));
    record.built_for.clear();
    let text = serde_json::to_string(&record).unwrap_or_else(|_| "{}".into());
    c.execute("UPDATE users SET guide_json = ?2 WHERE id = ?1", (id, text))?;
    Ok(())
}

/// What `users.theme_json` holds.
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct ThemeRecord {
    pub label: String,
    pub accent: String,
    /// The photo's description; None means "use a gradient of the accent".
    pub image: Option<ThemeImage>,
    /// File name under `DATA_DIR/themes/`.
    pub file: Option<String>,
    /// Bumped with every rebuild; part of the image URL so browsers can cache it forever.
    pub version: i64,
    /// [`subject_key`] of the profile the theme was built for.
    pub built_for: String,
    /// True when the photo is a built-in one because the live search failed; the next run retries.
    pub fallback: bool,
}

/// What `users.guide_json` holds.
#[derive(Clone, Debug, Default, Serialize, Deserialize)]
#[serde(default)]
pub struct GuideRecord {
    pub guide: Guide,
    /// [`guide_key`] of the profile it was built for.
    pub built_for: String,
}

/// The version of the notice people see at sign-up and above the switch for limited programmes.
/// Raise it when its words change.
pub const NOTICE: i64 = 1;

/// What `users.consent_json` holds: what a person was told, and when. The law leaves proving it to
/// us.
#[derive(Clone, Debug, Default, Serialize, Deserialize)]
#[serde(default)]
pub struct Consent {
    /// [`NOTICE`] at sign-up.
    pub notice: i64,
    pub signup_at: i64,
    /// When the switch was last turned on and saved, and [`NOTICE`] then.
    pub facts_at: Option<i64>,
    pub facts_notice: Option<i64>,
    /// When it was last turned off and saved.
    pub facts_off_at: Option<i64>,
}

fn fingerprint(text: &str) -> String {
    crate::util::sha256_hex(text.as_bytes())[..16].to_string()
}

/// A fingerprint of what a person's guide depends on, taken from their profile as stored. Empty
/// for a business, which has no guide.
pub fn guide_key(p: &Profile) -> String {
    match p.kind {
        Audience::Business => String::new(),
        Audience::Individual => fingerprint(&engine::guide_subject(p)),
    }
}

/// A fingerprint of what a page is "about", taken from the profile as stored. A new theme is built
/// when it changes. For a business that is its industry, headline, stage, interests and skills;
/// edits to goals, location or links keep the current one.
pub fn subject_key(p: &Profile) -> String {
    if !p.kind.is_business() {
        return fingerprint(&engine::page_subject(p));
    }
    let norm = |v: &[String]| {
        let mut v: Vec<String> = v
            .iter()
            .map(|s| s.trim().to_lowercase())
            .filter(|s| !s.is_empty())
            .collect();
        v.sort();
        v.join(",")
    };
    let text = format!(
        "{}|{}|{}|{}|{}",
        p.industry.trim().to_lowercase(),
        p.headline.trim().to_lowercase(),
        p.stage,
        norm(&p.interests),
        norm(&p.skills)
    );
    fingerprint(&text)
}

/// The API's Theme object. `active` is the user's active run, if any: a theme run, or a discovery
/// that will (re)build a missing or outdated theme, means "building".
pub fn theme_json(user: &User, active: Option<&RunRow>) -> Value {
    let theme = user.theme();
    let building = match active {
        Some(r) if r.kind == "theme" => true,
        Some(r) if r.kind == "discover" => theme.as_ref().is_none_or(|t| {
            t.built_for != subject_key(&user.profile()) || t.fallback || t.image.is_none()
        }),
        _ => false,
    };
    let status = if building {
        "building"
    } else if theme.is_some() {
        "ready"
    } else {
        "none"
    };
    let t = theme.unwrap_or_default();
    let photo = t.image.as_ref().filter(|_| t.file.is_some());
    json!({
        "label": t.label,
        "accent": model::sanitize_hex_color(&t.accent, default_accent(user.kind)),
        // Cached for a year, and two people can share a browser.
        "image_url": photo.map(|_| match user.kind {
            Audience::Business => format!("/api/theme/image?v={}", t.version),
            Audience::Individual => format!("/api/theme/image?v={}-{}", user.id, t.version),
        }),
        "credit": photo.map(|i| i.credit.clone()).filter(|c| !c.is_empty()),
        "source_url": photo.map(|i| i.source_url.clone()).filter(|u| model::links::is_http_url(u)),
        "status": status,
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn subject_ignores_order_case_and_other_fields() {
        let a = Profile {
            headline: "Chef".into(),
            interests: vec!["Cooking".into(), "street food".into()],
            goals: "x".into(),
            ..Default::default()
        };
        let b = Profile {
            headline: " chef ".into(),
            interests: vec!["street food".into(), "cooking".into()],
            goals: "y".into(),
            location: "Cape Town".into(),
            ..Default::default()
        };
        assert_eq!(subject_key(&a), subject_key(&b));
        let c = Profile {
            headline: "Baker".into(),
            ..a.clone()
        };
        assert_ne!(subject_key(&a), subject_key(&c));
    }
}
