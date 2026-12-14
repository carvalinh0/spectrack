# Contributing to Spectrack

Thanks for helping. Spectrack is a small project with a few firm rules. This
page lists them so a pull request does not have to be redone.

## Reports

- **Hardware reports are the most useful.** Spectrack has been tested only on
  a Ryzen 7 9800X3D and an RTX 4070 SUPER (see the README's compatibility
  table). If a sensor reads wrong or shows `—` on your hardware, open an
  issue with the CPU, GPU, motherboard and driver versions. Attach the line
  "Copy all" gives on the **Info** tab, which also lists what could not be
  read.
- For a bug, say what you did, what you expected and what happened, with
  your Windows version and language.

## Hard limits

Pull requests that cross these are not merged, however useful they are:

- **Nothing runs inside a game.** The overlay is a transparent window on top.
  No DLL injection, hooks, Vulkan layers or reading of a game's memory, and
  no handle to a game process beyond its name, path and window. Frame times
  come from PresentMon, which reads them from ETW. This keeps anti-cheat
  software from flagging Spectrack's users.
- **No kernel driver of our own.** CPU and motherboard sensors come only from
  the official PawnIO driver and its official modules.
- **No invented values.** A sensor that does not exist or cannot be read
  shows `—`, never a guess and never a fatal error.
- **No network use** beyond downloading a theme the user asked for, over
  HTTPS, with a size limit. No telemetry.

## Setting up

Windows 10 or 11 with the MSVC build tools. `rust-toolchain.toml` pins the
Rust version, so `rustup` installs the right one. WSL works for editing, not
for running the app.

```powershell
cargo build
cargo test --workspace
```

To run the app with frame times and PawnIO sensors, put `PresentMon.exe` and
the PawnIO modules next to `spectrack.exe`.
`.github/scripts/package.ps1 -Version 0.0.0` downloads them and builds the
installer. Spectrack asks for administrator rights when it starts.

## Where code goes

The crates keep the layers apart, so the compiler checks the split:

| Crate | What it holds | Not allowed |
| --- | --- | --- |
| `crates/core` | Metrics, lows, config, themes, translations, profiles | I/O, threads, the clock, `unsafe`, Windows types |
| `crates/ui` | Layout of the overlay and the menu, navigation | I/O, `unsafe`, computing metrics |
| `crates/render` | The cell grid to RGBA pixels, fonts, graphs | Windows calls |
| `crates/platform` | Everything Windows: sensors, ETW, windows, tray | Logic `core` could do |
| `apps/spectrack` | Wiring | Logic of its own |

- `unsafe` is allowed only in `platform` and `render`, and every `unsafe`
  block has a `// SAFETY:` comment saying why it holds.
- A sensor's raw values are turned into readings in `core`, so the
  conversion is tested with plain data; `platform` only reads them. Where
  code needs a fake in tests, put the source behind a trait, as
  `CpuSensors` does.
- Limits such as a size limit, an interval or a window length are named
  constants, with a comment on where the number comes from.
- Keep functions simple: no function above a cyclomatic complexity of 10,
  and no abstraction, option or error handling a change does not need.

## Tests

- **Write the failing test first.** A test for a filter, a limit or a
  threshold must include an input the code has to reject. Watch the test
  fail before writing the fix, or it may pass with the check missing.
- Tests never need administrator rights, a GPU, PawnIO, a game or the
  network. Sensor conversions are tested with recorded raw values; the
  `sensors` example (`cargo run -p spectrack-platform --example sensors`)
  prints them for your hardware.
- `core` is deterministic: the same frame times give the same FPS and lows.
  Pass the clock and any randomness in as parameters.

Before opening a pull request, run what CI runs:

```powershell
cargo fmt --all --check
cargo clippy --workspace --all-targets --locked -- -D warnings
cargo test --workspace --locked
```

Run `cargo fmt` only on new files or on files that were already formatted,
so the diff shows only your change.

## Text the user sees

Code, comments, tests, commits and docs are in English. Only the overlay and
the menu are translated: English, Portuguese (pt-BR), Simplified Chinese
(zh-CN) and Traditional Chinese (zh-TW).

- Add every new string to all four files in `crates/core/locales/` in the
  same change. A test fails when their keys differ.
- Chinese is drawn with a subset of GNU Unifont. When Chinese text changes,
  regenerate the subset with the command at the top of
  `crates/render/examples/unifont_subset.rs`. The font test fails until you
  do.
- Review the diff of any file you regenerate. A change in a file you did not
  touch means earlier drift: fix it in its own commit or say so in the pull
  request.

## Themes

A theme only sets appearance: colors, opacity, scale and borders. Themes
are versioned. Fields a version does not know are ignored, never fatal, and
the user is told the theme's version and which fields were ignored.

## Visual changes

The look of the overlay and the menu is approved by eye, not by tests
alone. Put before and after screenshots in the pull request.

## Commits, branches and pull requests

- Work on a branch of your own (`feat/...`, `fix/...`), never on `main`.
- Write commit subjects, and the pull request title, as
  [Conventional Commits](https://www.conventionalcommits.org/) (`feat:`,
  `fix:`, `docs:`, `perf:`, `refactor:`...). The release workflow picks the
  next version and writes the changelog from them.
- Do not edit version numbers. Versions are `YEAR.MINOR.PATCH` (for example
  `2026.49.3`) and come from the release pull request that
  `.github/workflows/release.yml` keeps up to date.
- A pull request is merged once CI on Windows is green. If you change a CI
  workflow, say so in the pull request.
- Leave `Cargo.lock` and the `[package.metadata.packager]` settings alone
  unless the change is about them.
- Document why, not what: a doc comment explains a rule's reason, a
  trade-off or a driver quirk the code works around. Update the README's
  data flow when you change how data moves between crates.

## License

Spectrack is licensed under `GPL-3.0-or-later`. By opening a pull request
you agree that your contribution is licensed the same way.
