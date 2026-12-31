# Contributing

Thanks for having a look! Bug reports, ideas and small fixes are all welcome, and you don't need to know Win32 to help.

## Found a bug or have an idea?

[Open an issue](https://github.com/trandat1114/orb-taskbar/issues/new/choose). For a bug, the Windows version, your monitor setup and the log file are usually what it takes to track it down. The template tells you where the log is.

Planning something bigger than a small fix? Open an issue first, so you don't spend a weekend on something that doesn't fit.

## Getting it running

You need Windows 11, Rust stable (MSVC toolchain) and the Visual Studio Build Tools with the C++ workload and a Windows SDK.

```powershell
git clone https://github.com/trandat1114/orb-taskbar
cd orb-taskbar
cargo run
```

Use PowerShell rather than Git Bash: Git ships its own `link.exe`, which can get picked up instead of the Microsoft linker.

To try things without touching your own settings, give it a folder of its own:

```powershell
cargo run -- --data-dir "$env:TEMP\orb-dev"
```

## Where things live

The [architecture table](README.md#architecture) lists every crate. In short:

- **Search and ranking:** `orb-core`
- **Commands and Windows Settings pages in the search:** `orb-launcher`
- **Options and their defaults:** `orb-settings`
- **How the panel looks and reacts to keys:** `orb-ui` and `orb-renderer`
- **Anything that calls Windows:** `orb-platform-windows`, and only there

Most of it is plain Rust with ordinary unit tests.

## Before you open a pull request

CI runs these three, so you may as well run them first:

```powershell
cargo fmt --all
cargo clippy --workspace --all-targets -- -D warnings
cargo test --workspace
```

If you changed something you can see, add a screenshot. If you changed how windows, shortcuts or the taskbar behave, the self-test described under [Testing](README.md#testing) is worth a run.

## Things I'd like to keep

- Small and quiet: no polling while the orb is collapsed, and think twice before adding a dependency.
- No keyboard hooks and no DLL injection.
- No network access of its own.
- Whatever the app changes in Windows, it can undo.

By contributing you agree that your work is released under the [MIT license](LICENSE).
