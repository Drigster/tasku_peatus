//! Announcements and disruptions from transport.tallinn.ee.
//!
//! The site loads two feeds and parses them in `pg.updateRouteNotices`
//! (`JS/tallinn3.js`); this follows it:
//!
//! - `announcements.json`: planned changes. `transport` lists every mode
//!   ("Buss, Troll"), and `routes` holds route *codes*, where 100–199 is the
//!   "a" variant of a bus route, 200–299 the "b" one, 300–399 a tram and 400+
//!   a trolleybus. Valid from `valid_start_time` (a date), open-ended unless
//!   `valid_end_time` is set.
//! - `interruptions.json`: disruptions happening now. `transport` is one mode,
//!   `routes` are plain numbers, optionally with a direction
//!   (`"5 -> Kopli"`), and the headline is in `announcement`.
//!
//! Both carry an HTML `info` body and a `publication_start_time` /
//! `publication_end_time` window (`dd.mm.yyyy HH:MM`, Tallinn time) outside
//! which the site doesn't show them.

use std::{sync::LazyLock, time::Duration};

use chrono::{Local, NaiveDateTime};
use regex::Regex;
use serde::Deserialize;

use crate::utils::transit::parsers::routes::RouteType;

const ANNOUNCEMENTS_URL: &str = "https://transport.tallinn.ee/announcements.json";
const INTERRUPTIONS_URL: &str = "https://transport.tallinn.ee/interruptions.json";
const TIMEOUT: Duration = Duration::from_secs(10);

#[derive(Debug, Clone, Copy, PartialEq)]
pub enum NoticeKind {
    Disruption,
    Announcement,
}

/// One notice, ready to show.
#[derive(Debug, Clone, PartialEq)]
pub struct Notice {
    pub kind: NoticeKind,
    pub title: String,
    pub routes: Vec<RouteType>,
    /// When it applies, as the feed writes it: "from 07.12.2026", or a range.
    pub period: String,
    /// The `info` body as plain text, paragraphs separated by blank lines.
    pub body: String,
    /// Links in the body, as (text, url).
    pub links: Vec<(String, String)>,
}

/// One entry of either feed; the fields one feed lacks stay empty.
#[derive(Deserialize, Default)]
#[serde(default)]
struct RawNotice {
    transport: Option<String>,
    routes: Option<String>,
    info: Option<String>,
    publication_start_time: Option<String>,
    publication_end_time: Option<String>,
    // Announcements
    title: Option<String>,
    valid_start_time: Option<String>,
    valid_end_time: Option<String>,
    // Interruptions
    announcement: Option<String>,
    start_time: Option<String>,
    end_time: Option<String>,
}

/// Fetches both feeds: disruptions first, then announcements, each in feed
/// order, leaving out those outside their publication window.
pub fn fetch() -> Result<Vec<Notice>, String> {
    let now = Local::now().naive_local();
    let mut notices = parse(&get(INTERRUPTIONS_URL)?, NoticeKind::Disruption, now)?;
    notices.extend(parse(
        &get(ANNOUNCEMENTS_URL)?,
        NoticeKind::Announcement,
        now,
    )?);
    Ok(notices)
}

fn get(url: &str) -> Result<String, String> {
    ureq::get(url)
        .config()
        .timeout_global(Some(TIMEOUT))
        .build()
        .header(
            "User-Agent",
            concat!("tasku_peatus/", env!("CARGO_PKG_VERSION")),
        )
        .call()
        .map_err(|e| format!("{url}: {e}"))?
        .body_mut()
        .read_to_string()
        .map_err(|e| format!("{url}: {e}"))
}

fn parse(body: &str, kind: NoticeKind, now: NaiveDateTime) -> Result<Vec<Notice>, String> {
    // The site treats an empty response as no notices.
    if body.trim().is_empty() {
        return Ok(Vec::new());
    }
    let raw: Vec<RawNotice> = serde_json::from_str(body).map_err(|e| e.to_string())?;
    Ok(raw
        .into_iter()
        .filter(|n| is_published(n, now))
        .map(|n| to_notice(n, kind))
        .collect())
}

fn is_published(notice: &RawNotice, now: NaiveDateTime) -> bool {
    let starts = notice
        .publication_start_time
        .as_deref()
        .and_then(parse_time);
    let ends = notice.publication_end_time.as_deref().and_then(parse_time);
    starts.is_none_or(|start| start <= now) && ends.is_none_or(|end| end >= now)
}

fn parse_time(text: &str) -> Option<NaiveDateTime> {
    NaiveDateTime::parse_from_str(text.trim(), "%d.%m.%Y %H:%M").ok()
}

fn to_notice(raw: RawNotice, kind: NoticeKind) -> Notice {
    let (title, start, end) = match kind {
        NoticeKind::Disruption => (raw.announcement, raw.start_time, raw.end_time),
        NoticeKind::Announcement => (
            raw.title,
            raw.valid_start_time
                .or(raw.start_time.map(|t| date_part(&t))),
            raw.valid_end_time,
        ),
    };
    let period = match (non_empty(start), non_empty(end)) {
        (Some(start), Some(end)) => format!("{start} – {end}"),
        (Some(start), None) => format!("From {start}"),
        (None, Some(end)) => format!("Until {end}"),
        (None, None) => String::new(),
    };
    let info = raw.info.unwrap_or_default();
    Notice {
        kind,
        title: decode_entities(title.as_deref().unwrap_or_default())
            .split_whitespace()
            .collect::<Vec<_>>()
            .join(" "),
        routes: routes(
            kind,
            raw.transport.as_deref().unwrap_or_default(),
            raw.routes.as_deref().unwrap_or_default(),
        ),
        period,
        body: html_to_text(&info),
        links: links(&info),
    }
}

fn non_empty(text: Option<String>) -> Option<String> {
    text.map(|t| t.trim().to_string()).filter(|t| !t.is_empty())
}

fn date_part(time: &str) -> String {
    time.split(' ').next().unwrap_or_default().to_string()
}

/// The routes a notice names, without repeats.
fn routes(kind: NoticeKind, transport: &str, routes: &str) -> Vec<RouteType> {
    // The site picks the first mode for anything that isn't a route code.
    let mode = transport
        .split(',')
        .map(str::trim)
        .find(|t| !t.is_empty())
        .unwrap_or("Buss");
    let mut found: Vec<RouteType> = Vec::new();
    for entry in routes.split(',') {
        // Drop the direction of "5 -> Kopli".
        let number = entry.split("->").next().unwrap_or_default().trim();
        if number.is_empty() {
            continue;
        }
        let route = match (kind, number.parse::<u32>()) {
            (NoticeKind::Announcement, Ok(code)) => from_route_code(code),
            _ => with_mode(mode, number.to_uppercase()),
        };
        if !found.contains(&route) {
            found.push(route);
        }
    }
    found
}

/// An announcement's route code as a route: 126 is bus 26A, 305 tram 5.
fn from_route_code(code: u32) -> RouteType {
    match code {
        0..100 => RouteType::Bus(code.to_string()),
        100..200 => RouteType::Bus(format!("{}A", code % 100)),
        200..300 => RouteType::Bus(format!("{}B", code % 100)),
        300..400 => RouteType::Tram((code % 100).to_string()),
        _ => RouteType::Trol((code % 100).to_string()),
    }
}

fn with_mode(mode: &str, number: String) -> RouteType {
    match mode {
        "Tramm" => RouteType::Tram(number),
        "Troll" => RouteType::Trol(number),
        _ => RouteType::Bus(number),
    }
}

static BREAK: LazyLock<Regex> =
    LazyLock::new(|| Regex::new(r"(?i)<br\s*/?>|</(p|div|h[1-6])>|<li[^>]*>").unwrap());
static TAG: LazyLock<Regex> = LazyLock::new(|| Regex::new(r"<[^>]*>").unwrap());
static LINK: LazyLock<Regex> = LazyLock::new(|| {
    Regex::new(r#"(?is)<a\s[^>]*href\s*=\s*["']([^"']+)["'][^>]*>(.*?)</a>"#).unwrap()
});
static ENTITY: LazyLock<Regex> =
    LazyLock::new(|| Regex::new(r"&(#[0-9]+|#[xX][0-9a-fA-F]+|[a-zA-Z]+);").unwrap());

/// The body as plain text: one line per paragraph, blank lines between them.
fn html_to_text(html: &str) -> String {
    let with_breaks = BREAK.replace_all(html, "\n");
    let text = decode_entities(&TAG.replace_all(&with_breaks, ""));
    text.lines()
        .map(|line| line.split_whitespace().collect::<Vec<_>>().join(" "))
        .filter(|line| !line.is_empty())
        .collect::<Vec<_>>()
        .join("\n\n")
}

/// The body's links, as (text, url). A link without text is named by its
/// url.
fn links(html: &str) -> Vec<(String, String)> {
    let mut found: Vec<(String, String)> = Vec::new();
    for capture in LINK.captures_iter(html) {
        let url = decode_entities(&capture[1]).trim().to_string();
        if !url.starts_with("http") {
            continue;
        }
        let text = decode_entities(&TAG.replace_all(&capture[2], ""))
            .split_whitespace()
            .collect::<Vec<_>>()
            .join(" ");
        let text = if text.is_empty() { url.clone() } else { text };
        if !found.iter().any(|(_, seen)| *seen == url) {
            found.push((text, url));
        }
    }
    found
}

fn decode_entities(text: &str) -> String {
    ENTITY
        .replace_all(text, |c: &regex::Captures| {
            let name = &c[1];
            let decoded =
                if let Some(hex) = name.strip_prefix("#x").or_else(|| name.strip_prefix("#X")) {
                    u32::from_str_radix(hex, 16).ok().and_then(char::from_u32)
                } else if let Some(decimal) = name.strip_prefix('#') {
                    decimal.parse().ok().and_then(char::from_u32)
                } else {
                    named_entity(name)
                };
            match decoded {
                // A non-breaking space only keeps words together on the web.
                Some('\u{a0}') => " ".to_string(),
                Some(ch) => ch.to_string(),
                None => c[0].to_string(),
            }
        })
        .into_owned()
}

/// The named entities the feeds use: HTML basics and Estonian letters.
fn named_entity(name: &str) -> Option<char> {
    Some(match name {
        "amp" => '&',
        "lt" => '<',
        "gt" => '>',
        "quot" => '"',
        "apos" => '\'',
        "nbsp" => '\u{a0}',
        "auml" => 'ä',
        "Auml" => 'Ä',
        "ouml" => 'ö',
        "Ouml" => 'Ö',
        "uuml" => 'ü',
        "Uuml" => 'Ü',
        "otilde" => 'õ',
        "Otilde" => 'Õ',
        "scaron" => 'š',
        "Scaron" => 'Š',
        "zcaron" => 'ž',
        "Zcaron" => 'Ž',
        "ndash" => '–',
        "mdash" => '—',
        "hellip" => '…',
        "laquo" => '«',
        "raquo" => '»',
        "bdquo" => '„',
        "ldquo" => '“',
        "rdquo" => '”',
        "lsquo" => '‘',
        "rsquo" => '’',
        _ => return None,
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    fn at(text: &str) -> NaiveDateTime {
        parse_time(text).unwrap()
    }

    const ANNOUNCEMENTS: &str = r#"[{"transport":"Buss","routes":"8, 26, 126, 41","stops":"","info":"<p>Alates 07.12.2026 tehakse bussiliinidel nr 8, 26, 26A ja 41 Paldiski maanteel linnast v&auml;ljuval suunal peatus Hipodroom<\/p>","stop_codes":"","publication_start_time":"07.12.2026 07:30","publication_end_time":"14.12.2026 23:59","valid_start_time":"07.12.2026","valid_end_time":null,"title":"Peatus Hipodroom bussiliinidel nr 8, 26, 26A ja 41 alates 07.12.2026"},{"transport":"Buss","routes":"23, 35, 40, 67","stops":"","info":"<p>Ehitust&ouml;&ouml;de t&otilde;ttu suletakse peatus<\/p>\r\n<p><strong>Bussiliinid nr 23, 35, 40 ja 67 <a href=\"https:\/\/opinfo.tallinn.ee\/transpordifail\/1432773.png\">vaata skeemi<\/a><\/strong><\/p>\r\n<p>&nbsp;<\/p>\r\n<p>Vabandame!<\/p>","stop_codes":"","publication_start_time":"24.09.2026 10:00","publication_end_time":"31.03.2027 23:59","valid_start_time":"29.09.2026","valid_end_time":null,"title":"Kaarli puiesteel asuv peatus  Vabaduse väljak   on suletud"}]"#;

    #[test]
    fn reads_announcements() {
        let notices = parse(
            ANNOUNCEMENTS,
            NoticeKind::Announcement,
            at("07.12.2026 15:00"),
        )
        .unwrap();
        assert_eq!(notices.len(), 2);

        let first = &notices[0];
        assert_eq!(first.kind, NoticeKind::Announcement);
        assert_eq!(
            first.routes,
            [
                RouteType::Bus("8".into()),
                RouteType::Bus("26".into()),
                RouteType::Bus("26A".into()),
                RouteType::Bus("41".into()),
            ]
        );
        assert_eq!(first.period, "From 07.12.2026");
        assert!(first.body.contains("linnast väljuval suunal"));

        let second = &notices[1];
        assert_eq!(
            second.title,
            "Kaarli puiesteel asuv peatus Vabaduse väljak on suletud"
        );
        assert_eq!(
            second.body,
            "Ehitustööde tõttu suletakse peatus\n\nBussiliinid nr 23, 35, 40 ja 67 vaata skeemi\n\nVabandame!"
        );
        assert_eq!(
            second.links,
            [(
                "vaata skeemi".to_string(),
                "https://opinfo.tallinn.ee/transpordifail/1432773.png".to_string()
            )]
        );
    }

    #[test]
    fn leaves_out_notices_outside_their_publication_window() {
        let before = parse(
            ANNOUNCEMENTS,
            NoticeKind::Announcement,
            at("07.12.2026 07:00"),
        )
        .unwrap();
        assert_eq!(before.len(), 1);
        let after = parse(
            ANNOUNCEMENTS,
            NoticeKind::Announcement,
            at("15.12.2026 00:00"),
        )
        .unwrap();
        assert_eq!(after.len(), 1);
    }

    #[test]
    fn reads_route_codes_like_the_site() {
        assert_eq!(from_route_code(8), RouteType::Bus("8".into()));
        assert_eq!(from_route_code(108), RouteType::Bus("8A".into()));
        assert_eq!(from_route_code(221), RouteType::Bus("21B".into()));
        assert_eq!(from_route_code(305), RouteType::Tram("5".into()));
        assert_eq!(from_route_code(481), RouteType::Trol("81".into()));
    }

    #[test]
    fn reads_interruptions() {
        let body = r#"[{"transport":"Tramm","routes":"5 -> Kopli, 6, 5","stop_codes":"","announcement":"Trammiliiklus on h&auml;iritud","info":"<p>Avarii t&otilde;ttu<\/p>","start_time":"07.12.2026 14:10","end_time":"07.12.2026 16:00","publication_start_time":"07.12.2026 14:10","publication_end_time":""}]"#;
        let notices = parse(body, NoticeKind::Disruption, at("07.12.2026 15:00")).unwrap();
        assert_eq!(
            notices,
            [Notice {
                kind: NoticeKind::Disruption,
                title: "Trammiliiklus on häiritud".into(),
                routes: vec![RouteType::Tram("5".into()), RouteType::Tram("6".into())],
                period: "07.12.2026 14:10 – 07.12.2026 16:00".into(),
                body: "Avarii tõttu".into(),
                links: vec![],
            }]
        );
    }

    #[test]
    fn empty_feeds_have_no_notices() {
        let now = at("07.12.2026 15:00");
        assert_eq!(parse("[]", NoticeKind::Disruption, now), Ok(vec![]));
        assert_eq!(parse("", NoticeKind::Disruption, now), Ok(vec![]));
    }

    #[test]
    fn decodes_entities() {
        assert_eq!(
            decode_entities("&Uuml;histransport &amp; &#245;&#x161;&nbsp;x &bogus;"),
            "Ühistransport & õš x &bogus;"
        );
    }
}
