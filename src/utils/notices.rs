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
//!
//! Each entry is stored in the timetable database as downloaded, and parsed
//! again when shown. Notices stay after the site drops them, shown as
//! earlier ones, until [`db::record_notices`] deletes them; the tab works
//! offline from what's stored.

use std::{sync::LazyLock, time::Duration};

use chrono::{DateTime, Local, NaiveDateTime, Utc};
use regex::Regex;
use serde::Deserialize;

use crate::utils::transit::{
    db::{self, NoticeEntry, NoticeFeed},
    parsers::routes::RouteType,
};

const ANNOUNCEMENTS_URL: &str = "https://transport.tallinn.ee/announcements.json";
const INTERRUPTIONS_URL: &str = "https://transport.tallinn.ee/interruptions.json";
const TIMEOUT: Duration = Duration::from_secs(10);

#[derive(Debug, Clone, Copy, PartialEq)]
pub enum NoticeKind {
    Disruption,
    Announcement,
}

/// When a notice applies, in dates as the feed writes them: "07.12.2026".
#[derive(Debug, Clone, Default, PartialEq)]
pub struct Period {
    pub start: Option<String>,
    pub end: Option<String>,
}

impl Period {
    /// Part of [`Notice::key`], which is stored: changing this text would make
    /// every notice unread again.
    fn key(&self) -> String {
        match (&self.start, &self.end) {
            (Some(start), Some(end)) => format!("{start} – {end}"),
            (Some(start), None) => format!("From {start}"),
            (None, Some(end)) => format!("Until {end}"),
            (None, None) => String::new(),
        }
    }
}

/// One notice, ready to show.
#[derive(Debug, Clone, PartialEq)]
pub struct Notice {
    pub kind: NoticeKind,
    pub title: String,
    pub routes: Vec<RouteType>,
    pub period: Period,
    /// The `info` body, paragraph by paragraph.
    pub body: Vec<Vec<Inline>>,
    /// Whether the site lists it now: the last download had it, and it's
    /// inside its publication window. Otherwise it's an earlier one.
    pub current: bool,
    pub read: bool,
}

impl Notice {
    /// Whether this is a disruption the site lists now.
    pub fn is_current_disruption(&self) -> bool {
        self.current && self.kind == NoticeKind::Disruption
    }

    /// Names the notice for remembering it was seen: the same notice in the
    /// next download has the same key.
    pub fn key(&self) -> String {
        format!("{:?}|{}|{}", self.kind, self.title, self.period.key())
    }
}

/// A run of a body paragraph's text in one style.
#[derive(Debug, Clone, PartialEq)]
pub struct Inline {
    pub text: String,
    pub bold: bool,
    /// Where the text links to, if it's a link.
    pub link: Option<String>,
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

/// The notices to show, and whether they're a saved copy.
#[derive(Debug, Clone, PartialEq)]
pub struct Loaded {
    /// The current notices, disruptions first, then announcements, each in
    /// feed order; then the earlier ones, most recently listed first.
    pub notices: Vec<Notice>,
    /// When the stored notices were last downloaded, if the server couldn't
    /// be reached and they're shown instead.
    pub saved_at: Option<DateTime<Local>>,
}

/// Downloads both feeds and records them in the database, then shows what's
/// stored; without the server, shows what's stored from before.
pub fn load() -> Result<Loaded, String> {
    let now = Utc::now();
    let downloaded = get(INTERRUPTIONS_URL).and_then(|interruptions| {
        let announcements = get(ANNOUNCEMENTS_URL)?;
        let mut entries = feed_entries(&interruptions, NoticeFeed::Interruptions)?;
        entries.extend(feed_entries(&announcements, NoticeFeed::Announcements)?);
        Ok(entries)
    });
    match downloaded {
        Ok(entries) => match record_and_read(&entries, now) {
            Ok(stored) => Ok(Loaded {
                notices: to_notices(stored, now),
                saved_at: None,
            }),
            // Still shown, as all current and unread.
            Err(e) => {
                log::warn!("Could not store the notices: {e}");
                let stored = entries
                    .into_iter()
                    .enumerate()
                    .map(|(order, entry)| db::StoredNotice {
                        key: entry.key,
                        feed: entry.feed,
                        raw: entry.raw,
                        feed_order: order as i64,
                        listed: true,
                        last_listed: now,
                        read: false,
                    })
                    .collect();
                Ok(Loaded {
                    notices: to_notices(stored, now),
                    saved_at: None,
                })
            }
        },
        Err(error) => {
            let stored = open()
                .and_then(|conn| db::stored_notices(&conn).map_err(|e| e.to_string()))
                .map_err(|e| format!("{error}; nothing stored: {e}"))?;
            let Some(saved_at) = stored.iter().map(|notice| notice.last_listed).max() else {
                return Err(error);
            };
            log::warn!("Could not download the notices, showing the stored ones: {error}");
            Ok(Loaded {
                notices: to_notices(stored, now),
                saved_at: Some(saved_at.with_timezone(&Local)),
            })
        }
    }
}

/// Marks these notices as read in the database.
pub fn mark_read(keys: &[String]) -> Result<(), String> {
    let mut conn = open()?;
    db::mark_notices_read(&mut conn, keys).map_err(|e| e.to_string())
}

/// The database as the app's queries open it; the startup refresh creates
/// and migrates it.
fn open() -> Result<rusqlite::Connection, String> {
    db::open_reader(&db::path()).map_err(|e| e.to_string())
}

fn record_and_read(
    entries: &[NoticeEntry],
    now: DateTime<Utc>,
) -> Result<Vec<db::StoredNotice>, String> {
    let mut conn = open()?;
    let deleted = db::record_notices(&mut conn, entries, now).map_err(|e| e.to_string())?;
    if deleted > 0 {
        log::info!("Deleted {deleted} notices the site stopped listing");
    }
    db::stored_notices(&conn).map_err(|e| e.to_string())
}

/// The entries of a downloaded feed, with their keys. An empty body is no
/// entries, as on the site.
pub fn feed_entries(body: &str, feed: NoticeFeed) -> Result<Vec<NoticeEntry>, String> {
    if body.trim().is_empty() {
        return Ok(Vec::new());
    }
    let values: Vec<serde_json::Value> = serde_json::from_str(body).map_err(|e| e.to_string())?;
    values
        .into_iter()
        .map(|value| {
            let raw = RawNotice::deserialize(&value).map_err(|e| e.to_string())?;
            Ok(NoticeEntry {
                key: to_notice(raw, kind_of(feed)).key(),
                feed,
                raw: value.to_string(),
            })
        })
        .collect()
}

/// Where a kind of notice sorts among the current ones.
fn kind_rank(kind: NoticeKind) -> u8 {
    match kind {
        NoticeKind::Disruption => 0,
        NoticeKind::Announcement => 1,
    }
}

fn kind_of(feed: NoticeFeed) -> NoticeKind {
    match feed {
        NoticeFeed::Interruptions => NoticeKind::Disruption,
        NoticeFeed::Announcements => NoticeKind::Announcement,
    }
}

/// The stored notices as shown, in the order [`Loaded::notices`] has them.
/// An entry that no longer parses is left out.
fn to_notices(stored: Vec<db::StoredNotice>, now: DateTime<Utc>) -> Vec<Notice> {
    let local_now = now.with_timezone(&Local).naive_local();
    let mut notices: Vec<(Notice, i64, i64)> = stored
        .into_iter()
        .filter_map(|stored| {
            let raw: RawNotice = serde_json::from_str(&stored.raw)
                .inspect_err(|e| log::warn!("Stored notice {} doesn't parse: {e}", stored.key))
                .ok()?;
            let current = stored.listed && is_published(&raw, local_now);
            let notice = Notice {
                current,
                read: stored.read,
                ..to_notice(raw, kind_of(stored.feed))
            };
            Some((notice, stored.feed_order, stored.last_listed.timestamp()))
        })
        .collect();
    notices.sort_by(|(a, a_order, a_listed), (b, b_order, b_listed)| {
        b.current.cmp(&a.current).then_with(|| {
            if a.current {
                // Disruptions first, then each feed in its own order.
                kind_rank(a.kind)
                    .cmp(&kind_rank(b.kind))
                    .then(a_order.cmp(b_order))
            } else {
                b_listed.cmp(a_listed)
            }
        })
    });
    notices.into_iter().map(|(notice, ..)| notice).collect()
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
    let period = Period {
        start: non_empty(start),
        end: non_empty(end),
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
        body: html_to_paragraphs(&info),
        current: true,
        read: false,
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

/// A tram route as the timetables and live departures name it: "T5".
fn tram_name(number: &str) -> String {
    if number.starts_with('T') {
        number.to_string()
    } else {
        format!("T{number}")
    }
}

/// An announcement's route code as a route: 126 is bus 26A, 305 tram T5.
fn from_route_code(code: u32) -> RouteType {
    match code {
        0..100 => RouteType::Bus(code.to_string()),
        100..200 => RouteType::Bus(format!("{}A", code % 100)),
        200..300 => RouteType::Bus(format!("{}B", code % 100)),
        300..400 => RouteType::Tram(tram_name(&(code % 100).to_string())),
        _ => RouteType::Trol((code % 100).to_string()),
    }
}

fn with_mode(mode: &str, number: String) -> RouteType {
    match mode {
        "Tramm" => RouteType::Tram(tram_name(&number)),
        "Troll" => RouteType::Trol(number),
        _ => RouteType::Bus(number),
    }
}

static TAG: LazyLock<Regex> =
    LazyLock::new(|| Regex::new(r"<(/?)([a-zA-Z][a-zA-Z0-9]*)[^>]*>").unwrap());
static HREF: LazyLock<Regex> =
    LazyLock::new(|| Regex::new(r#"(?i)href\s*=\s*["']([^"']+)["']"#).unwrap());
static ENTITY: LazyLock<Regex> =
    LazyLock::new(|| Regex::new(r"&(#[0-9]+|#[xX][0-9a-fA-F]+|[a-zA-Z]+);").unwrap());

/// The body's paragraphs, keeping bold text and links where they are in the
/// text. Any other markup is dropped.
fn html_to_paragraphs(html: &str) -> Vec<Vec<Inline>> {
    let mut builder = BodyBuilder::default();
    let mut text_start = 0;
    for tag in TAG.captures_iter(html) {
        let whole = tag.get(0).unwrap();
        builder.text(&html[text_start..whole.start()]);
        text_start = whole.end();
        let closing = !tag[1].is_empty();
        match tag[2].to_ascii_lowercase().as_str() {
            "p" | "div" | "br" | "li" | "ul" | "ol" | "tr" | "h1" | "h2" | "h3" | "h4" | "h5"
            | "h6" => builder.end_paragraph(),
            "strong" | "b" if closing => builder.bold = builder.bold.saturating_sub(1),
            "strong" | "b" => builder.bold += 1,
            "a" if closing => builder.end_link(),
            "a" => builder.start_link(
                HREF.captures(whole.as_str())
                    .map(|href| decode_entities(&href[1]).trim().to_string())
                    .filter(|url| url.starts_with("http://") || url.starts_with("https://")),
            ),
            _ => {}
        }
    }
    builder.text(&html[text_start..]);
    builder.end_paragraph();
    builder.paragraphs
}

#[derive(Default)]
struct BodyBuilder {
    paragraphs: Vec<Vec<Inline>>,
    current: Vec<Inline>,
    /// How many bold tags are open.
    bold: u32,
    link: Option<String>,
    /// Whether the open link has shown any text yet.
    link_has_text: bool,
}

impl BodyBuilder {
    fn text(&mut self, html: &str) {
        let decoded = decode_entities(html);
        let mut text = decoded.split_whitespace().collect::<Vec<_>>().join(" ");
        // Keep the spaces at the edges, collapsed, so words of neighbouring
        // runs stay apart.
        if decoded.starts_with(char::is_whitespace) && !text.is_empty() {
            text.insert(0, ' ');
        }
        if decoded.ends_with(char::is_whitespace) {
            text.push(' ');
        }
        self.push(text);
    }

    fn push(&mut self, mut text: String) {
        let after_space = self
            .current
            .last()
            .is_none_or(|last| last.text.ends_with(' '));
        if after_space {
            text = text.trim_start().to_string();
        }
        if text.is_empty() {
            return;
        }
        if self.link.is_some() {
            self.link_has_text = true;
        }
        let bold = self.bold > 0;
        match self.current.last_mut() {
            Some(last) if last.bold == bold && last.link == self.link => last.text.push_str(&text),
            _ => self.current.push(Inline {
                text,
                bold,
                link: self.link.clone(),
            }),
        }
    }

    fn start_link(&mut self, url: Option<String>) {
        self.link = url;
        self.link_has_text = false;
    }

    /// Closes the open link, naming it by its url if it had no text.
    fn end_link(&mut self) {
        if let Some(url) = self.link.clone()
            && !self.link_has_text
        {
            self.push(url);
        }
        self.link = None;
    }

    fn end_paragraph(&mut self) {
        if let Some(last) = self.current.last_mut() {
            last.text.truncate(last.text.trim_end().len());
        }
        self.current.retain(|inline| !inline.text.is_empty());
        if !self.current.is_empty() {
            self.paragraphs.push(std::mem::take(&mut self.current));
        }
    }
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
    use chrono::TimeZone;

    fn at(text: &str) -> NaiveDateTime {
        parse_time(text).unwrap()
    }

    /// A feed as shown at `now` right after downloading it: its current
    /// notices.
    fn parse(body: &str, kind: NoticeKind, now: NaiveDateTime) -> Result<Vec<Notice>, String> {
        let feed = match kind {
            NoticeKind::Disruption => NoticeFeed::Interruptions,
            NoticeKind::Announcement => NoticeFeed::Announcements,
        };
        let now = Local.from_local_datetime(&now).unwrap().to_utc();
        let stored = feed_entries(body, feed)?
            .into_iter()
            .enumerate()
            .map(|(order, entry)| db::StoredNotice {
                key: entry.key,
                feed: entry.feed,
                raw: entry.raw,
                feed_order: order as i64,
                listed: true,
                last_listed: now,
                read: false,
            })
            .collect();
        Ok(to_notices(stored, now)
            .into_iter()
            .filter(|notice| notice.current)
            .collect())
    }

    fn text(text: &str) -> Inline {
        Inline {
            text: text.into(),
            bold: false,
            link: None,
        }
    }

    fn bold(text: &str) -> Inline {
        Inline {
            bold: true,
            ..super::tests::text(text)
        }
    }

    fn plain(body: &[Vec<Inline>]) -> String {
        body.iter()
            .map(|p| p.iter().map(|i| i.text.as_str()).collect::<String>())
            .collect::<Vec<_>>()
            .join("\n")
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
        assert_eq!(first.period.key(), "From 07.12.2026");
        assert!(plain(&first.body).contains("linnast väljuval suunal"));

        let second = &notices[1];
        assert_eq!(
            second.title,
            "Kaarli puiesteel asuv peatus Vabaduse väljak on suletud"
        );
        assert_eq!(
            second.body,
            [
                vec![text("Ehitustööde tõttu suletakse peatus")],
                vec![
                    bold("Bussiliinid nr 23, 35, 40 ja 67 "),
                    Inline {
                        text: "vaata skeemi".into(),
                        bold: true,
                        link: Some("https://opinfo.tallinn.ee/transpordifail/1432773.png".into()),
                    },
                ],
                vec![text("Vabandame!")],
            ]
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
        assert_eq!(from_route_code(305), RouteType::Tram("T5".into()));
        assert_eq!(from_route_code(481), RouteType::Trol("81".into()));
    }

    #[test]
    fn names_trams_like_the_live_departures() {
        assert_eq!(with_mode("Tramm", "5".into()), RouteType::Tram("T5".into()));
        assert_eq!(
            with_mode("Tramm", "T5".into()),
            RouteType::Tram("T5".into())
        );
    }

    #[test]
    fn the_stored_key_stays_the_same() {
        let key = |start: Option<&str>, end: Option<&str>| {
            Period {
                start: start.map(Into::into),
                end: end.map(Into::into),
            }
            .key()
        };
        assert_eq!(key(Some("1.1"), Some("2.1")), "1.1 – 2.1");
        assert_eq!(key(Some("1.1"), None), "From 1.1");
        assert_eq!(key(None, Some("2.1")), "Until 2.1");
        assert_eq!(key(None, None), "");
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
                routes: vec![RouteType::Tram("T5".into()), RouteType::Tram("T6".into())],
                period: Period {
                    start: Some("07.12.2026 14:10".into()),
                    end: Some("07.12.2026 16:00".into()),
                },
                body: vec![vec![text("Avarii tõttu")]],
                current: true,
                read: false,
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
    fn keeps_links_and_spacing_inside_the_text() {
        assert_eq!(
            html_to_paragraphs(
                "<p>Vaata <a href=\"https://x.ee/a\">skeemi</a>, siis <a href='/local'>siia</a>.<br>Uus <a href=\"https://x.ee/b\"></a></p>"
            ),
            [
                vec![
                    text("Vaata "),
                    Inline {
                        link: Some("https://x.ee/a".into()),
                        ..text("skeemi")
                    },
                    text(", siis siia."),
                ],
                vec![
                    text("Uus "),
                    Inline {
                        link: Some("https://x.ee/b".into()),
                        ..text("https://x.ee/b")
                    },
                ],
            ]
        );
    }

    #[test]
    fn drops_empty_paragraphs() {
        assert_eq!(
            html_to_paragraphs("<p>&nbsp;</p>\r\n<p> a  <strong> b </strong> c </p>"),
            [vec![text("a "), bold("b "), text("c")]]
        );
    }

    #[test]
    fn decodes_entities() {
        assert_eq!(
            decode_entities("&Uuml;histransport &amp; &#245;&#x161;&nbsp;x &bogus;"),
            "Ühistransport & õš x &bogus;"
        );
    }
}
