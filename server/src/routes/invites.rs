//! Invitations: server objects with a 128-bit id, a kind, permissions, an expiry, a
//! maximum number of uses and revocation; plus the plain public preview page.

use axum::extract::{Path, State};
use axum::http::{header, HeaderValue, StatusCode};
use axum::response::{IntoResponse, Response};
use axum::Json;
use rusqlite::{params, Connection, OptionalExtension, Row};
use serde_json::json;

use crate::api::{AcceptRes, CreateInviteReq, InviteDetailsRes, InviteKind, InvitePreview, InviteRes, InviterRes};
use crate::crypto;
use crate::error::{ApiError, ApiResult};
use crate::extract::{check_id, ApiJson, Full};
use crate::{guard, social, AppState};

pub const DEFAULT_TTL_DAYS: u32 = 7;
pub const MAX_TTL_DAYS: u32 = 30;
pub const MAX_USES: u32 = 50;
pub const MAX_ACTIVE_INVITES: i64 = 50;
/// Revoked, expired or used-up invitations an account keeps (the newest); older ones go
/// when it creates a new one, so a create-and-revoke loop cannot pile up rows.
pub const MAX_DEAD_INVITES: i64 = 100;
const DAY: i64 = 24 * 3600;

struct Invite {
    id: String,
    owner: String,
    kind: InviteKind,
    permissions: Vec<String>,
    target: Option<String>,
    preview: InvitePreview,
    max_uses: u32,
    uses: u32,
    created_at: i64,
    expires_at: i64,
    revoked_at: Option<i64>,
}

impl Invite {
    const COLUMNS: &'static str = "id, account_id, kind, permissions, target, show_name, preview_title, preview_message,
         max_uses, uses, created_at, expires_at, revoked_at";

    fn from_row(r: &Row) -> rusqlite::Result<Self> {
        let kind: String = r.get(2)?;
        let perms: String = r.get(3)?;
        Ok(Self {
            id: r.get(0)?,
            owner: r.get(1)?,
            kind: InviteKind::parse(&kind).unwrap_or(InviteKind::Friend),
            permissions: serde_json::from_str(&perms).unwrap_or_default(),
            target: r.get(4)?,
            preview: InvitePreview { show_name: r.get::<_, i64>(5)? != 0, title: r.get(6)?, message: r.get(7)? },
            max_uses: r.get(8)?,
            uses: r.get(9)?,
            created_at: r.get(10)?,
            expires_at: r.get(11)?,
            revoked_at: r.get(12)?,
        })
    }

    fn load(c: &Connection, id: &str) -> ApiResult<Option<Self>> {
        let sql = format!("SELECT {} FROM invites WHERE id = ?1", Self::COLUMNS);
        Ok(c.query_row(&sql, [id], Self::from_row).optional()?)
    }

    fn usable(&self, now: i64) -> bool {
        self.revoked_at.is_none() && self.expires_at > now && self.uses < self.max_uses
    }

    fn owner_view(self, base: &str) -> InviteRes {
        InviteRes {
            url: format!("{base}/i/{}", self.id),
            deep_link: format!("tekboard://invite/{}", self.id),
            revoked: self.revoked_at.is_some(),
            id: self.id,
            kind: self.kind,
            permissions: self.permissions,
            target: self.target,
            preview: self.preview,
            max_uses: self.max_uses,
            uses: self.uses,
            created_at: self.created_at,
            expires_at: self.expires_at,
        }
    }
}

fn check_target(t: &str) -> ApiResult<()> {
    let ok = !t.is_empty() && t.len() <= 64 && t.bytes().all(|b| b.is_ascii_alphanumeric() || matches!(b, b'-' | b'_' | b'.'));
    if ok {
        Ok(())
    } else {
        Err(ApiError::BadRequest("invalid_target"))
    }
}

pub async fn create(State(st): State<AppState>, Full(s): Full, ApiJson(req): ApiJson<CreateInviteReq>) -> ApiResult<(StatusCode, Json<InviteRes>)> {
    let allowed = req.kind.allowed_permissions();
    let mut permissions = req.permissions;
    permissions.sort();
    permissions.dedup();
    if permissions.iter().any(|p| !allowed.contains(&p.as_str())) {
        return Err(ApiError::BadRequest("invalid_permission"));
    }
    let ttl = req.ttl_days.unwrap_or(DEFAULT_TTL_DAYS);
    if !(1..=MAX_TTL_DAYS).contains(&ttl) {
        return Err(ApiError::BadRequest("invalid_ttl"));
    }
    let max_uses = req.max_uses.unwrap_or(1);
    if !(1..=MAX_USES).contains(&max_uses) {
        return Err(ApiError::BadRequest("invalid_max_uses"));
    }
    match (req.kind, &req.target) {
        (InviteKind::Friend, Some(_)) => return Err(ApiError::BadRequest("invalid_target")),
        (InviteKind::Space | InviteKind::Hub, None) => return Err(ApiError::BadRequest("target_required")),
        (_, Some(t)) => check_target(t)?,
        _ => {}
    }
    let p = req.preview.unwrap_or_default();
    let clean_opt = |v: Option<String>, max: usize, multi: bool| -> ApiResult<Option<String>> {
        match v {
            Some(t) => {
                let t = guard::clean_text(&t, max, multi)?;
                Ok((!t.is_empty()).then_some(t))
            }
            None => Ok(None),
        }
    };
    let preview = InvitePreview { show_name: p.show_name, title: clean_opt(p.title, 80, false)?, message: clean_opt(p.message, 280, true)? };

    let now = st.clock.now();
    let inv = Invite {
        id: crypto::new_id(),
        owner: s.account_id.clone(),
        kind: req.kind,
        permissions,
        target: req.target,
        preview,
        max_uses,
        uses: 0,
        created_at: now,
        expires_at: now + i64::from(ttl) * DAY,
        revoked_at: None,
    };
    let inv = st
        .db
        .call(move |c| {
            let active: i64 = c.query_row(
                "SELECT COUNT(*) FROM invites WHERE account_id = ?1 AND revoked_at IS NULL AND expires_at > ?2 AND uses < max_uses",
                params![inv.owner, now],
                |r| r.get(0),
            )?;
            if active >= MAX_ACTIVE_INVITES {
                return Err(ApiError::Conflict("too_many_invites"));
            }
            c.execute(
                "DELETE FROM invites WHERE id IN
                   (SELECT id FROM invites WHERE account_id = ?1
                      AND NOT (revoked_at IS NULL AND expires_at > ?2 AND uses < max_uses)
                    ORDER BY created_at DESC, rowid DESC LIMIT -1 OFFSET ?3)",
                params![inv.owner, now, MAX_DEAD_INVITES],
            )?;
            c.execute(
                "INSERT INTO invites (id, account_id, kind, permissions, target, show_name, preview_title, preview_message,
                                      max_uses, uses, created_at, expires_at)
                 VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8, ?9, 0, ?10, ?11)",
                params![
                    inv.id,
                    inv.owner,
                    inv.kind.as_str(),
                    serde_json::to_string(&inv.permissions).unwrap_or_else(|_| "[]".into()),
                    inv.target,
                    i64::from(inv.preview.show_name),
                    inv.preview.title,
                    inv.preview.message,
                    inv.max_uses,
                    inv.created_at,
                    inv.expires_at
                ],
            )?;
            Ok(inv)
        })
        .await?;
    Ok((StatusCode::CREATED, Json(inv.owner_view(&st.cfg.public_url))))
}

pub async fn list(State(st): State<AppState>, Full(s): Full) -> ApiResult<Json<Vec<InviteRes>>> {
    let base = st.cfg.public_url.clone();
    let list = st
        .db
        .call(move |c| {
            let sql = format!("SELECT {} FROM invites WHERE account_id = ?1 ORDER BY created_at DESC", Invite::COLUMNS);
            let mut q = c.prepare(&sql)?;
            let rows = q.query_map([&s.account_id], Invite::from_row)?;
            Ok(rows.collect::<Result<Vec<_>, _>>()?)
        })
        .await?;
    Ok(Json(list.into_iter().map(|i| i.owner_view(&base)).collect()))
}

/// Loads an invitation as seen by `viewer`: unknown, or blocked either way → 404;
/// expired, used up or revoked → 410.
fn load_for(c: &Connection, id: &str, viewer: &str, now: i64) -> ApiResult<Invite> {
    let inv = Invite::load(c, id)?.ok_or(ApiError::NotFound)?;
    if inv.owner != viewer && social::blocked_either(c, &inv.owner, viewer)? {
        return Err(ApiError::NotFound);
    }
    Ok(inv).and_then(|i| if i.revoked_at.is_some() || i.expires_at <= now { Err(ApiError::Gone) } else { Ok(i) })
}

pub async fn details(State(st): State<AppState>, Full(s): Full, Path(id): Path<String>) -> ApiResult<Json<InviteDetailsRes>> {
    check_id(&id)?;
    let now = st.clock.now();
    let res = st
        .db
        .call(move |c| {
            let inv = load_for(c, &id, &s.account_id, now)?;
            if inv.uses >= inv.max_uses {
                let already = c
                    .query_row("SELECT 1 FROM invite_acceptances WHERE invite_id = ?1 AND account_id = ?2", [&id, &s.account_id], |_| Ok(()))
                    .optional()?
                    .is_some();
                if !already {
                    return Err(ApiError::Gone);
                }
            }
            let (name, pk): (String, Vec<u8>) =
                c.query_row("SELECT display_name, pubkey FROM accounts WHERE id = ?1", [&inv.owner], |r| Ok((r.get(0)?, r.get(1)?)))?;
            Ok(InviteDetailsRes {
                inviter: InviterRes {
                    account_id: inv.owner.clone(),
                    display_name: inv.preview.show_name.then_some(name),
                    pubkey: crypto::b64(&pk),
                    fingerprint: crypto::fingerprint(&pk),
                },
                id: inv.id,
                kind: inv.kind,
                permissions: inv.permissions,
                target: inv.target,
                title: inv.preview.title,
                message: inv.preview.message,
                expires_at: inv.expires_at,
                uses_left: inv.max_uses.saturating_sub(inv.uses),
            })
        })
        .await?;
    Ok(Json(res))
}

pub async fn accept(State(st): State<AppState>, Full(s): Full, Path(id): Path<String>) -> ApiResult<Json<AcceptRes>> {
    check_id(&id)?;
    let now = st.clock.now();
    let me = s.account_id.clone();
    let (res, pushes) = st
        .db
        .call(move |c| {
            let tx = c.transaction()?;
            let inv = load_for(&tx, &id, &me, now)?;
            if inv.owner == me {
                return Err(ApiError::Conflict("own_invite"));
            }
            let res = AcceptRes {
                kind: inv.kind,
                permissions: inv.permissions.clone(),
                target: inv.target.clone(),
                inviter_account_id: inv.owner.clone(),
            };
            let already = tx
                .query_row("SELECT 1 FROM invite_acceptances WHERE invite_id = ?1 AND account_id = ?2", [&id, &me], |_| Ok(()))
                .optional()?
                .is_some();
            if already {
                return Ok((res, vec![]));
            }
            if !inv.usable(now) {
                return Err(ApiError::Gone);
            }
            tx.execute(
                "INSERT INTO invite_acceptances (invite_id, account_id, accepted_at) VALUES (?1, ?2, ?3)",
                params![id, me, now],
            )?;
            tx.execute("UPDATE invites SET uses = uses + 1 WHERE id = ?1", [&id])?;
            if inv.kind == InviteKind::Friend && !social::are_friends(&tx, &me, &inv.owner)? {
                social::befriend(&tx, &me, &inv.owner, now)?;
            }
            let payload = json!({
                "invite_id": id,
                "kind": inv.kind.as_str(),
                "target": inv.target,
                "by": social::person_json(&tx, &me)?,
            });
            let msg = social::notify(&tx, &inv.owner, "invite_accepted", payload, now)?;
            tx.commit()?;
            Ok((res, vec![(inv.owner, msg)]))
        })
        .await?;
    social::push_all(&st, pushes);
    if res.kind == InviteKind::Friend {
        let other = &res.inviter_account_id;
        st.presence.send(other, &social::presence_msg(&s.account_id, st.presence.status_of(&s.account_id)));
        st.presence.send(&s.account_id, &social::presence_msg(other, st.presence.status_of(other)));
    }
    Ok(Json(res))
}

pub async fn revoke(State(st): State<AppState>, Full(s): Full, Path(id): Path<String>) -> ApiResult<StatusCode> {
    check_id(&id)?;
    let now = st.clock.now();
    st.db
        .call(move |c| {
            let n = c.execute(
                "UPDATE invites SET revoked_at = COALESCE(revoked_at, ?1) WHERE id = ?2 AND account_id = ?3",
                params![now, id, s.account_id],
            )?;
            if n == 0 {
                return Err(ApiError::NotFound);
            }
            Ok(())
        })
        .await?;
    Ok(StatusCode::NO_CONTENT)
}

// ---- public preview page ----

pub fn escape(s: &str) -> String {
    let mut out = String::with_capacity(s.len());
    for c in s.chars() {
        match c {
            '&' => out.push_str("&amp;"),
            '<' => out.push_str("&lt;"),
            '>' => out.push_str("&gt;"),
            '"' => out.push_str("&quot;"),
            '\'' => out.push_str("&#39;"),
            c => out.push(c),
        }
    }
    out
}

/// `dd/mm/yyyy` (UTC) from Unix seconds, without a date crate.
pub fn format_date(secs: i64) -> String {
    let z = secs.div_euclid(DAY) + 719_468;
    let era = z.div_euclid(146_097);
    let doe = z - era * 146_097;
    let yoe = (doe - doe / 1460 + doe / 36_524 - doe / 146_096) / 365;
    let doy = doe - (365 * yoe + yoe / 4 - yoe / 100);
    let mp = (5 * doy + 2) / 153;
    let d = doy - (153 * mp + 2) / 5 + 1;
    let m = if mp < 10 { mp + 3 } else { mp - 9 };
    let y = yoe + era * 400 + i64::from(m <= 2);
    format!("{d:02}/{m:02}/{y}")
}

const PAGE_CSP: &str =
    "default-src 'none'; style-src 'unsafe-inline'; img-src 'none'; base-uri 'none'; form-action 'none'; frame-ancestors 'none'";

fn page(status: StatusCode, body: &str) -> Response {
    let html = format!(
        r#"<!doctype html>
<html lang="fr">
<head>
<meta charset="utf-8">
<meta name="viewport" content="width=device-width, initial-scale=1">
<meta name="robots" content="noindex">
<title>Invitation TekBoard</title>
<style>
:root {{ --bg: #f6f3ec; --fg: #1d1b18; --muted: #6b665d; --line: #d9d3c7; --accent: #2346d8; color-scheme: light dark; }}
@media (prefers-color-scheme: dark) {{ :root {{ --bg: #171614; --fg: #ece8df; --muted: #a19b90; --line: #36332e; --accent: #8ea2ff; }} }}
* {{ box-sizing: border-box; }}
body {{ margin: 0; min-height: 100vh; display: grid; place-items: center; padding: 16px; background: var(--bg); color: var(--fg);
       font: 16px/1.5 system-ui, -apple-system, "Segoe UI", sans-serif; }}
main {{ width: 100%; max-width: 30rem; border: 1px solid var(--line); border-radius: 12px; padding: 24px; }}
h1 {{ font-size: 1.25rem; margin: 0 0 8px; }}
p {{ margin: 0 0 12px; }}
.muted {{ color: var(--muted); font-size: .875rem; }}
.message {{ white-space: pre-line; border-left: 3px solid var(--line); padding-left: 12px; }}
a.open {{ display: inline-block; margin-top: 8px; padding: 10px 16px; border-radius: 8px; background: var(--fg); color: var(--bg); text-decoration: none; font-weight: 600; }}
</style>
</head>
<body><main>{body}</main></body>
</html>"#
    );
    let mut res = (status, html).into_response();
    let h = res.headers_mut();
    h.insert(header::CONTENT_TYPE, HeaderValue::from_static("text/html; charset=utf-8"));
    h.insert(header::CONTENT_SECURITY_POLICY, HeaderValue::from_static(PAGE_CSP));
    h.insert(header::CACHE_CONTROL, HeaderValue::from_static("no-store"));
    h.insert(header::REFERRER_POLICY, HeaderValue::from_static("no-referrer"));
    h.insert("x-robots-tag", HeaderValue::from_static("noindex, nofollow"));
    h.insert(header::X_CONTENT_TYPE_OPTIONS, HeaderValue::from_static("nosniff"));
    h.insert(header::X_FRAME_OPTIONS, HeaderValue::from_static("DENY"));
    res
}

fn not_found_page() -> Response {
    page(StatusCode::NOT_FOUND, "<h1>Invitation introuvable</h1><p class=\"muted\">Relis le lien qu'on t'a envoyé.</p>")
}

/// `GET /i/{id}`: shows only what the inviter chose (title, message, name if allowed),
/// the kind and the expiry. No script, no external resource.
pub async fn preview_page(State(st): State<AppState>, Path(id): Path<String>) -> Response {
    if !crypto::is_id(&id) {
        return not_found_page();
    }
    let now = st.clock.now();
    let found = st
        .db
        .call(move |c| {
            let Some(inv) = Invite::load(c, &id)? else { return Ok(None) };
            let name: String = c.query_row("SELECT display_name FROM accounts WHERE id = ?1", [&inv.owner], |r| r.get(0))?;
            Ok(Some((inv, name)))
        })
        .await;
    let (inv, name) = match found {
        Ok(Some(v)) => v,
        Ok(None) => return not_found_page(),
        Err(e) => return e.into_response(),
    };
    if !inv.usable(now) {
        return page(
            StatusCode::GONE,
            "<h1>Cette invitation n'est plus valable</h1><p class=\"muted\">Elle a expiré, a déjà servi ou a été retirée. Demande un nouveau lien.</p>",
        );
    }
    let kind = match inv.kind {
        InviteKind::Friend => "Invitation à devenir amis sur TekConnect",
        InviteKind::Space => "Invitation à rejoindre un espace TekSpace",
        InviteKind::Hub => "Invitation à un projet du HUB",
    };
    let mut body = String::new();
    body.push_str(&format!("<p class=\"muted\">{kind}</p>"));
    match &inv.preview.title {
        Some(t) => body.push_str(&format!("<h1>{}</h1>", escape(t))),
        None => body.push_str("<h1>Tu es invité·e</h1>"),
    }
    if inv.preview.show_name && !name.is_empty() {
        body.push_str(&format!("<p>De la part de <strong>{}</strong></p>", escape(&name)));
    }
    if let Some(m) = &inv.preview.message {
        body.push_str(&format!("<p class=\"message\">{}</p>", escape(m)));
    }
    body.push_str(&format!("<p class=\"muted\">Valable jusqu'au {} (UTC).</p>", format_date(inv.expires_at)));
    body.push_str(&format!("<a class=\"open\" href=\"tekboard://invite/{}\">Ouvrir dans TekBoard</a>", inv.id));
    body.push_str("<p class=\"muted\" style=\"margin-top:16px\">Il te faut TekBoard pour rejoindre. Cette page n'installe rien et ne demande aucune connexion.</p>");
    page(StatusCode::OK, &body)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn dates_and_escaping() {
        assert_eq!(format_date(0), "01/01/1970");
        assert_eq!(format_date(1_795_000_000), "18/11/2026");
        assert_eq!(format_date(951_782_400), "29/02/2000");
        assert_eq!(escape("<a href=\"x\">'&'</a>"), "&lt;a href=&quot;x&quot;&gt;&#39;&amp;&#39;&lt;/a&gt;");
    }
}
