//! Whether the program in focus is a game, from what Spectrack can see
//! without touching it: its executable's name and path, whether it
//! presents frames, and whether its window fills its monitor (task.md,
//! "Detecção"). The user's lists come first.

use crate::config::Config;

/// Installed by a store, so a game even in a window.
const STORE_FOLDERS: [&str; 2] = [r"\steamapps\common\", r"\epic games\"];

/// Programs that present frames full screen without being games: browsers
/// and video players in full screen, and Windows' own shell. The user can
/// still mark any of them as a game.
const NOT_GAMES: [&str; 9] = [
    "chrome.exe",
    "msedge.exe",
    "firefox.exe",
    "opera.exe",
    "brave.exe",
    "vlc.exe",
    "mpc-hc64.exe",
    "explorer.exe",
    "applicationframehost.exe",
];

/// The program in focus, as the platform sees it.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Program {
    /// The executable's name, as PresentMon reports it.
    pub executable: String,
    /// The executable's full path, if Windows gave it.
    pub path: Option<String>,
    /// It presented frames lately.
    pub presents: bool,
    /// Its window covers its whole monitor: full screen or borderless.
    pub fills_monitor: bool,
}

impl Program {
    /// The name lists and profiles know it by.
    pub fn key(&self) -> String {
        self.executable.to_lowercase()
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Verdict {
    /// Found by Spectrack itself.
    Detected,
    /// On the user's list of games.
    Listed,
    /// On the user's list of programs that are not games.
    Excluded,
    NotGame,
}

impl Verdict {
    pub fn is_game(self) -> bool {
        matches!(self, Verdict::Detected | Verdict::Listed)
    }
}

pub fn verdict(program: &Program, config: &Config) -> Verdict {
    let key = program.key();
    if config.not_games.contains(&key) {
        return Verdict::Excluded;
    }
    if config.games.contains(&key) {
        return Verdict::Listed;
    }
    let path = program.path.as_deref().unwrap_or_default().to_lowercase();
    let from_store = STORE_FOLDERS.iter().any(|folder| path.contains(folder));
    let detected = program.presents
        && !NOT_GAMES.contains(&key.as_str())
        && (program.fills_monitor || from_store);
    if detected {
        Verdict::Detected
    } else {
        Verdict::NotGame
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn program(executable: &str, path: &str, presents: bool, fills_monitor: bool) -> Program {
        Program {
            executable: executable.into(),
            path: Some(path.into()),
            presents,
            fills_monitor,
        }
    }

    #[test]
    fn a_full_screen_program_that_presents_is_a_game() {
        let config = Config::default();
        let game = program("Game.exe", r"D:\Games\Game.exe", true, true);
        assert_eq!(verdict(&game, &config), Verdict::Detected);
        let windowed = program("Tool.exe", r"C:\Tools\Tool.exe", true, false);
        assert_eq!(verdict(&windowed, &config), Verdict::NotGame);
        let still = program("Game.exe", r"D:\Games\Game.exe", false, true);
        assert_eq!(verdict(&still, &config), Verdict::NotGame);
    }

    #[test]
    fn a_store_game_is_a_game_in_a_window_too() {
        let config = Config::default();
        let steam = r"\Device\HarddiskVolume3\SteamLibrary\steamapps\common\Hades\Hades.exe";
        assert!(verdict(&program("Hades.exe", steam, true, false), &config).is_game());
        let epic = r"C:\Program Files\Epic Games\Fortnite\FortniteClient.exe";
        assert!(verdict(&program("FortniteClient.exe", epic, true, false), &config).is_game());
    }

    #[test]
    fn browsers_are_not_games_unless_listed() {
        let mut config = Config::default();
        let video = program("chrome.exe", r"C:\Chrome\chrome.exe", true, true);
        assert_eq!(verdict(&video, &config), Verdict::NotGame);
        config.games.insert("chrome.exe".into());
        assert_eq!(verdict(&video, &config), Verdict::Listed);
    }

    #[test]
    fn the_user_lists_come_first() {
        let mut config = Config::default();
        let game = program("Game.exe", r"D:\Games\Game.exe", true, true);
        config.not_games.insert("game.exe".into());
        assert_eq!(verdict(&game, &config), Verdict::Excluded);
        let quiet = program("Emulator.exe", r"C:\Emu\Emulator.exe", false, false);
        config.games.insert("emulator.exe".into());
        assert_eq!(verdict(&quiet, &config), Verdict::Listed);
    }
}
