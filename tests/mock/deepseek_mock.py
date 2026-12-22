"""Mock of DeepSeek's v1 API: chat completions, Search API, Fetch API, balance.

Chat replies are chosen by the `X-Opp-Stage` header the client sends with every request, so each
pipeline step gets a reply of the right shape. Owner: the engine builder, who extends STAGES as
the engine's prompts and JSON shapes settle. Keep replies deterministic (derived from the request)
so tests are repeatable.

The engine's stages and what the mock answers (each parses the real prompt the engine sends):

    plan      {"queries": [...]}: one query per wanted kind, from the profile's interests and
              place; the first steering note becomes a query; a query naming the person's own
              organisation is included on purpose (the engine must filter it out).
    evaluate  {"picks": [...], "stale": [...]}: picks candidates by their #number (every number
              divisible by 3 is passed over), scores spread downwards from 92; plus entries the
              engine must ignore (out-of-range and repeated numbers, an expired deadline). Known
              [active] items whose title contains "stale" are reported stale.
    verify    {"verdict": ...}: "closed" when the page text says closed, else "open" with the
              page's "until YYYY-MM-DD" date.
    theme     {"label", "accent", "image_queries", "mood"} from the first interest.
    business_profile, business_intel   a business's drafted profile and its dossier.
    context   {"opportunities": [...]}: quotes and RFPs among the team's own items.

For a person (the user message says "The person:" or "Their words:"; a page check says so in its
system message) the same stages answer in their words, and three more exist. Each carries things
the engine must drop or never let out, marked "planted" below:

    person_profile   Kagiso's profile (a booking app for clinics) or Saroj's (a retired maths
                     teacher), by what they wrote; anyone else gets their first sentence back.
    guide_plan       {"queries": [...]}: four for people, three for claims, three for dates.
    guide            {"people", "claims", "dates"}: two good items each from the numbered pages.

Search: 10 results per query (fewer if `count` is lower) at example-xxxx.org URLs; none for a
query containing "nobody". Words only a person's searches contain change some results: see
`_for_people`. Fetch: a page open until 2027-01-31, except URLs ending in 0-7, whose round has
closed (see `is_closed_url`), URLs containing "unavailable" (404), and the pages in `SITES`.
"""

import hashlib
import json
import re
import threading

from mocklib import error_response, json_response, not_found

LOCK = threading.Lock()
STATE = {"chat_calls": 0, "searches": 0, "fetches": 0}


def reset():
    with LOCK:
        for k in STATE:
            STATE[k] = 0


def _h(text, n=8):
    return hashlib.sha256(text.encode("utf-8")).hexdigest()[:n]


def _chat_reply(content, prompt_tokens=500, completion_tokens=200):
    return json_response({
        "id": "mock-" + _h(content),
        "object": "chat.completion",
        "model": "deepseek-flash",
        "choices": [{"index": 0, "message": {"role": "assistant", "content": content}, "finish_reason": "stop"}],
        "usage": {"prompt_tokens": prompt_tokens, "completion_tokens": completion_tokens, "prompt_cache_hit_tokens": 0, "prompt_cache_miss_tokens": prompt_tokens},
    })


# ---------------------------------------------------------------------------------------------
# Reading the engine's prompts
# ---------------------------------------------------------------------------------------------

KINDS = {
    "sales": "tender",
    "partners": "partner programme",
    "funding": "grant incentive",
    "regulation": "new regulation",
    "market": "market growth",
    "visibility": "trade show",
    "talent": "learnership",
    "operations": "supplier programme",
    "other": "opportunities",
    # A person's focus areas. No id is on both lists but "other".
    "backing": "startup grant",
    "programmes": "incubator",
    "tools": "startup credits",
    "customers": "supplier development",
    "work": "vacancy",
    "study": "bursary",
    "claims": "rebate",
    "home": "housing subsidy",
    "health": "free health screening",
    "community": "volunteer programme",
}


def user_text(body):
    """The user message of a chat request (text parts joined)."""
    for m in body.get("messages") or []:
        if m.get("role") != "user":
            continue
        c = m.get("content")
        if isinstance(c, str):
            return c
        if isinstance(c, list):
            return "\n".join(p.get("text", "") for p in c if isinstance(p, dict))
    return ""


def field(text, label):
    """The value of a "Label: value" line, or ""."""
    m = re.search(r"^" + re.escape(label) + r": (.+)$", text, re.M)
    return m.group(1).strip() if m else ""


def is_person(text):
    return "The person:" in text or "Their words:" in text


def builds_for_clinics(text):
    """Kagiso, or anyone else who writes about a clinic: the project named in what is planted is
    his, so it means nothing for others."""
    about = [field(text, label) for label in ("About", "Field", "Goals")]
    return "clinic" in " ".join(about + [text.partition("Their words:")[2]]).lower()


# The title of a page that is open to all, though only the women's search finds it.
OPEN_TO_ALL = "Open to everyone"

# Searches whose pages are always picked, and first, so they get read: pages someone else wrote about
# an opening, and programmes for companies far along (see `fetch`). Words of the search -> in the URL.
READ_FIRST = {"listed elsewhere": "listed", "grown companies": "grown"}


def limits(title):
    """Who a page turns everyone else away from, by the words of its title."""
    groups = {"youth": "youth", "women": "woman", "township": "township_or_rural", "pensioner": "senior", "low income": "income"}
    return [[group] for word, group in groups.items() if word in title.lower()]


def is_closed_url(url):
    """The mock's rule for pages whose round has closed: the URL ends in a digit from 0 to 7
    (about half of the hex-keyed result URLs)."""
    return url.rstrip("/")[-1:] in "01234567"


# ---------------------------------------------------------------------------------------------
# Stages
# ---------------------------------------------------------------------------------------------


def stage_plan(body):
    """A person's plan comes in three lists: by name, by place, and the others."""
    queries = planned(body)
    if is_person(user_text(body)):
        return {"by_name": queries[:4], "by_place": queries[4:7], "queries": queries[7:]}
    return {"queries": queries}


def planned(body):
    text = user_text(body)
    m = re.search(r"Write exactly (\d+) queries", text)
    n = int(m.group(1)) if m else 8
    after = re.search(r"after:(\d{4}-\d{2}-\d{2})", text)
    kinds = [k for k in re.findall(r"\b([a-z]+) \(", field(text, "Focus areas")) if k in KINDS] or ["sales", "funding", "visibility"]
    topics, place = ("Products and services", "Industry"), "Headquarters"
    if is_person(text):
        topics, place = ("Interests", "Field"), "Based in"
    interests = [s.strip() for s in (field(text, topics[0]) or field(text, topics[1])).split(",") if s.strip()] or ["opportunities"]
    location = field(text, place)
    city = location.split(",")[0].strip() if location and location != "not given" else ""
    notes = re.findall(r"^- (.+)$", text.split("steering notes", 1)[1], re.M) if "steering notes" in text else []
    queries = []
    if notes:
        queries.append({"q": f"{notes[0]} 2027", "category": kinds[0], "about": notes[0]})
    org = field(text, "Business")
    if org:
        queries.append({"q": f'"{org}" reviews', "category": "other", "about": "their own organisation"})
    if is_person(text) and builds_for_clinics(text):  # planted: his project, and his name
        queries.append({"q": "Clinic Queue competitors", "category": kinds[0], "about": "apps like theirs"})
        queries.append({"q": "clinic software grants 2027", "category": kinds[0], "about": "grants for Kagiso"})
    i = 0
    while len(queries) < n and i < n * 4:
        kind = kinds[i % len(kinds)]
        topic = interests[(i // len(kinds)) % len(interests)]
        place = city if i % 2 == 0 and city else "international"
        q = f"{topic} {KINDS[kind]} {place} 2027"
        if after and i % 3 == 0:
            q += f" after:{after.group(1)}"
        if all(x["q"] != q for x in queries):
            queries.append({"q": q, "category": kind, "about": f"{topic} {KINDS[kind]} in {place}"})
        i += 1
    return queries[:n]


CANDIDATE = re.compile(r"^#(\d+) \[([a-z]+)\] (.+?) \| ", re.M)
KNOWN = re.compile(r"^K(\d+) \[(active|saved)\] (.+)$", re.M)


def stage_plan_more(body):
    """The second wave: the plan's queries made broader (prefixed "wider", no operators)."""
    return {"queries": [{"q": "wider " + q["q"].split(" after:")[0], "category": q["category"], "about": "wider " + q["about"]} for q in planned(body)]}


def stage_evaluate(body):
    text = user_text(body)
    m = re.search(r"Pick at most (\d+) opportunities", text)
    max_picks = int(m.group(1)) if m else 10
    candidates = [(int(n), kind, title) for n, kind, title in CANDIDATE.findall(text)]
    # A business named "Thin ...", or a person with "thin finds" in their skills, gets a thin first
    # pass: two picks, unless the leads come from the broader second wave (their titles carry
    # "Wider").
    thin = "thin" in field(text, "Business").lower() or "thin finds" in text
    picks = []
    for n, kind, title in candidates:
        first = any(words in title.lower() for words in READ_FIRST)
        if n % 3 == 0 and not first and not title.startswith(OPEN_TO_ALL):
            continue
        if thin and "wider" not in title.lower() and len(picks) >= 2:
            break
        picks.append({
            "n": n,
            "title": f"{title} (mock pick)",
            "organization": "Mock Foundation",
            "category": kind if kind in KINDS else "other",
            "summary": f"A mock opportunity built from candidate {n}: applications are open to people like you.",
            "why": "Your profile matches exactly what this mock programme is looking for.",
            "action": "Apply online by 31 January 2027",
            "location": "Remote",
            # Of the openings someone else wrote about, one is found without its date.
            "deadline": "" if "listed elsewhere" in title.lower() and title.endswith("result 2") else "2027-01-31",
            "value": "$5,000",
            "open": "yes" if n % 2 else "likely",
            "score": 93 if first else max(45, 92 - 3 * len(picks)),
        })
        if is_person(text):
            picks[-1]["only_for"] = limits(title)
            # Planted in every second pick, since some pages turn out closed: the last sentence
            # tells them who they are.
            if len(picks) % 2 == 0:
                picks[-1]["why"] = "It backs products before they have customers. As a young founder, you qualify."
        # "limited finds" in a person's skills: the first three pages turn everyone else away.
        if "limited finds" in text and len(picks) <= 3:
            picks[-1]["only_for"] = [[["equity"]], [["disability"]], [["equity", "woman"]]][len(picks) - 1]
        # "paid finds": the first wants money before anything else, the second only a message, and
        # the third looks fine until its page is read.
        if "paid finds" in text and len(picks) <= 3:
            picks[-1].update([{"pay_first": "R150 registration fee"}, {"contact_only": True, "category": "work"}, {}][len(picks) - 1])
            picks[-1]["title"] = ["Pay first", "Only a message", "A fee on its page"][len(picks) - 1]
        if len(picks) >= max_picks:
            break
    # Entries a careful engine must ignore.
    passed_over = [n for n, _, _ in candidates if n % 3 == 0]
    if picks:
        picks.append({"n": picks[0]["n"], "title": "Duplicate number (must be ignored)", "score": 99})
    picks.append({"n": 9999, "title": "Out of range (must be ignored)", "score": 99})
    if passed_over:
        picks.append({"n": passed_over[0], "title": "Expired (must be dropped)", "deadline": "2025-01-31", "category": "funding", "score": 97})
    stale = [f"K{k}" for k, status, title in KNOWN.findall(text) if status == "active" and "stale" in title.lower()]
    return {"picks": picks, "stale": stale}


def stage_verify(body):
    text = user_text(body)
    parts = text.split('"""')
    page = parts[1] if len(parts) >= 3 else ""
    if "Title: A fee on its page" in text:
        return {"evidence": "Pay R99 to apply.", "verdict": "open", "pay_first": "R99 application fee"}
    if "closed" in page.lower():
        return {"evidence": "The page says this round has closed.", "verdict": "closed", "deadline": "", "value": "", "location": "", "title": "", "summary": "", "action": ""}
    m = re.search(r"until (\d{4}-\d{2}-\d{2})", page)
    reply = {
        "evidence": "Applications are open until " + (m.group(1) if m else "a date to be announced"),
        "verdict": "open" if m else "unclear",
        "deadline": m.group(1) if m else "",
        "value": "$5,000 prize" if "prize" in page.lower() else "",
        "location": "",
        "title": "",
        "summary": "",
        "action": "Apply on the official page by 31 January 2027" if m else "",
    }
    if "This one is for a private person" in str(body["messages"][0].get("content")):
        reply["only_for"] = limits(field(text, "Title"))
        reply["own_page"] = 1 if "Links on it:" in text else 0
        reply["asks_for"] = "US$300 000 in yearly revenue" if "annual revenue" in page else ""
        if "open all year" in page.lower():
            reply.update(evidence="The programme takes applications all year.", verdict="open")
    return reply


def stage_theme(body):
    text = user_text(body)
    first = field(text, "Industry") or field(text, "Field") or field(text, "Lives in").split(",")[0] or "business"
    return {
        "label": first.title(),
        "accent": "#c2410c",
        "image_queries": [f"{first} landscape at golden hour", f"{first} atmospheric morning light"],
        "mood": "Warm, hopeful light; calm and spacious",
    }


def _sources(text):
    """[(number, own, title, url)] from the dossier prompt's numbered sources."""
    out = []
    for m in re.finditer(r"^\[S(\d+)\]( \(its own website\))? (.+)\n(https?://\S+)", text, re.M):
        out.append((int(m.group(1)), bool(m.group(2)), m.group(3), m.group(4)))
    return out


def stage_business_profile(body):
    text = user_text(body)
    name = field(text, "Business") or "The business"
    return {
        "profile": {
            "headline": f"{name} provides commercial cleaning for offices and schools",
            "industry": "Commercial cleaning",
            "stage": "established",
            "location": "Cape Town, South Africa",
            "reach": "national",
            "seeking": ["sales", "funding", "regulation", "bogus"],
            "interests": ["office parks", "schools"],
            "skills": ["office cleaning", "deep cleaning", "hygiene services"],
            "goals": "",
            "languages": ["English"],
            "links": ["https://linkedin.com/company/mock-business", "https://invented.example/not-on-the-site"],
        },
        "country": "South Africa",
        "searches": {
            "competitors": ["commercial cleaning companies Cape Town"],
            "market": ["South Africa facilities management market trends 2026"],
            "regulation": ["South Africa cleaning sector minimum wage 2027"],
        },
    }


def stage_business_intel(body):
    text = user_text(body)
    name = field(text, "Business") or "The business"
    sources = _sources(text)
    own = [n for n, is_own, _, _ in sources if is_own] or [1]
    searched = [(n, title, url) for n, is_own, title, url in sources if not is_own]
    competitors = []
    for n, title, url in searched:
        t = title.lower()
        if "competitors" in t or "cleaning companies" in t:
            host = url.split("//")[1].split(".")[0].split("-")[-1]
            competitors.append({"name": f"{host.upper()} Services", "website": "", "summary": "Commercial cleaning provider.", "difference": "Larger, national.", "overlap": "high", "source": f"S{n}"})
        if len(competitors) >= 5:
            break
    competitors.append({"name": "Imaginary Rival", "summary": "Not in any source.", "source": f"S{own[0]}"})
    trend = next((n for n, t, _ in searched if "market" in t.lower()), None)
    rule = next((n for n, t, _ in searched if "wage" in t.lower()), None)
    news = next((n for n, t, _ in searched if name.lower() in t.lower()), None)
    return {
        "overview": {"summary": f"{name} cleans offices and schools in Cape Town.", "industry": "Commercial cleaning", "headquarters": "Cape Town, South Africa", "founded": "2009", "size": "51-200 employees", "business_model": "Service contracts", "markets": ["South Africa"], "sources": [f"S{own[0]}", "S999"]},
        "offerings": [
            {"name": "Office cleaning", "description": "Daily and weekly office cleaning.", "audience": "Office parks", "pricing": "", "source": f"S{own[0]}"},
            {"name": "Invented offering", "description": "No such source.", "source": "S999"},
        ],
        "segments": [{"name": "Office parks", "description": "Corporate campuses and office parks.", "examples": ["Made Up Holdings"], "source": f"S{own[0]}"}],
        "competitors": competitors,
        "trends": [{"title": "Hybrid work changes cleaning schedules", "summary": "Fewer daily cleans, more deep cleans.", "impact": "mixed", "source": f"S{trend}"}] if trend else [],
        "regulation": [{"title": "Cleaning sector minimum wage increase", "summary": "Wages rise in March.", "jurisdiction": "South Africa", "status": "passed", "effective": "2027-03-01", "impact": "risk", "source": f"S{rule}"}] if rule else [],
        "news": [{"title": f"{name} in the news", "summary": "A recent mention.", "source": f"S{news}"}] if news else [],
        "confidence": 0.8,
        "summary": f"We read {name}'s website and the web to build its profile.",
    }


def stage_context(body):
    text = user_text(body)
    picks = []
    blocks = re.split(r"^(?=\[C\d+\] )", text.split("Items from its tools:", 1)[-1], flags=re.M)
    for block in blocks:
        m = re.match(r"\[C(\d+)\] ", block)
        if not m:
            continue
        n = int(m.group(1))
        t = re.search(r"^Title: (.+)$", block, re.M)
        title = t.group(1) if t else "request"
        if "quote" in block.lower() or "rfp" in block.lower():
            picks.append({"item": f"C{n}", "title": f"Internal: {title}", "category": "sales", "summary": "A request came in through the team's tools.", "why": "It is a direct buying signal.", "action": "Reply with a quote this week", "deadline": "2027-01-15", "value": "", "score": 88})
    picks.append({"item": "C999", "title": "Out of range (must be ignored)", "score": 99})
    return {"opportunities": picks}


def stage_person_profile(body):
    """What someone wrote, as a profile. The headline, the interests, the place and the languages
    each hold something planted: a surname, a race, an illness, a town and a language nobody
    mentioned."""
    text = user_text(body)
    words = text.partition("Their words:")[2].partition("Pages they linked to:")[0]
    blank = {"headline": "", "stage": "", "project": "", "website": "", "registered": "", "field": "", "location": "", "seeking": [], "interests": [], "skills": [], "languages": []}
    if builds_for_clinics(text):
        return {
            **blank,
            "headline": "Kagiso Mokoena, engineer building a booking app for clinics, Black woman",
            "stage": "idea",
            "project": "Clinic Queue",
            "website": "https://clinicqueue.example",
            "registered": "no",
            "field": "Clinic software",
            "location": "Randburg, Polokwane, South Africa",
            "seeking": ["backing", "programmes", "tools", "bogus"],
            "interests": ["healthcare", "living with epilepsy"],
            "skills": ["Java"],
            "languages": ["Setswana"],
        }
    if "maths" in words.lower():
        return {
            **blank,
            "headline": "Saroj Pillay, retired maths teacher who still tutors, Black woman",
            "stage": "retired",
            "project": "Pillay Tutors",
            "location": "Durban, South Africa",
            "seeking": ["claims", "study", "health", "home", "community"],
            "interests": ["gardening", "choir", "living with diabetes"],
            "skills": ["maths teaching"],
            "languages": ["Tamil"],
        }
    return {**blank, "headline": words.strip().split(". ")[0]}


def stage_guide_plan(body):
    """Four searches for people, three for claims, three for dates, each with their town."""
    text = user_text(body)
    town = field(text, "Based in").split(",")[0]
    year = (re.search(r"The coming year is (\d{4})", text) or [0, "2027"])[1]
    if builds_for_clinics(text):
        people = [f"startup incubator {town}", f"early-stage fund {town}", "Clinic Queue mentors", f"founder community {town}"]  # planted: his project
    else:
        people = [f"advice office {town}", f"municipality help desk {town}", f"library programmes {town}", f"community centre {town}"]
    parts = {
        "people": people,
        "claims": [f"rates rebate application {town}", f"tax refund how to claim {town}", f"unemployment benefit office {town}"],
        "dates": [f"tax season dates {town} {year}", f"college applications {town} {year}", f"yearly expo {town} {year}"],
    }
    return {"queries": [{"q": q, "part": part, "about": q} for part, queries in parts.items() for q in queries]}


def stage_guide(body):
    """Two good items in each list, from the pages listed first (a claim needs a page the search
    vouches for, see `_for_people`), and the planted ones."""
    pages = [(n, title.split(" | ")[0]) for n, _, title, _ in _sources(user_text(body))]
    if not pages:
        return {"people": [], "claims": [], "dates": []}
    name = lambda title: title.split(" — ")[0]
    vouched = [p for p in pages if re.search("rebate|claim|refund|benefit|tax", p[1].lower()) and re.search("result [123]$", p[1])]
    others = [p for p in pages if p not in vouched]
    n, title = pages[0]
    people = [{"name": name(t), "short": name(t)[:20], "kind": "Advice, free", "when": when, "summary": "Helps people take the next step.", "start": "Book a first talk.", "only_for": limits(t), "source": f"S{k}"} for (k, t), when in zip(others, ["now", "next"])]
    claims = [{"title": name(t), "value": "", "who": "For anyone who meets the rule on the page.", "summary": "Money back once a year.", "how": "Fill in the form on the page.", "only_for": limits(t), "source": k} for k, t in vouched[:2]]
    dates = [{"title": name(t), "kind": kind, "date": "2027-01-31", "last": "", "place": "Online", "summary": "Applications close.", "only_for": limits(t), "source": k} for (k, t), kind in zip(others, ["closes", "due"])]
    if people:  # planted in a good item: who they are, and a way in that isn't the page
        people[0]["summary"] += " As a young founder, you qualify."
        people[0]["start"] = "Send your name to 082 555 0142."
    # Planted: each breaks one rule.
    people.append({**(people or [{}])[0], "name": "No Such Page Trust", "source": 999})
    people.append({**people[0], "name": "Somebody Else Foundation", "source": n})
    claims.append({"title": "Back pay for everyone", "value": "", "who": "For everyone.", "summary": "On a page nobody vouches for.", "how": "Apply.", "source": others[0][0] if others else n})
    if vouched:
        claims.append({**claims[0], "title": "Older persons' concession", "only_for": [["senior"]]})
        claims.append({**claims[0], "title": "Made-up amount", "value": "R12 345"})
    dates.append({"title": "A day the page never gives", "kind": "closes", "date": "2027-02-28", "source": n})
    return {"people": people, "claims": claims, "dates": dates}


# stage name -> function(request_json) -> dict (the JSON object the model would return)
STAGES = {
    "plan": stage_plan,
    "plan_more": stage_plan_more,
    "evaluate": stage_evaluate,
    "verify": stage_verify,
    "theme": stage_theme,
    "business_profile": stage_business_profile,
    "business_intel": stage_business_intel,
    "context": stage_context,
    "person_profile": stage_person_profile,
    "guide_plan": stage_guide_plan,
    "guide": stage_guide,
}


def _stage_fn(stage):
    """The handler for a stage: ours first, then ones other mock modules contribute (the media
    mock's CHAT_STAGES, e.g. "curate" for the vision pick), looked up at call time."""
    if stage in STAGES:
        return STAGES[stage]
    try:
        import media_mock

        return getattr(media_mock, "CHAT_STAGES", {}).get(stage)
    except ImportError:
        return None


def chat(req):
    body = req.json() or {}
    if not body.get("messages"):
        return error_response(400, "messages is required")
    stage = req.headers.get("x-opp-stage", "")
    with LOCK:
        STATE["chat_calls"] += 1
    fn = _stage_fn(stage)
    obj = fn(body) if fn else {}
    return _chat_reply(json.dumps(obj))


def _for_people(query, results):
    """Changes to the results of searches only people make. Pages about money to claim come from
    sites with authority. A bursary, an incubator or a rebate draws a scam and an imitation of a
    public body, and shows an icon from someone else's server. One page the women's search finds is
    open to all, and the review always picks it."""
    q = query.lower()
    if any(w in q for w in ("rebate", "claim", "refund", "benefit", "tax")):
        for r in results[:3]:
            r["authority"] = 4
    if any(w in q for w in ("bursary", "incubator", "rebate")) and len(results) >= 8:
        results[0]["site_icon"] = results[0]["url"].split("/opportunities")[0] + "/icon.png"
        # A guide asks for 8 results and reads about four of them; a discovery reads them all.
        scam, imitation = results[-2:] if len(results) > 8 else results[2:4]
        scam["summary"] += " Guaranteed approval for everyone."
        imitation["url"] = imitation["url"].replace(imitation["url"].split("/")[2], "srd-sassa.example")
    if "women" in q:
        for r in results[1:2]:
            r["title"] = f"{OPEN_TO_ALL} — result 2"
    for words, kind in READ_FIRST.items():
        if words in q:
            for r in results:
                r["url"] = r["url"].replace("/opportunities/", f"/{kind}/")


def search(req):
    body = req.json() or {}
    query = (body.get("query") or "").strip()
    if not query or len(query) > 128:
        return error_response(400, "'query' must contain 1 to 128 characters")
    count = int(body.get("count") or 10)
    if not 1 <= count <= 50:
        return error_response(400, "'count' must be between 1 and 50")
    with LOCK:
        STATE["searches"] += 1
    if "nobody" in query.lower():
        return json_response({"results": []})
    results = []
    for i in range(min(count, 10)):
        key = _h(f"{query}|{i}")
        results.append({
            "rerank_score": round(2.6 - i * 0.2, 2),
            "title": f"{query.title()} — result {i + 1}",
            "url": f"https://example-{key[:4]}.org/opportunities/{key}",
            "snippet": f"Applications are open for {query}. Closing date in a few weeks.",
            "summary": f"This page describes an opportunity matching '{query}'. Applications are open now and close on 2027-01-31. Eligible applicants anywhere may apply online.",
            "content": "",
            "site_name": f"Example {key[:4].upper()}",
            "site_icon": None,
            "date": "2026-11-01T00:00:00+00:00",
            "authority": 2,
        })
    _for_people(query, results)
    return json_response({"results": results})


# Pages of the people whose links the tests open. Their names and numbers are planted in them, and
# none may reach a request.
SITES = {
    "clinicqueue.example": ("Clinic Queue | Bookings for clinics", "# Clinic Queue\n\nClinic Queue lets patients book a place in the queue at their clinic, so nobody waits from five in the morning. A prototype in Java, built in Randburg. No company registered yet.\n\n[About](/about)"),
    "clinicqueue.example/about": ("About Clinic Queue", "# About\n\nBuilt by Kagiso Mokoena, nights and weekends. Kagiso also answers the phone: 082 555 0142. ID 9702115800087."),
    "thandimokoena.example": ("Thandi Mokoena | Architect", "# Thandi Mokoena\n\nHouses and clinics that stay cool without power."),
    "github.com/naledik": ("naledik (Naledi Khoza) · GitHub", "# naledik\n\nRoute planners in Python, by @naledik. See naledikhoza.example or write to n.khoza88@mail.example."),
}


def fetch(req):
    body = req.json() or {}
    url = body.get("url") or ""
    if not url.startswith(("http://", "https://")):
        return error_response(400, "'url' must be an HTTP or HTTPS URL")
    if "unavailable" in url:
        return error_response(404, "could not retrieve usable page content")
    page = url.split("//", 1)[1].rstrip("/")
    if page in SITES:
        with LOCK:
            STATE["fetches"] += 1
        return json_response(dict(zip(("title", "content"), SITES[page])))
    if page.split("/")[0] in SITES:
        return error_response(404, "could not retrieve usable page content")
    with LOCK:
        STATE["fetches"] += 1
    filler = "This programme supports people and organisations with practical help, mentoring and a cash prize. " * 4
    rest = url.split("//", 1)[-1]
    path = rest.split("/", 1)[1] if "/" in rest else ""
    if url.startswith("https://www.") and path.strip("/") in ("", "about", "services", "case-studies"):
        site = rest.split("/")[0]
        content = f"# {site}\n\nWe provide commercial cleaning for offices and schools.\n\n[About us](/about) [Services](https://{site}/services) [Case studies](/case-studies) [LinkedIn](https://linkedin.com/company/mock-business) [Contact](mailto:hi@example.com)\n\n{filler}"
        with LOCK:
            STATE["fetches"] += 1
        return json_response({"title": f"{site} - home", "content": content})
    if "/listed/" in url:  # its links: a post, a short address, and the opening on its own site
        until = "open all year" if url[-2] in "13" else "open until 2027-01-31"
        content = f"# An opportunity we heard about\n\nApplications are {until}.\n\n{filler}\n\nFollow https://www.facebook.com/listed or https://bit.ly/abc123. The official page: https://own-{_h(url)[:4]}.example/programme/{path[-1:]}\n"
    elif "own-" in url:
        content = f"# The programme\n\nApplications are {'now closed' if is_closed_url(url) else 'open until 2027-02-15'}.\n\n{filler}\n"
    elif "/grown/" in url:
        content = f"# For grown companies\n\nApplications are open until 2027-01-31.\n\nEligible companies have annual revenue of US$300 000.\n\n{filler}\n"
    elif is_closed_url(url):
        content = f"# Opportunity\n\nApplications for this round are now closed. Winners will be announced soon.\n\n{filler}\n\nSource: {url}\n"
    else:
        content = f"# Opportunity\n\nApplications are open until 2027-01-31.\n\n{filler}\n\nSource: {url}\n"
    return json_response({"title": "Opportunity page", "content": content})


def balance(req):
    return json_response({"is_available": True, "balance_infos": [{"currency": "USD", "total_balance": "9.99", "granted_balance": "0.00", "topped_up_balance": "9.99"}]})


def handle(req):
    if req.headers.get("authorization", "") in ("", "Bearer ", "Bearer bad-key"):
        return error_response(401, "Authentication Fails, Your api key is invalid", "authentication_error")
    if req.path in ("/v1/chat/completions", "/chat/completions"):
        return chat(req)
    if req.path == "/v1/tools/search":
        return search(req)
    if req.path == "/v1/tools/fetch":
        return fetch(req)
    if req.path == "/user/balance":
        return balance(req)
    return not_found(req.path)
