//! Projet HUB: a student project from the first idea to its presentation. A project needs a
//! name and nothing else; everything else (pitch, problem, solution, technologies, repository,
//! credits estimate…) is added when it exists. It reuses what TekBoard already has: tasks and
//! work sessions are planning entries whose project key is `hub:<id>`, time worked comes from
//! the work log, boards and the calendar work as for any project. Its own data is the project
//! (`hub_projects`) and a few kinds of items (`hub_items`): milestones, links, files, journal
//! entries, decisions and members. Progress is stated as facts (milestones reached, tasks done,
//! time worked), never as an invented percentage.

use crate::error::{AppError, Result};
use rusqlite::{params, Connection, OptionalExtension};
use serde::{Deserialize, Serialize};
use serde_json::{Map, Value};

/// Maturity of a project, in order. The student moves freely between them (no process is
/// imposed); archived projects leave the daily list.
pub const STAGES: &[&str] = &["idea", "concept", "prototype", "mvp", "dev", "final", "pitch", "done", "archived"];
/// `stage` is recorded by `save` when the maturity changes (the project's timeline), never sent by the window.
pub const ITEM_KINDS: &[&str] = &["milestone", "link", "file", "log", "decision", "member", "stage"];
pub const ROLES: &[&str] = &["owner", "editor", "viewer"];
/// The text fields a project may hold. Anything else is dropped.
pub const FIELDS: &[&str] = &[
    "cover", "pitch", "description", "problem", "solution", "audience", "ambition", "values", "objectives", "features", "technologies", "dependencies", "skills", "personalGoals", "notes",
    // Pitch Studio: the 30-second pitch and the detailed one (with problem, solution, technologies and difficulties above).
    "pitch30", "value", "results", "keyPoints", "demos", "difficulties", "learned", "nextSteps", "checklist",
    // The project's page on the Epitech Innovation intranet (a link the student pastes) and what is ready for it.
    "innovationUrl", "innovationChecklist",
];
/// The only host an Innovation link may point to.
pub const INNOVATION_HOST: &str = "https://innovation.epitech.eu/";
const MAX_TEXT: usize = 8000;
const MAX_LIST: usize = 60;

/// A stage name as this version knows it: 1.2's `prep` became `concept` and `testing` became
/// `final` (a copy shared by an older TekBoard still sends them). `None` when unknown.
pub fn stage_of(s: &str) -> Option<&'static str> {
    match s {
        "prep" => Some("concept"),
        "testing" => Some("final"),
        _ => STAGES.iter().copied().find(|x| *x == s),
    }
}

/// An Innovation link: `https://innovation.epitech.eu/…`, nothing else, no space or control.
pub fn innovation_url_ok(u: &str) -> bool {
    u.len() <= 300 && u.starts_with(INNOVATION_HOST) && !u.contains("..") && !u.chars().any(|c| c.is_whitespace() || c.is_control() || c == '"' || c == '<' || c == '>' || c == '\\')
}

pub fn key(id: i64) -> String {
    format!("hub:{id}")
}

#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", default)]
pub struct Project {
    /// 0 for a project that does not exist yet.
    pub id: i64,
    pub name: String,
    pub stage: String,
    /// The optional texts of `FIELDS` (strings, or lists of strings for technologies, skills,
    /// dependencies and the checklist).
    pub fields: Map<String, Value>,
    /// A local repository (inside the project folders), a remote one, both or none.
    pub repo_path: Option<String>,
    pub repo_url: Option<String>,
    /// The student's own estimate of the credits, a range. Never an official figure.
    pub credits_min: Option<f64>,
    pub credits_max: Option<f64>,
    /// Estimated work, minutes.
    pub estimate_min: Option<i64>,
    /// `None` for my projects; the owner's device fingerprint for a copy shared with me.
    pub owner: Option<String>,
    pub owner_nick: Option<String>,
    /// My role: `owner` for my projects, `editor` or `viewer` on a shared copy.
    pub role: String,
    /// On a shared copy: the project's id on its owner's device (what messages name).
    pub remote_id: Option<i64>,
    pub created_at: i64,
    pub updated_at: i64,
}

#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", default)]
pub struct Item {
    pub id: i64,
    pub project_id: i64,
    /// `milestone`, `link`, `file`, `log`, `decision`, `member`.
    pub kind: String,
    pub title: String,
    pub body: String,
    pub url: Option<String>,
    /// A file kept by TekBoard (`file`): its name inside the project's folder.
    pub path: Option<String>,
    pub due_day: Option<String>,
    pub done: bool,
    /// A milestone's member in charge (nickname); a member's device fingerprint is in `url`.
    pub assignee: Option<String>,
    /// A member's role (`editor`, `viewer`).
    pub role: Option<String>,
    pub author: Option<String>,
    pub created_at: i64,
    /// When a milestone was reached (unset for older ones and other kinds).
    pub done_at: Option<i64>,
}

fn invalid(msg: impl Into<String>) -> AppError {
    AppError::new("invalid_hub", msg)
}

fn clip(s: &str, max: usize) -> String {
    s.trim().chars().take(max).collect()
}

/// Keeps the known fields only, each a string or a list of strings, within limits.
pub fn clean_fields(fields: &Map<String, Value>) -> Map<String, Value> {
    let mut out = Map::new();
    for name in FIELDS {
        match fields.get(*name) {
            // The generated cover: `<pattern>:<inks>` ("dots:teal-sun"), drawn by the window.
            Some(Value::String(s)) if *name == "cover" => {
                if s.len() <= 40 && !s.is_empty() && s.chars().all(|c| c.is_ascii_lowercase() || c.is_ascii_digit() || c == ':' || c == '-') {
                    out.insert(name.to_string(), Value::String(s.clone()));
                }
            }
            Some(Value::String(s)) if *name == "innovationUrl" => {
                if innovation_url_ok(s.trim()) {
                    out.insert(name.to_string(), Value::String(s.trim().to_string()));
                }
            }
            Some(Value::String(s)) if !s.trim().is_empty() => {
                out.insert(name.to_string(), Value::String(clip(s, MAX_TEXT)));
            }
            Some(Value::Array(a)) => {
                let list: Vec<Value> = a.iter().filter_map(|v| v.as_str()).map(|s| clip(s, 200)).filter(|s| !s.is_empty()).take(MAX_LIST).map(Value::String).collect();
                if !list.is_empty() {
                    out.insert(name.to_string(), Value::Array(list));
                }
            }
            _ => {}
        }
    }
    out
}

fn clean_day(day: Option<&str>) -> Result<Option<String>> {
    match day.map(str::trim).filter(|d| !d.is_empty()) {
        None => Ok(None),
        Some(d) => chrono::NaiveDate::parse_from_str(d, "%Y-%m-%d").map(|_| Some(d.to_string())).map_err(|_| invalid(format!("« {d} » n'est pas une date (AAAA-MM-JJ)"))),
    }
}

fn clean_url(url: Option<&str>) -> Result<Option<String>> {
    match url.map(str::trim).filter(|u| !u.is_empty()) {
        None => Ok(None),
        Some(u) if u.len() <= 2000 && (u.starts_with("https://") || u.starts_with("http://")) && !u.chars().any(|c| c.is_whitespace() || c.is_control()) => Ok(Some(u.to_string())),
        Some(u) => Err(invalid(format!("« {} » n'est pas une adresse web (https://…)", clip(u, 60)))),
    }
}

fn clean_credits(v: Option<f64>) -> Result<Option<f64>> {
    match v {
        None => Ok(None),
        Some(c) if c.is_finite() && (0.0..=60.0).contains(&c) => Ok(Some((c * 2.0).round() / 2.0)),
        Some(_) => Err(invalid("Une estimation de crédits est entre 0 et 60")),
    }
}

fn project_row(r: &rusqlite::Row) -> rusqlite::Result<Project> {
    let fields: String = r.get(3)?;
    Ok(Project {
        id: r.get(0)?,
        name: r.get(1)?,
        stage: r.get(2)?,
        fields: serde_json::from_str(&fields).unwrap_or_default(),
        repo_path: r.get(4)?,
        repo_url: r.get(5)?,
        credits_min: r.get(6)?,
        credits_max: r.get(7)?,
        estimate_min: r.get(8)?,
        owner: r.get(9)?,
        owner_nick: r.get(10)?,
        role: r.get(11)?,
        created_at: r.get(12)?,
        updated_at: r.get(13)?,
        remote_id: r.get::<_, Option<String>>(14)?.and_then(|o| o.rsplit_once('#').and_then(|(_, id)| id.parse().ok())),
    })
}

const PROJECT_COLS: &str = "id, name, stage, fields, repo_path, repo_url, credits_min, credits_max, estimate_min, owner, owner_nick, role, created_at, updated_at, origin";
const ITEM_COLS: &str = "id, project_id, kind, title, body, url, path, due_day, done, assignee, role, author, created_at, done_at";

fn item_row(r: &rusqlite::Row) -> rusqlite::Result<Item> {
    Ok(Item { id: r.get(0)?, project_id: r.get(1)?, kind: r.get(2)?, title: r.get(3)?, body: r.get(4)?, url: r.get(5)?, path: r.get(6)?, due_day: r.get(7)?, done: r.get::<_, i64>(8)? != 0, assignee: r.get(9)?, role: r.get(10)?, author: r.get(11)?, created_at: r.get(12)?, done_at: r.get(13)? })
}

pub fn list(conn: &Connection) -> Result<Vec<Project>> {
    let mut st = conn.prepare(&format!("SELECT {PROJECT_COLS} FROM hub_projects ORDER BY updated_at DESC, id DESC"))?;
    let rows = st.query_map([], project_row)?;
    Ok(rows.collect::<std::result::Result<_, _>>()?)
}

pub fn get(conn: &Connection, id: i64) -> Result<Project> {
    conn.query_row(&format!("SELECT {PROJECT_COLS} FROM hub_projects WHERE id = ?1"), [id], project_row).optional()?.ok_or_else(|| AppError::new("not_found", "Ce projet HUB n'existe plus"))
}

pub fn items(conn: &Connection, project: i64) -> Result<Vec<Item>> {
    let mut st = conn.prepare(&format!("SELECT {ITEM_COLS} FROM hub_items WHERE project_id = ?1 ORDER BY kind, COALESCE(due_day, '9999'), created_at, id"))?;
    let rows = st.query_map([project], item_row)?;
    Ok(rows.collect::<std::result::Result<_, _>>()?)
}

/// An open milestone with a date, as the planning's calendar shows it.
#[derive(Debug, Clone, PartialEq)]
pub struct DatedMilestone {
    pub project_id: i64,
    pub project: String,
    pub title: String,
    pub day: String,
    pub assignee: Option<String>,
}

/// Open milestones with a date, of every project not archived (shared copies included):
/// what the planning draws on their day. A reached milestone leaves the calendar.
pub fn dated_milestones(conn: &Connection) -> Result<Vec<DatedMilestone>> {
    let mut st = conn.prepare(
        "SELECT p.id, p.name, i.title, i.due_day, i.assignee FROM hub_items i JOIN hub_projects p ON p.id = i.project_id
         WHERE i.kind = 'milestone' AND i.done = 0 AND COALESCE(i.due_day, '') <> '' AND p.stage <> 'archived'
         ORDER BY i.due_day, p.name, i.id",
    )?;
    let rows = st.query_map([], |r| Ok(DatedMilestone { project_id: r.get(0)?, project: r.get(1)?, title: r.get(2)?, day: r.get(3)?, assignee: r.get(4)? }))?;
    Ok(rows.collect::<std::result::Result<_, _>>()?)
}

/// Creates (`id == 0`) or updates one of my projects (or a shared copy I may edit). The
/// repository path is checked by the caller (it must be inside the project folders).
pub fn save(conn: &Connection, p: &Project, now: i64) -> Result<Project> {
    let name = clip(&p.name, 120);
    if name.is_empty() {
        return Err(invalid("Donne un nom au projet"));
    }
    let stage = if p.stage.is_empty() { "idea" } else { stage_of(&p.stage).ok_or_else(|| invalid("Étape inconnue"))? };
    let fields = serde_json::to_string(&clean_fields(&p.fields))?;
    let (cmin, cmax) = (clean_credits(p.credits_min)?, clean_credits(p.credits_max)?);
    let (cmin, cmax) = match (cmin, cmax) {
        (Some(a), Some(b)) if a > b => (Some(b), Some(a)),
        other => other,
    };
    let estimate = p.estimate_min.filter(|m| *m > 0).map(|m| m.min(2000 * 60));
    let repo_url = clean_url(p.repo_url.as_deref())?;
    let repo_path = p.repo_path.as_deref().map(str::trim).filter(|s| !s.is_empty()).map(str::to_string);
    if p.id == 0 {
        conn.execute(
            "INSERT INTO hub_projects (name, stage, fields, repo_path, repo_url, credits_min, credits_max, estimate_min, owner, owner_nick, role, created_at, updated_at) VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8, NULL, NULL, 'owner', ?9, ?9)",
            params![name, stage, fields, repo_path, repo_url, cmin, cmax, estimate, now],
        )?;
        return get(conn, conn.last_insert_rowid());
    }
    let old = get(conn, p.id)?;
    if old.role == "viewer" {
        return Err(AppError::new("forbidden", "Ce projet t'est partagé en lecture seule"));
    }
    conn.execute(
        "UPDATE hub_projects SET name = ?1, stage = ?2, fields = ?3, repo_path = ?4, repo_url = ?5, credits_min = ?6, credits_max = ?7, estimate_min = ?8, updated_at = ?9 WHERE id = ?10",
        params![name, stage, fields, repo_path, repo_url, cmin, cmax, estimate, now, p.id],
    )?;
    if old.stage != stage {
        conn.execute("INSERT INTO hub_items (project_id, kind, title, created_at) VALUES (?1, 'stage', ?2, ?3)", params![p.id, stage, now])?;
    }
    get(conn, p.id)
}

/// Removes one of my projects and its items. Its planning entries stay, unlinked from it.
pub fn delete(conn: &Connection, id: i64) -> Result<()> {
    get(conn, id)?;
    let tx = conn.unchecked_transaction()?;
    tx.execute("DELETE FROM hub_items WHERE project_id = ?1", [id])?;
    crate::hub_ideas::forget_project(&tx, id)?;
    tx.execute("DELETE FROM hub_projects WHERE id = ?1", [id])?;
    tx.commit()?;
    Ok(())
}

pub fn get_item(conn: &Connection, id: i64) -> Result<Item> {
    conn.query_row(&format!("SELECT {ITEM_COLS} FROM hub_items WHERE id = ?1"), [id], item_row).optional()?.ok_or_else(|| AppError::new("not_found", "Cet élément n'existe plus"))
}

pub fn save_item(conn: &Connection, it: &Item, now: i64) -> Result<Item> {
    let project = get(conn, it.project_id)?;
    if project.role == "viewer" {
        return Err(AppError::new("forbidden", "Ce projet t'est partagé en lecture seule"));
    }
    if !ITEM_KINDS.contains(&it.kind.as_str()) || it.kind == "stage" {
        return Err(invalid("Type d'élément inconnu"));
    }
    if it.kind == "member" && project.role != "owner" {
        return Err(AppError::new("forbidden", "Seul le propriétaire gère les membres"));
    }
    let title = clip(&it.title, 200);
    if title.is_empty() {
        return Err(invalid("Donne un titre"));
    }
    let body = clip(&it.body, MAX_TEXT);
    let url = if it.kind == "member" { it.url.as_deref().map(|u| clip(u, 128)) } else { clean_url(it.url.as_deref())? };
    let due = clean_day(it.due_day.as_deref())?;
    let role = match it.kind.as_str() {
        "member" => Some(it.role.as_deref().filter(|r| *r == "editor" || *r == "viewer").unwrap_or("viewer").to_string()),
        _ => None,
    };
    let assignee = it.assignee.as_deref().map(|a| clip(a, 60)).filter(|a| !a.is_empty());
    let author = it.author.as_deref().map(|a| clip(a, 60)).filter(|a| !a.is_empty());
    if it.id == 0 {
        let done_at = (it.kind == "milestone" && it.done).then_some(it.done_at.unwrap_or(now));
        conn.execute(
            "INSERT INTO hub_items (project_id, kind, title, body, url, path, due_day, done, assignee, role, author, created_at, done_at) VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8, ?9, ?10, ?11, ?12, ?13)",
            params![it.project_id, it.kind, title, body, url, it.path, due, it.done as i64, assignee, role, author, now, done_at],
        )?;
        let id = conn.last_insert_rowid();
        touch(conn, it.project_id, now)?;
        return get_item(conn, id);
    }
    let old = get_item(conn, it.id)?;
    if old.project_id != it.project_id || old.kind != it.kind {
        return Err(invalid("Un élément garde son projet et son type"));
    }
    // Reaching a milestone dates it (the timeline); reopening it forgets the date.
    let done_at = match (old.done, it.done) {
        (false, true) => Some(now),
        (true, true) => old.done_at,
        _ => None,
    };
    conn.execute("UPDATE hub_items SET title = ?1, body = ?2, url = ?3, due_day = ?4, done = ?5, assignee = ?6, role = ?7, done_at = ?8 WHERE id = ?9", params![title, body, url, due, it.done as i64, assignee, role, done_at, it.id])?;
    touch(conn, it.project_id, now)?;
    get_item(conn, it.id)
}

pub fn delete_item(conn: &Connection, id: i64, now: i64) -> Result<Item> {
    let it = get_item(conn, id)?;
    let project = get(conn, it.project_id)?;
    if project.role == "viewer" || (it.kind == "member" && project.role != "owner") {
        return Err(AppError::new("forbidden", "Tu ne peux pas retirer cet élément"));
    }
    conn.execute("DELETE FROM hub_items WHERE id = ?1", [id])?;
    touch(conn, it.project_id, now)?;
    Ok(it)
}

fn touch(conn: &Connection, project: i64, now: i64) -> Result<()> {
    conn.execute("UPDATE hub_projects SET updated_at = ?1 WHERE id = ?2", params![now, project])?;
    Ok(())
}

/// Concrete facts on a project, for its row and its overview.
#[derive(Debug, Clone, Default, PartialEq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Facts {
    pub milestones: i64,
    pub milestones_done: i64,
    pub tasks: i64,
    pub tasks_done: i64,
    /// Time logged on the project (focus sessions) plus planned work sessions marked done, minutes.
    pub minutes_worked: i64,
    /// Work sessions still ahead in the calendar, minutes.
    pub minutes_planned: i64,
    /// The next open milestone with a date.
    pub next_milestone: Option<String>,
    pub next_due: Option<String>,
    pub resources: i64,
    pub journal: i64,
    pub members: i64,
}

pub fn facts(conn: &Connection, id: i64, now: i64) -> Result<Facts> {
    let k = key(id);
    let count = |sql: &str| -> Result<i64> { Ok(conn.query_row(sql, params![id], |r| r.get(0))?) };
    let mut f = Facts {
        milestones: count("SELECT COUNT(*) FROM hub_items WHERE project_id = ?1 AND kind = 'milestone'")?,
        milestones_done: count("SELECT COUNT(*) FROM hub_items WHERE project_id = ?1 AND kind = 'milestone' AND done = 1")?,
        resources: count("SELECT COUNT(*) FROM hub_items WHERE project_id = ?1 AND kind IN ('link', 'file')")?,
        journal: count("SELECT COUNT(*) FROM hub_items WHERE project_id = ?1 AND kind IN ('log', 'decision')")?,
        members: count("SELECT COUNT(*) FROM hub_items WHERE project_id = ?1 AND kind = 'member'")?,
        ..Default::default()
    };
    f.tasks = conn.query_row("SELECT COUNT(*) FROM tasks WHERE project = ?1 AND kind = 'task' AND archived_at IS NULL", [&k], |r| r.get(0))?;
    f.tasks_done = conn.query_row("SELECT COUNT(*) FROM tasks WHERE project = ?1 AND kind = 'task' AND archived_at IS NULL AND done_at IS NOT NULL", [&k], |r| r.get(0))?;
    let logged: i64 = conn.query_row("SELECT COALESCE(SUM(seconds), 0) FROM work_log WHERE project = ?1", [&k], |r| r.get(0))?;
    // Planned sessions marked done count too, unless the same time was logged by a focus session.
    let done_sessions: i64 = conn.query_row("SELECT COALESCE(SUM(end_at - start_at), 0) FROM plan_events WHERE project = ?1 AND kind IN ('session', 'task') AND done = 1 AND end_at <= ?2", params![k, now], |r| r.get(0))?;
    f.minutes_worked = logged.max(done_sessions) / 60;
    f.minutes_planned = conn.query_row("SELECT COALESCE(SUM(end_at - MAX(start_at, ?2)), 0) FROM plan_events WHERE project = ?1 AND kind IN ('session', 'task') AND done = 0 AND end_at > ?2", params![k, now], |r| r.get::<_, i64>(0))? / 60;
    let next: Option<(String, String)> = conn
        .query_row("SELECT title, due_day FROM hub_items WHERE project_id = ?1 AND kind = 'milestone' AND done = 0 AND due_day IS NOT NULL ORDER BY due_day LIMIT 1", [id], |r| Ok((r.get(0)?, r.get(1)?)))
        .optional()?;
    if let Some((t, d)) = next {
        f.next_milestone = Some(t);
        f.next_due = Some(d);
    }
    Ok(f)
}

/// What a member's device receives: the project and its shared items, never the owner's local
/// paths (repository folder, kept files) nor the members' fingerprints.
pub fn snapshot(conn: &Connection, id: i64) -> Result<Value> {
    let p = get(conn, id)?;
    let items: Vec<Value> = items(conn, id)?
        .into_iter()
        .filter(|i| i.kind != "file")
        .map(|i| serde_json::json!({ "kind": i.kind, "title": i.title, "body": i.body, "url": if i.kind == "member" { Value::Null } else { serde_json::to_value(&i.url).unwrap_or_default() }, "dueDay": i.due_day, "done": i.done, "assignee": i.assignee, "role": i.role, "author": i.author, "createdAt": i.created_at, "doneAt": i.done_at }))
        .collect();
    Ok(serde_json::json!({ "name": p.name, "stage": p.stage, "fields": p.fields, "repoUrl": p.repo_url, "creditsMin": p.credits_min, "creditsMax": p.credits_max, "estimateMin": p.estimate_min, "items": items, "updatedAt": p.updated_at }))
}

/// Keeps (or refreshes) the copy of a project shared with me by `owner`, with my `role` in it.
/// The copy is replaced as a whole: the owner's device is the reference.
pub fn import_shared(conn: &Connection, owner: &str, owner_nick: &str, remote_id: i64, role: &str, snap: &Value, now: i64) -> Result<Project> {
    if !ROLES[1..].contains(&role) {
        return Err(invalid("Rôle inconnu"));
    }
    let origin = format!("{owner}#{remote_id}");
    let name = clip(snap["name"].as_str().unwrap_or(""), 120);
    if name.is_empty() {
        return Err(invalid("Projet partagé sans nom"));
    }
    let stage = snap["stage"].as_str().and_then(stage_of).unwrap_or("idea");
    let fields = serde_json::to_string(&clean_fields(snap["fields"].as_object().unwrap_or(&Map::new())))?;
    let repo_url = clean_url(snap["repoUrl"].as_str()).unwrap_or(None);
    let tx = conn.unchecked_transaction()?;
    let existing: Option<i64> = tx.query_row("SELECT id FROM hub_projects WHERE origin = ?1", [&origin], |r| r.get(0)).optional()?;
    let id = match existing {
        Some(id) => {
            tx.execute("UPDATE hub_projects SET name = ?1, stage = ?2, fields = ?3, repo_url = ?4, credits_min = ?5, credits_max = ?6, estimate_min = ?7, owner_nick = ?8, role = ?9, updated_at = ?10 WHERE id = ?11", params![name, stage, fields, repo_url, snap["creditsMin"].as_f64(), snap["creditsMax"].as_f64(), snap["estimateMin"].as_i64(), owner_nick, role, now, id])?;
            tx.execute("DELETE FROM hub_items WHERE project_id = ?1", [id])?;
            id
        }
        None => {
            tx.execute(
                "INSERT INTO hub_projects (name, stage, fields, repo_url, credits_min, credits_max, estimate_min, owner, owner_nick, role, origin, created_at, updated_at) VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8, ?9, ?10, ?11, ?12, ?12)",
                params![name, stage, fields, repo_url, snap["creditsMin"].as_f64(), snap["creditsMax"].as_f64(), snap["estimateMin"].as_i64(), owner, owner_nick, role, origin, now],
            )?;
            tx.last_insert_rowid()
        }
    };
    for it in snap["items"].as_array().into_iter().flatten().take(500) {
        let kind = it["kind"].as_str().unwrap_or("");
        if !ITEM_KINDS.contains(&kind) || kind == "file" {
            continue;
        }
        let title = clip(it["title"].as_str().unwrap_or(""), 200);
        let title = if kind == "stage" { stage_of(&title).unwrap_or("").to_string() } else { title };
        if title.is_empty() {
            continue;
        }
        tx.execute(
            "INSERT INTO hub_items (project_id, kind, title, body, url, path, due_day, done, assignee, role, author, created_at, done_at) VALUES (?1, ?2, ?3, ?4, ?5, NULL, ?6, ?7, ?8, ?9, ?10, ?11, ?12)",
            params![id, kind, title, clip(it["body"].as_str().unwrap_or(""), MAX_TEXT), clean_url(it["url"].as_str()).unwrap_or(None), clean_day(it["dueDay"].as_str()).unwrap_or(None), it["done"].as_bool().unwrap_or(false) as i64, it["assignee"].as_str().map(|a| clip(a, 60)), it["role"].as_str().filter(|r| ROLES[1..].contains(r)), it["author"].as_str().map(|a| clip(a, 60)), it["createdAt"].as_i64().unwrap_or(now), it["doneAt"].as_i64()],
        )?;
    }
    tx.commit()?;
    get(conn, id)
}

/// The role of a member's device in one of my projects, when it is a member.
pub fn member_role(conn: &Connection, project: i64, fp: &str) -> Result<Option<String>> {
    let p = get(conn, project)?;
    if p.role != "owner" {
        return Ok(None);
    }
    Ok(conn.query_row("SELECT role FROM hub_items WHERE project_id = ?1 AND kind = 'member' AND url = ?2", params![project, fp], |r| r.get(0)).optional()?)
}

// ───────────────────────────── structuring with Artix ─────────────────────────────

/// The texts Artix may propose, one by one, for the student to accept.
pub const STRUCTURE_KEYS: &[&str] = &["pitch", "pitch30", "problem", "solution", "audience", "ambition", "values", "objectives", "features", "technologies", "value"];
pub const STRUCTURE_SCHEMA: &str = r#"{"type":"object","properties":{"fields":{"type":"array","items":{"type":"object","properties":{"key":{"type":"string","enum":["pitch","pitch30","problem","solution","audience","ambition","values","objectives","features","technologies","value"]},"value":{"type":"string"},"why":{"type":"string"}},"required":["key","value","why"]}}},"required":["fields"]}"#;

/// One proposed text. Nothing is written until the student accepts it.
#[derive(Debug, Clone, PartialEq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct FieldProposal {
    pub key: String,
    pub value: String,
    pub why: String,
}

fn field_text(p: &Project, key: &str) -> String {
    match p.fields.get(key) {
        Some(Value::String(s)) => s.clone(),
        Some(Value::Array(a)) => a.iter().filter_map(|v| v.as_str()).collect::<Vec<_>>().join(", "),
        _ => String::new(),
    }
}

/// What Artix receives: the name, the recorded texts and milestones, redacted (no path,
/// address or key), and the rule to build only on them. `None` when there is nothing to
/// structure yet (a name alone).
pub fn structure_prompt(p: &Project, items: &[Item]) -> Option<String> {
    let known: Vec<String> = FIELDS
        .iter()
        .filter(|k| !matches!(**k, "cover" | "checklist" | "innovationUrl" | "innovationChecklist"))
        .filter_map(|k| {
            let v = crate::hub_ideas::redact(&field_text(p, k));
            (!v.trim().is_empty()).then(|| format!("- {k}: {}", v.chars().take(1200).collect::<String>()))
        })
        .collect();
    let milestones: Vec<String> = items.iter().filter(|i| i.kind == "milestone").take(20).map(|m| format!("- {}{}", crate::hub_ideas::redact(&m.title), if m.done { " (atteint)" } else { "" })).collect();
    let journal: Vec<String> = items.iter().filter(|i| i.kind == "log" || i.kind == "decision").take(15).map(|e| format!("- {}", crate::hub_ideas::redact(&e.title))).collect();
    if known.is_empty() && milestones.is_empty() && journal.is_empty() {
        return None;
    }
    let missing: Vec<&str> = STRUCTURE_KEYS.iter().copied().filter(|k| field_text(p, k).trim().is_empty()).collect();
    Some(format!(
        "Tu aides un étudiant d'Epitech à structurer son projet HUB « {name} ». Propose des textes courts, en français, pour les champs encore vides ({missing}), et au plus deux améliorations de champs déjà remplis s'ils sont flous.\n\
         Règles : appuie-toi uniquement sur ce qui est écrit ci-dessous. N'invente ni chiffre, ni utilisateur, ni réalisation, ni technologie absente. Si l'information manque pour un champ, ne le propose pas. `pitch` = une phrase ; `pitch30` = 60 à 80 mots à dire en 30 secondes ; `audience`, `ambition`, `values` = une ou deux phrases ; `features` et `technologies` = une liste séparée par des virgules. `why` dit en une phrase sur quoi tu t'appuies.\n\n\
         Ce que l'étudiant a écrit :\n{known}\n\nJalons :\n{milestones}\n\nJournal :\n{journal}",
        name = crate::hub_ideas::redact(&p.name),
        missing = if missing.is_empty() { "aucun".to_string() } else { missing.join(", ") },
        known = if known.is_empty() { "- (rien)".to_string() } else { known.join("\n") },
        milestones = if milestones.is_empty() { "- (aucun)".to_string() } else { milestones.join("\n") },
        journal = if journal.is_empty() { "- (vide)".to_string() } else { journal.join("\n") },
    ))
}

/// The proposals of Artix's answer that fit: a known key, once, a text within limits.
pub fn parse_structure(v: &Value) -> Vec<FieldProposal> {
    let mut out: Vec<FieldProposal> = Vec::new();
    for f in v["fields"].as_array().into_iter().flatten() {
        let key = f["key"].as_str().unwrap_or("");
        let value = clip(f["value"].as_str().unwrap_or(""), 2000);
        if !STRUCTURE_KEYS.contains(&key) || value.is_empty() || out.iter().any(|p| p.key == key) {
            continue;
        }
        out.push(FieldProposal { key: key.to_string(), value, why: clip(f["why"].as_str().unwrap_or(""), 240) });
        if out.len() >= STRUCTURE_KEYS.len() {
            break;
        }
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::db;

    const NOW: i64 = 1_794_480_000;

    #[test]
    fn a_project_starts_with_a_name_and_keeps_only_known_fields() {
        let conn = db::open_in_memory().unwrap();
        assert!(save(&conn, &Project { name: "  ".into(), ..Default::default() }, NOW).is_err());
        let mut fields = Map::new();
        fields.insert("pitch".into(), Value::String(" Une appli de covoiturage étudiant ".into()));
        fields.insert("technologies".into(), serde_json::json!(["Rust", "", "React"]));
        fields.insert("script".into(), Value::String("rm -rf /".into()));
        let p = save(&conn, &Project { name: "Covoit".into(), fields, credits_min: Some(4.0), credits_max: Some(2.0), ..Default::default() }, NOW).unwrap();
        assert_eq!((p.stage.as_str(), p.role.as_str()), ("idea", "owner"));
        assert_eq!(p.fields["pitch"], "Une appli de covoiturage étudiant");
        assert_eq!(p.fields["technologies"], serde_json::json!(["Rust", "React"]));
        assert!(!p.fields.contains_key("script"));
        let mut cover = Map::new();
        cover.insert("cover".into(), Value::String("rings:aqua-pink".into()));
        assert_eq!(save(&conn, &Project { name: "Cover".into(), fields: cover, ..Default::default() }, NOW).unwrap().fields["cover"], "rings:aqua-pink");
        let mut bad = Map::new();
        bad.insert("cover".into(), Value::String("<svg onload=x>".into()));
        assert!(!save(&conn, &Project { name: "Cover".into(), fields: bad, ..Default::default() }, NOW).unwrap().fields.contains_key("cover"), "a cover is a pattern name, nothing else");
        assert_eq!((p.credits_min, p.credits_max), (Some(2.0), Some(4.0)), "a reversed range is put back in order");
        assert!(save(&conn, &Project { name: "x".into(), stage: "shipping".into(), ..Default::default() }, NOW).is_err());
        assert!(save(&conn, &Project { name: "x".into(), repo_url: Some("javascript:alert(1)".into()), ..Default::default() }, NOW).is_err());
    }

    #[test]
    fn progress_is_counted_from_real_things() {
        let conn = db::open_in_memory().unwrap();
        let p = save(&conn, &Project { name: "Covoit".into(), ..Default::default() }, NOW).unwrap();
        for (t, done, day) in [("Maquette", true, Some("2026-11-10")), ("Prototype", false, Some("2026-12-01")), ("Démo", false, None)] {
            save_item(&conn, &Item { project_id: p.id, kind: "milestone".into(), title: t.into(), done, due_day: day.map(str::to_string), ..Default::default() }, NOW).unwrap();
        }
        crate::planner::save_task(&conn, &crate::planner::Task { title: "API".into(), project: Some(key(p.id)), done_at: Some(NOW), ..Default::default() }, NOW).unwrap();
        crate::planner::save_task(&conn, &crate::planner::Task { title: "UI".into(), project: Some(key(p.id)), ..Default::default() }, NOW).unwrap();
        crate::planner::log_work(&conn, Some(&key(p.id)), None, "Focus", NOW - 7200, 5400).unwrap();
        let f = facts(&conn, p.id, NOW).unwrap();
        assert_eq!((f.milestones, f.milestones_done, f.tasks, f.tasks_done, f.minutes_worked), (3, 1, 2, 1, 90));
        assert_eq!((f.next_milestone.as_deref(), f.next_due.as_deref()), (Some("Prototype"), Some("2026-12-01")));
    }

    #[test]
    fn only_open_dated_milestones_of_live_projects_reach_the_calendar() {
        let conn = db::open_in_memory().unwrap();
        let p = save(&conn, &Project { name: "Covoit".into(), ..Default::default() }, NOW).unwrap();
        let gone = save(&conn, &Project { name: "Ancien".into(), stage: "archived".into(), ..Default::default() }, NOW).unwrap();
        for (project, t, done, day) in [(p.id, "Maquette", true, Some("2026-11-10")), (p.id, "Prototype", false, Some("2026-12-01")), (p.id, "Démo", false, None), (gone.id, "Oublié", false, Some("2026-12-02"))] {
            save_item(&conn, &Item { project_id: project, kind: "milestone".into(), title: t.into(), done, due_day: day.map(str::to_string), assignee: Some("léo".into()), ..Default::default() }, NOW).unwrap();
        }
        save_item(&conn, &Item { project_id: p.id, kind: "link".into(), title: "Maquette Figma".into(), url: Some("https://example.test/x".into()), due_day: Some("2026-12-01".into()), ..Default::default() }, NOW).ok();
        let m = dated_milestones(&conn).unwrap();
        assert_eq!(m, vec![DatedMilestone { project_id: p.id, project: "Covoit".into(), title: "Prototype".into(), day: "2026-12-01".into(), assignee: Some("léo".into()) }]);
    }

    #[test]
    fn a_shared_copy_follows_the_owner_and_respects_its_role() {
        let conn = db::open_in_memory().unwrap();
        let mine = save(&conn, &Project { name: "Covoit".into(), repo_path: Some("/home/me/secret".into()), ..Default::default() }, NOW).unwrap();
        save_item(&conn, &Item { project_id: mine.id, kind: "member".into(), title: "Lou".into(), url: Some("fp-lou".into()), role: Some("editor".into()), ..Default::default() }, NOW).unwrap();
        save_item(&conn, &Item { project_id: mine.id, kind: "file".into(), title: "slides.pdf".into(), path: Some("slides.pdf".into()), ..Default::default() }, NOW).unwrap();
        assert_eq!(member_role(&conn, mine.id, "fp-lou").unwrap().as_deref(), Some("editor"));
        assert_eq!(member_role(&conn, mine.id, "fp-stranger").unwrap(), None, "a device that is not a member gets nothing");
        let snap = snapshot(&conn, mine.id).unwrap();
        let text = snap.to_string();
        assert!(!text.contains("/home/me/secret") && !text.contains("fp-lou") && !text.contains("slides.pdf"), "no local path, fingerprint or kept file leaves: {text}");
        // On the member's device.
        let other = db::open_in_memory().unwrap();
        let copy = import_shared(&other, "fp-owner", "Sam", 7, "viewer", &snap, NOW).unwrap();
        assert_eq!((copy.role.as_str(), copy.owner.as_deref(), copy.remote_id), ("viewer", Some("fp-owner"), Some(7)));
        assert!(save(&other, &Project { name: "Pirate".into(), ..copy.clone() }, NOW).is_err(), "a viewer cannot change the copy");
        assert!(save_item(&other, &Item { project_id: copy.id, kind: "link".into(), title: "x".into(), ..Default::default() }, NOW).is_err());
        // The owner's next state replaces the copy, it never duplicates it.
        let again = import_shared(&other, "fp-owner", "Sam", 7, "editor", &snap, NOW + 5).unwrap();
        assert_eq!(again.id, copy.id);
        assert_eq!(list(&other).unwrap().len(), 1);
        assert_eq!(items(&other, copy.id).unwrap().iter().filter(|i| i.kind == "member").count(), 1);
    }

    #[test]
    fn maturity_moves_freely_and_each_change_is_dated_for_the_timeline() {
        let conn = db::open_in_memory().unwrap();
        let p = save(&conn, &Project { name: "Covoit".into(), ..Default::default() }, NOW).unwrap();
        // No imposed order: straight from idea to MVP, then back to prototype.
        let p = save(&conn, &Project { stage: "mvp".into(), ..p }, NOW + 10).unwrap();
        let p = save(&conn, &Project { stage: "prototype".into(), ..p }, NOW + 20).unwrap();
        let p = save(&conn, &Project { name: "Covoit'Tek".into(), ..p }, NOW + 30).unwrap();
        let stages: Vec<(String, i64)> = items(&conn, p.id).unwrap().into_iter().filter(|i| i.kind == "stage").map(|i| (i.title, i.created_at)).collect();
        assert_eq!(stages, vec![("mvp".to_string(), NOW + 10), ("prototype".to_string(), NOW + 20)], "a rename records nothing");
        // 1.2's names are still read, as their new places.
        assert_eq!(save(&conn, &Project { stage: "prep".into(), ..p.clone() }, NOW + 40).unwrap().stage, "concept");
        assert_eq!(stage_of("testing"), Some("final"));
        assert_eq!(stage_of("shipping"), None);
        assert!(save_item(&conn, &Item { project_id: p.id, kind: "stage".into(), title: "done".into(), ..Default::default() }, NOW).is_err(), "only a change of maturity writes a stage entry");
    }

    #[test]
    fn a_milestone_is_dated_when_reached_and_forgets_it_when_reopened() {
        let conn = db::open_in_memory().unwrap();
        let p = save(&conn, &Project { name: "Covoit".into(), ..Default::default() }, NOW).unwrap();
        let m = save_item(&conn, &Item { project_id: p.id, kind: "milestone".into(), title: "Prototype".into(), ..Default::default() }, NOW).unwrap();
        assert_eq!(m.done_at, None);
        let m = save_item(&conn, &Item { done: true, ..m }, NOW + 100).unwrap();
        assert_eq!(m.done_at, Some(NOW + 100));
        let m = save_item(&conn, &Item { title: "Prototype testé".into(), ..m }, NOW + 200).unwrap();
        assert_eq!(m.done_at, Some(NOW + 100), "editing a reached milestone keeps its date");
        assert_eq!(save_item(&conn, &Item { done: false, ..m }, NOW + 300).unwrap().done_at, None);
    }

    #[test]
    fn only_an_innovation_intranet_link_is_kept() {
        let conn = db::open_in_memory().unwrap();
        let with = |u: &str| {
            let mut f = Map::new();
            f.insert("innovationUrl".into(), Value::String(u.into()));
            save(&conn, &Project { name: "x".into(), fields: f, ..Default::default() }, NOW).unwrap().fields.get("innovationUrl").cloned()
        };
        assert_eq!(with(" https://innovation.epitech.eu/project/1234 "), Some(Value::String("https://innovation.epitech.eu/project/1234".into())));
        for bad in ["http://innovation.epitech.eu/project/1", "https://innovation.epitech.eu.evil.io/x", "https://evil.io/?https://innovation.epitech.eu/", "https://innovation.epitech.eu/a b", "javascript:alert(1)", "https://innovation.epitech.eu/../x"] {
            assert_eq!(with(bad), None, "{bad}");
        }
    }

    #[test]
    fn a_copy_from_an_older_owner_reads_its_stage_names() {
        let conn = db::open_in_memory().unwrap();
        let snap = serde_json::json!({ "name": "Robot", "stage": "testing", "fields": {}, "items": [{ "kind": "stage", "title": "prep", "createdAt": 5 }, { "kind": "stage", "title": "<b>", "createdAt": 6 }] });
        let copy = import_shared(&conn, "fp-owner", "Lou", 3, "viewer", &snap, NOW).unwrap();
        assert_eq!(copy.stage, "final");
        let stages: Vec<String> = items(&conn, copy.id).unwrap().into_iter().filter(|i| i.kind == "stage").map(|i| i.title).collect();
        assert_eq!(stages, vec!["concept".to_string()], "an old name is read as its new place, an unknown entry is dropped");
    }

    #[test]
    fn artix_structures_from_what_is_written_and_only_known_fields_come_back() {
        let conn = db::open_in_memory().unwrap();
        let bare = save(&conn, &Project { name: "Covoit".into(), ..Default::default() }, NOW).unwrap();
        assert_eq!(structure_prompt(&bare, &[]), None, "a name alone gives Artix nothing to build on");
        let mut f = Map::new();
        f.insert("problem".into(), Value::String("Trajets à vide, voir /home/camille/notes.md ou camille@epitech.eu".into()));
        let p = save(&conn, &Project { fields: f, ..bare }, NOW).unwrap();
        let prompt = structure_prompt(&p, &[]).unwrap();
        assert!(prompt.contains("Trajets à vide") && !prompt.contains("/home/camille") && !prompt.contains("camille@epitech.eu"), "{prompt}");
        assert!(prompt.contains("N'invente"));
        let answer = serde_json::json!({ "fields": [
            { "key": "solution", "value": " Une appli qui propose les trajets du jour ", "why": "Le problème cité." },
            { "key": "solution", "value": "Doublon", "why": "" },
            { "key": "repoPath", "value": "/etc/passwd", "why": "" },
            { "key": "audience", "value": "", "why": "vide" },
        ] });
        let got = parse_structure(&answer);
        assert_eq!(got, vec![FieldProposal { key: "solution".into(), value: "Une appli qui propose les trajets du jour".into(), why: "Le problème cité.".into() }]);
    }
}
