# Orb Taskbar

A small round button that floats on your Windows 11 desktop. Press `Ctrl+Alt+Space`, type a few letters, hit `Enter`, and you're in the app you wanted. The rest of the time it's just a dot in the corner.

You can keep it next to the normal taskbar, or hide the taskbar and let the orb do its job.

![Opening the panel with Ctrl+Alt+Space, finding an app by typing, changing the volume and looking at the calendar](docs/demo.gif)

- **Switch and launch without the mouse.** `Ctrl+Alt+1…9` opens the app with that number. Search is fine with skipped letters and missing accents, so `cai dat` finds `Cài đặt`.
- **The everyday stuff is one click away:** clock and calendar, Wi-Fi, volume, power plan, keyboard language, tray programs.
- **It gets out of the way of games.** When something goes fullscreen, the orb disappears and gives its shortcuts back.
- **It's small.** One 1.2 MB `.exe`, written in Rust straight on Win32 and Direct2D. No Electron, no web view, no installer, no keyboard hook.

It's a young project, so expect a rough edge here and there. If you hit one, [tell me about it](https://github.com/trandat1114/orb-taskbar/issues/new/choose). Want to help out? Start with [CONTRIBUTING](CONTRIBUTING.md).

An earlier .NET/WPF version is kept under the tag [`dotnet-v1`](https://github.com/trandat1114/orb-taskbar/tree/dotnet-v1).

| Apps, numbered for `Ctrl+Alt+1…9` | Calendar | Settings |
| --- | --- | --- |
| ![Panel with the status header, pinned and running apps carrying their numbers, and the view rail](docs/panel.png) | ![Month calendar opened from the clock](docs/calendar.png) | ![Settings with stepper buttons and switches](docs/settings.png) |

*The pictures and the animation are drawn by the app itself with sample data.*

## Download

Get one of these from [Releases](https://github.com/trandat1114/orb-taskbar/releases/latest); neither needs installing:

- **Portable zip:** extract it anywhere you can write to and run `orb-taskbar.exe`. Its settings stay in the `data` folder next to the program.
- **Single `.exe`:** run it from any folder. Its settings are kept in your user profile, see [below](#build-and-run).

To remove it, turn off *Start with Windows* if you used it, exit the app and delete its files. The program is not code-signed, so Windows SmartScreen may ask for confirmation the first time (*More info* → *Run anyway*).

Or install it with [Scoop](https://scoop.sh), which keeps the settings across updates:

```powershell
scoop bucket add orb-taskbar https://github.com/trandat1114/orb-taskbar
scoop install orb-taskbar/orb-taskbar
```

## Build and run

Requirements: Windows 11, Rust stable (MSVC toolchain), Visual Studio Build Tools with the C++ workload and a Windows SDK.

```powershell
cargo build --release
.\target\release\orb-taskbar.exe
```

`pwsh scripts/package.ps1` builds the portable zip.

If there is a `data` folder next to the executable, everything is stored there. Otherwise `settings.json` is in `%APPDATA%\OrbTaskbar`, and positions, recent apps, the app cache and logs are in `%LOCALAPPDATA%\OrbTaskbar`. Files that 0.2.1 and earlier kept in `%APPDATA%` are moved at the first start. Orb Taskbar starts with Windows only if you turn that on.

| Option | Effect |
| --- | --- |
| `--data-dir <path>` | Store everything in this folder instead |
| `--safe-mode` | Use default settings without animation for this run |
| `--restore-defaults` | Move settings and positions to `.bak` files first |

## Using it

| Action | Result |
| --- | --- |
| Left click the orb | Open or close the panel |
| Drag the orb | Move it |
| Right click the orb | Menu: search, next monitor, reset position, snap, reduced motion, settings, hide (only while the taskbar is shown), exit |
| `Ctrl+Alt+Space` | Open search from anywhere; press again to hide the panel and orb and return to your app |
| `Ctrl+Alt+1…9` | Open or switch to the app carrying that number in the panel |
| `Tab` / `Shift+Tab` | Next / previous view |
| `↑` `↓`, `Page Up`, `Page Down` | Select |
| `Enter` | Run the selected item |
| `→` / `←` | Show the windows of an app / go back |
| Menu key, `Shift+F10`, right click | Item options: new instance, minimize, pin, reorder |
| `Esc` or click outside | Back, then close |

Hovering does nothing. A hidden orb leaves an icon in the notification area: click it to bring the orb back, or right click for search, settings and exit.

## Features

**Status header.** Time and date, network name, speaker level, battery percentage and the Windows keyboard language. Click a value to change it in place: the clock shows a month calendar, the network lists saved Wi-Fi networks in range, the speaker has volume buttons and a mute switch, the battery switches power plans and the language lists the installed layouts. Each list ends with a link to the full Windows page. Listing Wi-Fi networks needs location access to be on. A language switch made while the panel is open shows at once. It updates from Windows notifications while the panel is open. The language shown is the Windows input language of the app you were using, so the internal V/E switch of an input method such as Unikey is not reflected.

**Orb.** 48 px by default (32–80 px), 80% background opacity, never takes focus. Sizes scale with each monitor's DPI. A movement threshold separates a click from a drag.

**Position.** Free dragging across monitors, including negative coordinates. One position is saved per monitor and restored after a restart or display change. Snapping to edges or corners is optional.

**Views.** The panel opens on pinned and running apps. A rail on the right switches to recent apps, Windows Settings pages, commands and system controls, tray programs, and Orb settings.

**Tray programs.** Lists running programs that have a notification area icon. `Enter` activates their window or starts them again, which most tray programs answer by showing themselves. Windows offers no API for another program's tray icon, so their own right-click menus are not available. The list is read from the icon history Windows keeps in the registry.

**Launcher.** Window switching, custom commands and system controls. Restart, shut down and sign out need a second `Enter`. Search is fuzzy and ignores diacritics (`cai dat` finds `Cài đặt`). File search is off by default and limited to Desktop, Documents and Downloads.

**Window management.** Clicking a minimized app restores it and clicking an inactive app activates it. For the already active app: minimize (default), do nothing, or cycle its windows. Nothing is ever closed or terminated.

**Animation.** One-shot DirectComposition transitions run by the Windows compositor. *Reduced motion* keeps only a fade, *Completely static* removes all of it, and the Windows "Animation effects" setting is respected.

**Gaming protection.** While a fullscreen application is in front, the orb and panel are hidden and the global shortcuts are released. Everything returns when it leaves fullscreen. By default any fullscreen application counts. A maximized window does not, with or without a title bar.

**Settings.** Open *Orb settings* from the rail. Numbers have − and + buttons, on/off options a switch, and `←` `→` change the selected one. Colours, game process lists and custom commands are edited in `settings.json`, which is re-read the next time the panel opens.

**Start with Windows.** Off by default. The switch in Orb settings adds this copy of the program to your user's `Run` registry key and removes it again; no administrator rights are needed. The choice is not part of `settings.json`. If you turned the entry off in Task Manager or Windows Settings, turn it on there. After moving the program, turn the switch on again; before deleting it, turn the switch off.

**Hiding the taskbar.** Off by default. *Hide Windows taskbar* in Orb settings hides the taskbar of every monitor completely and gives its space to other windows. Windows ignores `Win+number` while its taskbar is hidden; `Ctrl+Alt+number` opens the apps numbered in the panel instead. While it is on, the orb cannot be hidden. Your previous auto-hide setting is restored when Orb Taskbar exits, when you turn the option off, and, through a small helper process, when the app is killed. If both were killed together, start the app again, or use `--restore-defaults`. While the taskbar is hidden, the tray view is the way to reach other programs' tray icons.

**Recovery.** Settings are written atomically and repaired if out of range. After three unclean exits in a row the next start runs in safe mode. Apart from the optional taskbar hiding and starting with Windows, the app changes nothing in Windows.

## Windows shortcuts

Only `RegisterHotKey` is used: no keyboard hook and no DLL injection. The shortcut parser cannot express the Windows key and rejects `Alt+Tab`, `Alt+F4` and `Ctrl+Esc`, so `Win+1…0`, `Win+T`, `Win+D`, `Win+E`, `Win+Tab` and `Alt+Tab` stay with Windows. The exception is the optional taskbar hiding: `Win+1…0` and `Win+T` act on the taskbar, so they do nothing while it is hidden.

**App numbers.** The panel numbers its apps: pinned ones first, then running ones in the order they appeared, so a number stays with its app until an earlier one is closed. `Ctrl+Alt+number` opens them from anywhere. If your keyboard layout types characters with `AltGr+number`, turn *App number shortcuts* off or change `app_modifiers` in `settings.json`.

Windows has no supported API to read or change the order of native taskbar pins, so Orb keeps its own pin list.

## Other limitations

- Windows of programs running as administrator may not be activated or minimized.
- Only windows on the current virtual desktop are listed.
- Fullscreen detection is heuristic. A borderless video player counts unless added to `ignored_processes`.
- The word an input method is composing appears in the search box and is searched as you type, but without the usual underline.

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

The self-test calls the application's own handlers without synthesising mouse or keyboard input. It hides the taskbar for a moment, and its shortcut check fails if another copy of the app is running. These still need a manual check: a physical shortcut press and mouse drag, detection with a real fullscreen game, launching and minimizing other applications, context menus, and dragging between monitors with different scaling.

Every push to `main` and every pull request runs formatting, Clippy and the tests on GitHub Actions. Changes that only touch documentation are skipped. To release, set `version` in `Cargo.toml`, commit, and push a matching tag such as `v0.3.0`: the workflow publishes the zip and the single `.exe`, and updates the Scoop manifest in `bucket`. `pwsh scripts/winget.ps1 -Version 0.3.0` then writes and validates the manifests for a pull request to [winget-pkgs](https://github.com/microsoft/winget-pkgs).

## Performance

Measured with `pwsh scripts/benchmark.ps1`, three runs each, on a Windows 11 development machine in normal use. The table was taken before the status header, tray view, taskbar hiding and app numbers were added, and has not been repeated since:

| | Collapsed | Panel kept open |
| --- | --- | --- |
| Startup until ready | 93–125 ms | 223–256 ms |
| First open of the panel | – | 136–158 ms |
| CPU time over 30 s | 0–16 ms | 234–484 ms |
| Working set | 34 MB | 52–53 MB |
| Private memory | 10 MB | 18–19 MB |

The executable of 0.3.0 is 1.2 MB, with the C runtime linked in. Searching 500 applications takes about 0.31 ms (`cargo bench -p orb-core`). These are figures from one machine, not a comparison with other tools.

## License

[MIT](LICENSE) © 2026 Trần Phú Đạt
