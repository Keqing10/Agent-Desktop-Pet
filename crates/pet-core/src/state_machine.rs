use crate::model::{
    ActivityKind, AgentSource, JumpTarget, Pose, RoleId, StatusUpdate, WorkState,
};
use std::collections::HashMap;

/// Hook-pushed `Working` states expire after 90s without heartbeat/update
/// so a crashed host cannot leave the pet stuck working forever.
pub const HOOK_WORKING_STALE_MS: u64 = 90_000;
/// A task observed running for at least 90s promotes completion from Happy to Proud.
pub const LONG_TASK_MS: u64 = 90_000;

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Presentation {
    pub pose: Pose,
    pub status_text: String,
    pub detail: String,
    pub unread: bool,
    pub is_working: bool,
    pub work_elapsed_ms: Option<u64>,
    pub active_source: Option<AgentSource>,
    pub jump_target: Option<JumpTarget>,
}

#[derive(Debug, Clone)]
struct SourceEntry {
    update: StatusUpdate,
    work_started_at: Option<u64>,
    long_task: bool,
    acknowledged_key: Option<String>,
    locally_unread: bool,
    manual_ack_until_new_turn: bool,
}

#[derive(Debug, Clone)]
pub struct RoleStateTracker {
    pub role: RoleId,
    entries: HashMap<AgentSource, SourceEntry>,
}

impl RoleStateTracker {
    pub fn new(role: RoleId) -> Self {
        Self {
            role,
            entries: HashMap::new(),
        }
    }

    pub fn apply_update(&mut self, update: StatusUpdate) {
        if update.role != self.role {
            return;
        }
        let source = update.source;
        let ts = update.timestamp_ms;

        let entry = self.entries.entry(source).or_insert_with(|| SourceEntry {
            update: update.clone(),
            work_started_at: None,
            long_task: false,
            acknowledged_key: None,
            locally_unread: false,
            manual_ack_until_new_turn: false,
        });

        let prev_working = matches!(entry.update.state, WorkState::Working { .. });
        let prev_done_key = match &entry.update.state {
            WorkState::Done { reply_key, .. } => reply_key.clone(),
            _ => None,
        };

        match &update.state {
            WorkState::Working { .. } => {
                if entry.work_started_at.is_none() {
                    entry.work_started_at = Some(ts);
                }
                entry.long_task = false;
                entry.locally_unread = false;
                entry.manual_ack_until_new_turn = false;
            }
            WorkState::Done { reply_key, unread } => {
                if prev_working || !matches!(entry.update.state, WorkState::Done { .. }) {
                    entry.long_task = entry
                        .work_started_at
                        .map(|start| ts.saturating_sub(start) >= LONG_TASK_MS)
                        .unwrap_or(false);
                    entry.work_started_at = None;
                }
                let is_new_turn = match (&prev_done_key, reply_key) {
                    (Some(a), Some(b)) => a != b,
                    (None, Some(_)) => true,
                    _ => prev_working,
                };
                if is_new_turn {
                    entry.manual_ack_until_new_turn = false;
                }
                // Explicit external read mark overrides local unread if provided.
                match unread {
                    Some(true) => {
                        if !entry.manual_ack_until_new_turn
                            && (reply_key.is_none() || *reply_key != entry.acknowledged_key)
                        {
                            entry.locally_unread = true;
                        }
                    }
                    Some(false) => {
                        entry.locally_unread = false;
                        if reply_key.is_some() {
                            entry.acknowledged_key = reply_key.clone();
                        }
                    }
                    None => {
                        if prev_working || is_new_turn {
                            if !entry.manual_ack_until_new_turn
                                && (reply_key.is_none() || *reply_key != entry.acknowledged_key)
                            {
                                entry.locally_unread = true;
                            }
                        }
                    }
                }
            }
            WorkState::Update => {
                entry.work_started_at = None;
                entry.locally_unread = true;
            }
            WorkState::Failed | WorkState::Waiting => {
                entry.work_started_at = None;
            }
            WorkState::Idle => {
                entry.work_started_at = None;
                entry.locally_unread = false;
            }
        }

        entry.update = update;
    }

    pub fn acknowledge_unread(&mut self) {
        for entry in self.entries.values_mut() {
            if let WorkState::Done { reply_key, .. } = &entry.update.state {
                entry.acknowledged_key = reply_key.clone();
            }
            entry.locally_unread = false;
            entry.manual_ack_until_new_turn = true;
        }
    }

    pub fn has_unread(&self) -> bool {
        self.entries.values().any(|e| e.locally_unread)
    }

    pub fn preferred_jump_target(&self, now_ms: u64) -> Option<JumpTarget> {
        self.present(now_ms).jump_target
    }

    fn effective_priority(source: AgentSource, entry: &SourceEntry, now_ms: u64) -> (u8, u64) {
        let is_hook_push = !matches!(source, AgentSource::Orca);
        let stale = is_hook_push
            && matches!(entry.update.state, WorkState::Working { .. })
            && now_ms.saturating_sub(entry.update.timestamp_ms) > HOOK_WORKING_STALE_MS;

        let rank = if stale {
            0
        } else {
            match &entry.update.state {
                WorkState::Failed => 5,
                WorkState::Waiting => 4,
                WorkState::Working { .. } => 3,
                WorkState::Done { .. } if entry.locally_unread => 2,
                WorkState::Update if entry.locally_unread => 2,
                WorkState::Done { .. } | WorkState::Update => 1,
                WorkState::Idle => 0,
            }
        };
        (rank, entry.update.timestamp_ms)
    }

    pub fn present(&self, now_ms: u64) -> Presentation {
        let best = self
            .entries
            .iter()
            .max_by_key(|(src, entry)| Self::effective_priority(**src, entry, now_ms));

        let Some((&source, entry)) = best else {
            return Presentation {
                pose: Pose::Idle,
                status_text: Pose::Idle.label_zh().to_string(),
                detail: "尚未检测到活动会话".to_string(),
                unread: false,
                is_working: false,
                work_elapsed_ms: None,
                active_source: None,
                jump_target: Some(JumpTarget::NativeApp(self.role.primary_native_app())),
            };
        };

        let (rank, _) = Self::effective_priority(source, entry, now_ms);
        let unread_any = self.has_unread();
        let jump = entry
            .update
            .jump
            .clone()
            .or_else(|| Some(JumpTarget::NativeApp(source.app_kind())));

        if rank == 0 {
            return Presentation {
                pose: Pose::Idle,
                status_text: Pose::Idle.label_zh().to_string(),
                detail: entry.update.detail.clone(),
                unread: unread_any,
                is_working: false,
                work_elapsed_ms: None,
                active_source: Some(source),
                jump_target: jump,
            };
        }

        let work_elapsed_ms = match &entry.update.state {
            WorkState::Working { .. } => entry.work_started_at.map(|s| now_ms.saturating_sub(s)),
            _ => None,
        };
        let is_working = matches!(entry.update.state, WorkState::Working { .. });

        let pose = match &entry.update.state {
            WorkState::Failed => Pose::Oops,
            WorkState::Waiting => Pose::Asking,
            WorkState::Working { activity } => {
                if *activity == ActivityKind::Thinking {
                    let elapsed = work_elapsed_ms.unwrap_or(0);
                    if elapsed >= 75_000 {
                        if (elapsed / 4_000) % 2 == 0 {
                            Pose::SwampedLeft
                        } else {
                            Pose::SwampedRight
                        }
                    } else if elapsed >= 25_000 {
                        if (elapsed / 5_000) % 2 == 0 {
                            Pose::BusyLeft
                        } else {
                            Pose::BusyRight
                        }
                    } else if elapsed >= 10_000 && self.role == RoleId::DeepSeek {
                        Pose::DeepThink
                    } else if elapsed >= 10_000
                        && self.role == RoleId::Claude
                        && (elapsed / 10_000) % 2 == 1
                    {
                        Pose::ThinkingAlt
                    } else {
                        Pose::Thinking
                    }
                } else {
                    activity.pose()
                }
            }
            WorkState::Done { .. } if entry.locally_unread => {
                if entry.long_task {
                    Pose::Proud
                } else {
                    Pose::Happy
                }
            }
            WorkState::Update if entry.locally_unread => Pose::Update,
            WorkState::Done { .. } | WorkState::Update | WorkState::Idle => Pose::Idle,
        };

        let status_text = format!("{} ({})", pose.label_zh(), source.display_name());
        Presentation {
            pose,
            status_text,
            detail: entry.update.detail.clone(),
            unread: unread_any,
            is_working,
            work_elapsed_ms,
            active_source: Some(source),
            jump_target: jump,
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::model::ActivityKind;

    fn upd(source: AgentSource, state: WorkState, ts: u64) -> StatusUpdate {
        StatusUpdate {
            role: RoleId::Gemini,
            source,
            state,
            detail: "test".to_string(),
            jump: None,
            timestamp_ms: ts,
        }
    }

    #[test]
    fn priority_failed_and_waiting_beat_working() {
        let mut tracker = RoleStateTracker::new(RoleId::Gemini);
        tracker.apply_update(upd(
            AgentSource::Antigravity,
            WorkState::Working {
                activity: ActivityKind::Writing,
            },
            1000,
        ));
        tracker.apply_update(upd(AgentSource::Orca, WorkState::Waiting, 900));
        let p = tracker.present(1500);
        assert_eq!(p.pose, Pose::Asking);
        assert_eq!(p.active_source, Some(AgentSource::Orca));

        tracker.apply_update(upd(AgentSource::Antigravity, WorkState::Failed, 1600));
        assert_eq!(tracker.present(1700).pose, Pose::Oops);
    }

    #[test]
    fn long_task_promotes_done_to_proud_and_ack_clears_badge() {
        let mut tracker = RoleStateTracker::new(RoleId::Gemini);
        tracker.apply_update(upd(
            AgentSource::Antigravity,
            WorkState::Working {
                activity: ActivityKind::Thinking,
            },
            1_000,
        ));
        tracker.apply_update(upd(
            AgentSource::Antigravity,
            WorkState::Done {
                reply_key: Some("turn-1".to_string()),
                unread: None,
            },
            92_000, // 91s elapsed
        ));
        let p = tracker.present(92_500);
        assert_eq!(p.pose, Pose::Proud);
        assert!(p.unread);

        tracker.acknowledge_unread();
        let p2 = tracker.present(93_000);
        assert_eq!(p2.pose, Pose::Idle);
        assert!(!p2.unread);
    }

    #[test]
    fn stale_hook_working_expires_to_idle() {
        let mut tracker = RoleStateTracker::new(RoleId::Gemini);
        tracker.apply_update(upd(
            AgentSource::Antigravity,
            WorkState::Working {
                activity: ActivityKind::Reading,
            },
            1_000,
        ));
        assert_eq!(tracker.present(50_000).pose, Pose::Reading);
        assert!(tracker.present(50_000).is_working);
        assert_eq!(tracker.present(92_000).pose, Pose::Idle);
        assert!(!tracker.present(92_000).is_working);
    }

    #[test]
    fn thinking_escalates_to_busy_and_swamped_and_deepseek_deepthink() {
        let mut tracker = RoleStateTracker::new(RoleId::DeepSeek);
        tracker.apply_update(StatusUpdate {
            role: RoleId::DeepSeek,
            source: AgentSource::Dsh,
            state: WorkState::Working {
                activity: ActivityKind::Thinking,
            },
            detail: "think".into(),
            jump: None,
            timestamp_ms: 1_000,
        });
        assert_eq!(tracker.present(2_000).pose, Pose::Thinking);
        assert_eq!(tracker.present(12_000).pose, Pose::DeepThink);
        let p_busy = tracker.present(28_000);
        assert!(matches!(p_busy.pose, Pose::BusyLeft | Pose::BusyRight));
        let p_swamped = tracker.present(78_000);
        assert!(matches!(
            p_swamped.pose,
            Pose::SwampedLeft | Pose::SwampedRight
        ));
    }
}
