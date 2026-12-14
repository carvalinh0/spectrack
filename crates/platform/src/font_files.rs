//! The monospaced fonts installed on Windows, for the font choice in
//! General: the grid needs every character one cell wide.

use std::fs::File;
use std::io::{self, Read, Seek, SeekFrom};
use std::path::{Path, PathBuf};
use std::ptr::{null, null_mut};
use windows_sys::Win32::Foundation::{ERROR_MORE_DATA, ERROR_SUCCESS};
use windows_sys::Win32::System::Registry::{
    HKEY, HKEY_CURRENT_USER, HKEY_LOCAL_MACHINE, KEY_READ, REG_SZ, RegCloseKey, RegEnumValueW,
    RegOpenKeyExW,
};

/// Value names that are one weight or slant of a family; the family's plain
/// entry is the one offered.
const STYLE_WORDS: [&str; 13] = [
    "bold",
    "italic",
    "oblique",
    "light",
    "thin",
    "semibold",
    "semilight",
    "medium",
    "black",
    "heavy",
    "extralight",
    "extrabold",
    "condensed",
];

/// The family a registry value name such as `Consolas (TrueType)` installs;
/// `None` for one style of a family, or for a collection of several
/// families (`Cambria & Cambria Math`), which reads as one file.
fn family_name(value_name: &str) -> Option<String> {
    let family = value_name
        .rsplit_once(" (")
        .map_or(value_name, |(name, _)| name);
    let family = family.strip_suffix(" Regular").unwrap_or(family);
    let styled = family
        .split(' ')
        .any(|word| STYLE_WORDS.contains(&word.to_lowercase().as_str()));
    (!styled && !family.contains('&')).then(|| family.to_string())
}

/// Whether the font's `post` table says every glyph has the same advance.
/// Reads only the table directory and four bytes of `post`.
fn is_fixed_pitch(file: &mut (impl Read + Seek)) -> bool {
    post_fixed_pitch(file).unwrap_or(false)
}

fn post_fixed_pitch(file: &mut (impl Read + Seek)) -> io::Result<bool> {
    let mut header = [0; 12];
    file.read_exact(&mut header)?;
    let tables = u16::from_be_bytes([header[4], header[5]]);
    for _ in 0..tables {
        let mut record = [0; 16];
        file.read_exact(&mut record)?;
        if &record[..4] == b"post" {
            let offset = u32::from_be_bytes([record[8], record[9], record[10], record[11]]);
            // `isFixedPitch` follows version, italicAngle and the underline.
            file.seek(SeekFrom::Start(u64::from(offset) + 12))?;
            let mut fixed = [0; 4];
            file.read_exact(&mut fixed)?;
            return Ok(fixed != [0; 4]);
        }
    }
    Ok(false)
}

const FONTS_KEY: &str = r"SOFTWARE\Microsoft\Windows NT\CurrentVersion\Fonts";

/// The installed monospaced fonts by family, sorted, with their files. A
/// font installed for the user alone wins over one of the same family
/// installed for everyone.
pub fn monospaced_fonts() -> Vec<(String, PathBuf)> {
    let windows = std::env::var_os("WINDIR").unwrap_or_else(|| r"C:\Windows".into());
    // Fonts for everyone are named relative to this folder; fonts for the
    // user alone by full path, which `join` keeps as it is.
    let folder = PathBuf::from(windows).join("Fonts");
    let mut fonts: Vec<(String, PathBuf)> = [HKEY_CURRENT_USER, HKEY_LOCAL_MACHINE]
        .into_iter()
        .flat_map(registry_fonts)
        .filter_map(|(value, file)| Some((family_name(&value)?, folder.join(file))))
        .filter(|(_, path)| is_font_file(path))
        .filter(|(_, path)| File::open(path).is_ok_and(|mut file| is_fixed_pitch(&mut file)))
        .collect();
    fonts.sort_by_key(|(name, _)| name.to_lowercase());
    fonts.dedup_by(|later, first| later.0 == first.0);
    fonts
}

/// One font per file; a `.ttc` collection holds several and is skipped.
fn is_font_file(path: &Path) -> bool {
    path.extension()
        .and_then(|ext| ext.to_str())
        .is_some_and(|ext| ext.eq_ignore_ascii_case("ttf") || ext.eq_ignore_ascii_case("otf"))
}

/// The fonts key's text values under `root`: value name and file.
fn registry_fonts(root: HKEY) -> Vec<(String, String)> {
    let path: Vec<u16> = FONTS_KEY.encode_utf16().chain([0]).collect();
    let mut key = null_mut();
    // SAFETY: `path` ends in a null; `key` receives a handle closed below.
    if unsafe { RegOpenKeyExW(root, path.as_ptr(), 0, KEY_READ, &mut key) } != ERROR_SUCCESS {
        return Vec::new();
    }
    let values = (0..)
        .map_while(|index| registry_value(key, index))
        .flatten()
        .collect();
    // SAFETY: `key` was opened above and is not used after this.
    unsafe { RegCloseKey(key) };
    values
}

/// `None` after the last value; `Some(None)` for a value that is not text
/// or does not fit, which is skipped.
fn registry_value(key: HKEY, index: u32) -> Option<Option<(String, String)>> {
    let mut name = [0u16; 512];
    let mut data = [0u16; 1024];
    let mut name_length = name.len() as u32;
    let mut data_bytes = size_of_val(&data) as u32;
    let mut kind = 0;
    // SAFETY: the lengths passed are the buffers' sizes, in UTF-16 units for
    // the name and in bytes for the data, as `RegEnumValueW` expects.
    let status = unsafe {
        RegEnumValueW(
            key,
            index,
            name.as_mut_ptr(),
            &mut name_length,
            null(),
            &mut kind,
            data.as_mut_ptr().cast(),
            &mut data_bytes,
        )
    };
    match status {
        ERROR_SUCCESS if kind == REG_SZ => {
            let data = &data[..data_bytes as usize / 2];
            let end = data
                .iter()
                .position(|&unit| unit == 0)
                .unwrap_or(data.len());
            let name = String::from_utf16_lossy(&name[..name_length as usize]);
            Some(Some((name, String::from_utf16_lossy(&data[..end]))))
        }
        ERROR_SUCCESS | ERROR_MORE_DATA => Some(None),
        _ => None,
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::io::Cursor;

    #[test]
    fn a_family_is_its_plain_entry_without_the_format() {
        let name = |value: &str| family_name(value);
        assert_eq!(name("Consolas (TrueType)").as_deref(), Some("Consolas"));
        assert_eq!(
            name("Cascadia Mono Regular (TrueType)").as_deref(),
            Some("Cascadia Mono")
        );
        assert_eq!(name("Iosevka (OpenType)").as_deref(), Some("Iosevka"));
        assert_eq!(name("Consolas Bold (TrueType)"), None);
        assert_eq!(name("Courier New Italic (TrueType)"), None);
        assert_eq!(name("Cambria & Cambria Math (TrueType)"), None);
    }

    /// A font file with one table, `post`, whose `isFixedPitch` is `fixed`.
    fn font_with_post(tag: &[u8; 4], fixed: u32) -> Cursor<Vec<u8>> {
        let mut bytes = vec![0, 1, 0, 0, 0, 1, 0, 0, 0, 0, 0, 0];
        bytes.extend_from_slice(tag);
        bytes.extend_from_slice(&[0; 4]);
        bytes.extend_from_slice(&28u32.to_be_bytes());
        bytes.extend_from_slice(&32u32.to_be_bytes());
        bytes.extend_from_slice(&[0; 12]);
        bytes.extend_from_slice(&fixed.to_be_bytes());
        bytes.extend_from_slice(&[0; 16]);
        Cursor::new(bytes)
    }

    #[test]
    fn fixed_pitch_is_read_from_the_post_table() {
        assert!(is_fixed_pitch(&mut font_with_post(b"post", 1)));
        assert!(!is_fixed_pitch(&mut font_with_post(b"post", 0)));
        assert!(!is_fixed_pitch(&mut font_with_post(b"name", 1)));
        assert!(!is_fixed_pitch(&mut Cursor::new(b"short".to_vec())));
    }

    #[test]
    fn consolas_is_listed_and_arial_is_not() {
        // Both ship with every Windows.
        let fonts = monospaced_fonts();
        let names: Vec<&str> = fonts.iter().map(|(name, _)| name.as_str()).collect();
        assert!(names.contains(&"Consolas"), "{names:?}");
        assert!(!names.contains(&"Arial"), "{names:?}");
        let consolas = &fonts[names.iter().position(|n| *n == "Consolas").unwrap()].1;
        assert!(consolas.is_file(), "{consolas:?}");
    }
}
