#[cfg(target_os = "windows")]
pub mod autostart;
#[cfg(target_os = "windows")]
pub mod layered_pet;
#[cfg(target_os = "windows")]
pub mod paths;
#[cfg(target_os = "windows")]
pub mod tooltip;
#[cfg(target_os = "windows")]
pub mod tray;
#[cfg(target_os = "windows")]
pub mod window_focus;

#[cfg(target_os = "windows")]
use pet_platform::{AppKind, DetectedApp, PlatformPaths, PlatformServices};
#[cfg(target_os = "windows")]
use std::path::{Path, PathBuf};
#[cfg(target_os = "windows")]
use std::time::Duration;

#[cfg(target_os = "windows")]
#[derive(Debug, Default, Clone)]
pub struct WinPlatformServices;

#[cfg(target_os = "windows")]
impl PlatformServices for WinPlatformServices {
    fn paths(&self) -> PlatformPaths {
        paths::resolve_paths()
    }

    fn detect_app(&self, kind: AppKind) -> Option<DetectedApp> {
        paths::detect_running_app(kind)
    }

    fn orca_cli_path(&self) -> Option<PathBuf> {
        paths::find_orca_cli()
    }

    fn focus_app(&self, kind: AppKind) -> Result<(), String> {
        window_focus::focus_app(kind)
    }

    fn open_uri(&self, uri: &str) -> Result<(), String> {
        window_focus::open_uri(uri)
    }

    fn run_hidden_command(
        &self,
        program: &Path,
        args: &[&str],
        timeout: Duration,
    ) -> Result<Vec<u8>, String> {
        window_focus::run_hidden_command(program, args, timeout)
    }

    fn is_autostart_enabled(&self) -> bool {
        autostart::is_enabled()
    }

    fn set_autostart(&self, enabled: bool) -> Result<(), String> {
        autostart::set_enabled(enabled)
    }
}
