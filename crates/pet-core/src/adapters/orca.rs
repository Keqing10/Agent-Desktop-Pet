use crate::adapters::{file_uri_readonly, SqliteStamp};
use crate::config::AppConfig;
use crate::model::{
    map_tool_name, now_ms, ActivityKind, AgentSource, JumpTarget, RoleId, StatusUpdate, ToolHint,
    WorkState,
};
use pet_platform::{AppKind, PlatformServices};
use rusqlite::{Connection, OpenFlags};
use serde::Deserialize;
use std::collections::HashMap;
use std::path::{Path, PathBuf};
use std::time::Duration;

const ROSTER_TTL_MS: u64 = 60_000;

#[derive(Debug, Clone)]
struct BotBinding {
    bot_id: String,
    home_session_id: String,
}

#[derive(Default)]
pub struct OrcaAdapter {
    last_roster_refresh_ms: u64,
    roster: HashMap<RoleId, BotBinding>,
    last_session_db_stamp: SqliteStamp,
    last_profile_db_stamp: SqliteStamp,
    cached_updates: HashMap<RoleId, StatusUpdate>,
}

#[derive(Debug, Deserialize)]
struct Envelope<T> {
    result: Option<T>,
}

#[derive(Debug, Deserialize)]
struct RosterResult {
    bots: Vec<BotItem>,
}

#[derive(Debug, Deserialize)]
struct BotItem {
    id: String,
    name: String,
    server: Option<serde_json::Value>,
}

#[derive(Debug, Deserialize)]
struct ChatsResult {
    chats: Vec<ChatItem>,
}

#[derive(Debug, Deserialize)]
#[serde(rename_all = "camelCase")]
struct ChatItem {
    id: String,
    home: bool,
    closed: bool,
    home_of: Option<serde_json::Value>,
}

impl OrcaAdapter {
    pub fn force_refresh(&mut self) {
        self.last_roster_refresh_ms = 0;
        self.last_session_db_stamp = SqliteStamp::default();
        self.last_profile_db_stamp = SqliteStamp::default();
    }

    pub fn poll(
        &mut self,
        services: &dyn PlatformServices,
        config: &AppConfig,
    ) -> Vec<StatusUpdate> {
        if !config.enable_orca {
            return Vec::new();
        }
        let now = now_ms();
        let Some(orca_data_dir) = services.paths().orca_data_dir else {
            return Vec::new();
        };
        let session_db = orca_data_dir.join("agent-session-domain.db");
        if !session_db.exists() {
            return Vec::new();
        }

        let running = services
            .detect_app(AppKind::Orca)
            .map(|a| a.running)
            .unwrap_or(false);
        if !running {
            self.roster.clear();
            self.last_roster_refresh_ms = 0;
            return Vec::new();
        }

        // Refresh bot roster at most once per 60s via hidden `orca.exe` CLI.
        if self.roster.is_empty() || now.saturating_sub(self.last_roster_refresh_ms) >= ROSTER_TTL_MS
        {
            self.last_roster_refresh_ms = now;
            let cli = config
                .orca_cli_override
                .as_deref()
                .map(PathBuf::from)
                .filter(|p| p.exists())
                .or_else(|| services.orca_cli_path());
            if let Some(cli_path) = cli {
                self.refresh_roster(services, &cli_path, config);
            }
        }

        if self.roster.is_empty() {
            return Vec::new();
        }

        // Zero-scan stat-gate: skip opening SQLite if DB & WAL metadata are unchanged.
        let session_stamp = SqliteStamp::read(&session_db);
        let profile_db = orca_data_dir
            .join("profiles")
            .join("local-default")
            .join("profile-state.db");
        let profile_stamp = SqliteStamp::read(&profile_db);

        if session_stamp == self.last_session_db_stamp
            && profile_stamp == self.last_profile_db_stamp
            && !self.cached_updates.is_empty()
        {
            return Vec::new();
        }

        let flags = OpenFlags::SQLITE_OPEN_READ_ONLY | OpenFlags::SQLITE_OPEN_URI;
        let Ok(conn) = Connection::open_with_flags(file_uri_readonly(&session_db), flags) else {
            return Vec::new();
        };
        let _ = conn.busy_timeout(Duration::from_millis(50));

        self.last_session_db_stamp = session_stamp;
        self.last_profile_db_stamp = profile_stamp;

        let mut updates = Vec::new();
        for (&role, binding) in &self.roster {
            let state = query_session_state(&conn, &binding.home_session_id)
                .unwrap_or(WorkState::Idle);
            let detail = format!("Orca · {}", role.short_title());
            let upd = StatusUpdate {
                role,
                source: AgentSource::Orca,
                state,
                detail,
                jump: Some(JumpTarget::OrcaChat {
                    bot_id: binding.bot_id.clone(),
                    session_id: binding.home_session_id.clone(),
                }),
                timestamp_ms: now,
            };
            self.cached_updates.insert(role, upd.clone());
            updates.push(upd);
        }
        updates
    }

    fn refresh_roster(&mut self, services: &dyn PlatformServices, cli: &Path, config: &AppConfig) {
        let Ok(raw) =
            services.run_hidden_command(cli, &["bot", "list", "--json"], Duration::from_secs(5))
        else {
            return;
        };
        let Ok(env) = serde_json::from_slice::<Envelope<RosterResult>>(&raw) else {
            return;
        };
        let Some(result) = env.result else {
            return;
        };
        let local_bots: Vec<BotItem> = result
            .bots
            .into_iter()
            .filter(|b| b.server.is_none())
            .collect();

        let mut next = HashMap::new();
        for role in RoleId::ALL {
            let targets = config.role_config(role).orca_bot_names;
            let matched: Vec<&BotItem> = local_bots
                .iter()
                .filter(|b| targets.iter().any(|t| t == &b.name))
                .collect();
            if matched.len() != 1 {
                continue;
            }
            let bot = matched[0];
            if let Some(home) = fetch_owner_home(services, cli, &bot.id) {
                next.insert(
                    role,
                    BotBinding {
                        bot_id: bot.id.clone(),
                        home_session_id: home,
                    },
                );
            }
        }
        self.roster = next;
    }
}

fn fetch_owner_home(services: &dyn PlatformServices, cli: &Path, bot_id: &str) -> Option<String> {
    let raw = services
        .run_hidden_command(
            cli,
            &["bot", "chats", "--bot", bot_id, "--json"],
            Duration::from_secs(5),
        )
        .ok()?;
    let env: Envelope<ChatsResult> = serde_json::from_slice(&raw).ok()?;
    let chats = env.result?.chats;
    let homes: Vec<&ChatItem> = chats
        .iter()
        .filter(|c| {
            c.home
                && !c.closed
                && match &c.home_of {
                    None => true,
                    Some(serde_json::Value::String(s)) => s == "owner",
                    Some(_) => false,
                }
        })
        .collect();
    if homes.len() != 1 {
        return None;
    }
    Some(strip_session_prefix(&homes[0].id).to_string())
}

fn strip_session_prefix(id: &str) -> &str {
    id.strip_prefix("chat:")
        .or_else(|| id.strip_prefix("orca_session_id:"))
        .unwrap_or(id)
}

pub fn open_orca_chat(
    services: &dyn PlatformServices,
    config: &AppConfig,
    bot_id: &str,
    session_id: &str,
) -> Result<(), String> {
    let cli = config
        .orca_cli_override
        .as_deref()
        .map(PathBuf::from)
        .filter(|p| p.exists())
        .or_else(|| services.orca_cli_path());
    if let Some(cli_path) = cli {
        let _ = services.run_hidden_command(
            &cli_path,
            &[
                "bot",
                "chats",
                "open",
                session_id,
                "--bot",
                bot_id,
                "--focus",
                "--json",
            ],
            Duration::from_secs(5),
        );
    }
    services.focus_app(AppKind::Orca)
}

/// Ported read-only query from macOS `PetActivity.swift`.
/// Only reads lifecycle/kind/tool-name metadata; never reads prompts or messages.
const CURRENT_TURN_CTE: &str = r#"
WITH head AS (
    SELECT session_id, epoch, derived_turn_item_id, last_sequence, highest_fence
      FROM journal_chat_state
     WHERE session_id = ?1 AND epoch IS NOT NULL
), boundary AS (
    SELECT i.item_id, i.epoch, i.sequence, i.sequence_index, i.ordinal, i.owner_fence,
           i.kind, i.lifecycle_state, i.turn_completed_at, i.context_clear, i.turn_id,
           i.root, i.unverified_end
      FROM journal_items AS i
     WHERE i.session_id = ?1 AND i.epoch = (SELECT epoch FROM head)
       AND i.hidden = 0 AND i.turn_marker = 1
     ORDER BY i.sequence DESC, i.sequence_index DESC, i.ordinal DESC LIMIT 1
), turn AS (
    SELECT b.*, h.highest_fence, h.last_sequence FROM boundary b, head h
     WHERE b.root = 1 AND b.kind IN ('turn','status')
       AND b.turn_id IS NOT NULL AND b.context_clear = 0 AND b.unverified_end = 0
       AND b.sequence <= h.last_sequence
       AND (h.derived_turn_item_id IS NULL OR h.derived_turn_item_id = b.item_id)
)
"#;

pub fn query_session_state(conn: &Connection, session_id: &str) -> Option<WorkState> {
    let active_sql = format!(
        r#"{CURRENT_TURN_CTE}
        SELECT w.kind, w.message_role, w.lifecycle_state, w.subagent_row, w.live_work,
               CASE WHEN w.kind = 'tool-call' AND w.lifecycle_state = 'running'
                    THEN json_extract(w.payload_json,'$.body.name') END
          FROM turn t CROSS JOIN journal_items w
         WHERE t.lifecycle_state = 'running' AND t.turn_completed_at IS NULL
           AND w.session_id = ?1 AND w.epoch = t.epoch
           AND w.hidden = 0 AND w.turn_item_id IS NOT NULL AND w.turn_item_id = t.item_id
           AND w.kind IN ('message','tool-call','diff') AND w.unverified_end = 0
           AND w.sequence <= t.last_sequence AND w.owner_fence = t.highest_fence
           AND (w.root = 1 OR w.subagent_row = 1)
           AND (w.lifecycle_state IN ('running','streaming','in_progress') OR w.live_work = 1)
         ORDER BY w.sequence DESC, w.sequence_index DESC, w.ordinal DESC LIMIT 1
        "#
    );

    if let Ok(mut stmt) = conn.prepare(&active_sql) {
        if let Ok(Some(state)) = stmt
            .query_row([session_id], |row| {
                let kind: String = row.get(0)?;
                let role: Option<String> = row.get(1)?;
                let lifecycle: Option<String> = row.get(2)?;
                let subagent: i64 = row.get(3).unwrap_or(0);
                let live_work: i64 = row.get(4).unwrap_or(0);
                let tool_name: Option<String> = row.get(5)?;
                Ok(decode_active(
                    &kind,
                    role.as_deref(),
                    lifecycle.as_deref(),
                    subagent == 1,
                    live_work == 1,
                    tool_name.as_deref(),
                ))
            })
            .optional()
        {
            return Some(state);
        }
    }

    // Check if the latest turn is still running with no active child row yet.
    let turn_sql = format!(
        r#"{CURRENT_TURN_CTE}
        SELECT t.lifecycle_state, t.turn_completed_at,
               CASE t.kind WHEN 'turn' THEN json_extract(i.payload_json,'$.body.outcome')
                           WHEN 'status' THEN json_extract(i.payload_json,'$.body.turnLifecycle.outcome') END
          FROM turn t CROSS JOIN journal_items i
         WHERE i.session_id = ?1 AND i.epoch = t.epoch AND i.item_id = t.item_id
        "#
    );
    let mut stmt = conn.prepare(&turn_sql).ok()?;
    stmt.query_row([session_id], |row| {
        let lifecycle: Option<String> = row.get(0)?;
        let completed_at: Option<i64> = row.get(1)?;
        let outcome: Option<String> = row.get(2)?;
        Ok((lifecycle, completed_at, outcome))
    })
    .ok()
    .map(|(lifecycle, completed_at, outcome)| match lifecycle.as_deref() {
        Some("running") if completed_at.is_none() => WorkState::Working {
            activity: ActivityKind::Thinking,
        },
        Some("failed") => WorkState::Failed,
        _ if outcome.as_deref() == Some("failure") => WorkState::Failed,
        Some("completed") => WorkState::Done {
            reply_key: completed_at.map(|ts| format!("orca:{session_id}:{ts}")),
            unread: None,
        },
        _ => WorkState::Idle,
    })
}

fn decode_active(
    kind: &str,
    message_role: Option<&str>,
    lifecycle: Option<&str>,
    is_subagent: bool,
    live_work: bool,
    tool_name: Option<&str>,
) -> WorkState {
    let running = matches!(lifecycle, Some("running" | "streaming" | "in_progress"));
    if is_subagent && (running || live_work) {
        return WorkState::Working {
            activity: ActivityKind::Delegating,
        };
    }
    if !running {
        return WorkState::Working {
            activity: ActivityKind::Thinking,
        };
    }
    if kind == "message" {
        return match message_role {
            Some("reasoning") => WorkState::Working {
                activity: ActivityKind::Thinking,
            },
            Some("assistant") => WorkState::Working {
                activity: ActivityKind::Writing,
            },
            _ => WorkState::Working {
                activity: ActivityKind::Thinking,
            },
        };
    }
    if kind == "tool-call" {
        if let Some(name) = tool_name {
            return match map_tool_name(name) {
                Some(ToolHint::Waiting) => WorkState::Waiting,
                Some(ToolHint::Activity(activity)) => WorkState::Working { activity },
                None => WorkState::Working {
                    activity: ActivityKind::Thinking,
                },
            };
        }
    }
    WorkState::Working {
        activity: ActivityKind::Thinking,
    }
}

trait OptionalRow<T> {
    fn optional(self) -> Result<Option<T>, rusqlite::Error>;
}

impl<T> OptionalRow<T> for Result<T, rusqlite::Error> {
    fn optional(self) -> Result<Option<T>, rusqlite::Error> {
        match self {
            Ok(v) => Ok(Some(v)),
            Err(rusqlite::Error::QueryReturnedNoRows) => Ok(None),
            Err(e) => Err(e),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn query_session_state_reads_tool_call_and_done() {
        let conn = Connection::open_in_memory().unwrap();
        conn.execute_batch(
            r#"
            CREATE TABLE journal_chat_state (
                session_id TEXT PRIMARY KEY,
                epoch TEXT,
                derived_turn_item_id TEXT,
                last_sequence INTEGER NOT NULL,
                highest_fence INTEGER NOT NULL
            );
            CREATE TABLE journal_items (
                session_id TEXT NOT NULL,
                epoch TEXT NOT NULL,
                item_id TEXT NOT NULL,
                ordinal INTEGER NOT NULL,
                sequence INTEGER NOT NULL,
                sequence_index INTEGER NOT NULL,
                owner_fence INTEGER NOT NULL,
                kind TEXT NOT NULL,
                message_role TEXT,
                lifecycle_state TEXT,
                turn_completed_at INTEGER,
                context_clear INTEGER NOT NULL DEFAULT 0,
                turn_id TEXT,
                turn_item_id TEXT,
                root INTEGER NOT NULL DEFAULT 1,
                hidden INTEGER NOT NULL DEFAULT 0,
                turn_marker INTEGER NOT NULL DEFAULT 0,
                unverified_end INTEGER NOT NULL DEFAULT 0,
                subagent_row INTEGER NOT NULL DEFAULT 0,
                live_work INTEGER NOT NULL DEFAULT 0,
                payload_json TEXT NOT NULL DEFAULT '{}'
            );
            INSERT INTO journal_chat_state VALUES ('s1', 'e1', 't1', 10, 1);
            INSERT INTO journal_items (session_id, epoch, item_id, ordinal, sequence, sequence_index, owner_fence, kind, lifecycle_state, turn_id, turn_marker)
            VALUES ('s1', 'e1', 't1', 1, 1, 0, 1, 'turn', 'running', 'turn-1', 1);
            INSERT INTO journal_items (session_id, epoch, item_id, ordinal, sequence, sequence_index, owner_fence, kind, lifecycle_state, turn_item_id, payload_json)
            VALUES ('s1', 'e1', 'tc1', 2, 2, 0, 1, 'tool-call', 'running', 't1', '{"body":{"name":"edit_file"}}');
            "#,
        )
        .unwrap();

        let state = query_session_state(&conn, "s1").unwrap();
        assert_eq!(
            state,
            WorkState::Working {
                activity: ActivityKind::Writing
            }
        );

        conn.execute(
            "UPDATE journal_items SET lifecycle_state = 'completed', turn_completed_at = 12345 WHERE item_id = 't1'",
            [],
        )
        .unwrap();
        let done = query_session_state(&conn, "s1").unwrap();
        assert!(matches!(done, WorkState::Done { .. }));
    }
}
