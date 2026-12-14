# Changelog

## v2026.1.0 (2026-12-14)

### Features

- Personalization page with theme colors, export and reset
- Windows installer with PresentMon, the PawnIO modules and setup
- the user's bird and speedometer logo replaces the pixel-art bars
- frame-time logo for the executable and the tray
- Info tab copies the system, the program in focus and what was not read
- draw the overlay and menu in an installed monospaced font
- list installed monospaced fonts
- installed fonts paired with a small size
- anti-aliased glyphs from installed fonts
- F9 hides the overlay by default
- import themes from a file or an https link
- theme and font choices in General, with Terminus normal
- read versioned JSON themes
- settings file, keys from the settings and a tray icon
- profiles by name, overlay anchored to the window in focus, search in [ + ]
- saved config, game detection, profiles and key settings
- drag the overlay anywhere, and a menu scale in General
- AMD and Intel GPUs through ADLX and IGCL
- Intel CPU temperature, power and clocks through PawnIO IntelMSR
- PPT, TDC, EDC, FCLK and UCLK from the Ryzen SMU table
- GPU hotspot, memory junction and core voltage from NVAPI
- usage, memory and temperature graphs keep a value per interval
- generated frames as a second line in the frame-time graph
- estimate DLSS frame generation from missing Reflex markers
- overlay scale of 100, 125, 150 and 200% in General
- Terminus at 28 and 32 px for a larger overlay
- frame-time graph moves every frame; Ctrl+F10 hides the overlay
- a wider menu
- charge of Bluetooth mice and headsets
- sensors shared by HWiNFO and AIDA64
- a fixed set of Windows performance counters
- DDR5 module temperatures from their SPD hubs
- motherboard probes and fans from the ITE Super I/O chip
- kernel trace and TCP statistics of the game
- disk temperatures from Windows' storage queries
- real CPU and memory readings, and administrator rights required
- read the CPU and memory on their own thread
- CPU and memory metrics in core and the menu
- real GPU readings from NVML and Windows' GPU counters
- read NVIDIA GPUs through NVML and Windows' GPU counters
- GPU metrics in core and the menu
- ask for administrator rights through UAC on open
- real frames from PresentMon for the program in focus
- read PresentMon's CSV and keep frames per process
- the mouse wheel scrolls the menu list
- every block has a [ + ], not only the categories
- own categories, and Delete for any block or metric
- the menu selects the row under the pointer
- a metric's color can be typed as #RRGGBB
- Enter opens a choice picked with the arrows
- text opacity and graph opacity are separate settings
- program block with executable, file version and graphics API
- menu lists scroll, and blocks of one kind are numbered
- one block per detected component, numbered when several
- per-thread usage text in three columns, fill behind stacked form
- per-thread CPU usage as text grid, columns or stacked bars
- choose how the 1% and 0.1% lows are taken
- see-through usage fill and opacity of window and content
- graph choice per metric, with usage fill and line graph
- per-metric and per-block pages, reordering and typed labels
- overlay laid out from blocks per component
- Chinese and automatic language
- overlay and menu windows with F10 and corner snap
- settings menu with General and Statistics tabs
- FPS, frame time and percentile lows over 30 s
- drop DLL injection, the overlay is a window only
- visual proof of the overlay with fixed data (step 2a)

### Fixes

- per-monitor DPI, clipboard owner and released handles
- download deadline, kept window bitmaps and safer reads
- one copy at a time and trace sessions stopped on exit
- cut wide values, deletable unreadable items, cancel open choices
- menu crash on a new component, config overwrite and theme state
- frame capture, config and theme link findings from the review
- a long block name keeps the short name on its rows
- frame-time graph plays frames back at their own pace
- Chinese core voltage label spelled out with 压 and 壓
- frames from Intel XeSS-FG and AMD AFMF count as generated
- menu names that ran into their values
- say what Enter opens on the frames block
- give the menu the focus back after a drag
