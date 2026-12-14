//! Administrator rights, which the ETW session behind the frames and the
//! PawnIO driver need. Spectrack asks for them through UAC when it opens
//! (user ruling, 2026-12-13) and does not run without them (user ruling,
//! 2026-12-14): nearly every metric worth an overlay needs them.

use std::ffi::OsStr;
use std::io;
use std::os::windows::ffi::OsStrExt;
use std::os::windows::io::{AsRawHandle, FromRawHandle, OwnedHandle};
use windows_sys::Win32::Security::{
    GetTokenInformation, TOKEN_ELEVATION, TOKEN_QUERY, TokenElevation,
};
use windows_sys::Win32::System::Threading::{GetCurrentProcess, OpenProcessToken};
use windows_sys::Win32::UI::Shell::{SHELLEXECUTEINFOW, ShellExecuteExW};
use windows_sys::Win32::UI::WindowsAndMessaging::{
    MB_ICONERROR, MB_OK, MessageBoxW, SW_SHOWMINNOACTIVE,
};

/// Starts an elevated copy of this program through UAC when this one is
/// not elevated. `Ok(true)` means it started and this one should end;
/// `Ok(false)` that this one is already elevated. An error, such as the
/// user declining (`ERROR_CANCELLED`), means no copy has the rights.
pub fn relaunch_elevated() -> io::Result<bool> {
    if elevated() {
        return Ok(false);
    }
    let executable = std::env::current_exe()?;
    let directory = std::env::current_dir()?;
    let (verb, file, directory) = (
        wide("runas".as_ref()),
        wide(executable.as_os_str()),
        wide(directory.as_os_str()),
    );
    // SAFETY: zero is valid for this plain C struct.
    let mut info: SHELLEXECUTEINFOW = unsafe { std::mem::zeroed() };
    info.cbSize = size_of::<SHELLEXECUTEINFOW>() as u32;
    info.lpVerb = verb.as_ptr();
    info.lpFile = file.as_ptr();
    info.lpDirectory = directory.as_ptr();
    // Starts in the background, as the program will from the tray.
    info.nShow = SW_SHOWMINNOACTIVE;
    // SAFETY: `info` and the strings it points to outlive the call.
    if unsafe { ShellExecuteExW(&mut info) } == 0 {
        return Err(io::Error::last_os_error());
    }
    Ok(true)
}

/// Tells the user why the program ends, in a window of Windows' own, since
/// nothing of Spectrack's is on screen yet.
pub fn alert(text: &str) {
    let (title, text) = (wide("Spectrack".as_ref()), wide(text.as_ref()));
    // SAFETY: both strings are null-terminated and outlive the call; a
    // null owner makes the box stand alone.
    unsafe {
        MessageBoxW(
            std::ptr::null_mut(),
            text.as_ptr(),
            title.as_ptr(),
            MB_ICONERROR | MB_OK,
        )
    };
}

/// Whether this process runs with administrator rights.
pub(crate) fn elevated() -> bool {
    let mut token = std::ptr::null_mut();
    // SAFETY: the pseudo handle of this process needs no closing; `token`
    // is written on success.
    if unsafe { OpenProcessToken(GetCurrentProcess(), TOKEN_QUERY, &mut token) } == 0 {
        return false;
    }
    // SAFETY: `token` is a new handle this function owns.
    let token = unsafe { OwnedHandle::from_raw_handle(token) };
    let mut elevation = TOKEN_ELEVATION { TokenIsElevated: 0 };
    let mut size = 0;
    // SAFETY: `elevation` is the struct this class writes, with its size.
    let read = unsafe {
        GetTokenInformation(
            token.as_raw_handle(),
            TokenElevation,
            (&raw mut elevation).cast(),
            size_of::<TOKEN_ELEVATION>() as u32,
            &mut size,
        )
    };
    read != 0 && elevation.TokenIsElevated != 0
}

fn wide(text: &OsStr) -> Vec<u16> {
    text.encode_wide().chain(std::iter::once(0)).collect()
}
