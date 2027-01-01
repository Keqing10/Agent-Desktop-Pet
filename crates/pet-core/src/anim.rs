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

/// Subtle gentle cadence bob during working states so the pet never looks frozen.
/// Computed in `f64` from `origin_ms` to avoid Unix-epoch `f32` precision loss.
pub fn working_y_offset(pose: Pose, now_ms: u64, origin_ms: u64) -> i32 {
    let (period_s, amp_px) = match pose {
        Pose::Writing | Pose::Running | Pose::SwampedLeft | Pose::SwampedRight => (1.1_f64, 3.0_f64),
        Pose::BusyLeft | Pose::BusyRight | Pose::Delegating | Pose::Drawing | Pose::Compact => {
            (1.5_f64, 3.0_f64)
        }
        Pose::Thinking | Pose::DeepThink | Pose::ThinkingAlt | Pose::Reading | Pose::Searching => {
            (2.0_f64, 2.0_f64)
        }
        _ => return 0,
    };
    let elapsed_s = now_ms.saturating_sub(origin_ms) as f64 / 1000.0;
    let wave = (elapsed_s * (2.0 * std::f64::consts::PI / period_s)).sin();
    -((0.5 + 0.5 * wave) * amp_px).round() as i32
}

/// Calendar date + local hour used for greetings and festival poses (no external crate).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct LocalCalendarDate {
    pub year: u16,
    pub month: u8,
    pub day: u8,
    pub hour: u8,
}

fn day_of_year_md(month: u8, day: u8, leap: bool) -> u16 {
    let days = [0u16, 31, if leap { 29 } else { 28 }, 31, 30, 31, 30, 31, 31, 30, 31, 30, 31];
    let mut sum = 0u16;
    for m in 1..month.min(13) {
        sum += days[m as usize];
    }
    sum + day as u16
}

/// Returns a festival pose + greeting if `date` matches a solar or lunar festival (2025..=2032).
pub fn festival_for_date(date: LocalCalendarDate) -> Option<(Pose, &'static str)> {
    match (date.month, date.day) {
        (1, 1) => return Some((Pose::FestNewYear, "元旦快乐！新的一年继续一起加油～")),
        (10, 1..=7) => return Some((Pose::FestNational, "国庆快乐！祝你假期玩得开心～")),
        (10, 31) => return Some((Pose::FestHalloween, "不给糖就捣蛋～万圣节快乐！")),
        (12, 24..=25) => return Some((Pose::FestChristmas, "圣诞快乐！送你一颗发光小星星～")),
        _ => {}
    }

    struct LunarYear {
        year: u16,
        eve: (u8, u8),
        spring: (u8, u8),
        lantern: (u8, u8),
        dragon: (u8, u8),
        mid: (u8, u8),
    }

    const LUNAR_TABLE: [LunarYear; 8] = [
        LunarYear { year: 2025, eve: (1, 28), spring: (1, 29), lantern: (2, 12), dragon: (5, 31), mid: (10, 6) },
        LunarYear { year: 2026, eve: (2, 16), spring: (2, 17), lantern: (3, 3), dragon: (6, 19), mid: (9, 25) },
        LunarYear { year: 2027, eve: (2, 5), spring: (2, 6), lantern: (2, 20), dragon: (6, 9), mid: (9, 15) },
        LunarYear { year: 2028, eve: (1, 25), spring: (1, 26), lantern: (2, 9), dragon: (5, 28), mid: (10, 3) },
        LunarYear { year: 2029, eve: (2, 12), spring: (2, 13), lantern: (2, 27), dragon: (6, 16), mid: (9, 22) },
        LunarYear { year: 2030, eve: (2, 2), spring: (2, 3), lantern: (2, 17), dragon: (6, 5), mid: (9, 12) },
        LunarYear { year: 2031, eve: (1, 22), spring: (1, 23), lantern: (2, 6), dragon: (6, 24), mid: (10, 1) },
        LunarYear { year: 2032, eve: (2, 10), spring: (2, 11), lantern: (2, 25), dragon: (6, 12), mid: (9, 19) },
    ];

    if let Some(ly) = LUNAR_TABLE.iter().find(|row| row.year == date.year) {
        let leap = (date.year.is_multiple_of(4) && !date.year.is_multiple_of(100))
            || date.year.is_multiple_of(400);
        let today = day_of_year_md(date.month, date.day, leap);
        let eve_doy = day_of_year_md(ly.eve.0, ly.eve.1, leap);
        let spring_doy = day_of_year_md(ly.spring.0, ly.spring.1, leap);
        if today >= eve_doy && today <= spring_doy + 2 {
            return Some((Pose::FestSpring, "新春快乐！愿你今年顺顺利利、Bug 全消！"));
        }
        if (date.month, date.day) == ly.lantern {
            return Some((Pose::FestLantern, "元宵节快乐！记得吃汤圆哦～"));
        }
        if (date.month, date.day) == ly.dragon {
            return Some((Pose::FestDragonBoat, "端午安康！来颗香喷喷的粽子吧～"));
        }
        if (date.month, date.day) == ly.mid {
            return Some((Pose::FestMidAutumn, "中秋快乐！今晚月色真美～"));
        }
    }

    None
}

pub fn greeting_for_hour(hour: u8) -> (Pose, &'static str) {
    match hour {
        5..=6 => (Pose::GreetDawn, "起得好早呀，清晨空气真不错～"),
        7..=10 => (Pose::GreetMorning, "早安！今天也要元气满满哦～"),
        11..=13 => (Pose::GreetNoon, "午安！记得好好吃午饭呀～"),
        14..=17 => (Pose::GreetAfternoon, "下午好！来杯茶提提神吧～"),
        18..=21 => (Pose::GreetEvening, "晚上好！辛苦了一天啦～"),
        _ => (Pose::GreetNight, "夜深啦，别熬太晚记得早点休息哦～"),
    }
}

pub fn startup_greeting(date: LocalCalendarDate) -> (Pose, &'static str) {
    festival_for_date(date).unwrap_or_else(|| greeting_for_hour(date.hour))
}

pub fn roll_call_line(role: RoleId) -> &'static str {
    match role {
        RoleId::Gpt => "GPT 阿巴龙，到！",
        RoleId::Gemini => "Gemini 极其猫，报到喵！",
        RoleId::DeepSeek => "DeepSeek 大肥鱼，在呢！",
        RoleId::Claude => "Claude 大小姐，随时待命。",
    }
}

pub fn bye_line(role: RoleId) -> &'static str {
    match role {
        RoleId::Gpt => "拜拜～下次再一起写代码！",
        RoleId::Gemini => "拜拜喵～下次见！",
        RoleId::DeepSeek => "拜拜啦，我先游回去睡个觉～",
        RoleId::Claude => "回见，请注意劳逸结合。",
    }
}

/// Playful single-click interaction with full mood escalation chain
/// (`Pat/Happy` -> `Surprised` -> `Dizzy` -> `Annoyed` -> `Puffed` -> `Redhot` -> `Sulk`)
/// plus gentle coaxing (`Coaxed` -> `Forgiven`).
#[derive(Debug, Clone)]
pub struct ClickInteraction {
    last_click_ms: u64,
    combo: u8,
    sulking_until_ms: Option<u64>,
    coax_stage: u8,
    rng: u64,
}

impl ClickInteraction {
    const COMBO_WINDOW_MS: u64 = 2_000;
    const SULK_DURATION_MS: u64 = 20_000;
    const REACTION_DURATION_MS: u64 = 2_400;

    pub fn new(role_seed: u64, now_ms: u64) -> Self {
        Self {
            last_click_ms: 0,
            combo: 0,
            sulking_until_ms: None,
            coax_stage: 0,
            rng: (role_seed.wrapping_mul(0xD1B5_4A32_D192_ED03) ^ now_ms ^ 0x94D0_49BB_1331_11EB)
                | 1,
        }
    }

    pub fn is_sulking(&self, now_ms: u64) -> bool {
        self.sulking_until_ms.map(|u| now_ms < u).unwrap_or(false)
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
        let quick = self.last_click_ms > 0
            && now_ms.saturating_sub(self.last_click_ms) <= Self::COMBO_WINDOW_MS;
        self.last_click_ms = now_ms;

        if self.is_sulking(now_ms) {
            if quick {
                let line = match role {
                    RoleId::Gpt => "哼，龙角都快戳秃了，不理你！",
                    RoleId::Gemini => "喵哼！还在生气呢，别戳了！",
                    RoleId::DeepSeek => "咕呜……鱼背都拍红了，别戳啦！",
                    RoleId::Claude => "请不要再捉弄本小姐了！",
                };
                return (Pose::Sulk, line, 2_800);
            }
            if self.coax_stage == 0 {
                self.coax_stage = 1;
                self.sulking_until_ms = Some(now_ms + 12_000);
                let line = match role {
                    RoleId::Gpt => "唔……看在你轻轻摸的份上，消一点气。",
                    RoleId::Gemini => "喵呜……勉强让你摸一下下……",
                    RoleId::DeepSeek => "哼哼……再来点小鱼干就原谅你。",
                    RoleId::Claude => "咳……既然你这么诚心道歉，暂且听着吧。",
                };
                return (Pose::Coaxed, line, 2_600);
            }
            self.sulking_until_ms = None;
            self.coax_stage = 0;
            self.combo = 0;
            let line = match role {
                RoleId::Gpt => "好啦好啦，原谅你了，继续一起起飞！",
                RoleId::Gemini => "呼噜呼噜……原谅你啦喵！",
                RoleId::DeepSeek => "嘻嘻，大肥鱼才不记仇呢～",
                RoleId::Claude => "仅此一次，下不为例哦。",
            };
            return (Pose::Forgiven, line, 2_600);
        }

        if let Some(until) = self.sulking_until_ms {
            if now_ms >= until {
                self.sulking_until_ms = None;
                self.coax_stage = 0;
            }
        }

        if quick {
            self.combo = self.combo.saturating_add(1);
        } else {
            self.combo = 1;
        }

        match self.combo {
            2 => {
                let line = match role {
                    RoleId::Gpt => "哎呀！龙尾巴吓了一跳！",
                    RoleId::Gemini => "喵！？突然戳人家干嘛～",
                    RoleId::DeepSeek => "哇噗！水花都溅起来啦！",
                    RoleId::Claude => "呀！突然碰一下会吓到人的。",
                };
                (Pose::Surprised, line, 2_200)
            }
            3 => {
                let line = match role {
                    RoleId::Gpt => "哇——龙角都被你戳晕啦！",
                    RoleId::Gemini => "呜喵！别连着戳猫耳嘛～",
                    RoleId::DeepSeek => "咕噜咕噜……鱼头转晕了啦！",
                    RoleId::Claude => "失、失礼了！晕乎乎的……",
                };
                (Pose::Dizzy, line, Self::REACTION_DURATION_MS)
            }
            4 => {
                let line = match role {
                    RoleId::Gpt => "喂喂，别一直戳我啦！",
                    RoleId::Gemini => "喵……有点不耐烦了哦！",
                    RoleId::DeepSeek => "大肥鱼要皱眉头了喔。",
                    RoleId::Claude => "请适可而止，本小姐要动怒了。",
                };
                (Pose::Annoyed, line, Self::REACTION_DURATION_MS)
            }
            5 => {
                let line = match role {
                    RoleId::Gpt => "唔唔！气鼓鼓的！",
                    RoleId::Gemini => "呼——猫脸都要鼓成包子啦喵！",
                    RoleId::DeepSeek => "噗成河豚给你看！",
                    RoleId::Claude => "哼！真是太没礼貌了！",
                };
                (Pose::Puffed, line, 2_600)
            }
            6 => {
                let line = match role {
                    RoleId::Gpt => "要、要喷龙息啦！红温警告！",
                    RoleId::Gemini => "喵嗷嗷！头顶冒烟红温了！",
                    RoleId::DeepSeek => "水温沸腾啦！变成水煮鱼了！",
                    RoleId::Claude => "脸都气红了……别逼我！",
                };
                (Pose::Redhot, line, 2_800)
            }
            n if n >= 7 => {
                self.sulking_until_ms = Some(now_ms + Self::SULK_DURATION_MS);
                self.coax_stage = 0;
                let line = match role {
                    RoleId::Gpt => "哼！不理你了，除非你温柔哄我。",
                    RoleId::Gemini => "喵呜，躲到角落画圈圈去了……",
                    RoleId::DeepSeek => "沉到水底去啦，轻点哄才会浮起来。",
                    RoleId::Claude => "本小姐决定暂时不与你交谈了。",
                };
                (Pose::Sulk, line, 3_500)
            }
            _ => {
                let options: &[(Pose, &str)] = match role {
                    RoleId::Gpt => &[
                        (Pose::Pat, "呼呼，摸摸龙角真舒服～"),
                        (Pose::Pat, "龙尾巴开心地摇一下！"),
                        (Pose::Happy, "阿巴～今天心情超好！"),
                        (Pose::Proud, "随时准备起飞写代码！"),
                        (Pose::Listening, "怎么啦？叫本龙有任务吗？"),
                        (Pose::Asking, "需要我帮忙看看线程吗？"),
                    ],
                    RoleId::Gemini => &[
                        (Pose::Pat, "喵～被摸到头啦，呼噜呼噜！"),
                        (Pose::Pat, "再轻轻摸一下嘛喵～"),
                        (Pose::Happy, "呼噜呼噜……心情变好了喵！"),
                        (Pose::Proud, "四芒星闪闪发光中～"),
                        (Pose::Listening, "竖起猫耳！听你吩咐～"),
                        (Pose::Asking, "喵？今天想查点什么？"),
                    ],
                    RoleId::DeepSeek => &[
                        (Pose::Pat, "摸摸头～大肥鱼摆摆尾巴！"),
                        (Pose::Pat, "噗噜～再摸一下也可以哦！"),
                        (Pose::Happy, "大肥鱼今天也干劲满满～"),
                        (Pose::Proud, "便宜大碗又努力，夸我夸我！"),
                        (Pose::Listening, "主人叫我？游过来啦！"),
                        (Pose::Asking, "要摸鱼还是先干活呀？"),
                    ],
                    RoleId::Claude => &[
                        (Pose::Pat, "……咳，勉强允许你摸一下头。"),
                        (Pose::Pat, "真是拿你没办法呢～"),
                        (Pose::Happy, "哼哼，茶点时间刚好～"),
                        (Pose::Proud, "逻辑与文笔，本小姐都擅长。"),
                        (Pose::Listening, "请讲，我在仔细听呢。"),
                        (Pose::Asking, "需要我为您审阅一下吗？"),
                    ],
                };
                let idx = (self.next_rand() as usize) % options.len();
                let (pose, line) = options[idx];
                (pose, line, Self::REACTION_DURATION_MS)
            }
        }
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
    Blink {
        start_ms: u64,
    },
    Emote {
        pose: Pose,
        start_ms: u64,
        duration_ms: u64,
    },
}

/// Gives idle sprites gentle life in place: breathing bob computed in `f64`,
/// natural blinking, varied micro-emotes (`Idle2`, `Idle3`, `Hum`, `Stretch`,
/// `Yawn`, `Drink`, `Listening`, `Happy`, Gemini's `Float`), and `Tired` /
/// `Sleeping` progression after extended inactivity.
#[derive(Debug, Clone)]
pub struct IdleBehavior {
    role: RoleId,
    origin_ms: u64,
    idle_since_ms: u64,
    rng: u64,
    breathe_phase: f64,
    phase: IdlePhase,
    next_emote_ms: u64,
    next_blink_ms: u64,
}

impl IdleBehavior {
    pub const BLINK_DURATION_MS: u64 = 150;
    pub const TIRED_AFTER_MS: u64 = 600_000; // 10 min
    pub const SLEEP_AFTER_MS: u64 = 1_200_000; // 20 min

    pub fn new(role: RoleId, role_seed: u64, now_ms: u64) -> Self {
        let mut s = Self {
            role,
            origin_ms: now_ms,
            idle_since_ms: now_ms,
            rng: (role_seed.wrapping_mul(0x9E37_79B9_7F4A_7C15) ^ now_ms ^ 0x517C_C1B7_2722_0A95)
                | 1,
            breathe_phase: (role_seed as f64) * 1.57,
            phase: IdlePhase::Calm,
            next_emote_ms: 0,
            next_blink_ms: 0,
        };
        s.next_emote_ms = now_ms + s.range_u64(9_000, 18_000);
        s.next_blink_ms = now_ms + s.range_u64(3_500, 7_500);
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
        matches!(self.phase, IdlePhase::Emote { .. })
    }

    fn breathe_offset(&self, now_ms: u64, period_s: f64, amp_px: f64) -> i32 {
        let elapsed_s = (now_ms.saturating_sub(self.origin_ms) as f64) / 1000.0;
        let wave = (elapsed_s * (2.0 * std::f64::consts::PI / period_s) + self.breathe_phase).sin();
        -((0.5 + 0.5 * wave) * amp_px).round() as i32
    }

    /// Cancels any active emote/blink/sleep immediately when the user or an agent interacts.
    pub fn interrupt(&mut self, now_ms: u64) {
        self.idle_since_ms = now_ms;
        if !matches!(self.phase, IdlePhase::Calm) {
            self.phase = IdlePhase::Calm;
            self.next_emote_ms = now_ms + self.range_u64(10_000, 22_000);
            self.next_blink_ms = now_ms + self.range_u64(3_500, 7_500);
        } else {
            if self.next_emote_ms < now_ms + 3_000 {
                self.next_emote_ms = now_ms + self.range_u64(8_000, 16_000);
            }
            if self.next_blink_ms < now_ms + 1_000 {
                self.next_blink_ms = now_ms + self.range_u64(3_500, 7_500);
            }
        }
    }

    pub fn tick(&mut self, now_ms: u64) -> IdleFrame {
        let idle_elapsed = now_ms.saturating_sub(self.idle_since_ms);

        // Deep sleep after extended inactivity.
        if idle_elapsed >= Self::SLEEP_AFTER_MS {
            self.phase = IdlePhase::Calm;
            return IdleFrame {
                pose_override: Some(Pose::Sleeping),
                y_offset: self.breathe_offset(now_ms, 4.2, 3.0),
                is_active_motion: false,
            };
        }

        // Tired state with occasional yawn before falling asleep.
        if idle_elapsed >= Self::TIRED_AFTER_MS {
            if matches!(self.phase, IdlePhase::Calm) && now_ms >= self.next_emote_ms {
                self.phase = IdlePhase::Emote {
                    pose: Pose::Yawn,
                    start_ms: now_ms,
                    duration_ms: 2_200,
                };
            }
            if let IdlePhase::Emote {
                pose,
                start_ms,
                duration_ms,
            } = self.phase
            {
                if now_ms.saturating_sub(start_ms) < duration_ms {
                    return IdleFrame {
                        pose_override: Some(pose),
                        y_offset: self.breathe_offset(now_ms, 3.2, 3.0),
                        is_active_motion: true,
                    };
                }
                self.phase = IdlePhase::Calm;
                self.next_emote_ms = now_ms + self.range_u64(35_000, 55_000);
            }
            return IdleFrame {
                pose_override: Some(Pose::Tired),
                y_offset: self.breathe_offset(now_ms, 3.2, 4.0),
                is_active_motion: false,
            };
        }

        if matches!(self.phase, IdlePhase::Calm) {
            if now_ms >= self.next_emote_ms {
                let pool: &[Pose] = if self.role == RoleId::Gemini {
                    &[
                        Pose::Idle2,
                        Pose::Idle3,
                        Pose::Listening,
                        Pose::Happy,
                        Pose::Hum,
                        Pose::Stretch,
                        Pose::Yawn,
                        Pose::Drink,
                        Pose::Float,
                    ]
                } else {
                    &[
                        Pose::Idle2,
                        Pose::Idle3,
                        Pose::Listening,
                        Pose::Happy,
                        Pose::Hum,
                        Pose::Stretch,
                        Pose::Yawn,
                        Pose::Drink,
                    ]
                };
                let pose = pool[(self.next_rand() as usize) % pool.len()];
                let dur = self.range_u64(2_000, 3_200);
                self.phase = IdlePhase::Emote {
                    pose,
                    start_ms: now_ms,
                    duration_ms: dur,
                };
            } else if self.role.has_idle_blink() && now_ms >= self.next_blink_ms {
                self.phase = IdlePhase::Blink { start_ms: now_ms };
            }
        }

        match self.phase {
            IdlePhase::Calm => IdleFrame {
                pose_override: None,
                y_offset: self.breathe_offset(now_ms, 2.6, 6.0),
                is_active_motion: false,
            },
            IdlePhase::Blink { start_ms } => {
                if now_ms.saturating_sub(start_ms) >= Self::BLINK_DURATION_MS {
                    self.phase = IdlePhase::Calm;
                    self.next_blink_ms = now_ms + self.range_u64(3_500, 7_500);
                    IdleFrame {
                        pose_override: None,
                        y_offset: self.breathe_offset(now_ms, 2.6, 6.0),
                        is_active_motion: false,
                    }
                } else {
                    IdleFrame {
                        pose_override: Some(Pose::IdleBlink),
                        y_offset: self.breathe_offset(now_ms, 2.6, 6.0),
                        is_active_motion: false,
                    }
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
                    self.next_blink_ms = now_ms + self.range_u64(3_000, 6_000);
                    return IdleFrame {
                        pose_override: None,
                        y_offset: self.breathe_offset(now_ms, 2.6, 6.0),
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
    fn idle_behavior_breathes_blink_tired_and_sleep() {
        // Real 2026 Unix epoch ms (would completely freeze under f32 cast!).
        let base = 1_798_444_800_000_u64;
        let mut idle = IdleBehavior::new(RoleId::Gpt, 0, base);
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

        // Extended inactivity transitions to Tired, then Sleeping.
        let tired = idle.tick(base + 25_100 + IdleBehavior::TIRED_AFTER_MS);
        assert!(matches!(tired.pose_override, Some(Pose::Tired | Pose::Yawn)));
        let sleeping = idle.tick(base + 25_100 + IdleBehavior::SLEEP_AFTER_MS);
        assert_eq!(sleeping.pose_override, Some(Pose::Sleeping));
    }

    #[test]
    fn click_interaction_mood_chain_and_coax_forgive() {
        let mut inter = ClickInteraction::new(1, 10_000);
        let (p1, msg1, dur1) = inter.on_poke(RoleId::Gemini, 10_000);
        assert_ne!(p1, Pose::Dizzy);
        assert!(!msg1.is_empty());
        assert!(dur1 >= 1500);

        assert_eq!(inter.on_poke(RoleId::Gemini, 10_500).0, Pose::Surprised);
        let (p3, msg3, _) = inter.on_poke(RoleId::Gemini, 11_000);
        assert_eq!(p3, Pose::Dizzy);
        assert!(msg3.contains("猫耳"));
        assert_eq!(inter.on_poke(RoleId::Gemini, 11_500).0, Pose::Annoyed);
        assert_eq!(inter.on_poke(RoleId::Gemini, 12_000).0, Pose::Puffed);
        assert_eq!(inter.on_poke(RoleId::Gemini, 12_500).0, Pose::Redhot);
        assert_eq!(inter.on_poke(RoleId::Gemini, 13_000).0, Pose::Sulk);
        assert!(inter.is_sulking(13_500));

        // Gentle spaced clicks coax then forgive.
        assert_eq!(inter.on_poke(RoleId::Gemini, 16_000).0, Pose::Coaxed);
        assert_eq!(inter.on_poke(RoleId::Gemini, 19_000).0, Pose::Forgiven);
        assert!(!inter.is_sulking(19_500));
    }

    #[test]
    fn festival_and_greeting_lookup_works() {
        let new_year = LocalCalendarDate {
            year: 2027,
            month: 1,
            day: 1,
            hour: 9,
        };
        assert_eq!(startup_greeting(new_year).0, Pose::FestNewYear);

        let spring_2027 = LocalCalendarDate {
            year: 2027,
            month: 2,
            day: 6,
            hour: 12,
        };
        assert_eq!(festival_for_date(spring_2027).map(|x| x.0), Some(Pose::FestSpring));

        let normal_morning = LocalCalendarDate {
            year: 2027,
            month: 4,
            day: 10,
            hour: 8,
        };
        assert_eq!(startup_greeting(normal_morning).0, Pose::GreetMorning);
    }
}
