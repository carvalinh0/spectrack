//! Imported themes, kept as `%APPDATA%\Spectrack\themes\NAME.json` beside
//! the settings, and the one request Spectrack makes: a theme the user asked
//! for, over HTTPS, with a size limit (AGENTS.md, Network).

use spectrack_core::theme::split_https;
use std::ffi::c_void;
use std::io::{self, Read};
use std::path::{Path, PathBuf};
use std::ptr::{null, null_mut};
use windows_sys::Win32::Networking::WinHttp::{
    WINHTTP_ACCESS_TYPE_AUTOMATIC_PROXY, WINHTTP_FLAG_SECURE, WINHTTP_QUERY_FLAG_NUMBER,
    WINHTTP_QUERY_STATUS_CODE, WinHttpCloseHandle, WinHttpConnect, WinHttpOpen, WinHttpOpenRequest,
    WinHttpQueryHeaders, WinHttpReadData, WinHttpReceiveResponse, WinHttpSendRequest,
    WinHttpSetTimeouts,
};

/// The menu and the overlay wait while a theme downloads, so a server that
/// does not answer gives up after this long at each stage. A theme is under
/// 1 KiB and arrives in well under a second on any working connection.
const DOWNLOAD_TIMEOUT_MS: i32 = 5_000;

/// `None` when Windows gives no `%APPDATA%`.
pub fn themes_folder() -> Option<PathBuf> {
    let folder = std::env::var_os("APPDATA")?;
    Some(PathBuf::from(folder).join("Spectrack").join("themes"))
}

/// The imported themes by name, sorted; none before the first import.
pub fn theme_names(folder: &Path) -> Vec<String> {
    let Ok(entries) = std::fs::read_dir(folder) else {
        return Vec::new();
    };
    let mut names: Vec<String> = entries
        .filter_map(Result::ok)
        .map(|entry| entry.path())
        .filter(|path| path.extension().is_some_and(|ext| ext == "json"))
        .filter_map(|path| Some(path.file_stem()?.to_str()?.to_string()))
        .collect();
    names.sort_by_key(|name| name.to_lowercase());
    names
}

pub fn theme_path(folder: &Path, stem: &str) -> PathBuf {
    folder.join(format!("{stem}.json"))
}

pub fn save_theme(folder: &Path, stem: &str, text: &str) -> io::Result<()> {
    std::fs::create_dir_all(folder)?;
    std::fs::write(theme_path(folder, stem), text)
}

/// The file's text; `FileTooLarge` past `limit` bytes, read no further.
pub fn read_limited(path: &Path, limit: u64) -> io::Result<String> {
    let mut bytes = Vec::new();
    std::fs::File::open(path)?
        .take(limit + 1)
        .read_to_end(&mut bytes)?;
    text_within(bytes, limit)
}

fn text_within(bytes: Vec<u8>, limit: u64) -> io::Result<String> {
    if bytes.len() as u64 > limit {
        return Err(io::ErrorKind::FileTooLarge.into());
    }
    String::from_utf8(bytes).map_err(|error| io::Error::new(io::ErrorKind::InvalidData, error))
}

/// Downloads an `https://` link with Windows' own HTTP stack, which checks
/// the certificate and, by default, follows redirects but never from HTTPS
/// down to HTTP. `FileTooLarge` past `limit` bytes.
pub fn download(link: &str, limit: u64) -> io::Result<String> {
    let (host, port, path) =
        split_https(link).ok_or_else(|| io::Error::from(io::ErrorKind::InvalidInput))?;
    let agent = wide("Spectrack");
    // SAFETY: the string is null-terminated and outlives the call.
    let session = Handle(unsafe {
        WinHttpOpen(
            agent.as_ptr(),
            WINHTTP_ACCESS_TYPE_AUTOMATIC_PROXY,
            null(),
            null(),
            0,
        )
    })
    .checked()?;
    let timeout = DOWNLOAD_TIMEOUT_MS;
    // SAFETY: plain call on the live session.
    unsafe { WinHttpSetTimeouts(session.0, timeout, timeout, timeout, timeout) };
    let host = wide(host);
    // SAFETY: as above.
    let connection =
        Handle(unsafe { WinHttpConnect(session.0, host.as_ptr(), port, 0) }).checked()?;
    let (verb, path) = (wide("GET"), wide(&path));
    // SAFETY: as above; null version, referrer and accept types take the
    // defaults.
    let request = Handle(unsafe {
        WinHttpOpenRequest(
            connection.0,
            verb.as_ptr(),
            path.as_ptr(),
            null(),
            null(),
            null(),
            WINHTTP_FLAG_SECURE,
        )
    })
    .checked()?;
    // SAFETY: plain calls on the live request, with no headers or body.
    let sent = unsafe {
        WinHttpSendRequest(request.0, null(), 0, null(), 0, 0, 0) != 0
            && WinHttpReceiveResponse(request.0, null_mut()) != 0
    };
    if !sent {
        return Err(io::Error::last_os_error());
    }
    match status(&request) {
        200 => text_within(read_body(&request, limit)?, limit),
        code => Err(io::Error::other(format!("HTTP {code}"))),
    }
}

fn status(request: &Handle) -> u32 {
    let mut code = 0u32;
    let mut size = size_of::<u32>() as u32;
    // SAFETY: `code` has the `size` bytes the call may write.
    unsafe {
        WinHttpQueryHeaders(
            request.0,
            WINHTTP_QUERY_STATUS_CODE | WINHTTP_QUERY_FLAG_NUMBER,
            null(),
            (&raw mut code).cast(),
            &mut size,
            null_mut(),
        )
    };
    code
}

/// Reads until the end or one byte past `limit`, whichever is first.
fn read_body(request: &Handle, limit: u64) -> io::Result<Vec<u8>> {
    let mut body = Vec::new();
    let mut chunk = [0u8; 8192];
    while body.len() as u64 <= limit {
        let mut read = 0u32;
        // SAFETY: `chunk` has the length given and outlives the call.
        let ok = unsafe {
            WinHttpReadData(
                request.0,
                chunk.as_mut_ptr().cast(),
                chunk.len() as u32,
                &mut read,
            )
        };
        if ok == 0 {
            return Err(io::Error::last_os_error());
        }
        if read == 0 {
            break;
        }
        body.extend_from_slice(&chunk[..read as usize]);
    }
    Ok(body)
}

/// A WinHTTP handle, closed when dropped.
struct Handle(*mut c_void);

impl Handle {
    fn checked(self) -> io::Result<Self> {
        if self.0.is_null() {
            Err(io::Error::last_os_error())
        } else {
            Ok(self)
        }
    }
}

impl Drop for Handle {
    fn drop(&mut self) {
        if !self.0.is_null() {
            // SAFETY: the handle came from WinHTTP and is closed once.
            unsafe { WinHttpCloseHandle(self.0) };
        }
    }
}

fn wide(text: &str) -> Vec<u16> {
    text.encode_utf16().chain([0]).collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    fn scratch(name: &str) -> PathBuf {
        let folder = std::env::temp_dir().join(format!("spectrack-test-{name}"));
        let _ = std::fs::remove_dir_all(&folder);
        folder
    }

    #[test]
    fn saved_themes_are_listed_by_name_and_read_back() {
        let folder = scratch("themes");
        assert!(theme_names(&folder).is_empty());
        save_theme(&folder, "night", "{\"version\": 1}").unwrap();
        save_theme(&folder, "Day", "{\"version\": 1}").unwrap();
        std::fs::write(folder.join("notes.txt"), "not a theme").unwrap();
        assert_eq!(theme_names(&folder), ["Day", "night"]);
        let text = read_limited(&theme_path(&folder, "night"), 64).unwrap();
        assert_eq!(text, "{\"version\": 1}");
    }

    #[test]
    fn a_file_past_the_limit_is_refused() {
        let folder = scratch("theme-limit");
        save_theme(&folder, "big", &"x".repeat(65)).unwrap();
        let path = theme_path(&folder, "big");
        let error = read_limited(&path, 64).unwrap_err();
        assert_eq!(error.kind(), io::ErrorKind::FileTooLarge);
        assert_eq!(read_limited(&path, 65).unwrap().len(), 65);
    }
}
