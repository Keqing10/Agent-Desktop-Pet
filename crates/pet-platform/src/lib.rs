use serde::{Deserialize, Serialize};
use std::path::{Path, PathBuf};
use std::time::Duration;

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum AppKind {
    Orca,
    Antigravity,
    Codex,
    Dsh,
    ClaudeCode,
}

impl AppKind {
    pub fn display_name(self) -> &'static str {
        match self {
            AppKind::Orca => "Orca",
            AppKind::Antigravity => "Antigravity",
            AppKind::Codex => "Codex",
            AppKind::Dsh => "DeepSeek Harness",
            AppKind::ClaudeCode => "Claude Code",
        }
    }
}

#[derive(Debug, Clone)]
pub struct DetectedApp {
    pub exe_path: PathBuf,
    pub pid: u32,
    pub running: bool,
}

#[derive(Debug, Clone, Default)]
pub struct PlatformPaths {
    pub config_dir: PathBuf,
    pub orca_data_dir: Option<PathBuf>,
    pub codex_home: Option<PathBuf>,
    pub dsh_home: Option<PathBuf>,
    pub antigravity_data_dir: Option<PathBuf>,
}

/// Platform-agnostic interface separating OS specifics (Win32 / macOS / Linux)
/// from the shared desktop pet core logic.
pub trait PlatformServices: Send + Sync {
    fn paths(&self) -> PlatformPaths;
    fn detect_app(&self, kind: AppKind) -> Option<DetectedApp>;
    fn orca_cli_path(&self) -> Option<PathBuf>;
    fn focus_app(&self, kind: AppKind) -> Result<(), String>;
    fn open_uri(&self, uri: &str) -> Result<(), String>;
    fn run_hidden_command(
        &self,
        program: &Path,
        args: &[&str],
        timeout: Duration,
    ) -> Result<Vec<u8>, String>;
    fn is_autostart_enabled(&self) -> bool;
    fn set_autostart(&self, enabled: bool) -> Result<(), String>;
}
