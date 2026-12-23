//! Off-screen Windows rendering. Reuse the exact private renderer without
//! exposing a preview API or adding an image dependency to the application.
#[allow(dead_code)]
#[path = "../../src/win/gdip.rs"]
mod gdip;

use std::{mem, ptr::null_mut};
use tiny_skia::Pixmap;
use victus::{draw::Cmd, ui};
use windows_sys::Win32::Graphics::Gdi::*;

pub fn render(cmds: &[Cmd], scale: f32) -> Pixmap {
    assert!((0.25..=6.0).contains(&scale), "invalid preview scale");
    let w = (ui::WIDTH * scale).round() as i32;
    let h = (ui::HEIGHT * scale).round() as i32;
    let mut image = Pixmap::new(w as u32, h as u32).expect("image allocation");
    let mut renderer = gdip::Gdip::start().expect("GDI+ startup");
    // No window or display capture. A top-down 32-bit DIB has tightly packed
    // BGRX rows. Copy it before releasing the bitmap and force opaque alpha.
    unsafe {
        let mut info: BITMAPINFO = mem::zeroed();
        info.bmiHeader.biSize = mem::size_of::<BITMAPINFOHEADER>() as u32;
        info.bmiHeader.biWidth = w;
        info.bmiHeader.biHeight = -h;
        info.bmiHeader.biPlanes = 1;
        info.bmiHeader.biBitCount = 32;
        info.bmiHeader.biCompression = BI_RGB;
        let dc = CreateCompatibleDC(null_mut());
        assert!(!dc.is_null(), "CreateCompatibleDC failed");
        let mut pixels = null_mut();
        let bitmap = CreateDIBSection(dc, &info, DIB_RGB_COLORS, &mut pixels, null_mut(), 0);
        if bitmap.is_null() {
            DeleteDC(dc);
            panic!("CreateDIBSection failed");
        }
        let previous = SelectObject(dc, bitmap);
        if previous.is_null() {
            DeleteObject(bitmap);
            DeleteDC(dc);
            panic!("SelectObject failed");
        }
        renderer.draw_fit(dc, w, h, (ui::WIDTH, ui::HEIGHT), cmds);
        GdiFlush();
        let rgba = image.data_mut();
        rgba.copy_from_slice(std::slice::from_raw_parts(pixels.cast::<u8>(), rgba.len()));
        SelectObject(dc, previous);
        DeleteObject(bitmap);
        DeleteDC(dc);
    }
    for px in image.data_mut().chunks_exact_mut(4) {
        px.swap(0, 2);
        px[3] = 255;
    }
    image
}
