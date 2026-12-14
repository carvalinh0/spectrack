<p align="center"><img src="apps/spectrack/assets/spectrack.png" width="128" alt="Spectrack logo"></p>

# Spectrack

A simple performance monitor for Windows, in the spirit of HWiNFO and MSI
Afterburner, drawn as a terminal-style overlay on top of your games: FPS,
frame times with a graph, 1% and 0.1% lows, CPU and GPU load, clocks,
temperatures and power, RAM and VRAM, and more when you ask for it.

The interface is in English, Portuguese (Brazil) and Chinese (simplified and
traditional).

## Nothing runs inside the game

The overlay is a transparent window that stays on top of the game. Spectrack
injects no DLL, installs no hook or Vulkan layer, and never reads or writes
the game's memory: it only asks Windows which window is in focus. Frame times
come from Event Tracing for Windows, through Intel PresentMon. Anti-cheat
software has nothing of Spectrack's inside the game to detect.

Exclusive fullscreen, common in older games, can cover the overlay. Use
borderless windowed mode there.

## Install

Download `spectrack-v<version>-x86_64-setup.exe` from the
[releases](https://github.com/carvalinh0/spectrack/releases) and run it. The
installer:

- installs Spectrack for all users, in `C:\Program Files\Spectrack`;
- runs the official [PawnIO](https://pawnio.eu) setup when PawnIO is not
  installed yet. PawnIO is the signed open-source driver that reads CPU,
  motherboard and memory sensors (LibreHardwareMonitor and FanControl use it
  too). It stays installed when Spectrack is removed; remove it from Windows
  Settings > Apps if nothing else needs it.

Spectrack asks for administrator rights (UAC) when it starts: the frame-time
trace and the PawnIO driver need them. It does not run without them.

## Use

Spectrack starts in the notification area. The overlay shows at once over the
window in focus.

| Key | Action |
| --- | --- |
| F10 | Open or close the settings |
| F9 | Hide or show the overlay |

Both keys can be changed in the settings. Arrow keys and Enter, or the mouse,
move through the menu. Drag the overlay to move it to another corner. A left
click on the tray icon opens the settings; a right click offers Settings,
Show or hide overlay, and Exit.

The settings tabs:

- **General**: language, theme, font, the hotkeys and where the overlay is
  anchored (the window in focus or a monitor).
- **Statistics**: which blocks and metrics to show, and how (text, bar,
  graph, percentage, color, size).
- **Profiles**: Compact, Detailed and Full to start with; rename, change,
  delete or add your own.
- **Info**: the detected hardware and the program in focus. Enter copies a
  line; "Copy all" also lists what could not be read.

Settings are saved in `%APPDATA%\Spectrack\config.json`. Themes are JSON
files that only change the look (colors, opacity, scale, borders); import one
from a file or an `https://` link. A sensor that does not exist or cannot be
read shows `—`, never an invented value.

## Hardware

Spectrack has been tested only on an **AMD Ryzen 7 9800X3D** and an **NVIDIA
GeForce RTX 4070 SUPER**, on Windows 11. Every other source below is written
from vendor documentation and open-source references, and is **not tested on
real hardware**: reports are welcome.

| Hardware | Source | Tested |
| --- | --- | --- |
| NVIDIA GPU | NVML, NVAPI, Windows GPU counters | RTX 4070 SUPER |
| AMD Ryzen CPU | PawnIO `AMDFamily17` and `RyzenSMU` modules | Ryzen 7 9800X3D only; other Ryzen models untested |
| AMD GPU | ADLX (`amdadlx64.dll` from the driver) | No |
| Intel GPU | IGCL (`ControlLib.dll` from the driver) | No |
| Intel CPU | PawnIO `IntelMSR` module | No |
| Motherboard (ITE Super I/O) | PawnIO `LpcIO` module | Not confirmed |
| DDR5 memory temperature | PawnIO `SmbusPIIX4` module (AMD chipsets, read only) | Not confirmed |
| Disks, network, battery, Windows counters | Windows APIs | Windows 11 |
| HWiNFO and AIDA64 sensors | Their shared memory, when they run | No |

## How it works

The code is split into crates so that the compiler keeps the layers apart:

```
platform  ->  core  ->  ui  ->  render  ->  overlay window
(Windows)     (pure)    (grid)  (pixels)    (platform)
```

- `crates/platform`: everything Windows. Sensors (NVML, ADLX, IGCL, PawnIO,
  Windows APIs), frame times from PresentMon, the hotkeys, the tray icon and
  the transparent overlay window.
- `crates/core`: pure Rust with no I/O, threads or clock. Turns raw readings
  and frame times into metrics (FPS, 1% and 0.1% lows), and holds settings,
  themes, profiles and translations. Deterministic and unit-tested with
  recorded values.
- `crates/ui`: lays out the overlay and the menu with ratatui on a grid of
  cells of our own, and handles navigation.
- `crates/render`: turns the grid into an RGBA image with an embedded bitmap
  font (Terminus, GNU Unifont for Chinese) or an installed monospaced font,
  plus the frame-time graph and bars.
- `apps/spectrack`: the executable that wires them together.

## Build

Windows with the MSVC build tools; the Rust version is pinned in
`rust-toolchain.toml`.

```powershell
cargo build --release
cargo test
cargo clippy --all-targets -- -D warnings
```

The app looks for `PresentMon.exe` and the PawnIO modules next to
`spectrack.exe`; without them, frame times and the PawnIO sensors show `—`.
`.github/scripts/package.ps1 -Version 0.0.0` downloads them (pinned by
sha256) and builds the installer with
[cargo-packager](https://github.com/crabnebula-dev/cargo-packager).

## License

Spectrack is licensed under the [GNU General Public License v3.0](LICENSE).
The installer also carries PresentMon (MIT), the PawnIO modules (LGPL 2.1 or
later) and the PawnIO setup (GPL 2 or later), unmodified; the fonts embedded in
the program are under the SIL Open Font License 1.1. See
[THIRD-PARTY.txt](apps/spectrack/THIRD-PARTY.txt).
