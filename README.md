# Orb Taskbar

A lightweight, keyboard-first floating control for Windows 11. It stays a small round orb until you click it or press the search shortcut. Written in Rust on the Win32 API, Direct2D, DirectWrite and DirectComposition, with no web view or UI framework.

An earlier .NET/WPF version is kept under the tag [`dotnet-v1`](https://github.com/trandat1114/orb-taskbar/tree/dotnet-v1).

## Build and run

Requirements: Windows 11, Rust stable (MSVC toolchain), Visual Studio Build Tools with the C++ workload and a Windows SDK.

```powershell
cargo build --release
.\target\release\orb-taskbar.exe
```

Settings, positions, the app cache and logs are stored in `%APPDATA%\OrbTaskbar`. Orb Taskbar does not add itself to Windows startup.

| Option | Effect |
| --- | --- |
| `--data-dir <path>` | Store data somewhere else |
| `--safe-mode` | Use default settings without animation for this run |
| `--restore-defaults` | Move settings and positions to `.bak` files first |

## Using it

| Action | Result |
| --- | --- |
| Left click the orb | Open or close the panel |
| Drag the orb | Move it |
| Right click the orb | Menu: search, next monitor, reset position, snap, reduced motion, settings, hide, exit |
| `Ctrl+Alt+Space` | Open search from anywhere |
| `↑` `↓`, `Page Up`, `Page Down` | Select |
| `Enter` | Run the selected item |
| `→` / `←` | Show the windows of an app / go back |
| Menu key, `Shift+F10`, right click | Item options: new instance, minimize, pin, reorder |
| `Esc` or click outside | Back, then close |

Hovering does nothing. If you hide the orb, start the program again to bring it back.

## Features

**Status header.** Time and date, network name, speaker level, battery percentage and the Windows keyboard language. Click the speaker to mute or unmute; the others open the matching Settings page. It updates from Windows notifications while the panel is open. The language shown is the Windows input language of the app you were using, so the internal V/E switch of an input method such as Unikey is not reflected.

**Orb.** 48 px by default (32–80 px), 80% background opacity, never takes focus. Sizes scale with each monitor's DPI. A movement threshold separates a click from a drag.

**Position.** Free dragging across monitors, including negative coordinates. One position is saved per monitor and restored after a restart or display change. Snapping to edges or corners is optional.

**Launcher.** Pinned and running apps, window switching, recent apps, custom commands, Windows Settings pages and system controls. Restart, shut down and sign out need a second `Enter`. Search is fuzzy and ignores diacritics (`cai dat` finds `Cài đặt`). File search is off by default and limited to Desktop, Documents and Downloads.

**Window management.** Clicking a minimized app restores it and clicking an inactive app activates it. For the already active app: minimize (default), do nothing, or cycle its windows. Nothing is ever closed or terminated.

**Animation.** One-shot DirectComposition transitions run by the Windows compositor. *Reduced motion* keeps only a fade, *Completely static* removes all of it, and the Windows "Animation effects" setting is respected.

**Gaming protection.** While a fullscreen application is in front, the orb and panel are hidden and the global shortcuts are released. Everything returns when it leaves fullscreen. By default any fullscreen application counts.

**Settings.** Choose *Orb settings* in the panel and use `←` `→`. Colours, game process lists and custom commands are edited in `settings.json`, which is re-read the next time the panel opens.

**Recovery.** Settings are written atomically and repaired if out of range. After three unclean exits in a row the next start runs in safe mode. The app changes nothing in Windows itself, so a crash leaves the desktop as it was.

## Windows shortcuts

Only `RegisterHotKey` is used: no keyboard hook and no DLL injection. The shortcut parser cannot express the Windows key and rejects `Alt+Tab`, `Alt+F4` and `Ctrl+Esc`, so `Win+1…0`, `Win+T`, `Win+D`, `Win+E`, `Win+Tab` and `Alt+Tab` stay with Windows.

Windows has no supported API to read or change the order of native taskbar pins, so Orb keeps its own pin list. Optional shortcuts `Ctrl+Alt+1…9` open the first nine.

## Other limitations

- Windows of programs running as administrator may not be activated or minimized.
- Only windows on the current virtual desktop are listed.
- Fullscreen detection is heuristic. A borderless video player counts unless added to `ignored_processes`.
- Search text is drawn by the app: there is no in-place IME composition window.

## Architecture

| Crate | Responsibility |
| --- | --- |
| `orb-core` | Geometry, state machine, click/drag, shortcuts, layout, search |
| `orb-settings` | Settings model, validation, atomic storage |
| `orb-recovery` | Crash detection, safe mode, restore |
| `orb-launcher` | Cached search sources and recent apps |
| `orb-window-manager` | Window grouping and activation decisions |
| `orb-game-guard` | When to hide for fullscreen applications |
| `orb-renderer` | Drawing commands and theme, independent of the GPU API |
| `orb-ui` | Panel model: rows, keyboard, hit testing, scene |
| `orb-platform-windows` | All Win32, DWM, Direct2D, DirectWrite and DirectComposition code |
| `orb-app` | The controller that wires them together |

Only the last two need Windows APIs. The states are `Collapsed`, `Expanded`, `Searching`, `Dragging` and `GamingHidden`. While collapsed the app waits in `GetMessageW` for foreground and minimize events and the shell's full-screen notification (`ABN_FULLSCREENAPP`); timers run only while the panel is open or a fullscreen application is being watched. One background thread indexes apps and loads icons.

Surfaces are rasterised with WARP (CPU) and composited by DWM. In measurements on the development machine, a hardware Direct3D device added about 0.7 s of startup time and 45 MB of private memory.

## Testing

```powershell
cargo nextest run          # or: cargo test
cargo clippy --all-targets
cargo bench -p orb-core    # criterion: search latency

# Drives the real windows for a few seconds; run twice to check persistence.
Start-Process .\target\release\orb-taskbar.exe -Wait -ArgumentList '--data-dir', "$env:TEMP\orb-test", '--selftest', "$env:TEMP\orb-result"
Get-Content "$env:TEMP\orb-result\results.txt"
```

The self-test calls the application's own handlers without synthesising mouse or keyboard input. These still need a manual check: a physical shortcut press and mouse drag, detection with a real fullscreen game, launching and minimizing other applications, context menus, and dragging between monitors with different scaling.

## Performance

Measured with `pwsh scripts/benchmark.ps1`, three runs each, on a Windows 11 development machine in normal use:

| | Collapsed | Panel kept open |
| --- | --- | --- |
| Startup until ready | 93–125 ms | 223–256 ms |
| First open of the panel | – | 136–158 ms |
| CPU time over 30 s | 0–16 ms | 234–484 ms |
| Working set | 34 MB | 52–53 MB |
| Private memory | 10 MB | 18–19 MB |

The executable is 954 KB. Searching 500 applications takes about 0.31 ms (`cargo bench -p orb-core`). These are figures from one machine, not a comparison with other tools.

## License

[MIT](LICENSE) © 2026 Trần Phú Đạt
