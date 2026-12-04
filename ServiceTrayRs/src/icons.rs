use crate::config::exe_dir;
use std::ffi::c_void;
use std::mem::size_of;
use windows::core::{HSTRING, PCWSTR};
use windows::Win32::Foundation::{HINSTANCE, HWND};
use windows::Win32::Graphics::Gdi::{
    CreateBitmap, CreateCompatibleDC, CreateDIBSection, DeleteDC, DeleteObject, GdiFlush, GetDC,
    ReleaseDC, SelectObject, BITMAPINFO, BITMAPINFOHEADER, BI_RGB, DIB_RGB_COLORS, HBITMAP, HDC,
};
use windows::Win32::UI::WindowsAndMessaging::{
    CreateIconIndirect, DestroyIcon, DrawIconEx, LoadIconW, LoadImageW, DI_NORMAL, HICON,
    ICONINFO, IDI_APPLICATION, IMAGE_ICON, LR_DEFAULTCOLOR, LR_LOADFROMFILE,
};

pub const COLOR_RUNNING: (u8, u8, u8) = (34, 197, 94);  // Vibrant Green
pub const COLOR_ORANGE: (u8, u8, u8) = (249, 115, 22);  // Vibrant Orange
pub const COLOR_MIXED: (u8, u8, u8) = (250, 204, 21);   // Vibrant Yellow
pub const COLOR_STOPPED: (u8, u8, u8) = (239, 68, 68);  // Vibrant Red

pub fn create_circle_bitmap(rgb: (u8, u8, u8), size: i32) -> HBITMAP {
    unsafe {
        let h_screen_dc = GetDC(HWND::default());
        let h_mem_dc = CreateCompatibleDC(h_screen_dc);

        let mut bi = BITMAPINFO::default();
        bi.bmiHeader.biSize = size_of::<BITMAPINFOHEADER>() as u32;
        bi.bmiHeader.biWidth = size;
        bi.bmiHeader.biHeight = size;
        bi.bmiHeader.biPlanes = 1;
        bi.bmiHeader.biBitCount = 32;
        bi.bmiHeader.biCompression = BI_RGB.0;

        let mut p_bits: *mut c_void = std::ptr::null_mut();
        let Ok(h_bmp) = CreateDIBSection(h_mem_dc, &bi, DIB_RGB_COLORS, &mut p_bits, None, 0) else {
            let _ = DeleteDC(h_mem_dc);
            let _ = ReleaseDC(HWND::default(), h_screen_dc);
            return HBITMAP::default();
        };

        if h_bmp.is_invalid() || p_bits.is_null() {
            let _ = DeleteDC(h_mem_dc);
            let _ = ReleaseDC(HWND::default(), h_screen_dc);
            return HBITMAP::default();
        }

        let pixels = std::slice::from_raw_parts_mut(p_bits as *mut u32, (size * size) as usize);
        let cx = (size as f32 - 1.0) / 2.0;
        let cy = (size as f32 - 1.0) / 2.0;
        let r = (size as f32 / 2.0) - 2.5;

        let (red, green, blue) = (rgb.0 as f32, rgb.1 as f32, rgb.2 as f32);

        for y in 0..size {
            for x in 0..size {
                let dx = x as f32 - cx;
                let dy = y as f32 - cy;
                let dist = (dx * dx + dy * dy).sqrt();
                let idx = (y * size + x) as usize;
                if dist <= r {
                    let alpha = if dist <= r - 1.0 { 1.0 } else { r - dist };
                    let a = (alpha * 255.0) as u32;
                    let r_b = (red * alpha) as u32;
                    let g_b = (green * alpha) as u32;
                    let b_b = (blue * alpha) as u32;
                    pixels[idx] = (a << 24) | (r_b << 16) | (g_b << 8) | b_b;
                } else {
                    pixels[idx] = 0;
                }
            }
        }

        let _ = DeleteDC(h_mem_dc);
        let _ = ReleaseDC(HWND::default(), h_screen_dc);
        h_bmp
    }
}

pub fn load_base_icon(h_inst: HINSTANCE) -> (HICON, bool) {
    unsafe {
        // Resource ID 1 embedded by winresource
        if let Ok(handle) = LoadImageW(
            h_inst,
            PCWSTR(1usize as *const u16),
            IMAGE_ICON,
            32,
            32,
            LR_DEFAULTCOLOR,
        ) {
            if !handle.is_invalid() {
                return (HICON(handle.0), true);
            }
        }

        let ico_path = exe_dir().join("gear.ico");
        let wpath = HSTRING::from(ico_path.as_os_str());
        if let Ok(handle) = LoadImageW(
            HINSTANCE::default(),
            &wpath,
            IMAGE_ICON,
            32,
            32,
            LR_LOADFROMFILE,
        ) {
            if !handle.is_invalid() {
                return (HICON(handle.0), true);
            }
        }

        let fallback = LoadIconW(HINSTANCE::default(), IDI_APPLICATION).unwrap_or_default();
        (fallback, false)
    }
}

pub fn create_status_tray_icon(base_icon: HICON, rgb: (u8, u8, u8), size: i32) -> HICON {
    if base_icon.is_invalid() {
        return HICON::default();
    }

    unsafe {
        let h_screen_dc = GetDC(HWND::default());
        let h_dc_black = CreateCompatibleDC(h_screen_dc);
        let h_dc_white = CreateCompatibleDC(h_screen_dc);

        let mut bi = BITMAPINFO::default();
        bi.bmiHeader.biSize = size_of::<BITMAPINFOHEADER>() as u32;
        bi.bmiHeader.biWidth = size;
        bi.bmiHeader.biHeight = -size; // top-down
        bi.bmiHeader.biPlanes = 1;
        bi.bmiHeader.biBitCount = 32;
        bi.bmiHeader.biCompression = BI_RGB.0;

        let mut p_black: *mut c_void = std::ptr::null_mut();
        let mut p_white: *mut c_void = std::ptr::null_mut();
        let mut p_out: *mut c_void = std::ptr::null_mut();

        let h_bmp_black = CreateDIBSection(HDC::default(), &bi, DIB_RGB_COLORS, &mut p_black, None, 0).ok();
        let h_bmp_white = CreateDIBSection(HDC::default(), &bi, DIB_RGB_COLORS, &mut p_white, None, 0).ok();
        let h_bmp_color = CreateDIBSection(HDC::default(), &bi, DIB_RGB_COLORS, &mut p_out, None, 0).ok();

        let (Some(hb), Some(hw), Some(hc)) = (h_bmp_black, h_bmp_white, h_bmp_color) else {
            if let Some(h) = h_bmp_black { let _ = DeleteObject(h); }
            if let Some(h) = h_bmp_white { let _ = DeleteObject(h); }
            if let Some(h) = h_bmp_color { let _ = DeleteObject(h); }
            let _ = DeleteDC(h_dc_black);
            let _ = DeleteDC(h_dc_white);
            let _ = ReleaseDC(HWND::default(), h_screen_dc);
            return HICON::default();
        };

        if p_black.is_null() || p_white.is_null() || p_out.is_null() {
            let _ = DeleteObject(hb);
            let _ = DeleteObject(hw);
            let _ = DeleteObject(hc);
            let _ = DeleteDC(h_dc_black);
            let _ = DeleteDC(h_dc_white);
            let _ = ReleaseDC(HWND::default(), h_screen_dc);
            return HICON::default();
        }

        let total_pixels = (size * size) as usize;
        let black_bits = std::slice::from_raw_parts_mut(p_black as *mut u32, total_pixels);
        let white_bits = std::slice::from_raw_parts_mut(p_white as *mut u32, total_pixels);
        let out_bits = std::slice::from_raw_parts_mut(p_out as *mut u32, total_pixels);

        black_bits.fill(0x0000_0000);
        white_bits.fill(0x00FF_FFFF);

        let old_black = SelectObject(h_dc_black, hb);
        let _ = DrawIconEx(h_dc_black, 0, 0, base_icon, size, size, 0, None, DI_NORMAL);
        SelectObject(h_dc_black, old_black);

        let old_white = SelectObject(h_dc_white, hw);
        let _ = DrawIconEx(h_dc_white, 0, 0, base_icon, size, size, 0, None, DI_NORMAL);
        SelectObject(h_dc_white, old_white);

        let _ = GdiFlush();

        let mask_stride = (((size + 15) / 16) * 2) as usize;
        let mut mask_bytes = vec![0u8; mask_stride * (size as usize)];

        let s = size as f32;
        let cx = s * (22.5 / 32.0);
        let cy = s * (22.5 / 32.0);
        let r_outer = s * (9.0 / 32.0);
        let r_inner = s * (7.0 / 32.0);
        let hl_cx = cx - s * (2.3 / 32.0);
        let hl_cy = cy - s * (2.3 / 32.0);
        let hl_radius = s * (2.2 / 32.0);

        let (dot_base_r, dot_base_g, dot_base_b) = (rgb.0 as f32, rgb.1 as f32, rgb.2 as f32);

        for y in 0..size {
            for x in 0..size {
                let idx = (y * size + x) as usize;
                let bp = black_bits[idx];
                let wp = white_bits[idx];

                let br = ((bp >> 16) & 0xFF) as i32;
                let bg = ((bp >> 8) & 0xFF) as i32;
                let bb = (bp & 0xFF) as i32;

                let wr = ((wp >> 16) & 0xFF) as i32;
                let wg = ((wp >> 8) & 0xFF) as i32;
                let wb = (wp & 0xFF) as i32;

                let diff = ((wr - br) + (wg - bg) + (wb - bb)) / 3;
                let a_int = (255 - diff).clamp(0, 255);
                let base_a = a_int as f32 / 255.0;
                let (base_r, base_g, base_b) = if a_int > 0 {
                    (
                        (br as f32 * 255.0 / a_int as f32).clamp(0.0, 255.0),
                        (bg as f32 * 255.0 / a_int as f32).clamp(0.0, 255.0),
                        (bb as f32 * 255.0 / a_int as f32).clamp(0.0, 255.0),
                    )
                } else {
                    (0.0, 0.0, 0.0)
                };

                let dx = x as f32 - cx;
                let dy = y as f32 - cy;
                let dist = (dx * dx + dy * dy).sqrt();

                let bezel_alpha = (r_outer - dist).clamp(0.0, 1.0);
                let dot_alpha = (r_inner - dist).clamp(0.0, 1.0);

                let hx = x as f32 - hl_cx;
                let hy = y as f32 - hl_cy;
                let hdist = (hx * hx + hy * hy).sqrt();
                let spec = ((hl_radius - hdist) / hl_radius).clamp(0.0, 1.0) * 0.35;

                let dot_r = dot_base_r * (1.0 - spec) + 255.0 * spec;
                let dot_g = dot_base_g * (1.0 - spec) + 255.0 * spec;
                let dot_b = dot_base_b * (1.0 - spec) + 255.0 * spec;

                let badge_r = dot_r * dot_alpha + 18.0 * (1.0 - dot_alpha);
                let badge_g = dot_g * dot_alpha + 20.0 * (1.0 - dot_alpha);
                let badge_b = dot_b * dot_alpha + 26.0 * (1.0 - dot_alpha);
                let badge_a = bezel_alpha;

                let out_a = badge_a + base_a * (1.0 - badge_a);
                let (mut out_r, mut out_g, mut out_b) = (0.0f32, 0.0f32, 0.0f32);
                if out_a > 0.001 {
                    let bg_factor = base_a * (1.0 - badge_a);
                    out_r = (badge_r * badge_a + base_r * bg_factor) / out_a;
                    out_g = (badge_g * badge_a + base_g * bg_factor) / out_a;
                    out_b = (badge_b * badge_a + base_b * bg_factor) / out_a;
                }

                let a_byte = (out_a * 255.0).round().clamp(0.0, 255.0) as u32;
                let r_byte = out_r.round().clamp(0.0, 255.0) as u32;
                let g_byte = out_g.round().clamp(0.0, 255.0) as u32;
                let b_byte = out_b.round().clamp(0.0, 255.0) as u32;

                out_bits[idx] = (a_byte << 24) | (r_byte << 16) | (g_byte << 8) | b_byte;
                if a_byte == 0 {
                    mask_bytes[(y as usize) * mask_stride + ((x as usize) >> 3)] |= 0x80 >> (x & 7);
                }
            }
        }

        let h_bmp_mask = CreateBitmap(size, size, 1, 1, Some(mask_bytes.as_ptr() as *const c_void));
        let h_result = if !h_bmp_mask.is_invalid() {
            let ii = ICONINFO {
                fIcon: true.into(),
                xHotspot: 0,
                yHotspot: 0,
                hbmMask: h_bmp_mask,
                hbmColor: hc,
            };
            let res = CreateIconIndirect(&ii).unwrap_or_default();
            let _ = DeleteObject(h_bmp_mask);
            res
        } else {
            HICON::default()
        };

        let _ = DeleteObject(hc);
        let _ = DeleteObject(hb);
        let _ = DeleteObject(hw);
        let _ = DeleteDC(h_dc_black);
        let _ = DeleteDC(h_dc_white);
        let _ = ReleaseDC(HWND::default(), h_screen_dc);

        h_result
    }
}

pub fn safe_destroy_icon(icon: &mut HICON) {
    if !icon.is_invalid() {
        unsafe {
            let _ = DestroyIcon(*icon);
        }
        *icon = HICON::default();
    }
}

pub fn safe_delete_bitmap(bmp: &mut HBITMAP) {
    if !bmp.is_invalid() {
        unsafe {
            let _ = DeleteObject(*bmp);
        }
        *bmp = HBITMAP::default();
    }
}
