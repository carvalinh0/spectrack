//! The language Windows shows its own interface in.

use windows_sys::Win32::Globalization::{GetUserDefaultUILanguage, LCIDToLocaleName};

/// `LOCALE_NAME_MAX_LENGTH` from `winnls.h`, terminating null included.
const NAME_CAPACITY: usize = 85;

/// The user's Windows display language as a locale name such as `pt-BR`, or
/// an empty string if Windows cannot name it. The display language, not the
/// regional format: someone with English Windows and Brazilian dates reads
/// English menus.
pub fn user_language() -> String {
    let mut name = [0u16; NAME_CAPACITY];
    // SAFETY: both calls take plain values; the buffer outlives the call and
    // its length is passed with it, so Windows writes only inside it.
    let length = unsafe {
        LCIDToLocaleName(
            u32::from(GetUserDefaultUILanguage()),
            name.as_mut_ptr(),
            NAME_CAPACITY as i32,
            0,
        )
    };
    // The length counts the terminating null; 0 means failure.
    let length = (length as usize).saturating_sub(1);
    String::from_utf16_lossy(&name[..length])
}

#[cfg(test)]
mod tests {
    #[test]
    fn names_the_display_language() {
        let name = super::user_language();
        assert!(name.len() >= 2 && !name.contains('\0'), "{name:?}");
    }
}
