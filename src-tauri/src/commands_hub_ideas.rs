//! HUB ideas commands (see `hub_ideas`): the graph the constellation draws, ideas, groups,
//! links, positions, ideas becoming projects, and Artix's link suggestions.

use crate::ai::{provider, runner};
use crate::commands::{now, AppState};
use crate::error::Result;
use crate::hub::Project;
use crate::hub_ideas::{self, Graph, Group, Idea, Link, Node, Place, Removed};
use std::time::Duration;
use tauri::State;

/// Ideas live with HUB projects (a promotion creates one); a capture sent to HUB leaves the
/// Brain Dump inbox.
fn changed<T>(r: Result<T>, brain: bool) -> Result<T> {
    if r.is_ok() {
        crate::notify::changed(if brain { &["hub", "brain"] } else { &["hub"] });
    }
    r
}

#[tauri::command(async)]
pub fn hub_graph(state: State<'_, AppState>) -> Result<Graph> {
    hub_ideas::graph(&state.conn())
}

#[tauri::command(async)]
pub fn hub_idea_save(state: State<'_, AppState>, idea: Idea) -> Result<Idea> {
    changed(hub_ideas::save(&state.conn(), &idea, now()), false)
}

/// Removes an idea and its links; returns them so the window can offer "Annuler".
#[tauri::command(async)]
pub fn hub_idea_delete(state: State<'_, AppState>, id: i64) -> Result<Removed> {
    changed(hub_ideas::delete(&state.conn(), id), false)
}

#[tauri::command(async)]
pub fn hub_idea_restore(state: State<'_, AppState>, removed: Removed) -> Result<Idea> {
    changed(hub_ideas::restore(&state.conn(), &removed), false)
}

#[tauri::command(async)]
pub fn hub_idea_from_capture(state: State<'_, AppState>, capture: i64, category: String) -> Result<Idea> {
    changed(hub_ideas::from_capture(&state.conn(), capture, &category, now()), true)
}

#[tauri::command(async)]
pub fn hub_idea_promote(state: State<'_, AppState>, id: i64, name: Option<String>) -> Result<Project> {
    changed(hub_ideas::promote(&state.conn(), id, name.as_deref(), now()), false)
}

#[tauri::command(async)]
pub fn hub_ideas_merge(state: State<'_, AppState>, ids: Vec<i64>, name: String) -> Result<Project> {
    changed(hub_ideas::merge(&state.conn(), &ids, &name, now()), false)
}

#[tauri::command(async)]
pub fn hub_ideas_group(state: State<'_, AppState>, ids: Vec<i64>, group: Option<i64>) -> Result<()> {
    changed(hub_ideas::set_group(&state.conn(), &ids, group, now()), false)
}

#[tauri::command(async)]
pub fn hub_group_save(state: State<'_, AppState>, group: Group) -> Result<Group> {
    changed(hub_ideas::save_group(&state.conn(), &group, now()), false)
}

#[tauri::command(async)]
pub fn hub_group_delete(state: State<'_, AppState>, id: i64) -> Result<()> {
    changed(hub_ideas::delete_group(&state.conn(), id), false)
}

#[tauri::command(async)]
pub fn hub_link(state: State<'_, AppState>, a: Node, b: Node, origin: Option<String>, reason: Option<String>) -> Result<Link> {
    changed(hub_ideas::link(&state.conn(), &a, &b, origin.as_deref().unwrap_or("user"), reason.as_deref().unwrap_or(""), now()), false)
}

#[tauri::command(async)]
pub fn hub_unlink(state: State<'_, AppState>, id: i64) -> Result<Link> {
    changed(hub_ideas::unlink(&state.conn(), id), false)
}

/// Positions only: the window already shows them, so no other screen needs to know.
#[tauri::command(async)]
pub fn hub_place(state: State<'_, AppState>, places: Vec<Place>) -> Result<usize> {
    hub_ideas::place(&state.conn(), &places)
}

/// Asks Artix, only on a click, which ideas and projects belong together. It reads titles and
/// short excerpts (no path, address or key) and answers with suggestions the constellation
/// shows as dotted links; nothing is stored until the student accepts one (job value
/// `suggestion`, `{links: [{a, b, reason}]}`).
#[tauri::command(async)]
pub fn hub_links_suggest(state: State<'_, AppState>) -> Result<u64> {
    provider::require(provider::Feature::Text)?;
    if let Some(job) = state.jobs.active("hub-links", None) {
        return Ok(job);
    }
    let graph = hub_ideas::graph(&state.conn())?;
    let Some((prompt, nodes)) = hub_ideas::suggest_prompt(&graph) else {
        return Err(crate::error::AppError::new("invalid_idea", "Il faut au moins deux idées ou projets pour proposer des liens"));
    };
    let existing = graph.links;
    let model = crate::ai::chat::AiSettings::load(&state.conn()).chat_model;
    let dir = state.cache_dir.join("assistant");
    std::fs::create_dir_all(&dir)?;
    Ok(state.jobs.start(state.db.clone(), "hub-links", None, "Artix cherche des liens entre tes idées".into(), &[("read", "Artix lit tes idées")], move |job| {
        job.start("read");
        let mut req = runner::Request::new(prompt, runner::Tools::None, Duration::from_secs(150));
        req.json_schema = Some(hub_ideas::SUGGEST_SCHEMA.into());
        req.model = Some(model).filter(|m| !m.is_empty());
        let (_o, answer) = runner::run(job, &dir, &req, &mut |_| {})?;
        runner::end_step(job, "read", &answer, |_| "Suggestions prêtes".into());
        match answer.ok().and_then(|a| a.structured) {
            Some(s) => {
                job.set("suggestion", serde_json::json!({ "links": hub_ideas::parse_suggestions(&s, &nodes, &existing) }));
                Ok("done")
            }
            None => {
                job.set("error", "La réponse n'était pas celle attendue.");
                Ok("failed")
            }
        }
    }))
}
