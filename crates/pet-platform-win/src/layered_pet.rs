use pet_core::{should_mirror, LocalCalendarDate, Pose, RgbaImageData, RoleId};
use std::f32::consts::{PI, TAU};
use std::os::windows::ffi::OsStrExt;
use windows::core::{w, PCWSTR};
use windows::Win32::Foundation::{COLORREF, HWND, LPARAM, POINT, SIZE, SYSTEMTIME, WPARAM};
use windows::Win32::Graphics::Gdi::{
    CreateCompatibleDC, CreateDIBSection, DeleteDC, DeleteObject, GetMonitorInfoW,
    MonitorFromWindow, SelectObject, BITMAPINFO, BITMAPINFOHEADER, BI_RGB, BLENDFUNCTION,
    DIB_RGB_COLORS, HBITMAP, HDC, HGDIOBJ, MONITORINFO, MONITOR_DEFAULTTONEAREST,
};
use windows::Win32::System::LibraryLoader::GetModuleHandleW;
use windows::Win32::System::SystemInformation::GetLocalTime;
use windows::Win32::UI::HiDpi::GetDpiForWindow;
use windows::Win32::UI::WindowsAndMessaging::{
    AppendMenuW, CreatePopupMenu, CreateWindowExW, DestroyMenu, DestroyWindow, GetCursorPos,
    GetWindowRect, PostMessageW, RegisterClassW, SetForegroundWindow, SetWindowPos, ShowWindow,
    TrackPopupMenu, UpdateLayeredWindow, CS_DBLCLKS, HWND_TOPMOST, MF_GRAYED, MF_SEPARATOR,
    MF_STRING, SWP_NOACTIVATE, SWP_NOSIZE, SW_HIDE, SW_SHOWNOACTIVATE,
    TPM_BOTTOMALIGN, TPM_LEFTALIGN, TPM_NONOTIFY, TPM_RETURNCMD, TPM_RIGHTBUTTON, ULW_ALPHA,
    WNDCLASSW, WNDPROC, WM_NULL, WS_EX_LAYERED, WS_EX_NOACTIVATE, WS_EX_TOOLWINDOW, WS_EX_TOPMOST,
    WS_POPUP,
};

pub const PET_WINDOW_CLASS: PCWSTR = w!("AgentDesktopPetWindow");
pub const TOP_HEADROOM_PX: i32 = 24;
const AC_SRC_OVER: u8 = 0x00;
const AC_SRC_ALPHA: u8 = 0x01;

pub fn window_dpi(hwnd: HWND) -> u32 {
    let d = unsafe { GetDpiForWindow(hwnd) };
    if d == 0 {
        96
    } else {
        d
    }
}

pub fn scale_px(logical: i32, dpi: u32) -> i32 {
    ((logical as f32) * (dpi as f32) / 96.0).round() as i32
}

pub fn scale_u32(logical: u32, dpi: u32) -> u32 {
    ((logical as f32) * (dpi as f32) / 96.0)
        .round()
        .max(1.0) as u32
}

pub const IDM_PET_JUMP_ACTIVE: usize = 3001;
pub const IDM_PET_JUMP_ORCA: usize = 3002;
pub const IDM_PET_JUMP_NATIVE: usize = 3003;
pub const IDM_PET_MARK_READ: usize = 3004;
pub const IDM_PET_REFRESH: usize = 3005;
pub const IDM_PET_HIDE: usize = 3006;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct WorkingIndicator {
    pub color: (u8, u8, u8),
    pub phase: u8, // 0..24
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum EdgeSide {
    Left,
    Right,
}

pub fn local_calendar_date() -> LocalCalendarDate {
    let st: SYSTEMTIME = unsafe { GetLocalTime() };
    LocalCalendarDate {
        year: st.wYear,
        month: st.wMonth as u8,
        day: st.wDay as u8,
        hour: st.wHour as u8,
    }
}

pub fn docked_edge(hwnd: HWND, pos_x: i32, width: i32) -> Option<EdgeSide> {
    let (mon_left, _, mon_w, _) = monitor_work_area(hwnd);
    if mon_w <= 0 {
        return None;
    }
    if pos_x <= mon_left + 8 {
        Some(EdgeSide::Left)
    } else if pos_x + width >= mon_left + mon_w - 8 {
        Some(EdgeSide::Right)
    } else {
        None
    }
}

/// Persistent per-pet GDI layered surface to eliminate per-frame DC/DIBSection allocations.
pub struct LayeredSurface {
    mem_dc: HDC,
    bmp: HBITMAP,
    old_bmp: HGDIOBJ,
    bits: *mut u8,
    width: i32,
    height: i32,
}

impl Default for LayeredSurface {
    fn default() -> Self {
        Self {
            mem_dc: HDC::default(),
            bmp: HBITMAP::default(),
            old_bmp: HGDIOBJ::default(),
            bits: std::ptr::null_mut(),
            width: 0,
            height: 0,
        }
    }
}

impl LayeredSurface {
    fn ensure_size(&mut self, w: i32, h: i32) -> bool {
        if w <= 0 || h <= 0 {
            return false;
        }
        if !self.mem_dc.is_invalid()
            && !self.bmp.is_invalid()
            && !self.bits.is_null()
            && self.width == w
            && self.height == h
        {
            return true;
        }

        self.release();
        unsafe {
            let mem_dc = CreateCompatibleDC(None);
            if mem_dc.is_invalid() {
                return false;
            }
            let mut bmi = BITMAPINFO::default();
            bmi.bmiHeader.biSize = std::mem::size_of::<BITMAPINFOHEADER>() as u32;
            bmi.bmiHeader.biWidth = w;
            bmi.bmiHeader.biHeight = -h; // top-down
            bmi.bmiHeader.biPlanes = 1;
            bmi.bmiHeader.biBitCount = 32;
            bmi.bmiHeader.biCompression = BI_RGB.0;

            let mut bits: *mut std::ffi::c_void = std::ptr::null_mut();
            let Ok(bmp) = CreateDIBSection(mem_dc, &bmi, DIB_RGB_COLORS, &mut bits, None, 0) else {
                let _ = DeleteDC(mem_dc);
                return false;
            };
            if bits.is_null() {
                let _ = DeleteObject(bmp);
                let _ = DeleteDC(mem_dc);
                return false;
            }
            let old_bmp = SelectObject(mem_dc, bmp);
            self.mem_dc = mem_dc;
            self.bmp = bmp;
            self.old_bmp = old_bmp;
            self.bits = bits as *mut u8;
            self.width = w;
            self.height = h;
            true
        }
    }

    pub fn release(&mut self) {
        unsafe {
            if !self.mem_dc.is_invalid() {
                if !self.old_bmp.is_invalid() {
                    SelectObject(self.mem_dc, self.old_bmp);
                    self.old_bmp = HGDIOBJ::default();
                }
                if !self.bmp.is_invalid() {
                    let _ = DeleteObject(self.bmp);
                    self.bmp = HBITMAP::default();
                }
                let _ = DeleteDC(self.mem_dc);
                self.mem_dc = HDC::default();
            }
            self.bits = std::ptr::null_mut();
            self.width = 0;
            self.height = 0;
        }
    }

    /// Blits a premultiplied BGRA sprite frame using the persistent GDI surface.
    /// Scales dynamically for instant wheel resizing and per-monitor DPI sync.
    #[allow(clippy::too_many_arguments)]
    pub fn render(
        &mut self,
        hwnd: HWND,
        frame: &RgbaImageData,
        phys_size: u32,
        headroom_px: i32,
        dpi: u32,
        y_offset_phys: i32,
        mirror: bool,
        unread: bool,
        working_indicator: Option<WorkingIndicator>,
        pos: (i32, i32),
    ) {
        let w = phys_size as i32;
        let h = phys_size as i32 + headroom_px;
        if !self.ensure_size(w, h) {
            return;
        }

        unsafe {
            let dst = std::slice::from_raw_parts_mut(self.bits, (w * h * 4) as usize);
            dst.fill(0);

            let sw = frame.width as usize;
            let sh = frame.height as usize;
            let dw = phys_size as usize;
            let dh = phys_size as i32;
            let dst_row_bytes = dw * 4;
            let base_y = headroom_px + y_offset_phys;

            if sw == dw && sh == phys_size as usize {
                let row_bytes = sw * 4;
                if !mirror {
                    for sy in 0..dh {
                        let dy = base_y + sy;
                        if dy < 0 || dy >= h {
                            continue;
                        }
                        let src_start = sy as usize * row_bytes;
                        let dst_start = dy as usize * row_bytes;
                        dst[dst_start..dst_start + row_bytes].copy_from_slice(
                            &frame.bgra_premultiplied[src_start..src_start + row_bytes],
                        );
                    }
                } else {
                    for sy in 0..dh {
                        let dy = base_y + sy;
                        if dy < 0 || dy >= h {
                            continue;
                        }
                        let src_row = &frame.bgra_premultiplied
                            [sy as usize * row_bytes..(sy as usize + 1) * row_bytes];
                        let dst_row =
                            &mut dst[dy as usize * row_bytes..(dy as usize + 1) * row_bytes];
                        for sx in 0..sw {
                            let sidx = sx * 4;
                            let didx = (sw - 1 - sx) * 4;
                            dst_row[didx..didx + 4].copy_from_slice(&src_row[sidx..sidx + 4]);
                        }
                    }
                }
            } else if sw > 0 && sh > 0 && dw > 0 && dh > 0 {
                // Fast in-memory bilinear scaling on premultiplied BGRA (no dark halos).
                let src = &frame.bgra_premultiplied;
                let max_sx = (sw - 1) as f32;
                let max_sy = (sh - 1) as f32;
                let inv_dw = if dw > 1 { 1.0 / (dw - 1) as f32 } else { 0.0 };
                let inv_dh = if dh > 1 { 1.0 / (dh - 1) as f32 } else { 0.0 };
                let src_row_bytes = sw * 4;

                for dy_i in 0..dh {
                    let dy = base_y + dy_i;
                    if dy < 0 || dy >= h {
                        continue;
                    }
                    let fy = (dy_i as f32 * inv_dh) * max_sy;
                    let y0 = fy.floor() as usize;
                    let y1 = (y0 + 1).min(sh - 1);
                    let wy = fy - y0 as f32;
                    let wy0 = 1.0 - wy;
                    let dst_row =
                        &mut dst[dy as usize * dst_row_bytes..(dy as usize + 1) * dst_row_bytes];
                    let r0 = y0 * src_row_bytes;
                    let r1 = y1 * src_row_bytes;

                    for dx_i in 0..dw {
                        let ux = if mirror { dw - 1 - dx_i } else { dx_i };
                        let fx = (ux as f32 * inv_dw) * max_sx;
                        let x0 = fx.floor() as usize;
                        let x1 = (x0 + 1).min(sw - 1);
                        let wx = fx - x0 as f32;
                        let wx0 = 1.0 - wx;

                        let w00 = wx0 * wy0;
                        let w10 = wx * wy0;
                        let w01 = wx0 * wy;
                        let w11 = wx * wy;

                        let i00 = r0 + x0 * 4;
                        let i10 = r0 + x1 * 4;
                        let i01 = r1 + x0 * 4;
                        let i11 = r1 + x1 * 4;
                        let di = dx_i * 4;

                        for c in 0..4 {
                            let val = src[i00 + c] as f32 * w00
                                + src[i10 + c] as f32 * w10
                                + src[i01 + c] as f32 * w01
                                + src[i11 + c] as f32 * w11;
                            dst_row[di + c] = val.round().clamp(0.0, 255.0) as u8;
                        }
                    }
                }
            }

            let scale = dpi as f32 / 96.0;
            let badge_cx = w - scale_px(18, dpi);
            let badge_cy = (base_y + scale_px(14, dpi)).max(scale_px(11, dpi));
            if let Some(ind) = working_indicator {
                draw_working_spinner(dst, w, h, badge_cx, badge_cy, scale, ind);
            } else if unread {
                draw_unread_badge(dst, w, h, badge_cx, badge_cy, 7.5 * scale, 2.0 * scale);
            }

            let dst_pt = POINT { x: pos.0, y: pos.1 };
            let src_pt = POINT { x: 0, y: 0 };
            let size = SIZE { cx: w, cy: h };
            let blend = BLENDFUNCTION {
                BlendOp: AC_SRC_OVER,
                BlendFlags: 0,
                SourceConstantAlpha: 255,
                AlphaFormat: AC_SRC_ALPHA,
            };

            let _ = UpdateLayeredWindow(
                hwnd,
                None,
                Some(&dst_pt),
                Some(&size),
                self.mem_dc,
                Some(&src_pt),
                COLORREF(0),
                Some(&blend),
                ULW_ALPHA,
            );
        }
    }
}

impl Drop for LayeredSurface {
    fn drop(&mut self) {
        self.release();
    }
}

pub fn register_pet_window_class(wnd_proc: WNDPROC) {
    unsafe {
        let hinst = GetModuleHandleW(None).unwrap_or_default();
        let wc = WNDCLASSW {
            style: CS_DBLCLKS,
            lpfnWndProc: wnd_proc,
            hInstance: hinst.into(),
            lpszClassName: PET_WINDOW_CLASS,
            ..Default::default()
        };
        let _ = RegisterClassW(&wc);
    }
}

pub fn create_pet_hwnd(
    role: RoleId,
    x: i32,
    y: i32,
    phys_size: u32,
    headroom_px: i32,
) -> Result<HWND, String> {
    let win_w = phys_size as i32;
    let win_h = phys_size as i32 + headroom_px;
    let title = to_wide(role.display_name());
    unsafe {
        let hinst = GetModuleHandleW(None).unwrap_or_default();
        CreateWindowExW(
            WS_EX_LAYERED | WS_EX_TOPMOST | WS_EX_TOOLWINDOW | WS_EX_NOACTIVATE,
            PET_WINDOW_CLASS,
            PCWSTR(title.as_ptr()),
            WS_POPUP,
            x,
            y,
            win_w,
            win_h,
            HWND::default(),
            None,
            hinst,
            None,
        )
        .map_err(|e| format!("create pet window failed: {e}"))
    }
}

pub fn destroy_pet_hwnd(hwnd: HWND) {
    if !hwnd.is_invalid() {
        unsafe {
            let _ = DestroyWindow(hwnd);
        }
    }
}

pub fn set_pet_visible(hwnd: HWND, visible: bool) {
    unsafe {
        let _ = ShowWindow(hwnd, if visible { SW_SHOWNOACTIVATE } else { SW_HIDE });
    }
}

pub fn move_pet_window(hwnd: HWND, x: i32, y: i32) {
    unsafe {
        let _ = SetWindowPos(hwnd, HWND_TOPMOST, x, y, 0, 0, SWP_NOSIZE | SWP_NOACTIVATE);
    }
}

pub fn resize_pet_window(hwnd: HWND, x: i32, y: i32, phys_size: u32, headroom_px: i32) {
    unsafe {
        let _ = SetWindowPos(
            hwnd,
            HWND_TOPMOST,
            x,
            y,
            phys_size as i32,
            phys_size as i32 + headroom_px,
            SWP_NOACTIVATE,
        );
    }
}

/// Returns `(left, top, width, height)` of the monitor work area containing `hwnd`.
pub fn monitor_work_area(hwnd: HWND) -> (i32, i32, i32, i32) {
    unsafe {
        let hmon = MonitorFromWindow(hwnd, MONITOR_DEFAULTTONEAREST);
        let mut mi = MONITORINFO {
            cbSize: std::mem::size_of::<MONITORINFO>() as u32,
            ..Default::default()
        };
        if GetMonitorInfoW(hmon, &mut mi).as_bool() {
            let rc = mi.rcWork;
            (rc.left, rc.top, rc.right - rc.left, rc.bottom - rc.top)
        } else {
            (0, 0, 1920, 1080)
        }
    }
}

pub fn should_mirror_window(hwnd: HWND, pos_x: i32, width: i32) -> bool {
    let center_x = pos_x + width / 2;
    let (mon_left, _, mon_w, _) = monitor_work_area(hwnd);
    should_mirror(center_x, mon_left, mon_w)
}

pub fn window_rect(hwnd: HWND) -> (i32, i32, i32, i32) {
    unsafe {
        let mut rc = windows::Win32::Foundation::RECT::default();
        if GetWindowRect(hwnd, &mut rc).is_ok() {
            (rc.left, rc.top, rc.right - rc.left, rc.bottom - rc.top)
        } else {
            (0, 0, 0, 0)
        }
    }
}

fn blend_premul_pixel(buf: &mut [u8], idx: usize, sr: f32, sg: f32, sb: f32, sa: f32) {
    if sa <= 0.001 {
        return;
    }
    let db = buf[idx] as f32;
    let dg = buf[idx + 1] as f32;
    let dr = buf[idx + 2] as f32;
    let da = buf[idx + 3] as f32 / 255.0;

    let inv = 1.0 - sa;
    let out_a = (sa + da * inv).clamp(0.0, 1.0);
    let out_r = (sr * sa + dr * inv).clamp(0.0, 255.0);
    let out_g = (sg * sa + dg * inv).clamp(0.0, 255.0);
    let out_b = (sb * sa + db * inv).clamp(0.0, 255.0);
    buf[idx] = out_b as u8;
    buf[idx + 1] = out_g as u8;
    buf[idx + 2] = out_r as u8;
    buf[idx + 3] = (out_a * 255.0) as u8;
}

/// Anti-aliased glowing rotating arc spinner drawn in the top-right badge region.
/// Only touches the local bounding box (~24×24 px at 96 DPI) for minimal CPU cost.
pub(crate) fn draw_working_spinner(
    buf: &mut [u8],
    w: i32,
    h: i32,
    cx: i32,
    cy: i32,
    scale: f32,
    ind: WorkingIndicator,
) {
    let r_bg = 9.5 * scale;
    let r_mid = 6.2 * scale;
    let half_w = 1.25 * scale;
    let cap_r = 1.55 * scale;
    let rim_w = 0.8 * scale;
    let sweep = 230.0 * PI / 180.0;
    let head_angle = ((ind.phase % 24) as f32 / 24.0) * TAU;
    let head_x = cx as f32 + r_mid * head_angle.cos();
    let head_y = cy as f32 + r_mid * head_angle.sin();

    let cr = ind.color.0 as f32;
    let cg = ind.color.1 as f32;
    let cb = ind.color.2 as f32;

    let pad = (r_bg + 2.0).ceil() as i32;
    let min_x = (cx - pad).max(0);
    let max_x = (cx + pad).min(w - 1);
    let min_y = (cy - pad).max(0);
    let max_y = (cy + pad).min(h - 1);

    for y in min_y..=max_y {
        for x in min_x..=max_x {
            let dx = x as f32 - cx as f32;
            let dy = y as f32 - cy as f32;
            let dist = (dx * dx + dy * dy).sqrt();
            if dist > r_bg + 1.0 {
                continue;
            }
            let idx = ((y * w + x) * 4) as usize;

            // Layer 1: dark translucent circular backdrop + subtle white outer rim
            let bg_cov = (r_bg + 0.5 - dist).clamp(0.0, 1.0);
            if bg_cov > 0.0 {
                blend_premul_pixel(buf, idx, 15.0, 23.0, 42.0, bg_cov * 0.82);
            }
            let rim_dist = (dist - (r_bg - rim_w * 0.5)).abs();
            let rim_cov = (rim_w * 0.5 + 0.5 - rim_dist).clamp(0.0, 1.0);
            if rim_cov > 0.0 {
                blend_premul_pixel(buf, idx, 255.0, 255.0, 255.0, rim_cov * 0.24);
            }

            // Layer 2: dim track ring
            let ring_dist = (dist - r_mid).abs();
            let ring_cov = (half_w + 0.55 - ring_dist).clamp(0.0, 1.0);
            if ring_cov > 0.0 {
                blend_premul_pixel(buf, idx, 255.0, 255.0, 255.0, ring_cov * 0.18);

                // Layer 3: rotating glowing arc with smooth tail fade
                let mut angle = dy.atan2(dx);
                if angle < 0.0 {
                    angle += TAU;
                }
                let delta = (head_angle - angle).rem_euclid(TAU);
                if delta <= sweep {
                    let t = 1.0 - delta / sweep;
                    let alpha = ring_cov * (0.15 + 0.85 * t.powf(1.4));
                    let boost = t.powf(3.0) * 0.45;
                    let sr = cr + (255.0 - cr) * boost;
                    let sg = cg + (255.0 - cg) * boost;
                    let sb = cb + (255.0 - cb) * boost;
                    blend_premul_pixel(buf, idx, sr, sg, sb, alpha);
                }
            }

            // Layer 4: bright rounded head cap
            let hdx = x as f32 - head_x;
            let hdy = y as f32 - head_y;
            let hdist = (hdx * hdx + hdy * hdy).sqrt();
            let cap_cov = (cap_r + 0.5 - hdist).clamp(0.0, 1.0);
            if cap_cov > 0.0 {
                let sr = cr + (255.0 - cr) * 0.5;
                let sg = cg + (255.0 - cg) * 0.5;
                let sb = cb + (255.0 - cb) * 0.5;
                blend_premul_pixel(buf, idx, sr, sg, sb, cap_cov);
            }
        }
    }
}

fn draw_unread_badge(
    buf: &mut [u8],
    w: i32,
    h: i32,
    cx: i32,
    cy: i32,
    r: f32,
    ring_w: f32,
) {
    let outer_r = r + ring_w;
    let min_x = (cx as f32 - outer_r - 1.0).floor().max(0.0) as i32;
    let max_x = (cx as f32 + outer_r + 1.0).ceil().min((w - 1) as f32) as i32;
    let min_y = (cy as f32 - outer_r - 1.0).floor().max(0.0) as i32;
    let max_y = (cy as f32 + outer_r + 1.0).ceil().min((h - 1) as f32) as i32;

    for y in min_y..=max_y {
        for x in min_x..=max_x {
            let dx = x as f32 - cx as f32;
            let dy = y as f32 - cy as f32;
            let dist = (dx * dx + dy * dy).sqrt();
            if dist > outer_r + 0.5 {
                continue;
            }
            let (sr, sg, sb, sa) = if dist <= r - 0.5 {
                (34.0f32, 197.0, 94.0, 1.0) // emerald green #22C55E
            } else if dist <= r + 0.5 {
                let t = (r + 0.5 - dist).clamp(0.0, 1.0);
                (
                    34.0 * t + 255.0 * (1.0 - t),
                    197.0 * t + 255.0 * (1.0 - t),
                    94.0 * t + 255.0 * (1.0 - t),
                    1.0,
                )
            } else {
                let ring_a = (outer_r + 0.5 - dist).clamp(0.0, 1.0);
                (255.0, 255.0, 255.0, ring_a)
            };
            let idx = ((y * w + x) * 4) as usize;
            let db = buf[idx] as f32;
            let dg = buf[idx + 1] as f32;
            let dr = buf[idx + 2] as f32;
            let da = buf[idx + 3] as f32 / 255.0;

            let out_a = (sa + da * (1.0 - sa)).clamp(0.0, 1.0);
            let out_r = (sr * sa + dr * (1.0 - sa)).clamp(0.0, 255.0);
            let out_g = (sg * sa + dg * (1.0 - sa)).clamp(0.0, 255.0);
            let out_b = (sb * sa + db * (1.0 - sa)).clamp(0.0, 255.0);
            buf[idx] = out_b as u8;
            buf[idx + 1] = out_g as u8;
            buf[idx + 2] = out_r as u8;
            buf[idx + 3] = (out_a * 255.0) as u8;
        }
    }
}

/// Shows the pet context menu synchronously WITHOUT holding any app state borrow.
/// Returns the chosen menu command ID (if any).
pub fn show_pet_context_menu(
    hwnd: HWND,
    role: RoleId,
    status_label: &str,
    pose: Pose,
    has_unread: bool,
) -> Option<usize> {
    unsafe {
        let Ok(menu) = CreatePopupMenu() else {
            return None;
        };
        let header = to_wide(&format!("{} · {}", role.display_name(), status_label));
        let _ = AppendMenuW(menu, MF_STRING | MF_GRAYED, 0, PCWSTR(header.as_ptr()));
        let _ = AppendMenuW(menu, MF_SEPARATOR, 0, PCWSTR::null());

        let jump_active = to_wide("打开当前活动窗口 (双击)");
        let jump_orca = to_wide("打开 Orca 对话");
        let jump_native = to_wide(&format!(
            "打开原生客户端 ({})",
            role.primary_native_app().display_name()
        ));
        let _ = AppendMenuW(
            menu,
            MF_STRING,
            IDM_PET_JUMP_ACTIVE,
            PCWSTR(jump_active.as_ptr()),
        );
        let _ = AppendMenuW(
            menu,
            MF_STRING,
            IDM_PET_JUMP_ORCA,
            PCWSTR(jump_orca.as_ptr()),
        );
        let _ = AppendMenuW(
            menu,
            MF_STRING,
            IDM_PET_JUMP_NATIVE,
            PCWSTR(jump_native.as_ptr()),
        );

        let _ = AppendMenuW(menu, MF_SEPARATOR, 0, PCWSTR::null());
        let mark_flags = MF_STRING | if has_unread { Default::default() } else { MF_GRAYED };
        let mark_txt = to_wide("标为已读");
        let _ = AppendMenuW(menu, mark_flags, IDM_PET_MARK_READ, PCWSTR(mark_txt.as_ptr()));

        let refresh_txt = to_wide("刷新状态");
        let _ = AppendMenuW(menu, MF_STRING, IDM_PET_REFRESH, PCWSTR(refresh_txt.as_ptr()));

        let _ = AppendMenuW(menu, MF_SEPARATOR, 0, PCWSTR::null());
        let hide_txt = to_wide(&format!("隐藏 {} ({})", role.short_title(), pose.label_zh()));
        let _ = AppendMenuW(menu, MF_STRING, IDM_PET_HIDE, PCWSTR(hide_txt.as_ptr()));

        let mut pt = POINT::default();
        let _ = GetCursorPos(&mut pt);
        let _ = SetForegroundWindow(hwnd);
        let cmd = TrackPopupMenu(
            menu,
            TPM_LEFTALIGN | TPM_BOTTOMALIGN | TPM_RIGHTBUTTON | TPM_RETURNCMD | TPM_NONOTIFY,
            pt.x,
            pt.y,
            0,
            hwnd,
            None,
        );
        let _ = PostMessageW(hwnd, WM_NULL, WPARAM(0), LPARAM(0));
        let _ = DestroyMenu(menu);
        if cmd.0 != 0 {
            Some(cmd.0 as usize)
        } else {
            None
        }
    }
}

fn to_wide(s: &str) -> Vec<u16> {
    std::ffi::OsStr::new(s)
        .encode_wide()
        .chain(std::iter::once(0))
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn working_spinner_draws_distinct_phases_and_preserves_corners() {
        let w = 64i32;
        let h = 64i32;
        let mut buf_a = vec![0u8; (w * h * 4) as usize];
        let mut buf_b = vec![0u8; (w * h * 4) as usize];
        draw_working_spinner(
            &mut buf_a,
            w,
            h,
            46,
            16,
            1.0,
            WorkingIndicator {
                color: (0x38, 0xBD, 0xF8),
                phase: 0,
            },
        );
        draw_working_spinner(
            &mut buf_b,
            w,
            h,
            46,
            16,
            1.0,
            WorkingIndicator {
                color: (0x38, 0xBD, 0xF8),
                phase: 12,
            },
        );

        // Top-left transparent corner must stay untouched.
        assert_eq!(&buf_a[0..4], &[0, 0, 0, 0]);
        // Center of backdrop must have opaque-ish dark tint.
        let center_idx = ((16 * w + 46) * 4) as usize;
        assert!(buf_a[center_idx + 3] > 180);
        // Rotating phase 0 vs phase 12 must produce different pixels.
        assert_ne!(buf_a, buf_b);
    }
}
