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
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum Pose {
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
}

impl Pose {
    pub const ALL: [Pose; 12] = [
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
        }
    }

    pub fn label_zh(self) -> &'static str {
        match self {
            Pose::Idle => "待机中",
            Pose::Listening => "倾听中",
            Pose::Thinking => "思考中",
            Pose::Reading => "阅读中",
            Pose::Writing => "书写中",
            Pose::Searching => "查找中",
            Pose::Running => "奔跑中",
            Pose::Delegating => "分派任务中",
            Pose::Asking => "等你确认",
            Pose::Happy => "回复完成",
            Pose::Proud => "大功告成",
            Pose::Oops => "遇到问题",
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
    Delegating,
}

impl ActivityKind {
    pub fn pose(self) -> Pose {
        match self {
            ActivityKind::Thinking => Pose::Thinking,
            ActivityKind::Reading => Pose::Reading,
            ActivityKind::Writing => Pose::Writing,
            ActivityKind::Searching => Pose::Searching,
            ActivityKind::Delegating => Pose::Delegating,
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
        | "mcp_agy-fast_fast_quick_outline" => Some(ToolHint::Activity(ActivityKind::Reading)),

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
        | "mcp_agy-fast_fast_apply_edits" => Some(ToolHint::Activity(ActivityKind::Writing)),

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
        | "mcp_agy-fast_fast_batch_search" => Some(ToolHint::Activity(ActivityKind::Searching)),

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

        "ask_question" | "ask_user" | "approval" | "request_approval" | "request_confirmation" => {
            Some(ToolHint::Waiting)
        }

        _ => None,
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
