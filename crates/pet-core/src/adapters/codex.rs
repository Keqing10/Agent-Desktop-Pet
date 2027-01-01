use crate::adapters::{file_uri_readonly, FileStamp, SqliteStamp};
use crate::config::AppConfig;
use crate::model::{
    map_tool_name, now_ms, ActivityKind, AgentSource, JumpTarget, RoleId, StatusUpdate, ToolHint,
    WorkState,
};
use pet_platform::{AppKind, PlatformServices};
use rusqlite::{Connection, OpenFlags};
use serde_json::Value;
use std::fs::File;
use std::io::{BufRead, BufReader, Seek, SeekFrom};
use std::path::{Path, PathBuf};
use std::time::Duration;

#[derive(Default)]
pub struct CodexAdapter {
    last_db_stamp: SqliteStamp,
    active_thread_id: Option<String>,
    active_rollout_path: Option<PathBuf>,
    last_rollout_stamp: FileStamp,
    last_offset: u64,
    last_state: Option<WorkState>,
}

impl CodexAdapter {
    pub fn force_refresh(&mut self) {
        self.last_db_stamp = SqliteStamp::default();
        self.last_rollout_stamp = FileStamp::default();
    }

    pub fn poll(
        &mut self,
        services: &dyn PlatformServices,
        config: &AppConfig,
    ) -> Vec<StatusUpdate> {
        if !config.enable_codex {
            return Vec::new();
        }
        let Some(codex_home) = services.paths().codex_home else {
            return Vec::new();
        };
        let running = services
            .detect_app(AppKind::Codex)
            .map(|a| a.running)
            .unwrap_or(false);
        if !running {
            return Vec::new();
        }

        let db_path = codex_home.join("state_5.sqlite");
        let db_stamp = SqliteStamp::read(&db_path);
        if db_stamp.exists() && db_stamp != self.last_db_stamp {
            self.last_db_stamp = db_stamp;
            if let Some((tid, rollout)) = query_latest_thread(&db_path) {
                if self.active_thread_id.as_deref() != Some(&tid) {
                    self.active_thread_id = Some(tid);
                    self.active_rollout_path = Some(rollout);
                    self.last_offset = 0;
                    self.last_rollout_stamp = FileStamp::default();
                }
            }
        }

        let Some(rollout_path) = self.active_rollout_path.clone() else {
            return Vec::new();
        };
        let stamp = FileStamp::read(&rollout_path);
        if stamp == self.last_rollout_stamp || stamp.modified.is_none() {
            return Vec::new();
        }

        // Handle file truncation or rotation cleanly.
        if stamp.size < self.last_offset {
            self.last_offset = 0;
        }
        let initial_thread_read = self.last_offset == 0;
        // On first sight of a large historic file, jump near the tail instead of reading from byte 0.
        if self.last_offset == 0 && stamp.size > 64 * 1024 {
            self.last_offset = stamp.size - 32 * 1024;
        }

        let (new_offset, new_state) = read_rollout_incremental(&rollout_path, self.last_offset);
        self.last_offset = new_offset;
        self.last_rollout_stamp = stamp;

        let Some(mut state) = new_state else {
            return Vec::new();
        };
        if initial_thread_read {
            if let WorkState::Done {
                reply_key,
                unread: None,
            } = state
            {
                state = WorkState::Done {
                    reply_key,
                    unread: Some(false),
                };
            }
        }
        self.last_state = Some(state.clone());

        let jump = self
            .active_thread_id
            .clone()
            .map(|thread_id| JumpTarget::CodexThread { thread_id })
            .or(Some(JumpTarget::NativeApp(AppKind::Codex)));

        vec![StatusUpdate {
            role: RoleId::Gpt,
            source: AgentSource::Codex,
            state,
            detail: "Codex".to_string(),
            jump,
            timestamp_ms: now_ms(),
        }]
    }
}

fn query_latest_thread(db_path: &Path) -> Option<(String, PathBuf)> {
    let flags = OpenFlags::SQLITE_OPEN_READ_ONLY | OpenFlags::SQLITE_OPEN_URI;
    let conn = Connection::open_with_flags(file_uri_readonly(db_path), flags).ok()?;
    let _ = conn.busy_timeout(Duration::from_millis(50));
    let mut stmt = conn
        .prepare(
            "SELECT id, rollout_path FROM threads WHERE archived = 0 ORDER BY updated_at DESC LIMIT 1",
        )
        .ok()?;
    stmt.query_row([], |row| {
        let id: String = row.get(0)?;
        let path: String = row.get(1)?;
        Ok((id, PathBuf::from(path)))
    })
    .ok()
}

/// Reads only newly appended lines starting from `start_offset`.
pub fn read_rollout_incremental(path: &Path, start_offset: u64) -> (u64, Option<WorkState>) {
    let Ok(mut file) = File::open(path) else {
        return (start_offset, None);
    };
    if file.seek(SeekFrom::Start(start_offset)).is_err() {
        return (start_offset, None);
    }

    let mut reader = BufReader::new(file);
    let mut offset = start_offset;
    let mut latest: Option<WorkState> = None;
    let mut line = String::new();
    let mut skip_partial = start_offset > 0;

    loop {
        line.clear();
        match reader.read_line(&mut line) {
            Ok(0) => break,
            Ok(n) => {
                offset += n as u64;
                if skip_partial {
                    skip_partial = false;
                    // Only discard if we jumped mid-file (not on exact previous newline boundary).
                    if !line.trim_start().starts_with('{') {
                        continue;
                    }
                }
                if let Some(parsed) = parse_codex_event_line(&line) {
                    latest = Some(parsed);
                }
            }
            Err(_) => break,
        }
    }

    (offset, latest)
}

pub fn parse_codex_event_line(line: &str) -> Option<WorkState> {
    let obj: Value = serde_json::from_str(line.trim()).ok()?;
    let top_type = obj.get("type")?.as_str()?;
    let payload = obj.get("payload");
    let p_type = payload.and_then(|p| p.get("type")).and_then(|v| v.as_str());

    match (top_type, p_type) {
        ("event_msg", Some("task_complete")) => Some(WorkState::Done {
            reply_key: obj
                .get("timestamp")
                .and_then(|t| t.as_str())
                .map(|s| format!("codex:{s}")),
            unread: None,
        }),
        ("event_msg", Some("turn_aborted" | "error")) => Some(WorkState::Failed),
        ("event_msg", Some("context_compacted" | "compact")) => Some(WorkState::Working {
            activity: ActivityKind::Compacting,
        }),
        ("response_item", Some("reasoning")) => Some(WorkState::Working {
            activity: ActivityKind::Thinking,
        }),
        ("response_item", Some("message")) => {
            let role = payload
                .and_then(|p| p.get("role"))
                .and_then(|v| v.as_str());
            if role == Some("assistant") {
                Some(WorkState::Working {
                    activity: ActivityKind::Writing,
                })
            } else {
                None
            }
        }
        ("response_item", Some("custom_tool_call" | "function_call")) => {
            let name = payload
                .and_then(|p| p.get("name"))
                .and_then(|v| v.as_str())
                .unwrap_or("");
            match map_tool_name(name) {
                Some(ToolHint::Waiting) => Some(WorkState::Waiting),
                Some(ToolHint::Activity(activity)) => Some(WorkState::Working { activity }),
                None => Some(WorkState::Working {
                    activity: ActivityKind::Thinking,
                }),
            }
        }
        _ => None,
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::io::Write;

    #[test]
    fn incremental_jsonl_tail_only_reads_new_bytes() {
        let mut f = tempfile::NamedTempFile::new().unwrap();
        writeln!(f, r#"{{"type":"response_item","payload":{{"type":"reasoning"}}}}"#).unwrap();
        f.flush().unwrap();

        let (off1, st1) = read_rollout_incremental(f.path(), 0);
        assert!(off1 > 0);
        assert_eq!(
            st1,
            Some(WorkState::Working {
                activity: ActivityKind::Thinking
            })
        );

        // No new bytes -> None
        let (off2, st2) = read_rollout_incremental(f.path(), off1);
        assert_eq!(off2, off1);
        assert_eq!(st2, None);

        // Append task_complete -> picks up Done from off1
        writeln!(
            f,
            r#"{{"type":"event_msg","timestamp":"t-99","payload":{{"type":"task_complete"}}}}"#
        )
        .unwrap();
        f.flush().unwrap();
        let (off3, st3) = read_rollout_incremental(f.path(), off2);
        assert!(off3 > off2);
        assert_eq!(
            st3,
            Some(WorkState::Done {
                reply_key: Some("codex:t-99".to_string()),
                unread: None,
            })
        );
    }
}
