use crate::model::{
    ActivityKind, AgentSource, JumpTarget, Pose, RoleId, StatusUpdate, WorkState,
};
use std::collections::{HashMap, VecDeque};

/// Hook-pushed `Working` states expire after 10 minutes without heartbeat/update
/// so long single-step reasoning/commands never prematurely drop to Idle.
pub const HOOK_WORKING_STALE_MS: u64 = 600_000;
/// A task observed running for at least 90s promotes completion from Happy to Proud.
pub const LONG_TASK_MS: u64 = 90_000;
/// Minimum time every displayed state holds before transitioning to the next state.
pub const MIN_STATE_HOLD_MS: u64 = 1_500;
const MAX_PENDING_STATES: usize = 3;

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

fn state_key(p: &Presentation) -> (Pose, bool) {
    (p.pose, p.is_working)
}

fn is_plain_thinking(p: &Presentation) -> bool {
    p.is_working && p.pose == Pose::Thinking
}

#[derive(Debug, Clone)]
pub struct RoleStateTracker {
    pub role: RoleId,
    entries: HashMap<AgentSource, SourceEntry>,
    displayed: Option<(Presentation, u64)>,
    pending_queue: VecDeque<Presentation>,
}

impl RoleStateTracker {
    pub fn new(role: RoleId) -> Self {
        Self {
            role,
            entries: HashMap::new(),
            displayed: None,
            pending_queue: VecDeque::new(),
        }
    }

    pub fn apply_update(&mut self, update: StatusUpdate) {
        if update.role != self.role {
            return;
        }
        let source = update.source;
        let ts = update.timestamp_ms;
        let existed = self.entries.contains_key(&source);

        let entry = self.entries.entry(source).or_insert_with(|| SourceEntry {
            update: update.clone(),
            work_started_at: None,
            long_task: false,
            acknowledged_key: None,
            locally_unread: false,
            manual_ack_until_new_turn: false,
        });

        let prev_was_active = existed
            && matches!(
                entry.update.state,
                WorkState::Working { .. } | WorkState::Waiting
            );
        let prev_working = existed && matches!(entry.update.state, WorkState::Working { .. });
        let prev_done_key = if existed {
            match &entry.update.state {
                WorkState::Done { reply_key, .. } => reply_key.clone(),
                _ => None,
            }
        } else {
            None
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
                if prev_working || !existed || !matches!(entry.update.state, WorkState::Done { .. }) {
                    entry.long_task = entry
                        .work_started_at
                        .map(|start| ts.saturating_sub(start) >= LONG_TASK_MS)
                        .unwrap_or(false);
                    entry.work_started_at = None;
                }
                let is_new_reply =
                    prev_done_key.is_some() && reply_key.is_some() && prev_done_key != *reply_key;
                if prev_was_active || is_new_reply {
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
                        // Only mark unread on real active->done or distinct new reply transitions.
                        if (prev_was_active || is_new_reply)
                            && !entry.manual_ack_until_new_turn
                            && (reply_key.is_none() || *reply_key != entry.acknowledged_key)
                        {
                            entry.locally_unread = true;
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

        // Track displayed state with 1.5s minimum hold & bounded transition queue.
        let raw = self.raw_present(ts);
        match self.displayed.as_ref() {
            None => {
                self.displayed = Some((raw, ts));
            }
            Some((cur, entered_at)) => {
                let held_long_enough = ts.saturating_sub(*entered_at) >= MIN_STATE_HOLD_MS;
                let key_changed = state_key(&raw) != state_key(cur);
                if held_long_enough && self.pending_queue.is_empty() {
                    if key_changed || raw.unread != cur.unread {
                        self.displayed = Some((raw, ts));
                    }
                } else if key_changed {
                    self.enqueue_pending(raw);
                }
            }
        }
    }

    fn enqueue_pending(&mut self, next: Presentation) {
        if self
            .pending_queue
            .back()
            .map(|b| state_key(b) == state_key(&next))
            .unwrap_or(false)
        {
            return;
        }
        if self.pending_queue.len() >= MAX_PENDING_STATES {
            // Preserve non-Thinking tool highlights over plain Thinking heartbeats.
            if let Some(pos) = self.pending_queue.iter().position(is_plain_thinking) {
                if !is_plain_thinking(&next) || pos + 1 < self.pending_queue.len() {
                    self.pending_queue.remove(pos);
                } else {
                    return;
                }
            } else {
                self.pending_queue.pop_front();
            }
        }
        self.pending_queue.push_back(next);
    }

    pub fn acknowledge_unread(&mut self) {
        for entry in self.entries.values_mut() {
            if let WorkState::Done { reply_key, .. } = &entry.update.state {
                entry.acknowledged_key = reply_key.clone();
            }
            entry.locally_unread = false;
            entry.manual_ack_until_new_turn = true;
        }
        for item in &mut self.pending_queue {
            item.unread = false;
        }
        let clear_display = self
            .displayed
            .as_ref()
            .map(|(cur, _)| matches!(cur.pose, Pose::Happy | Pose::Proud | Pose::Update))
            .unwrap_or(false);
        if clear_display {
            self.displayed = None;
            self.pending_queue
                .retain(|p| !matches!(p.pose, Pose::Happy | Pose::Proud | Pose::Update));
        } else if let Some((cur, _)) = &mut self.displayed {
            cur.unread = false;
        }
    }

    pub fn has_unread(&self) -> bool {
        self.entries.values().any(|e| e.locally_unread)
    }

    pub fn preferred_jump_target(&self, now_ms: u64) -> Option<JumpTarget> {
        self.raw_present(now_ms).jump_target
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

    /// Advances the 1.5s minimum-hold state display queue and returns the presentation to draw.
    pub fn sync_display(&mut self, now_ms: u64) -> Presentation {
        let raw = self.raw_present(now_ms);
        let has_unread = self.has_unread();
        if self.displayed.is_none() {
            self.displayed = Some((raw.clone(), now_ms));
            return raw;
        }
        let cur_key = self.displayed.as_ref().map(|(c, _)| state_key(c)).unwrap();
        let entered_at = self.displayed.as_ref().map(|(_, t)| *t).unwrap();

        if let Some((cur, _)) = &mut self.displayed {
            cur.jump_target = raw.jump_target.clone();
            cur.work_elapsed_ms = raw.work_elapsed_ms;
            if !has_unread {
                cur.unread = false;
            }
        }

        // Immediate clear when unread was acknowledged while showing completion/update.
        if !has_unread
            && matches!(cur_key.0, Pose::Happy | Pose::Proud | Pose::Update)
            && raw.pose == Pose::Idle
        {
            self.displayed = Some((raw.clone(), now_ms));
            return raw;
        }

        if now_ms.saturating_sub(entered_at) >= MIN_STATE_HOLD_MS {
            let mut next_opt = None;
            while let Some(candidate) = self.pending_queue.pop_front() {
                if state_key(&candidate) != cur_key {
                    next_opt = Some(candidate);
                    break;
                }
            }
            if let Some(mut next) = next_opt {
                next.unread = has_unread;
                next.jump_target = raw.jump_target.clone();
                self.displayed = Some((next.clone(), now_ms));
                return next;
            }
            let cur_unread = self.displayed.as_ref().map(|(c, _)| c.unread).unwrap();
            if state_key(&raw) != cur_key || raw.unread != cur_unread {
                self.displayed = Some((raw.clone(), now_ms));
                return raw;
            }
        }

        self.displayed.as_ref().map(|(c, _)| c.clone()).unwrap()
    }

    /// Read-only view honoring the active 1.5s hold without mutating queue state.
    pub fn present(&self, now_ms: u64) -> Presentation {
        if let Some((cur, entered_at)) = &self.displayed {
            if now_ms.saturating_sub(*entered_at) < MIN_STATE_HOLD_MS {
                return cur.clone();
            }
            if let Some(next) = self.pending_queue.front() {
                return next.clone();
            }
        }
        self.raw_present(now_ms)
    }

    /// Evaluates the immediate underlying state without the 1.5s display hold.
    pub fn raw_present(&self, now_ms: u64) -> Presentation {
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
        let p = tracker.raw_present(1500);
        assert_eq!(p.pose, Pose::Asking);
        assert_eq!(p.active_source, Some(AgentSource::Orca));

        tracker.apply_update(upd(AgentSource::Antigravity, WorkState::Failed, 1600));
        assert_eq!(tracker.raw_present(1700).pose, Pose::Oops);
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
        let p = tracker.sync_display(92_500);
        assert_eq!(p.pose, Pose::Proud);
        assert!(p.unread);

        tracker.acknowledge_unread();
        let p2 = tracker.sync_display(93_000);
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
        assert_eq!(tracker.sync_display(500_000).pose, Pose::Reading);
        assert!(tracker.sync_display(500_000).is_working);
        assert_eq!(tracker.sync_display(605_000).pose, Pose::Idle);
        assert!(!tracker.sync_display(605_000).is_working);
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
        assert_eq!(tracker.sync_display(2_000).pose, Pose::Thinking);
        assert_eq!(tracker.sync_display(12_000).pose, Pose::DeepThink);
        let p_busy = tracker.sync_display(28_000);
        assert!(matches!(p_busy.pose, Pose::BusyLeft | Pose::BusyRight));
        let p_swamped = tracker.sync_display(78_000);
        assert!(matches!(
            p_swamped.pose,
            Pose::SwampedLeft | Pose::SwampedRight
        ));
    }

    #[test]
    fn min_state_hold_1500ms_preserves_rapid_tool_transitions() {
        let mut tracker = RoleStateTracker::new(RoleId::Gemini);
        tracker.apply_update(upd(
            AgentSource::Antigravity,
            WorkState::Working {
                activity: ActivityKind::Reading,
            },
            1_000,
        ));
        tracker.apply_update(upd(
            AgentSource::Antigravity,
            WorkState::Working {
                activity: ActivityKind::Writing,
            },
            1_100,
        ));
        tracker.apply_update(upd(
            AgentSource::Antigravity,
            WorkState::Working {
                activity: ActivityKind::Thinking,
            },
            1_150,
        ));
        assert_eq!(tracker.sync_display(1_500).pose, Pose::Reading);
        assert_eq!(tracker.sync_display(2_499).pose, Pose::Reading);
        assert_eq!(tracker.sync_display(2_500).pose, Pose::Writing);
        assert_eq!(tracker.sync_display(3_999).pose, Pose::Writing);
        assert_eq!(tracker.sync_display(4_000).pose, Pose::Thinking);
    }

    #[test]
    fn no_spurious_unread_on_first_historic_done_or_idle_done() {
        let mut tracker = RoleStateTracker::new(RoleId::Gpt);
        tracker.apply_update(StatusUpdate {
            role: RoleId::Gpt,
            source: AgentSource::Codex,
            state: WorkState::Done {
                reply_key: Some("historic-1".into()),
                unread: None,
            },
            detail: "historic".into(),
            jump: None,
            timestamp_ms: 1_000,
        });
        assert!(!tracker.has_unread());
        assert_eq!(tracker.raw_present(1_100).pose, Pose::Idle);

        let mut tracker2 = RoleStateTracker::new(RoleId::Gemini);
        tracker2.apply_update(upd(AgentSource::Antigravity, WorkState::Idle, 1_000));
        tracker2.apply_update(upd(
            AgentSource::Antigravity,
            WorkState::Done {
                reply_key: Some("orphan-stop".into()),
                unread: None,
            },
            3_000,
        ));
        assert!(!tracker2.has_unread());
        assert_eq!(tracker2.raw_present(3_100).pose, Pose::Idle);
    }
}
