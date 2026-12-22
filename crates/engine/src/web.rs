//! Reading a site and merging searches, for every pipeline that starts from pages: whose page a
//! link is, which of a site's pages are worth reading, and what several searches found together.

use std::collections::HashSet;

use deepseek::SearchResult;
use model::links::{host, is_http_url, normalize_url};
use model::text::{squash, truncate};

use crate::shortlist::clean_url;

/// The website as an absolute https URL, or None when it can't be one.
pub(crate) fn normalize_site(raw: &str) -> Option<String> {
    let t = raw.trim().trim_end_matches('/');
    if t.is_empty() {
        return None;
    }
    let url = if t.to_ascii_lowercase().starts_with("http://")
        || t.to_ascii_lowercase().starts_with("https://")
    {
        t.to_string()
    } else {
        format!("https://{t}")
    };
    is_http_url(&url).then_some(url)
}

/// Same site: equal hosts, or one a subdomain of the other (www, shop…).
pub(crate) fn same_site(a: &str, b: &str) -> bool {
    a == b || a.ends_with(&format!(".{b}")) || b.ends_with(&format!(".{a}"))
}

/// Links in a Markdown page, absolute, with their anchor text.
pub(crate) fn page_links(content: &str, base: &str) -> Vec<(String, String)> {
    let origin = base.split('/').take(3).collect::<Vec<_>>().join("/");
    let mut out: Vec<(String, String)> = Vec::new();
    let mut rest = content;
    while let Some(i) = rest.find("](") {
        let before = &rest[..i];
        let anchor = before
            .rfind('[')
            .map(|j| squash(&before[j + 1..]))
            .unwrap_or_default();
        let after = &rest[i + 2..];
        let end = after.find([')', ' ', '"', '\n']).unwrap_or(after.len());
        let raw = after[..end].trim();
        rest = &after[end.min(after.len())..];
        if raw.is_empty()
            || raw.starts_with('#')
            || raw.starts_with("mailto:")
            || raw.starts_with("tel:")
            || raw.starts_with("javascript:")
        {
            continue;
        }
        let url = if raw.starts_with("http://") || raw.starts_with("https://") {
            raw.to_string()
        } else if raw.starts_with("//") {
            format!("https:{raw}")
        } else if raw.starts_with('/') {
            format!("{origin}{raw}")
        } else {
            continue;
        };
        let url = clean_url(&url);
        if is_http_url(&url) && !out.iter().any(|(u, _)| u == &url) {
            out.push((url, truncate(&anchor, 80)));
        }
    }
    out
}

/// Up to `max` key pages of the same site, one per kind, in order of usefulness.
pub(crate) fn key_pages(links: &[(String, String)], site: &str, max: usize) -> Vec<String> {
    const GROUPS: &[&[&str]] = &[
        &[
            "about",
            "company",
            "who-we-are",
            "our-story",
            "wie-wir-sind",
            "quienes-somos",
            "nosotros",
            "ueber-uns",
        ],
        &[
            "product",
            "service",
            "solution",
            "what-we-do",
            "platform",
            "features",
            "offering",
            "capabilit",
            "servicios",
            "leistungen",
        ],
        &[
            "customer",
            "case-stud",
            "client",
            "industries",
            "sector",
            "portfolio",
            "project",
            "success",
            "clientes",
            "referenzen",
        ],
        &["pricing", "plans", "price", "precios", "preise"],
        &["news", "press", "media", "blog", "insights", "noticias"],
        &[
            "career",
            "jobs",
            "join",
            "work-with-us",
            "empleo",
            "karriere",
        ],
    ];
    let Some(site_host) = host(site) else {
        return Vec::new();
    };
    let home_key = normalize_url(site);
    let candidates: Vec<&(String, String)> = links
        .iter()
        .filter(|(u, _)| host(u).is_some_and(|h| same_site(&h, &site_host)))
        .filter(|(u, _)| normalize_url(u) != home_key)
        .filter(|(u, _)| {
            let l = u.to_ascii_lowercase();
            ![
                ".pdf",
                ".jpg",
                ".png",
                ".zip",
                ".docx",
                "/login",
                "/signin",
                "/cart",
                "/wp-admin",
            ]
            .iter()
            .any(|x| l.contains(x))
        })
        .collect();
    let mut out: Vec<String> = Vec::new();
    for words in GROUPS {
        if out.len() >= max {
            break;
        }
        let hit = candidates.iter().find(|(u, a)| {
            let path = u.splitn(4, '/').nth(3).unwrap_or("").to_ascii_lowercase();
            let anchor = a.to_ascii_lowercase();
            !out.contains(u) && words.iter().any(|w| path.contains(w) || anchor.contains(w))
        });
        if let Some((u, _)) = hit {
            out.push(u.clone());
        }
    }
    out
}

/// Paths most sites have, with their names. The Fetch API returns text without link targets, so
/// these are tried besides a page's own links (a missing page costs nothing).
pub(crate) fn common_pages(site: &str) -> Vec<(String, String)> {
    let origin = site.split('/').take(3).collect::<Vec<_>>().join("/");
    [
        "about",
        "about-us",
        "products",
        "services",
        "solutions",
        "customers",
        "pricing",
    ]
    .into_iter()
    .map(|path| (format!("{origin}/{path}"), path.to_string()))
    .collect()
}

/// "acme.com/about" for the feed.
pub(crate) fn display_url(url: &str) -> String {
    let h = host(url).unwrap_or_default();
    let path = url
        .splitn(4, '/')
        .nth(3)
        .unwrap_or("")
        .trim_end_matches('/');
    if path.is_empty() {
        h
    } else {
        truncate(&format!("{h}/{path}"), 60)
    }
}

/// Round-robin across searches, unique by URL, at most `max`.
pub(crate) fn interleave(per_search: Vec<Vec<SearchResult>>, max: usize) -> Vec<SearchResult> {
    let mut out: Vec<SearchResult> = Vec::new();
    let mut seen: HashSet<String> = HashSet::new();
    let longest = per_search.iter().map(Vec::len).max().unwrap_or(0);
    for rank in 0..longest {
        for results in &per_search {
            if out.len() >= max {
                return out;
            }
            if let Some(r) = results.get(rank) {
                let mut r = r.clone();
                r.url = clean_url(&r.url);
                if let Some(key) = normalize_url(&r.url)
                    && seen.insert(key)
                {
                    out.push(r);
                }
            }
        }
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn sites_and_links() {
        assert_eq!(
            normalize_site("acme.co.za/").as_deref(),
            Some("https://acme.co.za")
        );
        assert_eq!(
            normalize_site("http://acme.com").as_deref(),
            Some("http://acme.com")
        );
        assert_eq!(normalize_site("not a site"), None);
        let md = "[Home](/) [About us](/about-us) [Services](https://www.acme.co.za/services) [Blog](https://acme.co.za/blog/) [Mail](mailto:x@y.z) [LinkedIn](https://linkedin.com/company/acme) [Case studies](/case-studies \"t\") [Pricing](#pricing) [PDF](/brochure.pdf)";
        let links = page_links(md, "https://acme.co.za");
        assert!(links.contains(&(
            "https://acme.co.za/about-us".to_string(),
            "About us".to_string()
        )));
        assert!(
            links
                .iter()
                .any(|(u, _)| u == "https://linkedin.com/company/acme")
        );
        assert!(!links.iter().any(|(u, _)| u.starts_with("mailto")));
        let keys = key_pages(&links, "https://acme.co.za", 5);
        assert_eq!(
            keys,
            vec![
                "https://acme.co.za/about-us",
                "https://www.acme.co.za/services",
                "https://acme.co.za/case-studies",
                "https://acme.co.za/blog/"
            ]
        );
        assert_eq!(
            display_url("https://acme.co.za/about-us/"),
            "acme.co.za/about-us"
        );
    }

    fn result(url: &str, title: &str) -> SearchResult {
        SearchResult {
            url: url.into(),
            title: title.into(),
            summary: "s".into(),
            ..Default::default()
        }
    }

    #[test]
    fn interleave_round_robins_and_dedupes() {
        let a = vec![
            result("https://a.org/1", "a1"),
            result("https://a.org/2", "a2"),
        ];
        let b = vec![
            result("https://a.org/1#x", "dup"),
            result("https://b.org/2", "b2"),
        ];
        let out = interleave(vec![a, b], 10);
        let urls: Vec<&str> = out.iter().map(|r| r.url.as_str()).collect();
        assert_eq!(
            urls,
            vec!["https://a.org/1", "https://a.org/2", "https://b.org/2"]
        );
        assert_eq!(
            interleave(vec![vec![result("https://a.org/1", "a")]], 0).len(),
            0
        );
    }
}
