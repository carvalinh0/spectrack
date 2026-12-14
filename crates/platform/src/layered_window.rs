//! Borderless, always-on-top windows with per-pixel transparency, drawn with
//! `UpdateLayeredWindow` from straight RGBA pixels.

use std::ffi::c_void;
use std::io;
use std::ptr::{null, null_mut};
use windows_sys::Win32::Foundation::{HWND, POINT, SIZE};
use windows_sys::Win32::Graphics::Gdi::{
    AC_SRC_ALPHA, AC_SRC_OVER, BI_RGB, BITMAPINFO, BITMAPINFOHEADER, BLENDFUNCTION,
    CreateCompatibleDC, CreateDIBSection, DIB_RGB_COLORS, DeleteDC, DeleteObject, GetDC, HBITMAP,
    HDC, HGDIOBJ, ReleaseDC, SelectObject,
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

/// A window's bitmap, kept between frames and made anew only when the size
/// changes: the overlay is drawn about 60 times a second while its graph
/// moves.
pub struct Surface {
    memory: HDC,
    bitmap: HBITMAP,
    /// What `memory` held before `bitmap`, selected back before deleting.
    previous: HGDIOBJ,
    bits: *mut [u8; 4],
    size: (u32, u32),
}

impl Surface {
    pub fn new() -> Self {
        Self {
            memory: null_mut(),
            bitmap: null_mut(),
            previous: null_mut(),
            bits: null_mut(),
            size: (0, 0),
        }
    }

    /// The bitmap's pixels, `width` x `height`, made anew when the size
    /// differs from the last.
    fn pixels(&mut self, width: u32, height: u32) -> io::Result<&mut [[u8; 4]]> {
        if self.bitmap.is_null() || self.size != (width, height) {
            self.release();
            self.make(width, height)?;
        }
        let count = (width * height) as usize;
        // SAFETY: `bits` points to the `width` x `height` 4-byte pixels of
        // the live DIB section, which only this surface writes to.
        Ok(unsafe { std::slice::from_raw_parts_mut(self.bits, count) })
    }

    fn make(&mut self, width: u32, height: u32) -> io::Result<()> {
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
        // SAFETY: plain calls; a null DC means one compatible with the
        // screen. What is made is kept in `self` and freed by `release`.
        unsafe {
            self.memory = CreateCompatibleDC(null_mut());
            if self.memory.is_null() {
                return Err(io::Error::last_os_error());
            }
            self.bitmap =
                CreateDIBSection(self.memory, &info, DIB_RGB_COLORS, &mut bits, null_mut(), 0);
            if self.bitmap.is_null() {
                return Err(io::Error::last_os_error());
            }
            self.previous = SelectObject(self.memory, self.bitmap);
        }
        self.bits = bits.cast();
        self.size = (width, height);
        Ok(())
    }

    fn release(&mut self) {
        // SAFETY: each handle is this surface's own, or null and skipped;
        // the bitmap is selected out before it is deleted.
        unsafe {
            if !self.memory.is_null() {
                SelectObject(self.memory, self.previous);
                DeleteDC(self.memory);
            }
            if !self.bitmap.is_null() {
                DeleteObject(self.bitmap);
            }
        }
        // Field by field: assigning a new `Surface` would drop this one,
        // which releases again.
        (self.memory, self.bitmap, self.previous) = (null_mut(), null_mut(), null_mut());
        (self.bits, self.size) = (null_mut(), (0, 0));
    }
}

impl Drop for Surface {
    fn drop(&mut self) {
        self.release();
    }
}

/// Shows `pixels` (straight RGBA, row by row, `width` x `height`), each as a
/// `scale` x `scale` block, as the window's new content and size; the
/// position stays.
pub fn update(
    window: HWND,
    surface: &mut Surface,
    pixels: &[[u8; 4]],
    (width, height): (u32, u32),
    scale: u32,
) -> io::Result<()> {
    if pixels.len() != (width * height) as usize {
        return Err(io::ErrorKind::InvalidInput.into());
    }
    let (wide, high) = (width * scale, height * scale);
    upscale_into(surface.pixels(wide, high)?, pixels, width, scale);
    let size = SIZE {
        cx: wide as i32,
        cy: high as i32,
    };
    let origin = POINT { x: 0, y: 0 };
    let blend = BLENDFUNCTION {
        BlendOp: AC_SRC_OVER as u8,
        BlendFlags: 0,
        SourceConstantAlpha: u8::MAX,
        AlphaFormat: AC_SRC_ALPHA as u8,
    };
    // SAFETY: the screen DC is released before returning; the surface's DC
    // holds a bitmap of `size`.
    let updated = unsafe {
        let screen = GetDC(null_mut());
        let updated = UpdateLayeredWindow(
            window,
            screen,
            null(),
            &size,
            surface.memory,
            &origin,
            0,
            &blend,
            ULW_ALPHA,
        );
        ReleaseDC(null_mut(), screen);
        updated
    };
    if updated == 0 {
        return Err(io::Error::last_os_error());
    }
    Ok(())
}

/// Nearest neighbour into premultiplied BGRA: each pixel of `pixels`, rows
/// `width` long, becomes a `scale` x `scale` block of `target`.
fn upscale_into(target: &mut [[u8; 4]], pixels: &[[u8; 4]], width: u32, scale: u32) {
    let wide = (width * scale) as usize;
    for (at, to) in target.iter_mut().enumerate() {
        let (x, y) = (at % wide, at / wide);
        let from = (y / scale as usize) * width as usize + x / scale as usize;
        *to = premultiplied_bgra(pixels[from]);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn pixels_that_do_not_match_the_size_are_refused() {
        let mut surface = Surface::new();
        let pixels = [[0; 4]; 3];
        let error = update(null_mut(), &mut surface, &pixels, (2, 2), 1).unwrap_err();
        assert_eq!(error.kind(), io::ErrorKind::InvalidInput);
        assert!(surface.bitmap.is_null());
    }

    #[test]
    fn each_pixel_becomes_a_block_of_the_scale() {
        let (red, blue) = ([255, 0, 0, 255], [0, 0, 255, 255]);
        let mut target = [[9; 4]; 8];
        upscale_into(&mut target, &[red, blue], 2, 2);
        let (r, b) = ([0, 0, 255, 255], [255, 0, 0, 255]);
        assert_eq!(target, [r, r, b, b, r, r, b, b]);
    }

    #[test]
    fn a_surface_is_made_anew_only_for_another_size() {
        let mut surface = Surface::new();
        assert_eq!(surface.pixels(3, 2).unwrap().len(), 6);
        let bitmap = surface.bitmap;
        surface.pixels(3, 2).unwrap()[5] = [1, 2, 3, 4];
        assert_eq!(surface.bitmap, bitmap);
        assert_eq!(surface.pixels(3, 2).unwrap()[5], [1, 2, 3, 4]);
        assert_eq!(surface.pixels(4, 4).unwrap().len(), 16);
        assert_eq!(surface.size, (4, 4));
    }

    #[test]
    fn premultiplies_and_swaps_to_bgra() {
        assert_eq!(premultiplied_bgra([255, 128, 0, 255]), [0, 128, 255, 255]);
        assert_eq!(premultiplied_bgra([200, 100, 50, 128]), [25, 50, 100, 128]);
        assert_eq!(premultiplied_bgra([255, 255, 255, 0]), [0, 0, 0, 0]);
    }
}
