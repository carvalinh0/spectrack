//! Borderless, always-on-top windows with per-pixel transparency, drawn with
//! `UpdateLayeredWindow` from straight RGBA pixels.

use std::ffi::c_void;
use std::io;
use std::ptr::{null, null_mut};
use windows_sys::Win32::Foundation::{HWND, POINT, SIZE};
use windows_sys::Win32::Graphics::Gdi::{
    AC_SRC_ALPHA, AC_SRC_OVER, BI_RGB, BITMAPINFO, BITMAPINFOHEADER, BLENDFUNCTION,
    CreateCompatibleDC, CreateDIBSection, DIB_RGB_COLORS, DeleteDC, DeleteObject, GetDC, HDC,
    ReleaseDC, SelectObject,
};
use windows_sys::Win32::System::LibraryLoader::GetModuleHandleW;
use windows_sys::Win32::UI::WindowsAndMessaging::{
    CreateWindowExW, IDC_ARROW, LoadCursorW, RegisterClassW, ULW_ALPHA, UpdateLayeredWindow,
    WINDOW_EX_STYLE, WNDCLASSW, WNDPROC, WS_EX_LAYERED, WS_POPUP,
};

/// Creates a hidden layered popup of its own window class.
pub fn create(class_name: &str, procedure: WNDPROC, style: WINDOW_EX_STYLE) -> io::Result<HWND> {
    let class = wide(class_name);
    // SAFETY: every pointer passed lives until the call returns; the class
    // and window are created and used on this thread only.
    let window = unsafe {
        let instance = GetModuleHandleW(null());
        let class_info = WNDCLASSW {
            lpfnWndProc: procedure,
            hInstance: instance,
            hCursor: LoadCursorW(null_mut(), IDC_ARROW),
            lpszClassName: class.as_ptr(),
            ..std::mem::zeroed()
        };
        if RegisterClassW(&class_info) == 0 {
            return Err(io::Error::last_os_error());
        }
        CreateWindowExW(
            WS_EX_LAYERED | style,
            class.as_ptr(),
            class.as_ptr(),
            WS_POPUP,
            0,
            0,
            0,
            0,
            null_mut(),
            null_mut(),
            instance,
            null(),
        )
    };
    if window.is_null() {
        return Err(io::Error::last_os_error());
    }
    Ok(window)
}

fn wide(text: &str) -> Vec<u16> {
    text.encode_utf16().chain(std::iter::once(0)).collect()
}

/// `UpdateLayeredWindow` wants premultiplied BGRA.
fn premultiplied_bgra([r, g, b, a]: [u8; 4]) -> [u8; 4] {
    let scale = |channel: u8| ((u16::from(channel) * u16::from(a) + 127) / 255) as u8;
    [scale(b), scale(g), scale(r), a]
}

/// Shows `pixels` (straight RGBA, row by row) as the window's new content and
/// size; the position stays.
pub fn update(window: HWND, pixels: &[[u8; 4]], width: u32, height: u32) -> io::Result<()> {
    // SAFETY: the screen DC is released and the memory DC and bitmap are
    // deleted before returning; the bitmap is selected out first.
    unsafe {
        let screen = GetDC(null_mut());
        let memory = CreateCompatibleDC(screen);
        let result = draw_into(window, screen, memory, pixels, width, height);
        DeleteDC(memory);
        ReleaseDC(null_mut(), screen);
        result
    }
}

fn draw_into(
    window: HWND,
    screen: HDC,
    memory: HDC,
    pixels: &[[u8; 4]],
    width: u32,
    height: u32,
) -> io::Result<()> {
    // SAFETY: BITMAPINFO is plain data, valid when all zero.
    let mut info: BITMAPINFO = unsafe { std::mem::zeroed() };
    info.bmiHeader = BITMAPINFOHEADER {
        biSize: size_of::<BITMAPINFOHEADER>() as u32,
        biWidth: width as i32,
        // Negative height: rows top to bottom, like the canvas.
        biHeight: -(height as i32),
        biPlanes: 1,
        biBitCount: 32,
        biCompression: BI_RGB,
        ..info.bmiHeader
    };
    let mut bits: *mut c_void = null_mut();
    // SAFETY: `info` describes a 32-bit top-down bitmap of `width` x `height`,
    // so `bits` points to exactly `pixels.len()` writable 4-byte pixels.
    unsafe {
        let bitmap = CreateDIBSection(memory, &info, DIB_RGB_COLORS, &mut bits, null_mut(), 0);
        if bitmap.is_null() {
            return Err(io::Error::last_os_error());
        }
        let target = std::slice::from_raw_parts_mut(bits.cast::<[u8; 4]>(), pixels.len());
        for (to, from) in target.iter_mut().zip(pixels) {
            *to = premultiplied_bgra(*from);
        }
        let previous = SelectObject(memory, bitmap);
        let size = SIZE {
            cx: width as i32,
            cy: height as i32,
        };
        let origin = POINT { x: 0, y: 0 };
        let blend = BLENDFUNCTION {
            BlendOp: AC_SRC_OVER as u8,
            BlendFlags: 0,
            SourceConstantAlpha: u8::MAX,
            AlphaFormat: AC_SRC_ALPHA as u8,
        };
        let updated = UpdateLayeredWindow(
            window,
            screen,
            null(),
            &size,
            memory,
            &origin,
            0,
            &blend,
            ULW_ALPHA,
        );
        SelectObject(memory, previous);
        DeleteObject(bitmap);
        if updated == 0 {
            return Err(io::Error::last_os_error());
        }
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn premultiplies_and_swaps_to_bgra() {
        assert_eq!(premultiplied_bgra([255, 128, 0, 255]), [0, 128, 255, 255]);
        assert_eq!(premultiplied_bgra([200, 100, 50, 128]), [25, 50, 100, 128]);
        assert_eq!(premultiplied_bgra([255, 255, 255, 0]), [0, 0, 0, 0]);
    }
}
