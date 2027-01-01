#![cfg_attr(all(target_os = "windows", not(debug_assertions)), windows_subsystem = "windows")]

use pet_core::adapters::codex::CodexAdapter;
use pet_core::adapters::dsh::DshAdapter;
use pet_core::adapters::orca::{open_orca_chat, OrcaAdapter};
use pet_core::{
    bye_line, now_ms, roll_call_line, start_hook_server, startup_greeting, working_y_offset,
    AgentSource, AppConfig, ClickBounce, ClickInteraction, HoverLift, IdleBehavior, JumpTarget,
    Pose, RgbaImageData, RoleId, RoleStateTracker, SpritePack, StatusUpdate,
};
use pet_platform::{AppKind, PlatformServices};
use pet_platform_win::layered_pet::{
    create_pet_hwnd, destroy_pet_hwnd, docked_edge, local_calendar_date, monitor_work_area,
    move_pet_window, register_pet_window_class, resize_pet_window, scale_px, scale_u32,
    set_pet_visible, should_mirror_window, show_pet_context_menu, window_dpi, EdgeSide,
    LayeredSurface, WorkingIndicator, IDM_PET_HIDE, IDM_PET_JUMP_ACTIVE, IDM_PET_JUMP_NATIVE,
    IDM_PET_JUMP_ORCA, IDM_PET_MARK_READ, IDM_PET_REFRESH, TOP_HEADROOM_PX,
};
use pet_platform_win::paths::resolve_assets_dir;
use pet_platform_win::tooltip::TooltipWindow;
use pet_platform_win::tray::{
    show_tray_popup_menu, TrayIcon, TrayStatus, IDM_AUTOSTART, IDM_OPEN_CONFIG, IDM_QUIT,
    IDM_REFRESH, IDM_RESET_POS, IDM_ROLE_BASE, IDM_ROLL_CALL, IDM_TOGGLE_ALL, WM_TRAY_ICON,
};
use pet_platform_win::window_focus::foreground_app_kind;
use pet_platform_win::WinPlatformServices;
use std::cell::RefCell;
use std::collections::HashMap;
use std::os::windows::ffi::OsStrExt;
use std::path::PathBuf;
use std::sync::atomic::{AtomicBool, AtomicU64, Ordering};
use std::sync::mpsc::{self, Receiver};
use std::sync::Arc;
use std::thread;
use std::time::Duration;
use windows::core::{w, PCWSTR};
use windows::Win32::Foundation::{
    GetLastError, ERROR_ALREADY_EXISTS, HWND, LPARAM, LRESULT, POINT, WPARAM,
};
use windows::Win32::System::Console::{AttachConsole, ATTACH_PARENT_PROCESS};
use windows::Win32::System::LibraryLoader::GetModuleHandleW;
use windows::Win32::System::ProcessStatus::{GetProcessMemoryInfo, PROCESS_MEMORY_COUNTERS};
use windows::Win32::System::Threading::{CreateMutexW, GetCurrentProcess};
use windows::Win32::UI::HiDpi::{
    SetProcessDpiAwarenessContext, DPI_AWARENESS_CONTEXT_PER_MONITOR_AWARE_V2,
};
use windows::Win32::UI::Input::KeyboardAndMouse::{
    ReleaseCapture, SetCapture, TrackMouseEvent, TME_LEAVE, TRACKMOUSEEVENT,
};
use windows::Win32::UI::WindowsAndMessaging::{
    CreateWindowExW, DefWindowProcW, DestroyWindow, DispatchMessageW, GetCursorPos, GetMessageW,
    GetWindowLongPtrW, KillTimer, PostMessageW, PostQuitMessage, RegisterClassW, SetTimer,
    SetWindowLongPtrW, TranslateMessage, GWLP_USERDATA, MSG, WM_APP, WM_COMMAND, WM_DESTROY,
    WM_DPICHANGED, WM_LBUTTONDBLCLK, WM_LBUTTONDOWN, WM_LBUTTONUP, WM_MOUSEMOVE, WM_MOUSEWHEEL,
    WM_RBUTTONUP, WM_TIMER, WNDCLASSW,
};

const WM_STATUS_UPDATE: u32 = WM_APP + 1;
const WM_RESIZE_READY: u32 = WM_APP + 2;
const WM_MOUSELEAVE_MSG: u32 = 0x02A3;
const MK_CONTROL_FLAG: usize = 0x0008;
const TIMER_ANIM: usize = 1;
const TIMER_RESIZE_COMMIT: usize = 2;
const TIMER_QUIT_BYE: usize = 3;
const TIMER_FAST_MS: u32 = 16;
const TIMER_BREATHE_MS: u32 = 40;
const TIMER_SLOW_MS: u32 = 500;
const RESIZE_DEBOUNCE_MS: u32 = 240;
const QUIT_BYE_DURATION_MS: u32 = 550;
const CONTROLLER_CLASS: PCWSTR = w!("AgentDesktopPetController");

struct ReactionState {
    pose: Pose,
    message: Option<String>,
    until_ms: u64,
}

type RenderSig = (Pose, u32, u32, i32, bool, bool, Option<WorkingIndicator>);

struct PetRuntime {
    hwnd: HWND,
    dpi: u32,
    pos: (i32, i32),
    surface: LayeredSurface,
    tooltip: Option<TooltipWindow>,
    visible: bool,
    pack: SpritePack,
    tracker: RoleStateTracker,
    bounce: ClickBounce,
    hover: HoverLift,
    idle: IdleBehavior,
    interaction: ClickInteraction,
    hovered: bool,
    tracking_leave: bool,
    dragging: bool,
    drag_moved: bool,
    drag_start_cursor: POINT,
    drag_start_win: (i32, i32),
    reaction: Option<ReactionState>,
    last_render_sig: Option<RenderSig>,
    active_jump: Option<JumpTarget>,
    unread_since_ms: Option<u64>,
    fg_dwell_since_ms: Option<u64>,
    origin_ms: u64,
}

impl PetRuntime {
    fn show_bubble(&mut self, text: &str, logical_size: u32) {
        if let Some(tt) = &mut self.tooltip {
            let phys_w = scale_u32(logical_size, self.dpi) as i32;
            let hr = scale_px(TOP_HEADROOM_PX, self.dpi);
            tt.show(text, self.pos.0 + phys_w / 2, self.pos.1 + hr, self.dpi);
        }
    }

    fn hide_bubble(&mut self) {
        if let Some(tt) = &mut self.tooltip {
            tt.hide();
        }
    }
}

type ResizeBatch = (u64, HashMap<RoleId, (u32, SpritePack)>);

struct AppState {
    services: WinPlatformServices,
    config: AppConfig,
    config_path: PathBuf,
    assets_dir: PathBuf,
    controller_hwnd: HWND,
    tray: Option<TrayIcon>,
    pets: HashMap<RoleId, PetRuntime>,
    rx: Receiver<StatusUpdate>,
    resize_tx: mpsc::Sender<ResizeBatch>,
    resize_rx: Receiver<ResizeBatch>,
    resize_gen: Arc<AtomicU64>,
    force_refresh_flag: Arc<AtomicBool>,
    timer_ms: u32,
    started_at_ms: u64,
    last_fg_check_ms: u64,
    quitting_at_ms: Option<u64>,
}

thread_local! {
    static APP: RefCell<Option<AppState>> = const { RefCell::new(None) };
}

fn main() {
    let args: Vec<String> = std::env::args().collect();
    if args.iter().any(|a| a == "--smoke-test" || a == "--health-check") {
        unsafe {
            let _ = AttachConsole(ATTACH_PARENT_PROCESS);
        }
        let code = run_smoke_test();
        std::process::exit(code);
    }

    unsafe {
        let _ = SetProcessDpiAwarenessContext(DPI_AWARENESS_CONTEXT_PER_MONITOR_AWARE_V2);
    }

    let mutex_name = to_wide("Local\\AgentDesktopPet_SingleInstance");
    let _mutex = unsafe { CreateMutexW(None, true, PCWSTR(mutex_name.as_ptr())) };
    if unsafe { GetLastError() } == ERROR_ALREADY_EXISTS {
        return;
    }

    if let Err(err) = run_app() {
        eprintln!("agent-desktop-pet error: {err}");
        std::process::exit(1);
    }
}

fn run_smoke_test() -> i32 {
    let services = WinPlatformServices;
    let paths = services.paths();
    let config_path = AppConfig::resolve_path(&paths.config_dir);
    let config = AppConfig::load_or_default(&config_path);
    let assets_dir = resolve_assets_dir();

    let mut total_sprites = 0usize;
    let mut sprite_errors = Vec::new();
    for role in RoleId::ALL {
        match SpritePack::verify_assets_on_disk(&assets_dir, role) {
            Ok(count) => {
                total_sprites += count;
                // Decode only Idle per role to verify WebP decoding while keeping RSS low.
                let mut pack = SpritePack::new_lazy(assets_dir.clone(), role, config.pet_size);
                if pack.frame_or_load(Pose::Idle).is_none() {
                    sprite_errors.push(format!("failed to decode idle sprite for {}", role.key()));
                }
            }
            Err(e) => sprite_errors.push(e),
        }
    }

    let tray_icon_ok = RgbaImageData::load_centered_icon(&assets_dir.join("tray-icon.webp"), 32).is_ok();
    let (tx, _rx) = mpsc::channel();
    let hook_ok = start_hook_server(0, tx).ok().map(|h| h.port);

    let report = serde_json::json!({
        "ok": sprite_errors.is_empty() && tray_icon_ok && hook_ok.is_some(),
        "assets_dir": assets_dir.to_string_lossy(),
        "loaded_sprites": total_sprites,
        "tray_icon_ok": tray_icon_ok,
        "sprite_errors": sprite_errors,
        "ephemeral_hook_port": hook_ok,
        "orca_cli": services.orca_cli_path().map(|p| p.to_string_lossy().to_string()),
        "detected_apps": {
            "orca": services.detect_app(AppKind::Orca).is_some(),
            "antigravity": services.detect_app(AppKind::Antigravity).is_some(),
            "codex": services.detect_app(AppKind::Codex).is_some(),
            "dsh": services.detect_app(AppKind::Dsh).is_some(),
        },
        "memory_rss_mb": process_rss_mb(),
    });

    println!(
        "{}",
        serde_json::to_string_pretty(&report).unwrap_or_default()
    );
    if sprite_errors.is_empty() && tray_icon_ok && hook_ok.is_some() {
        0
    } else {
        1
    }
}

fn process_rss_mb() -> f64 {
    unsafe {
        let mut pmc = PROCESS_MEMORY_COUNTERS::default();
        pmc.cb = std::mem::size_of::<PROCESS_MEMORY_COUNTERS>() as u32;
        if GetProcessMemoryInfo(GetCurrentProcess(), &mut pmc, pmc.cb).is_ok() {
            ((pmc.WorkingSetSize as f64) / (1024.0 * 1024.0) * 10.0).round() / 10.0
        } else {
            0.0
        }
    }
}

fn run_app() -> Result<(), String> {
    let services = WinPlatformServices;
    let paths = services.paths();
    let config_path = AppConfig::resolve_path(&paths.config_dir);
    AppConfig::ensure_user_config(&config_path);
    let config = AppConfig::load_or_default(&config_path);
    let assets_dir = resolve_assets_dir();

    register_controller_class();
    register_pet_window_class(Some(pet_wnd_proc));

    let controller_hwnd = create_controller_window()?;

    let (tx, rx) = mpsc::channel::<StatusUpdate>();
    let (resize_tx, resize_rx) = mpsc::channel::<ResizeBatch>();
    let resize_gen = Arc::new(AtomicU64::new(0));
    let dsh_hook_seen = Arc::new(AtomicU64::new(0));
    let force_refresh_flag = Arc::new(AtomicBool::new(false));
    let stop_flag = Arc::new(AtomicBool::new(false));

    let (hook_tx, hook_rx) = mpsc::channel::<StatusUpdate>();
    let _hook_server = if config.enable_hooks {
        match start_hook_server(config.hook_port, hook_tx) {
            Ok(handle) => Some(handle),
            Err(e) => {
                eprintln!("hook server skipped: {e}");
                None
            }
        }
    } else {
        None
    };

    let relay_tx = tx.clone();
    let relay_hwnd = controller_hwnd.0 as isize;
    let dsh_seen_clone = dsh_hook_seen.clone();
    thread::Builder::new()
        .name("pet-hook-relay".into())
        .spawn(move || {
            for upd in hook_rx {
                if upd.source == AgentSource::Dsh {
                    dsh_seen_clone.store(upd.timestamp_ms, Ordering::Relaxed);
                }
                if relay_tx.send(upd).is_ok() {
                    unsafe {
                        let _ = PostMessageW(
                            HWND(relay_hwnd as _),
                            WM_STATUS_UPDATE,
                            WPARAM(0),
                            LPARAM(0),
                        );
                    }
                }
            }
        })
        .ok();

    let poll_tx = tx;
    let poll_hwnd = controller_hwnd.0 as isize;
    let poll_cfg = config.clone();
    let poll_stop = stop_flag.clone();
    let poll_refresh = force_refresh_flag.clone();
    thread::Builder::new()
        .name("pet-poller".into())
        .spawn(move || {
            let poll_services = WinPlatformServices;
            let mut orca = OrcaAdapter::default();
            let mut codex = CodexAdapter::default();
            let mut dsh = DshAdapter::default();
            let interval = Duration::from_millis(poll_cfg.poll_interval_ms);

            while !poll_stop.load(Ordering::Relaxed) {
                if poll_refresh.swap(false, Ordering::SeqCst) {
                    orca.force_refresh();
                    codex.force_refresh();
                }
                let seen = dsh_hook_seen.load(Ordering::Relaxed);
                if seen > 0 {
                    dsh.mark_hook_event(seen);
                }

                let mut batch = orca.poll(&poll_services, &poll_cfg);
                batch.extend(codex.poll(&poll_services, &poll_cfg));
                batch.extend(dsh.poll(&poll_services, &poll_cfg));

                let mut sent_any = false;
                for upd in batch {
                    if poll_tx.send(upd).is_ok() {
                        sent_any = true;
                    }
                }
                if sent_any {
                    unsafe {
                        let _ = PostMessageW(
                            HWND(poll_hwnd as _),
                            WM_STATUS_UPDATE,
                            WPARAM(0),
                            LPARAM(0),
                        );
                    }
                }

                let steps = (interval.as_millis() / 100).max(1) as usize;
                for _ in 0..steps {
                    if poll_stop.load(Ordering::Relaxed) || poll_refresh.load(Ordering::SeqCst) {
                        break;
                    }
                    thread::sleep(Duration::from_millis(100));
                }
            }
        })
        .map_err(|e| format!("spawn poller failed: {e}"))?;

    let mut pets = HashMap::new();
    let start_ms = now_ms();
    let slots = role_slot_map(&config);
    // Time-of-day or festival startup greeting.
    let (greet_pose, greet_msg) = startup_greeting(local_calendar_date());
    let mut first_greet_bubble: Option<(RoleId, String)> = None;
    let mut visible_targets: Vec<(RoleId, u32)> = Vec::new();
    for (default_idx, &role) in RoleId::ALL.iter().enumerate() {
        let rc = config.role_config(role);
        let slot = slots.get(&role).copied().unwrap_or(default_idx as i32);
        let (dx_init, dy_init) = default_pet_position(
            controller_hwnd,
            config.pet_size,
            TOP_HEADROOM_PX,
            slot,
        );
        let init_x = rc.x.unwrap_or(dx_init);
        let init_y = rc.y.unwrap_or(dy_init);

        let hwnd = create_pet_hwnd(role, init_x, init_y, config.pet_size, TOP_HEADROOM_PX)?;
        let dpi = window_dpi(hwnd);
        let phys_size = scale_u32(config.pet_size, dpi);
        let headroom = scale_px(TOP_HEADROOM_PX, dpi);
        let (x, y) = if rc.x.is_some() && rc.y.is_some() {
            clamp_to_monitor(hwnd, init_x, init_y, phys_size, headroom)
        } else {
            default_pet_position(hwnd, phys_size, headroom, slot)
        };
        resize_pet_window(hwnd, x, y, phys_size, headroom);

        let effective_visible = !config.all_hidden && rc.visible;
        let pack = SpritePack::new_lazy(assets_dir.clone(), role, phys_size);
        let reaction = if effective_visible {
            visible_targets.push((role, phys_size));
            if first_greet_bubble.is_none() {
                first_greet_bubble = Some((role, greet_msg.to_string()));
            }
            Some(ReactionState {
                pose: greet_pose,
                message: Some(greet_msg.to_string()),
                until_ms: start_ms + 3_800,
            })
        } else {
            None
        };
        unsafe {
            SetWindowLongPtrW(hwnd, GWLP_USERDATA, default_idx as isize);
        }

        pets.insert(
            role,
            PetRuntime {
                hwnd,
                dpi,
                pos: (x, y),
                surface: LayeredSurface::default(),
                tooltip: TooltipWindow::create().ok(),
                visible: effective_visible,
                pack,
                tracker: RoleStateTracker::new(role),
                bounce: ClickBounce::default(),
                hover: HoverLift::default(),
                idle: IdleBehavior::new(role, default_idx as u64 + 1, start_ms),
                interaction: ClickInteraction::new(default_idx as u64 + 1, start_ms),
                hovered: false,
                tracking_leave: false,
                dragging: false,
                drag_moved: false,
                drag_start_cursor: POINT::default(),
                drag_start_win: (x, y),
                reaction,
                last_render_sig: None,
                active_jump: Some(JumpTarget::NativeApp(role.primary_native_app())),
                unread_since_ms: None,
                fg_dwell_since_ms: None,
                origin_ms: start_ms,
            },
        );
    }

    // Decode only the visible startup frames (greet_pose) and tray icon in parallel.
    let tray_custom = thread::scope(|s| {
        let tray_path = assets_dir.join("tray-icon.webp");
        let tray_handle = s.spawn(move || RgbaImageData::load_centered_icon(&tray_path, 32).ok());
        let pack_handles: Vec<_> = visible_targets
            .into_iter()
            .map(|(role, phys_size)| {
                let dir = assets_dir.clone();
                s.spawn(move || {
                    let mut pack = SpritePack::new_lazy(dir, role, phys_size);
                    let _ = pack.frame_or_load(greet_pose);
                    (role, pack)
                })
            })
            .collect();

        for h in pack_handles {
            if let Ok((role, pack)) = h.join() {
                if let Some(pet) = pets.get_mut(&role) {
                    pet.pack = pack;
                }
            }
        }
        tray_handle.join().ok().flatten()
    });
    let tray_fallback = if tray_custom.is_none()
        && pets
            .get(&RoleId::Gpt)
            .and_then(|p| p.pack.frame(Pose::Idle))
            .is_none()
    {
        let mut mini = SpritePack::new_lazy(assets_dir.clone(), RoleId::Gpt, 32);
        mini.frame_or_load(Pose::Idle).cloned()
    } else {
        None
    };
    let tray_sprite = tray_custom
        .as_ref()
        .or_else(|| pets.get(&RoleId::Gpt).and_then(|p| p.pack.frame(Pose::Idle)))
        .or(tray_fallback.as_ref());
    let tray = TrayIcon::create(controller_hwnd, "Agent Desktop Pet", tray_sprite).ok();

    APP.with(|cell| {
        *cell.borrow_mut() = Some(AppState {
            services,
            config,
            config_path,
            assets_dir,
            controller_hwnd,
            tray,
            pets,
            rx,
            resize_tx,
            resize_rx,
            resize_gen,
            force_refresh_flag,
            timer_ms: 0,
            started_at_ms: start_ms,
            last_fg_check_ms: 0,
            quitting_at_ms: None,
        });
    });

    APP.with(|cell| {
        if let Ok(mut guard) = cell.try_borrow_mut() {
            if let Some(state) = guard.as_mut() {
                let logical_size = state.config.pet_size;
                render_all(state, true);
                for pet in state.pets.values() {
                    if pet.visible {
                        set_pet_visible(pet.hwnd, true);
                    }
                }
                if let Some((role, msg)) = first_greet_bubble {
                    if let Some(pet) = state.pets.get_mut(&role) {
                        pet.show_bubble(&msg, logical_size);
                    }
                }
                sync_timer(state);
            }
        }
    });

    unsafe {
        let mut msg = MSG::default();
        while GetMessageW(&mut msg, HWND::default(), 0, 0).as_bool() {
            let _ = TranslateMessage(&msg);
            DispatchMessageW(&msg);
        }
    }

    stop_flag.store(true, Ordering::SeqCst);
    APP.with(|cell| {
        if let Ok(mut guard) = cell.try_borrow_mut() {
            if let Some(state) = guard.take() {
                for pet in state.pets.into_values() {
                    destroy_pet_hwnd(pet.hwnd);
                }
                unsafe {
                    let _ = DestroyWindow(state.controller_hwnd);
                }
            }
        }
    });
    Ok(())
}

fn clamp_to_monitor(hwnd: HWND, x: i32, y: i32, phys_size: u32, headroom: i32) -> (i32, i32) {
    let (mon_left, mon_top, mon_w, mon_h) = monitor_work_area(hwnd);
    let win_w = phys_size as i32;
    let win_h = phys_size as i32 + headroom;
    let nx = x.clamp(mon_left, (mon_left + mon_w - win_w).max(mon_left));
    let ny = y.clamp(mon_top, (mon_top + mon_h - win_h).max(mon_top));
    (nx, ny)
}

fn role_slot_map(config: &AppConfig) -> HashMap<RoleId, i32> {
    let mut map = HashMap::new();
    let mut next_slot = 0i32;
    for &role in &RoleId::ALL {
        if config.role_config(role).visible {
            map.insert(role, next_slot);
            next_slot += 1;
        }
    }
    for &role in &RoleId::ALL {
        if !config.role_config(role).visible {
            map.insert(role, next_slot);
            next_slot += 1;
        }
    }
    map
}

fn default_pet_position(ref_hwnd: HWND, phys_size: u32, headroom: i32, slot: i32) -> (i32, i32) {
    let (left, top, width, height) = monitor_work_area(ref_hwnd);
    let step = phys_size as i32 + scale_px(12, window_dpi(ref_hwnd));
    let margin = scale_px(16, window_dpi(ref_hwnd));
    let x = left + width - step * (slot + 1) - margin;
    let y = top + height - (phys_size as i32 + headroom) - margin;
    clamp_to_monitor(ref_hwnd, x, y, phys_size, headroom)
}

fn index_to_role(idx: usize) -> Option<RoleId> {
    RoleId::ALL.get(idx).copied()
}

fn compute_tray_status(pets: &HashMap<RoleId, PetRuntime>, now: u64) -> TrayStatus {
    let mut best_rank = 0u8;
    let mut best_status = TrayStatus::Idle;
    for pet in pets.values() {
        let pres = pet.tracker.present(now);
        let (rank, status) = match pres.pose {
            Pose::Oops => (4, TrayStatus::Failed),
            Pose::Asking => (3, TrayStatus::Waiting),
            p if p.is_working() => (2, TrayStatus::Working),
            Pose::Happy | Pose::Proud | Pose::Update => (1, TrayStatus::UnreadDone),
            _ if pres.unread => (1, TrayStatus::UnreadDone),
            _ => (0, TrayStatus::Idle),
        };
        if rank > best_rank {
            best_rank = rank;
            best_status = status;
        }
    }
    best_status
}

fn sync_tray_status(state: &mut AppState, now: u64) {
    let status = compute_tray_status(&state.pets, now);
    if let Some(tray) = &mut state.tray {
        tray.set_status(status);
    }
}

fn render_all(state: &mut AppState, force: bool) {
    let now = now_ms();
    let logical_size = state.config.pet_size;
    let quitting = state.quitting_at_ms.is_some();
    for pet in state.pets.values_mut() {
        if !pet.visible {
            continue;
        }
        let expired = render_one(pet, now, logical_size, quitting, force);
        if expired && !pet.hovered {
            pet.hide_bubble();
        }
    }
    sync_tray_status(state, now);
}

/// Returns `true` if a reaction with a dialogue bubble just expired.
fn render_one(
    pet: &mut PetRuntime,
    now: u64,
    logical_size: u32,
    quitting: bool,
    force: bool,
) -> bool {
    let mut bubble_expired = false;
    if let Some(ref rx) = pet.reaction {
        if now >= rx.until_ms {
            bubble_expired = rx.message.is_some();
            pet.reaction = None;
        }
    }

    let pres = pet.tracker.present(now);
    pet.active_jump = pres.jump_target;

    let phys_size = scale_u32(logical_size, pet.dpi);
    let headroom = scale_px(TOP_HEADROOM_PX, pet.dpi);
    let edge = docked_edge(pet.hwnd, pet.pos.0, phys_size as i32);
    let sulking = pet.interaction.is_sulking(now);

    let calm_idle = !quitting
        && !pet.dragging
        && pet.reaction.is_none()
        && !pres.is_working
        && pres.pose == Pose::Idle
        && !pres.unread
        && !sulking
        && edge.is_none()
        && !pet.hovered;

    let (pose, logical_y_off) = if quitting {
        pet.idle.interrupt(now);
        (Pose::Bye, pet.hover.y_offset(now) + pet.bounce.y_offset(now))
    } else if pet.dragging {
        pet.idle.interrupt(now);
        (Pose::Running, pet.hover.y_offset(now) + pet.bounce.y_offset(now))
    } else if calm_idle {
        let idle_frame = pet.idle.tick(now);
        let pose = idle_frame.pose_override.unwrap_or(Pose::Idle);
        let y_off = idle_frame.y_offset + pet.hover.y_offset(now) + pet.bounce.y_offset(now);
        (pose, y_off)
    } else {
        pet.idle.interrupt(now);
        let pose = if let Some(ref rx) = pet.reaction {
            rx.pose
        } else if pres.is_working || pres.pose != Pose::Idle || pres.unread {
            pres.pose
        } else if sulking {
            Pose::Sulk
        } else if let Some(side) = edge {
            match (side, pet.hovered) {
                (EdgeSide::Left, true) => Pose::EdgeLeftPeek,
                (EdgeSide::Left, false) => Pose::EdgeLeft,
                (EdgeSide::Right, true) => Pose::EdgeRightPeek,
                (EdgeSide::Right, false) => Pose::EdgeRight,
            }
        } else if pet.hovered {
            Pose::Listening
        } else {
            Pose::Idle
        };
        let work_bob = if pres.is_working {
            working_y_offset(pres.pose, now, pet.origin_ms)
        } else {
            0
        };
        let y_off = work_bob + pet.hover.y_offset(now) + pet.bounce.y_offset(now);
        (pose, y_off)
    };

    let working_indicator = if pres.is_working && !pet.dragging && !quitting {
        let color = pres.pose.spinner_color().unwrap_or((0x38, 0xBD, 0xF8));
        let phase = ((now / 50) % 24) as u8;
        Some(WorkingIndicator { color, phase })
    } else {
        None
    };

    let y_off_phys = scale_px(logical_y_off, pet.dpi);
    let mirror = if pose.is_edge_pose() {
        false
    } else {
        should_mirror_window(pet.hwnd, pet.pos.0, phys_size as i32)
    };
    let sig = (
        pose,
        phys_size,
        pet.dpi,
        y_off_phys,
        mirror,
        pres.unread,
        working_indicator,
    );
    if force || pet.last_render_sig != Some(sig) {
        if let Some(frame) = pet.pack.frame_or_load(pose) {
            pet.surface.render(
                pet.hwnd,
                frame,
                phys_size,
                headroom,
                pet.dpi,
                y_off_phys,
                mirror,
                pres.unread,
                working_indicator,
                pet.pos,
            );
        }
        pet.last_render_sig = Some(sig);
    }

    bubble_expired
}

fn sync_foreground_auto_read(state: &mut AppState, now: u64) {
    // Zero Win32 overhead when no pet has an unread completion badge.
    if !state.pets.values().any(|p| p.tracker.has_unread()) {
        for pet in state.pets.values_mut() {
            pet.unread_since_ms = None;
            pet.fg_dwell_since_ms = None;
        }
        return;
    }

    if now.saturating_sub(state.last_fg_check_ms) < 500 {
        return;
    }
    state.last_fg_check_ms = now;

    let fg = foreground_app_kind();
    let mut changed = false;
    for (&role, pet) in state.pets.iter_mut() {
        if !pet.tracker.has_unread() {
            pet.unread_since_ms = None;
            pet.fg_dwell_since_ms = None;
            continue;
        }
        let unread_at = *pet.unread_since_ms.get_or_insert(now);
        let pres = pet.tracker.present(now);
        let target_app = pres
            .active_source
            .map(|s| s.app_kind())
            .unwrap_or_else(|| role.primary_native_app());

        if fg == Some(target_app) {
            let dwell_start = *pet.fg_dwell_since_ms.get_or_insert(now);
            // If already in the app when completion arrived, let the 2.8s celebration finish first.
            let threshold_ms = if dwell_start <= unread_at + 600 {
                3_000
            } else {
                1_500
            };
            if now.saturating_sub(dwell_start) >= threshold_ms {
                pet.tracker.acknowledge_unread();
                pet.unread_since_ms = None;
                pet.fg_dwell_since_ms = None;
                pet.last_render_sig = None;
                changed = true;
            }
        } else {
            pet.fg_dwell_since_ms = None;
        }
    }

    if changed {
        render_all(state, false);
    }
}

fn sync_timer(state: &mut AppState) {
    let now = now_ms();
    let any_visible = state.pets.values().any(|p| p.visible);
    let needs_fast = state.pets.values().any(|p| {
        if !p.visible {
            return false;
        }
        p.bounce.is_active(now)
            || p.hover.is_animating()
            || p.idle.is_active_motion()
            || p.reaction.is_some()
    });

    let desired_ms = if needs_fast {
        TIMER_FAST_MS
    } else if any_visible {
        TIMER_BREATHE_MS
    } else {
        TIMER_SLOW_MS
    };

    if state.timer_ms != desired_ms {
        unsafe {
            if state.timer_ms != 0 {
                let _ = KillTimer(state.controller_hwnd, TIMER_ANIM);
            }
            let _ = SetTimer(state.controller_hwnd, TIMER_ANIM, desired_ms, None);
        }
        state.timer_ms = desired_ms;
    }
}

fn schedule_resize_commit(state: &AppState) {
    state.resize_gen.fetch_add(1, Ordering::SeqCst);
    unsafe {
        let _ = SetTimer(
            state.controller_hwnd,
            TIMER_RESIZE_COMMIT,
            RESIZE_DEBOUNCE_MS,
            None,
        );
    }
}

/// Stage 1 of two-stage smooth resize: adjust logical `pet_size` and preview immediately
/// with fast in-memory bilinear scaling per pet's monitor DPI (zero disk IO).
fn apply_pet_size_fast(state: &mut AppState, raw_logical_size: u32) {
    let new_logical = raw_logical_size.clamp(64, 300);
    if new_logical == state.config.pet_size {
        return;
    }
    let old_logical = state.config.pet_size;
    state.config.pet_size = new_logical;

    for &role in &RoleId::ALL {
        if let Some(pet) = state.pets.get_mut(&role) {
            let old_phys = scale_u32(old_logical, pet.dpi) as i32;
            let new_phys = scale_u32(new_logical, pet.dpi) as i32;
            let headroom = scale_px(TOP_HEADROOM_PX, pet.dpi);
            let (nx, ny) = clamp_to_monitor(
                pet.hwnd,
                pet.pos.0 + (old_phys - new_phys) / 2,
                pet.pos.1 + (old_phys - new_phys),
                new_phys as u32,
                headroom,
            );
            pet.pos = (nx, ny);
            resize_pet_window(pet.hwnd, nx, ny, new_phys as u32, headroom);
            pet.last_render_sig = None;
            state.config.role_config_mut(role).x = Some(nx);
            state.config.role_config_mut(role).y = Some(ny);
        }
    }

    render_all(state, true);
    schedule_resize_commit(state);
}

/// Stage 2: save config once and reload crisp CatmullRom sprites per pet's own monitor DPI.
fn commit_resize_reload(state: &mut AppState) {
    unsafe {
        let _ = KillTimer(state.controller_hwnd, TIMER_RESIZE_COMMIT);
    }
    save_config(state);

    let logical_size = state.config.pet_size;
    let mut targets: Vec<(RoleId, u32, Vec<Pose>)> = Vec::new();
    for (&role, pet) in state.pets.iter_mut() {
        let phys_size = scale_u32(logical_size, pet.dpi);
        if pet.visible {
            let mut poses = pet.pack.loaded_poses();
            if poses.is_empty() {
                poses.push(Pose::Idle);
            }
            targets.push((role, phys_size, poses));
        } else {
            // Hidden pets stay at zero decoded bitmap memory.
            pet.pack = SpritePack::new_lazy(state.assets_dir.clone(), role, phys_size);
        }
    }
    if targets.is_empty() {
        return;
    }
    let gen = state.resize_gen.load(Ordering::SeqCst);
    let assets_dir = state.assets_dir.clone();
    let tx = state.resize_tx.clone();
    let hwnd_raw = state.controller_hwnd.0 as isize;
    let active_gen = state.resize_gen.clone();

    thread::Builder::new()
        .name("pet-resize-loader".into())
        .spawn(move || {
            let mut packs = HashMap::new();
            for (role, phys_size, poses) in targets {
                if active_gen.load(Ordering::SeqCst) != gen {
                    return;
                }
                let pack = SpritePack::load_selected(&assets_dir, role, phys_size, &poses);
                packs.insert(role, (phys_size, pack));
            }
            if active_gen.load(Ordering::SeqCst) != gen {
                return;
            }
            if tx.send((gen, packs)).is_ok() {
                unsafe {
                    let _ = PostMessageW(
                        HWND(hwnd_raw as _),
                        WM_RESIZE_READY,
                        WPARAM(0),
                        LPARAM(0),
                    );
                }
            }
        })
        .ok();
}

fn hide_bubble_if_owner(state: &mut AppState, role: RoleId) {
    if let Some(pet) = state.pets.get_mut(&role) {
        pet.hide_bubble();
    }
}

fn trigger_jump(state: &mut AppState, role: RoleId, mode: JumpMode) {
    let target = match mode {
        JumpMode::Active => state
            .pets
            .get(&role)
            .and_then(|p| p.active_jump.clone())
            .unwrap_or_else(|| JumpTarget::NativeApp(role.primary_native_app())),
        JumpMode::Orca => state
            .pets
            .get(&role)
            .and_then(|p| {
                let now = now_ms();
                p.tracker
                    .preferred_jump_target(now)
                    .filter(|t| matches!(t, JumpTarget::OrcaChat { .. }))
            })
            .unwrap_or(JumpTarget::NativeApp(AppKind::Orca)),
        JumpMode::Native => JumpTarget::NativeApp(role.primary_native_app()),
    };

    hide_bubble_if_owner(state, role);
    let now = now_ms();
    if let Some(pet) = state.pets.get_mut(&role) {
        pet.tracker.acknowledge_unread();
        pet.idle.interrupt(now);
        pet.reaction = Some(ReactionState {
            pose: Pose::Reading,
            message: None,
            until_ms: now + 650,
        });
        pet.last_render_sig = None;
    }
    sync_tray_status(state, now);
    sync_timer(state);

    let cfg = state.config.clone();
    thread::spawn(move || {
        let svc = WinPlatformServices;
        match target {
            JumpTarget::OrcaChat {
                bot_id,
                session_id,
            } => {
                let _ = open_orca_chat(&svc, &cfg, &bot_id, &session_id);
            }
            JumpTarget::CodexThread { thread_id } => {
                let uri = format!("codex://threads/{thread_id}");
                if svc.open_uri(&uri).is_err() {
                    let _ = svc.focus_app(AppKind::Codex);
                }
            }
            JumpTarget::NativeApp(kind) => {
                let _ = svc.focus_app(kind);
            }
        }
    });
}

enum JumpMode {
    Active,
    Orca,
    Native,
}

fn save_config(state: &AppState) {
    let _ = state.config.save(&state.config_path);
}

fn handle_tray_command(state: &mut AppState, cmd: usize) {
    if (IDM_ROLE_BASE..IDM_ROLE_BASE + 4).contains(&cmd) {
        if let Some(role) = index_to_role(cmd - IDM_ROLE_BASE) {
            let now = now_ms();
            let logical_size = state.config.pet_size;
            let next_cfg_vis = !state.config.role_config(role).visible;
            state.config.role_config_mut(role).visible = next_cfg_vis;
            let effective_vis = !state.config.all_hidden && next_cfg_vis;
            if !effective_vis {
                hide_bubble_if_owner(state, role);
            }
            if let Some(pet) = state.pets.get_mut(&role) {
                pet.visible = effective_vis;
                set_pet_visible(pet.hwnd, effective_vis);
                if effective_vis {
                    render_one(pet, now, logical_size, false, true);
                } else {
                    pet.idle.interrupt(now);
                    pet.pack.clear();
                    pet.surface.release();
                    pet.last_render_sig = None;
                }
            }
            save_config(state);
            sync_tray_status(state, now);
            sync_timer(state);
        }
        return;
    }

    match cmd {
        IDM_TOGGLE_ALL => {
            state.config.all_hidden = !state.config.all_hidden;
            let now = now_ms();
            let logical_size = state.config.pet_size;
            if state.config.all_hidden {
                for pet in state.pets.values_mut() {
                    pet.hide_bubble();
                    pet.visible = false;
                    set_pet_visible(pet.hwnd, false);
                    pet.idle.interrupt(now);
                    pet.pack.clear();
                    pet.surface.release();
                    pet.last_render_sig = None;
                }
            } else {
                for &role in &RoleId::ALL {
                    if state.config.role_config(role).visible {
                        if let Some(pet) = state.pets.get_mut(&role) {
                            pet.visible = true;
                            set_pet_visible(pet.hwnd, true);
                            render_one(pet, now, logical_size, false, true);
                        }
                    }
                }
            }
            save_config(state);
            sync_tray_status(state, now);
            sync_timer(state);
        }
        IDM_ROLL_CALL => {
            let now = now_ms();
            let logical_size = state.config.pet_size;
            for &role in &RoleId::ALL {
                if let Some(pet) = state.pets.get_mut(&role) {
                    if !pet.visible {
                        continue;
                    }
                    let line = roll_call_line(role);
                    pet.bounce.trigger(now);
                    pet.idle.interrupt(now);
                    pet.reaction = Some(ReactionState {
                        pose: Pose::RollCall,
                        message: Some(line.to_string()),
                        until_ms: now + 3_200,
                    });
                    pet.last_render_sig = None;
                }
            }
            // Render updated RollCall sprites first, then raise every visible pet's bubble above them.
            render_all(state, true);
            for &role in &RoleId::ALL {
                if let Some(pet) = state.pets.get_mut(&role) {
                    if pet.visible {
                        pet.show_bubble(roll_call_line(role), logical_size);
                    }
                }
            }
            sync_timer(state);
        }
        IDM_RESET_POS => {
            let logical_size = state.config.pet_size;
            let ref_hwnd = state.controller_hwnd;
            let slots = role_slot_map(&state.config);
            for (idx, &role) in RoleId::ALL.iter().enumerate() {
                if let Some(pet) = state.pets.get_mut(&role) {
                    let slot = slots.get(&role).copied().unwrap_or(idx as i32);
                    let ref_dpi = window_dpi(ref_hwnd);
                    let phys_size = scale_u32(logical_size, ref_dpi);
                    let headroom = scale_px(TOP_HEADROOM_PX, ref_dpi);
                    let (x, y) = default_pet_position(ref_hwnd, phys_size, headroom, slot);
                    pet.pos = (x, y);
                    move_pet_window(pet.hwnd, x, y);
                    let new_dpi = window_dpi(pet.hwnd);
                    pet.dpi = new_dpi;
                    let np = scale_u32(logical_size, new_dpi);
                    let nh = scale_px(TOP_HEADROOM_PX, new_dpi);
                    resize_pet_window(pet.hwnd, x, y, np, nh);
                    pet.last_render_sig = None;
                    state.config.role_config_mut(role).x = Some(x);
                    state.config.role_config_mut(role).y = Some(y);
                }
            }
            render_all(state, true);
            schedule_resize_commit(state);
            sync_timer(state);
        }
        IDM_REFRESH => {
            state.force_refresh_flag.store(true, Ordering::SeqCst);
        }
        IDM_OPEN_CONFIG => {
            if !state.config_path.exists() {
                save_config(state);
            }
            let dir = state
                .config_path
                .parent()
                .unwrap_or(std::path::Path::new("."));
            let _ = std::fs::create_dir_all(dir);
            let _ = state.services.open_uri(&dir.to_string_lossy());
        }
        IDM_AUTOSTART => {
            let next = !state.services.is_autostart_enabled();
            let _ = state.services.set_autostart(next);
        }
        IDM_QUIT => {
            let any_visible = state.pets.values().any(|p| p.visible);
            if !any_visible || state.quitting_at_ms.is_some() {
                unsafe {
                    PostQuitMessage(0);
                }
                return;
            }
            let now = now_ms();
            let logical_size = state.config.pet_size;
            state.quitting_at_ms = Some(now);
            for &role in &RoleId::ALL {
                if let Some(pet) = state.pets.get_mut(&role) {
                    if !pet.visible {
                        continue;
                    }
                    let line = bye_line(role);
                    pet.idle.interrupt(now);
                    pet.reaction = Some(ReactionState {
                        pose: Pose::Bye,
                        message: Some(line.to_string()),
                        until_ms: now + QUIT_BYE_DURATION_MS as u64 + 500,
                    });
                    pet.last_render_sig = None;
                }
            }
            render_all(state, true);
            for &role in &RoleId::ALL {
                if let Some(pet) = state.pets.get_mut(&role) {
                    if pet.visible {
                        pet.show_bubble(bye_line(role), logical_size);
                    }
                }
            }
            unsafe {
                let _ = SetTimer(
                    state.controller_hwnd,
                    TIMER_QUIT_BYE,
                    QUIT_BYE_DURATION_MS,
                    None,
                );
            }
        }
        _ => {}
    }
}

fn handle_pet_command(state: &mut AppState, role: RoleId, cmd: usize) {
    let logical_size = state.config.pet_size;
    match cmd {
        IDM_PET_JUMP_ACTIVE => trigger_jump(state, role, JumpMode::Active),
        IDM_PET_JUMP_ORCA => trigger_jump(state, role, JumpMode::Orca),
        IDM_PET_JUMP_NATIVE => trigger_jump(state, role, JumpMode::Native),
        IDM_PET_MARK_READ => {
            let now = now_ms();
            if let Some(pet) = state.pets.get_mut(&role) {
                pet.tracker.acknowledge_unread();
                render_one(pet, now, logical_size, false, true);
            }
            sync_tray_status(state, now);
        }
        IDM_PET_REFRESH => {
            state.force_refresh_flag.store(true, Ordering::SeqCst);
        }
        IDM_PET_HIDE => {
            hide_bubble_if_owner(state, role);
            state.config.role_config_mut(role).visible = false;
            if let Some(pet) = state.pets.get_mut(&role) {
                pet.visible = false;
                pet.idle.interrupt(now_ms());
                pet.pack.clear();
                pet.surface.release();
                pet.last_render_sig = None;
                set_pet_visible(pet.hwnd, false);
            }
            save_config(state);
            sync_timer(state);
        }
        _ => {}
    }
}

fn register_controller_class() {
    unsafe {
        let hinst = GetModuleHandleW(None).unwrap_or_default();
        let wc = WNDCLASSW {
            lpfnWndProc: Some(controller_wnd_proc),
            hInstance: hinst.into(),
            lpszClassName: CONTROLLER_CLASS,
            ..Default::default()
        };
        let _ = RegisterClassW(&wc);
    }
}

fn create_controller_window() -> Result<HWND, String> {
    unsafe {
        let hinst = GetModuleHandleW(None).unwrap_or_default();
        CreateWindowExW(
            Default::default(),
            CONTROLLER_CLASS,
            w!("AgentDesktopPetController"),
            Default::default(),
            0,
            0,
            0,
            0,
            HWND::default(),
            None,
            hinst,
            None,
        )
        .map_err(|e| format!("create controller window failed: {e}"))
    }
}

unsafe extern "system" fn controller_wnd_proc(
    hwnd: HWND,
    msg: u32,
    wparam: WPARAM,
    lparam: LPARAM,
) -> LRESULT {
    match msg {
        WM_STATUS_UPDATE => {
            APP.with(|cell| {
                if let Ok(mut guard) = cell.try_borrow_mut() {
                    if let Some(state) = guard.as_mut() {
                        let now = now_ms();
                        let prev_states: HashMap<RoleId, (Pose, bool)> = state
                            .pets
                            .iter()
                            .map(|(&r, p)| {
                                let pres = p.tracker.present(now);
                                (r, (pres.pose, pres.unread))
                            })
                            .collect();

                        while let Ok(upd) = state.rx.try_recv() {
                            if let Some(pet) = state.pets.get_mut(&upd.role) {
                                pet.tracker.apply_update(upd);
                            }
                        }

                        let mut pending_bubbles: Vec<(RoleId, &'static str)> = Vec::new();
                        if now.saturating_sub(state.started_at_ms) >= 4_000 {
                            let any_hovered = state.pets.values().any(|p| p.hovered);

                            for (&role, pet) in state.pets.iter_mut() {
                                if !pet.visible || pet.dragging {
                                    continue;
                                }
                                let (prev_pose, prev_unread) =
                                    prev_states.get(&role).copied().unwrap_or((Pose::Idle, false));
                                let after = pet.tracker.present(now);
                                let newly_done = (!prev_unread && after.unread)
                                    || (matches!(after.pose, Pose::Happy | Pose::Proud)
                                        && !matches!(prev_pose, Pose::Happy | Pose::Proud));
                                let newly_waiting =
                                    after.pose == Pose::Asking && prev_pose != Pose::Asking;
                                let newly_failed =
                                    after.pose == Pose::Oops && prev_pose != Pose::Oops;
                                let newly_update =
                                    after.pose == Pose::Update && prev_pose != Pose::Update;

                                let event_note = if newly_failed {
                                    Some((Pose::Oops, "好像出错啦...", 3000u64))
                                } else if newly_waiting {
                                    Some((Pose::Asking, "等你确认一下哦~", 3000u64))
                                } else if newly_update {
                                    Some((Pose::Update, "有新版本啦！", 3000u64))
                                } else if newly_done {
                                    let msg = if after.pose == Pose::Proud {
                                        "大功告成啦！"
                                    } else {
                                        "任务完成啦！"
                                    };
                                    Some((after.pose, msg, 2800u64))
                                } else {
                                    None
                                };

                                if let Some((pose, msg, dur)) = event_note {
                                    pet.bounce.trigger(now);
                                    pet.reaction = Some(ReactionState {
                                        pose,
                                        message: Some(msg.to_string()),
                                        until_ms: now + dur,
                                    });
                                    if !any_hovered {
                                        pending_bubbles.push((role, msg));
                                    }
                                }
                            }
                        }

                        let logical_size = state.config.pet_size;
                        render_all(state, false);
                        for (role, msg) in pending_bubbles {
                            if let Some(pet) = state.pets.get_mut(&role) {
                                pet.show_bubble(msg, logical_size);
                            }
                        }
                        sync_timer(state);
                    }
                }
            });
            LRESULT(0)
        }
        WM_RESIZE_READY => {
            APP.with(|cell| {
                if let Ok(mut guard) = cell.try_borrow_mut() {
                    if let Some(state) = guard.as_mut() {
                        let cur_gen = state.resize_gen.load(Ordering::SeqCst);
                        while let Ok((gen, packs)) = state.resize_rx.try_recv() {
                            if gen == cur_gen {
                                for (role, (loaded_phys, pack)) in packs {
                                    if let Some(pet) = state.pets.get_mut(&role) {
                                        let expected = scale_u32(state.config.pet_size, pet.dpi);
                                        if loaded_phys == expected {
                                            pet.pack = pack;
                                            pet.last_render_sig = None;
                                        }
                                    }
                                }
                                render_all(state, true);
                            }
                        }
                    }
                }
            });
            LRESULT(0)
        }
        WM_TIMER if wparam.0 == TIMER_ANIM => {
            APP.with(|cell| {
                if let Ok(mut guard) = cell.try_borrow_mut() {
                    if let Some(state) = guard.as_mut() {
                        let now = now_ms();
                        sync_foreground_auto_read(state, now);
                        render_all(state, false);
                        sync_timer(state);
                    }
                }
            });
            LRESULT(0)
        }
        WM_TIMER if wparam.0 == TIMER_RESIZE_COMMIT => {
            APP.with(|cell| {
                if let Ok(mut guard) = cell.try_borrow_mut() {
                    if let Some(state) = guard.as_mut() {
                        commit_resize_reload(state);
                    }
                }
            });
            LRESULT(0)
        }
        WM_TIMER if wparam.0 == TIMER_QUIT_BYE => {
            let _ = KillTimer(hwnd, TIMER_QUIT_BYE);
            PostQuitMessage(0);
            LRESULT(0)
        }
        WM_TRAY_ICON => {
            let ev = (lparam.0 & 0xFFFF) as u32;
            if ev == WM_RBUTTONUP || ev == WM_LBUTTONUP {
                let menu_data = APP.with(|cell| {
                    let guard = cell.try_borrow().ok()?;
                    let state = guard.as_ref()?;
                    let global_shown = !state.config.all_hidden;
                    let roles: Vec<(String, bool)> = RoleId::ALL
                        .iter()
                        .map(|&r| {
                            (
                                r.display_name().to_string(),
                                state.config.role_config(r).visible,
                            )
                        })
                        .collect();
                    Some((global_shown, roles, state.services.is_autostart_enabled()))
                });
                if let Some((global_shown, roles, autostart)) = menu_data {
                    if let Some(cmd) = show_tray_popup_menu(hwnd, global_shown, &roles, autostart) {
                        APP.with(|cell| {
                            if let Ok(mut guard) = cell.try_borrow_mut() {
                                if let Some(state) = guard.as_mut() {
                                    handle_tray_command(state, cmd);
                                }
                            }
                        });
                    }
                }
            }
            LRESULT(0)
        }
        WM_COMMAND => {
            let cmd = wparam.0 & 0xFFFF;
            APP.with(|cell| {
                if let Ok(mut guard) = cell.try_borrow_mut() {
                    if let Some(state) = guard.as_mut() {
                        handle_tray_command(state, cmd);
                    }
                }
            });
            LRESULT(0)
        }
        WM_DESTROY => {
            PostQuitMessage(0);
            LRESULT(0)
        }
        _ => DefWindowProcW(hwnd, msg, wparam, lparam),
    }
}

unsafe extern "system" fn pet_wnd_proc(
    hwnd: HWND,
    msg: u32,
    wparam: WPARAM,
    lparam: LPARAM,
) -> LRESULT {
    let role_idx = GetWindowLongPtrW(hwnd, GWLP_USERDATA) as usize;
    let Some(role) = index_to_role(role_idx) else {
        return DefWindowProcW(hwnd, msg, wparam, lparam);
    };

    match msg {
        WM_DPICHANGED => {
            let new_dpi = (wparam.0 & 0xFFFF) as u32;
            let dpi = if new_dpi == 0 {
                window_dpi(hwnd)
            } else {
                new_dpi
            };
            APP.with(|cell| {
                if let Ok(mut guard) = cell.try_borrow_mut() {
                    if let Some(state) = guard.as_mut() {
                        let logical_size = state.config.pet_size;
                        let mut changed = false;
                        if let Some(pet) = state.pets.get_mut(&role) {
                            if pet.dpi != dpi && !pet.dragging {
                                let old_phys = scale_u32(logical_size, pet.dpi) as i32;
                                let new_phys = scale_u32(logical_size, dpi) as i32;
                                let new_hr = scale_px(TOP_HEADROOM_PX, dpi);
                                let (nx, ny) = clamp_to_monitor(
                                    pet.hwnd,
                                    pet.pos.0 + (old_phys - new_phys) / 2,
                                    pet.pos.1 + (old_phys - new_phys),
                                    new_phys as u32,
                                    new_hr,
                                );
                                pet.dpi = dpi;
                                pet.pos = (nx, ny);
                                resize_pet_window(pet.hwnd, nx, ny, new_phys as u32, new_hr);
                                pet.last_render_sig = None;
                                render_one(pet, now_ms(), logical_size, false, true);
                                changed = true;
                            }
                        }
                        if changed {
                            schedule_resize_commit(state);
                        }
                    }
                }
            });
            LRESULT(0)
        }
        WM_MOUSEWHEEL => {
            if (wparam.0 & MK_CONTROL_FLAG) != 0 {
                let delta = ((wparam.0 >> 16) as u16) as i16;
                APP.with(|cell| {
                    if let Ok(mut guard) = cell.try_borrow_mut() {
                        if let Some(state) = guard.as_mut() {
                            for pet in state.pets.values_mut() {
                                pet.hide_bubble();
                            }
                            let cur = state.config.pet_size as i32;
                            let next = if delta > 0 { cur + 10 } else { cur - 10 };
                            apply_pet_size_fast(state, next.clamp(64, 300) as u32);
                        }
                    }
                });
                return LRESULT(0);
            }
            DefWindowProcW(hwnd, msg, wparam, lparam)
        }
        WM_MOUSEMOVE => {
            APP.with(|cell| {
                if let Ok(mut guard) = cell.try_borrow_mut() {
                    if let Some(state) = guard.as_mut() {
                        let now = now_ms();
                        let logical_size = state.config.pet_size;
                        let mut dpi_changed = false;
                        if let Some(pet) = state.pets.get_mut(&role) {
                            if pet.dragging {
                                let mut pt = POINT::default();
                                let _ = GetCursorPos(&mut pt);
                                let dx = pt.x - pet.drag_start_cursor.x;
                                let dy = pt.y - pet.drag_start_cursor.y;
                                if dx.abs() > 5 || dy.abs() > 5 {
                                    pet.drag_moved = true;
                                }
                                if pet.drag_moved {
                                    let nx = pet.drag_start_win.0 + dx;
                                    let ny = pet.drag_start_win.1 + dy;
                                    pet.pos = (nx, ny);
                                    move_pet_window(pet.hwnd, nx, ny);

                                    // Smoothly rescale on cross-monitor drag while preserving cursor grab ratio.
                                    let live_dpi = window_dpi(pet.hwnd);
                                    if live_dpi != pet.dpi {
                                        let old_phys = scale_u32(logical_size, pet.dpi) as f32;
                                        let old_h = old_phys
                                            + scale_px(TOP_HEADROOM_PX, pet.dpi) as f32;
                                        let new_phys = scale_u32(logical_size, live_dpi) as f32;
                                        let new_hr = scale_px(TOP_HEADROOM_PX, live_dpi);
                                        let new_h = new_phys + new_hr as f32;
                                        let rx = ((pt.x - pet.pos.0) as f32 / old_phys.max(1.0))
                                            .clamp(0.0, 1.0);
                                        let ry = ((pt.y - pet.pos.1) as f32 / old_h.max(1.0))
                                            .clamp(0.0, 1.0);
                                        let adj_x = pt.x - (rx * new_phys).round() as i32;
                                        let adj_y = pt.y - (ry * new_h).round() as i32;
                                        pet.dpi = live_dpi;
                                        pet.pos = (adj_x, adj_y);
                                        pet.drag_start_cursor = pt;
                                        pet.drag_start_win = (adj_x, adj_y);
                                        resize_pet_window(
                                            pet.hwnd,
                                            adj_x,
                                            adj_y,
                                            new_phys.round() as u32,
                                            new_hr,
                                        );
                                        pet.last_render_sig = None;
                                        dpi_changed = true;
                                    }

                                    render_one(pet, now, logical_size, false, dpi_changed);
                                }
                            } else {
                                if !pet.hovered {
                                    pet.hovered = true;
                                    pet.hover.set_hovered(true, now);
                                    pet.idle.interrupt(now);
                                }
                                if !pet.tracking_leave {
                                    let mut tme = TRACKMOUSEEVENT {
                                        cbSize: std::mem::size_of::<TRACKMOUSEEVENT>() as u32,
                                        dwFlags: TME_LEAVE,
                                        hwndTrack: hwnd,
                                        dwHoverTime: 0,
                                    };
                                    let _ = TrackMouseEvent(&mut tme);
                                    pet.tracking_leave = true;
                                }
                                let tip = if let Some(msg) =
                                    pet.reaction.as_ref().and_then(|rx| rx.message.clone())
                                {
                                    msg
                                } else {
                                    let pres = pet.tracker.present(now);
                                    format!("{} · {}", role.display_name(), pres.status_text)
                                };
                                render_one(pet, now, logical_size, false, false);
                                pet.show_bubble(&tip, logical_size);
                            }
                        }
                        if dpi_changed {
                            schedule_resize_commit(state);
                        }
                        sync_timer(state);
                    }
                }
            });
            LRESULT(0)
        }
        WM_MOUSELEAVE_MSG => {
            APP.with(|cell| {
                if let Ok(mut guard) = cell.try_borrow_mut() {
                    if let Some(state) = guard.as_mut() {
                        let now = now_ms();
                        let logical_size = state.config.pet_size;
                        let mut keep_bubble = false;
                        if let Some(pet) = state.pets.get_mut(&role) {
                            pet.hovered = false;
                            pet.tracking_leave = false;
                            pet.hover.set_hovered(false, now);
                            keep_bubble = pet
                                .reaction
                                .as_ref()
                                .map(|rx| rx.message.is_some() && now < rx.until_ms)
                                .unwrap_or(false);
                            render_one(pet, now, logical_size, false, false);
                        }
                        if !keep_bubble {
                            hide_bubble_if_owner(state, role);
                        }
                        sync_timer(state);
                    }
                }
            });
            LRESULT(0)
        }
        WM_LBUTTONDOWN => {
            APP.with(|cell| {
                if let Ok(mut guard) = cell.try_borrow_mut() {
                    if let Some(state) = guard.as_mut() {
                        if let Some(pet) = state.pets.get_mut(&role) {
                            let mut pt = POINT::default();
                            let _ = GetCursorPos(&mut pt);
                            pet.dragging = true;
                            pet.drag_moved = false;
                            pet.drag_start_cursor = pt;
                            pet.drag_start_win = pet.pos;
                            pet.idle.interrupt(now_ms());
                            let _ = SetCapture(hwnd);
                        }
                        hide_bubble_if_owner(state, role);
                    }
                }
            });
            LRESULT(0)
        }
        WM_LBUTTONUP => {
            let _ = ReleaseCapture();
            APP.with(|cell| {
                if let Ok(mut guard) = cell.try_borrow_mut() {
                    if let Some(state) = guard.as_mut() {
                        let now = now_ms();
                        let logical_size = state.config.pet_size;
                        let mut moved_to: Option<(i32, i32)> = None;
                        if let Some(pet) = state.pets.get_mut(&role) {
                            if pet.dragging {
                                let was_drag = pet.drag_moved;
                                pet.dragging = false;
                                pet.drag_moved = false;
                                let mut poke_msg: Option<&'static str> = None;
                                if was_drag {
                                    moved_to = Some(pet.pos);
                                } else {
                                    pet.bounce.trigger(now);
                                    let (pose, msg, dur) = pet.interaction.on_poke(role, now);
                                    pet.reaction = Some(ReactionState {
                                        pose,
                                        message: Some(msg.to_string()),
                                        until_ms: now + dur,
                                    });
                                    poke_msg = Some(msg);
                                }
                                render_one(pet, now, logical_size, false, true);
                                if let Some(msg) = poke_msg {
                                    pet.show_bubble(msg, logical_size);
                                }
                            }
                        }
                        if let Some((x, y)) = moved_to {
                            state.config.role_config_mut(role).x = Some(x);
                            state.config.role_config_mut(role).y = Some(y);
                            save_config(state);
                        }
                        sync_timer(state);
                    }
                }
            });
            LRESULT(0)
        }
        WM_LBUTTONDBLCLK => {
            APP.with(|cell| {
                if let Ok(mut guard) = cell.try_borrow_mut() {
                    if let Some(state) = guard.as_mut() {
                        trigger_jump(state, role, JumpMode::Active);
                    }
                }
            });
            LRESULT(0)
        }
        WM_RBUTTONUP => {
            let menu_data = APP.with(|cell| {
                let mut guard = cell.try_borrow_mut().ok()?;
                let state = guard.as_mut()?;
                hide_bubble_if_owner(state, role);
                let now = now_ms();
                let pet = state.pets.get_mut(&role)?;
                pet.idle.interrupt(now);
                let pres = pet.tracker.present(now);
                Some((pres.status_text, pres.pose, pres.unread))
            });
            if let Some((status_text, pose, unread)) = menu_data {
                if let Some(cmd) = show_pet_context_menu(hwnd, role, &status_text, pose, unread) {
                    APP.with(|cell| {
                        if let Ok(mut guard) = cell.try_borrow_mut() {
                            if let Some(state) = guard.as_mut() {
                                handle_pet_command(state, role, cmd);
                            }
                        }
                    });
                }
            }
            LRESULT(0)
        }
        WM_COMMAND => {
            let cmd = wparam.0 & 0xFFFF;
            APP.with(|cell| {
                if let Ok(mut guard) = cell.try_borrow_mut() {
                    if let Some(state) = guard.as_mut() {
                        handle_pet_command(state, role, cmd);
                    }
                }
            });
            LRESULT(0)
        }
        _ => DefWindowProcW(hwnd, msg, wparam, lparam),
    }
}

fn to_wide(s: &str) -> Vec<u16> {
    std::ffi::OsStr::new(s)
        .encode_wide()
        .chain(std::iter::once(0))
        .collect()
}
