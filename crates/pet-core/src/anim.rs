use crate::model::{Pose, RoleId};
use std::f32::consts::PI;

/// Smooth elastic hop + soft settle on single click (340ms).
#[derive(Debug, Clone, Default)]
pub struct ClickBounce {
    started_at_ms: Option<u64>,
}

impl ClickBounce {
    pub const DURATION_MS: u64 = 340;

    pub fn trigger(&mut self, now_ms: u64) {
        self.started_at_ms = Some(now_ms);
    }

    pub fn is_active(&self, now_ms: u64) -> bool {
        self.started_at_ms
            .map(|start| now_ms.saturating_sub(start) < Self::DURATION_MS)
            .unwrap_or(false)
    }

    /// Returns vertical pixel offset (negative moves upward).
    pub fn y_offset(&mut self, now_ms: u64) -> i32 {
        let Some(start) = self.started_at_ms else {
            return 0;
        };
        let elapsed = now_ms.saturating_sub(start);
        if elapsed >= Self::DURATION_MS {
            self.started_at_ms = None;
            return 0;
        }
        let t = elapsed as f32 / Self::DURATION_MS as f32;
        let offset = if t < 0.72 {
            let p = t / 0.72;
            -(p * PI).sin().powf(0.85) * 15.0
        } else {
            let p = (t - 0.72) / 0.28;
            -(p * PI).sin() * 4.0
        };
        offset.round() as i32
    }
}

/// Smooth lift when mouse hovers over the pet.
#[derive(Debug, Clone, Default)]
pub struct HoverLift {
    target_hovered: bool,
    current: f32,
    last_ms: u64,
}

impl HoverLift {
    pub const MAX_LIFT_PX: f32 = 8.0;

    pub fn set_hovered(&mut self, hovered: bool, now_ms: u64) {
        if self.last_ms == 0 {
            self.last_ms = now_ms;
        }
        self.target_hovered = hovered;
    }

    pub fn is_animating(&self) -> bool {
        let target = if self.target_hovered {
            Self::MAX_LIFT_PX
        } else {
            0.0
        };
        (self.current - target).abs() > 0.15
    }

    /// Returns negative vertical pixel offset (upward lift).
    pub fn y_offset(&mut self, now_ms: u64) -> i32 {
        let dt = now_ms.saturating_sub(self.last_ms).min(100) as f32 / 1000.0;
        self.last_ms = now_ms;
        let target = if self.target_hovered {
            Self::MAX_LIFT_PX
        } else {
            0.0
        };
        let alpha = 1.0 - (-dt * 14.0).exp();
        self.current += (target - self.current) * alpha;
        if (self.current - target).abs() <= 0.15 {
            self.current = target;
        }
        -(self.current.round() as i32)
    }
}

/// Playful single-click interaction (poke/headpat) with character-specific lines
/// and a 3-click dizzy/shy easter egg.
#[derive(Debug, Clone)]
pub struct ClickInteraction {
    last_click_ms: u64,
    combo: u8,
    rng: u64,
}

impl ClickInteraction {
    const COMBO_WINDOW_MS: u64 = 1_500;
    const REACTION_DURATION_MS: u64 = 2_200;

    pub fn new(role_seed: u64, now_ms: u64) -> Self {
        Self {
            last_click_ms: 0,
            combo: 0,
            rng: (role_seed.wrapping_mul(0xD1B5_4A32_D192_ED03) ^ now_ms ^ 0x94D0_49BB_1331_11EB)
                | 1,
        }
    }

    fn next_rand(&mut self) -> u64 {
        let mut x = self.rng;
        x ^= x << 13;
        x ^= x >> 7;
        x ^= x << 17;
        self.rng = x;
        x
    }

    pub fn on_poke(&mut self, role: RoleId, now_ms: u64) -> (Pose, &'static str, u64) {
        if self.last_click_ms > 0 && now_ms.saturating_sub(self.last_click_ms) <= Self::COMBO_WINDOW_MS
        {
            self.combo = self.combo.saturating_add(1);
        } else {
            self.combo = 1;
        }
        self.last_click_ms = now_ms;

        if self.combo >= 3 {
            self.combo = 0;
            let dizzy = match role {
                RoleId::Gpt => "哇——龙角都被你戳晕啦！",
                RoleId::Gemini => "呜喵！别连着戳猫耳嘛～",
                RoleId::DeepSeek => "咕噜咕噜……鱼头转晕了啦！",
                RoleId::Claude => "失、失礼了！请不要连续轻碰本小姐！",
            };
            return (Pose::Oops, dizzy, Self::REACTION_DURATION_MS);
        }

        let options: &[(Pose, &str)] = match role {
            RoleId::Gpt => &[
                (Pose::Happy, "阿巴～龙尾巴摇一下！"),
                (Pose::Proud, "呼呼，随时准备起飞写代码！"),
                (Pose::Listening, "怎么啦？叫本龙有任务吗？"),
                (Pose::Asking, "需要我帮忙看看线程吗？"),
                (Pose::Happy, "摸摸龙角，灵感+1！"),
            ],
            RoleId::Gemini => &[
                (Pose::Happy, "喵～被摸到头啦！"),
                (Pose::Proud, "四芒星闪闪发光中～"),
                (Pose::Listening, "竖起猫耳！听你吩咐～"),
                (Pose::Asking, "喵？今天想查点什么？"),
                (Pose::Happy, "呼噜呼噜……心情变好了喵！"),
            ],
            RoleId::DeepSeek => &[
                (Pose::Happy, "大肥鱼摆摆尾巴～"),
                (Pose::Proud, "便宜大碗又努力，夸我夸我！"),
                (Pose::Listening, "主人叫我？游过来啦！"),
                (Pose::Asking, "要摸鱼还是先干活呀？"),
                (Pose::Happy, "噗噜～再摸一下也可以哦！"),
            ],
            RoleId::Claude => &[
                (Pose::Happy, "哼哼，茶点时间刚好～"),
                (Pose::Proud, "逻辑与文笔，本小姐都擅长。"),
                (Pose::Listening, "请讲，我在仔细听呢。"),
                (Pose::Asking, "需要我为您审阅一下吗？"),
                (Pose::Happy, "……咳，勉强允许你多点一下。"),
            ],
        };

        let idx = (self.next_rand() as usize) % options.len();
        let (pose, line) = options[idx];
        (pose, line, Self::REACTION_DURATION_MS)
    }
}

/// Output of one in-place idle-behavior frame tick.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct IdleFrame {
    pub pose_override: Option<Pose>,
    pub y_offset: i32,
    pub is_active_motion: bool,
}

#[derive(Debug, Clone, Copy)]
enum IdlePhase {
    Calm,
    Emote {
        pose: Pose,
        start_ms: u64,
        duration_ms: u64,
    },
}

/// Gives single-frame idle sprites gentle life in place: a clearly visible
/// breathing bob (-6..0 px, 2.6s period computed in `f64` from `origin_ms`)
/// and occasional brief micro-emotes (`Listening` / `Happy`).
#[derive(Debug, Clone)]
pub struct IdleBehavior {
    origin_ms: u64,
    rng: u64,
    breathe_phase: f64,
    phase: IdlePhase,
    next_emote_ms: u64,
}

impl IdleBehavior {
    pub fn new(role_seed: u64, now_ms: u64) -> Self {
        let mut s = Self {
            origin_ms: now_ms,
            rng: (role_seed.wrapping_mul(0x9E37_79B9_7F4A_7C15) ^ now_ms ^ 0x517C_C1B7_2722_0A95)
                | 1,
            breathe_phase: (role_seed as f64) * 1.57,
            phase: IdlePhase::Calm,
            next_emote_ms: 0,
        };
        s.next_emote_ms = now_ms + s.range_u64(8_000, 18_000);
        s
    }

    fn next_rand(&mut self) -> u64 {
        let mut x = self.rng;
        x ^= x << 13;
        x ^= x >> 7;
        x ^= x << 17;
        self.rng = x;
        x
    }

    fn range_u64(&mut self, min: u64, max: u64) -> u64 {
        if max <= min {
            return min;
        }
        min + (self.next_rand() % (max - min + 1))
    }

    pub fn is_active_motion(&self) -> bool {
        !matches!(self.phase, IdlePhase::Calm)
    }

    /// Cancels any active micro-emote immediately when the user or an agent interacts.
    pub fn interrupt(&mut self, now_ms: u64) {
        if !matches!(self.phase, IdlePhase::Calm) {
            self.phase = IdlePhase::Calm;
            self.next_emote_ms = now_ms + self.range_u64(10_000, 22_000);
        } else if self.next_emote_ms < now_ms + 3_000 {
            self.next_emote_ms = now_ms + self.range_u64(8_000, 16_000);
        }
    }

    pub fn tick(&mut self, now_ms: u64) -> IdleFrame {
        if matches!(self.phase, IdlePhase::Calm) && now_ms >= self.next_emote_ms {
            let pose = if self.next_rand() % 2 == 0 {
                Pose::Listening
            } else {
                Pose::Happy
            };
            let dur = self.range_u64(1_800, 2_600);
            self.phase = IdlePhase::Emote {
                pose,
                start_ms: now_ms,
                duration_ms: dur,
            };
        }

        match self.phase {
            IdlePhase::Calm => {
                // Compute elapsed time in f64 from origin_ms to avoid Unix-epoch f32 truncation.
                let elapsed_s = (now_ms.saturating_sub(self.origin_ms) as f64) / 1000.0;
                let wave =
                    (elapsed_s * (2.0 * std::f64::consts::PI / 2.6) + self.breathe_phase).sin();
                let bob = -((0.5 + 0.5 * wave) * 6.0).round() as i32;
                IdleFrame {
                    pose_override: None,
                    y_offset: bob,
                    is_active_motion: false,
                }
            }
            IdlePhase::Emote {
                pose,
                start_ms,
                duration_ms,
            } => {
                let elapsed = now_ms.saturating_sub(start_ms);
                if elapsed >= duration_ms {
                    self.phase = IdlePhase::Calm;
                    self.next_emote_ms = now_ms + self.range_u64(12_000, 24_000);
                    return IdleFrame {
                        pose_override: None,
                        y_offset: 0,
                        is_active_motion: false,
                    };
                }
                let hop = if elapsed < 300 {
                    let p = elapsed as f32 / 300.0;
                    -((p * PI).sin() * 6.0).round() as i32
                } else {
                    0
                };
                IdleFrame {
                    pose_override: Some(pose),
                    y_offset: hop,
                    is_active_motion: true,
                }
            }
        }
    }
}

/// Mirrors the macOS repo rule: when pet center crosses the midpoint of its monitor,
/// flip the character horizontally so it faces inward.
pub fn should_mirror(pet_center_x: i32, monitor_left: i32, monitor_width: i32) -> bool {
    if monitor_width <= 0 {
        return false;
    }
    pet_center_x < monitor_left + monitor_width / 2
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn mirror_matches_monitor_midpoint() {
        assert!(should_mirror(400, 0, 1920));
        assert!(!should_mirror(1500, 0, 1920));
        assert!(should_mirror(-1400, -1920, 1920));
        assert!(!should_mirror(-200, -1920, 1920));
    }

    #[test]
    fn click_bounce_returns_to_zero() {
        let mut b = ClickBounce::default();
        b.trigger(100);
        assert!(b.is_active(200));
        assert!(b.y_offset(220) < 0);
        assert_eq!(b.y_offset(500), 0);
        assert!(!b.is_active(500));
    }

    #[test]
    fn idle_behavior_breathes_smoothly_at_unix_epoch_timestamps() {
        // Real 2026 Unix epoch ms (would completely freeze under f32 cast!).
        let base = 1_798_444_800_000_u64;
        let mut idle = IdleBehavior::new(0, base);
        let mut min_y = 0;
        let mut max_y = -100;
        for step in 0..30 {
            let f = idle.tick(base + step * 100);
            assert_eq!(f.pose_override, None);
            assert!(!f.is_active_motion);
            assert!(f.y_offset <= 0 && f.y_offset >= -6);
            min_y = min_y.min(f.y_offset);
            max_y = max_y.max(f.y_offset);
        }
        assert!(
            max_y - min_y >= 5,
            "breathing amplitude must be clearly visible even with real Unix epoch ms (got {min_y}..{max_y})"
        );

        let active = idle.tick(base + 25_000);
        assert!(active.is_active_motion);
        assert!(active.pose_override.is_some());

        idle.interrupt(base + 25_100);
        let after = idle.tick(base + 25_100);
        assert!(!after.is_active_motion);
        assert_eq!(after.pose_override, None);
    }

    #[test]
    fn click_interaction_combo_triggers_oops() {
        let mut inter = ClickInteraction::new(1, 10_000);
        let (p1, msg1, dur1) = inter.on_poke(RoleId::Gemini, 10_000);
        assert_ne!(p1, Pose::Oops);
        assert!(!msg1.is_empty());
        assert!(dur1 >= 1500);

        let (p2, _, _) = inter.on_poke(RoleId::Gemini, 10_500);
        assert_ne!(p2, Pose::Oops);

        let (p3, msg3, _) = inter.on_poke(RoleId::Gemini, 11_000);
        assert_eq!(p3, Pose::Oops);
        assert!(msg3.contains("猫耳"));
    }
}
