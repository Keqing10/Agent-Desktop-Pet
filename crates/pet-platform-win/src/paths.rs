use pet_platform::{AppKind, DetectedApp, PlatformPaths};
use std::env;
use std::path::PathBuf;
use windows::Win32::Foundation::{CloseHandle, MAX_PATH};
use windows::Win32::System::ProcessStatus::EnumProcesses;
use windows::Win32::System::Threading::{
    OpenProcess, QueryFullProcessImageNameW, PROCESS_NAME_WIN32, PROCESS_QUERY_LIMITED_INFORMATION,
};
use windows::core::PWSTR;

pub fn resolve_paths() -> PlatformPaths {
    let appdata = env::var_os("APPDATA").map(PathBuf::from);
    let userprofile = env::var_os("USERPROFILE").map(PathBuf::from);
    let config_dir = appdata
        .as_ref()
        .map(|p| p.join("agent-desktop-pet"))
        .or_else(|| userprofile.as_ref().map(|p| p.join(".config").join("agent-desktop-pet")))
        .unwrap_or_else(|| PathBuf::from("."));

    let orca_data_dir = appdata
        .as_ref()
        .map(|p| p.join("Orca"))
        .filter(|p| p.exists());
    let codex_home = userprofile
        .as_ref()
        .map(|p| p.join(".codex"))
        .filter(|p| p.exists());
    let dsh_home = userprofile
        .as_ref()
        .map(|p| p.join(".dsh"))
        .filter(|p| p.exists());
    let antigravity_data_dir = userprofile
        .as_ref()
        .map(|p| p.join(".gemini").join("antigravity"))
        .filter(|p| p.exists());

    PlatformPaths {
        config_dir,
        orca_data_dir,
        codex_home,
        dsh_home,
        antigravity_data_dir,
    }
}

pub fn target_exe_names(kind: AppKind) -> &'static [&'static str] {
    match kind {
        AppKind::Orca => &["orca.exe"],
        AppKind::Antigravity => &["antigravity.exe"],
        AppKind::Codex => &["chatgpt.exe", "codex.exe"],
        AppKind::Dsh => &["deepseek harness.exe"],
        AppKind::ClaudeCode => &["claude.exe"],
    }
}

pub fn detect_running_app(kind: AppKind) -> Option<DetectedApp> {
    let names = target_exe_names(kind);
    let mut pids = vec![0u32; 2048];
    let mut bytes_returned = 0u32;
    let ok = unsafe {
        EnumProcesses(
            pids.as_mut_ptr(),
            (pids.len() * std::mem::size_of::<u32>()) as u32,
            &mut bytes_returned,
        )
    };
    if ok.is_err() {
        return None;
    }
    let count = (bytes_returned as usize) / std::mem::size_of::<u32>();
    for &pid in &pids[..count] {
        if pid == 0 {
            continue;
        }
        if let Some(exe_path) = query_process_image(pid) {
            let fname = exe_path
                .file_name()
                .map(|n| n.to_string_lossy().to_ascii_lowercase())
                .unwrap_or_default();
            if names.iter().any(|&n| n == fname) {
                return Some(DetectedApp {
                    exe_path,
                    pid,
                    running: true,
                });
            }
        }
    }
    None
}

pub fn find_orca_cli() -> Option<PathBuf> {
    if let Some(app) = detect_running_app(AppKind::Orca) {
        if let Some(dir) = app.exe_path.parent() {
            let candidate = dir.join("resources").join("bin").join("orca.exe");
            if candidate.exists() {
                return Some(candidate);
            }
        }
    }
    if let Ok(local) = env::var("LOCALAPPDATA") {
        let candidate = PathBuf::from(local)
            .join("Programs")
            .join("Orca")
            .join("resources")
            .join("bin")
            .join("orca.exe");
        if candidate.exists() {
            return Some(candidate);
        }
    }
    None
}

pub fn query_process_image(pid: u32) -> Option<PathBuf> {
    unsafe {
        let handle = OpenProcess(PROCESS_QUERY_LIMITED_INFORMATION, false, pid).ok()?;
        let mut buf = vec![0u16; MAX_PATH as usize * 2];
        let mut len = buf.len() as u32;
        let res = QueryFullProcessImageNameW(
            handle,
            PROCESS_NAME_WIN32,
            PWSTR(buf.as_mut_ptr()),
            &mut len,
        );
        let _ = CloseHandle(handle);
        if res.is_ok() && len > 0 {
            Some(PathBuf::from(String::from_utf16_lossy(&buf[..len as usize])))
        } else {
            None
        }
    }
}

/// Resolves the `assets/` folder beside the running exe, or falls back to workspace root.
pub fn resolve_assets_dir() -> PathBuf {
    if let Ok(exe) = env::current_exe() {
        if let Some(dir) = exe.parent() {
            let beside = dir.join("assets");
            if beside.join("characters").exists() {
                return beside;
            }
            // During `cargo run` from target/debug or target/release
            for ancestor in dir.ancestors().take(4) {
                let cand = ancestor.join("assets");
                if cand.join("characters").exists() {
                    return cand;
                }
            }
        }
    }
    PathBuf::from("assets")
}
