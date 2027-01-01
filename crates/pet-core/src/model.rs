use pet_platform::AppKind;
use serde::{Deserialize, Serialize};
use std::time::{SystemTime, UNIX_EPOCH};

pub fn now_ms() -> u64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|d| d.as_millis() as u64)
        .unwrap_or(0)
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, PartialOrd, Ord, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum RoleId {
    Gpt,
    Gemini,
    DeepSeek,
    Claude,
}

impl RoleId {
    pub const ALL: [RoleId; 4] = [RoleId::Gpt, RoleId::Gemini, RoleId::DeepSeek, RoleId::Claude];

    pub fn key(self) -> &'static str {
        match self {
            RoleId::Gpt => "gpt",
            RoleId::Gemini => "gemini",
            RoleId::DeepSeek => "deepseek",
            RoleId::Claude => "claude",
        }
    }

    pub fn from_key(s: &str) -> Option<Self> {
        match s.trim().to_ascii_lowercase().as_str() {
            "gpt" | "codex" | "bailong" | "白龙" | "abalong" | "阿巴龙" => Some(RoleId::Gpt),
            "gemini" | "极其猫" => Some(RoleId::Gemini),
            "deepseek" | "dsh" | "大肥鱼" => Some(RoleId::DeepSeek),
            "claude" | "anthropic" | "大小姐" => Some(RoleId::Claude),
            _ => None,
        }
    }

    pub fn display_name(self) -> &'static str {
        match self {
            RoleId::Gpt => "GPT 阿巴龙",
            RoleId::Gemini => "Gemini 极其猫",
            RoleId::DeepSeek => "DeepSeek 大肥鱼",
            RoleId::Claude => "Claude 大小姐",
        }
    }

    pub fn short_title(self) -> &'static str {
        match self {
            RoleId::Gpt => "GPT",
            RoleId::Gemini => "Gemini",
            RoleId::DeepSeek => "DeepSeek",
            RoleId::Claude => "Claude",
        }
    }

    pub fn default_orca_bot_names(self) -> Vec<String> {
        match self {
            RoleId::Gpt => vec!["GPT".to_string(), "阿巴龙".to_string(), "白龙".to_string()],
            RoleId::Gemini => vec!["Gemini".to_string()],
            RoleId::DeepSeek => vec!["DeepSeek".to_string()],
            RoleId::Claude => vec!["Claude".to_string()],
        }
    }

    pub fn primary_native_app(self) -> AppKind {
        match self {
            RoleId::Gpt => AppKind::Codex,
            RoleId::Gemini => AppKind::Antigravity,
            RoleId::DeepSeek => AppKind::Dsh,
            RoleId::Claude => AppKind::Antigravity,
        }
    }

    pub fn has_idle_blink(self) -> bool {
        !matches!(self, RoleId::Gemini)
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum Pose {
    // Core 12
    Idle,
    Listening,
    Thinking,
    Reading,
    Writing,
    Searching,
    Running,
    Delegating,
    Asking,
    Happy,
    Proud,
    Oops,
    // Extended working / busy / compact / drawing
    BusyLeft,
    BusyRight,
    SwampedLeft,
    SwampedRight,
    Compact,
    Drawing,
    DeepThink,
    ThinkingAlt,
    // Click / poke mood chain
    Pat,
    Dizzy,
    Surprised,
    Annoyed,
    Puffed,
    Redhot,
    Sulk,
    Coaxed,
    Forgiven,
    // Idle life
    Idle2,
    Idle3,
    IdleBlink,
    Float,
    Stretch,
    Yawn,
    Hum,
    Drink,
    Tired,
    Sleeping,
    // Edge peeking
    EdgeLeft,
    EdgeLeftPeek,
    EdgeRight,
    EdgeRightPeek,
    // Time-of-day greetings
    GreetDawn,
    GreetMorning,
    GreetNoon,
    GreetAfternoon,
    GreetEvening,
    GreetNight,
    // Festivals
    FestNewYear,
    FestSpring,
    FestLantern,
    FestDragonBoat,
    FestMidAutumn,
    FestNational,
    FestHalloween,
    FestChristmas,
    // Specials
    Bye,
    RollCall,
    Update,
}

impl Pose {
    pub const CORE: [Pose; 12] = [
        Pose::Idle,
        Pose::Listening,
        Pose::Thinking,
        Pose::Reading,
        Pose::Writing,
        Pose::Searching,
        Pose::Running,
        Pose::Delegating,
        Pose::Asking,
        Pose::Happy,
        Pose::Proud,
        Pose::Oops,
    ];

    /// All 55 poses guaranteed present on disk for every character role.
    pub const ALL_COMMON: [Pose; 55] = [
        Pose::Idle,
        Pose::Listening,
        Pose::Thinking,
        Pose::Reading,
        Pose::Writing,
        Pose::Searching,
        Pose::Running,
        Pose::Delegating,
        Pose::Asking,
        Pose::Happy,
        Pose::Proud,
        Pose::Oops,
        Pose::BusyLeft,
        Pose::BusyRight,
        Pose::SwampedLeft,
        Pose::SwampedRight,
        Pose::Compact,
        Pose::Pat,
        Pose::Dizzy,
        Pose::Surprised,
        Pose::Annoyed,
        Pose::Puffed,
        Pose::Redhot,
        Pose::Sulk,
        Pose::Coaxed,
        Pose::Forgiven,
        Pose::Idle2,
        Pose::Idle3,
        Pose::Stretch,
        Pose::Yawn,
        Pose::Hum,
        Pose::Drink,
        Pose::Tired,
        Pose::Sleeping,
        Pose::EdgeLeft,
        Pose::EdgeLeftPeek,
        Pose::EdgeRight,
        Pose::EdgeRightPeek,
        Pose::GreetDawn,
        Pose::GreetMorning,
        Pose::GreetNoon,
        Pose::GreetAfternoon,
        Pose::GreetEvening,
        Pose::GreetNight,
        Pose::FestNewYear,
        Pose::FestSpring,
        Pose::FestLantern,
        Pose::FestDragonBoat,
        Pose::FestMidAutumn,
        Pose::FestNational,
        Pose::FestHalloween,
        Pose::FestChristmas,
        Pose::Bye,
        Pose::RollCall,
        Pose::Update,
    ];

    pub const OPTIONAL: [Pose; 5] = [
        Pose::Drawing,
        Pose::IdleBlink,
        Pose::DeepThink,
        Pose::ThinkingAlt,
        Pose::Float,
    ];

    pub const ALL: [Pose; 60] = [
        Pose::Idle,
        Pose::Listening,
        Pose::Thinking,
        Pose::Reading,
        Pose::Writing,
        Pose::Searching,
        Pose::Running,
        Pose::Delegating,
        Pose::Asking,
        Pose::Happy,
        Pose::Proud,
        Pose::Oops,
        Pose::BusyLeft,
        Pose::BusyRight,
        Pose::SwampedLeft,
        Pose::SwampedRight,
        Pose::Compact,
        Pose::Drawing,
        Pose::DeepThink,
        Pose::ThinkingAlt,
        Pose::Pat,
        Pose::Dizzy,
        Pose::Surprised,
        Pose::Annoyed,
        Pose::Puffed,
        Pose::Redhot,
        Pose::Sulk,
        Pose::Coaxed,
        Pose::Forgiven,
        Pose::Idle2,
        Pose::Idle3,
        Pose::IdleBlink,
        Pose::Float,
        Pose::Stretch,
        Pose::Yawn,
        Pose::Hum,
        Pose::Drink,
        Pose::Tired,
        Pose::Sleeping,
        Pose::EdgeLeft,
        Pose::EdgeLeftPeek,
        Pose::EdgeRight,
        Pose::EdgeRightPeek,
        Pose::GreetDawn,
        Pose::GreetMorning,
        Pose::GreetNoon,
        Pose::GreetAfternoon,
        Pose::GreetEvening,
        Pose::GreetNight,
        Pose::FestNewYear,
        Pose::FestSpring,
        Pose::FestLantern,
        Pose::FestDragonBoat,
        Pose::FestMidAutumn,
        Pose::FestNational,
        Pose::FestHalloween,
        Pose::FestChristmas,
        Pose::Bye,
        Pose::RollCall,
        Pose::Update,
    ];

    pub fn filename(self) -> &'static str {
        match self {
            Pose::Idle => "idle",
            Pose::Listening => "listening",
            Pose::Thinking => "thinking",
            Pose::Reading => "reading",
            Pose::Writing => "writing",
            Pose::Searching => "searching",
            Pose::Running => "running",
            Pose::Delegating => "delegating",
            Pose::Asking => "asking",
            Pose::Happy => "happy",
            Pose::Proud => "proud",
            Pose::Oops => "oops",
            Pose::BusyLeft => "busy_left",
            Pose::BusyRight => "busy_right",
            Pose::SwampedLeft => "swamped_left",
            Pose::SwampedRight => "swamped_right",
            Pose::Compact => "compact",
            Pose::Drawing => "drawing",
            Pose::DeepThink => "deepthink",
            Pose::ThinkingAlt => "thinking-2",
            Pose::Pat => "pat",
            Pose::Dizzy => "dizzy",
            Pose::Surprised => "surprised",
            Pose::Annoyed => "annoyed",
            Pose::Puffed => "puffed",
            Pose::Redhot => "redhot",
            Pose::Sulk => "sulk",
            Pose::Coaxed => "coaxed",
            Pose::Forgiven => "forgiven",
            Pose::Idle2 => "idle-2",
            Pose::Idle3 => "idle-3",
            Pose::IdleBlink => "idle-blink",
            Pose::Float => "float",
            Pose::Stretch => "stretch",
            Pose::Yawn => "yawn",
            Pose::Hum => "hum",
            Pose::Drink => "drink",
            Pose::Tired => "tired",
            Pose::Sleeping => "sleeping",
            Pose::EdgeLeft => "edge_left",
            Pose::EdgeLeftPeek => "edge_left_peek",
            Pose::EdgeRight => "edge_right",
            Pose::EdgeRightPeek => "edge_right_peek",
            Pose::GreetDawn => "greet_dawn",
            Pose::GreetMorning => "greet_morning",
            Pose::GreetNoon => "greet_noon",
            Pose::GreetAfternoon => "greet_afternoon",
            Pose::GreetEvening => "greet_evening",
            Pose::GreetNight => "greet_night",
            Pose::FestNewYear => "fest_newyear",
            Pose::FestSpring => "fest_spring",
            Pose::FestLantern => "fest_lantern",
            Pose::FestDragonBoat => "fest_dragonboat",
            Pose::FestMidAutumn => "fest_midautumn",
            Pose::FestNational => "fest_national",
            Pose::FestHalloween => "fest_halloween",
            Pose::FestChristmas => "fest_christmas",
            Pose::Bye => "bye",
            Pose::RollCall => "roll_call",
            Pose::Update => "update",
        }
    }

    pub fn fallback(self) -> Pose {
        match self {
            Pose::Drawing => Pose::Writing,
            Pose::DeepThink
            | Pose::ThinkingAlt
            | Pose::BusyLeft
            | Pose::BusyRight
            | Pose::SwampedLeft
            | Pose::SwampedRight
            | Pose::Compact => Pose::Thinking,
            Pose::IdleBlink
            | Pose::Idle2
            | Pose::Idle3
            | Pose::Float
            | Pose::Stretch
            | Pose::Yawn
            | Pose::Hum
            | Pose::Drink
            | Pose::Tired
            | Pose::Sleeping
            | Pose::EdgeLeft
            | Pose::EdgeLeftPeek
            | Pose::EdgeRight
            | Pose::EdgeRightPeek => Pose::Idle,
            Pose::Dizzy | Pose::Annoyed | Pose::Puffed | Pose::Redhot | Pose::Sulk => Pose::Oops,
            Pose::Pat
            | Pose::Coaxed
            | Pose::Forgiven
            | Pose::GreetDawn
            | Pose::GreetMorning
            | Pose::GreetNoon
            | Pose::GreetAfternoon
            | Pose::GreetEvening
            | Pose::GreetNight
            | Pose::FestNewYear
            | Pose::FestSpring
            | Pose::FestLantern
            | Pose::FestDragonBoat
            | Pose::FestMidAutumn
            | Pose::FestNational
            | Pose::FestHalloween
            | Pose::FestChristmas
            | Pose::RollCall
            | Pose::Bye
            | Pose::Update => Pose::Happy,
            Pose::Surprised => Pose::Asking,
            _ => Pose::Idle,
        }
    }

    pub fn is_working(self) -> bool {
        matches!(
            self,
            Pose::Thinking
                | Pose::ThinkingAlt
                | Pose::DeepThink
                | Pose::Reading
                | Pose::Writing
                | Pose::Searching
                | Pose::Running
                | Pose::Delegating
                | Pose::Drawing
                | Pose::Compact
                | Pose::BusyLeft
                | Pose::BusyRight
                | Pose::SwampedLeft
                | Pose::SwampedRight
        )
    }

    pub fn is_edge_pose(self) -> bool {
        matches!(
            self,
            Pose::EdgeLeft | Pose::EdgeLeftPeek | Pose::EdgeRight | Pose::EdgeRightPeek
        )
    }

    pub fn spinner_color(self) -> Option<(u8, u8, u8)> {
        match self {
            Pose::Thinking | Pose::ThinkingAlt | Pose::DeepThink => Some((0x38, 0xBD, 0xF8)), // sky blue
            Pose::BusyLeft | Pose::BusyRight => Some((0xFA, 0xCC, 0x15)),                     // golden yellow
            Pose::Reading => Some((0xF5, 0x9E, 0x0B)),                                        // amber gold
            Pose::Writing => Some((0xA8, 0x55, 0xF7)),                                        // violet
            Pose::Searching => Some((0x06, 0xB6, 0xD4)),                                      // cyan
            Pose::Delegating => Some((0x81, 0x8C, 0xF8)),                                     // indigo
            Pose::Running => Some((0x10, 0xB9, 0x81)),                                        // emerald
            Pose::Drawing => Some((0xF4, 0x72, 0xB6)),                                        // pink
            Pose::Compact | Pose::SwampedLeft | Pose::SwampedRight => Some((0xFB, 0x92, 0x3C)), // warm orange
            _ => None,
        }
    }

    pub fn label_zh(self) -> &'static str {
        match self {
            Pose::Idle => "待机中",
            Pose::Listening => "倾听中",
            Pose::Thinking | Pose::ThinkingAlt => "思考中",
            Pose::DeepThink => "深度思考中",
            Pose::Reading => "阅读中",
            Pose::Writing => "书写中",
            Pose::Searching => "查找中",
            Pose::Running => "执行中",
            Pose::Delegating => "分派任务中",
            Pose::Asking => "等你确认",
            Pose::Happy => "回复完成",
            Pose::Proud => "大功告成",
            Pose::Oops => "遇到问题",
            Pose::BusyLeft | Pose::BusyRight => "忙碌中",
            Pose::SwampedLeft | Pose::SwampedRight => "全速冲刺中",
            Pose::Compact => "整理上下文中",
            Pose::Drawing => "绘图创作中",
            Pose::Pat => "摸摸头",
            Pose::Dizzy => "被戳晕啦",
            Pose::Surprised => "吓了一跳",
            Pose::Annoyed => "有点烦躁",
            Pose::Puffed => "气鼓鼓",
            Pose::Redhot => "气红温啦",
            Pose::Sulk => "闹别扭中",
            Pose::Coaxed => "勉强听你哄",
            Pose::Forgiven => "原谅你啦",
            Pose::Idle2 | Pose::Idle3 | Pose::IdleBlink => "待机中",
            Pose::Float => "失重漂浮中",
            Pose::Stretch => "伸懒腰",
            Pose::Yawn => "打哈欠",
            Pose::Hum => "哼小曲",
            Pose::Drink => "喝茶休息",
            Pose::Tired => "有点困了",
            Pose::Sleeping => "呼呼大睡",
            Pose::EdgeLeft | Pose::EdgeRight => "贴边休息中",
            Pose::EdgeLeftPeek | Pose::EdgeRightPeek => "偷偷看你",
            Pose::GreetDawn => "清晨问候",
            Pose::GreetMorning => "早安",
            Pose::GreetNoon => "午安",
            Pose::GreetAfternoon => "下午好",
            Pose::GreetEvening => "晚上好",
            Pose::GreetNight => "夜深啦",
            Pose::FestNewYear => "元旦快乐",
            Pose::FestSpring => "新春快乐",
            Pose::FestLantern => "元宵快乐",
            Pose::FestDragonBoat => "端午安康",
            Pose::FestMidAutumn => "中秋快乐",
            Pose::FestNational => "国庆快乐",
            Pose::FestHalloween => "万圣节快乐",
            Pose::FestChristmas => "圣诞快乐",
            Pose::Bye => "拜拜",
            Pose::RollCall => "到！",
            Pose::Update => "有新版本",
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum AgentSource {
    Orca,
    Antigravity,
    Codex,
    Dsh,
    ClaudeCode,
}

impl AgentSource {
    pub fn display_name(self) -> &'static str {
        match self {
            AgentSource::Orca => "Orca",
            AgentSource::Antigravity => "Antigravity",
            AgentSource::Codex => "Codex",
            AgentSource::Dsh => "DSH",
            AgentSource::ClaudeCode => "Claude Code",
        }
    }

    pub fn app_kind(self) -> AppKind {
        match self {
            AgentSource::Orca => AppKind::Orca,
            AgentSource::Antigravity => AppKind::Antigravity,
            AgentSource::Codex => AppKind::Codex,
            AgentSource::Dsh => AppKind::Dsh,
            AgentSource::ClaudeCode => AppKind::ClaudeCode,
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum ActivityKind {
    Thinking,
    Reading,
    Writing,
    Searching,
    Running,
    Delegating,
    Drawing,
    Compacting,
}

impl ActivityKind {
    pub fn pose(self) -> Pose {
        match self {
            ActivityKind::Thinking => Pose::Thinking,
            ActivityKind::Reading => Pose::Reading,
            ActivityKind::Writing => Pose::Writing,
            ActivityKind::Searching => Pose::Searching,
            ActivityKind::Running => Pose::Running,
            ActivityKind::Delegating => Pose::Delegating,
            ActivityKind::Drawing => Pose::Drawing,
            ActivityKind::Compacting => Pose::Compact,
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ToolHint {
    Activity(ActivityKind),
    Waiting,
}

/// Maps tool names across Antigravity, Orca, Codex, Claude Code, and DSH.
/// Uses exact lowercase matching (never inspects tool arguments or prompts).
pub fn map_tool_name(name: &str) -> Option<ToolHint> {
    let lower = name.trim().to_ascii_lowercase();
    match lower.as_str() {
        "read"
        | "read_file"
        | "readfile"
        | "read_many_files"
        | "read_text_file"
        | "view_file"
        | "view_file_outline"
        | "view_code_item"
        | "file_read"
        | "get_file_contents"
        | "list_dir"
        | "ls"
        | "read_resource"
        | "list_resources"
        | "mcp_agy-fast_fast_read_slices"
        | "mcp_agy-fast_fast_quick_outline"
        | "fast_read_slices"
        | "fast_quick_outline" => Some(ToolHint::Activity(ActivityKind::Reading)),

        "write"
        | "write_file"
        | "writefile"
        | "write_to_file"
        | "create_file"
        | "edit"
        | "multiedit"
        | "edit_file"
        | "apply_patch"
        | "file_write"
        | "replace_file_content"
        | "multi_replace_file_content"
        | "multi_edit"
        | "mcp_agy-fast_fast_apply_edits"
        | "fast_apply_edits" => Some(ToolHint::Activity(ActivityKind::Writing)),

        "search"
        | "web_search"
        | "websearch"
        | "search_web"
        | "web_fetch"
        | "webfetch"
        | "grep"
        | "glob"
        | "grep_search"
        | "find_by_name"
        | "file_search"
        | "search_files"
        | "search_code"
        | "search_documents"
        | "search_in_files"
        | "search_engine"
        | "search_marketplace"
        | "mcp_agy-fast_fast_batch_search"
        | "fast_batch_search" => Some(ToolHint::Activity(ActivityKind::Searching)),

        "spawn_agent"
        | "spawnagent"
        | "spawn_subagent"
        | "invoke_subagent"
        | "create_subagent"
        | "run_subagent"
        | "delegate_task"
        | "delegate"
        | "start_agent"
        | "start_subagent"
        | "dispatch_agent"
        | "collaboration.spawn_agent"
        | "agent"
        | "task"
        | "run_workflow"
        | "swarm" => Some(ToolHint::Activity(ActivityKind::Delegating)),

        "run_command"
        | "command_status"
        | "bash"
        | "shell"
        | "exec_command"
        | "terminal"
        | "powershell"
        | "cmd"
        | "mcp_agy-fast_fast_run_checks"
        | "fast_run_checks"
        | "run_terminal_command"
        | "execute_command" => Some(ToolHint::Activity(ActivityKind::Running)),

        "generate_image"
        | "image_generator"
        | "image-generator"
        | "create_image"
        | "edit_image"
        | "draw" => Some(ToolHint::Activity(ActivityKind::Drawing)),

        "compact" | "compact_context" => Some(ToolHint::Activity(ActivityKind::Compacting)),

        "ask_question" | "ask_user" | "approval" | "request_approval" | "request_confirmation" => {
            Some(ToolHint::Waiting)
        }

        _ => {
            if lower.contains("apply_edits")
                || lower.contains("edit_file")
                || lower.contains("write_file")
                || lower.contains("replace_file")
            {
                Some(ToolHint::Activity(ActivityKind::Writing))
            } else if lower.contains("batch_search")
                || lower.contains("grep")
                || lower.contains("search")
                || lower.contains("find_by_name")
            {
                Some(ToolHint::Activity(ActivityKind::Searching))
            } else if lower.contains("read_slices")
                || lower.contains("quick_outline")
                || lower.contains("read_file")
                || lower.contains("view_file")
                || lower.contains("list_dir")
            {
                Some(ToolHint::Activity(ActivityKind::Reading))
            } else if lower.contains("run_checks")
                || lower.contains("run_command")
                || lower.contains("exec_command")
                || lower.contains("terminal")
                || lower.contains("shell")
                || lower.contains("bash")
            {
                Some(ToolHint::Activity(ActivityKind::Running))
            } else if lower.contains("subagent")
                || lower.contains("workflow")
                || lower.contains("swarm")
                || lower.contains("delegate")
            {
                Some(ToolHint::Activity(ActivityKind::Delegating))
            } else if lower.contains("generate_image")
                || lower.contains("image_gen")
                || lower.contains("image-gen")
                || lower.contains("create_image")
                || lower.contains("edit_image")
            {
                Some(ToolHint::Activity(ActivityKind::Drawing))
            } else if lower.contains("compact") {
                Some(ToolHint::Activity(ActivityKind::Compacting))
            } else {
                None
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn map_tool_name_handles_mcp_short_and_prefixed_names() {
        assert_eq!(
            map_tool_name("fast_apply_edits"),
            Some(ToolHint::Activity(ActivityKind::Writing))
        );
        assert_eq!(
            map_tool_name("mcp_custom_batch_search_v2"),
            Some(ToolHint::Activity(ActivityKind::Searching))
        );
        assert_eq!(
            map_tool_name("fast_read_slices"),
            Some(ToolHint::Activity(ActivityKind::Reading))
        );
        assert_eq!(
            map_tool_name("fast_run_checks"),
            Some(ToolHint::Activity(ActivityKind::Running))
        );
        assert_eq!(
            Pose::BusyLeft.spinner_color(),
            Some((0xFA, 0xCC, 0x15))
        );
        assert_eq!(
            Pose::BusyRight.spinner_color(),
            Some((0xFA, 0xCC, 0x15))
        );
    }
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(tag = "type", rename_all = "snake_case")]
pub enum WorkState {
    Idle,
    Working {
        activity: ActivityKind,
    },
    Waiting,
    Failed,
    Done {
        reply_key: Option<String>,
        unread: Option<bool>,
    },
    Update,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(tag = "type", rename_all = "snake_case")]
pub enum JumpTarget {
    OrcaChat { bot_id: String, session_id: String },
    CodexThread { thread_id: String },
    NativeApp(AppKind),
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct StatusUpdate {
    pub role: RoleId,
    pub source: AgentSource,
    pub state: WorkState,
    pub detail: String,
    pub jump: Option<JumpTarget>,
    pub timestamp_ms: u64,
}
