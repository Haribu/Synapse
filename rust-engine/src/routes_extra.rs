use crate::api::AppState;
use crate::backup::{create_database_backup, default_backup_dir, list_backups, verify_live_integrity};
use crate::cleaner::{
    clean_article_html_with_context, clean_article_markdown, is_comments_only_content,
    strip_inline_css_and_scripts,
};
use crate::db::SynapseDb;
use crate::extractor::{fetch_and_extract_article, html_to_gfm_markdown};
use crate::logger::{get_recent_logs, write_log};
use crate::opml::{export_opml, parse_opml};
use crate::ssrf::validate_safe_url;
use crate::sync::sync_all_feeds;
use axum::{
    extract::{Query, State},
    http::{header, HeaderMap, StatusCode},
    response::{IntoResponse, Response},
    routing::{get, post},
    Json, Router,
};
use chrono::Utc;
use once_cell::sync::Lazy;
use regex::Regex;
use rusqlite::{params, OptionalExtension};
use serde::{Deserialize, Serialize};
use serde_json::json;
use std::collections::HashMap;
use std::io::Write;
use std::path::Path;
use url::form_urlencoded;
use uuid::Uuid;

static HTML_TAG_RE: Lazy<Regex> = Lazy::new(|| Regex::new(r"<[^>]*>?").unwrap());
static STATUS_LINE_RE: Lazy<Regex> = Lazy::new(|| Regex::new(r"(?i)\*Status:\*\s*[^\n]+").unwrap());
static IMPL_NOTES_RE: Lazy<Regex> = Lazy::new(|| {
    Regex::new(r"(?i)\*Status:\*\s*✅\s*\*\*Implemented\*\*(?:\s*—\s*\*([^*]+)\*)?").unwrap()
});

pub fn extra_routes() -> Router<AppState> {
    Router::new()
        .route("/api/boards", get(get_boards).post(post_boards))
        .route(
            "/api/digest/work",
            get(get_digest_work)
                .post(post_digest_work)
                .patch(patch_digest_work),
        )
        .route(
            "/api/feedback",
            get(get_feedback).post(post_feedback).patch(patch_feedback),
        )
        .route("/api/logs", get(get_logs))
        .route("/api/profile", get(get_profile).patch(patch_profile))
        .route("/api/admin/backup", get(get_admin_backup).post(post_admin_backup))
        .route("/api/admin/rehydrate", post(post_admin_rehydrate))
        .route("/api/system/status", get(get_system_status))
        .route("/api/feeds/export/opml", get(get_feeds_export_opml))
        .route("/api/feeds/import-opml", post(post_feeds_import_opml))
}

fn get_vault_path() -> Option<String> {
    let p = std::env::var("OBSIDIAN_VAULT_PATH").ok()?;
    if !p.trim().is_empty() && Path::new(&p).exists() {
        Some(p)
    } else {
        None
    }
}

fn err_500(msg: impl ToString) -> Response {
    (
        StatusCode::INTERNAL_SERVER_ERROR,
        Json(json!({ "error": msg.to_string() })),
    )
        .into_response()
}

// ---------------------------------------------------------------------------
// /api/boards
// ---------------------------------------------------------------------------

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct BoardDto {
    pub id: String,
    pub name: String,
    pub description: Option<String>,
    pub color: String,
    pub icon: String,
    pub created_at: i64,
}

#[derive(Debug, Deserialize)]
pub struct CreateBoardRequest {
    pub name: Option<String>,
    pub description: Option<String>,
    pub color: Option<String>,
    pub icon: Option<String>,
}

async fn get_boards(State(state): State<AppState>) -> Response {
    let conn = match state.db.lock_conn() {
        Ok(c) => c,
        Err(e) => return err_500(e),
    };

    let mut stmt = match conn.prepare(
        "SELECT id, name, description, coalesce(color, '#3B82F6'), coalesce(icon, 'bookmark'), created_at FROM boards ORDER BY created_at DESC",
    ) {
        Ok(s) => s,
        Err(e) => return err_500(e),
    };

    let rows = match stmt.query_map([], |row| {
        Ok(BoardDto {
            id: row.get(0)?,
            name: row.get(1)?,
            description: row.get(2)?,
            color: row.get(3)?,
            icon: row.get(4)?,
            created_at: row.get(5)?,
        })
    }) {
        Ok(r) => r,
        Err(e) => return err_500(e),
    };

    let boards: Vec<BoardDto> = rows.filter_map(Result::ok).collect();
    (StatusCode::OK, Json(json!({ "boards": boards }))).into_response()
}

async fn post_boards(
    State(state): State<AppState>,
    Json(body): Json<CreateBoardRequest>,
) -> Response {
    let name = body.name.unwrap_or_default().trim().to_string();
    if name.is_empty() {
        return (
            StatusCode::BAD_REQUEST,
            Json(json!({ "error": "Board name is required" })),
        )
            .into_response();
    }

    let board = BoardDto {
        id: Uuid::new_v4().to_string(),
        name,
        description: body.description.filter(|s| !s.trim().is_empty()),
        color: body
            .color
            .filter(|s| !s.trim().is_empty())
            .unwrap_or_else(|| "#3B82F6".to_string()),
        icon: body
            .icon
            .filter(|s| !s.trim().is_empty())
            .unwrap_or_else(|| "bookmark".to_string()),
        created_at: Utc::now().timestamp(),
    };

    let conn = match state.db.lock_conn() {
        Ok(c) => c,
        Err(e) => return err_500(e),
    };

    if let Err(e) = conn.execute(
        "INSERT INTO boards (id, name, description, color, icon, created_at) VALUES (?1, ?2, ?3, ?4, ?5, ?6)",
        params![
            board.id,
            board.name,
            board.description,
            board.color,
            board.icon,
            board.created_at
        ],
    ) {
        return err_500(e);
    }

    (
        StatusCode::OK,
        Json(json!({ "success": true, "board": board })),
    )
        .into_response()
}

// ---------------------------------------------------------------------------
// /api/digest/work
// ---------------------------------------------------------------------------

#[derive(Debug, Deserialize, Default)]
#[serde(rename_all = "camelCase")]
pub struct DigestQueryParams {
    pub new_only: Option<String>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct WorkDigestItem {
    pub id: String,
    pub title: String,
    pub url: String,
    pub author: Option<String>,
    pub snippet: Option<String>,
    pub user_notes: Option<String>,
    pub work_dispatched_at: Option<i64>,
    pub published_at: Option<i64>,
    pub source: Option<String>,
}

#[derive(Debug, Deserialize, Default)]
#[serde(rename_all = "camelCase")]
pub struct DigestMutationBody {
    pub item_ids: Option<Vec<String>>,
}

fn encode_uri_component(input: &str) -> String {
    form_urlencoded::byte_serialize(input.as_bytes()).collect()
}

async fn get_digest_work(
    State(state): State<AppState>,
    Query(q): Query<DigestQueryParams>,
) -> Response {
    let undispatched_only = q.new_only.as_deref() != Some("false");

    let conn = match state.db.lock_conn() {
        Ok(c) => c,
        Err(e) => return err_500(e),
    };

    let mut all_work_items: Vec<WorkDigestItem> = Vec::new();

    if let Ok(mut stmt) = conn.prepare(
        "SELECT id, title, url, author, snippet, user_notes, work_dispatched_at, published_at, feed_id FROM feed_items WHERE is_work = 1 ORDER BY published_at DESC",
    ) {
        if let Ok(rows) = stmt.query_map([], |r| {
            Ok(WorkDigestItem {
                id: r.get(0)?,
                title: r.get(1)?,
                url: r.get(2)?,
                author: r.get(3)?,
                snippet: r.get(4)?,
                user_notes: r.get(5)?,
                work_dispatched_at: r.get(6)?,
                published_at: r.get(7)?,
                source: r.get(8)?,
            })
        }) {
            all_work_items.extend(rows.filter_map(Result::ok));
        }
    }

    if let Ok(mut stmt) = conn.prepare(
        "SELECT id, title, url, source_context, ai_summary, user_notes, work_dispatched_at, created_at, source_context FROM reading_list WHERE is_work = 1 ORDER BY created_at DESC",
    ) {
        if let Ok(rows) = stmt.query_map([], |r| {
            Ok(WorkDigestItem {
                id: r.get(0)?,
                title: r.get(1)?,
                url: r.get(2)?,
                author: r.get(3)?,
                snippet: r.get(4)?,
                user_notes: r.get(5)?,
                work_dispatched_at: r.get(6)?,
                published_at: r.get(7)?,
                source: r.get(8)?,
            })
        }) {
            all_work_items.extend(rows.filter_map(Result::ok));
        }
    }

    if undispatched_only {
        all_work_items.retain(|i| i.work_dispatched_at.is_none());
    }

    let profile_row: Option<(String, Option<String>)> = conn
        .query_row(
            "SELECT coalesce(work_digest_name, 'Work'), work_digest_email FROM user_profiles WHERE id = 'default'",
            [],
            |r| Ok((r.get(0)?, r.get(1)?)),
        )
        .optional()
        .ok()
        .flatten();

    let digest_name = profile_row
        .as_ref()
        .map(|(n, _)| n.clone())
        .filter(|s| !s.trim().is_empty())
        .unwrap_or_else(|| "Work".to_string());

    let mailto_recipient = profile_row
        .and_then(|(_, e)| e)
        .filter(|s| !s.trim().is_empty())
        .or_else(|| std::env::var("WORK_DIGEST_EMAIL").ok())
        .unwrap_or_default();

    let today_str = Utc::now().format("%-d %b %Y").to_string();
    let count = all_work_items.len();
    let subject = format!("Synapse {digest_name} Digest — {today_str} ({count} items)");

    let mut lines = vec![
        format!("# Synapse {digest_name} Digest — {today_str}"),
        "Curated articles and research items flagged for review.\n".to_string(),
    ];

    let mut teams_lines = vec![
        format!("📢 **Synapse {digest_name} Reading Digest — {today_str}** ({count} items)"),
        String::new(),
    ];

    for (idx, item) in all_work_items.iter().enumerate() {
        lines.push(format!("### {}. {}", idx + 1, item.title));
        if let Some(ref author) = item.author {
            if !author.trim().is_empty() {
                lines.push(format!("*Source / Author:* {author}"));
            }
        }
        lines.push(format!("*Link:* {}", item.url));
        if let Some(ref notes) = item.user_notes {
            let trimmed = notes.trim();
            if !trimmed.is_empty() {
                lines.push(format!("\n**💡 Notes & Highlights:**\n> {trimmed}\n"));
            }
        }
        if let Some(ref snippet) = item.snippet {
            let clean: String = HTML_TAG_RE.replace_all(snippet, "").chars().take(300).collect();
            lines.push(format!("*Summary:* {clean}..."));
        }
        lines.push("\n---\n".to_string());

        teams_lines.push(format!("**{}. {}**", idx + 1, item.title));
        teams_lines.push(format!("🔗 {}", item.url));
        if let Some(ref notes) = item.user_notes {
            let trimmed = notes.trim();
            if !trimmed.is_empty() {
                teams_lines.push(format!("💡 *Notes:* {trimmed}"));
            }
        }
        if let Some(ref snippet) = item.snippet {
            let clean: String = HTML_TAG_RE.replace_all(snippet, "").chars().take(200).collect();
            teams_lines.push(format!("📝 {clean}..."));
        }
        teams_lines.push(String::new());
    }

    let markdown_body = lines.join("\n");
    let teams_body = teams_lines.join("\n");
    let mailto_url = format!(
        "mailto:{}?subject={}&body={}",
        mailto_recipient,
        encode_uri_component(&subject),
        encode_uri_component(&markdown_body)
    );

    (
        StatusCode::OK,
        Json(json!({
            "items": all_work_items,
            "count": count,
            "subject": subject,
            "markdown": markdown_body,
            "teamsText": teams_body,
            "mailtoUrl": mailto_url,
        })),
    )
        .into_response()
}

async fn post_digest_work(
    State(state): State<AppState>,
    body: Option<Json<DigestMutationBody>>,
) -> Response {
    let conn = match state.db.lock_conn() {
        Ok(c) => c,
        Err(e) => return err_500(e),
    };
    let now = Utc::now();
    let now_ts = now.timestamp();
    let item_ids = body.and_then(|b| b.0.item_ids).unwrap_or_default();

    if !item_ids.is_empty() {
        for id in &item_ids {
            let _ = conn.execute(
                "UPDATE feed_items SET work_dispatched_at = ?1 WHERE is_work = 1 AND id = ?2",
                params![now_ts, id],
            );
            let _ = conn.execute(
                "UPDATE reading_list SET work_dispatched_at = ?1 WHERE is_work = 1 AND id = ?2",
                params![now_ts, id],
            );
        }
    } else {
        let _ = conn.execute(
            "UPDATE feed_items SET work_dispatched_at = ?1 WHERE is_work = 1 AND work_dispatched_at IS NULL",
            params![now_ts],
        );
        let _ = conn.execute(
            "UPDATE reading_list SET work_dispatched_at = ?1 WHERE is_work = 1 AND work_dispatched_at IS NULL",
            params![now_ts],
        );
    }

    (
        StatusCode::OK,
        Json(json!({ "success": true, "dispatchedAt": now.to_rfc3339() })),
    )
        .into_response()
}

async fn patch_digest_work(
    State(state): State<AppState>,
    body: Option<Json<DigestMutationBody>>,
) -> Response {
    let conn = match state.db.lock_conn() {
        Ok(c) => c,
        Err(e) => return err_500(e),
    };
    let item_ids = body.and_then(|b| b.0.item_ids).unwrap_or_default();

    if !item_ids.is_empty() {
        for id in &item_ids {
            let _ = conn.execute(
                "UPDATE feed_items SET work_dispatched_at = NULL WHERE id = ?1",
                params![id],
            );
            let _ = conn.execute(
                "UPDATE reading_list SET work_dispatched_at = NULL WHERE id = ?1",
                params![id],
            );
        }
    } else {
        let _ = conn.execute(
            "UPDATE feed_items SET work_dispatched_at = NULL WHERE is_work = 1",
            [],
        );
        let _ = conn.execute(
            "UPDATE reading_list SET work_dispatched_at = NULL WHERE is_work = 1",
            [],
        );
    }

    (StatusCode::OK, Json(json!({ "success": true, "reset": true }))).into_response()
}

// ---------------------------------------------------------------------------
// /api/feedback
// ---------------------------------------------------------------------------

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct FeedbackDto {
    pub id: String,
    pub category: String,
    pub comment: String,
    pub article_id: Option<String>,
    pub article_title: Option<String>,
    pub current_view: Option<String>,
    pub device_info: Option<String>,
    pub status: String,
    pub resolved_at: Option<i64>,
    pub resolution_notes: Option<String>,
    pub created_at: i64,
}

#[derive(Debug, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct CreateFeedbackRequest {
    pub category: Option<String>,
    pub comment: Option<String>,
    pub article_id: Option<String>,
    pub article_title: Option<String>,
    pub current_view: Option<String>,
    pub status: Option<String>,
    pub resolution_notes: Option<String>,
}

#[derive(Debug, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct PatchFeedbackRequest {
    pub id: Option<String>,
    pub status: Option<String>,
    pub resolution_notes: Option<String>,
}

fn feedback_key(comment: &str, article_title: Option<&str>) -> String {
    let c = comment
        .chars()
        .take(45)
        .collect::<String>()
        .trim()
        .to_lowercase();
    match article_title
        .map(str::trim)
        .filter(|s| !s.is_empty())
    {
        Some(t) => format!("{}::{}", c, t.to_lowercase()),
        None => c,
    }
}

fn update_obsidian_feedback_log(
    comment: &str,
    article_title: Option<&str>,
    new_status: &str,
    notes: Option<&str>,
) {
    let Some(vault_root) = get_vault_path() else {
        return;
    };
    let path = Path::new(&vault_root).join("01 - Inbox/Synapse/Feedback-Log.md");
    let Ok(content) = std::fs::read_to_string(&path) else {
        return;
    };

    let comment_key = comment
        .chars()
        .take(45)
        .collect::<String>()
        .trim()
        .to_lowercase();
    let title_key = article_title
        .map(|t| t.trim().to_lowercase())
        .filter(|s| !s.is_empty());
    let mut modified = false;
    let sections: Vec<String> = content
        .split("\n### ")
        .enumerate()
        .map(|(i, sec)| {
            let full = if i == 0 {
                sec.to_string()
            } else {
                format!("### {sec}")
            };
            let full_lower = full.to_lowercase();
            let title_matches = match &title_key {
                Some(tk) => full_lower.contains(tk),
                None => true,
            };
            if full.starts_with("### ") && full_lower.contains(&comment_key) && title_matches {
                modified = true;
                let badge = if new_status == "implemented" || new_status == "resolved" {
                    match notes.filter(|n| !n.trim().is_empty()) {
                        Some(n) => format!("✅ **Implemented** — *{n}*"),
                        None => "✅ **Implemented**".to_string(),
                    }
                } else {
                    "⏳ **Open**".to_string()
                };
                STATUS_LINE_RE
                    .replace(&full, format!("*Status:* {badge}"))
                    .into_owned()
            } else {
                full
            }
        })
        .collect();

    if modified {
        let _ = std::fs::write(&path, sections.join("\n"));
    }
}

pub fn reconcile_feedback_with_obsidian(db: &SynapseDb) {
    let Some(vault_root) = get_vault_path() else {
        return;
    };
    let path = Path::new(&vault_root).join("01 - Inbox/Synapse/Feedback-Log.md");
    let Ok(content) = std::fs::read_to_string(&path) else {
        return;
    };

    let mut status_map: HashMap<String, (String, Option<String>)> = HashMap::new();
    for (i, raw_sec) in content.split("\n### ").enumerate() {
        let sec = if i == 0 {
            if !raw_sec.starts_with("### ") {
                continue;
            }
            raw_sec.to_string()
        } else {
            format!("### {raw_sec}")
        };

        let is_impl = sec.contains("✅ **Implemented**");
        let notes = IMPL_NOTES_RE
            .captures(&sec)
            .and_then(|c| c.get(1))
            .map(|m| m.as_str().trim().to_string());

        let mut comment_lines = Vec::new();
        let mut ctx_article: Option<String> = None;
        let mut recording = false;
        for line in sec.lines() {
            if recording {
                if let Some(rest) = line.strip_prefix("*Context Article:*") {
                    ctx_article = Some(
                        rest.trim()
                            .trim_start_matches("**")
                            .trim_end_matches("**")
                            .trim()
                            .to_string(),
                    );
                    break;
                }
                if line.starts_with("*View:*") || line.starts_with("---") {
                    break;
                }
                if !line.trim().is_empty() {
                    comment_lines.push(line.trim());
                }
            } else if line.starts_with("*Status:*") {
                recording = true;
            }
        }

        let key = feedback_key(&comment_lines.join(" "), ctx_article.as_deref());
        if !key.is_empty() {
            status_map.insert(
                key,
                (
                    if is_impl {
                        "implemented".to_string()
                    } else {
                        "open".to_string()
                    },
                    notes,
                ),
            );
        }
    }

    let Ok(conn) = db.lock_conn() else {
        return;
    };
    type FeedbackRow = (String, String, Option<String>, String, Option<i64>, Option<String>);
    let items: Vec<FeedbackRow> = conn
        .prepare("SELECT id, comment, article_title, coalesce(status, 'open'), resolved_at, resolution_notes FROM feedback")
        .and_then(|mut stmt| {
            let mapped = stmt.query_map([], |r| {
                Ok((
                    r.get(0)?,
                    r.get(1)?,
                    r.get(2)?,
                    r.get(3)?,
                    r.get(4)?,
                    r.get(5)?,
                ))
            })?;
            Ok(mapped.filter_map(Result::ok).collect())
        })
        .unwrap_or_default();

    let now_ts = Utc::now().timestamp();
    for (id, comment, article_title, status, resolved_at, res_notes) in items {
        let key = feedback_key(&comment, article_title.as_deref());
        if let Some((vault_status, vault_notes)) = status_map.get(&key) {
            if vault_status == "implemented" && status != "implemented" {
                let merged_notes = vault_notes.clone().or(res_notes);
                let _ = conn.execute(
                    "UPDATE feedback SET status = 'implemented', resolution_notes = ?1, resolved_at = ?2 WHERE id = ?3",
                    params![merged_notes, resolved_at.unwrap_or(now_ts), id],
                );
            } else if status == "implemented" && vault_status != "implemented" {
                update_obsidian_feedback_log(
                    &comment,
                    article_title.as_deref(),
                    "implemented",
                    res_notes.as_deref(),
                );
            }
        }
    }
}

async fn get_feedback(State(state): State<AppState>) -> Response {
    reconcile_feedback_with_obsidian(&state.db);

    let conn = match state.db.lock_conn() {
        Ok(c) => c,
        Err(e) => return err_500(e),
    };

    let seven_days_ago = Utc::now().timestamp() - 7 * 24 * 60 * 60;
    let _ = conn.execute(
        "DELETE FROM feedback WHERE status IN ('implemented', 'resolved') AND coalesce(resolved_at, created_at) < ?1",
        params![seven_days_ago],
    );

    let mut stmt = match conn.prepare(
        "SELECT id, coalesce(category, 'General'), comment, article_id, article_title, current_view, device_info, coalesce(status, 'open'), resolved_at, resolution_notes, created_at FROM feedback ORDER BY created_at DESC",
    ) {
        Ok(s) => s,
        Err(e) => return err_500(e),
    };

    let rows = match stmt.query_map([], |r| {
        Ok(FeedbackDto {
            id: r.get(0)?,
            category: r.get(1)?,
            comment: r.get(2)?,
            article_id: r.get(3)?,
            article_title: r.get(4)?,
            current_view: r.get(5)?,
            device_info: r.get(6)?,
            status: r.get(7)?,
            resolved_at: r.get(8)?,
            resolution_notes: r.get(9)?,
            created_at: r.get(10)?,
        })
    }) {
        Ok(r) => r,
        Err(e) => return err_500(e),
    };

    let list: Vec<FeedbackDto> = rows.filter_map(Result::ok).collect();
    (StatusCode::OK, Json(json!({ "feedback": list }))).into_response()
}

async fn post_feedback(
    State(state): State<AppState>,
    headers: HeaderMap,
    Json(body): Json<CreateFeedbackRequest>,
) -> Response {
    let comment = body.comment.unwrap_or_default().trim().to_string();
    if comment.is_empty() {
        return (
            StatusCode::BAD_REQUEST,
            Json(json!({ "error": "Comment is required" })),
        )
            .into_response();
    }

    let id = Uuid::new_v4().to_string();
    let now = Utc::now();
    let category = body
        .category
        .filter(|s| !s.trim().is_empty())
        .unwrap_or_else(|| "General".to_string());
    let status = body
        .status
        .filter(|s| !s.trim().is_empty())
        .unwrap_or_else(|| "open".to_string());
    let user_agent: String = headers
        .get(header::USER_AGENT)
        .and_then(|v| v.to_str().ok())
        .unwrap_or("Unknown Device")
        .chars()
        .take(200)
        .collect();

    {
        let conn = match state.db.lock_conn() {
            Ok(c) => c,
            Err(e) => return err_500(e),
        };
        if let Err(e) = conn.execute(
            "INSERT INTO feedback (id, category, comment, article_id, article_title, current_view, device_info, status, resolution_notes, created_at) VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8, ?9, ?10)",
            params![
                id,
                category,
                comment,
                body.article_id,
                body.article_title,
                body.current_view,
                user_agent,
                status,
                body.resolution_notes,
                now.timestamp()
            ],
        ) {
            return err_500(e);
        }
    }

    if let Some(vault_root) = get_vault_path() {
        let dir = Path::new(&vault_root).join("01 - Inbox/Synapse");
        let _ = std::fs::create_dir_all(&dir);
        let log_path = dir.join("Feedback-Log.md");
        if !log_path.exists() {
            let header_doc = format!(
                "---\ntitle: \"Synapse Feedback & Feature Backlog\"\ntags:\n  - synapse\n  - feedback\n  - backlog\ncreated: \"{}\"\n---\n\n# 💬 Synapse User Feedback & Ideas\n\nCurated user feedback from Synapse sessions for iteration.\n\n---\n\n",
                now.to_rfc3339()
            );
            let _ = std::fs::write(&log_path, header_doc);
        }
        let ctx_article = body
            .article_title
            .as_deref()
            .map(|t| format!("*Context Article:* **{t}**\n"))
            .unwrap_or_default();
        let ctx_view = body
            .current_view
            .as_deref()
            .map(|v| format!("*View:* `{v}`\n"))
            .unwrap_or_default();
        let entry = format!(
            "### [{category}] {}\n*Status:* ⏳ **Open**\n\n{comment}\n\n{ctx_article}{ctx_view}\n---\n\n",
            now.format("%d/%m/%Y, %H:%M:%S")
        );
        if let Ok(mut file) = std::fs::OpenOptions::new().append(true).open(&log_path) {
            let _ = file.write_all(entry.as_bytes());
        }
    }

    (StatusCode::OK, Json(json!({ "success": true, "id": id }))).into_response()
}

async fn patch_feedback(
    State(state): State<AppState>,
    Json(body): Json<PatchFeedbackRequest>,
) -> Response {
    let Some(id) = body.id.filter(|s| !s.trim().is_empty()) else {
        return (
            StatusCode::BAD_REQUEST,
            Json(json!({ "error": "Feedback ID is required" })),
        )
            .into_response();
    };

    let existing: Option<(String, Option<String>, Option<String>)> = {
        let conn = match state.db.lock_conn() {
            Ok(c) => c,
            Err(e) => return err_500(e),
        };
        match conn
            .query_row(
                "SELECT comment, article_title, resolution_notes FROM feedback WHERE id = ?1",
                params![id],
                |r| Ok((r.get(0)?, r.get(1)?, r.get(2)?)),
            )
            .optional()
        {
            Ok(v) => v,
            Err(e) => return err_500(e),
        }
    };

    let Some((comment, article_title, existing_notes)) = existing else {
        return (
            StatusCode::NOT_FOUND,
            Json(json!({ "error": "Feedback item not found" })),
        )
            .into_response();
    };

    {
        let conn = match state.db.lock_conn() {
            Ok(c) => c,
            Err(e) => return err_500(e),
        };
        if let Some(ref status) = body.status {
            let resolved_at = if status == "implemented" || status == "resolved" {
                Some(Utc::now().timestamp())
            } else {
                None
            };
            let _ = conn.execute(
                "UPDATE feedback SET status = ?1, resolved_at = coalesce(?2, resolved_at) WHERE id = ?3",
                params![status, resolved_at, id],
            );
        }
        if let Some(ref notes) = body.resolution_notes {
            let _ = conn.execute(
                "UPDATE feedback SET resolution_notes = ?1 WHERE id = ?2",
                params![notes, id],
            );
        }
    }

    if let Some(ref status) = body.status {
        let effective_notes = body.resolution_notes.as_deref().or(existing_notes.as_deref());
        update_obsidian_feedback_log(&comment, article_title.as_deref(), status, effective_notes);
    }

    (StatusCode::OK, Json(json!({ "success": true }))).into_response()
}

// ---------------------------------------------------------------------------
// /api/logs
// ---------------------------------------------------------------------------

#[derive(Debug, Deserialize, Default)]
pub struct LogsQueryParams {
    pub limit: Option<i64>,
}

async fn get_logs(
    State(state): State<AppState>,
    Query(q): Query<LogsQueryParams>,
) -> Response {
    let limit = q.limit.unwrap_or(100);
    let logs = get_recent_logs(&state.db, limit);
    (StatusCode::OK, Json(json!({ "logs": logs }))).into_response()
}

// ---------------------------------------------------------------------------
// /api/profile
// ---------------------------------------------------------------------------

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct UserProfileDto {
    pub id: String,
    pub display_name: String,
    pub bio: Option<String>,
    pub reading_speed_wpm: i64,
    pub default_category: String,
    pub obsidian_vault_subfolder: String,
    pub obsidian_save_mode: String,
    pub work_digest_name: String,
    pub work_digest_email: Option<String>,
    pub theme_preference: String,
    pub summary_style: String,
    pub created_at: i64,
    pub updated_at: i64,
}

#[derive(Debug, Deserialize, Default)]
#[serde(rename_all = "camelCase")]
pub struct PatchProfileRequest {
    pub display_name: Option<String>,
    pub bio: Option<String>,
    pub reading_speed_wpm: Option<i64>,
    pub default_category: Option<String>,
    pub obsidian_vault_subfolder: Option<String>,
    pub obsidian_save_mode: Option<String>,
    pub work_digest_name: Option<String>,
    pub work_digest_email: Option<Option<String>>,
    pub theme_preference: Option<String>,
    pub summary_style: Option<String>,
}

fn fetch_or_create_default_profile(db: &SynapseDb) -> Result<UserProfileDto, String> {
    let conn = db.lock_conn().map_err(|e| e.to_string())?;
    let query = "SELECT id, display_name, bio, coalesce(reading_speed_wpm, 230), coalesce(default_category, 'All'), coalesce(obsidian_vault_subfolder, '01 - Inbox/Synapse'), coalesce(obsidian_save_mode, 'markdown_with_assets'), coalesce(work_digest_name, 'Work'), work_digest_email, coalesce(theme_preference, 'system'), coalesce(summary_style, 'concise'), created_at, updated_at FROM user_profiles WHERE id = 'default'";

    let map_row = |r: &rusqlite::Row<'_>| -> rusqlite::Result<UserProfileDto> {
        Ok(UserProfileDto {
            id: r.get(0)?,
            display_name: r.get(1)?,
            bio: r.get(2)?,
            reading_speed_wpm: r.get(3)?,
            default_category: r.get(4)?,
            obsidian_vault_subfolder: r.get(5)?,
            obsidian_save_mode: r.get(6)?,
            work_digest_name: r.get(7)?,
            work_digest_email: r.get(8)?,
            theme_preference: r.get(9)?,
            summary_style: r.get(10)?,
            created_at: r.get(11)?,
            updated_at: r.get(12)?,
        })
    };

    if let Some(existing) = conn
        .query_row(query, [], map_row)
        .optional()
        .map_err(|e| e.to_string())?
    {
        return Ok(existing);
    }

    let now = Utc::now().timestamp();
    conn.execute(
        "INSERT INTO user_profiles (id, display_name, bio, reading_speed_wpm, default_category, obsidian_vault_subfolder, obsidian_save_mode, work_digest_name, work_digest_email, theme_preference, summary_style, created_at, updated_at) VALUES ('default', 'Reader', 'Curator & deep reader', 230, 'All', '01 - Inbox/Synapse', 'markdown_with_assets', 'Work', NULL, 'system', 'concise', ?1, ?1)",
        params![now],
    )
    .map_err(|e| e.to_string())?;

    conn.query_row(query, [], map_row).map_err(|e| e.to_string())
}

async fn get_profile(State(state): State<AppState>) -> Response {
    match fetch_or_create_default_profile(&state.db) {
        Ok(profile) => (
            StatusCode::OK,
            Json(json!({ "success": true, "profile": profile })),
        )
            .into_response(),
        Err(e) => err_500(e),
    }
}

async fn patch_profile(
    State(state): State<AppState>,
    Json(body): Json<PatchProfileRequest>,
) -> Response {
    let mut current = match fetch_or_create_default_profile(&state.db) {
        Ok(p) => p,
        Err(e) => return err_500(e),
    };

    if let Some(v) = body.display_name {
        let t = v.trim();
        if !t.is_empty() {
            current.display_name = t.to_string();
        }
    }
    if let Some(v) = body.bio {
        current.bio = Some(v.trim().to_string());
    }
    if let Some(wpm) = body.reading_speed_wpm {
        if (50..=1000).contains(&wpm) {
            current.reading_speed_wpm = wpm;
        }
    }
    if let Some(v) = body.default_category {
        current.default_category = v.trim().to_string();
    }
    if let Some(v) = body.obsidian_vault_subfolder {
        current.obsidian_vault_subfolder = v.trim().to_string();
    }
    if let Some(v) = body.obsidian_save_mode {
        current.obsidian_save_mode = v;
    }
    if let Some(v) = body.work_digest_name {
        let t = v.trim();
        if !t.is_empty() {
            current.work_digest_name = t.to_string();
        }
    }
    if let Some(opt_email) = body.work_digest_email {
        current.work_digest_email = opt_email
            .map(|s| s.trim().to_string())
            .filter(|s| !s.is_empty());
    }
    if let Some(v) = body.theme_preference {
        current.theme_preference = v;
    }
    if let Some(v) = body.summary_style {
        current.summary_style = v;
    }
    current.updated_at = Utc::now().timestamp();

    {
        let conn = match state.db.lock_conn() {
            Ok(c) => c,
            Err(e) => return err_500(e),
        };
        if let Err(e) = conn.execute(
            "UPDATE user_profiles SET display_name=?1, bio=?2, reading_speed_wpm=?3, default_category=?4, obsidian_vault_subfolder=?5, obsidian_save_mode=?6, work_digest_name=?7, work_digest_email=?8, theme_preference=?9, summary_style=?10, updated_at=?11 WHERE id='default'",
            params![
                current.display_name,
                current.bio,
                current.reading_speed_wpm,
                current.default_category,
                current.obsidian_vault_subfolder,
                current.obsidian_save_mode,
                current.work_digest_name,
                current.work_digest_email,
                current.theme_preference,
                current.summary_style,
                current.updated_at,
            ],
        ) {
            return err_500(e);
        }
    }

    (
        StatusCode::OK,
        Json(json!({ "success": true, "profile": current })),
    )
        .into_response()
}

// ---------------------------------------------------------------------------
// /api/admin/backup & /api/admin/rehydrate
// ---------------------------------------------------------------------------

async fn get_admin_backup(State(state): State<AppState>) -> Response {
    let backup_dir = default_backup_dir();
    let integrity = verify_live_integrity(&state.db);
    let backups = list_backups(&backup_dir);
    (
        StatusCode::OK,
        Json(json!({
            "status": "ok",
            "integrity": integrity,
            "backupCount": backups.len(),
            "backups": backups,
        })),
    )
        .into_response()
}

async fn post_admin_backup(State(state): State<AppState>) -> Response {
    let backup_dir = default_backup_dir();
    let result = create_database_backup(&state.db, &backup_dir);
    if !result.success {
        return (
            StatusCode::INTERNAL_SERVER_ERROR,
            Json(json!({
                "status": "error",
                "error": result.error.unwrap_or_else(|| "Backup failed".to_string()),
            })),
        )
            .into_response();
    }

    write_log(
        &state.db,
        "INFO",
        "BackupService",
        &format!("Atomic snapshot created: {}", result.filename),
        Some(&json!({ "sizeBytes": result.size_bytes, "durationMs": result.duration_ms })),
    );

    let msg = format!("Atomic snapshot successfully created: {}", result.filename);
    (
        StatusCode::OK,
        Json(json!({
            "status": "ok",
            "backup": result,
            "message": msg,
        })),
    )
        .into_response()
}

#[derive(Debug, Deserialize, Default)]
#[serde(rename_all = "camelCase")]
pub struct RehydrateRequest {
    pub refetch: Option<bool>,
    pub sync: Option<bool>,
    pub limit: Option<i64>,
    pub since_hours: Option<i64>,
}

async fn post_admin_rehydrate(
    State(state): State<AppState>,
    body: Option<Json<RehydrateRequest>>,
) -> Response {
    let req = body.map(|b| b.0).unwrap_or_default();
    let sync = req.sync.unwrap_or(true);
    let limit = req.limit.unwrap_or(1000).clamp(1, 5000);
    let since_hours = req.since_hours.unwrap_or(58).clamp(1, 24 * 365);
    let cutoff = Utc::now().timestamp() - since_hours * 3600;

    let (scanned, cleaned, comments_targets) = {
        let conn = match state.db.lock_conn() {
            Ok(c) => c,
            Err(e) => return err_500(e),
        };
        let rows: Vec<(String, String, String, Option<String>, Option<String>, Option<String>)> = conn
            .prepare(
                "SELECT id, title, url, snippet, full_content_html, full_content_markdown FROM feed_items WHERE coalesce(published_at, created_at) >= ?1 ORDER BY created_at DESC LIMIT ?2",
            )
            .and_then(|mut s| {
                let m = s.query_map(params![cutoff, limit], |r| {
                    Ok((r.get(0)?, r.get(1)?, r.get(2)?, r.get(3)?, r.get(4)?, r.get(5)?))
                })?;
                Ok(m.filter_map(Result::ok).collect())
            })
            .unwrap_or_default();

        let scanned = rows.len();
        let mut cleaned = 0usize;
        let mut comments_targets: Vec<(String, String, String, Option<String>)> = Vec::new();
        for (id, title, url, snippet, html, md) in rows {
            let new_snippet = snippet.as_deref().map(strip_inline_css_and_scripts);
            let new_html = html
                .as_deref()
                .map(|h| clean_article_html_with_context(h, Some(&title), Some(&url)));
            let new_md = if new_html != html {
                new_html.as_deref().map(html_to_gfm_markdown)
            } else {
                md.as_deref().map(clean_article_markdown)
            };
            if (new_snippet != snippet || new_html != html || new_md != md)
                && conn
                    .execute(
                        "UPDATE feed_items SET snippet = ?1, full_content_html = ?2, full_content_markdown = ?3 WHERE id = ?4",
                        params![new_snippet, new_html, new_md, id],
                    )
                    .is_ok()
            {
                cleaned += 1;
            }
            if req.refetch.unwrap_or(false) {
                let corrupted = new_html
                    .as_deref()
                    .map(is_comments_only_content)
                    .unwrap_or(false)
                    || new_md
                        .as_deref()
                        .map(is_comments_only_content)
                        .unwrap_or(false);
                if corrupted {
                    comments_targets.push((id, title, url, new_snippet));
                }
            }
        }
        (scanned, cleaned, comments_targets)
    };

    let mut refetched = 0usize;
    if req.refetch.unwrap_or(false) {
        for (id, title, url, snippet) in comments_targets {
            let mut repaired: Option<(String, String, i64)> = None;
            if let Some(ext) = fetch_and_extract_article(&url).await {
                if !is_comments_only_content(&ext.content_html)
                    && !is_comments_only_content(&ext.content_markdown)
                {
                    repaired = Some((ext.content_html, ext.content_markdown, 1));
                }
            }
            if repaired.is_none() {
                if let Some(snip) = snippet.as_deref().filter(|s| !s.trim().is_empty()) {
                    if !is_comments_only_content(snip) {
                        let fallback_html =
                            clean_article_html_with_context(snip, Some(&title), Some(&url));
                        let fallback_md = html_to_gfm_markdown(&fallback_html);
                        if !fallback_html.trim().is_empty()
                            && !is_comments_only_content(&fallback_html)
                        {
                            repaired = Some((fallback_html, fallback_md, 0));
                        }
                    }
                }
            }
            if let Some((new_html, new_md, is_full)) = repaired {
                if let Ok(conn) = state.db.lock_conn() {
                    if conn
                        .execute(
                            "UPDATE feed_items SET full_content_html = ?1, full_content_markdown = ?2, is_full_fetched = ?3 WHERE id = ?4",
                            params![new_html, new_md, is_full, id],
                        )
                        .is_ok()
                    {
                        refetched += 1;
                    }
                }
            }
        }
    }

    let sync_summary = if sync {
        Some(sync_all_feeds(state.db.clone(), state.sync_telemetry.clone(), 16).await)
    } else {
        None
    };

    (
        StatusCode::OK,
        Json(json!({
            "success": true,
            "rehydrate": {
                "scanned": scanned,
                "cleaned": cleaned,
                "refetched": refetched,
                "refetch": req.refetch.unwrap_or(false),
            },
            "sync": sync_summary,
        })),
    )
        .into_response()
}

// ---------------------------------------------------------------------------
// /api/system/status
// ---------------------------------------------------------------------------

async fn get_system_status() -> Response {
    let vault_path = get_vault_path();
    let vault_configured = vault_path.is_some();
    let has_google_auth = std::env::var("GOOGLE_SERVICE_ACCOUNT_KEY")
        .ok()
        .filter(|s| !s.trim().is_empty())
        .is_some()
        || std::env::var("GOOGLE_OAUTH_ACCESS_TOKEN")
            .ok()
            .filter(|s| !s.trim().is_empty())
            .is_some();
    let auth_mode = std::env::var("AUTH_MODE")
        .unwrap_or_else(|_| "none".to_string())
        .to_lowercase();
    let has_whitelist = std::env::var("ALLOWED_EMAILS")
        .ok()
        .map(|s| !s.trim().is_empty())
        .unwrap_or(false);

    (
        StatusCode::OK,
        Json(json!({
            "success": true,
            "obsidian": {
                "configured": vault_configured,
                "path": vault_path,
            },
            "googleDocs": {
                "configured": has_google_auth,
            },
            "auth": {
                "mode": auth_mode,
                "hasWhitelist": has_whitelist,
            },
        })),
    )
        .into_response()
}

// ---------------------------------------------------------------------------
// /api/feeds/export/opml & /api/feeds/import-opml
// ---------------------------------------------------------------------------

async fn get_feeds_export_opml(State(state): State<AppState>) -> Response {
    match state.db.list_feeds() {
        Ok(feeds) => {
            let xml = export_opml(&feeds);
            (
                StatusCode::OK,
                [
                    (header::CONTENT_TYPE, "application/xml; charset=utf-8"),
                    (
                        header::CONTENT_DISPOSITION,
                        "attachment; filename=\"synapse-feeds.opml\"",
                    ),
                ],
                xml,
            )
                .into_response()
        }
        Err(e) => err_500(e),
    }
}

#[derive(Debug, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ImportOpmlRequest {
    pub opml_xml: Option<String>,
    pub xml: Option<String>,
}

async fn post_feeds_import_opml(
    State(state): State<AppState>,
    Json(body): Json<ImportOpmlRequest>,
) -> Response {
    let content = body.opml_xml.or(body.xml).unwrap_or_default();
    if content.trim().is_empty() {
        return (
            StatusCode::BAD_REQUEST,
            Json(json!({ "error": "opmlXml is required" })),
        )
            .into_response();
    }

    let outlines = parse_opml(&content);
    let total = outlines.len();
    let mut imported = 0usize;
    let mut skipped = 0usize;

    for outline in outlines {
        if validate_safe_url(&outline.xml_url).is_err() {
            skipped += 1;
            continue;
        }
        if let Ok(Some(_)) = state.db.find_feed_by_url(&outline.xml_url) {
            skipped += 1;
            continue;
        }
        match state.db.insert_feed(
            &outline.title,
            &outline.xml_url,
            outline.html_url.as_deref(),
            &outline.category,
            "rss",
            "independent",
            false,
            false,
        ) {
            Ok(_) => imported += 1,
            Err(_) => skipped += 1,
        }
    }

    (
        StatusCode::OK,
        Json(json!({
            "success": true,
            "imported": imported,
            "skipped": skipped,
            "total": total,
        })),
    )
        .into_response()
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::api::build_router;
    use std::sync::Arc;
    use std::time::Instant;
    use tokio::net::TcpListener;
    use tokio::sync::RwLock;

    #[tokio::test]
    async fn extra_routes_full_parity_integration_test() {
        let listener = TcpListener::bind("127.0.0.1:0").await.unwrap();
        let addr = listener.local_addr().unwrap();
        let base = format!("http://{addr}");

        let db = SynapseDb::open_in_memory().unwrap();
        write_log(&db, "INFO", "Boot", "synapse-rs test boot", Some(&json!({ "ok": true })));

        let state = AppState {
            db,
            started_at: Instant::now(),
            version: "0.1.0".to_string(),
            sync_telemetry: Arc::new(RwLock::new(None)),
        };

        let app = build_router(state);
        tokio::spawn(async move {
            axum::serve(listener, app).await.unwrap();
        });

        let client = reqwest::Client::new();

        // 1. Boards GET/POST
        let b_post: serde_json::Value = client
            .post(format!("{base}/api/boards"))
            .json(&json!({ "name": "Threat Intel", "color": "#EF4444" }))
            .send()
            .await
            .unwrap()
            .json()
            .await
            .unwrap();
        assert_eq!(b_post["success"], true);
        assert_eq!(b_post["board"]["name"], "Threat Intel");

        let b_get: serde_json::Value = client
            .get(format!("{base}/api/boards"))
            .send()
            .await
            .unwrap()
            .json()
            .await
            .unwrap();
        assert_eq!(b_get["boards"].as_array().unwrap().len(), 1);

        // 2. Profile GET/PATCH
        let p_get: serde_json::Value = client
            .get(format!("{base}/api/profile"))
            .send()
            .await
            .unwrap()
            .json()
            .await
            .unwrap();
        assert_eq!(p_get["profile"]["displayName"], "Reader");

        let p_patch: serde_json::Value = client
            .patch(format!("{base}/api/profile"))
            .json(&json!({ "displayName": "Harry", "readingSpeedWpm": 300, "workDigestName": "SecOps" }))
            .send()
            .await
            .unwrap()
            .json()
            .await
            .unwrap();
        assert_eq!(p_patch["profile"]["displayName"], "Harry");
        assert_eq!(p_patch["profile"]["readingSpeedWpm"], 300);

        // 3. Work Digest GET/POST/PATCH
        client
            .post(format!("{base}/api/reading-list"))
            .json(&json!({
                "url": "https://example.org/work-paper",
                "title": "Zero Trust Architecture",
                "isWork": true
            }))
            .send()
            .await
            .unwrap();

        let d_get: serde_json::Value = client
            .get(format!("{base}/api/digest/work"))
            .send()
            .await
            .unwrap()
            .json()
            .await
            .unwrap();
        assert_eq!(d_get["count"], 1);
        assert!(d_get["subject"].as_str().unwrap().contains("SecOps Digest"));

        client
            .post(format!("{base}/api/digest/work"))
            .json(&json!({}))
            .send()
            .await
            .unwrap();
        let d_after: serde_json::Value = client
            .get(format!("{base}/api/digest/work"))
            .send()
            .await
            .unwrap()
            .json()
            .await
            .unwrap();
        assert_eq!(d_after["count"], 0);

        client
            .patch(format!("{base}/api/digest/work"))
            .json(&json!({}))
            .send()
            .await
            .unwrap();
        let d_reset: serde_json::Value = client
            .get(format!("{base}/api/digest/work"))
            .send()
            .await
            .unwrap()
            .json()
            .await
            .unwrap();
        assert_eq!(d_reset["count"], 1);

        // 4. Feedback POST/GET/PATCH
        let fb_post: serde_json::Value = client
            .post(format!("{base}/api/feedback"))
            .json(&json!({ "category": "UX", "comment": "Love the Rust speed!" }))
            .send()
            .await
            .unwrap()
            .json()
            .await
            .unwrap();
        assert_eq!(fb_post["success"], true);
        let fb_id = fb_post["id"].as_str().unwrap().to_string();

        let fb_patch: serde_json::Value = client
            .patch(format!("{base}/api/feedback"))
            .json(&json!({ "id": fb_id, "status": "implemented", "resolutionNotes": "Shipped in v2" }))
            .send()
            .await
            .unwrap()
            .json()
            .await
            .unwrap();
        assert_eq!(fb_patch["success"], true);

        let fb_get: serde_json::Value = client
            .get(format!("{base}/api/feedback"))
            .send()
            .await
            .unwrap()
            .json()
            .await
            .unwrap();
        assert_eq!(fb_get["feedback"][0]["status"], "implemented");

        // 5. Logs GET
        let logs_get: serde_json::Value = client
            .get(format!("{base}/api/logs?limit=10"))
            .send()
            .await
            .unwrap()
            .json()
            .await
            .unwrap();
        assert_eq!(logs_get["logs"].as_array().unwrap().len(), 1);

        // 6. System status GET
        let sys_get: serde_json::Value = client
            .get(format!("{base}/api/system/status"))
            .send()
            .await
            .unwrap()
            .json()
            .await
            .unwrap();
        assert_eq!(sys_get["success"], true);

        // 7. Admin rehydrate (sync: false)
        let reh_post: serde_json::Value = client
            .post(format!("{base}/api/admin/rehydrate"))
            .json(&json!({ "sync": false, "limit": 50 }))
            .send()
            .await
            .unwrap()
            .json()
            .await
            .unwrap();
        assert_eq!(reh_post["success"], true);

        // 8. Admin backup GET (integrity check)
        let bkp_get: serde_json::Value = client
            .get(format!("{base}/api/admin/backup"))
            .send()
            .await
            .unwrap()
            .json()
            .await
            .unwrap();
        assert_eq!(bkp_get["status"], "ok");
        assert_eq!(bkp_get["integrity"]["healthy"], true);

        // 9. OPML import + export
        let opml_xml = r#"<?xml version="1.0"?><opml version="2.0"><body><outline text="Sec"><outline text="Krebs" xmlUrl="https://krebs.example.org/rss"/></outline></body></opml>"#;
        let imp_res: serde_json::Value = client
            .post(format!("{base}/api/feeds/import-opml"))
            .json(&json!({ "opmlXml": opml_xml }))
            .send()
            .await
            .unwrap()
            .json()
            .await
            .unwrap();
        assert_eq!(imp_res["imported"], 1);

        let exp_text = client
            .get(format!("{base}/api/feeds/export/opml"))
            .send()
            .await
            .unwrap()
            .text()
            .await
            .unwrap();
        assert!(exp_text.contains("https://krebs.example.org/rss"));
    }
}
