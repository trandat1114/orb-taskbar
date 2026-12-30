# Orb Taskbar

A minimal, keyboard-first floating control for Windows. It stays a small round orb until you click it or press the search shortcut. Built with .NET 10 and WPF, with no third-party runtime packages.

## Requirements

- Windows 10 or 11
- [.NET 10 SDK](https://dotnet.microsoft.com/download) to build

## Build and run

```powershell
dotnet build OrbTaskbar.sln -c Release
.\src\OrbTaskbar\bin\Release\net10.0-windows\OrbTaskbar.exe
```

Settings, positions, the app cache and the log are stored in `%APPDATA%\OrbTaskbar`. Use `--data-dir <path>` to choose another folder. Orb Taskbar does not add itself to Windows startup.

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
| `Esc` or click outside | Close |

Hovering does nothing. If you hide the orb, start the program again to bring it back.

## Features

**Orb.** 48 px by default (32–80 px), 80% background opacity, dark glass, never takes focus. Sizes are logical pixels, so the orb scales with each monitor's DPI. A movement threshold separates a click from a drag.

**Position.** Free dragging across all monitors, including negative coordinates. The orb stays inside a monitor's work area. One position is saved per monitor and restored after a restart or a display change. Snapping to edges or corners is optional and off by default.

**Panel.** Pinned and running apps, window switching, Quick Settings links, recent apps, custom commands and system controls. Restart, shut down and sign out need a second `Enter`. The panel opens on whichever side of the orb has room.

**Search.** Fuzzy, diacritic-insensitive (`cai dat` finds `Cài đặt`). Covers installed, running and pinned apps, window titles, Windows Settings pages, system and custom commands, and optionally files. The app list is cached. File search is off by default and limited to Desktop, Documents and Downloads (4 levels, 20,000 files).

**Window management.** Clicking a minimized app restores it and clicking an inactive app activates it. For the already active app you choose: minimize (default), do nothing, or cycle its windows. Nothing is ever closed or terminated.

**Animation.** Short one-shot transitions drawn by WPF's render thread and composed by Windows. *Reduced motion* keeps only a fade, *Completely static* removes all of it. The Windows "Animation effects" setting is respected.

**Gaming protection.** While a fullscreen application is in front, the orb and panel are hidden, the global shortcuts are released, and nothing is drawn over the game. Everything returns when it leaves fullscreen. By default any fullscreen application counts. You can limit it to exclusive-fullscreen and listed games, list processes to always or never treat as games, or keep the orb visible.

## Windows shortcuts

Orb Taskbar uses `RegisterHotKey` only, with no keyboard hook. Its shortcut parser cannot express the Windows key and rejects `Alt+Tab`, `Alt+F4` and `Ctrl+Esc`, so `Win+1…0`, `Win+T`, `Win+D`, `Win+E`, `Win+Tab` and `Alt+Tab` stay with Windows.

**Limitation:** Windows has no supported API to read or change the order of native taskbar pins, so Orb pins are not synchronized with them. Pin and order apps inside the orb instead. You can enable separate shortcuts for the first nine Orb pins (`Ctrl+Alt+1…9` by default).

If another program already owns `Ctrl+Alt+Space`, the panel shows a warning. Change the shortcut in Settings.

## Other limitations

- Windows of programs running as administrator may not be activated or minimized (Windows integrity rules).
- Only windows on the current virtual desktop are listed.
- Fullscreen detection is heuristic. A borderless video player also counts unless you add it to the ignore list.
- "Quick Settings" items open the matching Windows Settings page rather than toggling in place.

## Architecture

```
src/OrbTaskbar.Core   Platform-independent logic: state machine, click/drag, layout,
                      settings, search, activation and gaming policies
src/OrbTaskbar        Windows app: Interop, Services, Ui, OrbController
tests/                Unit tests for Core
scripts/              Benchmark
```

The states are `Collapsed`, `Expanded`, `Searching`, `Dragging` and `GamingHidden`. While collapsed the app holds only event hooks (foreground, minimize, and location changes of the foreground process), with no polling or rendering loop. A 2-second timer runs only while a fullscreen application is being watched for exit.

## Testing

```powershell
dotnet test OrbTaskbar.sln -c Release

# Drives the real windows on your desktop for a few seconds; run twice to check persistence.
$exe = ".\src\OrbTaskbar\bin\Release\net10.0-windows\OrbTaskbar.exe"
Start-Process $exe -Wait -ArgumentList '--data-dir', "$env:TEMP\orb-test", '--selftest', "$env:TEMP\orb-result"
Get-Content "$env:TEMP\orb-result\results.txt"
```

The self-test calls the application's own handlers and does not synthesise mouse or keyboard input. These still need a manual check: a physical shortcut press and mouse drag, detection with a real fullscreen game, launching and minimizing other applications, and the context menus.

### Benchmark

```powershell
pwsh scripts/benchmark.ps1
```

Two 30-second samples on a Windows 11 development machine with two monitors:

| State | CPU time in 30 s | Working set | Private memory |
| --- | --- | --- | --- |
| Collapsed | 0–250 ms | 100–142 MB | 83–85 MB |
| Expanded, idle | 330–690 ms | 142–203 MB | 84–128 MB |

CPU time depends on what else is happening on the desktop. Startup costs a few CPU seconds while the app list is indexed.

## License

[MIT](LICENSE) © 2026 Trần Phú Đạt
