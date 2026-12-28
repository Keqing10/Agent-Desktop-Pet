use pet_core::{should_mirror, Pose, RgbaImageData, RoleId};
use std::os::windows::ffi::OsStrExt;
use windows::core::{w, PCWSTR};
use windows::Win32::Foundation::{COLORREF, HWND, LPARAM, POINT, SIZE, WPARAM};
use windows::Win32::Graphics::Gdi::{
    CreateCompatibleDC, CreateDIBSection, DeleteDC, DeleteObject, GetMonitorInfoW,
    MonitorFromWindow, SelectObject, BITMAPINFO, BITMAPINFOHEADER, BI_RGB, BLENDFUNCTION,
    DIB_RGB_COLORS, HBITMAP, HDC, HGDIOBJ, MONITORINFO, MONITOR_DEFAULTTONEAREST,
};
use windows::Win32::System::LibraryLoader::GetModuleHandleW;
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

            if unread {
                let scale = dpi as f32 / 96.0;
                draw_unread_badge(
                    dst,
                    w,
                    h,
                    w - scale_px(18, dpi),
                    (base_y + scale_px(14, dpi)).max(scale_px(10, dpi)),
                    7.5 * scale,
                    2.0 * scale,
                );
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
