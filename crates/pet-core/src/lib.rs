pub mod adapters;
pub mod anim;
pub mod assets;
pub mod config;
pub mod hook_server;
pub mod model;
pub mod state_machine;

pub use anim::{should_mirror, ClickBounce, ClickInteraction, HoverLift, IdleBehavior, IdleFrame};
pub use assets::{RgbaImageData, SpritePack};
pub use config::{AppConfig, RoleConfig};
pub use hook_server::{start_hook_server, HookEventPayload, HookServerHandle};
pub use model::{
    map_tool_name, now_ms, ActivityKind, AgentSource, JumpTarget, Pose, RoleId, StatusUpdate,
    ToolHint, WorkState,
};
pub use state_machine::{Presentation, RoleStateTracker};
