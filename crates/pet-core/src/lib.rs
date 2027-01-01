pub mod adapters;
pub mod anim;
pub mod assets;
pub mod config;
pub mod hook_server;
pub mod model;
pub mod state_machine;

pub use anim::{
    bye_line, festival_for_date, greeting_for_hour, roll_call_line, should_mirror,
    startup_greeting, working_y_offset, ClickBounce, ClickInteraction, HoverLift, IdleBehavior,
    IdleFrame, LocalCalendarDate,
};
pub use assets::{RgbaImageData, SpritePack, MAX_CACHED_POSES};
pub use config::{AppConfig, RoleConfig};
pub use hook_server::{start_hook_server, HookEventPayload, HookServerHandle};
pub use model::{
    map_tool_name, now_ms, ActivityKind, AgentSource, JumpTarget, Pose, RoleId, StatusUpdate,
    ToolHint, WorkState,
};
pub use state_machine::{Presentation, RoleStateTracker};
