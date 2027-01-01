use crate::layered_pet::scale_px;
use std::os::windows::ffi::OsStrExt;
use windows::core::{w, PCWSTR};
use windows::Win32::Foundation::{COLORREF, HWND, LPARAM, LRESULT, POINT, RECT, SIZE, WPARAM};
use windows::Win32::Graphics::Gdi::{
    CreateCompatibleDC, CreateDIBSection, CreateFontW, DeleteDC, DeleteObject, DrawTextW,
    SelectObject, SetBkMode, SetTextColor, BITMAPINFO, BITMAPINFOHEADER, BI_RGB, BLENDFUNCTION,
    CLEARTYPE_QUALITY, DIB_RGB_COLORS, DT_CENTER, DT_SINGLELINE, DT_VCENTER, FW_MEDIUM,
    TRANSPARENT,
};
use windows::Win32::System::LibraryLoader::GetModuleHandleW;
use windows::Win32::UI::WindowsAndMessaging::{
    CreateWindowExW, DefWindowProcW, DestroyWindow, RegisterClassW, SetWindowPos, ShowWindow,
    UpdateLayeredWindow, HWND_TOPMOST, SWP_NOACTIVATE, SWP_NOSIZE, SWP_SHOWWINDOW, SW_HIDE,
    ULW_ALPHA, WNDCLASSW, WS_EX_LAYERED, WS_EX_NOACTIVATE, WS_EX_TOOLWINDOW, WS_EX_TOPMOST,
    WS_EX_TRANSPARENT, WS_POPUP,
};

unsafe extern "system" fn tooltip_wnd_proc(
    hwnd: HWND,
    msg: u32,
    wparam: WPARAM,
    lparam: LPARAM,
) -> LRESULT {
    DefWindowProcW(hwnd, msg, wparam, lparam)
}

const TOOLTIP_CLASS: PCWSTR = w!("AgentDesktopPetTooltip");
const AC_SRC_OVER: u8 = 0x00;
const AC_SRC_ALPHA: u8 = 0x01;

pub struct TooltipWindow {
    hwnd: HWND,
    visible: bool,
    last_text: String,
    last_dpi: u32,
    last_w: i32,
    last_h: i32,
    last_x: i32,
    last_y: i32,
}

impl TooltipWindow {
    pub fn create() -> Result<Self, String> {
        unsafe {
            let hinst = GetModuleHandleW(None).unwrap_or_default();
            let wc = WNDCLASSW {
                lpfnWndProc: Some(tooltip_wnd_proc),
                hInstance: hinst.into(),
                lpszClassName: TOOLTIP_CLASS,
                ..Default::default()
            };
            let _ = RegisterClassW(&wc);

            let hwnd = CreateWindowExW(
                WS_EX_LAYERED
                    | WS_EX_TOPMOST
                    | WS_EX_TOOLWINDOW
                    | WS_EX_NOACTIVATE
                    | WS_EX_TRANSPARENT,
                TOOLTIP_CLASS,
                w!(""),
                WS_POPUP,
                0,
                0,
                200,
                30,
                HWND::default(),
                None,
                hinst,
                None,
            )
            .map_err(|e| format!("create tooltip hwnd failed: {e}"))?;

            Ok(Self {
                hwnd,
                visible: false,
                last_text: String::new(),
                last_dpi: 96,
                last_w: 0,
                last_h: 0,
                last_x: 0,
                last_y: 0,
            })
        }
    }

    pub fn show(&mut self, text: &str, anchor_center_x: i32, anchor_top_y: i32, dpi: u32) {
        let gap = scale_px(4, dpi);
        let unchanged = self.last_text == text && self.last_dpi == dpi && self.last_w > 0;
        if self.visible && unchanged {
            let dst_x = anchor_center_x - self.last_w / 2;
            let dst_y = compute_bubble_y(anchor_top_y, self.last_h, gap);
            if dst_x == self.last_x && dst_y == self.last_y {
                return;
            }
            unsafe {
                let _ = SetWindowPos(
                    self.hwnd,
                    HWND_TOPMOST,
                    dst_x,
                    dst_y,
                    0,
                    0,
                    SWP_NOSIZE | SWP_NOACTIVATE,
                );
            }
            self.last_x = dst_x;
            self.last_y = dst_y;
            return;
        }

        if unchanged && !self.visible {
            let dst_x = anchor_center_x - self.last_w / 2;
            let dst_y = compute_bubble_y(anchor_top_y, self.last_h, gap);
            unsafe {
                // Show and raise to topmost in a single call so newly shown bubbles stay above pets.
                let _ = SetWindowPos(
                    self.hwnd,
                    HWND_TOPMOST,
                    dst_x,
                    dst_y,
                    0,
                    0,
                    SWP_NOSIZE | SWP_NOACTIVATE | SWP_SHOWWINDOW,
                );
            }
            self.last_x = dst_x;
            self.last_y = dst_y;
            self.visible = true;
            return;
        }

        let wide: Vec<u16> = std::ffi::OsStr::new(text).encode_wide().collect();
        let char_w = scale_px(13, dpi);
        let pad_w = scale_px(28, dpi);
        let w = ((wide.len() as i32 * char_w) + pad_w)
            .clamp(scale_px(96, dpi), scale_px(420, dpi));
        let h = scale_px(30, dpi).max(20);
        let font_h = -scale_px(13, dpi).max(10);
        let pad_x = scale_px(8, dpi);
        let radius = 10.0f32 * (dpi as f32 / 96.0);

        unsafe {
            let mem_dc = CreateCompatibleDC(None);
            let mut bmi = BITMAPINFO::default();
            bmi.bmiHeader.biSize = std::mem::size_of::<BITMAPINFOHEADER>() as u32;
            bmi.bmiHeader.biWidth = w;
            bmi.bmiHeader.biHeight = -h;
            bmi.bmiHeader.biPlanes = 1;
            bmi.bmiHeader.biBitCount = 32;
            bmi.bmiHeader.biCompression = BI_RGB.0;

            let mut bits: *mut std::ffi::c_void = std::ptr::null_mut();
            let Ok(bmp) = CreateDIBSection(mem_dc, &bmi, DIB_RGB_COLORS, &mut bits, None, 0) else {
                let _ = DeleteDC(mem_dc);
                return;
            };
            if bits.is_null() {
                let _ = DeleteObject(bmp);
                let _ = DeleteDC(mem_dc);
                return;
            }
            let old_bmp = SelectObject(mem_dc, bmp);

            let pixels = std::slice::from_raw_parts_mut(bits as *mut u8, (w * h * 4) as usize);
            pixels.fill(0);

            let font_name: Vec<u16> = std::ffi::OsStr::new("Microsoft YaHei UI")
                .encode_wide()
                .chain(std::iter::once(0))
                .collect();
            let font = CreateFontW(
                font_h,
                0,
                0,
                0,
                FW_MEDIUM.0 as i32,
                0,
                0,
                0,
                1,
                0,
                0,
                CLEARTYPE_QUALITY.0 as u32,
                0,
                PCWSTR(font_name.as_ptr()),
            );
            let old_font = SelectObject(mem_dc, font);
            let _ = SetBkMode(mem_dc, TRANSPARENT);
            let _ = SetTextColor(mem_dc, COLORREF(0x00FF_FFFF));
            let mut rc = RECT {
                left: pad_x,
                top: 0,
                right: w - pad_x,
                bottom: h,
            };
            let mut text_mut = wide;
            let _ = DrawTextW(
                mem_dc,
                &mut text_mut,
                &mut rc,
                DT_CENTER | DT_VCENTER | DT_SINGLELINE,
            );
            SelectObject(mem_dc, old_font);
            let _ = DeleteObject(font);

            let bg_a = 212.0f32 / 255.0;
            let bg_r = 28.0f32 * bg_a;
            let bg_g = 30.0f32 * bg_a;
            let bg_b = 36.0f32 * bg_a;

            for y in 0..h {
                for x in 0..w {
                    let coverage = rounded_rect_alpha(
                        x as f32 + 0.5,
                        y as f32 + 0.5,
                        w as f32,
                        h as f32,
                        radius,
                    );
                    let idx = ((y * w + x) * 4) as usize;
                    if coverage <= 0.0 {
                        pixels[idx..idx + 4].fill(0);
                        continue;
                    }
                    let ink = (pixels[idx] as f32)
                        .max(pixels[idx + 1] as f32)
                        .max(pixels[idx + 2] as f32)
                        / 255.0;
                    let text_a = ink * coverage;
                    let base_a = bg_a * coverage;
                    let out_a = (text_a + base_a * (1.0 - text_a)).clamp(0.0, 1.0);
                    let out_r =
                        (245.0 * text_a + bg_r * coverage * (1.0 - text_a)).clamp(0.0, 255.0);
                    let out_g =
                        (247.0 * text_a + bg_g * coverage * (1.0 - text_a)).clamp(0.0, 255.0);
                    let out_b =
                        (250.0 * text_a + bg_b * coverage * (1.0 - text_a)).clamp(0.0, 255.0);
                    pixels[idx] = out_b as u8;
                    pixels[idx + 1] = out_g as u8;
                    pixels[idx + 2] = out_r as u8;
                    pixels[idx + 3] = (out_a * 255.0) as u8;
                }
            }

            let dst_x = anchor_center_x - w / 2;
            let dst_y = compute_bubble_y(anchor_top_y, h, gap);
            let dst_pt = POINT { x: dst_x, y: dst_y };
            let src_pt = POINT { x: 0, y: 0 };
            let size = SIZE { cx: w, cy: h };
            let blend = BLENDFUNCTION {
                BlendOp: AC_SRC_OVER,
                BlendFlags: 0,
                SourceConstantAlpha: 255,
                AlphaFormat: AC_SRC_ALPHA,
            };

            let _ = UpdateLayeredWindow(
                self.hwnd,
                None,
                Some(&dst_pt),
                Some(&size),
                mem_dc,
                Some(&src_pt),
                COLORREF(0),
                Some(&blend),
                ULW_ALPHA,
            );
            let _ = SetWindowPos(
                self.hwnd,
                HWND_TOPMOST,
                dst_x,
                dst_y,
                w,
                h,
                SWP_NOACTIVATE | SWP_SHOWWINDOW,
            );
            self.visible = true;

            SelectObject(mem_dc, old_bmp);
            let _ = DeleteObject(bmp);
            let _ = DeleteDC(mem_dc);

            self.last_text.clear();
            self.last_text.push_str(text);
            self.last_dpi = dpi;
            self.last_w = w;
            self.last_h = h;
            self.last_x = dst_x;
            self.last_y = dst_y;
        }
    }

    pub fn hide(&mut self) {
        if self.visible {
            unsafe {
                let _ = ShowWindow(self.hwnd, SW_HIDE);
            }
            self.visible = false;
        }
    }
}

impl Drop for TooltipWindow {
    fn drop(&mut self) {
        if !self.hwnd.is_invalid() {
            unsafe {
                let _ = DestroyWindow(self.hwnd);
            }
        }
    }
}

fn compute_bubble_y(anchor_top_y: i32, h: i32, gap: i32) -> i32 {
    let raw = anchor_top_y - h - gap;
    if anchor_top_y >= 0 {
        raw.max(4)
    } else {
        raw
    }
}

fn rounded_rect_alpha(px: f32, py: f32, w: f32, h: f32, r: f32) -> f32 {
    let cx = px.clamp(r, w - r);
    let cy = py.clamp(r, h - r);
    let dx = px - cx;
    let dy = py - cy;
    let dist = (dx * dx + dy * dy).sqrt();
    (r + 0.5 - dist).clamp(0.0, 1.0)
}
