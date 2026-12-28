use crate::config::AppConfig;
use crate::model::{now_ms, ActivityKind, AgentSource, JumpTarget, RoleId, StatusUpdate, WorkState};
use pet_platform::{AppKind, PlatformServices};
use std::fs;
use std::time::SystemTime;

const ACTIVE_WINDOW_MS: u64 = 6_000;

/// Lightweight fallback adapter for DeepSeek Harness (DSH).
/// Primary integration uses `dsh-hooks` pushing structured events to `/event`.
/// When no recent hook event arrived, inspects only top-level session folder mtimes
/// without decompressing `.zstd` session logs.
#[derive(Default)]
pub struct DshAdapter {
    last_seen_mtime: Option<SystemTime>,
    was_working: bool,
    last_hook_ms: u64,
}

impl DshAdapter {
    pub fn mark_hook_event(&mut self, ts_ms: u64) {
        self.last_hook_ms = ts_ms;
    }

    pub fn poll(
        &mut self,
        services: &dyn PlatformServices,
        config: &AppConfig,
    ) -> Vec<StatusUpdate> {
        if !config.enable_dsh {
            return Vec::new();
        }
        let now = now_ms();
        // Prefer structured hook events whenever active recently.
        if now.saturating_sub(self.last_hook_ms) < 10_000 {
            return Vec::new();
        }
        let Some(dsh_home) = services.paths().dsh_home else {
            return Vec::new();
        };
        let running = services
            .detect_app(AppKind::Dsh)
            .map(|a| a.running)
            .unwrap_or(false);
        if !running {
            return Vec::new();
        }

        let sessions_dir = dsh_home.join("sessions");
        let Ok(workspaces) = fs::read_dir(&sessions_dir) else {
            return Vec::new();
        };

        let mut newest: Option<SystemTime> = None;
        for ws in workspaces.flatten() {
            if let Ok(meta) = ws.metadata() {
                if let Ok(mtime) = meta.modified() {
                    if newest.map(|n| mtime > n).unwrap_or(true) {
                        newest = Some(mtime);
                    }
                }
            }
            if let Ok(children) = fs::read_dir(ws.path()) {
                for child in children.flatten().take(16) {
                    if let Ok(meta) = child.metadata() {
                        if let Ok(mtime) = meta.modified() {
                            if newest.map(|n| mtime > n).unwrap_or(true) {
                                newest = Some(mtime);
                            }
                        }
                    }
                }
            }
        }

        let Some(latest) = newest else {
            return Vec::new();
        };
        let age_ms = SystemTime::now()
            .duration_since(latest)
            .map(|d| d.as_millis() as u64)
            .unwrap_or(u64::MAX);

        if age_ms <= ACTIVE_WINDOW_MS && self.last_seen_mtime != Some(latest) {
            self.last_seen_mtime = Some(latest);
            self.was_working = true;
            return vec![StatusUpdate {
                role: RoleId::DeepSeek,
                source: AgentSource::Dsh,
                state: WorkState::Working {
                    activity: ActivityKind::Thinking,
                },
                detail: "DeepSeek Harness (活动中)".to_string(),
                jump: Some(JumpTarget::NativeApp(AppKind::Dsh)),
                timestamp_ms: now,
            }];
        }

        if self.was_working && age_ms > ACTIVE_WINDOW_MS {
            self.was_working = false;
            return vec![StatusUpdate {
                role: RoleId::DeepSeek,
                source: AgentSource::Dsh,
                state: WorkState::Done {
                    reply_key: Some(format!("dsh:{}", now / 1000)),
                    unread: None,
                },
                detail: "DeepSeek Harness".to_string(),
                jump: Some(JumpTarget::NativeApp(AppKind::Dsh)),
                timestamp_ms: now,
            }];
        }

        Vec::new()
    }
}
