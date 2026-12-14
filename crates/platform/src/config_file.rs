//! Where the settings are kept between runs: `%APPDATA%\Spectrack\config.json`,
//! in the roaming folder Windows keeps with the user's profile.

use std::io::{self, Write};
use std::path::{Path, PathBuf};

/// `None` when Windows gives no `%APPDATA%`; the settings then last only
/// for this run.
pub fn config_path() -> Option<PathBuf> {
    let folder = std::env::var_os("APPDATA")?;
    Some(PathBuf::from(folder).join("Spectrack").join("config.json"))
}

/// The file's text, or `None` before the first save.
pub fn read_config(path: &Path) -> io::Result<Option<String>> {
    match std::fs::read_to_string(path) {
        Ok(text) => Ok(Some(text)),
        Err(error) if error.kind() == io::ErrorKind::NotFound => Ok(None),
        Err(error) => Err(error),
    }
}

/// Writes a temporary file, flushes it to disk and renames it over the old
/// one, so a crash or a full disk mid-write leaves the old file whole. A
/// power loss right after the rename can still lose the rename itself,
/// leaving the old file.
pub fn write_config(path: &Path, text: &str) -> io::Result<()> {
    if let Some(folder) = path.parent() {
        std::fs::create_dir_all(folder)?;
    }
    let temporary = path.with_extension("json.tmp");
    let mut file = std::fs::File::create(&temporary)?;
    file.write_all(text.as_bytes())?;
    // Unflushed, a power loss could keep the new name over an empty file.
    file.sync_all()?;
    drop(file);
    std::fs::rename(&temporary, path)
}

/// Keeps a file that could not be read as `config.json.bak`, before the
/// defaults are saved over it, so the user can still look at it.
pub fn keep_unreadable_config(path: &Path) -> io::Result<()> {
    std::fs::copy(path, path.with_extension("json.bak")).map(|_| ())
}

#[cfg(test)]
mod tests {
    use super::*;

    fn scratch(name: &str) -> PathBuf {
        let folder = std::env::temp_dir().join(format!("spectrack-test-{name}"));
        let _ = std::fs::remove_dir_all(&folder);
        folder.join("Spectrack").join("config.json")
    }

    #[test]
    fn a_written_config_reads_back_and_a_missing_one_is_none() {
        let path = scratch("roundtrip");
        assert_eq!(read_config(&path).unwrap(), None);
        write_config(&path, "{\"version\": 1}").unwrap();
        write_config(&path, "{\"version\": 2}").unwrap();
        assert_eq!(
            read_config(&path).unwrap().as_deref(),
            Some("{\"version\": 2}")
        );
        assert!(!path.with_extension("json.tmp").exists());
    }

    #[test]
    fn an_unreadable_config_is_kept_aside() {
        let path = scratch("aside");
        write_config(&path, "{not json").unwrap();
        keep_unreadable_config(&path).unwrap();
        let kept = std::fs::read_to_string(path.with_extension("json.bak")).unwrap();
        assert_eq!(kept, "{not json");
    }
}
