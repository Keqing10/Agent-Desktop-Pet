use crate::paths::{query_process_image, target_exe_names};
use pet_platform::AppKind;
use std::io::Read;
use std::os::windows::ffi::OsStrExt;
use std::os::windows::process::CommandExt;
use std::path::Path;
use std::process::{Command, Stdio};
use std::time::{Duration, Instant};
use windows::core::PCWSTR;
use windows::Win32::Foundation::{BOOL, HWND, LPARAM, RECT};
use windows::Win32::System::Threading::{AttachThreadInput, GetCurrentThreadId};
use windows::Win32::UI::Shell::ShellExecuteW;
use windows::Win32::UI::WindowsAndMessaging::{
    BringWindowToTop, EnumWindows, GetForegroundWindow, GetWindowLongW, GetWindowRect,
    GetWindowThreadProcessId, IsIconic, IsWindowVisible, SetForegroundWindow, ShowWindow,
    GWL_EXSTYLE, SW_RESTORE, SW_SHOW, WS_EX_TOOLWINDOW,
};

const CREATE_NO_WINDOW: u32 = 0x0800_0000;

struct SearchCtx {
    target_names: &'static [&'static str],
    best_hwnd: Option<HWND>,
    best_area: i64,
}

unsafe extern "system" fn enum_cb(hwnd: HWND, lparam: LPARAM) -> BOOL {
    let ctx = &mut *(lparam.0 as *mut SearchCtx);
    if !IsWindowVisible(hwnd).as_bool() && !IsIconic(hwnd).as_bool() {
        return BOOL(1);
    }
    let ex_style = GetWindowLongW(hwnd, GWL_EXSTYLE) as u32;
    if (ex_style & WS_EX_TOOLWINDOW.0) != 0 {
        return BOOL(1);
    }
    let mut pid = 0u32;
    GetWindowThreadProcessId(hwnd, Some(&mut pid));
    if pid == 0 {
        return BOOL(1);
    }
    let Some(img) = query_process_image(pid) else {
        return BOOL(1);
    };
    let fname = img
        .file_name()
        .map(|n| n.to_string_lossy().to_ascii_lowercase())
        .unwrap_or_default();
    if !ctx.target_names.iter().any(|&t| t == fname) {
        return BOOL(1);
    }

    let mut rect = RECT::default();
    if GetWindowRect(hwnd, &mut rect).is_ok() {
        let w = (rect.right - rect.left) as i64;
        let h = (rect.bottom - rect.top) as i64;
        let area = w.max(0) * h.max(0);
        // Allow minimized windows (small coords) or normal windows >= 200x120.
        if IsIconic(hwnd).as_bool() || (w >= 200 && h >= 120) {
            if ctx.best_hwnd.is_none() || area > ctx.best_area {
                ctx.best_hwnd = Some(hwnd);
                ctx.best_area = area;
            }
        }
    }
    BOOL(1)
}

pub fn focus_app(kind: AppKind) -> Result<(), String> {
    let mut ctx = SearchCtx {
        target_names: target_exe_names(kind),
        best_hwnd: None,
        best_area: 0,
    };
    unsafe {
        let _ = EnumWindows(Some(enum_cb), LPARAM(&mut ctx as *mut SearchCtx as isize));
    }
    let Some(hwnd) = ctx.best_hwnd else {
        return Err(format!("未找到正在运行的 {} 窗口", kind.display_name()));
    };

    unsafe {
        if IsIconic(hwnd).as_bool() {
            let _ = ShowWindow(hwnd, SW_RESTORE);
        } else {
            let _ = ShowWindow(hwnd, SW_SHOW);
        }
        let fg = GetForegroundWindow();
        let cur_tid = GetCurrentThreadId();
        let fg_tid = if !fg.is_invalid() {
            GetWindowThreadProcessId(fg, None)
        } else {
            0
        };
        let attached = fg_tid != 0 && fg_tid != cur_tid && AttachThreadInput(cur_tid, fg_tid, true).as_bool();
        let _ = BringWindowToTop(hwnd);
        let _ = SetForegroundWindow(hwnd);
        if attached {
            let _ = AttachThreadInput(cur_tid, fg_tid, false);
        }
    }
    Ok(())
}

pub fn open_uri(uri: &str) -> Result<(), String> {
    let wide_op: Vec<u16> = std::ffi::OsStr::new("open")
        .encode_wide()
        .chain(std::iter::once(0))
        .collect();
    let wide_uri: Vec<u16> = std::ffi::OsStr::new(uri)
        .encode_wide()
        .chain(std::iter::once(0))
        .collect();
    let res = unsafe {
        ShellExecuteW(
            HWND::default(),
            PCWSTR(wide_op.as_ptr()),
            PCWSTR(wide_uri.as_ptr()),
            PCWSTR::null(),
            PCWSTR::null(),
            SW_SHOW,
        )
    };
    if res.0 as isize <= 32 {
        return Err(format!("ShellExecuteW failed for {uri}: {}", res.0 as isize));
    }
    Ok(())
}

pub fn run_hidden_command(
    program: &Path,
    args: &[&str],
    timeout: Duration,
) -> Result<Vec<u8>, String> {
    let mut child = Command::new(program)
        .args(args)
        .stdin(Stdio::null())
        .stdout(Stdio::piped())
        .stderr(Stdio::null())
        .creation_flags(CREATE_NO_WINDOW)
        .spawn()
        .map_err(|e| format!("spawn {} failed: {e}", program.display()))?;

    let deadline = Instant::now() + timeout;
    loop {
        match child.try_wait() {
            Ok(Some(_status)) => break,
            Ok(None) => {
                if Instant::now() >= deadline {
                    let _ = child.kill();
                    let _ = child.wait();
                    return Err("command timed out".to_string());
                }
                std::thread::sleep(Duration::from_millis(25));
            }
            Err(e) => {
                let _ = child.kill();
                return Err(format!("try_wait failed: {e}"));
            }
        }
    }

    let mut out = Vec::new();
    if let Some(stdout) = child.stdout.take() {
        let _ = stdout.take(4 * 1024 * 1024).read_to_end(&mut out);
    }
    Ok(out)
}

pub fn foreground_app_kind() -> Option<AppKind> {
    let fg = unsafe { GetForegroundWindow() };
    if fg.is_invalid() {
        return None;
    }
    let mut pid = 0u32;
    unsafe {
        GetWindowThreadProcessId(fg, Some(&mut pid));
    }
    if pid == 0 {
        return None;
    }
    let img = query_process_image(pid)?;
    let fname = img
        .file_name()
        .map(|n| n.to_string_lossy().to_ascii_lowercase())?;
    for kind in [
        AppKind::Antigravity,
        AppKind::Codex,
        AppKind::Dsh,
        AppKind::Orca,
        AppKind::ClaudeCode,
    ] {
        if target_exe_names(kind).iter().any(|&n| n == fname) {
            return Some(kind);
        }
    }
    None
}
