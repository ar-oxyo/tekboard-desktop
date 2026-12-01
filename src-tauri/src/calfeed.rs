//! Calendar subscription feeds (iCalendar, RFC 5545): the agenda read from its subscription
//! link, on its own schedule, without the MY Epitech sync and without a token in memory.
//!
//! One feed per account (`student`, and `aer` for the AER account). The link is a credential
//! (whoever holds it reads the calendar): it lives in `secrets.json` (see `ai::secrets`), never
//! in the database, the settings, a backup, Artix's context, a log or an error. The window
//! only ever sees its host and a masked end (`hint`).
//!
//! Reading: one GET with `If-None-Match` / `If-Modified-Since` (a 304 changes nothing), a
//! timeout and a size limit, `https` only (`webcal://` is read as `https://`, `http://` is
//! refused). Parsing with `icalendar`, recurrences with `rrule` (RRULE, EXDATE, RDATE,
//! RECURRENCE-ID) inside a bounded window (`PAST_DAYS` back, `AHEAD_DAYS` ahead), time zones
//! with `chrono-tz` (TZID, Windows names from Outlook feeds, `Europe/Paris` assumed and said
//! so for floating times). Every occurrence is kept per (uid, recurrence_id) in
//! `cal_feed_events` so that what changed (new, moved, other room, cancelled or gone from the
//! future) is known. A network error or an unreadable feed keeps the last good data.

use crate::error::{AppError, Result};
use chrono::{DateTime, Duration, NaiveDate, NaiveDateTime, NaiveTime, SecondsFormat, TimeZone, Utc};
use rusqlite::{params, Connection, OptionalExtension};
use serde::Serialize;
use sha2::{Digest, Sha256};
use std::collections::{HashMap, HashSet};

pub const ACCOUNTS: &[&str] = &["student", "aer"];
/// Days kept before today and read ahead of it.
pub const PAST_DAYS: i64 = 7;
pub const AHEAD_DAYS: i64 = 90;
pub const MAX_BYTES: u64 = 5 * 1024 * 1024;
pub const TIMEOUT_SECS: u64 = 20;
const MAX_LINK: usize = 2048;
const MAX_EVENTS: usize = 20_000;
const MAX_INSTANCES: u16 = 2_000;
/// Occurrences kept from one feed in all (a student's year is a few thousand).
const MAX_OCCURRENCES: usize = 50_000;
/// Zone of times written without one (floating), and of zones nobody can name.
pub const DEFAULT_TZ: chrono_tz::Tz = chrono_tz::Europe::Paris;
pub const CANCELLED: &str = "CANCELLED";
/// Seen in the feed before, absent now while still ahead: shown as cancelled.
pub const REMOVED: &str = "REMOVED";

pub fn account(name: &str) -> Result<&'static str> {
    ACCOUNTS.iter().copied().find(|a| *a == name).ok_or_else(|| AppError::new("invalid_account", "Compte inconnu"))
}

/// Name of the link in `secrets.json`.
pub fn secret_key(account: &str) -> String {
    format!("calfeed.{account}")
}

// ───────────────────────────── the link ─────────────────────────────

fn after_scheme<'a>(text: &'a str, scheme: &str) -> Option<&'a str> {
    (text.len() >= scheme.len() && text[..scheme.len()].eq_ignore_ascii_case(scheme)).then(|| &text[scheme.len()..])
}

/// A pasted link, checked and written `https://…`. The message of a refusal never repeats it.
pub fn normalize_link(raw: &str) -> Result<String> {
    let text = raw.trim();
    let bad = || AppError::new("invalid_link", "Ce lien n'est pas une adresse d'agenda (attendu : https://… ou webcal://…).");
    if text.is_empty() || text.len() > MAX_LINK || text.chars().any(|c| c.is_whitespace() || c.is_control()) {
        return Err(bad());
    }
    if after_scheme(text, "http://").is_some() {
        return Err(AppError::new("insecure_link", "Lien en http:// refusé : l'agenda circulerait en clair. Utilise son adresse en https:// ou webcal://."));
    }
    let rest = after_scheme(text, "webcal://").or_else(|| after_scheme(text, "webcals://")).or_else(|| after_scheme(text, "https://")).ok_or_else(bad)?;
    let rest = rest.split('#').next().unwrap_or("");
    let host = rest.split(['/', '?']).next().unwrap_or("");
    // No user name or password inside the link, and a plain host name.
    if host.is_empty() || !host.chars().all(|c| c.is_ascii_alphanumeric() || matches!(c, '.' | '-' | ':' | '[' | ']')) {
        return Err(bad());
    }
    Ok(format!("https://{rest}"))
}

#[derive(Debug, Clone, Serialize, PartialEq)]
#[serde(rename_all = "camelCase")]
pub struct LinkHint {
    pub host: String,
    /// `••••a1b2`: enough to recognise the link, not to use it.
    pub tail: String,
}

pub fn hint(link: &str) -> LinkHint {
    let rest = link.strip_prefix("https://").unwrap_or(link);
    let host = rest.split(['/', '?', '#']).next().unwrap_or("").to_ascii_lowercase();
    let path = rest.split(['?', '#']).next().unwrap_or(rest);
    LinkHint { host, tail: crate::ai::secrets::hint(path) }
}

/// What must never be shown of a link: the link itself in its spellings, and its long parts
/// (the token in its path or query).
pub fn secret_pieces(link: &str) -> Vec<String> {
    let mut out = vec![link.to_string()];
    let rest = link.strip_prefix("https://").unwrap_or(link);
    out.push(rest.to_string());
    out.push(format!("webcal://{rest}"));
    let after_host = rest.split_once(['/', '?']).map(|(_, r)| r).unwrap_or("");
    for piece in after_host.split(['/', '?', '&', '=', '#', ';']) {
        if piece.len() >= 16 || (piece.len() >= 10 && piece.chars().any(|c| c.is_ascii_digit())) {
            out.push(piece.to_string());
        }
    }
    out.sort_by_key(|p| std::cmp::Reverse(p.len()));
    out.dedup();
    out
}

/// `text` without any piece of `link`.
pub fn scrub_link(text: &str, link: &str) -> String {
    let mut out = text.to_string();
    for p in secret_pieces(link) {
        out = out.replace(&p, "<lien masqué>");
    }
    out
}

// ───────────────────────────── reading ─────────────────────────────

#[derive(Debug, Clone, PartialEq)]
pub enum Fetched {
    /// 304: nothing changed since the last read.
    NotModified,
    Body { text: String, etag: Option<String>, last_modified: Option<String> },
}

/// Why a read failed, without the link (errors of the HTTP library may quote it).
#[derive(Debug, Clone, PartialEq)]
pub enum FetchError {
    Status(u16),
    Timeout,
    TooLarge,
    Unreachable,
    Tls,
    Redirect,
    Other,
}

impl FetchError {
    pub fn message(&self) -> String {
        match self {
            FetchError::Status(401 | 403) => "Le lien est refusé (HTTP 401/403) : il a peut-être été renouvelé. Récupère ou colle le nouveau lien.".into(),
            FetchError::Status(404 | 410) => "Le lien ne mène plus à un agenda (HTTP 404) : il a peut-être été renouvelé. Récupère ou colle le nouveau lien.".into(),
            FetchError::Status(c) => format!("Le serveur de l'agenda a répondu HTTP {c}."),
            FetchError::Timeout => format!("Pas de réponse du serveur de l'agenda en {TIMEOUT_SECS} s."),
            FetchError::TooLarge => format!("L'agenda dépasse {} Mo : il n'a pas été lu.", MAX_BYTES / 1024 / 1024),
            FetchError::Unreachable => "Serveur de l'agenda injoignable (réseau ou adresse).".into(),
            FetchError::Tls => "Connexion sécurisée impossible avec le serveur de l'agenda.".into(),
            FetchError::Redirect => "L'agenda redirige ailleurs ou vers une adresse non chiffrée : refusé.".into(),
            FetchError::Other => "Lecture de l'agenda impossible.".into(),
        }
    }
}

/// How the feed is read. Injected so that tests never touch the network.
pub trait Transport {
    fn get(&self, url: &str, etag: Option<&str>, last_modified: Option<&str>) -> std::result::Result<Fetched, FetchError>;
}

/// The real one: `ureq`, https only, a few redirects at most, a timeout and a size limit.
pub struct Http;

fn classify(e: &ureq::Error) -> FetchError {
    match e {
        ureq::Error::StatusCode(c) => FetchError::Status(*c),
        ureq::Error::Timeout(_) => FetchError::Timeout,
        ureq::Error::BodyExceedsLimit(_) => FetchError::TooLarge,
        ureq::Error::HostNotFound | ureq::Error::ConnectionFailed | ureq::Error::Io(_) => FetchError::Unreachable,
        ureq::Error::Tls(_) | ureq::Error::TlsRequired => FetchError::Tls,
        ureq::Error::TooManyRedirects | ureq::Error::RedirectFailed | ureq::Error::RequireHttpsOnly(_) => FetchError::Redirect,
        _ => FetchError::Other,
    }
}

impl Transport for Http {
    fn get(&self, url: &str, etag: Option<&str>, last_modified: Option<&str>) -> std::result::Result<Fetched, FetchError> {
        let agent: ureq::Agent = ureq::Agent::config_builder()
            .http_status_as_error(false)
            .https_only(true)
            .max_redirects(3)
            .timeout_global(Some(std::time::Duration::from_secs(TIMEOUT_SECS)))
            .user_agent("TekBoard (personal desktop client, read-only)")
            .build()
            .into();
        let mut req = agent.get(url).header("Accept", "text/calendar, */*;q=0.5");
        if let Some(e) = etag {
            req = req.header("If-None-Match", e);
        }
        if let Some(m) = last_modified {
            req = req.header("If-Modified-Since", m);
        }
        let mut resp = req.call().map_err(|e| classify(&e))?;
        let status = resp.status().as_u16();
        if status == 304 {
            return Ok(Fetched::NotModified);
        }
        if !(200..300).contains(&status) {
            return Err(FetchError::Status(status));
        }
        let header = |name: &str| resp.headers().get(name).and_then(|v| v.to_str().ok()).map(str::trim).filter(|v| !v.is_empty() && v.len() < 512).map(str::to_string);
        let (etag, last_modified) = (header("etag"), header("last-modified"));
        let text = resp.body_mut().with_config().limit(MAX_BYTES).read_to_string().map_err(|e| classify(&e))?;
        Ok(Fetched::Body { text, etag, last_modified })
    }
}

// ───────────────────────────── parsing ─────────────────────────────

/// One occurrence inside the window. Instants are RFC 3339 in UTC (`…Z`); an all-day item
/// has dates (`YYYY-MM-DD`), its end being the day after its last one, as in iCalendar.
#[derive(Debug, Clone, PartialEq)]
pub struct Occurrence {
    pub uid: String,
    /// Empty for a single event; for an instance of a series, its original start
    /// (`YYYYMMDDTHHMMSSZ`, or `YYYYMMDD` for all-day ones).
    pub recurrence_id: String,
    pub start: String,
    pub end: Option<String>,
    pub all_day: bool,
    pub title: String,
    pub location: Option<String>,
    /// `CONFIRMED`, `TENTATIVE` or `CANCELLED`.
    pub status: String,
    sequence: i64,
}

#[derive(Debug, Clone, Default, PartialEq)]
pub struct Parsed {
    pub events: Vec<Occurrence>,
    /// What was assumed or left out (unknown zone, unreadable rule…), in plain words.
    pub notes: Vec<String>,
}

pub fn window(now: DateTime<Utc>) -> (DateTime<Utc>, DateTime<Utc>) {
    (now - Duration::days(PAST_DAYS), now + Duration::days(AHEAD_DAYS))
}

/// Windows zone names (Outlook, Exchange) → IANA, from CLDR `windowsZones.xml` (territory 001).
const WINDOWS_ZONES: &[(&str, &str)] = &[
    ("Romance Standard Time", "Europe/Paris"),
    ("W. Europe Standard Time", "Europe/Berlin"),
    ("Central Europe Standard Time", "Europe/Budapest"),
    ("Central European Standard Time", "Europe/Warsaw"),
    ("GMT Standard Time", "Europe/London"),
    ("Greenwich Standard Time", "Atlantic/Reykjavik"),
    ("UTC", "Etc/UTC"),
    ("E. Europe Standard Time", "Europe/Chisinau"),
    ("FLE Standard Time", "Europe/Kiev"),
    ("GTB Standard Time", "Europe/Bucharest"),
    ("Russian Standard Time", "Europe/Moscow"),
    ("Kaliningrad Standard Time", "Europe/Kaliningrad"),
    ("Belarus Standard Time", "Europe/Minsk"),
    ("Turkey Standard Time", "Europe/Istanbul"),
    ("Morocco Standard Time", "Africa/Casablanca"),
    ("W. Central Africa Standard Time", "Africa/Lagos"),
    ("South Africa Standard Time", "Africa/Johannesburg"),
    ("Egypt Standard Time", "Africa/Cairo"),
    ("Israel Standard Time", "Asia/Jerusalem"),
    ("Arabian Standard Time", "Asia/Dubai"),
    ("Arab Standard Time", "Asia/Riyadh"),
    ("Iran Standard Time", "Asia/Tehran"),
    ("Pakistan Standard Time", "Asia/Karachi"),
    ("India Standard Time", "Asia/Calcutta"),
    ("Bangladesh Standard Time", "Asia/Dhaka"),
    ("SE Asia Standard Time", "Asia/Bangkok"),
    ("Singapore Standard Time", "Asia/Singapore"),
    ("China Standard Time", "Asia/Shanghai"),
    ("Taipei Standard Time", "Asia/Taipei"),
    ("Tokyo Standard Time", "Asia/Tokyo"),
    ("Korea Standard Time", "Asia/Seoul"),
    ("W. Australia Standard Time", "Australia/Perth"),
    ("AUS Eastern Standard Time", "Australia/Sydney"),
    ("New Zealand Standard Time", "Pacific/Auckland"),
    ("Mauritius Standard Time", "Indian/Mauritius"),
    ("Hawaiian Standard Time", "Pacific/Honolulu"),
    ("Alaskan Standard Time", "America/Anchorage"),
    ("Pacific Standard Time", "America/Los_Angeles"),
    ("Mountain Standard Time", "America/Denver"),
    ("Central Standard Time", "America/Chicago"),
    ("Eastern Standard Time", "America/New_York"),
    ("Atlantic Standard Time", "America/Halifax"),
    ("Canada Central Standard Time", "America/Regina"),
    ("SA Pacific Standard Time", "America/Bogota"),
    ("E. South America Standard Time", "America/Sao_Paulo"),
    ("Argentina Standard Time", "America/Buenos_Aires"),
];

/// A zone name as feeds write it: IANA (`Europe/Paris`, `/mozilla.org/…/Europe/Paris`),
/// Windows (`Romance Standard Time`) or a label (`(UTC+01:00) Brussels, Copenhagen, Madrid, Paris`).
pub fn zone(name: &str) -> Option<chrono_tz::Tz> {
    let name = name.trim().trim_matches('"').trim();
    if name.is_empty() {
        return None;
    }
    if let Ok(tz) = name.parse::<chrono_tz::Tz>() {
        return Some(tz);
    }
    if let Some((_, iana)) = WINDOWS_ZONES.iter().find(|(w, _)| w.eq_ignore_ascii_case(name)) {
        return iana.parse().ok();
    }
    // `/vendor/version/Area/City`: the last two parts.
    let parts: Vec<&str> = name.split('/').filter(|p| !p.is_empty()).collect();
    if parts.len() >= 2 {
        if let Ok(tz) = parts[parts.len() - 2..].join("/").parse::<chrono_tz::Tz>() {
            return Some(tz);
        }
    }
    // A label that names a city: the first one written wins.
    let mut best: Option<(usize, chrono_tz::Tz)> = None;
    for tz in chrono_tz::TZ_VARIANTS.iter() {
        let Some(city) = tz.name().rsplit('/').next().filter(|c| c.len() >= 4 && tz.name().contains('/')) else { continue };
        let city = city.replace('_', " ");
        if let Some(at) = name.find(city.as_str()) {
            if best.is_none_or(|(b, _)| at < b) {
                best = Some((at, *tz));
            }
        }
    }
    best.map(|(_, tz)| tz)
}

/// A date or date-time of the feed, with the zone its recurrences are computed in.
#[derive(Debug, Clone, Copy)]
struct Stamp {
    all_day: bool,
    local: NaiveDateTime,
    tz: rrule::Tz,
}

impl Stamp {
    fn instant(&self) -> Option<DateTime<Utc>> {
        self.tz.from_local_datetime(&self.local).earliest().map(|d| d.with_timezone(&Utc))
    }
    fn in_zone(&self) -> Option<DateTime<rrule::Tz>> {
        self.tz.from_local_datetime(&self.local).earliest()
    }
}

struct Zones {
    /// TZID of the feed's VTIMEZONE blocks → zone (`X-LIC-LOCATION` when the TZID says nothing).
    declared: HashMap<String, chrono_tz::Tz>,
    /// For floating times: the calendar's `X-WR-TIMEZONE`, else `DEFAULT_TZ`.
    floating: chrono_tz::Tz,
    unknown: HashSet<String>,
    floating_used: bool,
}

impl Zones {
    fn resolve(&mut self, tzid: &str) -> chrono_tz::Tz {
        let key = tzid.trim().trim_matches('"').to_string();
        if let Some(tz) = self.declared.get(&key).copied().or_else(|| zone(&key)) {
            return tz;
        }
        self.unknown.insert(key);
        DEFAULT_TZ
    }
}

fn param<'a>(p: &'a icalendar::parser::Property<'_>, key: &str) -> Option<&'a str> {
    p.params.iter().find(|x| x.key.as_str().eq_ignore_ascii_case(key)).and_then(|x| x.val.as_ref()).map(|v| v.as_str())
}

fn stamp_value(value: &str, tzid: Option<&str>, date_only: bool, zones: &mut Zones) -> Option<Stamp> {
    let v = value.trim();
    if date_only || v.len() == 8 {
        let d = NaiveDate::parse_from_str(v.get(..8)?, "%Y%m%d").ok()?;
        return Some(Stamp { all_day: true, local: d.and_time(NaiveTime::MIN), tz: rrule::Tz::UTC });
    }
    let (body, utc) = match v.strip_suffix(['Z', 'z']) {
        Some(b) => (b, true),
        None => (v, false),
    };
    let local = NaiveDateTime::parse_from_str(body, "%Y%m%dT%H%M%S").ok()?;
    let tz = if utc {
        rrule::Tz::UTC
    } else if let Some(id) = tzid {
        rrule::Tz::Tz(zones.resolve(id))
    } else {
        zones.floating_used = true;
        rrule::Tz::Tz(zones.floating)
    };
    Some(Stamp { all_day: false, local, tz })
}

fn stamp(p: &icalendar::parser::Property<'_>, zones: &mut Zones) -> Option<Stamp> {
    let date_only = param(p, "VALUE").is_some_and(|v| v.eq_ignore_ascii_case("DATE"));
    stamp_value(p.val.as_str(), param(p, "TZID"), date_only, zones)
}

/// Every value of the repeated, comma-separated EXDATE / RDATE lines (a PERIOD keeps its start).
fn stamps(props: &[&icalendar::parser::Property<'_>], zones: &mut Zones) -> Vec<Stamp> {
    let mut out = Vec::new();
    for p in props {
        let date_only = param(p, "VALUE").is_some_and(|v| v.eq_ignore_ascii_case("DATE"));
        let tzid = param(p, "TZID").map(str::to_string);
        for v in p.val.as_str().split(',') {
            let v = v.split('/').next().unwrap_or(v);
            if let Some(s) = stamp_value(v, tzid.as_deref(), date_only, zones) {
                out.push(s);
            }
        }
    }
    out
}

/// `P1D`, `PT1H30M`, `P2W`: an iCalendar DURATION.
fn duration(text: &str) -> Option<Duration> {
    let t = text.trim();
    let (neg, t) = match t.strip_prefix('-') {
        Some(r) => (true, r),
        None => (false, t.strip_prefix('+').unwrap_or(t)),
    };
    let t = t.strip_prefix('P')?;
    let (mut total, mut num, mut in_time) = (0i64, String::new(), false);
    for c in t.chars() {
        match c {
            '0'..='9' => num.push(c),
            'T' => in_time = true,
            'W' | 'D' | 'H' | 'M' | 'S' => {
                let n: i64 = num.parse().ok()?;
                num.clear();
                total += n * match (c, in_time) {
                    ('W', _) => 7 * 86_400,
                    ('D', _) => 86_400,
                    ('H', true) => 3_600,
                    ('M', true) => 60,
                    ('S', true) => 1,
                    _ => return None,
                };
            }
            _ => return None,
        }
    }
    num.is_empty().then(|| Duration::seconds(if neg { -total } else { total }))
}

fn rid_of(s: &Stamp) -> Option<String> {
    if s.all_day {
        return Some(s.local.format("%Y%m%d").to_string());
    }
    Some(s.instant()?.format("%Y%m%dT%H%M%SZ").to_string())
}

fn rid_of_instant(at: DateTime<Utc>, all_day: bool) -> String {
    if all_day {
        at.format("%Y%m%d").to_string()
    } else {
        at.format("%Y%m%dT%H%M%SZ").to_string()
    }
}

/// The `UNTIL` of a rule in the form `rrule` accepts with this start: UTC, as RFC 5545 asks.
fn fixed_rule(rule: &str, start: &Stamp, zones: &mut Zones) -> String {
    rule.split(';')
        .map(|part| {
            let Some(value) = part.strip_prefix("UNTIL=").or_else(|| part.strip_prefix("until=")) else { return part.to_string() };
            if value.ends_with(['Z', 'z']) {
                return format!("UNTIL={}", value.to_ascii_uppercase());
            }
            let until = if value.len() == 8 {
                NaiveDate::parse_from_str(value, "%Y%m%d").ok().and_then(|d| {
                    let local = if start.all_day { d.and_time(NaiveTime::MIN) } else { d.and_hms_opt(23, 59, 59)? };
                    Stamp { all_day: false, local, tz: start.tz }.instant()
                })
            } else {
                stamp_value(value, None, false, zones).and_then(|s| Stamp { tz: start.tz, ..s }.instant())
            };
            match until {
                Some(u) => format!("UNTIL={}", u.format("%Y%m%dT%H%M%SZ")),
                None => part.to_string(),
            }
        })
        .collect::<Vec<_>>()
        .join(";")
}

fn iso(at: DateTime<Utc>) -> String {
    at.to_rfc3339_opts(SecondsFormat::Secs, true)
}

struct Raw {
    uid: String,
    start: Stamp,
    length: Duration,
    title: String,
    location: Option<String>,
    status: String,
    sequence: i64,
    rule: Option<String>,
    rdates: Vec<Stamp>,
    exdates: Vec<Stamp>,
    recurrence_id: Option<Stamp>,
}

impl Raw {
    fn occurrence(&self, start: DateTime<Utc>, recurrence_id: String) -> Occurrence {
        let (start_s, end_s) = if self.start.all_day {
            let day = start.date_naive();
            let days = (self.length.num_days()).max(1);
            (day.format("%Y-%m-%d").to_string(), Some((day + Duration::days(days)).format("%Y-%m-%d").to_string()))
        } else {
            (iso(start), Some(iso(start + self.length)))
        };
        Occurrence { uid: self.uid.clone(), recurrence_id, start: start_s, end: end_s, all_day: self.start.all_day, title: self.title.clone(), location: self.location.clone(), status: self.status.clone(), sequence: self.sequence }
    }
}

fn text_of(c: &icalendar::parser::Component<'_>, name: &str) -> Option<String> {
    c.properties.iter().find(|p| p.name.as_str().eq_ignore_ascii_case(name)).map(|p| p.val.as_str().trim().to_string()).filter(|v| !v.is_empty())
}

fn raw_event(c: &icalendar::parser::Component<'_>, zones: &mut Zones) -> Option<Raw> {
    let prop = |n: &str| c.properties.iter().find(|p| p.name.as_str().eq_ignore_ascii_case(n));
    let all = |n: &str| c.properties.iter().filter(|p| p.name.as_str().eq_ignore_ascii_case(n)).collect::<Vec<_>>();
    let start = stamp(prop("DTSTART")?, zones)?;
    let begin = start.instant()?;
    let length = if let Some(end) = prop("DTEND").and_then(|p| stamp(p, zones)) {
        end.instant().map(|e| e - begin).filter(|d| *d >= Duration::zero()).unwrap_or_else(Duration::zero)
    } else if let Some(d) = prop("DURATION").and_then(|p| duration(p.val.as_str())) {
        d.max(Duration::zero())
    } else if start.all_day {
        Duration::days(1)
    } else {
        Duration::zero()
    };
    let title = text_of(c, "SUMMARY").unwrap_or_else(|| "Séance".into());
    // An event without UID still has a stable key: its start and title.
    let uid = text_of(c, "UID").unwrap_or_else(|| format!("nouid-{}", short_hash(&format!("{}|{title}", iso(begin)))));
    let status = text_of(c, "STATUS").map(|s| s.to_ascii_uppercase()).filter(|s| matches!(s.as_str(), "CONFIRMED" | "TENTATIVE" | "CANCELLED")).unwrap_or_else(|| "CONFIRMED".into());
    let rdates = stamps(&all("RDATE"), zones);
    let exdates = stamps(&all("EXDATE"), zones);
    let recurrence_id = prop("RECURRENCE-ID").and_then(|p| stamp(p, zones));
    Some(Raw { uid, start, length, title, location: text_of(c, "LOCATION"), status, sequence: text_of(c, "SEQUENCE").and_then(|s| s.parse().ok()).unwrap_or(0), rule: text_of(c, "RRULE"), rdates, exdates, recurrence_id })
}

/// Instances of a series (or the single event) whose start is inside the window.
fn expand(raw: &Raw, from: DateTime<Utc>, to: DateTime<Utc>, zones: &mut Zones, notes: &mut Vec<String>) -> Vec<(String, DateTime<Utc>)> {
    let inside = |at: &DateTime<Utc>| *at >= from && *at < to;
    let Some(first) = raw.start.instant() else { return vec![] };
    if raw.rule.is_none() && raw.rdates.is_empty() {
        return if inside(&first) { vec![(String::new(), first)] } else { vec![] };
    }
    let Some(dt_start) = raw.start.in_zone() else { return vec![] };
    let mut set = match &raw.rule {
        Some(rule) => match fixed_rule(rule, &raw.start, zones).parse::<rrule::RRule<rrule::Unvalidated>>().and_then(|r| r.build(dt_start)) {
            Ok(set) => set,
            Err(_) => {
                notes.push(format!("Règle de répétition illisible pour « {} » : seule sa première date est gardée.", raw.title));
                return if inside(&first) { vec![(String::new(), first)] } else { vec![] };
            }
        },
        // RDATE alone: DTSTART is the first instance, the RDATEs the others.
        None => rrule::RRuleSet::new(dt_start).rdate(dt_start),
    };
    for r in &raw.rdates {
        if let Some(at) = r.instant() {
            set = set.rdate(at.with_timezone(&raw.start.tz));
        }
    }
    for x in &raw.exdates {
        if let Some(at) = x.instant() {
            set = set.exdate(at.with_timezone(&raw.start.tz));
        }
    }
    let result = set.after((from - Duration::days(1)).with_timezone(&raw.start.tz)).before((to + Duration::days(1)).with_timezone(&raw.start.tz)).all(MAX_INSTANCES);
    if result.limited {
        notes.push(format!("« {} » se répète plus de {MAX_INSTANCES} fois dans la fenêtre : la suite est ignorée.", raw.title));
    }
    let mut seen = HashSet::new();
    result.dates.into_iter().map(|d| d.with_timezone(&Utc)).filter(inside).filter(|d| seen.insert(*d)).map(|d| (rid_of_instant(d, raw.start.all_day), d)).collect()
}

/// Reads a feed. `Err` when the text is not an iCalendar at all: the caller keeps the last
/// good data then. Events outside the window are left out.
pub fn parse(text: &str, now: DateTime<Utc>) -> Result<Parsed> {
    if !text.contains("BEGIN:VCALENDAR") {
        return Err(AppError::new("not_calendar", "Ce lien ne renvoie pas un agenda (iCalendar attendu). Les dernières séances lues sont gardées."));
    }
    let unfolded = icalendar::parser::unfold(text);
    let cal = icalendar::parser::read_calendar(&unfolded).map_err(|_| AppError::new("invalid_feed", "Agenda illisible : rien n'a changé, les dernières séances lues sont gardées."))?;
    let (from, to) = window(now);
    let x_wr = cal.properties.iter().find(|p| p.name.as_str().eq_ignore_ascii_case("X-WR-TIMEZONE")).and_then(|p| zone(p.val.as_str()));
    let mut zones = Zones { declared: HashMap::new(), floating: x_wr.unwrap_or(DEFAULT_TZ), unknown: HashSet::new(), floating_used: false };
    for c in cal.components.iter().filter(|c| c.name.as_str().eq_ignore_ascii_case("VTIMEZONE")) {
        let Some(id) = text_of(c, "TZID") else { continue };
        if let Some(tz) = zone(&id).or_else(|| text_of(c, "X-LIC-LOCATION").and_then(|l| zone(&l))) {
            zones.declared.insert(id.trim_matches('"').to_string(), tz);
        }
    }
    let mut notes = Vec::new();
    let mut raws: Vec<Raw> = Vec::new();
    for c in cal.components.iter().filter(|c| c.name.as_str().eq_ignore_ascii_case("VEVENT")).take(MAX_EVENTS) {
        if let Some(r) = raw_event(c, &mut zones) {
            raws.push(r);
        }
    }
    // Masters first (series and single events), then the instances they override.
    let mut by_key: HashMap<(String, String), Occurrence> = HashMap::new();
    let (masters, mut overrides): (Vec<&Raw>, Vec<&Raw>) = raws.iter().partition(|r| r.recurrence_id.is_none());
    for r in masters {
        if by_key.len() >= MAX_OCCURRENCES {
            notes.push(format!("L'agenda compte plus de {MAX_OCCURRENCES} séances dans la fenêtre : la suite est ignorée."));
            break;
        }
        for (rid, at) in expand(r, from, to, &mut zones, &mut notes) {
            let o = r.occurrence(at, rid);
            let key = (o.uid.clone(), o.recurrence_id.clone());
            // The same event twice: the most recent revision (SEQUENCE) wins, the later one on a tie.
            if by_key.get(&key).is_none_or(|old| o.sequence >= old.sequence) {
                by_key.insert(key, o);
            }
        }
    }
    // An override always replaces the instance it names; of two overrides, the latest revision wins.
    overrides.sort_by_key(|r| r.sequence);
    for r in overrides {
        let Some(rid) = r.recurrence_id.as_ref().and_then(rid_of) else { continue };
        let key = (r.uid.clone(), rid.clone());
        // An instance moved out of the window leaves it; one moved into it enters.
        let Some(at) = r.start.instant() else { continue };
        if at >= from && at < to {
            by_key.insert(key, r.occurrence(at, rid));
        } else {
            by_key.remove(&key);
        }
    }
    let mut events: Vec<Occurrence> = by_key.into_values().collect();
    // The same session published twice under two UIDs: shown once, under the UID that names a
    // MY Epitech session when one does.
    events.sort_by(|a, b| (&a.start, event_id_of(&a.uid).is_none(), &a.uid, &a.recurrence_id).cmp(&(&b.start, event_id_of(&b.uid).is_none(), &b.uid, &b.recurrence_id)));
    let mut seen = HashSet::new();
    events.retain(|e| seen.insert((e.title.to_lowercase(), e.start.clone(), e.end.clone(), e.location.clone())));
    if !zones.unknown.is_empty() {
        let mut names: Vec<_> = zones.unknown.iter().cloned().collect();
        names.sort();
        notes.push(format!("Fuseau inconnu ({}) : Europe/Paris supposé.", names.join(", ")));
    }
    if zones.floating_used && x_wr.is_none() {
        notes.push("Heures sans fuseau dans l'agenda : Europe/Paris supposé.".into());
    }
    Ok(Parsed { events, notes })
}

// ───────────────────────────── storage and changes ─────────────────────────────

#[derive(Debug, Clone, Default, Serialize, PartialEq)]
#[serde(rename_all = "camelCase")]
pub struct FeedState {
    pub account: String,
    #[serde(skip)]
    pub etag: Option<String>,
    #[serde(skip)]
    pub last_modified: Option<String>,
    /// Last attempt, successful or not.
    pub fetched_at: Option<i64>,
    /// Last attempt that read the feed (or learnt it had not changed).
    pub ok_at: Option<i64>,
    pub error: Option<String>,
    /// Failed attempts in a row, for the waiting time before the next one.
    pub failures: i64,
}

pub fn state(conn: &Connection, account: &str) -> Result<Option<FeedState>> {
    Ok(conn
        .query_row("SELECT account, etag, last_modified, fetched_at, ok_at, error, failures FROM cal_feed_state WHERE account = ?1", [account], |r| {
            Ok(FeedState { account: r.get(0)?, etag: r.get(1)?, last_modified: r.get(2)?, fetched_at: r.get(3)?, ok_at: r.get(4)?, error: r.get(5)?, failures: r.get(6)? })
        })
        .optional()?)
}

#[derive(Debug, Clone, Default, Serialize, PartialEq)]
#[serde(rename_all = "camelCase")]
pub struct Changes {
    pub added: usize,
    pub moved: usize,
    pub room: usize,
    pub cancelled: usize,
}

impl Changes {
    pub fn total(&self) -> usize {
        self.added + self.moved + self.room + self.cancelled
    }
}

fn short_hash(text: &str) -> String {
    Sha256::digest(text.as_bytes()).iter().take(8).map(|b| format!("{b:02x}")).collect()
}

fn hash(o: &Occurrence) -> String {
    short_hash(&format!("{}|{}|{}|{}|{}|{}", o.start, o.end.as_deref().unwrap_or(""), o.all_day, o.title, o.location.as_deref().unwrap_or(""), o.status))
}

/// Whether an item starts now or later (a change in the past is not worth a notice).
fn ahead(start: &str, now: DateTime<Utc>) -> bool {
    match DateTime::parse_from_rfc3339(start) {
        Ok(d) => d.with_timezone(&Utc) >= now,
        Err(_) => NaiveDate::parse_from_str(start, "%Y-%m-%d").is_ok_and(|d| d >= now.date_naive()),
    }
}

/// A stored start as a Unix instant (an all-day date at midnight UTC).
fn start_ts(start: &str) -> Option<i64> {
    DateTime::parse_from_rfc3339(start).map(|d| d.timestamp()).ok().or_else(|| NaiveDate::parse_from_str(start, "%Y-%m-%d").ok().and_then(|d| d.and_hms_opt(0, 0, 0)).map(|d| d.and_utc().timestamp()))
}

struct Row {
    start: String,
    end: Option<String>,
    all_day: bool,
    location: Option<String>,
    status: String,
    hash: String,
}

/// Saves a good read of the feed and says what changed for the occurrences ahead. The first
/// read of an account is not a change. Occurrences ahead that left the feed are kept as
/// `REMOVED` (shown cancelled); past ones and those before the window are forgotten.
pub fn apply(conn: &Connection, account: &str, events: &[Occurrence], now: DateTime<Utc>) -> Result<Changes> {
    let first = state(conn, account)?.and_then(|s| s.ok_at).is_none();
    let mut existing: HashMap<(String, String), Row> = HashMap::new();
    {
        let mut st = conn.prepare("SELECT uid, recurrence_id, start_at, end_at, all_day, location, status, hash FROM cal_feed_events WHERE account = ?1")?;
        let rows = st.query_map([account], |r| Ok(((r.get::<_, String>(0)?, r.get::<_, String>(1)?), Row { start: r.get(2)?, end: r.get(3)?, all_day: r.get::<_, i64>(4)? != 0, location: r.get(5)?, status: r.get(6)?, hash: r.get(7)? })))?;
        for row in rows {
            let (k, v) = row?;
            existing.insert(k, v);
        }
    }
    let t = now.timestamp();
    // The window moves forward with time: the next instance of a known series, or anything at
    // its far edge, only entered the window; it is not a new session.
    let mut series_end: HashMap<&str, i64> = HashMap::new();
    for ((uid, rid), row) in &existing {
        if let (false, Some(at)) = (rid.is_empty(), start_ts(&row.start)) {
            let end = series_end.entry(uid.as_str()).or_insert(at);
            *end = (*end).max(at);
        }
    }
    let edge = (now + Duration::days(AHEAD_DAYS - 1)).timestamp();
    let slid_in = |o: &Occurrence| {
        let at = start_ts(&o.start);
        at.is_some_and(|a| a >= edge) || (!o.recurrence_id.is_empty() && at.zip(series_end.get(o.uid.as_str())).is_some_and(|(a, end)| a > *end))
    };
    let mut changes = Changes::default();
    let tx = conn.unchecked_transaction()?;
    let mut present = HashSet::new();
    for o in events {
        let key = (o.uid.clone(), o.recurrence_id.clone());
        present.insert(key.clone());
        let h = hash(o);
        match existing.get(&key) {
            None => {
                let change = (!first && !slid_in(o)).then_some("new");
                if change.is_some() && o.status != CANCELLED && ahead(&o.start, now) {
                    changes.added += 1;
                }
                tx.execute(
                    "INSERT INTO cal_feed_events (account, uid, recurrence_id, start_at, end_at, all_day, title, location, status, hash, first_seen, changed_at, change) VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8, ?9, ?10, ?11, ?12, ?13)",
                    params![account, o.uid, o.recurrence_id, o.start, o.end, o.all_day as i64, o.title, o.location, o.status, h, t, change.map(|_| t), change],
                )?;
            }
            Some(old) if old.hash == h => {}
            Some(old) => {
                let was_off = old.status == CANCELLED || old.status == REMOVED;
                let change = if o.status == CANCELLED && old.status != CANCELLED {
                    Some("cancelled")
                } else if was_off && o.status != CANCELLED {
                    Some("new")
                } else if old.start != o.start || old.end != o.end || old.all_day != o.all_day {
                    Some("moved")
                } else if old.location != o.location {
                    Some("room")
                } else {
                    None
                };
                if ahead(&o.start, now) || ahead(&old.start, now) {
                    match change {
                        Some("cancelled") if old.status != REMOVED => changes.cancelled += 1,
                        Some("new") => changes.added += 1,
                        Some("moved") => changes.moved += 1,
                        Some("room") => changes.room += 1,
                        _ => {}
                    }
                }
                tx.execute(
                    "UPDATE cal_feed_events SET start_at = ?4, end_at = ?5, all_day = ?6, title = ?7, location = ?8, status = ?9, hash = ?10, changed_at = COALESCE(?11, changed_at), change = COALESCE(?12, change) WHERE account = ?1 AND uid = ?2 AND recurrence_id = ?3",
                    params![account, o.uid, o.recurrence_id, o.start, o.end, o.all_day as i64, o.title, o.location, o.status, h, change.map(|_| t), change],
                )?;
            }
        }
    }
    for (key, old) in &existing {
        if present.contains(key) {
            continue;
        }
        if ahead(&old.start, now) {
            if old.status != REMOVED {
                if old.status != CANCELLED {
                    changes.cancelled += 1;
                }
                tx.execute("UPDATE cal_feed_events SET status = ?4, changed_at = ?5, change = 'cancelled' WHERE account = ?1 AND uid = ?2 AND recurrence_id = ?3", params![account, key.0, key.1, REMOVED, t])?;
            }
        } else {
            tx.execute("DELETE FROM cal_feed_events WHERE account = ?1 AND uid = ?2 AND recurrence_id = ?3", params![account, key.0, key.1])?;
        }
    }
    tx.commit()?;
    Ok(changes)
}

fn upsert_state(conn: &Connection, account: &str) -> Result<()> {
    conn.execute("INSERT INTO cal_feed_state (account) VALUES (?1) ON CONFLICT(account) DO NOTHING", [account])?;
    Ok(())
}

pub fn record_ok(conn: &Connection, account: &str, etag: Option<&str>, last_modified: Option<&str>, now: i64) -> Result<()> {
    upsert_state(conn, account)?;
    conn.execute("UPDATE cal_feed_state SET etag = ?2, last_modified = ?3, fetched_at = ?4, ok_at = ?4, error = NULL, failures = 0 WHERE account = ?1", params![account, etag, last_modified, now])?;
    Ok(())
}

pub fn record_not_modified(conn: &Connection, account: &str, now: i64) -> Result<()> {
    upsert_state(conn, account)?;
    conn.execute("UPDATE cal_feed_state SET fetched_at = ?2, ok_at = ?2, error = NULL, failures = 0 WHERE account = ?1", params![account, now])?;
    Ok(())
}

/// A failed attempt: the last good data and the validators stay.
pub fn record_error(conn: &Connection, account: &str, message: &str, now: i64) -> Result<()> {
    upsert_state(conn, account)?;
    conn.execute("UPDATE cal_feed_state SET fetched_at = ?2, error = ?3, failures = failures + 1 WHERE account = ?1", params![account, now, message])?;
    Ok(())
}

/// Forgets an account's feed: state and occurrences (its link is removed by the caller).
pub fn forget(conn: &Connection, account: &str) -> Result<()> {
    conn.execute("DELETE FROM cal_feed_state WHERE account = ?1", [account])?;
    conn.execute("DELETE FROM cal_feed_events WHERE account = ?1", [account])?;
    Ok(())
}

/// Occurrences ahead that are not gone from the feed.
pub fn count_ahead(conn: &Connection, account: &str, now: DateTime<Utc>) -> Result<usize> {
    Ok(events(conn, account)?.iter().filter(|e| e.status != REMOVED && e.status != CANCELLED && ahead(&e.start, now)).count())
}

#[derive(Debug, Clone, PartialEq)]
pub struct FeedEvent {
    pub uid: String,
    pub start: String,
    pub end: Option<String>,
    pub all_day: bool,
    pub title: String,
    pub location: Option<String>,
    pub status: String,
    /// Last change seen (`new`, `moved`, `room`, `cancelled`) and when.
    pub change: Option<String>,
    pub changed_at: Option<i64>,
}

impl FeedEvent {
    pub fn cancelled(&self) -> bool {
        self.status == CANCELLED || self.status == REMOVED
    }
    pub fn event_id(&self) -> Option<i64> {
        event_id_of(&self.uid)
    }
}

/// MY Epitech session id when a UID carries one (`12345`, `event-12345@…`), not a date or a hash.
pub fn event_id_of(uid: &str) -> Option<i64> {
    let local = uid.split('@').next().unwrap_or("");
    let digits: String = local.chars().rev().take_while(|c| c.is_ascii_digit()).collect::<Vec<_>>().into_iter().rev().collect();
    let prefix = &local[..local.len() - digits.len()];
    let ok = !digits.is_empty() && digits.len() <= 12 && (prefix.is_empty() || (prefix.ends_with(['-', '_', ':', '/', '.']) && prefix.chars().all(|c| c.is_ascii_alphabetic() || matches!(c, '-' | '_' | ':' | '/' | '.'))));
    ok.then(|| digits.parse().ok()).flatten()
}

pub fn events(conn: &Connection, account: &str) -> Result<Vec<FeedEvent>> {
    let mut st = conn.prepare("SELECT uid, start_at, end_at, all_day, title, location, status, change, changed_at FROM cal_feed_events WHERE account = ?1 ORDER BY start_at")?;
    let rows = st.query_map([account], |r| Ok(FeedEvent { uid: r.get(0)?, start: r.get(1)?, end: r.get(2)?, all_day: r.get::<_, i64>(3)? != 0, title: r.get(4)?, location: r.get(5)?, status: r.get(6)?, change: r.get(7)?, changed_at: r.get(8)? }))?;
    Ok(rows.collect::<std::result::Result<_, _>>()?)
}

// ───────────────────────────── one refresh ─────────────────────────────

/// What a read brought, before it is saved: done without the database lock.
#[derive(Debug, Clone, PartialEq)]
pub enum Download {
    NotModified,
    Fresh { parsed: Parsed, etag: Option<String>, last_modified: Option<String> },
    /// Already free of any piece of the link.
    Failed(String),
}

pub fn download(link: &str, previous: Option<&FeedState>, transport: &dyn Transport, now: DateTime<Utc>) -> Download {
    let etag = previous.and_then(|s| s.etag.as_deref());
    let last_modified = previous.and_then(|s| s.last_modified.as_deref());
    match transport.get(link, etag, last_modified) {
        Ok(Fetched::NotModified) => Download::NotModified,
        Ok(Fetched::Body { text, etag, last_modified }) => match parse(&text, now) {
            Ok(parsed) => Download::Fresh { parsed, etag, last_modified },
            Err(e) => Download::Failed(scrub_link(&e.to_string(), link)),
        },
        Err(e) => Download::Failed(scrub_link(&e.message(), link)),
    }
}

#[derive(Debug, Clone, PartialEq)]
pub enum Outcome {
    NotModified,
    Updated { changes: Changes, notes: Vec<String> },
    Failed(String),
}

/// Saves what `download` brought. A failure, or an empty feed where there were sessions
/// ahead, keeps the last good data.
pub fn commit(conn: &Connection, account: &str, d: Download, now: DateTime<Utc>) -> Result<Outcome> {
    let t = now.timestamp();
    match d {
        Download::NotModified => {
            record_not_modified(conn, account, t)?;
            Ok(Outcome::NotModified)
        }
        Download::Failed(msg) => {
            record_error(conn, account, &msg, t)?;
            Ok(Outcome::Failed(msg))
        }
        Download::Fresh { parsed, etag, last_modified } => {
            if parsed.events.is_empty() && count_ahead(conn, account, now)? > 0 {
                let msg = "L'agenda est arrivé vide alors qu'il listait des séances : rien n'a été retiré. Réessaie plus tard.".to_string();
                record_error(conn, account, &msg, t)?;
                return Ok(Outcome::Failed(msg));
            }
            let changes = apply(conn, account, &parsed.events, now)?;
            record_ok(conn, account, etag.as_deref(), last_modified.as_deref(), t)?;
            Ok(Outcome::Updated { changes, notes: parsed.notes })
        }
    }
}

/// Seconds to wait after `failures` failed attempts in a row: 5 min, doubling, 6 h at most.
pub fn retry_after(failures: i64) -> i64 {
    if failures <= 0 {
        return 0;
    }
    (300i64 << (failures - 1).min(10)).min(6 * 3600)
}

/// Whether the background reader should read this feed now: its interval is over (or the
/// waiting time after failures, which is shorter at first and grows), or it was never read.
pub fn due(interval_minutes: u32, state: Option<&FeedState>, now: i64) -> bool {
    if interval_minutes == 0 {
        return false;
    }
    let Some(s) = state else { return true };
    let Some(last) = s.fetched_at else { return true };
    let wait = if s.failures > 0 { retry_after(s.failures) } else { interval_minutes as i64 * 60 };
    now - last >= wait
}

#[cfg(test)]
pub mod tests {
    use super::*;
    use crate::db;

    /// Made up for the tests: no real link, token or session.
    pub const LINK: &str = "https://calendar.example.test/api/events/calendar/FAKE0token0for0tests0only42?registered=me";

    fn at(s: &str) -> DateTime<Utc> {
        DateTime::parse_from_rfc3339(s).unwrap().with_timezone(&Utc)
    }

    pub const NOW: &str = "2026-11-27T07:00:00Z";

    /// A made-up feed: a weekly series with an exception and an excluded week, a cancelled
    /// event, a Windows zone (Outlook), a duplicate, an all-day event, a floating time.
    pub fn fixture() -> String {
        [
            "BEGIN:VCALENDAR",
            "VERSION:2.0",
            "PRODID:-//TekBoard tests//EN",
            "BEGIN:VTIMEZONE",
            "TZID:Romance Standard Time",
            "BEGIN:STANDARD",
            "DTSTART:16010101T030000",
            "TZOFFSETFROM:+0200",
            "TZOFFSETTO:+0100",
            "END:STANDARD",
            "END:VTIMEZONE",
            // Weekly kick-off at 9:00 Paris, five times, the 3rd excluded, the 4th moved.
            "BEGIN:VEVENT",
            "UID:event-1001@calendar.example.test",
            "DTSTART;TZID=Europe/Paris:20261123T090000",
            "DTEND;TZID=Europe/Paris:20261123T110000",
            "RRULE:FREQ=WEEKLY;COUNT=5",
            "EXDATE;TZID=Europe/Paris:20261207T090000",
            "SUMMARY:Kick-off C Pool",
            "LOCATION:Amphi 1",
            "END:VEVENT",
            "BEGIN:VEVENT",
            "UID:event-1001@calendar.example.test",
            "RECURRENCE-ID;TZID=Europe/Paris:20261214T090000",
            "DTSTART;TZID=Europe/Paris:20261214T140000",
            "DTEND;TZID=Europe/Paris:20261214T160000",
            "SUMMARY:Kick-off C Pool",
            "LOCATION:Salle 204",
            "SEQUENCE:2",
            "END:VEVENT",
            // Cancelled.
            "BEGIN:VEVENT",
            "UID:event-1002@calendar.example.test",
            "DTSTART:20261201T130000Z",
            "DTEND:20261201T150000Z",
            "SUMMARY:Review\\, Unix",
            "STATUS:CANCELLED",
            "END:VEVENT",
            // Outlook: a Windows zone name.
            "BEGIN:VEVENT",
            "UID:outlook-abc",
            "DTSTART;TZID=Romance Standard Time:20261202T100000",
            "DTEND;TZID=Romance Standard Time:20261202T120000",
            "SUMMARY:Follow-up",
            "LOCATION:Salle 12",
            "END:VEVENT",
            // The same session published twice, with an older revision of it.
            "BEGIN:VEVENT",
            "UID:event-1003@calendar.example.test",
            "DTSTART:20261203T080000Z",
            "DTEND:20261203T090000Z",
            "SUMMARY:Stand-up",
            "SEQUENCE:1",
            "END:VEVENT",
            "BEGIN:VEVENT",
            "UID:event-1003@calendar.example.test",
            "DTSTART:20261203T070000Z",
            "DTEND:20261203T080000Z",
            "SUMMARY:Stand-up (old)",
            "SEQUENCE:0",
            "END:VEVENT",
            "BEGIN:VEVENT",
            "UID:dup-7f3a",
            "DTSTART:20261203T080000Z",
            "DTEND:20261203T090000Z",
            "SUMMARY:Stand-up",
            "END:VEVENT",
            // All day, two days.
            "BEGIN:VEVENT",
            "UID:holiday-1",
            "DTSTART;VALUE=DATE:20261208",
            "DTEND;VALUE=DATE:20261210",
            "SUMMARY:Hackathon",
            "END:VEVENT",
            // Floating time, and an event long gone (outside the window).
            "BEGIN:VEVENT",
            "UID:floating-1",
            "DTSTART:20261204T100000",
            "DURATION:PT1H30M",
            "SUMMARY:Atelier",
            "END:VEVENT",
            "BEGIN:VEVENT",
            "UID:old-1",
            "DTSTART:20250101T100000Z",
            "SUMMARY:Old",
            "END:VEVENT",
            "END:VCALENDAR",
            "",
        ]
        .join("\r\n")
    }

    fn by<'a>(p: &'a Parsed, uid: &str) -> Vec<&'a Occurrence> {
        p.events.iter().filter(|e| e.uid == uid).collect()
    }

    #[test]
    fn a_feed_is_expanded_with_its_exceptions_zones_and_all_day_events() {
        let p = parse(&fixture(), at(NOW)).unwrap();
        let series = by(&p, "event-1001@calendar.example.test");
        let starts: Vec<&str> = series.iter().map(|e| e.start.as_str()).collect();
        // 23/11 is inside the window (7 days back), 7/12 excluded, 14/12 moved to 14:00 Paris (13:00 UTC).
        assert_eq!(starts, vec!["2026-11-23T08:00:00Z", "2026-11-30T08:00:00Z", "2026-12-14T13:00:00Z", "2026-12-21T08:00:00Z"]);
        let moved = series.iter().find(|e| e.recurrence_id == "20261214T080000Z").unwrap();
        assert_eq!((moved.location.as_deref(), moved.end.as_deref()), (Some("Salle 204"), Some("2026-12-14T15:00:00Z")));
        assert_eq!(series[0].end.as_deref(), Some("2026-11-23T10:00:00Z"));
        let cancelled = by(&p, "event-1002@calendar.example.test");
        assert_eq!((cancelled[0].status.as_str(), cancelled[0].title.as_str()), (CANCELLED, "Review, Unix"));
        // Romance Standard Time = Paris: 10:00 in winter is 09:00 UTC.
        assert_eq!(by(&p, "outlook-abc")[0].start, "2026-12-02T09:00:00Z");
        let standup = by(&p, "event-1003@calendar.example.test");
        assert_eq!((standup.len(), standup[0].title.as_str()), (1, "Stand-up"), "latest revision only");
        assert!(by(&p, "dup-7f3a").is_empty(), "the copy under another UID is dropped");
        let hack = by(&p, "holiday-1");
        assert_eq!((hack[0].all_day, hack[0].start.as_str(), hack[0].end.as_deref()), (true, "2026-12-08", Some("2026-12-10")));
        let floating = by(&p, "floating-1");
        assert_eq!((floating[0].start.as_str(), floating[0].end.as_deref()), ("2026-12-04T09:00:00Z", Some("2026-12-04T10:30:00Z")));
        assert!(by(&p, "old-1").is_empty(), "outside the window");
        assert!(p.notes.iter().any(|n| n.contains("Europe/Paris supposé")), "{:?}", p.notes);
    }

    #[test]
    fn zones_are_read_from_iana_windows_and_outlook_labels() {
        assert_eq!(zone("Europe/Paris"), Some(chrono_tz::Europe::Paris));
        assert_eq!(zone("\"W. Europe Standard Time\""), Some(chrono_tz::Europe::Berlin));
        assert_eq!(zone("/mozilla.org/20050126_1/Europe/Brussels"), Some(chrono_tz::Europe::Brussels));
        assert_eq!(zone("(UTC+01:00) Brussels, Copenhagen, Madrid, Paris"), Some(chrono_tz::Europe::Brussels));
        assert_eq!(zone("Customized Time Zone"), None);
        assert_eq!(duration("PT1H30M"), Some(Duration::minutes(90)));
        assert_eq!(duration("P1W"), Some(Duration::days(7)));
        assert_eq!(duration("P1H"), None);
    }

    #[test]
    fn a_daylight_saving_change_keeps_the_local_hour_of_a_series() {
        let ics = "BEGIN:VCALENDAR\r\nBEGIN:VEVENT\r\nUID:dst\r\nDTSTART;TZID=Europe/Paris:20270322T090000\r\nDTEND;TZID=Europe/Paris:20270322T100000\r\nRRULE:FREQ=WEEKLY;UNTIL=20270405T235959\r\nSUMMARY:Cours\r\nEND:VEVENT\r\nEND:VCALENDAR\r\n";
        let p = parse(ics, at("2027-03-20T00:00:00Z")).unwrap();
        let starts: Vec<&str> = p.events.iter().map(|e| e.start.as_str()).collect();
        assert_eq!(starts, vec!["2027-03-22T08:00:00Z", "2027-03-29T07:00:00Z", "2027-04-05T07:00:00Z"]);
    }

    #[test]
    fn what_is_not_a_calendar_is_refused_without_quoting_it() {
        assert_eq!(parse("<html>login</html>", at(NOW)).unwrap_err().code(), "not_calendar");
        let e = parse("BEGIN:VCALENDAR\r\nBEGIN:VEVENT\r\nDTSTART:2026\r\n", at(NOW));
        // Either refused, or read with nothing usable in it: never a panic, never the text back.
        if let Err(e) = e {
            assert!(!e.to_string().contains("DTSTART"));
        }
    }

    #[test]
    fn links_are_normalised_and_plain_http_is_refused() {
        assert_eq!(normalize_link("  webcal://Cal.example.test/feed/abc?x=1#top ").unwrap(), "https://Cal.example.test/feed/abc?x=1");
        assert_eq!(normalize_link("HTTPS://cal.example.test/a").unwrap(), "https://cal.example.test/a");
        let http = normalize_link("http://cal.example.test/FAKE0token0for0tests0only42").unwrap_err();
        assert_eq!(http.code(), "insecure_link");
        assert!(!http.to_string().contains("FAKE0token"));
        for bad in ["ftp://x/y", "https://", "https://user:pw@cal.example.test/x", "https://cal example.test/x", "javascript:alert(1)", ""] {
            assert!(normalize_link(bad).is_err(), "{bad}");
        }
        let h = hint(LINK);
        assert_eq!(h.host, "calendar.example.test");
        assert_eq!(h.tail, "••••ly42");
        assert!(!serde_json::to_string(&h).unwrap().contains("FAKE0token"));
    }

    #[test]
    fn every_piece_of_a_link_is_scrubbed() {
        let text = format!("GET {LINK} failed; webcal://calendar.example.test/api/events/calendar/FAKE0token0for0tests0only42?registered=me; token FAKE0token0for0tests0only42");
        let clean = scrub_link(&text, LINK);
        assert!(!clean.contains("FAKE0token") && !clean.contains("calendar/FAKE"), "{clean}");
        assert!(clean.contains("<lien masqué>"));
    }

    pub struct Fake {
        pub answers: std::cell::RefCell<Vec<std::result::Result<Fetched, FetchError>>>,
        pub seen: std::cell::RefCell<Vec<(Option<String>, Option<String>)>>,
    }

    impl Fake {
        pub fn new(answers: Vec<std::result::Result<Fetched, FetchError>>) -> Self {
            Fake { answers: std::cell::RefCell::new(answers), seen: std::cell::RefCell::new(vec![]) }
        }
    }

    impl Transport for Fake {
        fn get(&self, _url: &str, etag: Option<&str>, last_modified: Option<&str>) -> std::result::Result<Fetched, FetchError> {
            self.seen.borrow_mut().push((etag.map(str::to_string), last_modified.map(str::to_string)));
            self.answers.borrow_mut().remove(0)
        }
    }

    fn body(text: String, etag: &str) -> std::result::Result<Fetched, FetchError> {
        Ok(Fetched::Body { text, etag: Some(etag.into()), last_modified: Some("Fri, 27 Nov 2026 06:00:00 GMT".into()) })
    }

    pub fn refresh(conn: &Connection, account: &str, t: &dyn Transport, now: DateTime<Utc>) -> Outcome {
        let prev = state(conn, account).unwrap();
        let d = download(LINK, prev.as_ref(), t, now);
        commit(conn, account, d, now).unwrap()
    }

    #[test]
    fn changes_are_found_per_occurrence_and_a_304_changes_nothing() {
        let conn = db::open_in_memory().unwrap();
        let now = at(NOW);
        let moved = fixture()
            .replace("LOCATION:Salle 12", "LOCATION:Salle 14")
            .replace("DTSTART:20261203T080000Z\r\nDTEND:20261203T090000Z\r\nSUMMARY:Stand-up\r\nSEQUENCE:1", "DTSTART:20261203T090000Z\r\nDTEND:20261203T100000Z\r\nSUMMARY:Stand-up\r\nSEQUENCE:3")
            .replace("UID:dup-7f3a\r\nDTSTART:20261203T080000Z\r\nDTEND:20261203T090000Z", "UID:dup-7f3a\r\nDTSTART:20261203T090000Z\r\nDTEND:20261203T100000Z")
            .replace("UID:holiday-1", "UID:holiday-2")
            .replace("SUMMARY:Atelier\r\n", "SUMMARY:Atelier\r\nSTATUS:CANCELLED\r\n");
        let fake = Fake::new(vec![body(fixture(), "\"v1\""), Ok(Fetched::NotModified), body(moved, "\"v2\"")]);
        let Outcome::Updated { changes, .. } = refresh(&conn, "student", &fake, now) else { panic!() };
        assert_eq!(changes.total(), 0, "the first read is not a change");
        assert_eq!(refresh(&conn, "student", &fake, now + Duration::minutes(30)), Outcome::NotModified);
        assert_eq!(fake.seen.borrow()[1], (Some("\"v1\"".into()), Some("Fri, 27 Nov 2026 06:00:00 GMT".into())), "conditional request");
        let Outcome::Updated { changes, .. } = refresh(&conn, "student", &fake, now + Duration::minutes(60)) else { panic!() };
        // Room of the follow-up, hour of the stand-up, a new all-day event, the old one gone, the workshop cancelled.
        assert_eq!(changes, Changes { added: 1, moved: 1, room: 1, cancelled: 2 });
        let all = events(&conn, "student").unwrap();
        let gone = all.iter().find(|e| e.uid == "holiday-1").unwrap();
        assert_eq!((gone.status.as_str(), gone.change.as_deref()), (REMOVED, Some("cancelled")));
        assert!(gone.cancelled());
        assert_eq!(all.iter().find(|e| e.uid == "outlook-abc").unwrap().change.as_deref(), Some("room"));
        // The past occurrence of the series (23/11) is not "ahead": never counted, still kept in the window.
        assert!(all.iter().any(|e| e.start == "2026-11-23T08:00:00Z"));
    }

    #[test]
    fn a_series_entering_the_moving_window_is_not_new() {
        let conn = db::open_in_memory().unwrap();
        let now = at(NOW);
        let weekly = "BEGIN:VCALENDAR\r\nVERSION:2.0\r\nBEGIN:VEVENT\r\nUID:weekly-1\r\nDTSTART:20261123T080000Z\r\nDTEND:20261123T090000Z\r\nRRULE:FREQ=WEEKLY\r\nSUMMARY:Kick-off\r\nEND:VEVENT\r\n".to_string();
        let added = format!("{weekly}BEGIN:VEVENT\r\nUID:new-1\r\nDTSTART:20261210T130000Z\r\nDTEND:20261210T140000Z\r\nSUMMARY:Review\r\nEND:VEVENT\r\n");
        let fake = Fake::new(vec![body(format!("{weekly}END:VCALENDAR\r\n"), "\"a\""), body(format!("{weekly}END:VCALENDAR\r\n"), "\"b\""), body(format!("{added}END:VCALENDAR\r\n"), "\"c\"")]);
        refresh(&conn, "student", &fake, now);
        let Outcome::Updated { changes, .. } = refresh(&conn, "student", &fake, now + Duration::days(8)) else { panic!() };
        assert_eq!(changes.total(), 0, "a week later, the next Kick-off only entered the window");
        assert!(events(&conn, "student").unwrap().iter().all(|e| e.change.is_none()));
        let Outcome::Updated { changes, .. } = refresh(&conn, "student", &fake, now + Duration::days(9)) else { panic!() };
        assert_eq!(changes.added, 1, "a session really added to the feed is new");
    }

    #[test]
    fn a_network_error_or_a_bad_feed_keeps_the_last_good_data() {
        let conn = db::open_in_memory().unwrap();
        let now = at(NOW);
        let fake = Fake::new(vec![body(fixture(), "\"v1\""), Err(FetchError::Unreachable), body("<html>sign in</html>".into(), "x"), body("BEGIN:VCALENDAR\r\nEND:VCALENDAR\r\n".into(), "y"), Err(FetchError::Status(404))]);
        refresh(&conn, "aer", &fake, now);
        let before = events(&conn, "aer").unwrap();
        assert!(!before.is_empty());
        for n in 1..=4 {
            let Outcome::Failed(msg) = refresh(&conn, "aer", &fake, now + Duration::minutes(n)) else { panic!("attempt {n}") };
            assert!(!msg.contains("FAKE0token") && !msg.contains("calendar.example.test"), "{msg}");
        }
        assert_eq!(events(&conn, "aer").unwrap(), before);
        let s = state(&conn, "aer").unwrap().unwrap();
        assert_eq!((s.failures, s.ok_at, s.etag.as_deref()), (4, Some(now.timestamp()), Some("\"v1\"")));
        assert!(s.error.unwrap().contains("404"));
        // The serialised state (what the window gets) holds neither validators nor link.
        let json = serde_json::to_string(&state(&conn, "aer").unwrap()).unwrap();
        assert!(!json.contains("etag") && !json.contains("v1") && !json.contains("FAKE0token"), "{json}");
    }

    #[test]
    fn the_link_is_in_no_table_and_no_error() {
        let conn = db::open_in_memory().unwrap();
        let fake = Fake::new(vec![body(fixture(), "\"v1\""), Err(FetchError::Timeout)]);
        refresh(&conn, "student", &fake, at(NOW));
        refresh(&conn, "student", &fake, at(NOW) + Duration::minutes(5));
        let mut dump = String::new();
        for table in ["cal_feed_state", "cal_feed_events", "settings"] {
            let mut st = conn.prepare(&format!("SELECT * FROM {table}")).unwrap();
            let n = st.column_count();
            let rows = st.query_map([], |r| Ok((0..n).map(|i| r.get::<_, rusqlite::types::Value>(i).map(|v| format!("{v:?}")).unwrap_or_default()).collect::<Vec<_>>().join("|"))).unwrap();
            for r in rows {
                dump.push_str(&r.unwrap());
            }
        }
        assert!(!dump.contains("FAKE0token") && !dump.contains("calendar.example.test/api"));
        let err = AppError::new("cal_failed", Download::Failed(scrub_link(&format!("{} ({LINK})", FetchError::Timeout.message()), LINK)).failed_text());
        assert!(!serde_json::to_string(&err).unwrap().contains("FAKE0token"));
    }

    impl Download {
        fn failed_text(&self) -> String {
            match self {
                Download::Failed(m) => m.clone(),
                _ => String::new(),
            }
        }
    }

    #[test]
    fn reading_is_due_at_its_interval_and_waits_longer_after_each_failure() {
        let ok = FeedState { account: "student".into(), fetched_at: Some(1_000), ok_at: Some(1_000), ..Default::default() };
        assert!(due(30, None, 0), "never read");
        assert!(!due(0, None, 0), "off");
        assert!(!due(30, Some(&ok), 1_000 + 29 * 60));
        assert!(due(30, Some(&ok), 1_000 + 30 * 60));
        let failed = |n| FeedState { failures: n, ..ok.clone() };
        assert!(due(30, Some(&failed(1)), 1_000 + 5 * 60), "first retry after 5 min");
        assert!(!due(30, Some(&failed(2)), 1_000 + 5 * 60));
        assert!(due(30, Some(&failed(2)), 1_000 + 10 * 60));
        assert_eq!(retry_after(20), 6 * 3600);
    }

    #[test]
    fn a_session_id_is_read_from_the_uid_only_when_it_is_one() {
        let e = |uid: &str| FeedEvent { uid: uid.into(), start: String::new(), end: None, all_day: false, title: String::new(), location: None, status: String::new(), change: None, changed_at: None };
        assert_eq!(e("event-12345@my.example.test").event_id(), Some(12345));
        assert_eq!(e("12345").event_id(), Some(12345));
        assert_eq!(e("20261127T090000-abc").event_id(), None);
        assert_eq!(e("a1b2c3").event_id(), None);
        assert_eq!(e("outlook-abc").event_id(), None);
    }
}
