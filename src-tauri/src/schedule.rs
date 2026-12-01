//! The planning engine: one source of truth for what a realistic day looks like, used by the
//! planning screen, by Artix's tools and to check any plan before it is shown.
//!
//! A realistic day is not a full day:
//! - work only inside the working hours of working days, never over protected times (meals);
//! - a break before *and* after every block, a long break after a few blocks in a row;
//! - a daily ceiling of work that depends on the chosen rhythm, school time included;
//! - some free, flexible time left every day;
//! - a margin before each hand-in.
//!
//! Instants are unix seconds; days and hours are local time.

use chrono::{Datelike, Local, NaiveDate, TimeZone, Timelike};
use rusqlite::Connection;
use serde::{Deserialize, Serialize};

pub const MIN: i64 = 60;
pub const DAY: i64 = 86_400;

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq)]
#[serde(rename_all = "camelCase", default)]
pub struct Rhythm {
    /// `calm`, `balanced`, `intense` or `custom` (then `max_minutes_per_day` is the user's).
    pub mode: String,
    /// Minutes from midnight.
    pub day_start: i64,
    /// Minutes from the midnight of the same day: past 1440 the working day ends the next
    /// morning (`09:00 → 02:00 (+1 j)` is 540 → 1560). That night belongs to the day before.
    pub day_end: i64,
    /// 0 = Sunday.
    pub work_days: Vec<u32>,
    pub max_minutes_per_day: i64,
    pub session_minutes: i64,
    pub break_minutes: i64,
    pub long_break_minutes: i64,
    /// Blocks in a row before a long break.
    pub blocks_before_long_break: i64,
    /// Free time kept every working day, outside any plan.
    pub flex_minutes: i64,
    /// Protected spans (minutes from midnight): meals, evening.
    pub protected: Vec<[i64; 2]>,
    /// Work planned for a project ends this many days before its hand-in.
    pub buffer_days: i64,
    /// Offer a plan for the day on the dashboard when nothing is planned yet.
    pub morning_plan: bool,
    /// The personal logtime plan, when the user saved one: then it decides which days are
    /// worked (rest days, absences, periods) instead of `work_days` alone. Not stored here.
    #[serde(skip)]
    pub logtime: Option<crate::logplan::LogtimePlan>,
}

impl Default for Rhythm {
    fn default() -> Self {
        Rhythm {
            mode: "balanced".into(),
            day_start: 9 * 60,
            day_end: 20 * 60,
            work_days: vec![1, 2, 3, 4, 5, 6],
            max_minutes_per_day: 240,
            session_minutes: 75,
            break_minutes: 15,
            long_break_minutes: 45,
            blocks_before_long_break: 2,
            flex_minutes: 60,
            protected: vec![[12 * 60 + 30, 13 * 60 + 30]],
            buffer_days: 1,
            morning_plan: true,
            logtime: None,
        }
    }
}

/// (daily ceiling, flexible time) of each preset rhythm.
pub fn preset(mode: &str) -> Option<(i64, i64)> {
    match mode {
        "calm" => Some((150, 120)),
        "balanced" => Some((240, 60)),
        "intense" => Some((360, 45)),
        _ => None,
    }
}

impl Rhythm {
    /// Bounds every value so a typo cannot make a day of 90 hours.
    pub fn sanitized(mut self) -> Self {
        let d = Rhythm::default();
        self.day_start = self.day_start.clamp(0, 23 * 60);
        // At most until 06:00 the next morning, and an hour before the next day starts.
        self.day_end = self.day_end.clamp(self.day_start + 60, (self.day_start + 23 * 60).min(30 * 60));
        self.work_days.retain(|d| *d < 7);
        self.work_days.sort();
        self.work_days.dedup();
        if let Some((max, flex)) = preset(&self.mode) {
            self.max_minutes_per_day = max;
            self.flex_minutes = flex;
        } else {
            self.mode = "custom".into();
        }
        self.max_minutes_per_day = self.max_minutes_per_day.clamp(30, 12 * 60);
        self.session_minutes = self.session_minutes.clamp(15, 180);
        self.break_minutes = self.break_minutes.clamp(0, 60);
        self.long_break_minutes = self.long_break_minutes.clamp(self.break_minutes, 120);
        self.blocks_before_long_break = self.blocks_before_long_break.clamp(1, 6);
        self.flex_minutes = self.flex_minutes.clamp(0, 6 * 60);
        self.buffer_days = self.buffer_days.clamp(0, 7);
        self.protected.retain(|[a, b]| (0..=24 * 60).contains(a) && *b > *a && *b <= 24 * 60);
        if self.protected.len() > 6 {
            self.protected.truncate(6);
        }
        if self.work_days.is_empty() {
            self.work_days = d.work_days;
        }
        self
    }

    /// Minutes of the next morning that still belong to the day before (0 when the working
    /// day ends before midnight).
    pub fn night(&self) -> i64 {
        (self.day_end - 24 * 60).max(0)
    }

    /// Working hours in 24-hour time, `09:00–02:00 (+1 j)` when they go past midnight.
    pub fn hours_label(&self) -> String {
        let e = self.day_end % (24 * 60);
        format!("{:02}:{:02}–{:02}:{:02}{}", self.day_start / 60, self.day_start % 60, e / 60, e % 60, if self.day_end > 24 * 60 { " (+1 j)" } else { "" })
    }

    /// The rhythm saved in the interface preferences (`plan.prefs`), with defaults for what is missing.
    pub fn load(conn: &Connection) -> Rhythm {
        let prefs: serde_json::Value = crate::db::get_setting(conn, "ui_prefs").ok().flatten().and_then(|v| serde_json::from_str(&v).ok()).unwrap_or_default();
        let stored = &prefs["plan.prefs"];
        let mut r: Rhythm = serde_json::from_value(stored.clone()).unwrap_or_default();
        // Preferences written before 0.5 had no mode: their ceiling was the user's choice.
        if stored.is_object() && stored.get("mode").is_none() {
            r.mode = "custom".into();
        }
        let mut r = r.sanitized();
        // The logtime plan, when saved, is the single source of the working days and absences.
        if let Some(plan) = crate::logplan::LogtimePlan::load(conn) {
            r.work_days = plan.days.iter().map(|d| (d + 1) % 7).collect();
            r.work_days.sort_unstable();
            r.logtime = Some(plan);
        }
        r
    }

    /// Whether the day starting at `day` (local midnight, unix seconds) is a working day.
    pub fn works(&self, day: i64) -> bool {
        match &self.logtime {
            Some(plan) => plan.is_work_day(date_of(day + 3600)),
            None => self.work_days.contains(&weekday(day)),
        }
    }
}

/// Something that takes time on the calendar.
#[derive(Debug, Clone, Serialize, PartialEq)]
#[serde(rename_all = "camelCase")]
pub struct Busy {
    pub start: i64,
    pub end: i64,
    pub title: String,
    /// `work` (a planned session or task), `school`, `personal`, `block` (unavailable), `protected`.
    pub kind: &'static str,
    /// Plan entry id, when it is one.
    pub event_id: Option<i64>,
}

impl Busy {
    pub fn is_work(&self) -> bool {
        self.kind == "work"
    }
}

/// Busy time from the user's own entries and the MY Epitech agenda.
pub fn busy_from(events: &[crate::planner::PlanEvent], agenda: &[crate::mydata::AgendaItem]) -> Vec<Busy> {
    let mut out: Vec<Busy> = Vec::new();
    for e in events {
        if e.all_day || e.kind == "reminder" {
            continue;
        }
        let kind = match e.kind.as_str() {
            "session" | "task" => "work",
            "block" => "block",
            _ => "personal",
        };
        out.push(Busy { start: e.start, end: e.end, title: e.title.clone(), kind, event_id: Some(e.id) });
    }
    for a in agenda {
        if a.kind != "activity" && !(a.kind == "event" && a.mine) {
            continue;
        }
        // Not registered, or cancelled in the agenda feed: not busy time.
        if a.status.as_deref() == Some("not_registered") || a.cancelled {
            continue;
        }
        let (Some(s), Some(e)) = (a.start.as_deref().and_then(rfc), a.end.as_deref().and_then(rfc)) else { continue };
        if e > s {
            out.push(Busy { start: s, end: e, title: a.title.clone(), kind: "school", event_id: None });
        }
    }
    out.sort_by_key(|b| (b.start, b.end));
    out
}

fn rfc(s: &str) -> Option<i64> {
    chrono::DateTime::parse_from_rfc3339(s).ok().map(|d| d.timestamp())
}

/// Local midnight of the day containing `t`.
pub fn day_of(t: i64) -> i64 {
    let d = Local.timestamp_opt(t, 0).single().map(|d| d.date_naive()).unwrap_or_default();
    midnight(d)
}

fn midnight(d: NaiveDate) -> i64 {
    Local.from_local_datetime(&d.and_hms_opt(0, 0, 0).unwrap_or_default()).earliest().map(|x| x.timestamp()).unwrap_or(0)
}

fn date_of(t: i64) -> NaiveDate {
    Local.timestamp_opt(t, 0).single().map(|d| d.date_naive()).unwrap_or_default()
}

/// Instant at `minutes` after local midnight of `day` (a midnight from `day_of`).
pub fn at(day: i64, minutes: i64) -> i64 {
    let d = date_of(day + 3600);
    // Past midnight: that time of the next day (a working day that ends at 02:00).
    if minutes >= 24 * 60 {
        return at(midnight(d.succ_opt().unwrap_or(d)), minutes - 24 * 60);
    }
    let h = (minutes / 60).clamp(0, 23) as u32;
    let m = (minutes % 60) as u32;
    Local.from_local_datetime(&d.and_hms_opt(h, m, 0).unwrap_or_default()).earliest().map(|x| x.timestamp()).unwrap_or(day + minutes * MIN)
}

pub fn next_day(day: i64) -> i64 {
    let d = date_of(day + 3600);
    midnight(d.succ_opt().unwrap_or(d))
}

pub fn prev_day(day: i64) -> i64 {
    let d = date_of(day + 3600);
    midnight(d.pred_opt().unwrap_or(d))
}

/// The working day `t` belongs to: its calendar day, or the day before during a night that
/// belongs to it (01:00 with hours until 02:00).
pub fn work_day_of(t: i64, r: &Rhythm) -> i64 {
    let day = day_of(t);
    if r.night() > 0 && minute_of_day(t) < r.night() { prev_day(day) } else { day }
}

/// Bounds of working day `day`: from the end of the previous night to the end of its own.
pub fn work_day_bounds(r: &Rhythm, day: i64) -> (i64, i64) {
    (at(day, r.night()), at(next_day(day), r.night()))
}

/// Working hours of `day` as instants (the end may be the next morning).
pub fn work_window(r: &Rhythm, day: i64) -> (i64, i64) {
    (at(day, r.day_start), at(day, r.day_end))
}

pub fn weekday(day: i64) -> u32 {
    date_of(day + 3600).weekday().num_days_from_sunday()
}

pub fn minute_of_day(t: i64) -> i64 {
    Local.timestamp_opt(t, 0).single().map(|d| (d.hour() * 60 + d.minute()) as i64).unwrap_or(0)
}

pub fn local_iso(t: i64) -> String {
    Local.timestamp_opt(t, 0).single().map(|d| d.format("%Y-%m-%dT%H:%M").to_string()).unwrap_or_default()
}

pub fn day_label(day: i64) -> String {
    const DAYS: [&str; 7] = ["dimanche", "lundi", "mardi", "mercredi", "jeudi", "vendredi", "samedi"];
    let d = date_of(day + 3600);
    format!("{} {}", DAYS[d.weekday().num_days_from_sunday() as usize], d.day())
}

fn hm(t: i64) -> String {
    let m = minute_of_day(t);
    format!("{:02}:{:02}", m / 60, m % 60)
}

#[derive(Debug, Clone, Copy, Serialize, PartialEq)]
#[serde(rename_all = "camelCase")]
pub struct Span {
    pub start: i64,
    pub end: i64,
}

/// Protected spans (meals…) of a working day, as busy time: those of its calendar day, and
/// those of the next morning when its hours go past midnight.
fn protected_of(r: &Rhythm, day: i64) -> Vec<Busy> {
    let mk = |d: i64, a: i64, b: i64| Busy { start: at(d, a), end: at(d, b), title: "Pause protégée".into(), kind: "protected", event_id: None };
    let mut out: Vec<Busy> = r.protected.iter().map(|[a, b]| mk(day, *a, *b)).collect();
    if r.night() > 0 {
        let next = next_day(day);
        out.extend(r.protected.iter().filter(|[a, _]| *a < r.night()).map(|[a, b]| mk(next, *a, *b)));
    }
    out
}

/// Free time of at least `min_minutes` between `from` and `to`, inside working hours, with a
/// break kept before and after every block (school, work, personal) and protected times left out.
pub fn free_slots(busy: &[Busy], r: &Rhythm, from: i64, to: i64, min_minutes: i64) -> Vec<Span> {
    let mut out = Vec::new();
    let pad = r.break_minutes * MIN;
    // The working day before `from` may still run past midnight into it.
    let mut day = work_day_of(from, r);
    while day < to {
        if r.works(day) {
            let (start, stop) = work_window(r, day);
            let mut blocks: Vec<(i64, i64)> = busy.iter().filter(|b| b.end > start - pad && b.start < stop + pad).map(|b| if b.kind == "protected" { (b.start, b.end) } else { (b.start - pad, b.end + pad) }).collect();
            blocks.extend(protected_of(r, day).iter().map(|b| (b.start, b.end)));
            blocks.sort();
            let mut cursor = start.max(ceil_quarter(from));
            let end = stop.min(to);
            for (s, e) in blocks {
                if e <= cursor {
                    continue;
                }
                if s >= end {
                    break;
                }
                if s - cursor >= min_minutes * MIN {
                    out.push(Span { start: cursor, end: s });
                }
                cursor = cursor.max(e);
            }
            if end - cursor >= min_minutes * MIN {
                out.push(Span { start: cursor, end });
            }
        }
        day = next_day(day);
    }
    out
}

fn ceil_quarter(t: i64) -> i64 {
    let q = 15 * MIN;
    (t + q - 1).div_euclid(q) * q
}

#[derive(Debug, Clone, Serialize, PartialEq)]
#[serde(rename_all = "camelCase")]
pub struct DayLoad {
    pub day: i64,
    pub label: String,
    pub working_day: bool,
    /// Work planned (sessions and tasks), done or not.
    pub work_min: i64,
    pub school_min: i64,
    /// Ceiling of the rhythm.
    pub max_min: i64,
    /// Free time left in the working hours once everything (with breaks) is counted.
    pub free_min: i64,
    /// `light`, `ok`, `full` (at the ceiling), `over`.
    pub state: &'static str,
}

pub fn day_load(busy: &[Busy], r: &Rhythm, day: i64) -> DayLoad {
    // A working day runs from the end of the previous night to the end of its own.
    let (lo, end_day) = work_day_bounds(r, day);
    let clip = |b: &Busy| (b.end.min(end_day) - b.start.max(lo)).max(0) / MIN;
    let work_min: i64 = busy.iter().filter(|b| b.is_work()).map(clip).sum();
    let school_min: i64 = busy.iter().filter(|b| b.kind == "school").map(clip).sum();
    let working_day = r.works(day);
    let free_min: i64 = if working_day { free_slots(busy, r, lo, end_day, 15).iter().filter(|s| work_day_of(s.start, r) == day).map(|s| (s.end - s.start) / MIN).sum() } else { 0 };
    // School counts toward the day: a day of classes is not a day for four more hours of work.
    let total = work_min + school_min / 2;
    let state = if total > r.max_minutes_per_day { "over" } else if total >= r.max_minutes_per_day - 15 { "full" } else if total < r.max_minutes_per_day / 3 { "light" } else { "ok" };
    DayLoad { day, label: day_label(day), working_day, work_min, school_min, max_min: r.max_minutes_per_day, free_min, state }
}

/// A planned entry to check: new (`event_id: None`) or moved.
#[derive(Debug, Clone)]
pub struct Placement {
    pub index: usize,
    pub event_id: Option<i64>,
    pub start: i64,
    pub end: i64,
    pub work: bool,
    pub title: String,
}

#[derive(Debug, Clone, Serialize, PartialEq)]
#[serde(rename_all = "camelCase")]
pub struct Violation {
    /// Index of the action in the plan, `None` for a whole day.
    pub index: Option<usize>,
    /// `error`: not applied as is. `warning`: allowed, but said.
    pub severity: &'static str,
    pub message: String,
}

/// Everything wrong with a set of placements, against the calendar as it is.
pub fn validate(placements: &[Placement], busy: &[Busy], r: &Rhythm, now: i64) -> Vec<Violation> {
    let mut v = Vec::new();
    let moved: Vec<i64> = placements.iter().filter_map(|p| p.event_id).collect();
    let mut cal: Vec<Busy> = busy.iter().filter(|b| b.event_id.is_none_or(|id| !moved.contains(&id))).cloned().collect();
    let mut err = |i: usize, m: String| v.push(Violation { index: Some(i), severity: "error", message: m });
    for p in placements {
        let label = format!("« {} » ({} {}–{})", p.title, day_label(work_day_of(p.start, r)), hm(p.start), hm(p.end));
        if p.end <= p.start {
            err(p.index, format!("{label} : la fin est avant le début."));
            continue;
        }
        if p.start < now - 5 * MIN {
            err(p.index, format!("{label} est dans le passé."));
        }
        if !p.work {
            continue;
        }
        let day = work_day_of(p.start, r);
        let len = (p.end - p.start) / MIN;
        if len > r.session_minutes + r.session_minutes / 2 {
            err(p.index, format!("{label} dure {len} min : au-delà de {} min, coupe en plusieurs blocs avec une pause.", r.session_minutes + r.session_minutes / 2));
        }
        if !r.works(day) {
            err(p.index, format!("{label} tombe un jour non travaillé."));
        }
        let (open, close) = work_window(r, day);
        if p.start < open || p.end > close {
            err(p.index, format!("{label} sort des horaires de travail ({}).", r.hours_label()));
        }
        for pr in protected_of(r, day) {
            if p.start < pr.end && p.end > pr.start {
                err(p.index, format!("{label} empiète sur une pause protégée ({}–{}).", hm(pr.start), hm(pr.end)));
            }
        }
        for b in &cal {
            if p.start < b.end && p.end > b.start {
                err(p.index, format!("{label} chevauche « {} » ({}–{}).", b.title, hm(b.start), hm(b.end)));
            } else if b.kind != "protected" {
                let gap = if b.end <= p.start { p.start - b.end } else { b.start - p.end };
                if gap < r.break_minutes * MIN {
                    err(p.index, format!("{label} colle à « {} » : garde au moins {} min de pause.", b.title, r.break_minutes));
                }
            }
        }
        cal.push(Busy { start: p.start, end: p.end, title: p.title.clone(), kind: "work", event_id: None });
    }
    // Per day: ceiling, long breaks, flexible time.
    let mut days: Vec<i64> = placements.iter().filter(|p| p.work).map(|p| work_day_of(p.start, r)).collect();
    days.sort();
    days.dedup();
    for day in days {
        let load = day_load(&cal, r, day);
        let total = load.work_min + load.school_min / 2;
        if total > r.max_minutes_per_day {
            v.push(Violation { index: None, severity: "error", message: format!("{} : {} de travail{} pour un plafond de {} (rythme {}). Allège ou déplace sur un autre jour.", load.label, dur(load.work_min), if load.school_min > 0 { format!(" + {} d'école", dur(load.school_min)) } else { String::new() }, dur(r.max_minutes_per_day), mode_label(&r.mode)) });
        }
        if load.working_day && load.free_min < r.flex_minutes {
            v.push(Violation { index: None, severity: "warning", message: format!("{} : il ne reste que {} de temps libre (objectif : {} gardés pour l'imprévu).", load.label, dur(load.free_min), dur(r.flex_minutes)) });
        }
        // Several blocks in a row need a longer break.
        let mut work: Vec<&Busy> = cal.iter().filter(|b| b.is_work() && work_day_of(b.start, r) == day).collect();
        work.sort_by_key(|b| b.start);
        let mut run = 1;
        for w in work.windows(2) {
            if w[1].start - w[0].end < r.long_break_minutes * MIN {
                run += 1;
                if run > r.blocks_before_long_break {
                    v.push(Violation { index: None, severity: "warning", message: format!("{} : {} blocs presque d'affilée avant « {} » ; prévois une vraie pause de {} min.", load.label, run, w[1].title, r.long_break_minutes) });
                    run = 1;
                }
            } else {
                run = 1;
            }
        }
    }
    v
}

pub fn mode_label(mode: &str) -> &'static str {
    match mode {
        "calm" => "tranquille",
        "intense" => "intensif",
        "custom" => "personnalisé",
        _ => "équilibré",
    }
}

pub fn dur(min: i64) -> String {
    match (min / 60, min % 60) {
        (0, m) => format!("{m} min"),
        (h, 0) => format!("{h} h"),
        (h, m) => format!("{h} h {m:02}"),
    }
}

// ───────────────────────────── automatic planning ─────────────────────────────

/// Work to place for one project.
#[derive(Debug, Clone)]
pub struct Need {
    /// Project key; empty for a task without a project.
    pub key: String,
    pub title: String,
    /// Minutes still to plan.
    pub minutes: i64,
    /// Hand-in instant.
    pub due: Option<i64>,
    pub priority: i64,
    /// One task to place (bulk planning): its blocks hold the task and no "tests and hand-in" block is added.
    pub task_id: Option<i64>,
}

#[derive(Debug, Clone, Serialize, Default)]
#[serde(rename_all = "camelCase")]
pub struct Unplaced {
    pub key: String,
    pub title: String,
    pub minutes: i64,
}

#[derive(Debug, Clone, Serialize, Default)]
#[serde(rename_all = "camelCase")]
pub struct Suggestion {
    pub actions: Vec<crate::planner::Action>,
    pub unplaced: Vec<Unplaced>,
    /// What the user should know (margin kept, work that does not fit…).
    pub notes: Vec<String>,
}

/// The day's work and school, as already on the calendar.
fn used_today(busy: &[Busy], r: &Rhythm, day: i64) -> i64 {
    let (lo, next) = work_day_bounds(r, day);
    let clip = |b: &Busy| (b.end.min(next) - b.start.max(lo)).max(0) / MIN;
    busy.iter().filter(|b| b.is_work()).map(clip).sum::<i64>() + busy.iter().filter(|b| b.kind == "school").map(clip).sum::<i64>() / 2
}

struct Placer<'a> {
    r: &'a Rhythm,
    busy: Vec<Busy>,
    now: i64,
}

impl Placer<'_> {
    /// Room left on `day` under the ceiling, keeping the flexible time free.
    fn room(&self, day: i64) -> i64 {
        if !self.r.works(day) {
            return 0;
        }
        let cap = self.r.max_minutes_per_day - used_today(&self.busy, self.r, day);
        let (lo, hi) = work_day_bounds(self.r, day);
        let free: i64 = free_slots(&self.busy, self.r, lo.max(self.now), hi, 15).iter().filter(|s| work_day_of(s.start, self.r) == day).map(|s| (s.end - s.start) / MIN).sum();
        cap.min(free - self.r.flex_minutes).max(0)
    }

    /// Earliest (or latest) free slot of `day` before `limit` holding `minutes`.
    fn slot(&self, day: i64, limit: i64, minutes: i64, latest: bool) -> Option<Span> {
        let (lo, hi) = work_day_bounds(self.r, day);
        let from = lo.max(ceil_quarter(self.now + 10 * MIN));
        let to = hi.min(limit);
        if to <= from {
            return None;
        }
        let slots: Vec<Span> = free_slots(&self.busy, self.r, from, to, minutes).into_iter().filter(|s| work_day_of(s.start, self.r) == day).collect();
        let s = if latest { slots.last() } else { slots.first() }?;
        Some(if latest { Span { start: s.end - minutes * MIN, end: s.end } } else { Span { start: s.start, end: s.start + minutes * MIN } })
    }

    /// Books a block; after enough blocks in a row, the next one waits for a long break.
    fn book(&mut self, span: Span, title: &str) {
        let day = work_day_of(span.start, self.r);
        self.busy.push(Busy { start: span.start, end: span.end, title: title.into(), kind: "work", event_id: None });
        let mut work: Vec<&Busy> = self.busy.iter().filter(|b| b.is_work() && work_day_of(b.start, self.r) == day).collect();
        work.sort_by_key(|b| b.start);
        let mut run = 0;
        let mut last_end = 0;
        for b in &work {
            run = if last_end > 0 && b.start - last_end < self.r.long_break_minutes * MIN { run + 1 } else { 1 };
            last_end = b.end.max(last_end);
        }
        if run >= self.r.blocks_before_long_break {
            self.busy.push(Busy { start: last_end, end: last_end + self.r.long_break_minutes * MIN, title: "Pause longue".into(), kind: "protected", event_id: None });
        }
    }
}

fn session(n: &Need, title: String, span: Span) -> crate::planner::Action {
    let project = Some(n.key.clone()).filter(|k| !k.is_empty());
    crate::planner::Action::CreateSession { project, title, start: local_iso(span.start), end: local_iso(span.end), task_id: n.task_id, kind: n.task_id.map(|_| "task".to_string()) }
}

/// Spreads the work over the days before each hand-in: most urgent first, a fair share per
/// day and several projects in a day rather than one all day, never over the ceiling, always
/// leaving the flexible time and the breaks, with a "tests and hand-in" block and a margin
/// before the hand-in.
pub fn suggest(needs: &[Need], busy: &[Busy], r: &Rhythm, now: i64, horizon_days: i64) -> Suggestion {
    let mut p = Placer { r, busy: busy.to_vec(), now };
    let mut out = Suggestion::default();
    let mut horizon = day_of(now);
    for _ in 0..horizon_days.max(1) {
        horizon = next_day(horizon);
    }
    let mut todo: Vec<(Need, i64)> = needs
        .iter()
        .filter(|n| n.minutes > 0 && n.due.is_none_or(|d| d > now))
        .map(|n| {
            let margin = n.due.map(|d| d - r.buffer_days * DAY).filter(|m| *m > now + DAY).or(n.due);
            (Need { minutes: (n.minutes + 14) / 15 * 15, ..n.clone() }, margin.unwrap_or(horizon).min(horizon))
        })
        .collect();
    todo.sort_by_key(|(n, _)| (n.due.unwrap_or(i64::MAX), -n.priority));
    let session_len = r.session_minutes;
    // A last block to test and hand in, as late as possible before the margin.
    for (n, limit) in todo.iter_mut() {
        if n.task_id.is_some() || n.minutes < 90 || n.due.is_none_or(|d| d > horizon + r.buffer_days * DAY) {
            continue;
        }
        let len = 45.min(n.minutes);
        let mut day = day_of(*limit - 1);
        for _ in 0..4 {
            if day < day_of(now) {
                break;
            }
            if p.room(day) >= len {
                if let Some(span) = p.slot(day, *limit, len, true) {
                    out.actions.push(session(n, format!("Tests et rendu — {}", n.title), span));
                    p.book(span, &n.title);
                    n.minutes -= len;
                    break;
                }
            }
            day = day_of(day - 3600);
        }
    }
    let work_days = |from: i64, to: i64| {
        let mut d = day_of(from);
        let mut k = 0;
        while d < to {
            if r.works(d) {
                k += 1;
            }
            d = next_day(d);
        }
        k.max(1)
    };
    for pass in ["share", "fill"] {
        let mut day = day_of(now);
        while day < horizon {
            for (n, limit) in todo.iter_mut() {
                if n.minutes <= 0 || day >= *limit {
                    continue;
                }
                let share = if pass == "fill" { n.minutes } else { n.minutes.min(session_len.min(n.minutes).max(((n.minutes / work_days(day.max(now), *limit)) + 14) / 15 * 15)) };
                let mut left = share;
                let mut blocks_today = 0;
                while left > 0 && (pass == "fill" || blocks_today < 2) {
                    let room = p.room(day);
                    let want = left.max(45.min(n.minutes)).min(session_len).min(room) / 15 * 15;
                    if want < 30.min(n.minutes) {
                        break;
                    }
                    let Some(span) = p.slot(day, *limit, want, false) else { break };
                    out.actions.push(session(n, n.title.clone(), span));
                    p.book(span, &n.title);
                    n.minutes -= want;
                    left -= want;
                    blocks_today += 1;
                }
            }
            day = next_day(day);
        }
    }
    out.actions.sort_by(|a, b| match (a, b) {
        (crate::planner::Action::CreateSession { start: x, .. }, crate::planner::Action::CreateSession { start: y, .. }) => x.cmp(y),
        _ => std::cmp::Ordering::Equal,
    });
    for (n, _) in &todo {
        if n.minutes > 0 {
            out.unplaced.push(Unplaced { key: n.key.clone(), title: n.title.clone(), minutes: n.minutes });
        }
    }
    if !out.unplaced.is_empty() {
        out.notes.push(format!("Ça ne tient pas : {} restent sans créneau au rythme {}. Choisis : prioriser, réduire le périmètre, ou passer en rythme plus soutenu.", out.unplaced.iter().map(|u| format!("{} ({})", u.title, dur(u.minutes))).collect::<Vec<_>>().join(", "), mode_label(&r.mode)));
    }
    if r.buffer_days > 0 && !out.actions.is_empty() {
        out.notes.push(format!("Une marge de {} jour(s) est gardée avant chaque rendu, et {} de temps libre par jour.", r.buffer_days, dur(r.flex_minutes)));
    }
    out
}

/// Work entries of the last week that ended without being marked done: moved to the next
/// free time (same rules), before their hand-in when possible.
pub fn reorganize(events: &[crate::planner::PlanEvent], due: &dyn Fn(&str) -> Option<i64>, busy: &[Busy], r: &Rhythm, now: i64) -> Suggestion {
    let mut missed: Vec<&crate::planner::PlanEvent> = events.iter().filter(|e| (e.kind == "session" || e.kind == "task") && !e.done && e.end <= now && e.end > now - 7 * DAY).collect();
    missed.sort_by_key(|e| (e.project.as_deref().and_then(due).unwrap_or(i64::MAX), e.start));
    let ids: Vec<i64> = missed.iter().map(|e| e.id).collect();
    let mut p = Placer { r, busy: busy.iter().filter(|b| b.event_id.is_none_or(|id| !ids.contains(&id))).cloned().collect(), now };
    let mut out = Suggestion::default();
    for e in missed {
        let minutes = ((e.end - e.start) / MIN).clamp(30, r.session_minutes);
        let limit = e.project.as_deref().and_then(due).unwrap_or(now + 14 * DAY).min(now + 14 * DAY);
        let mut day = day_of(now);
        let mut placed = false;
        while day < limit {
            if p.room(day) >= minutes {
                if let Some(span) = p.slot(day, limit, minutes, false) {
                    out.actions.push(crate::planner::Action::MoveEvent { id: e.id, start: local_iso(span.start), end: local_iso(span.end) });
                    p.book(span, &e.title);
                    placed = true;
                    break;
                }
            }
            day = next_day(day);
        }
        if !placed {
            out.unplaced.push(Unplaced { key: e.project.clone().unwrap_or_default(), title: e.title.clone(), minutes });
        }
    }
    out
}

#[cfg(test)]
mod suggest_tests {
    use super::tests::monday;
    use super::*;

    fn need(key: &str, minutes: i64, due: Option<i64>) -> Need {
        Need { key: key.into(), title: key.into(), minutes, due, priority: 0, task_id: None }
    }

    fn placements(s: &Suggestion) -> Vec<Placement> {
        s.actions
            .iter()
            .enumerate()
            .filter_map(|(i, a)| match a {
                crate::planner::Action::CreateSession { start, end, title, .. } => Some(Placement { index: i, event_id: None, start: crate::planner::parse_local(start).unwrap(), end: crate::planner::parse_local(end).unwrap(), work: true, title: title.clone() }),
                _ => None,
            })
            .collect()
    }

    #[test]
    fn a_suggested_week_passes_its_own_checks() {
        let r = Rhythm::default();
        let now = monday() + 8 * 3600;
        let s = suggest(&[need("a", 600, Some(now + 6 * DAY)), need("b", 300, Some(now + 9 * DAY))], &[], &r, now, 7);
        assert!(!s.actions.is_empty());
        let v = validate(&placements(&s), &[], &r, now);
        assert!(v.iter().all(|x| x.severity != "error"), "{v:#?}");
        // A day is never full: the flexible time stays.
        let mut d = day_of(now);
        let all: Vec<Busy> = placements(&s).iter().map(|p| Busy { start: p.start, end: p.end, title: p.title.clone(), kind: "work", event_id: None }).collect();
        for _ in 0..7 {
            let l = day_load(&all, &r, d);
            assert!(l.work_min <= r.max_minutes_per_day, "{l:?}");
            if l.working_day && l.work_min > 0 {
                assert!(l.free_min >= r.flex_minutes, "{l:?}");
            }
            d = next_day(d);
        }
    }

    #[test]
    fn margin_test_block_and_honest_leftovers() {
        let r = Rhythm::default();
        let now = monday() + 8 * 3600;
        let due = now + 5 * DAY;
        let s = suggest(&[need("a", 300, Some(due))], &[], &r, now, 14);
        let ps = placements(&s);
        assert!(ps.iter().all(|p| p.end <= due - r.buffer_days * DAY), "margin kept");
        assert!(ps.iter().any(|p| p.title.starts_with("Tests et rendu")), "{ps:?}");
        // Far too much work: said, not crammed.
        let s = suggest(&[need("big", 100 * 60, Some(now + 2 * DAY))], &[], &r, now, 14);
        assert!(!s.unplaced.is_empty() && s.notes.iter().any(|n| n.contains("ne tient pas")));
    }

    #[test]
    fn two_projects_share_the_days() {
        let r = Rhythm::default();
        let now = monday() + 8 * 3600;
        let s = suggest(&[need("a", 360, Some(now + 7 * DAY)), need("b", 360, Some(now + 7 * DAY))], &[], &r, now, 7);
        let first_day: Vec<String> = s.actions.iter().filter_map(|a| if let crate::planner::Action::CreateSession { project, start, .. } = a { (day_of(crate::planner::parse_local(start).unwrap()) == day_of(now)).then(|| project.clone().unwrap()) } else { None }).collect();
        assert!(first_day.contains(&"a".to_string()) && first_day.contains(&"b".to_string()), "{first_day:?}");
    }
}

#[cfg(test)]
pub(crate) mod tests {
    use super::*;

    /// A Monday at local midnight, far from clock changes.
    pub fn monday() -> i64 {
        midnight(NaiveDate::from_ymd_opt(2026, 3, 2).unwrap())
    }

    fn b(start: i64, end: i64, kind: &'static str) -> Busy {
        Busy { start, end, title: kind.into(), kind, event_id: None }
    }

    #[test]
    fn rhythms_are_bounded() {
        let r = Rhythm { mode: "custom".into(), max_minutes_per_day: 240 * 60, session_minutes: 90 * 60, day_end: 0, work_days: vec![9], ..Rhythm::default() }.sanitized();
        assert_eq!((r.max_minutes_per_day, r.session_minutes), (720, 180));
        assert!(r.day_end > r.day_start && !r.work_days.is_empty());
        let calm = Rhythm { mode: "calm".into(), ..Rhythm::default() }.sanitized();
        assert_eq!((calm.max_minutes_per_day, calm.flex_minutes), (150, 120));
    }

    #[test]
    fn free_time_keeps_breaks_before_and_after_and_skips_lunch() {
        let r = Rhythm::default();
        let d = monday();
        // A class 10:00–12:00.
        let busy = vec![b(at(d, 600), at(d, 720), "school")];
        let free = free_slots(&busy, &r, d, next_day(d), 30);
        // 09:00–09:45 (break before the class), 12:15–12:30 is too short, lunch 12:30–13:30,
        // then 13:30–20:00.
        assert_eq!(free[0], Span { start: at(d, 540), end: at(d, 585) });
        assert_eq!(free[1], Span { start: at(d, 810), end: at(d, 1200) });
        assert_eq!(free.len(), 2);
    }

    #[test]
    fn the_logtime_plan_decides_which_days_are_worked() {
        use crate::logplan::{Exception, LogtimePlan, Vacation};
        let conn = crate::db::open_in_memory().unwrap();
        // Without a plan, the preferences' days stay in charge (Monday to Saturday by default).
        let r = Rhythm::load(&conn);
        let mon = midnight(NaiveDate::from_ymd_opt(2026, 11, 23).unwrap());
        let day = |n: i64| midnight(NaiveDate::from_ymd_opt(2026, 11, 23).unwrap() + chrono::Duration::days(n));
        assert!(r.logtime.is_none() && r.works(day(5)) && !r.works(day(6)));
        let plan = LogtimePlan {
            vacations: vec![Vacation { from: "2026-11-25".into(), to: "2026-11-25".into(), label: None }],
            exceptions: vec![Exception { date: "2026-11-26".into(), rest: true, goal_hours: None }, Exception { date: "2026-11-29".into(), rest: false, goal_hours: Some(2.0) }],
            ..Default::default()
        };
        LogtimePlan::save(&conn, plan).unwrap();
        let r = Rhythm::load(&conn);
        // Monday and Tuesday worked; the absence, the rest exception and the weekend are not; a Sunday goal makes Sunday one.
        assert_eq!((0..7).map(|n| r.works(day(n))).collect::<Vec<_>>(), vec![true, true, false, false, true, false, true]);
        assert_eq!(r.work_days, vec![1, 2, 3, 4, 5], "JS numbering: Monday to Friday");
        assert!(r.works(mon));
        // Nothing can be placed on the absence.
        assert!(free_slots(&[], &r, day(2), day(3), 30).is_empty());
        assert!(!free_slots(&[], &r, day(0), day(1), 30).is_empty());
    }

    #[test]
    fn a_working_day_can_end_after_midnight() {
        // 09:00 → 02:00 (+1 j), no protected span to keep the arithmetic readable.
        let r = Rhythm { day_end: 26 * 60, protected: vec![], work_days: vec![1, 2, 3, 4, 5], ..Rhythm::default() }.sanitized();
        assert_eq!((r.day_end, r.night()), (26 * 60, 120));
        assert_eq!(r.hours_label(), "09:00–02:00 (+1 j)");
        let mon = monday();
        let tue = next_day(mon);
        assert_eq!(at(mon, 25 * 60), at(tue, 60), "01:00 the next day");
        // 01:00 on Tuesday belongs to Monday's working day; 03:00 to Tuesday.
        assert_eq!(work_day_of(at(tue, 60), &r), mon);
        assert_eq!(work_day_of(at(tue, 180), &r), tue);
        // Monday evening runs to 02:00 Tuesday; Tuesday's own hours start at 09:00.
        let free = free_slots(&[], &r, mon, next_day(tue), 30);
        assert_eq!(free[0], Span { start: at(mon, 540), end: at(tue, 120) });
        assert_eq!(free[1].start, at(tue, 540));
        // A session at 00:30–01:30 is inside Monday's hours; 02:30–03:00 is outside.
        let p = |s: i64, e: i64| Placement { index: 0, event_id: None, start: s, end: e, work: true, title: "nuit".into() };
        assert!(validate(&[p(at(tue, 30), at(tue, 90))], &[], &r, mon).iter().all(|v| !v.message.contains("horaires")));
        assert!(validate(&[p(at(tue, 150), at(tue, 180))], &[], &r, mon).iter().any(|v| v.message.contains("horaires") && v.message.contains("(+1 j)")));
        // The night counts toward Monday's load, not Tuesday's.
        let night = [b(at(tue, 0), at(tue, 90), "work")];
        assert_eq!(day_load(&night, &r, mon).work_min, 90);
        assert_eq!(day_load(&night, &r, tue).work_min, 0);
        // Friday's night does not open Saturday (not a working day), Saturday has no hours.
        let fri = at(mon, 0) + 4 * 86_400;
        let sat = next_day(day_of(fri + 3600));
        let free = free_slots(&[], &r, sat, next_day(next_day(sat)), 30);
        assert!(free.iter().all(|s| s.start >= at(next_day(next_day(sat)), 0) || work_day_of(s.start, &r) == day_of(fri + 3600)), "{free:?}");
    }

    #[test]
    fn a_night_too_long_is_cut_back() {
        // Ends at most at 06:00, and an hour before the next day starts.
        assert_eq!(Rhythm { day_start: 9 * 60, day_end: 40 * 60, ..Rhythm::default() }.sanitized().day_end, 30 * 60);
        assert_eq!(Rhythm { day_start: 5 * 60, day_end: 29 * 60, ..Rhythm::default() }.sanitized().day_end, 28 * 60);
    }

    #[test]
    fn plans_are_checked_like_a_human_would() {
        let r = Rhythm::default();
        let d = monday();
        let busy = vec![b(at(d, 600), at(d, 720), "school")];
        let mk = |i, s, e| Placement { index: i, event_id: None, start: at(d, s), end: at(d, e), work: true, title: format!("s{i}") };
        // Right after the class: no break. Over lunch. Way too long.
        let v = validate(&[mk(0, 720, 780), mk(1, 760, 820), mk(2, 840, 1140)], &busy, &r, d);
        assert!(v.iter().any(|x| x.index == Some(0) && x.message.contains("pause")), "{v:?}");
        assert!(v.iter().any(|x| x.index == Some(1) && x.message.contains("protégée")), "{v:?}");
        assert!(v.iter().any(|x| x.index == Some(2) && x.message.contains("dure")), "{v:?}");
        // A sensible day passes.
        let ok = validate(&[mk(0, 840, 915), mk(1, 990, 1065)], &busy, &r, d);
        assert!(ok.iter().all(|x| x.severity != "error"), "{ok:?}");
    }

    #[test]
    fn the_daily_ceiling_counts_school_and_flexible_time_is_kept() {
        let r = Rhythm { mode: "calm".into(), ..Rhythm::default() }.sanitized();
        let d = monday();
        let mk = |i, s, e| Placement { index: i, event_id: None, start: at(d, s), end: at(d, e), work: true, title: format!("s{i}") };
        let v = validate(&[mk(0, 540, 615), mk(1, 840, 915), mk(2, 990, 1065)], &[], &r, d);
        assert!(v.iter().any(|x| x.index.is_none() && x.severity == "error" && x.message.contains("plafond")), "225 min > 150: {v:?}");
        let load = day_load(&[b(at(d, 540), at(d, 1140), "work")], &r, d);
        assert_eq!(load.state, "over");
    }

    #[test]
    fn moving_an_entry_does_not_clash_with_itself() {
        let r = Rhythm::default();
        let d = monday();
        let mut existing = b(at(d, 840), at(d, 915), "work");
        existing.event_id = Some(7);
        let p = Placement { index: 0, event_id: Some(7), start: at(d, 870), end: at(d, 945), work: true, title: "x".into() };
        assert!(validate(&[p], &[existing], &r, d).iter().all(|x| x.severity != "error"));
    }

    #[test]
    fn non_working_days_and_the_past() {
        let r = Rhythm::default();
        let sunday = monday() - DAY;
        let p = Placement { index: 0, event_id: None, start: at(sunday, 600), end: at(sunday, 660), work: true, title: "x".into() };
        let v = validate(&[p], &[], &r, monday());
        assert!(v.iter().any(|x| x.message.contains("non travaillé")) && v.iter().any(|x| x.message.contains("passé")), "{v:?}");
    }

    #[test]
    fn cancelled_or_unregistered_sessions_are_not_busy_time() {
        let item = |title: &str, status: Option<&str>, cancelled: bool| crate::mydata::AgendaItem { kind: "activity", title: title.into(), day: "2026-03-02".into(), start: Some("2026-03-02T09:00:00Z".into()), end: Some("2026-03-02T10:00:00Z".into()), module: None, detail: None, mine: true, mandatory: false, exam: false, repo_path: None, until: None, status: status.map(str::to_string), event_id: None, project_key: None, account: "student", room: None, cancelled, changed: None, feed: true };
        let agenda = [item("Kept", Some("registered"), false), item("Cancelled", Some("registered"), true), item("Not mine", Some("not_registered"), false)];
        let busy = busy_from(&[], &agenda);
        assert_eq!(busy.iter().map(|b| b.title.as_str()).collect::<Vec<_>>(), ["Kept"]);
    }
}
