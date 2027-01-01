use pet_core::RgbaImageData;
use std::os::windows::ffi::OsStrExt;
use windows::core::PCWSTR;
use windows::Win32::Foundation::{HWND, LPARAM, POINT, WPARAM};
use windows::Win32::Graphics::Gdi::{
    CreateBitmap, CreateDIBSection, DeleteObject, BITMAPINFO, BITMAPINFOHEADER, BI_RGB,
    DIB_RGB_COLORS,
};
use windows::Win32::UI::Shell::{
    Shell_NotifyIconW, NIF_ICON, NIF_MESSAGE, NIF_TIP, NIM_ADD, NIM_DELETE, NIM_MODIFY,
    NOTIFYICONDATAW,
};
use windows::Win32::UI::WindowsAndMessaging::{
    AppendMenuW, CreateIconIndirect, CreatePopupMenu, DestroyIcon, DestroyMenu, GetCursorPos,
    PostMessageW, SetForegroundWindow, TrackPopupMenu, HICON, ICONINFO, MF_CHECKED, MF_SEPARATOR,
    MF_STRING, MF_UNCHECKED, TPM_BOTTOMALIGN, TPM_LEFTALIGN, TPM_NONOTIFY, TPM_RETURNCMD,
    TPM_RIGHTBUTTON, WM_NULL,
};

pub const WM_TRAY_ICON: u32 = windows::Win32::UI::WindowsAndMessaging::WM_APP + 10;
pub const IDM_ROLE_BASE: usize = 2000;
pub const IDM_RESET_POS: usize = 2100;
pub const IDM_REFRESH: usize = 2101;
pub const IDM_OPEN_CONFIG: usize = 2102;
pub const IDM_AUTOSTART: usize = 2103;
pub const IDM_QUIT: usize = 2104;
pub const IDM_TOGGLE_ALL: usize = 2105;
pub const IDM_ROLL_CALL: usize = 2106;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum TrayStatus {
    Idle,
    Working,
    Waiting,
    Failed,
    UnreadDone,
}

impl TrayStatus {
    fn dot_color(self) -> Option<(u8, u8, u8)> {
        match self {
            TrayStatus::Idle => None,
            TrayStatus::Working => Some((0x38, 0xBD, 0xF8)),
            TrayStatus::Waiting => Some((0xF5, 0x9E, 0x0B)),
            TrayStatus::Failed => Some((0xEF, 0x44, 0x44)),
            TrayStatus::UnreadDone => Some((0x22, 0xC5, 0x5E)),
        }
    }

    fn tip_suffix(self) -> Option<&'static str> {
        match self {
            TrayStatus::Idle => None,
            TrayStatus::Working => Some("工作中"),
            TrayStatus::Waiting => Some("等你确认"),
            TrayStatus::Failed => Some("遇到问题"),
            TrayStatus::UnreadDone => Some("有未读回复"),
        }
    }
}

pub struct TrayIcon {
    hwnd: HWND,
    uid: u32,
    icon: HICON,
    base_tip: String,
    base_rgba: Option<Vec<u8>>,
    icon_size: u32,
    status: TrayStatus,
}

impl TrayIcon {
    pub fn create(hwnd: HWND, tip: &str, sprite: Option<&RgbaImageData>) -> Result<Self, String> {
        let icon_size = 32;
        let base_rgba = sprite.and_then(|s| build_base_rgba(s, icon_size));
        let icon = base_rgba
            .as_deref()
            .and_then(|rgba| hicon_from_rgba(rgba, icon_size))
            .unwrap_or_default();

        let mut nid = NOTIFYICONDATAW::default();
        nid.cbSize = std::mem::size_of::<NOTIFYICONDATAW>() as u32;
        nid.hWnd = hwnd;
        nid.uID = 1;
        nid.uFlags = NIF_MESSAGE
            | NIF_TIP
            | if !icon.is_invalid() {
                NIF_ICON
            } else {
                Default::default()
            };
        nid.uCallbackMessage = WM_TRAY_ICON;
        nid.hIcon = icon;
        write_tip(&mut nid, tip);

        let ok = unsafe { Shell_NotifyIconW(NIM_ADD, &nid) };
        if !ok.as_bool() {
            if !icon.is_invalid() {
                unsafe {
                    let _ = DestroyIcon(icon);
                }
            }
            return Err("Shell_NotifyIconW(NIM_ADD) failed".to_string());
        }

        Ok(Self {
            hwnd,
            uid: 1,
            icon,
            base_tip: tip.to_string(),
            base_rgba,
            icon_size,
            status: TrayStatus::Idle,
        })
    }

    pub fn set_status(&mut self, status: TrayStatus) {
        if self.status == status {
            return;
        }
        let new_icon = self.base_rgba.as_ref().and_then(|base| {
            let mut rgba = base.clone();
            if let Some(color) = status.dot_color() {
                composite_status_dot(&mut rgba, self.icon_size, color);
            }
            hicon_from_rgba(&rgba, self.icon_size)
        });

        let mut nid = NOTIFYICONDATAW::default();
        nid.cbSize = std::mem::size_of::<NOTIFYICONDATAW>() as u32;
        nid.hWnd = self.hwnd;
        nid.uID = self.uid;
        nid.uFlags = NIF_TIP
            | if new_icon.is_some() {
                NIF_ICON
            } else {
                Default::default()
            };
        if let Some(icon) = new_icon {
            nid.hIcon = icon;
        }
        let tip = match status.tip_suffix() {
            Some(suffix) => format!("{} · {suffix}", self.base_tip),
            None => self.base_tip.clone(),
        };
        write_tip(&mut nid, &tip);

        let ok = unsafe { Shell_NotifyIconW(NIM_MODIFY, &nid) };
        if ok.as_bool() {
            if let Some(icon) = new_icon {
                if !self.icon.is_invalid() {
                    unsafe {
                        let _ = DestroyIcon(self.icon);
                    }
                }
                self.icon = icon;
            }
            self.status = status;
        } else if let Some(icon) = new_icon {
            unsafe {
                let _ = DestroyIcon(icon);
            }
        }
    }
}

/// Shows the tray popup menu synchronously WITHOUT requiring any borrow on app state.
/// Returns the selected menu command ID (if any).
pub fn show_tray_popup_menu(
    hwnd: HWND,
    any_visible: bool,
    roles: &[(String, bool)],
    autostart_enabled: bool,
) -> Option<usize> {
    unsafe {
        let Ok(menu) = CreatePopupMenu() else {
            return None;
        };
        let toggle_label = to_wide(if any_visible {
            "隐藏所有宠物"
        } else {
            "显示所有宠物"
        });
        let _ = AppendMenuW(
            menu,
            MF_STRING,
            IDM_TOGGLE_ALL,
            PCWSTR(toggle_label.as_ptr()),
        );
        let _ = AppendMenuW(menu, MF_SEPARATOR, 0, PCWSTR::null());

        for (idx, (label, checked)) in roles.iter().enumerate() {
            let flags = MF_STRING | if *checked { MF_CHECKED } else { MF_UNCHECKED };
            let text = to_wide(&format!("显示 {label}"));
            let _ = AppendMenuW(menu, flags, IDM_ROLE_BASE + idx, PCWSTR(text.as_ptr()));
        }

        let _ = AppendMenuW(menu, MF_SEPARATOR, 0, PCWSTR::null());
        let roll_call = to_wide("全体点名");
        let reset = to_wide("重置所有宠物位置");
        let refresh = to_wide("立即刷新状态");
        let cfg = to_wide("打开配置目录");
        let _ = AppendMenuW(menu, MF_STRING, IDM_ROLL_CALL, PCWSTR(roll_call.as_ptr()));
        let _ = AppendMenuW(menu, MF_STRING, IDM_RESET_POS, PCWSTR(reset.as_ptr()));
        let _ = AppendMenuW(menu, MF_STRING, IDM_REFRESH, PCWSTR(refresh.as_ptr()));
        let _ = AppendMenuW(menu, MF_STRING, IDM_OPEN_CONFIG, PCWSTR(cfg.as_ptr()));

        let auto_flags = MF_STRING | if autostart_enabled { MF_CHECKED } else { MF_UNCHECKED };
        let auto_txt = to_wide("开机自启");
        let _ = AppendMenuW(menu, auto_flags, IDM_AUTOSTART, PCWSTR(auto_txt.as_ptr()));
        let _ = AppendMenuW(menu, MF_SEPARATOR, 0, PCWSTR::null());
        let quit = to_wide("退出");
        let _ = AppendMenuW(menu, MF_STRING, IDM_QUIT, PCWSTR(quit.as_ptr()));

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

impl Drop for TrayIcon {
    fn drop(&mut self) {
        unsafe {
            let mut nid = NOTIFYICONDATAW::default();
            nid.cbSize = std::mem::size_of::<NOTIFYICONDATAW>() as u32;
            nid.hWnd = self.hwnd;
            nid.uID = self.uid;
            let _ = Shell_NotifyIconW(NIM_DELETE, &nid);
            if !self.icon.is_invalid() {
                let _ = DestroyIcon(self.icon);
            }
        }
    }
}

fn to_wide(s: &str) -> Vec<u16> {
    std::ffi::OsStr::new(s)
        .encode_wide()
        .chain(std::iter::once(0))
        .collect()
}

fn write_tip(nid: &mut NOTIFYICONDATAW, tip: &str) {
    let wide: Vec<u16> = std::ffi::OsStr::new(tip).encode_wide().collect();
    let copy_len = wide.len().min(nid.szTip.len() - 1);
    nid.szTip[..copy_len].copy_from_slice(&wide[..copy_len]);
    nid.szTip[copy_len] = 0;
}

fn build_base_rgba(src: &RgbaImageData, target: u32) -> Option<Vec<u8>> {
    if src.width == 0 || src.height == 0 || target == 0 {
        return None;
    }
    let rgba = src.to_rgba_unpremultiplied();
    if src.width == target && src.height == target {
        return Some(rgba);
    }
    let mut out = vec![0u8; (target * target * 4) as usize];
    let sw = src.width as f32;
    let sh = src.height as f32;
    for y in 0..target {
        let fy = ((y as f32 + 0.5) * sh / target as f32 - 0.5).clamp(0.0, sh - 1.0);
        let y0 = fy.floor() as u32;
        let y1 = (y0 + 1).min(src.height - 1);
        let wy = fy - y0 as f32;
        for x in 0..target {
            let fx = ((x as f32 + 0.5) * sw / target as f32 - 0.5).clamp(0.0, sw - 1.0);
            let x0 = fx.floor() as u32;
            let x1 = (x0 + 1).min(src.width - 1);
            let wx = fx - x0 as f32;

            let sample = |px: u32, py: u32| -> [f32; 4] {
                let i = ((py * src.width + px) * 4) as usize;
                let a = rgba[i + 3] as f32 / 255.0;
                [rgba[i] as f32 * a, rgba[i + 1] as f32 * a, rgba[i + 2] as f32 * a, a]
            };
            let p00 = sample(x0, y0);
            let p10 = sample(x1, y0);
            let p01 = sample(x0, y1);
            let p11 = sample(x1, y1);
            let w00 = (1.0 - wx) * (1.0 - wy);
            let w10 = wx * (1.0 - wy);
            let w01 = (1.0 - wx) * wy;
            let w11 = wx * wy;
            let a = p00[3] * w00 + p10[3] * w10 + p01[3] * w01 + p11[3] * w11;
            let di = ((y * target + x) * 4) as usize;
            if a > 1e-4 {
                out[di] = ((p00[0] * w00 + p10[0] * w10 + p01[0] * w01 + p11[0] * w11) / a)
                    .round()
                    .clamp(0.0, 255.0) as u8;
                out[di + 1] = ((p00[1] * w00 + p10[1] * w10 + p01[1] * w01 + p11[1] * w11) / a)
                    .round()
                    .clamp(0.0, 255.0) as u8;
                out[di + 2] = ((p00[2] * w00 + p10[2] * w10 + p01[2] * w01 + p11[2] * w11) / a)
                    .round()
                    .clamp(0.0, 255.0) as u8;
                out[di + 3] = (a * 255.0).round().clamp(0.0, 255.0) as u8;
            }
        }
    }
    Some(out)
}

fn blend_over_straight_rgba(dst: &mut [u8], sr: u8, sg: u8, sb: u8, sa: f32) {
    if sa <= 0.0 {
        return;
    }
    let da = dst[3] as f32 / 255.0;
    let out_a = sa + da * (1.0 - sa);
    if out_a <= 1e-5 {
        dst[0] = 0;
        dst[1] = 0;
        dst[2] = 0;
        dst[3] = 0;
        return;
    }
    let dr = dst[0] as f32;
    let dg = dst[1] as f32;
    let db = dst[2] as f32;
    dst[0] = ((sr as f32 * sa + dr * da * (1.0 - sa)) / out_a)
        .round()
        .clamp(0.0, 255.0) as u8;
    dst[1] = ((sg as f32 * sa + dg * da * (1.0 - sa)) / out_a)
        .round()
        .clamp(0.0, 255.0) as u8;
    dst[2] = ((sb as f32 * sa + db * da * (1.0 - sa)) / out_a)
        .round()
        .clamp(0.0, 255.0) as u8;
    dst[3] = (out_a * 255.0).round().clamp(0.0, 255.0) as u8;
}

fn composite_status_dot(rgba: &mut [u8], size: u32, color: (u8, u8, u8)) {
    let cx = size as f32 - 7.5;
    let cy = 7.5;
    let outer_r = 7.2_f32;
    let inner_r = 5.2_f32;
    let aa = 0.75_f32;
    let (cr, cg, cb) = color;
    let (rr, rg, rb) = (0x11_u8, 0x18_u8, 0x27_u8);

    for y in 0..size {
        for x in 0..size {
            let dx = x as f32 + 0.5 - cx;
            let dy = y as f32 + 0.5 - cy;
            let d = (dx * dx + dy * dy).sqrt();
            if d > outer_r + aa {
                continue;
            }
            let idx = ((y * size + x) * 4) as usize;
            let ring_cov = ((outer_r + aa * 0.5 - d) / aa).clamp(0.0, 1.0);
            if ring_cov > 0.0 {
                blend_over_straight_rgba(&mut rgba[idx..idx + 4], rr, rg, rb, ring_cov * 0.95);
            }
            let fill_cov = ((inner_r + aa * 0.5 - d) / aa).clamp(0.0, 1.0);
            if fill_cov > 0.0 {
                blend_over_straight_rgba(&mut rgba[idx..idx + 4], cr, cg, cb, fill_cov);
            }
        }
    }
}

fn hicon_from_rgba(rgba: &[u8], target: u32) -> Option<HICON> {
    if target == 0 || rgba.len() != (target * target * 4) as usize {
        return None;
    }
    let mut bmi = BITMAPINFO::default();
    bmi.bmiHeader.biSize = std::mem::size_of::<BITMAPINFOHEADER>() as u32;
    bmi.bmiHeader.biWidth = target as i32;
    bmi.bmiHeader.biHeight = -(target as i32);
    bmi.bmiHeader.biPlanes = 1;
    bmi.bmiHeader.biBitCount = 32;
    bmi.bmiHeader.biCompression = BI_RGB.0;

    unsafe {
        let mut bits: *mut std::ffi::c_void = std::ptr::null_mut();
        let hbm_color = CreateDIBSection(None, &bmi, DIB_RGB_COLORS, &mut bits, None, 0).ok()?;
        if bits.is_null() {
            let _ = DeleteObject(hbm_color);
            return None;
        }
        let dst = std::slice::from_raw_parts_mut(bits as *mut u8, (target * target * 4) as usize);
        for (spx, dpx) in rgba.chunks_exact(4).zip(dst.chunks_exact_mut(4)) {
            dpx[0] = spx[2];
            dpx[1] = spx[1];
            dpx[2] = spx[0];
            dpx[3] = spx[3];
        }
        let mask_bytes = vec![0u8; ((target + 15) / 16 * 2 * target) as usize];
        let hbm_mask = CreateBitmap(
            target as i32,
            target as i32,
            1,
            1,
            Some(mask_bytes.as_ptr() as *const _),
        );
        let info = ICONINFO {
            fIcon: true.into(),
            xHotspot: 0,
            yHotspot: 0,
            hbmMask: hbm_mask,
            hbmColor: hbm_color,
        };
        let icon = CreateIconIndirect(&info).ok();
        let _ = DeleteObject(hbm_color);
        let _ = DeleteObject(hbm_mask);
        icon
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn composite_status_dot_draws_color_ring_and_preserves_corners() {
        let size = 32;
        let mut rgba = vec![0u8; (size * size * 4) as usize];
        let color = (0x22, 0xC5, 0x5E);
        composite_status_dot(&mut rgba, size, color);

        // Top-left and bottom-right transparent corners must stay untouched.
        assert_eq!(&rgba[0..4], &[0, 0, 0, 0]);
        let br = (((size - 1) * size + (size - 1)) * 4) as usize;
        assert_eq!(&rgba[br..br + 4], &[0, 0, 0, 0]);

        // Dot center at (24, 7) should match dot color and be opaque.
        let center = ((7 * size + 24) * 4) as usize;
        assert_eq!(rgba[center], color.0);
        assert_eq!(rgba[center + 1], color.1);
        assert_eq!(rgba[center + 2], color.2);
        assert_eq!(rgba[center + 3], 255);

        // Ring pixel at ~6.2px from center (24.5, 7.5) should be dark border.
        let ring = ((7 * size + 18) * 4) as usize;
        assert!(rgba[ring + 3] > 200);
        assert!(rgba[ring] < 0x30 && rgba[ring + 1] < 0x30 && rgba[ring + 2] < 0x40);
    }
}
