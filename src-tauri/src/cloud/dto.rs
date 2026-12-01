//! Mobile Sync DTOs: what the phone gets, field by field. Nothing is copied wholesale
//! from a desktop structure: each DTO names its fields (see the `*_FIELDS` lists, checked
//! by the tests), and every free text goes through `Guard::mask`.
//!
//! Never in a DTO: local paths (repositories, files), notes, MY Epitech ids and session
//! ids, links of any kind (ICS, intranet, repositories), tokens, colours, raw sources.
//! Projects and tasks refer to each other with an opaque id (a hash of the local key).

use chrono::{DateTime, Local, NaiveDate, TimeZone};
use serde::Serialize;

use super::guard::Guard;
use crate::hub::Project as HubProject;
use crate::mydata::AgendaItem;
use crate::planner::{PlanEvent, Task, WorkLog};
use crate::projects::BoardItem;

/// Version of the mobile format, so the phone can tell an older copy.
pub const SCHEMA: u8 = 1;
/// Days of agenda sent: from yesterday to 31 days ahead.
pub const AGENDA_BACK_DAYS: i64 = 1;
pub const AGENDA_AHEAD_DAYS: i64 = 31;
pub const MAX_ITEMS: usize = 600;

/// Counts what the guard masked while building a copy.
#[derive(Default)]
pub struct Masker<'a> {
    guard: Option<&'a Guard>,
    pub masked: u32,
}

impl<'a> Masker<'a> {
    pub fn new(guard: &'a Guard) -> Self {
        Masker { guard: Some(guard), masked: 0 }
    }
    fn text(&mut self, s: &str) -> String {
        let s: String = s.chars().filter(|c| !c.is_control()).take(200).collect();
        match self.guard {
            Some(g) => {
                let (out, hit) = g.mask(&s);
                self.masked += hit as u32;
                out
            }
            None => s,
        }
    }
    fn opt(&mut self, s: Option<&str>) -> Option<String> {
        s.filter(|s| !s.trim().is_empty()).map(|s| self.text(s))
    }
}

/// An opaque reference to a local project key (path, `my:<id>`, `hub:<id>`): the phone can
/// link a task to its project without learning the key.
pub fn project_ref(key: &str) -> String {
    let h = super::crypto::sha256(&[b"tekboard-mobile-project\0".as_slice(), key.as_bytes()].concat());
    h[..8].iter().map(|b| format!("{b:02x}")).collect()
}

/// A day string `YYYY-MM-DD` only (anything else is dropped).
fn day(s: Option<&str>) -> Option<String> {
    s.filter(|d| NaiveDate::parse_from_str(d, "%Y-%m-%d").is_ok()).map(str::to_string)
}

/// An RFC 3339 instant only.
fn instant(s: Option<&str>) -> Option<String> {
    s.filter(|d| DateTime::parse_from_rfc3339(d).is_ok()).map(str::to_string)
}

fn rfc3339(ts: i64) -> Option<String> {
    Local.timestamp_opt(ts, 0).single().map(|d| d.to_rfc3339())
}

// ───────────────────────────── agenda ─────────────────────────────

pub const AGENDA_FIELDS: &[&str] = &["schema", "generatedAt", "items"];
pub const AGENDA_ITEM_FIELDS: &[&str] =
    &["kind", "title", "day", "start", "end", "until", "module", "room", "mine", "mandatory", "exam", "cancelled", "done"];

#[derive(Debug, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct MobileAgenda {
    pub schema: u8,
    pub generated_at: i64,
    pub items: Vec<AgendaEntry>,
}

#[derive(Debug, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct AgendaEntry {
    /// `deadline`, `start`, `activity`, `event`, `holiday` (school), or `plan` (your planning).
    pub kind: &'static str,
    pub title: String,
    pub day: String,
    pub start: Option<String>,
    pub end: Option<String>,
    pub until: Option<String>,
    pub module: Option<String>,
    pub room: Option<String>,
    pub mine: bool,
    pub mandatory: bool,
    pub exam: bool,
    pub cancelled: bool,
    pub done: bool,
}

fn school_kind(k: &str) -> Option<&'static str> {
    ["deadline", "start", "activity", "event", "holiday"].into_iter().find(|x| *x == k)
}

pub fn agenda(school: &[AgendaItem], plan: &[PlanEvent], today: NaiveDate, now: i64, m: &mut Masker) -> MobileAgenda {
    let from = today - chrono::Duration::days(AGENDA_BACK_DAYS);
    let to = today + chrono::Duration::days(AGENDA_AHEAD_DAYS);
    let in_window = |d: &str| NaiveDate::parse_from_str(d, "%Y-%m-%d").is_ok_and(|d| d >= from && d <= to);
    let mut items = Vec::new();
    for it in school {
        let Some(kind) = school_kind(it.kind) else { continue };
        if !in_window(&it.day) {
            continue;
        }
        items.push(AgendaEntry {
            kind,
            title: m.text(&it.title),
            day: it.day.clone(),
            start: instant(it.start.as_deref()),
            end: instant(it.end.as_deref()),
            until: day(it.until.as_deref()),
            module: m.opt(it.module.as_deref()),
            room: m.opt(it.room.as_deref()),
            mine: it.mine,
            mandatory: it.mandatory,
            exam: it.exam,
            cancelled: it.cancelled,
            done: false,
        });
    }
    for e in plan {
        let Some(start) = Local.timestamp_opt(e.start, 0).single() else { continue };
        let d = start.date_naive().format("%Y-%m-%d").to_string();
        if !in_window(&d) {
            continue;
        }
        items.push(AgendaEntry {
            kind: "plan",
            title: m.text(&e.title),
            day: d,
            start: (!e.all_day).then(|| rfc3339(e.start)).flatten(),
            end: (!e.all_day).then(|| rfc3339(e.end)).flatten(),
            until: None,
            module: None,
            room: None,
            mine: true,
            mandatory: false,
            exam: false,
            cancelled: false,
            done: e.done,
        });
    }
    items.sort_by(|a, b| (&a.day, &a.start).cmp(&(&b.day, &b.start)));
    items.truncate(MAX_ITEMS);
    MobileAgenda { schema: SCHEMA, generated_at: now, items }
}

// ───────────────────────────── projects ─────────────────────────────

pub const PROJECTS_FIELDS: &[&str] = &["schema", "generatedAt", "school", "hub"];
pub const SCHOOL_PROJECT_FIELDS: &[&str] = &["id", "title", "module", "day", "at", "state", "starts"];
pub const HUB_PROJECT_FIELDS: &[&str] = &["id", "title", "stage"];

#[derive(Debug, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct MobileProjects {
    pub schema: u8,
    pub generated_at: i64,
    pub school: Vec<SchoolProject>,
    pub hub: Vec<HubEntry>,
}

#[derive(Debug, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct SchoolProject {
    pub id: String,
    pub title: String,
    pub module: Option<String>,
    pub day: Option<String>,
    pub at: Option<String>,
    /// `upcoming`, `today`, `overdue` or `unknown`.
    pub state: &'static str,
    pub starts: Option<String>,
}

#[derive(Debug, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct HubEntry {
    pub id: String,
    pub title: String,
    pub stage: String,
}

fn board_state(s: &str) -> &'static str {
    ["upcoming", "today", "overdue"].into_iter().find(|x| *x == s).unwrap_or("unknown")
}

/// The planning key of a board item: its repository, or `my:<id>`.
pub fn board_key(b: &BoardItem) -> Option<String> {
    b.repo_path.clone().or_else(|| b.my_id.map(|i| format!("my:{i}")))
}

pub fn projects(board: &[BoardItem], hub: &[HubProject], now: i64, m: &mut Masker) -> MobileProjects {
    let school = board
        .iter()
        .take(MAX_ITEMS)
        .map(|b| SchoolProject {
            id: board_key(b).map(|k| project_ref(&k)).unwrap_or_default(),
            title: m.text(&b.title),
            module: m.opt(b.module.as_deref()),
            day: day(b.day.as_deref()),
            at: instant(b.at.as_deref()),
            state: board_state(&b.state),
            starts: day(b.starts.as_deref()).or_else(|| instant(b.starts.as_deref())),
        })
        .collect();
    let hub = hub
        .iter()
        .filter(|p| p.stage != "archived")
        .take(MAX_ITEMS)
        .map(|p| HubEntry {
            id: project_ref(&crate::hub::key(p.id)),
            title: m.text(&p.name),
            stage: crate::hub::stage_of(&p.stage).unwrap_or("idea").to_string(),
        })
        .collect();
    MobileProjects { schema: SCHEMA, generated_at: now, school, hub }
}

// ───────────────────────────── tasks ─────────────────────────────

pub const TASKS_FIELDS: &[&str] = &["schema", "generatedAt", "tasks"];
pub const TASK_FIELDS: &[&str] = &["id", "title", "priority", "dueDay", "done", "project", "parent"];

#[derive(Debug, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct MobileTasks {
    pub schema: u8,
    pub generated_at: i64,
    pub tasks: Vec<TaskEntry>,
}

#[derive(Debug, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct TaskEntry {
    pub id: i64,
    pub title: String,
    pub priority: i64,
    pub due_day: Option<String>,
    pub done: bool,
    pub project: Option<String>,
    pub parent: Option<i64>,
}

/// Open tasks, and the ones done in the last 7 days. Ideas, notes and snippets stay home.
pub fn tasks(list: &[Task], now: i64, m: &mut Masker) -> MobileTasks {
    let tasks = list
        .iter()
        .filter(|t| t.kind == "task" && t.done_at.is_none_or(|d| d >= now - 7 * 86_400))
        .take(MAX_ITEMS)
        .map(|t| TaskEntry {
            id: t.id,
            title: m.text(&t.title),
            priority: t.priority.clamp(0, 3),
            due_day: day(t.due_day.as_deref()),
            done: t.done_at.is_some(),
            project: t.project.as_deref().map(project_ref),
            parent: t.parent_id,
        })
        .collect();
    MobileTasks { schema: SCHEMA, generated_at: now, tasks }
}

// ───────────────────────────── stats ─────────────────────────────

pub const STATS_FIELDS: &[&str] = &["schema", "generatedAt", "todayMinutes", "weekMinutes", "tasksDoneWeek", "tasksOpen", "rhythm"];
pub const RHYTHM_FIELDS: &[&str] = &["weekGoalMinutes", "dayMinutes"];

#[derive(Debug, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct MobileStats {
    pub schema: u8,
    pub generated_at: i64,
    /// Time logged since local midnight, and over the last 7 days.
    pub today_minutes: i64,
    pub week_minutes: i64,
    pub tasks_done_week: u32,
    pub tasks_open: u32,
    /// Logtime of the week: the personal goal and the official minutes of each day (Monday first).
    #[serde(skip_serializing_if = "Option::is_none")]
    pub rhythm: Option<MobileRhythm>,
}

#[derive(Debug, Serialize, PartialEq)]
#[serde(rename_all = "camelCase")]
pub struct MobileRhythm {
    pub week_goal_minutes: i64,
    pub day_minutes: Vec<i64>,
}

/// The week's rhythm from the official logtime (MY Epitech) and the personal goal. Nothing when
/// the goal is nil (a week off) or the logtime was never read: the phone then shows no rhythm.
pub fn rhythm(l: &crate::logtime::Logtime) -> Option<MobileRhythm> {
    let w = l.weeks.first()?;
    let goal = (l.week.goal_seconds / 60.0).round() as i64;
    (l.unavailable.is_none() && goal > 0 && w.days.len() == 7).then(|| MobileRhythm { week_goal_minutes: goal, day_minutes: w.days.iter().map(|s| (s / 60.0).round().max(0.0) as i64).collect() })
}

pub fn stats(log: &[WorkLog], list: &[Task], day_start: i64, now: i64, rhythm: Option<MobileRhythm>) -> MobileStats {
    let mins = |from: i64| log.iter().filter(|l| l.started_at >= from && l.started_at <= now).map(|l| l.seconds.max(0)).sum::<i64>() / 60;
    let week = now - 7 * 86_400;
    let only_tasks = list.iter().filter(|t| t.kind == "task");
    MobileStats {
        schema: SCHEMA,
        generated_at: now,
        today_minutes: mins(day_start),
        week_minutes: mins(week),
        tasks_done_week: only_tasks.clone().filter(|t| t.done_at.is_some_and(|d| d >= week)).count() as u32,
        tasks_open: only_tasks.filter(|t| t.done_at.is_none()).count() as u32,
        rhythm,
    }
}

// ───────────────────────────── presence ─────────────────────────────

pub const PRESENCE_FIELDS: &[&str] = &["schema", "generatedAt", "friends"];
pub const FRIEND_FIELDS: &[&str] = &["accountId", "name"];

/// The friends' directory, so the phone can put names on `GET /v1/presence`.
#[derive(Debug, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct MobilePresence {
    pub schema: u8,
    pub generated_at: i64,
    pub friends: Vec<FriendEntry>,
}

#[derive(Debug, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct FriendEntry {
    pub account_id: String,
    pub name: String,
}

pub fn presence(friends: &[(String, String)], now: i64, m: &mut Masker) -> MobilePresence {
    let friends = friends
        .iter()
        .filter(|(id, _)| id.len() == 32 && id.bytes().all(|c| c.is_ascii_hexdigit()))
        .take(MAX_ITEMS)
        .map(|(id, name)| FriendEntry { account_id: id.clone(), name: m.text(name) })
        .collect();
    MobilePresence { schema: SCHEMA, generated_at: now, friends }
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::Value;

    const NOW: i64 = 1_796_000_000; // 2026-11-29
    const HOME: &str = "/home/alice";
    const MY: &str = "eyJhbGciOiJIUzI1NiJ9.eyJsb2dpbiI6ImZha2UifQ.FAKEsignatureFORtestsONLY0123";

    fn guard() -> Guard {
        Guard::new(&[MY.to_string()], &[crate::calfeed::tests::LINK.to_string()], Some(HOME))
    }

    fn today() -> NaiveDate {
        Local.timestamp_opt(NOW, 0).unwrap().date_naive()
    }

    fn d(offset: i64) -> String {
        (today() + chrono::Duration::days(offset)).format("%Y-%m-%d").to_string()
    }

    /// A school item with every field filled, the forbidden ones with secrets.
    fn school_item(title: &str, offset: i64) -> AgendaItem {
        AgendaItem {
            kind: "deadline",
            title: title.into(),
            day: d(offset),
            start: Some("2026-11-30T09:00:00+01:00".into()),
            end: Some("not a date".into()),
            module: Some("G-CPE-100".into()),
            detail: Some(format!("autologin {}", crate::calfeed::tests::LINK)),
            mine: true,
            mandatory: true,
            exam: false,
            repo_path: Some(format!("{HOME}/delivery/my_printf")),
            until: None,
            status: Some("registered".into()),
            event_id: Some(424242),
            project_key: Some(format!("{HOME}/delivery/my_printf")),
            account: "student",
            room: Some("Amphi 4".into()),
            cancelled: false,
            changed: Some("moved".into()),
            feed: true,
        }
    }

    fn board_item() -> BoardItem {
        BoardItem {
            title: "my_printf".into(),
            module: Some("G-CPE-100".into()),
            repo_path: Some(format!("{HOME}/delivery/my_printf")),
            my_id: Some(77),
            day: Some(d(3)),
            at: Some("2026-12-02T23:42:00+01:00".into()),
            source: Some("my".into()),
            state: "upcoming".into(),
            status: "ongoing".into(),
            cloned: true,
            repo_expected: true,
            starts: None,
            my_day: Some(d(4)),
        }
    }

    fn task(id: i64, title: &str, done_at: Option<i64>) -> Task {
        Task {
            id,
            title: title.into(),
            notes: format!("token={MY}"),
            project: Some(format!("{HOME}/delivery/my_printf")),
            kind: "task".into(),
            priority: 9,
            due_day: Some(d(2)),
            done_at,
            created_at: NOW - 100,
            ..Default::default()
        }
    }

    /// Every object in `v` has only whitelisted keys (`fields` for the top level,
    /// `inner` for the objects inside its arrays).
    fn assert_whitelist(v: &Value, fields: &[&str], inner: &[(&str, &[&str])]) {
        let obj = v.as_object().unwrap();
        for k in obj.keys() {
            assert!(fields.contains(&k.as_str()), "field `{k}` is not whitelisted");
        }
        for (arr, allowed) in inner {
            for item in obj[*arr].as_array().unwrap() {
                for k in item.as_object().unwrap().keys() {
                    assert!(allowed.contains(&k.as_str()), "field `{arr}.{k}` is not whitelisted");
                }
            }
        }
    }

    /// The serialized copy passes the egress guard and carries none of the planted values.
    fn assert_clean(text: &str) {
        guard().check(text).unwrap();
        for bad in [HOME, MY, "FAKE0token", "424242", "autologin", "registered", "token=", "delivery"] {
            assert!(!text.contains(bad), "`{bad}` leaked into {text}");
        }
    }

    #[test]
    fn a_jwt_in_a_session_title_never_reaches_the_phone() {
        // Not the student's own token: any JWT a site answer might carry (an activity title).
        const OTHER: &str = "eyJhbGciOiJub25lIn0.eyJsb2dpbiI6ImZha2VAZXhhbXBsZS5pbnZhbGlkIn0.ZmFrZS1zaWduYXR1cmU";
        let g = guard();
        let mut m = Masker::new(&g);
        let a = agenda(&[school_item(&format!("Kick-off {OTHER}"), 1)], &[], today(), NOW, &mut m);
        let text = serde_json::to_string(&a).unwrap();
        assert!(!text.contains("eyJhbGci") && !text.contains("ZmFrZS1zaWduYXR1cmU"), "{text}");
        assert_eq!(m.masked, 1);
    }

    #[test]
    fn agenda_keeps_only_whitelisted_fields_and_the_window() {
        let g = guard();
        let mut m = Masker::new(&g);
        let plan = vec![
            PlanEvent { kind: "session".into(), title: "Travail Corewar".into(), start: NOW + 3600, end: NOW + 7200, notes: format!("{HOME}/notes.txt"), color: Some("#ff0000".into()), project: Some(HOME.into()), ..Default::default() },
            PlanEvent { title: "Trop loin".into(), start: NOW + 60 * 86_400, end: NOW + 60 * 86_400 + 60, ..Default::default() },
        ];
        let school = vec![school_item("Rendu my_printf", 1), school_item("Il y a longtemps", -10), school_item(&format!("voir {HOME}/x"), 2)];
        let a = agenda(&school, &plan, today(), NOW, &mut m);
        let v = serde_json::to_value(&a).unwrap();
        assert_whitelist(&v, AGENDA_FIELDS, &[("items", AGENDA_ITEM_FIELDS)]);
        let text = v.to_string();
        assert_clean(&text);
        assert_eq!(a.items.len(), 3, "out-of-window items are left out");
        assert_eq!(m.masked, 1, "the title with a path is masked, not sent");
        assert!(text.contains("Rendu my_printf") && text.contains("Amphi 4") && text.contains(super::super::guard::MASKED));
        assert!(a.items.iter().all(|i| i.end.as_deref() != Some("not a date")), "only real instants");
    }

    #[test]
    fn projects_refer_by_opaque_id_never_by_path() {
        let g = guard();
        let mut m = Masker::new(&g);
        let hub = vec![
            HubProject { id: 3, name: "TekGarden".into(), stage: "prototype".into(), repo_path: Some(format!("{HOME}/garden")), repo_url: Some("https://github.com/alice/garden".into()), ..Default::default() },
            HubProject { id: 4, name: "Vieux".into(), stage: "archived".into(), ..Default::default() },
        ];
        let p = projects(&[board_item()], &hub, NOW, &mut m);
        let v = serde_json::to_value(&p).unwrap();
        assert_whitelist(&v, PROJECTS_FIELDS, &[("school", SCHOOL_PROJECT_FIELDS), ("hub", HUB_PROJECT_FIELDS)]);
        let text = v.to_string();
        assert_clean(&text);
        assert!(!text.contains("github.com") && !text.contains("\"77\"") && !text.contains("Vieux"));
        assert_eq!(p.school[0].id, project_ref(&format!("{HOME}/delivery/my_printf")));
        assert_eq!(p.school[0].id.len(), 16);
    }

    #[test]
    fn tasks_drop_notes_and_link_projects_opaquely() {
        let g = guard();
        let mut m = Masker::new(&g);
        let mut idea = task(3, "Idée", None);
        idea.kind = "idea".into();
        let list = vec![task(1, "Finir le parser", None), task(2, "Vieux", Some(NOW - 30 * 86_400)), idea, task(4, &format!("coller {MY}"), Some(NOW - 3600))];
        let t = tasks(&list, NOW, &mut m);
        let v = serde_json::to_value(&t).unwrap();
        assert_whitelist(&v, TASKS_FIELDS, &[("tasks", TASK_FIELDS)]);
        assert_clean(&v.to_string());
        assert_eq!(t.tasks.iter().map(|t| t.id).collect::<Vec<_>>(), vec![1, 4], "no idea, nothing done a month ago");
        assert_eq!(t.tasks[0].priority, 3, "clamped");
        assert_eq!(t.tasks[0].project.as_deref(), Some(project_ref(&format!("{HOME}/delivery/my_printf")).as_str()));
        assert_eq!(m.masked, 1);
    }

    #[test]
    fn stats_are_numbers_only() {
        let log = vec![
            WorkLog { started_at: NOW - 600, seconds: 1800, title: format!("{HOME}/x"), project: Some(HOME.into()), ..Default::default() },
            WorkLog { started_at: NOW - 3 * 86_400, seconds: 3600, ..Default::default() },
            WorkLog { started_at: NOW - 30 * 86_400, seconds: 3600, ..Default::default() },
        ];
        let list = vec![task(1, "a", None), task(2, "b", Some(NOW - 100)), task(3, "c", Some(NOW - 20 * 86_400))];
        let s = stats(&log, &list, NOW - 3600, NOW, None);
        let v = serde_json::to_value(&s).unwrap();
        assert_whitelist(&v, STATS_FIELDS, &[]);
        assert!(v.get("rhythm").is_none(), "no rhythm without logtime");
        assert_clean(&v.to_string());
        assert_eq!((s.today_minutes, s.week_minutes, s.tasks_done_week, s.tasks_open), (30, 90, 1, 1));
    }

    #[test]
    fn rhythm_is_numbers_only_and_follows_the_personal_goal() {
        use crate::logplan::{plan_week, LogtimePlan, Vacation};
        let today = chrono::NaiveDate::from_ymd_opt(2026, 11, 25).unwrap();
        let days = vec![6.0 * 3600.0, 3.5 * 3600.0, 0.0, 0.0, 0.0, 3600.0, 0.0];
        let mk = |plan: LogtimePlan| {
            let week = plan_week(&plan, &days, today);
            crate::logtime::Logtime { weeks: vec![crate::logtime::Week { start: "2026-11-23".into(), end: "2026-11-29".into(), seconds: 37_800.0, days: days.clone(), promo_seconds: None }], week, plan, ..Default::default() }
        };
        let r = rhythm(&mk(LogtimePlan::default())).unwrap();
        assert_eq!((r.week_goal_minutes, r.day_minutes.clone()), (1800, vec![360, 210, 0, 0, 0, 60, 0]));
        let s = stats(&[], &[], NOW - 3600, NOW, Some(r));
        let v = serde_json::to_value(&s).unwrap();
        assert_whitelist(&v, STATS_FIELDS, &[]);
        for k in v["rhythm"].as_object().unwrap().keys() {
            assert!(RHYTHM_FIELDS.contains(&k.as_str()), "field `rhythm.{k}` is not whitelisted");
        }
        assert_eq!(v["rhythm"]["dayMinutes"].as_array().unwrap().len(), 7);
        assert_clean(&v.to_string());
        // Two days of absence: a smaller goal. A week off or no logtime: no rhythm at all.
        let away = LogtimePlan { vacations: vec![Vacation { from: "2026-11-25".into(), to: "2026-11-26".into(), label: Some("secret".into()) }], ..Default::default() };
        assert_eq!(rhythm(&mk(away)).unwrap().week_goal_minutes, 1080);
        let off = LogtimePlan { vacations: vec![Vacation { from: "2026-11-01".into(), to: "2026-12-31".into(), label: None }], ..Default::default() };
        assert!(rhythm(&mk(off)).is_none());
        assert!(rhythm(&crate::logtime::Logtime::default()).is_none());
    }

    #[test]
    fn presence_directory_keeps_ids_and_names_only() {
        let g = guard();
        let mut m = Masker::new(&g);
        let friends = vec![("0123456789abcdef0123456789abcdef".to_string(), "Bob".to_string()), ("not-an-id".to_string(), "X".to_string())];
        let p = presence(&friends, NOW, &mut m);
        let v = serde_json::to_value(&p).unwrap();
        assert_whitelist(&v, PRESENCE_FIELDS, &[("friends", FRIEND_FIELDS)]);
        assert_eq!(p.friends.len(), 1);
    }
}
