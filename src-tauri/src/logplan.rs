//! The personal logtime plan: which days the student is expected on campus, how many hours a
//! week, per-day goals, dated periods, one-off exceptions and planned absences.
//!
//! It never changes what MY Epitech reports: the official figure (`done`) always comes from
//! the site, the plan only says how a *personal* goal is spread over the days that remain.
//! It lives in the interface preferences (`ui_prefs["logtime.plan"]`), next to `plan.prefs`.
//!
//! Single source of truth for presence: when a plan is saved, the Artix planner
//! (`schedule::Rhythm`) and the planning screens take their working days and absences from it
//! (see `Rhythm::load`); without a plan, `plan.prefs.workDays` stays in charge.
//!
//! Weekdays are numbered 0 = Monday … 6 = Sunday here (like `logtime::Week::days`).

use chrono::{Datelike, Duration, NaiveDate};
use rusqlite::Connection;
use serde::{Deserialize, Serialize};

use crate::error::{AppError, Result};

/// Epitech's weekly goal, the default of a new plan.
pub const WEEK_HOURS: f64 = 30.0;
const KEY: &str = "logtime.plan";
const HOUR: f64 = 3600.0;
/// Below this gap (15 minutes) nobody is ahead or late.
const TOLERANCE: f64 = 900.0;
const MAX_ITEMS: usize = 60;

fn parse(d: &str) -> Option<NaiveDate> {
    NaiveDate::parse_from_str(d, "%Y-%m-%d").ok()
}

fn iso(d: NaiveDate) -> String {
    d.format("%Y-%m-%d").to_string()
}

pub fn monday(d: NaiveDate) -> NaiveDate {
    d - Duration::days(d.weekday().num_days_from_monday() as i64)
}

/// Dates `from..=to` (`YYYY-MM-DD`) during which another goal or other days apply.
#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Default)]
#[serde(rename_all = "camelCase", default)]
pub struct Period {
    pub from: String,
    pub to: String,
    /// Active days in the period (0 = Monday); `None` keeps the plan's own.
    pub days: Option<Vec<u32>>,
    /// Weekly goal in the period; `None` keeps the plan's own.
    pub week_goal_hours: Option<f64>,
    pub label: Option<String>,
}

/// One date: a rest day, or another goal (which also makes a rest day an active one).
#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Default)]
#[serde(rename_all = "camelCase", default)]
pub struct Exception {
    pub date: String,
    pub rest: bool,
    pub goal_hours: Option<f64>,
}

/// A planned absence: nothing is due, and the weekly goal shrinks by those days.
#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Default)]
#[serde(rename_all = "camelCase", default)]
pub struct Vacation {
    pub from: String,
    pub to: String,
    pub label: Option<String>,
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq)]
#[serde(rename_all = "camelCase", default)]
pub struct LogtimePlan {
    /// Active days; the others are rest days.
    pub days: Vec<u32>,
    pub week_goal_hours: f64,
    /// Optional goal per weekday (7 values, 0 = Monday): used as weights to spread the week.
    pub day_goal_hours: Vec<Option<f64>>,
    pub periods: Vec<Period>,
    pub exceptions: Vec<Exception>,
    pub vacations: Vec<Vacation>,
}

impl Default for LogtimePlan {
    fn default() -> Self {
        LogtimePlan { days: vec![0, 1, 2, 3, 4], week_goal_hours: WEEK_HOURS, day_goal_hours: vec![None; 7], periods: vec![], exceptions: vec![], vacations: vec![] }
    }
}

/// What a date is, in this plan.
#[derive(Debug, Clone, Copy, Serialize, PartialEq, Eq)]
#[serde(rename_all = "snake_case")]
pub enum Kind {
    /// Something is due.
    Work,
    /// Not an active day: nothing is due.
    Rest,
    /// A rest day chosen for this date only.
    Off,
    /// A planned absence.
    Vacation,
}

fn hours(v: f64, max: f64) -> Option<f64> {
    (v.is_finite() && v > 0.0).then(|| (v.min(max) * 4.0).round() / 4.0).filter(|h| *h > 0.0)
}

fn clean_days(d: &[u32]) -> Vec<u32> {
    let mut v: Vec<u32> = d.iter().copied().filter(|x| *x < 7).collect();
    v.sort_unstable();
    v.dedup();
    v
}

fn clean_label(l: &Option<String>) -> Option<String> {
    l.as_ref().map(|s| s.trim().chars().take(40).collect::<String>()).filter(|s| !s.is_empty())
}

impl LogtimePlan {
    /// Brings anything stored or received back to a safe shape: valid dates, bounded hours,
    /// bounded lists.
    pub fn sanitized(mut self) -> Self {
        self.days = clean_days(&self.days);
        self.week_goal_hours = if self.week_goal_hours.is_finite() { (self.week_goal_hours.clamp(0.0, 70.0) * 4.0).round() / 4.0 } else { WEEK_HOURS };
        self.day_goal_hours.resize(7, None);
        self.day_goal_hours.truncate(7);
        self.day_goal_hours = self.day_goal_hours.iter().map(|g| g.and_then(|g| hours(g, 16.0))).collect();
        let range = |from: &str, to: &str| -> Option<(String, String)> {
            let (a, b) = (parse(from)?, parse(to)?);
            Some(if a <= b { (iso(a), iso(b)) } else { (iso(b), iso(a)) })
        };
        self.periods = self
            .periods
            .iter()
            .filter_map(|p| {
                let (from, to) = range(&p.from, &p.to)?;
                Some(Period { from, to, days: p.days.as_deref().map(clean_days), week_goal_hours: p.week_goal_hours.filter(|g| g.is_finite()).map(|g| (g.clamp(0.0, 70.0) * 4.0).round() / 4.0), label: clean_label(&p.label) })
            })
            .take(MAX_ITEMS)
            .collect();
        self.periods.sort_by(|a, b| a.from.cmp(&b.from));
        let mut ex: Vec<Exception> = Vec::new();
        for e in &self.exceptions {
            let Some(d) = parse(&e.date) else { continue };
            let goal_hours = if e.rest { None } else { e.goal_hours.and_then(|g| hours(g, 16.0)) };
            if !e.rest && goal_hours.is_none() {
                continue;
            }
            ex.retain(|x| x.date != iso(d));
            ex.push(Exception { date: iso(d), rest: e.rest, goal_hours });
        }
        ex.sort_by(|a, b| a.date.cmp(&b.date));
        ex.truncate(MAX_ITEMS);
        self.exceptions = ex;
        self.vacations = self.vacations.iter().filter_map(|v| range(&v.from, &v.to).map(|(from, to)| Vacation { from, to, label: clean_label(&v.label) })).take(MAX_ITEMS).collect();
        self.vacations.sort_by(|a, b| a.from.cmp(&b.from));
        self
    }

    /// Days and weekly goal in force on a date: the last period covering it, else the plan's.
    fn config(&self, d: NaiveDate) -> (Vec<u32>, f64) {
        let key = iso(d);
        match self.periods.iter().rev().find(|p| p.from <= key && key <= p.to) {
            Some(p) => (p.days.clone().unwrap_or_else(|| self.days.clone()), p.week_goal_hours.unwrap_or(self.week_goal_hours)),
            None => (self.days.clone(), self.week_goal_hours),
        }
    }

    fn exception(&self, d: NaiveDate) -> Option<&Exception> {
        let key = iso(d);
        self.exceptions.iter().find(|e| e.date == key)
    }

    pub fn on_vacation(&self, d: NaiveDate) -> bool {
        let key = iso(d);
        self.vacations.iter().any(|v| v.from <= key && key <= v.to)
    }

    pub fn kind(&self, d: NaiveDate) -> Kind {
        if self.on_vacation(d) {
            return Kind::Vacation;
        }
        if let Some(e) = self.exception(d) {
            return if e.rest { Kind::Off } else { Kind::Work };
        }
        if self.config(d).0.contains(&d.weekday().num_days_from_monday()) {
            Kind::Work
        } else {
            Kind::Rest
        }
    }

    /// Whether something is due that day (an active day, not a rest day or an absence).
    pub fn is_work_day(&self, d: NaiveDate) -> bool {
        self.kind(d) == Kind::Work
    }

    /// Seconds the plan sets for a date before any redistribution: the weekly goal spread over
    /// the active days, by their goals when there are some. A rest exception keeps its share
    /// (it moves to other days); an absence has none.
    fn share(&self, d: NaiveDate) -> f64 {
        if self.on_vacation(d) {
            return 0.0;
        }
        if let Some(g) = self.exception(d).and_then(|e| (!e.rest).then_some(e.goal_hours).flatten()) {
            return g * HOUR;
        }
        let (days, goal) = self.config(d);
        let wd = d.weekday().num_days_from_monday();
        if !days.contains(&wd) {
            return 0.0;
        }
        let given: Vec<f64> = days.iter().filter_map(|k| self.day_goal_hours[*k as usize]).collect();
        let mean = if given.is_empty() { 1.0 } else { given.iter().sum::<f64>() / given.len() as f64 };
        let weight = |k: u32| self.day_goal_hours[k as usize].unwrap_or(mean);
        let total: f64 = days.iter().map(|k| weight(*k)).sum();
        if total <= 0.0 {
            0.0
        } else {
            goal * HOUR * weight(wd) / total
        }
    }

    /// Absences that are not over at `today`, for Artix and the planner's summary.
    pub fn upcoming_vacations(&self, today: NaiveDate) -> Vec<&Vacation> {
        let key = iso(today);
        self.vacations.iter().filter(|v| v.to >= key).collect()
    }

    pub fn load(conn: &Connection) -> Option<LogtimePlan> {
        let prefs: serde_json::Value = crate::db::get_setting(conn, "ui_prefs").ok().flatten().and_then(|v| serde_json::from_str(&v).ok())?;
        let stored = prefs.get(KEY).filter(|v| v.is_object())?;
        serde_json::from_value::<LogtimePlan>(stored.clone()).ok().map(LogtimePlan::sanitized)
    }

    /// Saves the plan (after sanitizing) without touching the other preferences.
    pub fn save(conn: &Connection, plan: LogtimePlan) -> Result<LogtimePlan> {
        let plan = plan.sanitized();
        let mut prefs: serde_json::Value = crate::db::get_setting(conn, "ui_prefs").ok().flatten().and_then(|v| serde_json::from_str(&v).ok()).filter(|v: &serde_json::Value| v.is_object()).unwrap_or_else(|| serde_json::json!({}));
        prefs[KEY] = serde_json::to_value(&plan).map_err(|e| AppError::new("invalid_prefs", e.to_string()))?;
        let text = prefs.to_string();
        if text.len() > 16 * 1024 {
            return Err(AppError::new("invalid_prefs", "Les préférences sont trop volumineuses."));
        }
        crate::db::set_setting(conn, "ui_prefs", &text)?;
        Ok(plan)
    }
}

/// How the week stands against the plan.
#[derive(Debug, Clone, Copy, Serialize, PartialEq, Eq, Default)]
#[serde(rename_all = "snake_case")]
pub enum Pace {
    Ahead,
    OnTrack,
    Behind,
    /// Nothing is due this week.
    #[default]
    None,
}

#[derive(Debug, Clone, Serialize, PartialEq)]
#[serde(rename_all = "camelCase")]
pub struct DayPlan {
    pub date: String,
    /// 0 = Monday.
    pub weekday: u32,
    pub kind: Kind,
    /// Something is due that day.
    pub due: bool,
    /// Official, from MY Epitech (seconds).
    pub done: f64,
    /// Seconds expected: what was planned for a past day, what is left to spread for today
    /// (what is done already, plus what remains) and for the days ahead.
    pub expected: f64,
    /// A past active day under its share, while the week's goal is not reached.
    pub late: bool,
    pub today: bool,
    pub future: bool,
    /// The date has its own exception.
    pub exception: bool,
    /// The date is in a period that changes the plan.
    pub period: bool,
}

#[derive(Debug, Clone, Serialize, PartialEq, Default)]
#[serde(rename_all = "camelCase")]
pub struct WeekPlan {
    pub start: String,
    pub end: String,
    /// Official: what MY Epitech counted this week, rest days included (seconds).
    pub done_seconds: f64,
    /// The personal goal of the week, absences taken out (seconds).
    pub goal_seconds: f64,
    pub remaining_seconds: f64,
    pub reached: bool,
    /// Every day of the week is a rest day or an absence: nothing is due.
    pub all_off: bool,
    /// Planned up to the end of yesterday, and up to the end of today.
    pub expected_before_today: f64,
    pub expected_through_today: f64,
    /// Done minus planned up to yesterday (negative = behind).
    pub delta_seconds: f64,
    pub pace: Pace,
    /// What is still to do today, and the active days left (today included).
    pub today_left_seconds: f64,
    pub days_left: u32,
    /// Something remains but no active day is left to take it.
    pub unallocated: bool,
    pub days: Vec<DayPlan>,
}

/// Spreads the week's goal over its days and what remains over the days that are left.
/// Pure: `done_by_day` (7 values, Monday first, seconds) is what MY Epitech reported.
pub fn plan_week(plan: &LogtimePlan, done_by_day: &[f64], today: NaiveDate) -> WeekPlan {
    let mon = monday(today);
    let dates: Vec<NaiveDate> = (0..7).map(|i| mon + Duration::days(i)).collect();
    let t = today.weekday().num_days_from_monday() as usize;
    let done: Vec<f64> = (0..7).map(|i| done_by_day.get(i).copied().filter(|v| v.is_finite()).unwrap_or(0.0).max(0.0)).collect();
    let kinds: Vec<Kind> = dates.iter().map(|d| plan.kind(*d)).collect();
    let due: Vec<bool> = kinds.iter().map(|k| *k == Kind::Work).collect();
    let shares: Vec<f64> = dates.iter().map(|d| plan.share(*d)).collect();
    let n_due = due.iter().filter(|d| **d).count();
    let all_off = n_due == 0;
    // The goal counts every share of the week but absences'; a rest exception only moves its share.
    let goal = if all_off { 0.0 } else { shares.iter().sum() };
    let due_shares: f64 = (0..7).filter(|i| due[*i]).map(|i| shares[i]).sum();
    let weight = |i: usize| if due_shares > 0.0 { shares[i] } else { 1.0 };
    // What was planned for each active day, the goal re-scaled over the days that are due.
    let planned: Vec<f64> = (0..7).map(|i| if !due[i] { 0.0 } else if due_shares > 0.0 { goal * shares[i] / due_shares } else { goal / n_due as f64 }).collect();
    let done_total: f64 = done.iter().sum();
    let remaining = (goal - done_total).max(0.0);
    let reached = goal > 0.0 && done_total >= goal;
    let ahead_days: Vec<usize> = (t..7).filter(|i| due[*i]).collect();
    let ahead_weight: f64 = ahead_days.iter().map(|i| weight(*i)).sum();
    let spread = |i: usize| if remaining > 0.0 && ahead_weight > 0.0 && ahead_days.contains(&i) { remaining * weight(i) / ahead_weight } else { 0.0 };
    let before: f64 = (0..t).map(|i| planned[i]).sum();
    let through = before + planned[t];
    let pace = if all_off || goal <= 0.0 {
        Pace::None
    } else if done_total < before - TOLERANCE {
        Pace::Behind
    } else if done_total > through + TOLERANCE {
        Pace::Ahead
    } else {
        Pace::OnTrack
    };
    let days = (0..7)
        .map(|i| {
            let expected = if i < t { planned[i] } else if i == t && due[i] { done[i] + spread(i) } else { spread(i) };
            DayPlan {
                date: iso(dates[i]),
                weekday: i as u32,
                kind: kinds[i],
                due: due[i],
                done: done[i],
                expected,
                late: due[i] && i < t && !reached && done[i] < planned[i] - TOLERANCE,
                today: i == t,
                future: i > t,
                exception: plan.exception(dates[i]).is_some(),
                period: {
                    let key = iso(dates[i]);
                    plan.periods.iter().any(|p| p.from <= key && key <= p.to)
                },
            }
        })
        .collect();
    WeekPlan {
        start: iso(mon),
        end: iso(mon + Duration::days(6)),
        done_seconds: done_total,
        goal_seconds: goal,
        remaining_seconds: remaining,
        reached,
        all_off,
        expected_before_today: before,
        expected_through_today: through,
        delta_seconds: done_total - before,
        pace,
        today_left_seconds: spread(t),
        days_left: ahead_days.len() as u32,
        unallocated: remaining > 0.0 && ahead_days.is_empty(),
        days,
    }
}

/// The week as Artix reads it: French keys, hours, nothing but figures and dates.
pub fn artix_json(plan: &LogtimePlan, week: &WeekPlan, today: NaiveDate) -> serde_json::Value {
    use serde_json::json;
    let h = |s: f64| (s / HOUR * 100.0).round() / 100.0;
    const NAMES: [&str; 7] = ["lundi", "mardi", "mercredi", "jeudi", "vendredi", "samedi", "dimanche"];
    let days: Vec<_> = week
        .days
        .iter()
        .map(|d| {
            json!({
                "jour": NAMES[d.weekday as usize], "date": d.date,
                "statut": match d.kind { Kind::Work => "actif", Kind::Rest => "repos", Kind::Off => "repos exceptionnel", Kind::Vacation => "vacances" },
                "faitH": h(d.done), "attenduH": h(d.expected), "enRetard": d.late, "aujourdhui": d.today,
            })
        })
        .collect();
    json!({
        "source": "Le fait vient de MY Epitech (officiel) ; l'objectif et la répartition sont un suivi personnel de l'utilisateur, jamais une exigence d'Epitech.",
        "semaine": {"du": week.start, "au": week.end},
        "faitOfficielH": h(week.done_seconds),
        "objectifEpitechH": WEEK_HOURS,
        "objectifPersonnelH": h(week.goal_seconds),
        "resteH": h(week.remaining_seconds),
        "atteint": week.reached,
        "semaineEntierementLibre": week.all_off,
        "rythme": match week.pace { Pace::Ahead => "en avance", Pace::OnTrack => "dans les temps", Pace::Behind => "en retard", Pace::None => "rien à faire" },
        "ecartH": h(week.delta_seconds),
        "resteAujourdhuiH": h(week.today_left_seconds),
        "joursActifsRestants": week.days_left,
        "heuresSansJourPrevu": week.unallocated,
        "jours": days,
        "joursActifsHabituels": plan.days.iter().map(|d| NAMES[*d as usize]).collect::<Vec<_>>(),
        "vacancesPrevues": plan.upcoming_vacations(today).iter().map(|v| json!({"du": v.from, "au": v.to, "nom": v.label})).collect::<Vec<_>>(),
        "exceptions": plan.exceptions.iter().filter(|e| e.date >= iso(today)).map(|e| json!({"date": e.date, "repos": e.rest, "objectifH": e.goal_hours})).collect::<Vec<_>>(),
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    const H: f64 = 3600.0;

    fn date(s: &str) -> NaiveDate {
        parse(s).unwrap()
    }

    /// Hours per weekday, Monday first, as seconds.
    fn done(h: [f64; 7]) -> Vec<f64> {
        h.iter().map(|x| x * H).collect()
    }

    fn near(a: f64, b: f64) -> bool {
        (a - b).abs() < 1.0
    }

    // 2026-11-23 is a Monday.
    #[test]
    fn monday_to_friday_for_thirty_hours() {
        let w = plan_week(&LogtimePlan::default(), &done([0.0; 7]), date("2026-11-23"));
        assert_eq!((w.start.as_str(), w.end.as_str()), ("2026-11-23", "2026-11-29"));
        assert!(near(w.goal_seconds, 30.0 * H) && near(w.remaining_seconds, 30.0 * H));
        assert!(near(w.today_left_seconds, 6.0 * H) && w.days_left == 5);
        assert!((0..5).all(|i| near(w.days[i].expected, 6.0 * H) && w.days[i].due));
        assert!((5..7).all(|i| w.days[i].expected == 0.0 && !w.days[i].due && w.days[i].kind == Kind::Rest));
        assert_eq!(w.pace, Pace::OnTrack);
    }

    #[test]
    fn a_worked_saturday_counts_and_is_never_late() {
        // Sunday evening: 5 h Monday to Friday and 3 h on Saturday.
        let w = plan_week(&LogtimePlan::default(), &done([5.0, 5.0, 5.0, 5.0, 5.0, 3.0, 0.0]), date("2026-11-29"));
        assert!(near(w.done_seconds, 28.0 * H) && near(w.remaining_seconds, 2.0 * H));
        let sat = &w.days[5];
        assert!(!sat.late && !sat.due && sat.kind == Kind::Rest && sat.done == 3.0 * H);
        assert!(w.days[6].expected == 0.0 && w.unallocated && w.days_left == 0, "nothing left to take the 2 h");
        assert_eq!(w.pace, Pace::Behind);
        // The 3 h of Saturday do bring the week closer to the goal.
        let without = plan_week(&LogtimePlan::default(), &done([5.0, 5.0, 5.0, 5.0, 5.0, 0.0, 0.0]), date("2026-11-29"));
        assert!(near(without.remaining_seconds - w.remaining_seconds, 3.0 * H));
    }

    #[test]
    fn a_worked_sunday_lowers_what_is_left_and_is_never_late() {
        let w = plan_week(&LogtimePlan::default(), &done([6.0, 6.0, 6.0, 6.0, 6.0, 0.0, 2.0]), date("2026-11-29"));
        assert!(w.reached && near(w.remaining_seconds, 0.0));
        assert!(w.days.iter().all(|d| !d.late));
        assert_eq!(w.days[6].kind, Kind::Rest);
        assert_eq!(w.pace, Pace::Ahead);
    }

    #[test]
    fn an_early_lead_lightens_the_days_left() {
        // Tuesday morning: 14 h done on a first day planned for 6.
        let w = plan_week(&LogtimePlan::default(), &done([14.0, 0.0, 0.0, 0.0, 0.0, 0.0, 0.0]), date("2026-11-24"));
        assert_eq!(w.pace, Pace::Ahead);
        assert!(near(w.delta_seconds, 8.0 * H));
        // 16 h left over Tuesday to Friday.
        assert!(near(w.today_left_seconds, 4.0 * H) && w.days_left == 4);
        assert!(near(w.days[0].expected, 6.0 * H), "a past day keeps what was planned");
        assert!(!w.days[0].late);
        assert!(near(w.days[4].expected, 4.0 * H));
    }

    #[test]
    fn being_late_is_spread_over_what_is_left() {
        // Thursday: only 6 h done; 18 h were planned up to Wednesday.
        let w = plan_week(&LogtimePlan::default(), &done([2.0, 2.0, 2.0, 0.0, 0.0, 0.0, 0.0]), date("2026-11-26"));
        assert_eq!(w.pace, Pace::Behind);
        assert!(near(w.delta_seconds, -12.0 * H));
        assert!(near(w.today_left_seconds, 12.0 * H) && w.days_left == 2);
        assert!(w.days[0].late && w.days[1].late && w.days[2].late);
        assert!(!w.days[3].late && !w.days[4].late, "today and the future are not late");
        assert!(!w.days[5].late && !w.days[6].late);
    }

    #[test]
    fn a_small_gap_is_still_on_track() {
        let w = plan_week(&LogtimePlan::default(), &done([5.9, 0.0, 0.0, 0.0, 0.0, 0.0, 0.0]), date("2026-11-24"));
        assert_eq!(w.pace, Pace::OnTrack);
        assert!(!w.days[0].late);
    }

    #[test]
    fn a_rest_exception_moves_its_hours_to_the_other_days() {
        let plan = LogtimePlan { exceptions: vec![Exception { date: "2026-11-25".into(), rest: true, goal_hours: None }], ..Default::default() };
        let w = plan_week(&plan, &done([0.0; 7]), date("2026-11-23"));
        assert_eq!(w.days[2].kind, Kind::Off);
        assert!(w.days[2].expected == 0.0 && !w.days[2].late && !w.days[2].due);
        assert!(near(w.goal_seconds, 30.0 * H), "the goal stays");
        assert!(near(w.days[0].expected, 7.5 * H) && near(w.days[4].expected, 7.5 * H));
        // Even Thursday, nothing is late on the day off.
        let thu = plan_week(&plan, &done([7.5, 7.5, 0.0, 0.0, 0.0, 0.0, 0.0]), date("2026-11-26"));
        assert!(!thu.days[2].late);
        assert_eq!(thu.pace, Pace::OnTrack);
    }

    #[test]
    fn an_exception_goal_makes_a_rest_day_active() {
        let plan = LogtimePlan { exceptions: vec![Exception { date: "2026-11-28".into(), rest: false, goal_hours: Some(4.0) }], ..Default::default() };
        let w = plan_week(&plan, &done([0.0; 7]), date("2026-11-23"));
        assert_eq!(w.days[5].kind, Kind::Work);
        assert!(near(w.goal_seconds, 34.0 * H));
        assert!(w.days[5].exception && near(w.days[5].expected, 4.0 * H * 34.0 / 34.0));
        // Saturday late if nothing was done by Sunday; Monday to Friday keep their share.
        let sun = plan_week(&plan, &done([3.0, 3.0, 3.0, 3.0, 3.0, 0.0, 0.0]), date("2026-11-29"));
        assert!(sun.days[5].late);
    }

    #[test]
    fn vacations_in_the_middle_of_the_week_lower_the_goal() {
        let plan = LogtimePlan { vacations: vec![Vacation { from: "2026-11-25".into(), to: "2026-11-26".into(), label: Some("Famille".into()) }], ..Default::default() };
        let w = plan_week(&plan, &done([0.0; 7]), date("2026-11-23"));
        assert!(near(w.goal_seconds, 18.0 * H), "three days of 6 h");
        assert!(w.days[2].kind == Kind::Vacation && w.days[3].kind == Kind::Vacation);
        assert!(w.days[2].expected == 0.0 && !w.days[2].late);
        let fri = plan_week(&plan, &done([6.0, 6.0, 0.0, 0.0, 0.0, 0.0, 0.0]), date("2026-11-27"));
        assert!(!fri.days[2].late && !fri.days[3].late);
        assert!(near(fri.today_left_seconds, 6.0 * H) && fri.days_left == 1);
        assert_eq!(fri.pace, Pace::OnTrack);
    }

    #[test]
    fn a_week_entirely_on_vacation_owes_nothing() {
        let plan = LogtimePlan { vacations: vec![Vacation { from: "2026-11-20".into(), to: "2026-12-06".into(), label: None }], ..Default::default() };
        let w = plan_week(&plan, &done([0.0; 7]), date("2026-11-26"));
        assert!(w.all_off && w.goal_seconds == 0.0 && w.remaining_seconds == 0.0);
        assert_eq!(w.pace, Pace::None);
        assert!(w.days.iter().all(|d| !d.late && !d.due && d.expected == 0.0));
        assert_eq!(w.today_left_seconds, 0.0);
        assert!(!w.unallocated && !w.reached);
        // Hours done anyway are still reported.
        let any = plan_week(&plan, &done([0.0, 0.0, 0.0, 2.0, 0.0, 0.0, 0.0]), date("2026-11-26"));
        assert!(near(any.done_seconds, 2.0 * H) && any.pace == Pace::None);
    }

    #[test]
    fn a_period_starting_mid_week_applies_from_that_day() {
        // From Wednesday: 15 h a week over Monday to Friday, so 3 h a day.
        let plan = LogtimePlan { periods: vec![Period { from: "2026-11-25".into(), to: "2027-01-31".into(), days: None, week_goal_hours: Some(15.0), label: None }], ..Default::default() };
        let w = plan_week(&plan, &done([0.0; 7]), date("2026-11-23"));
        assert!(near(w.days[0].expected, w.days[1].expected) && near(w.days[0].expected * 0.5, w.days[2].expected));
        // Monday and Tuesday at 6 h, Wednesday to Friday at 3 h.
        assert!(near(w.goal_seconds, 21.0 * H));
        assert!(w.days[2].period && w.days[3].period && !w.days[1].period);
        // A period with other days: Tuesday to Thursday only.
        let other = LogtimePlan { periods: vec![Period { from: "2026-11-23".into(), to: "2026-11-29".into(), days: Some(vec![1, 2, 3]), week_goal_hours: Some(18.0), label: None }], ..Default::default() };
        let w = plan_week(&other, &done([0.0; 7]), date("2026-11-23"));
        assert!(w.days[0].kind == Kind::Rest && w.days[4].kind == Kind::Rest);
        assert!(near(w.goal_seconds, 18.0 * H) && near(w.days[1].expected, 6.0 * H));
    }

    #[test]
    fn the_last_period_wins_when_they_overlap() {
        let plan = LogtimePlan {
            periods: vec![
                Period { from: "2026-11-01".into(), to: "2026-12-31".into(), days: None, week_goal_hours: Some(20.0), label: None },
                Period { from: "2026-11-20".into(), to: "2026-11-30".into(), days: None, week_goal_hours: Some(10.0), label: None },
            ],
            ..Default::default()
        }
        .sanitized();
        assert!(near(plan_week(&plan, &done([0.0; 7]), date("2026-11-23")).goal_seconds, 10.0 * H));
        assert!(near(plan_week(&plan, &done([0.0; 7]), date("2026-12-07")).goal_seconds, 20.0 * H));
    }

    #[test]
    fn day_goals_weight_the_split() {
        let plan = LogtimePlan { day_goal_hours: vec![Some(8.0), Some(8.0), Some(8.0), Some(3.0), Some(3.0), None, None], ..Default::default() };
        let w = plan_week(&plan, &done([0.0; 7]), date("2026-11-23"));
        let e: Vec<f64> = w.days.iter().map(|d| d.expected / H).collect();
        assert!((e[0] - 8.0).abs() < 0.01 && (e[3] - 3.0).abs() < 0.01 && e[5] == 0.0);
        // Wednesday, 8 h done on Monday only: 22 h left over Wednesday (8), Thursday (3), Friday (3) and Tuesday is past.
        let w = plan_week(&plan, &done([8.0, 0.0, 0.0, 0.0, 0.0, 0.0, 0.0]), date("2026-11-25"));
        assert!(w.days[1].late);
        let left = 22.0;
        assert!((w.today_left_seconds / H - left * 8.0 / 14.0).abs() < 0.01);
        assert!((w.days[4].expected / H - left * 3.0 / 14.0).abs() < 0.01);
    }

    #[test]
    fn day_goals_that_do_not_sum_to_the_week_are_scaled() {
        let plan = LogtimePlan { day_goal_hours: vec![Some(4.0), None, None, None, Some(2.0), None, None], ..Default::default() };
        // Missing goals take the mean of the given ones (3 h): 4+3+3+3+2 = 15, scaled to 30.
        let w = plan_week(&plan, &done([0.0; 7]), date("2026-11-23"));
        assert!(near(w.days[0].expected, 8.0 * H) && near(w.days[1].expected, 6.0 * H) && near(w.days[4].expected, 4.0 * H));
    }

    #[test]
    fn the_year_change_stays_in_one_week() {
        // 2027-01-01 is a Friday: the week runs from 2026-12-28 to 2027-01-03.
        let plan = LogtimePlan { vacations: vec![Vacation { from: "2026-12-31".into(), to: "2027-01-01".into(), label: None }], ..Default::default() };
        let w = plan_week(&plan, &done([6.0, 6.0, 6.0, 0.0, 0.0, 0.0, 0.0]), date("2027-01-01"));
        assert_eq!((w.start.as_str(), w.end.as_str()), ("2026-12-28", "2027-01-03"));
        assert_eq!(w.days[3].date, "2026-12-31");
        assert_eq!(w.days[4].date, "2027-01-01");
        assert!(w.days[3].kind == Kind::Vacation && w.days[4].kind == Kind::Vacation);
        assert!(near(w.goal_seconds, 18.0 * H) && w.reached && w.pace == Pace::OnTrack);
        // A period crossing the year applies on both sides.
        let p = LogtimePlan { periods: vec![Period { from: "2026-12-29".into(), to: "2027-01-05".into(), days: None, week_goal_hours: Some(10.0), label: None }], ..Default::default() };
        assert_eq!(p.config(date("2026-12-30")).1, 10.0);
        assert_eq!(p.config(date("2027-01-04")).1, 10.0);
        assert_eq!(p.config(date("2027-01-06")).1, 30.0);
    }

    #[test]
    fn the_goal_reached_leaves_nothing_to_do() {
        let w = plan_week(&LogtimePlan::default(), &done([8.0, 8.0, 8.0, 6.0, 0.0, 0.0, 0.0]), date("2026-11-27"));
        assert!(w.reached && w.remaining_seconds == 0.0 && w.today_left_seconds == 0.0);
        assert!(w.days.iter().all(|d| !d.late));
    }

    #[test]
    fn a_rest_day_today_leaves_the_hours_to_the_days_ahead() {
        // Saturday of a plan that has Saturday off: nothing today, nothing late.
        let w = plan_week(&LogtimePlan::default(), &done([6.0, 6.0, 6.0, 6.0, 0.0, 0.0, 0.0]), date("2026-11-28"));
        assert!(w.today_left_seconds == 0.0 && w.unallocated);
        assert!(w.days[4].late, "Friday was due and empty");
        assert!(!w.days[5].late && w.days[5].today);
    }

    #[test]
    fn a_plan_without_active_days_owes_nothing() {
        let plan = LogtimePlan { days: vec![], ..Default::default() };
        let w = plan_week(&plan, &done([1.0; 7]), date("2026-11-25"));
        assert!(w.all_off && w.pace == Pace::None && w.goal_seconds == 0.0);
    }

    #[test]
    fn sanitizing_bounds_everything() {
        let plan = LogtimePlan {
            days: vec![6, 6, 9, 0],
            week_goal_hours: f64::NAN,
            day_goal_hours: vec![Some(-3.0), Some(99.0), Some(f64::INFINITY)],
            periods: vec![Period { from: "2026-12-10".into(), to: "2026-12-01".into(), days: Some(vec![8, 2]), week_goal_hours: Some(500.0), label: Some("  ".into()) }, Period { from: "nope".into(), ..Default::default() }],
            exceptions: vec![
                Exception { date: "2026-11-25".into(), rest: false, goal_hours: Some(3.0) },
                Exception { date: "2026-11-25".into(), rest: true, goal_hours: Some(3.0) },
                Exception { date: "2026-11-26".into(), rest: false, goal_hours: None },
                Exception { date: "x".into(), rest: true, goal_hours: None },
            ],
            vacations: (0..100).map(|i| Vacation { from: format!("2026-01-{:02}", i % 28 + 1), to: "2026-01-02".into(), label: Some("é".repeat(100)) }).collect(),
        }
        .sanitized();
        assert_eq!(plan.days, vec![0, 6]);
        assert_eq!(plan.week_goal_hours, 30.0);
        assert_eq!(plan.day_goal_hours.len(), 7);
        assert_eq!(plan.day_goal_hours[0], None);
        assert_eq!(plan.day_goal_hours[1], Some(16.0));
        assert_eq!(plan.day_goal_hours[2], None);
        assert_eq!(plan.periods.len(), 1);
        assert_eq!((plan.periods[0].from.as_str(), plan.periods[0].to.as_str()), ("2026-12-01", "2026-12-10"));
        assert_eq!((plan.periods[0].days.clone(), plan.periods[0].week_goal_hours, plan.periods[0].label.clone()), (Some(vec![2]), Some(70.0), None));
        assert_eq!(plan.exceptions, vec![Exception { date: "2026-11-25".into(), rest: true, goal_hours: None }]);
        assert_eq!(plan.vacations.len(), MAX_ITEMS);
        assert_eq!(plan.vacations[0].label.as_ref().unwrap().chars().count(), 40);
    }

    #[test]
    fn the_plan_is_kept_in_the_preferences_next_to_the_others() {
        let conn = crate::db::open_in_memory().unwrap();
        assert!(LogtimePlan::load(&conn).is_none(), "no plan until one is saved");
        crate::db::set_setting(&conn, "ui_prefs", r#"{"plan.prefs":{"workDays":[1,2]}}"#).unwrap();
        let plan = LogtimePlan { days: vec![1, 2, 3], week_goal_hours: 24.0, ..Default::default() };
        let saved = LogtimePlan::save(&conn, plan).unwrap();
        assert_eq!(LogtimePlan::load(&conn), Some(saved));
        let raw: serde_json::Value = serde_json::from_str(&crate::db::get_setting(&conn, "ui_prefs").unwrap().unwrap()).unwrap();
        assert_eq!(raw["plan.prefs"]["workDays"][1], 2, "the other preferences are untouched");
        // A stored plan with a missing field still reads, with the defaults.
        crate::db::set_setting(&conn, "ui_prefs", r#"{"logtime.plan":{"weekGoalHours":20}}"#).unwrap();
        let p = LogtimePlan::load(&conn).unwrap();
        assert_eq!((p.week_goal_hours, p.days), (20.0, vec![0, 1, 2, 3, 4]));
    }

    #[test]
    fn what_artix_reads_has_figures_and_names_only() {
        let plan = LogtimePlan { vacations: vec![Vacation { from: "2026-12-20".into(), to: "2027-01-03".into(), label: Some("Noël".into()) }], ..Default::default() };
        let today = date("2026-11-25");
        let w = plan_week(&plan, &done([6.0, 3.0, 0.0, 0.0, 0.0, 0.0, 0.0]), today);
        let j = artix_json(&plan, &w, today);
        assert_eq!(j["faitOfficielH"], 9.0);
        assert_eq!(j["objectifPersonnelH"], 30.0);
        assert_eq!(j["rythme"], "en retard");
        assert_eq!(j["jours"][5]["statut"], "repos");
        assert_eq!(j["vacancesPrevues"][0]["nom"], "Noël");
        assert!(j["source"].as_str().unwrap().contains("MY Epitech"));
    }
}
