//! HUB ideas: the place where ideas become projects. An idea exists on its own, without a
//! project: a title, an optional body, a category, a maturity, and a place on the
//! constellation. Ideas, HUB projects, Brain Dump captures (notes) and Skill Tree skills are
//! the nodes of one graph; links join any two of them, once. An idea that becomes a project
//! (alone, or merged with others) stays: it keeps its history, points to the project and is
//! linked to it, and the project's journal says where it came from.
//!
//! Links are stored in a canonical order (the smaller node first), so `a—b` and `b—a` are the
//! same link. Artix may propose links (`suggest_prompt` / `parse_suggestions`); nothing is
//! stored until the student accepts one.

use crate::error::{AppError, Result};
use crate::hub::{self, Project};
use rusqlite::{params, Connection, OptionalExtension};
use serde::{Deserialize, Serialize};
use serde_json::{Map, Value};
use std::collections::{HashMap, HashSet};

/// What an idea is about. Chosen by the student or guessed by simple rules in the window.
pub const CATEGORIES: &[&str] = &["idea", "phrase", "problem", "technology", "inspiration", "concept", "improvement", "reflection"];
/// The kinds of free nodes kept in `hub_ideas` (an idea, or a technology, a piece of research,
/// an objective, a resource placed on the constellation).
pub const KINDS: &[&str] = &["idea", "technology", "research", "objective", "resource"];
/// How far an idea has been worked on. Becoming a project is told by `project_id`.
pub const MATURITY: &[&str] = &["raw", "explored", "solid"];
/// What a link can join: a row of `hub_ideas`, a HUB project, a capture, a Skill Tree skill.
pub const ENDPOINTS: &[&str] = &["idea", "project", "note", "skill"];
/// Group inks (the Riso inks that are not the app's two meaning inks).
pub const INKS: &[&str] = &["teal", "aqua", "sun", "pink", "green", "red", "ink"];
pub const ORIGINS: &[&str] = &["user", "suggested"];

const MAX_TITLE: usize = 200;
const MAX_BODY: usize = 20_000;
const MAX_REASON: usize = 300;
const MAX_COORD: f64 = 1_000_000.0;
const MAX_MERGE: usize = 50;

fn invalid(msg: impl Into<String>) -> AppError {
    AppError::new("invalid_idea", msg)
}

fn clip(s: &str, max: usize) -> String {
    s.trim().chars().take(max).collect()
}

#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", default)]
pub struct Idea {
    /// 0 for an idea that does not exist yet.
    pub id: i64,
    pub kind: String,
    pub title: String,
    pub body: String,
    pub category: String,
    pub maturity: String,
    pub x: Option<f64>,
    pub y: Option<f64>,
    pub group_id: Option<i64>,
    /// The project it became (alone or merged), when it did.
    pub project_id: Option<i64>,
    /// Where it came from: `capture:<id>` for a Brain Dump capture sent to HUB.
    pub source: Option<String>,
    pub created_at: i64,
    pub updated_at: i64,
}

#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", default)]
pub struct Group {
    pub id: i64,
    pub name: String,
    pub color: String,
}

/// One end of a link.
#[derive(Debug, Clone, Default, PartialEq, Eq, Hash, PartialOrd, Ord, Serialize, Deserialize)]
#[serde(default)]
pub struct Node {
    pub kind: String,
    pub id: String,
}

impl Node {
    pub fn new(kind: &str, id: impl ToString) -> Self {
        Node { kind: kind.to_string(), id: id.to_string() }
    }
}

#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", default)]
pub struct Link {
    pub id: i64,
    pub a: Node,
    pub b: Node,
    /// `user`, or `suggested` for a link Artix proposed and the student accepted.
    pub origin: String,
    pub reason: String,
    pub created_at: i64,
}

/// A node's position on the constellation.
#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct Place {
    pub kind: String,
    pub id: String,
    pub x: f64,
    pub y: f64,
}

const IDEA_COLS: &str = "id, kind, title, body, category, maturity, x, y, group_id, project_id, source, created_at, updated_at";

fn idea_row(r: &rusqlite::Row) -> rusqlite::Result<Idea> {
    Ok(Idea { id: r.get(0)?, kind: r.get(1)?, title: r.get(2)?, body: r.get(3)?, category: r.get(4)?, maturity: r.get(5)?, x: r.get(6)?, y: r.get(7)?, group_id: r.get(8)?, project_id: r.get(9)?, source: r.get(10)?, created_at: r.get(11)?, updated_at: r.get(12)? })
}

fn link_row(r: &rusqlite::Row) -> rusqlite::Result<Link> {
    Ok(Link { id: r.get(0)?, a: Node { kind: r.get(1)?, id: r.get(2)? }, b: Node { kind: r.get(3)?, id: r.get(4)? }, origin: r.get(5)?, reason: r.get(6)?, created_at: r.get(7)? })
}

const LINK_COLS: &str = "id, a_kind, a_id, b_kind, b_id, origin, reason, created_at";

pub fn list(conn: &Connection) -> Result<Vec<Idea>> {
    let mut st = conn.prepare(&format!("SELECT {IDEA_COLS} FROM hub_ideas ORDER BY created_at DESC, id DESC"))?;
    let rows = st.query_map([], idea_row)?;
    Ok(rows.collect::<std::result::Result<_, _>>()?)
}

pub fn get(conn: &Connection, id: i64) -> Result<Idea> {
    conn.query_row(&format!("SELECT {IDEA_COLS} FROM hub_ideas WHERE id = ?1"), [id], idea_row).optional()?.ok_or_else(|| AppError::new("not_found", "Cette idée n'existe plus"))
}

fn check_in(value: &str, allowed: &[&str], what: &str) -> Result<()> {
    if allowed.contains(&value) {
        Ok(())
    } else {
        Err(invalid(format!("{what} inconnue")))
    }
}

fn or_default<'a>(v: &'a str, d: &'a str) -> &'a str {
    if v.trim().is_empty() {
        d
    } else {
        v.trim()
    }
}

fn group_exists(conn: &Connection, id: i64) -> Result<bool> {
    Ok(conn.query_row("SELECT 1 FROM hub_groups WHERE id = ?1", [id], |_| Ok(())).optional()?.is_some())
}

fn coord(v: Option<f64>) -> Option<f64> {
    v.filter(|c| c.is_finite() && c.abs() < MAX_COORD)
}

/// Creates (`id == 0`) or updates an idea. An update never moves it (see `place`) nor changes
/// the project it became or where it came from.
pub fn save(conn: &Connection, idea: &Idea, now: i64) -> Result<Idea> {
    let body = clip(&idea.body, MAX_BODY);
    let mut title = clip(&idea.title, MAX_TITLE);
    if title.is_empty() && !body.is_empty() {
        title = clip(&crate::brain::title_of(&body), MAX_TITLE);
    }
    if title.is_empty() {
        return Err(invalid("Écris ton idée"));
    }
    let kind = or_default(&idea.kind, "idea");
    let category = or_default(&idea.category, "idea");
    let maturity = or_default(&idea.maturity, "raw");
    check_in(kind, KINDS, "Sorte de nœud")?;
    check_in(category, CATEGORIES, "Catégorie")?;
    check_in(maturity, MATURITY, "Maturité")?;
    let group = match idea.group_id {
        Some(g) if group_exists(conn, g)? => Some(g),
        Some(_) => return Err(AppError::new("not_found", "Ce groupe n'existe plus")),
        None => None,
    };
    if idea.id == 0 {
        conn.execute(
            "INSERT INTO hub_ideas (kind, title, body, category, maturity, x, y, group_id, created_at, updated_at) VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8, ?9, ?9)",
            params![kind, title, body, category, maturity, coord(idea.x), coord(idea.y), group, now],
        )?;
        return get(conn, conn.last_insert_rowid());
    }
    get(conn, idea.id)?;
    conn.execute(
        "UPDATE hub_ideas SET kind = ?1, title = ?2, body = ?3, category = ?4, maturity = ?5, group_id = ?6, updated_at = ?7 WHERE id = ?8",
        params![kind, title, body, category, maturity, group, now, idea.id],
    )?;
    get(conn, idea.id)
}

/// What a deletion removed, so that it can be put back (`restore`).
#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", default)]
pub struct Removed {
    pub idea: Idea,
    pub links: Vec<Link>,
}

/// Removes an idea and every link that touches it.
pub fn delete(conn: &Connection, id: i64) -> Result<Removed> {
    let idea = get(conn, id)?;
    let links = links_of(conn, &Node::new("idea", id))?;
    let tx = conn.unchecked_transaction()?;
    forget_node(&tx, &Node::new("idea", id))?;
    tx.execute("DELETE FROM hub_ideas WHERE id = ?1", [id])?;
    tx.commit()?;
    Ok(Removed { idea, links })
}

/// Puts a deleted idea back, with its id when it is still free, and the links whose other end
/// still exists.
pub fn restore(conn: &Connection, r: &Removed) -> Result<Idea> {
    let i = &r.idea;
    check_in(&i.kind, KINDS, "Sorte de nœud")?;
    check_in(&i.category, CATEGORIES, "Catégorie")?;
    check_in(&i.maturity, MATURITY, "Maturité")?;
    let title = clip(&i.title, MAX_TITLE);
    if title.is_empty() {
        return Err(invalid("Écris ton idée"));
    }
    let group = match i.group_id {
        Some(g) if group_exists(conn, g)? => Some(g),
        _ => None,
    };
    // Project and idea ids may be taken again by newer ones (no AUTOINCREMENT): a node born
    // after what pointed to it is someone else.
    let project = match i.project_id {
        Some(p) if born(conn, &Node::new("project", p))?.is_some_and(|b| b <= i.updated_at) => Some(p),
        _ => None,
    };
    // Ideas have no AUTOINCREMENT: a newer idea may have taken the id meanwhile.
    let taken = conn.query_row("SELECT 1 FROM hub_ideas WHERE id = ?1", [i.id], |_| Ok(())).optional()?.is_some();
    let tx = conn.unchecked_transaction()?;
    tx.execute(
        "INSERT INTO hub_ideas (id, kind, title, body, category, maturity, x, y, group_id, project_id, source, created_at, updated_at) VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8, ?9, ?10, ?11, ?12, ?13)",
        params![(!taken).then_some(i.id), i.kind, title, clip(&i.body, MAX_BODY), i.category, i.maturity, coord(i.x), coord(i.y), group, project, i.source.as_deref().map(|s| clip(s, 60)), i.created_at, i.updated_at],
    )?;
    let id = tx.last_insert_rowid();
    let (old, new) = (Node::new("idea", i.id), Node::new("idea", id));
    for l in r.links.iter().filter(|l| ORIGINS.contains(&l.origin.as_str())) {
        let other = if l.a == old { &l.b } else if l.b == old { &l.a } else { continue };
        if other == &old || !exists(&tx, other)? || born(&tx, other)?.is_some_and(|b| b > l.created_at) {
            continue;
        }
        let (a, b) = ordered(new.clone(), other.clone());
        tx.execute("INSERT OR IGNORE INTO hub_links (a_kind, a_id, b_kind, b_id, origin, reason, created_at) VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7)", params![a.kind, a.id, b.kind, b.id, l.origin, clip(&l.reason, MAX_REASON), l.created_at])?;
    }
    tx.commit()?;
    get(conn, id)
}

// ───────────────────────────── groups ─────────────────────────────

pub fn groups(conn: &Connection) -> Result<Vec<Group>> {
    let mut st = conn.prepare("SELECT id, name, color FROM hub_groups ORDER BY name COLLATE NOCASE, id")?;
    let rows = st.query_map([], |r| Ok(Group { id: r.get(0)?, name: r.get(1)?, color: r.get(2)? }))?;
    Ok(rows.collect::<std::result::Result<_, _>>()?)
}

pub fn save_group(conn: &Connection, g: &Group, now: i64) -> Result<Group> {
    let name = clip(&g.name, 60);
    if name.is_empty() {
        return Err(invalid("Donne un nom au groupe"));
    }
    let color = or_default(&g.color, "teal");
    check_in(color, INKS, "Encre")?;
    let id = if g.id == 0 {
        conn.execute("INSERT INTO hub_groups (name, color, created_at) VALUES (?1, ?2, ?3)", params![name, color, now])?;
        conn.last_insert_rowid()
    } else {
        if conn.execute("UPDATE hub_groups SET name = ?1, color = ?2 WHERE id = ?3", params![name, color, g.id])? == 0 {
            return Err(AppError::new("not_found", "Ce groupe n'existe plus"));
        }
        g.id
    };
    Ok(Group { id, name, color: color.to_string() })
}

/// Removes a group; its ideas stay, outside any group.
pub fn delete_group(conn: &Connection, id: i64) -> Result<()> {
    let tx = conn.unchecked_transaction()?;
    tx.execute("UPDATE hub_ideas SET group_id = NULL WHERE group_id = ?1", [id])?;
    tx.execute("DELETE FROM hub_groups WHERE id = ?1", [id])?;
    tx.commit()?;
    Ok(())
}

/// Puts several ideas in a group (or out of any, with `None`).
pub fn set_group(conn: &Connection, ids: &[i64], group: Option<i64>, now: i64) -> Result<()> {
    if let Some(g) = group {
        if !group_exists(conn, g)? {
            return Err(AppError::new("not_found", "Ce groupe n'existe plus"));
        }
    }
    let tx = conn.unchecked_transaction()?;
    for id in ids.iter().take(1000) {
        tx.execute("UPDATE hub_ideas SET group_id = ?1, updated_at = ?2 WHERE id = ?3", params![group, now, id])?;
    }
    tx.commit()?;
    Ok(())
}

// ───────────────────────────── links ─────────────────────────────

fn numeric(id: &str) -> Option<i64> {
    id.parse::<i64>().ok().filter(|n| *n > 0)
}

/// A node that a link may name: an existing idea, project or capture, or a skill id.
/// When an idea or a project was created (`None` for other kinds or a missing one).
fn born(conn: &Connection, n: &Node) -> Result<Option<i64>> {
    let sql = match n.kind.as_str() {
        "idea" => "SELECT created_at FROM hub_ideas WHERE id = ?1",
        "project" => "SELECT created_at FROM hub_projects WHERE id = ?1",
        _ => return Ok(None),
    };
    let Some(id) = numeric(&n.id) else { return Ok(None) };
    Ok(conn.query_row(sql, [id], |r| r.get(0)).optional()?)
}

pub fn exists(conn: &Connection, n: &Node) -> Result<bool> {
    let one = |sql: &str, id: i64| -> Result<bool> { Ok(conn.query_row(sql, [id], |_| Ok(())).optional()?.is_some()) };
    Ok(match (n.kind.as_str(), numeric(&n.id)) {
        ("idea", Some(id)) => one("SELECT 1 FROM hub_ideas WHERE id = ?1", id)?,
        ("project", Some(id)) => one("SELECT 1 FROM hub_projects WHERE id = ?1", id)?,
        ("note", Some(id)) => one("SELECT 1 FROM tasks WHERE id = ?1", id)?,
        // Skills come from MY Epitech's Skill Tree, which may not be synced on this device.
        ("skill", _) => valid_skill(&n.id),
        _ => false,
    })
}

fn valid_skill(id: &str) -> bool {
    let n = id.chars().count();
    (1..=120).contains(&n) && id.trim() == id && !id.chars().any(char::is_control)
}

fn check_node(conn: &Connection, n: &Node) -> Result<()> {
    if !ENDPOINTS.contains(&n.kind.as_str()) {
        return Err(invalid("Ce type d'élément ne se relie pas"));
    }
    if !exists(conn, n)? {
        return Err(AppError::new("not_found", "Un des deux éléments n'existe plus"));
    }
    Ok(())
}

/// The canonical order of a link's ends: the smaller node first.
pub fn ordered(a: Node, b: Node) -> (Node, Node) {
    if a <= b {
        (a, b)
    } else {
        (b, a)
    }
}

pub fn get_link(conn: &Connection, id: i64) -> Result<Link> {
    conn.query_row(&format!("SELECT {LINK_COLS} FROM hub_links WHERE id = ?1"), [id], link_row).optional()?.ok_or_else(|| AppError::new("not_found", "Ce lien n'existe plus"))
}

/// Joins two nodes. Refuses a node joined to itself and a link that already exists (in either
/// direction).
pub fn link(conn: &Connection, a: &Node, b: &Node, origin: &str, reason: &str, now: i64) -> Result<Link> {
    if a == b {
        return Err(AppError::new("self_link", "Un élément ne se relie pas à lui-même"));
    }
    check_in(origin, ORIGINS, "Origine")?;
    check_node(conn, a)?;
    check_node(conn, b)?;
    let (a, b) = ordered(a.clone(), b.clone());
    let found: Option<i64> = conn.query_row("SELECT id FROM hub_links WHERE a_kind = ?1 AND a_id = ?2 AND b_kind = ?3 AND b_id = ?4", params![a.kind, a.id, b.kind, b.id], |r| r.get(0)).optional()?;
    if found.is_some() {
        return Err(AppError::new("duplicate_link", "Ces deux éléments sont déjà reliés"));
    }
    conn.execute("INSERT INTO hub_links (a_kind, a_id, b_kind, b_id, origin, reason, created_at) VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7)", params![a.kind, a.id, b.kind, b.id, origin, clip(reason, MAX_REASON), now])?;
    get_link(conn, conn.last_insert_rowid())
}

/// Removes a link and returns it (for "Annuler").
pub fn unlink(conn: &Connection, id: i64) -> Result<Link> {
    let l = get_link(conn, id)?;
    conn.execute("DELETE FROM hub_links WHERE id = ?1", [id])?;
    Ok(l)
}

pub fn links(conn: &Connection) -> Result<Vec<Link>> {
    let mut st = conn.prepare(&format!("SELECT {LINK_COLS} FROM hub_links ORDER BY id"))?;
    let rows = st.query_map([], link_row)?;
    Ok(rows.collect::<std::result::Result<_, _>>()?)
}

fn links_of(conn: &Connection, n: &Node) -> Result<Vec<Link>> {
    let mut st = conn.prepare(&format!("SELECT {LINK_COLS} FROM hub_links WHERE (a_kind = ?1 AND a_id = ?2) OR (b_kind = ?1 AND b_id = ?2) ORDER BY id"))?;
    let rows = st.query_map(params![n.kind, n.id], link_row)?;
    Ok(rows.collect::<std::result::Result<_, _>>()?)
}

/// Every trace of a node in the graph: its links and its place.
fn forget_node(conn: &Connection, n: &Node) -> Result<()> {
    conn.execute("DELETE FROM hub_links WHERE (a_kind = ?1 AND a_id = ?2) OR (b_kind = ?1 AND b_id = ?2)", params![n.kind, n.id])?;
    conn.execute("DELETE FROM hub_places WHERE kind = ?1 AND id = ?2", params![n.kind, n.id])?;
    Ok(())
}

/// A HUB project is deleted: its links and place go, the ideas it came from stay (no project).
pub fn forget_project(conn: &Connection, id: i64) -> Result<()> {
    forget_node(conn, &Node::new("project", id))?;
    conn.execute("UPDATE hub_ideas SET project_id = NULL WHERE project_id = ?1", [id])?;
    Ok(())
}

// ───────────────────────────── places ─────────────────────────────

/// Saves positions on the constellation (ideas in their row, other nodes in `hub_places`).
/// Unknown nodes and impossible coordinates are skipped.
pub fn place(conn: &Connection, places: &[Place]) -> Result<usize> {
    let tx = conn.unchecked_transaction()?;
    let mut n = 0;
    for p in places.iter().take(2000) {
        if coord(Some(p.x)).is_none() || coord(Some(p.y)).is_none() {
            continue;
        }
        n += match (p.kind.as_str(), numeric(&p.id)) {
            ("idea", Some(id)) => tx.execute("UPDATE hub_ideas SET x = ?1, y = ?2 WHERE id = ?3", params![p.x, p.y, id])?,
            ("project" | "note" | "skill", _) if exists(&tx, &Node::new(&p.kind, &p.id))? => tx.execute("INSERT INTO hub_places (kind, id, x, y) VALUES (?1, ?2, ?3, ?4) ON CONFLICT (kind, id) DO UPDATE SET x = excluded.x, y = excluded.y", params![p.kind, p.id, p.x, p.y])?,
            _ => 0,
        };
    }
    tx.commit()?;
    Ok(n)
}

fn places(conn: &Connection) -> Result<Vec<Place>> {
    let mut st = conn.prepare("SELECT kind, id, x, y FROM hub_places")?;
    let rows = st.query_map([], |r| Ok(Place { kind: r.get(0)?, id: r.get(1)?, x: r.get(2)?, y: r.get(3)? }))?;
    Ok(rows.collect::<std::result::Result<_, _>>()?)
}

// ───────────────────────────── ideas to projects ─────────────────────────────

fn free(conn: &Connection, idea: &Idea) -> Result<()> {
    if let Some(p) = idea.project_id {
        if hub::get(conn, p).is_ok() {
            return Err(AppError::new("already_project", format!("« {} » est déjà devenue un projet", clip(&idea.title, 60))));
        }
    }
    Ok(())
}

fn first_paragraph(s: &str) -> String {
    clip(s.split("\n\n").next().unwrap_or(""), 300)
}

fn journal(conn: &Connection, project: i64, title: &str, body: &str, now: i64) -> Result<()> {
    hub::save_item(conn, &hub::Item { project_id: project, kind: "log".into(), title: clip(title, 200), body: clip(body, 8000), ..Default::default() }, now)?;
    Ok(())
}

fn became(conn: &Connection, idea: &Idea, project: i64, reason: &str, now: i64) -> Result<()> {
    conn.execute("UPDATE hub_ideas SET project_id = ?1, updated_at = ?2 WHERE id = ?3", params![project, now, idea.id])?;
    let (a, b) = ordered(Node::new("idea", idea.id), Node::new("project", project));
    conn.execute("INSERT OR IGNORE INTO hub_links (a_kind, a_id, b_kind, b_id, origin, reason, created_at) VALUES (?1, ?2, ?3, ?4, 'user', ?5, ?6)", params![a.kind, a.id, b.kind, b.id, reason, now])?;
    Ok(())
}

/// Turns one idea into a new HUB project. The idea stays, linked to the project, and the
/// project's journal tells where it came from.
pub fn promote(conn: &Connection, id: i64, name: Option<&str>, now: i64) -> Result<Project> {
    let idea = get(conn, id)?;
    free(conn, &idea)?;
    let name = name.map(|n| clip(n, 120)).filter(|n| !n.is_empty()).unwrap_or_else(|| clip(&idea.title, 120));
    let mut fields = Map::new();
    if !idea.body.trim().is_empty() {
        fields.insert("pitch".into(), Value::String(first_paragraph(&idea.body)));
        fields.insert("description".into(), Value::String(clip(&idea.body, 8000)));
    }
    if idea.category == "problem" {
        fields.insert("problem".into(), Value::String(clip(if idea.body.trim().is_empty() { &idea.title } else { &idea.body }, 8000)));
    }
    if idea.kind == "technology" || idea.category == "technology" {
        fields.insert("technologies".into(), Value::Array(vec![Value::String(clip(&idea.title, 200))]));
    }
    let tx = conn.unchecked_transaction()?;
    let p = hub::save(&tx, &Project { name, fields, ..Default::default() }, now)?;
    journal(&tx, p.id, &format!("Né de l'idée « {} »", clip(&idea.title, 150)), &idea.body, now)?;
    became(&tx, &idea, p.id, "Devenue ce projet", now)?;
    tx.commit()?;
    hub::get(conn, p.id)
}

/// Idea Fusion: several ideas become one new HUB project. Each idea stays, linked to it.
pub fn merge(conn: &Connection, ids: &[i64], name: &str, now: i64) -> Result<Project> {
    let mut seen = HashSet::new();
    let ids: Vec<i64> = ids.iter().copied().filter(|i| seen.insert(*i)).collect();
    if ids.len() < 2 {
        return Err(invalid("Choisis au moins deux idées à fusionner"));
    }
    if ids.len() > MAX_MERGE {
        return Err(invalid(format!("Au plus {MAX_MERGE} idées à la fois")));
    }
    let name = clip(name, 120);
    if name.is_empty() {
        return Err(invalid("Donne un nom au projet"));
    }
    let ideas: Vec<Idea> = ids.iter().map(|i| get(conn, *i)).collect::<Result<_>>()?;
    for i in &ideas {
        free(conn, i)?;
    }
    let mut fields = Map::new();
    let description: Vec<String> = ideas.iter().map(|i| if i.body.trim().is_empty() { format!("- {}", i.title) } else { format!("- {} : {}", i.title, first_paragraph(&i.body)) }).collect();
    fields.insert("description".into(), Value::String(clip(&description.join("\n"), 8000)));
    let tech: Vec<Value> = ideas.iter().filter(|i| i.kind == "technology" || i.category == "technology").map(|i| Value::String(clip(&i.title, 200))).collect();
    if !tech.is_empty() {
        fields.insert("technologies".into(), Value::Array(tech));
    }
    if let Some(p) = ideas.iter().find(|i| i.category == "problem") {
        fields.insert("problem".into(), Value::String(clip(if p.body.trim().is_empty() { &p.title } else { &p.body }, 8000)));
    }
    let tx = conn.unchecked_transaction()?;
    let p = hub::save(&tx, &Project { name, fields, ..Default::default() }, now)?;
    let titles: Vec<String> = ideas.iter().map(|i| format!("- {}", i.title)).collect();
    journal(&tx, p.id, &format!("Né de la fusion de {} idées", ideas.len()), &titles.join("\n"), now)?;
    for i in &ideas {
        became(&tx, i, p.id, "Fusionnée dans ce projet", now)?;
    }
    tx.commit()?;
    hub::get(conn, p.id)
}

/// A Brain Dump capture of the inbox goes to HUB: it becomes an idea and leaves the inbox
/// (archived, so that "Annuler" can bring it back).
pub fn from_capture(conn: &Connection, capture: i64, category: &str, now: i64) -> Result<Idea> {
    let c = crate::brain::get(conn, capture)?;
    if c.kind != "idea" || c.archived_at.is_some() {
        return Err(invalid("Seule une capture de l'Inbox part vers HUB"));
    }
    let category = or_default(category, "idea");
    check_in(category, CATEGORIES, "Catégorie")?;
    let body = if c.text.trim() == c.title.trim() { String::new() } else { c.text.clone() };
    let tx = conn.unchecked_transaction()?;
    let idea = save(&tx, &Idea { title: c.title.clone(), body, category: category.into(), ..Default::default() }, now)?;
    tx.execute("UPDATE hub_ideas SET source = ?1 WHERE id = ?2", params![format!("capture:{capture}"), idea.id])?;
    crate::brain::set_archived(&tx, capture, true, now)?;
    tx.commit()?;
    get(conn, idea.id)
}

// ───────────────────────────── the graph ─────────────────────────────

#[derive(Debug, Clone, Default, PartialEq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct ProjectNode {
    pub id: i64,
    pub name: String,
    pub stage: String,
    pub pitch: Option<String>,
    pub cover: Option<String>,
}

#[derive(Debug, Clone, Default, PartialEq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct NoteNode {
    pub id: i64,
    pub title: String,
    pub ctype: String,
}

/// Everything the constellation draws. Links whose other end is gone (a capture deleted from
/// the planning, for instance) are left out. Capture ids are never reused (AUTOINCREMENT).
#[derive(Debug, Clone, Default, PartialEq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Graph {
    pub ideas: Vec<Idea>,
    pub groups: Vec<Group>,
    pub links: Vec<Link>,
    pub places: Vec<Place>,
    pub projects: Vec<ProjectNode>,
    pub notes: Vec<NoteNode>,
}

pub fn graph(conn: &Connection) -> Result<Graph> {
    let ideas = list(conn)?;
    let projects: Vec<ProjectNode> = hub::list(conn)?
        .into_iter()
        .map(|p| ProjectNode { id: p.id, stage: p.stage, pitch: p.fields.get("pitch").and_then(|v| v.as_str()).map(str::to_string), cover: p.fields.get("cover").and_then(|v| v.as_str()).map(str::to_string), name: p.name })
        .collect();
    let idea_ids: HashSet<String> = ideas.iter().map(|i| i.id.to_string()).collect();
    let project_ids: HashSet<String> = projects.iter().map(|p| p.id.to_string()).collect();
    let mut notes: HashMap<String, NoteNode> = HashMap::new();
    let mut kept = Vec::new();
    for l in links(conn)? {
        let mut ok = true;
        for n in [&l.a, &l.b] {
            ok &= match n.kind.as_str() {
                "idea" => idea_ids.contains(&n.id),
                "project" => project_ids.contains(&n.id),
                "skill" => valid_skill(&n.id),
                "note" => match notes.get(&n.id) {
                    Some(_) => true,
                    None => match numeric(&n.id).map(|id| crate::brain::get(conn, id)) {
                        Some(Ok(c)) => {
                            notes.insert(n.id.clone(), NoteNode { id: c.id, title: c.title, ctype: c.ctype });
                            true
                        }
                        _ => false,
                    },
                },
                _ => false,
            };
        }
        if ok {
            kept.push(l);
        }
    }
    let mut notes: Vec<NoteNode> = notes.into_values().collect();
    notes.sort_by_key(|n| n.id);
    Ok(Graph { ideas, groups: groups(conn)?, links: kept, places: places(conn)?, projects, notes })
}

// ───────────────────────────── Artix's link suggestions ─────────────────────────────

/// What Artix answers: pairs of the short names it was given, with a reason.
pub const SUGGEST_SCHEMA: &str = r#"{"type":"object","properties":{"links":{"type":"array","items":{"type":"object","properties":{"a":{"type":"string"},"b":{"type":"string"},"reason":{"type":"string"}},"required":["a","b","reason"]}}},"required":["links"]}"#;

const PROMPT_IDEAS: usize = 120;
const PROMPT_PROJECTS: usize = 40;
const MAX_SUGGESTIONS: usize = 12;

/// Text that may leave the machine for the model: no paths, no addresses, nothing that looks
/// like a key or a token.
pub fn redact(text: &str) -> String {
    let words: Vec<String> = text
        .split_whitespace()
        .map(|w| {
            let bare = w.trim_matches(|c: char| "()[]{}<>\"'«»,;.!?".contains(c));
            let pathish = bare.starts_with('/') || bare.starts_with("~/") || bare.starts_with("./") || bare.starts_with("../") || bare.contains('\\') || (bare.len() > 2 && bare.as_bytes()[1] == b':' && bare.as_bytes()[0].is_ascii_alphabetic() && bare[2..].starts_with('\\'));
            let address = bare.contains("://") || (bare.contains('@') && bare.contains('.'));
            let secretish = bare.chars().count() >= 24 && bare.chars().all(|c| c.is_ascii_alphanumeric() || "-_=+/".contains(c)) && bare.chars().any(|c| c.is_ascii_digit()) && bare.chars().any(|c| c.is_ascii_alphabetic());
            if pathish {
                "[chemin]".to_string()
            } else if address {
                "[adresse]".to_string()
            } else if secretish {
                "[masqué]".to_string()
            } else {
                w.to_string()
            }
        })
        .collect();
    crate::ai::secrets::scrub(&words.join(" "))
}

fn excerpt(s: &str, max: usize) -> String {
    let one: String = s.split_whitespace().collect::<Vec<_>>().join(" ");
    let cut: String = one.chars().take(max).collect();
    if one.chars().count() > max {
        format!("{cut}…")
    } else {
        cut
    }
}

/// The prompt for Artix and the nodes it names (`n1` is `nodes[0]`). `None` when there is not
/// enough to link (fewer than two nodes).
pub fn suggest_prompt(g: &Graph) -> Option<(String, Vec<Node>)> {
    let mut nodes = Vec::new();
    let mut lines = Vec::new();
    let mut ideas: Vec<&Idea> = g.ideas.iter().collect();
    ideas.sort_by_key(|i| std::cmp::Reverse(i.updated_at));
    for i in ideas.into_iter().take(PROMPT_IDEAS) {
        nodes.push(Node::new("idea", i.id));
        let body = if i.body.trim().is_empty() { String::new() } else { format!(" — {}", redact(&excerpt(&i.body, 160))) };
        lines.push(format!("n{} [{} · {}] {}{}", nodes.len(), i.kind, i.category, redact(&excerpt(&i.title, 120)), body));
    }
    for p in g.projects.iter().filter(|p| p.stage != "archived").take(PROMPT_PROJECTS) {
        nodes.push(Node::new("project", p.id));
        let pitch = p.pitch.as_deref().map(|s| format!(" — {}", redact(&excerpt(s, 160)))).unwrap_or_default();
        lines.push(format!("n{} [projet HUB] {}{}", nodes.len(), redact(&excerpt(&p.name, 120)), pitch));
    }
    if nodes.len() < 2 {
        return None;
    }
    let index: HashMap<&Node, usize> = nodes.iter().enumerate().map(|(i, n)| (n, i + 1)).collect();
    let existing: Vec<String> = g.links.iter().filter_map(|l| Some(format!("n{} — n{}", index.get(&l.a)?, index.get(&l.b)?))).collect();
    let prompt = format!(
        "Tu aides un étudiant à organiser ses idées de projets dans TekBoard. Voici ses idées et ses projets, chacun avec un nom court (n1, n2…). Propose au plus {MAX_SUGGESTIONS} liens utiles entre deux éléments qui se nourrissent vraiment (même problème, une technologie qui sert une idée, une idée qui complète un projet). Pour chaque lien, une raison courte et concrète en français (une phrase). Ne propose aucun lien déjà présent, aucun lien d'un élément vers lui-même, et rien si tu n'es pas sûr. Réponds uniquement avec l'objet JSON demandé, en utilisant les noms courts.\n\nÉléments :\n{}\n\nLiens déjà présents :\n{}",
        lines.join("\n"),
        if existing.is_empty() { "(aucun)".into() } else { existing.join("\n") }
    );
    Some((prompt, nodes))
}

#[derive(Debug, Clone, PartialEq, Serialize)]
pub struct Suggestion {
    pub a: Node,
    pub b: Node,
    pub reason: String,
}

/// Keeps the suggestions that name two known, different nodes not already linked, once each.
pub fn parse_suggestions(answer: &Value, nodes: &[Node], existing: &[Link]) -> Vec<Suggestion> {
    let pick = |v: &Value| -> Option<Node> {
        let s = v.as_str()?.trim().trim_start_matches(['n', 'N']);
        let i: usize = s.parse().ok()?;
        nodes.get(i.checked_sub(1)?).cloned()
    };
    let mut seen: HashSet<(Node, Node)> = existing.iter().map(|l| ordered(l.a.clone(), l.b.clone())).collect();
    let mut out = Vec::new();
    for s in answer["links"].as_array().into_iter().flatten() {
        let (Some(a), Some(b)) = (pick(&s["a"]), pick(&s["b"])) else { continue };
        if a == b {
            continue;
        }
        let pair = ordered(a, b);
        if !seen.insert(pair.clone()) {
            continue;
        }
        out.push(Suggestion { a: pair.0, b: pair.1, reason: clip(s["reason"].as_str().unwrap_or(""), 200) });
        if out.len() == MAX_SUGGESTIONS {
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

    fn idea(conn: &Connection, title: &str) -> Idea {
        save(conn, &Idea { title: title.into(), ..Default::default() }, NOW).unwrap()
    }

    #[test]
    fn an_idea_needs_words_and_known_values_only() {
        let conn = db::open_in_memory().unwrap();
        assert!(save(&conn, &Idea::default(), NOW).is_err());
        let i = save(&conn, &Idea { body: "Un bot Discord qui rappelle les rendus\net leur barème".into(), ..Default::default() }, NOW).unwrap();
        assert_eq!(i.title, "Un bot Discord qui rappelle les rendus", "the title comes from the first line");
        assert_eq!((i.kind.as_str(), i.category.as_str(), i.maturity.as_str(), i.project_id), ("idea", "idea", "raw", None));
        for bad in [Idea { title: "x".into(), category: "spam".into(), ..Default::default() }, Idea { title: "x".into(), maturity: "done".into(), ..Default::default() }, Idea { title: "x".into(), kind: "task".into(), ..Default::default() }, Idea { title: "x".into(), group_id: Some(99), ..Default::default() }] {
            assert!(save(&conn, &bad, NOW).is_err());
        }
        let edited = save(&conn, &Idea { title: "Bot de rappels".into(), category: "concept".into(), maturity: "explored".into(), x: Some(500.0), ..i.clone() }, NOW + 5).unwrap();
        assert_eq!((edited.title.as_str(), edited.category.as_str(), edited.maturity.as_str(), edited.updated_at), ("Bot de rappels", "concept", "explored", NOW + 5));
        assert_eq!(edited.x, None, "an edit never moves an idea");
        assert_eq!(list(&conn).unwrap().len(), 1);
    }

    #[test]
    fn a_link_exists_once_never_to_itself_and_only_between_real_nodes() {
        let conn = db::open_in_memory().unwrap();
        let (a, b) = (idea(&conn, "Covoiturage"), idea(&conn, "Emploi du temps"));
        let (na, nb) = (Node::new("idea", a.id), Node::new("idea", b.id));
        let l = link(&conn, &nb, &na, "user", "Même public", NOW).unwrap();
        assert_eq!((l.a.clone(), l.b.clone()), ordered(na.clone(), nb.clone()), "stored in canonical order");
        assert_eq!(link(&conn, &na, &nb, "user", "", NOW).unwrap_err().code(), "duplicate_link", "the other direction is the same link");
        assert_eq!(link(&conn, &na, &na, "user", "", NOW).unwrap_err().code(), "self_link");
        assert!(link(&conn, &na, &Node::new("idea", 404), "user", "", NOW).is_err());
        assert!(link(&conn, &na, &Node::new("project", 1), "user", "", NOW).is_err(), "no such project");
        assert!(link(&conn, &na, &Node::new("repo", "/home/x"), "user", "", NOW).is_err(), "unknown kind");
        assert!(link(&conn, &na, &Node::new("skill", "c:tech/u1/s2"), "magic", "", NOW).is_err(), "unknown origin");
        let s = link(&conn, &na, &Node::new("skill", "c:tech/u1/s2"), "suggested", "Pointeurs", NOW).unwrap();
        assert_eq!(s.origin, "suggested");
        assert_eq!(unlink(&conn, l.id).unwrap().id, l.id);
        assert_eq!(links(&conn).unwrap().len(), 1);
    }

    #[test]
    fn deleting_cleans_up_and_undo_puts_back_what_still_exists() {
        let conn = db::open_in_memory().unwrap();
        let g = save_group(&conn, &Group { name: "Campus".into(), color: "aqua".into(), ..Default::default() }, NOW).unwrap();
        assert!(save_group(&conn, &Group { name: "x".into(), color: "#ff00ff".into(), ..Default::default() }, NOW).is_err());
        let a = save(&conn, &Idea { title: "Covoiturage".into(), group_id: Some(g.id), ..Default::default() }, NOW).unwrap();
        let b = idea(&conn, "Parking");
        let c = idea(&conn, "Trajets du soir");
        link(&conn, &Node::new("idea", a.id), &Node::new("idea", b.id), "user", "", NOW).unwrap();
        link(&conn, &Node::new("idea", a.id), &Node::new("idea", c.id), "user", "", NOW).unwrap();
        link(&conn, &Node::new("idea", b.id), &Node::new("idea", c.id), "user", "", NOW).unwrap();
        place(&conn, &[Place { kind: "idea".into(), id: a.id.to_string(), x: 10.0, y: -4.5 }]).unwrap();
        let removed = delete(&conn, a.id).unwrap();
        assert_eq!(removed.links.len(), 2);
        assert_eq!(links(&conn).unwrap().len(), 1, "only the links of the deleted idea go");
        // Meanwhile one of its neighbours is deleted too: that link cannot come back.
        delete(&conn, c.id).unwrap();
        let back = restore(&conn, &removed).unwrap();
        assert_eq!((back.id, back.x, back.y, back.group_id), (a.id, Some(10.0), Some(-4.5), Some(g.id)));
        assert_eq!(links(&conn).unwrap().len(), 1, "a—b is back; a—c and b—c went with c");
        // Undoing twice, or after a newer idea took the id, never overwrites another idea.
        let again = restore(&conn, &removed).unwrap();
        assert_ne!(again.id, a.id);
        assert_eq!(get(&conn, a.id).unwrap().title, "Covoiturage");
        delete_group(&conn, g.id).unwrap();
        assert_eq!(get(&conn, a.id).unwrap().group_id, None, "the ideas of a deleted group stay");
    }

    #[test]
    fn undo_never_ties_an_idea_to_a_newer_project_that_took_the_id() {
        let conn = db::open_in_memory().unwrap();
        let a = idea(&conn, "Robot");
        let p = promote(&conn, a.id, None, NOW).unwrap();
        let removed = delete(&conn, a.id).unwrap();
        hub::delete(&conn, p.id).unwrap();
        let other = hub::save(&conn, &Project { name: "Autre".into(), ..Default::default() }, NOW + 60).unwrap();
        assert_eq!(other.id, p.id, "SQLite gave the id again");
        let back = restore(&conn, &removed).unwrap();
        assert_eq!(back.project_id, None);
        assert!(links(&conn).unwrap().is_empty(), "no link to the newer project");
    }

    #[test]
    fn deleting_a_project_keeps_the_ideas_it_came_from() {
        let conn = db::open_in_memory().unwrap();
        let a = idea(&conn, "Covoiturage");
        let p = promote(&conn, a.id, None, NOW).unwrap();
        place(&conn, &[Place { kind: "project".into(), id: p.id.to_string(), x: 1.0, y: 2.0 }]).unwrap();
        assert_eq!(graph(&conn).unwrap().places.len(), 1);
        hub::delete(&conn, p.id).unwrap();
        let g = graph(&conn).unwrap();
        assert_eq!((g.ideas.len(), g.links.len(), g.places.len()), (1, 0, 0));
        assert_eq!(g.ideas[0].project_id, None);
        assert!(promote(&conn, a.id, None, NOW).is_ok(), "free again once its project is gone");
    }

    #[test]
    fn an_idea_becomes_a_project_and_keeps_its_link_and_history() {
        let conn = db::open_in_memory().unwrap();
        let a = save(&conn, &Idea { title: "Covoiturage étudiant".into(), body: "Les étudiants qui habitent loin arrivent seuls.\n\nUne appli propose les trajets du jour.".into(), category: "problem".into(), ..Default::default() }, NOW).unwrap();
        let p = promote(&conn, a.id, Some("Covoit'Tek"), NOW + 60).unwrap();
        assert_eq!((p.name.as_str(), p.stage.as_str()), ("Covoit'Tek", "idea"));
        assert_eq!(p.fields["pitch"], "Les étudiants qui habitent loin arrivent seuls.");
        assert!(p.fields.contains_key("problem"));
        let after = get(&conn, a.id).unwrap();
        assert_eq!((after.project_id, after.created_at), (Some(p.id), NOW), "the idea stays, with its date");
        let g = graph(&conn).unwrap();
        assert!(g.links.iter().any(|l| l.a == Node::new("idea", a.id) && l.b == Node::new("project", p.id)));
        let log = hub::items(&conn, p.id).unwrap();
        assert!(log.iter().any(|i| i.kind == "log" && i.title.contains("Covoiturage étudiant")), "the journal tells where it came from");
        assert_eq!(promote(&conn, a.id, None, NOW).unwrap_err().code(), "already_project");
    }

    #[test]
    fn several_ideas_merge_into_one_new_project() {
        let conn = db::open_in_memory().unwrap();
        let a = save(&conn, &Idea { title: "Trajets partagés".into(), body: "Proposer des trajets.".into(), ..Default::default() }, NOW).unwrap();
        let b = save(&conn, &Idea { title: "Rust".into(), kind: "technology".into(), ..Default::default() }, NOW).unwrap();
        let c = save(&conn, &Idea { title: "Arriver seul en voiture".into(), category: "problem".into(), ..Default::default() }, NOW).unwrap();
        assert!(merge(&conn, &[a.id, a.id], "X", NOW).is_err(), "two different ideas at least");
        assert!(merge(&conn, &[a.id, b.id], "  ", NOW).is_err(), "a name is needed");
        assert!(merge(&conn, &[a.id, 999], "X", NOW).is_err());
        let p = merge(&conn, &[a.id, b.id, c.id], "Covoit'Tek", NOW).unwrap();
        assert_eq!(p.fields["technologies"], serde_json::json!(["Rust"]));
        assert_eq!(p.fields["problem"], "Arriver seul en voiture");
        assert!(p.fields["description"].as_str().unwrap().contains("Trajets partagés : Proposer des trajets."));
        for id in [a.id, b.id, c.id] {
            assert_eq!(get(&conn, id).unwrap().project_id, Some(p.id));
        }
        assert_eq!(graph(&conn).unwrap().links.len(), 3);
        assert!(hub::items(&conn, p.id).unwrap().iter().any(|i| i.title == "Né de la fusion de 3 idées"));
        assert_eq!(merge(&conn, &[a.id, b.id], "Encore", NOW).unwrap_err().code(), "already_project");
    }

    #[test]
    fn positions_are_kept_for_every_kind_of_node_and_nonsense_is_skipped() {
        let conn = db::open_in_memory().unwrap();
        let a = idea(&conn, "Covoiturage");
        let p = hub::save(&conn, &Project { name: "Covoit".into(), ..Default::default() }, NOW).unwrap();
        let n = place(
            &conn,
            &[
                Place { kind: "idea".into(), id: a.id.to_string(), x: 12.5, y: 40.0 },
                Place { kind: "project".into(), id: p.id.to_string(), x: -3.0, y: 8.0 },
                Place { kind: "project".into(), id: p.id.to_string(), x: -4.0, y: 9.0 },
                Place { kind: "project".into(), id: "77".into(), x: 0.0, y: 0.0 },
                Place { kind: "idea".into(), id: a.id.to_string(), x: f64::NAN, y: 0.0 },
                Place { kind: "repo".into(), id: "/etc".into(), x: 0.0, y: 0.0 },
            ],
        )
        .unwrap();
        assert_eq!(n, 3);
        let g = graph(&conn).unwrap();
        assert_eq!((g.ideas[0].x, g.ideas[0].y), (Some(12.5), Some(40.0)));
        assert_eq!(g.places, vec![Place { kind: "project".into(), id: p.id.to_string(), x: -4.0, y: 9.0 }], "upserted, not duplicated");
    }

    #[test]
    fn a_capture_of_the_inbox_goes_to_hub_and_leaves_the_inbox() {
        let conn = db::open_in_memory().unwrap();
        let c = crate::brain::save(&conn, "Un tableau des salles libres\nà partir de l'intranet", None, NOW).unwrap();
        let i = from_capture(&conn, c.id, "inspiration", NOW).unwrap();
        assert_eq!((i.title.as_str(), i.category.as_str(), i.source.clone()), ("Un tableau des salles libres", "inspiration", Some(format!("capture:{}", c.id))));
        assert!(i.body.contains("intranet"));
        assert!(crate::brain::get(&conn, c.id).unwrap().archived_at.is_some(), "it left the inbox");
        assert!(from_capture(&conn, c.id, "idea", NOW).is_err(), "only once");
        let other = crate::brain::save(&conn, "Autre", None, NOW).unwrap();
        assert!(from_capture(&conn, other.id, "nonsense", NOW).is_err());
    }

    #[test]
    fn links_to_a_deleted_capture_are_left_out_of_the_graph() {
        let conn = db::open_in_memory().unwrap();
        let a = idea(&conn, "Covoiturage");
        let c = crate::brain::save(&conn, "Note sur les parkings", None, NOW).unwrap();
        link(&conn, &Node::new("idea", a.id), &Node::new("note", c.id), "user", "", NOW).unwrap();
        assert_eq!(graph(&conn).unwrap().notes.len(), 1);
        crate::brain::delete(&conn, c.id).unwrap();
        let g = graph(&conn).unwrap();
        assert!(g.links.is_empty() && g.notes.is_empty());
    }

    #[test]
    fn what_artix_reads_has_no_path_address_or_key() {
        let r = redact("Lire /home/camille/projets/secret.txt et ~/notes puis https://exemple.fr/?token=abc ou camille@exemple.fr avec sk1234567890abcdefghijklmnop");
        for leak in ["/home/camille", "~/notes", "https://", "camille@", "sk1234567890"] {
            assert!(!r.contains(leak), "{leak} leaked in {r}");
        }
        assert!(r.starts_with("Lire [chemin]"));
        assert_eq!(redact("Un bot Discord pour les rendus"), "Un bot Discord pour les rendus");
    }

    #[test]
    fn suggestions_name_known_nodes_once_and_never_an_existing_link() {
        let conn = db::open_in_memory().unwrap();
        let a = idea(&conn, "Covoiturage");
        let b = idea(&conn, "Emploi du temps");
        let c = idea(&conn, "Notifications");
        link(&conn, &Node::new("idea", a.id), &Node::new("idea", b.id), "user", "", NOW).unwrap();
        let g = graph(&conn).unwrap();
        let (prompt, nodes) = suggest_prompt(&g).unwrap();
        assert_eq!(nodes.len(), 3);
        assert!(prompt.contains("Liens déjà présents") && prompt.contains(" — n"));
        let pos = |id: i64| format!("n{}", nodes.iter().position(|n| *n == Node::new("idea", id)).unwrap() + 1);
        let answer = serde_json::json!({ "links": [
            { "a": pos(a.id), "b": pos(b.id), "reason": "déjà là" },
            { "a": pos(b.id), "b": pos(c.id), "reason": "Les horaires déclenchent les rappels" },
            { "a": pos(c.id), "b": pos(b.id), "reason": "doublon inversé" },
            { "a": pos(c.id), "b": pos(c.id), "reason": "lui-même" },
            { "a": "n99", "b": pos(a.id), "reason": "inconnu" },
            { "a": 3, "b": pos(a.id), "reason": "pas un nom" }
        ]});
        let s = parse_suggestions(&answer, &nodes, &g.links);
        assert_eq!(s.len(), 1);
        assert_eq!((s[0].a.clone(), s[0].b.clone()), ordered(Node::new("idea", b.id), Node::new("idea", c.id)));
        assert_eq!(s[0].reason, "Les horaires déclenchent les rappels");
        assert!(suggest_prompt(&Graph { ideas: vec![a], ..Default::default() }).is_none(), "nothing to link with one idea");
    }
}
