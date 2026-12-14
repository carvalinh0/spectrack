<p align="center"><img src="apps/spectrack/assets/spectrack.png" width="128" alt="Spectrack logo"></p>

# Spectrack

A simple performance monitor for Windows, in the spirit of HWiNFO and MSI
Afterburner, drawn as a terminal-style overlay on top of your games: FPS,
frame times with a graph, 1% and 0.1% lows, CPU and GPU load, clocks,
temperatures and power, RAM and VRAM, and more.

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
Show or hide overlay, and Exit. One copy runs at a time: opening Spectrack
again while it runs says so and leaves the running copy as it is.

The settings tabs:

- **General**: language, the hotkeys, where the overlay is anchored (the
  window in focus or a monitor) and **Personalization**: the theme, its
  colors, theme import and export (to the clipboard), and the font. Editing
  the built-in theme saves an editable copy, "My theme".
- **Statistics**: which blocks and metrics to show, and how (text, bar,
  graph, percentage, color, size).
- **Profiles**: Compact, Detailed and Full to start with; rename, change,
  delete or add your own.
- **Info**: the detected hardware and the program in focus. Enter copies a
  line; "Copy all" also lists what could not be read.

Settings are saved in `%APPDATA%\Spectrack\config.json`. Themes are JSON
files that only change the look (colors and background opacity); import one
from a file or an `https://` link, or export the one in use to share it. A
sensor that does not exist or cannot be read shows `—`, never an invented
value.

## Compatibility

### Operating systems

| System | Status |
| --- | --- |
| Windows 11, 64-bit (x86-64) | Supported and tested |
| Windows 10, 64-bit (x86-64) | Supported, not tested (PresentMon and PawnIO need Windows 10 or later) |
| Windows on ARM, 32-bit Windows | Not supported (no build) |
| Linux, macOS | Not supported yet: the overlay window, sensors, tray and hotkeys exist only for Windows. A build workflow (`.github/workflows/portable.yml`) is written for them but disabled until those parts are ported |

### Hardware brands

Spectrack has been tested only on an **AMD Ryzen 7 9800X3D** and an **NVIDIA
GeForce RTX 4070 SUPER**, on Windows 11. Every other source below is written
from vendor documentation and open-source references, and is **not tested on
real hardware**: reports are welcome. Hardware without a source shows `—`.

| Brand and hardware | What is read | Source | Tested |
| --- | --- | --- | --- |
| NVIDIA GeForce GPUs | Load, clocks, temperatures, power, fans, VRAM | NVML and NVAPI from the driver, Windows GPU counters | RTX 4070 SUPER |
| AMD Radeon GPUs | Load, clocks, temperatures, power, fans, VRAM | ADLX (`amdadlx64.dll` from the driver) | No |
| Intel Arc and integrated GPUs | Load, clocks, temperatures, power (no VRAM used) | IGCL (`ControlLib.dll` from the driver) | No |
| AMD Ryzen CPUs, Zen to Zen 5 (families 17h to 1Ah) | Package and CCD temperatures, power, clocks | PawnIO `AMDFamily17` and `RyzenSMU` modules | Ryzen 7 9800X3D only |
| Intel Core CPUs | Package temperature, power, clocks | PawnIO `IntelMSR` module | No |
| Any CPU | Load and clock per thread | Windows counters | Ryzen 7 9800X3D |
| Motherboards with an ITE Super I/O chip | Temperatures, fans | PawnIO `LpcIO` module | Not confirmed |
| DDR5 memory on AMD chipsets | Temperature of each module | PawnIO `SmbusPIIX4` module (read only) | Not confirmed |
| Disks, network, Bluetooth devices | Disk activity and temperature, ping, jitter and loss, battery charge | Windows APIs | Windows 11 |
| Anything HWiNFO or AIDA64 reads | Their sensors, while they run | Their shared memory | No |

Frame times work with any GPU and graphics API (Direct3D 9 to 12, Vulkan,
OpenGL), as PresentMon reads them from Windows.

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

Spectrack is licensed under the [GNU General Public License](LICENSE), version 3
or (at your option) any later version (`GPL-3.0-or-later`).
The installer also carries PresentMon (MIT), the PawnIO modules (LGPL 2.1 or
later) and the PawnIO setup (GPL 2 or later), unmodified; the fonts embedded in
the program are under the SIL Open Font License 1.1. See
[THIRD-PARTY.txt](apps/spectrack/THIRD-PARTY.txt).
