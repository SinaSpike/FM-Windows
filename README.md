# FM

**A lightweight file manager, dock, downloader and task manager for Windows, written in Rust.**

One small executable. No Electron, no web view, no administrator rights.

[فارسی](README.fa.md)

> **Beta.** Expect bugs, and keep a backup of important files. Please report problems in Issues.

![File manager](docs/screenshots/files.png)

## Install

1. Download **`FM-Setup.exe`** from the [latest release](../../releases/latest).
2. Run it. Dock and Island are optional and unticked by default.
3. To remove it, use **Settings → Apps** in Windows.

The files are not code-signed yet, so Windows SmartScreen may warn you (**More info → Run anyway**).
Only do that for a file downloaded from this repository's Releases page.

## Features

**File manager**
- Tabs, dual pane, details / tiles / list / column views, grouping and filtering
- Drag and drop to and from other apps, selection by dragging a box, undo / redo
- Recycle Bin, colored tags, command palette, live search
- Browse zip, 7z and tar archives like folders
- Folder size map, duplicate finder, Git status marks
- Themes, custom fonts and wallpaper, Persian interface and Jalali dates

**Dock**
- Windows 11 style bar with pinned apps, window previews and a slight magnification
- Search menu for apps, files and Windows settings
- Volume and output device control, and the tray icons of running apps behind a ^ button

**Island**: clock, media keys, download progress, battery, CPU and RAM at the top of the screen.

**Downloader**: multiple connections with per-connection progress, pause and resume, queue, filters, speed graph, automatic retry, speed limit, HTTP and SOCKS5 proxy.

**Task manager**: processes grouped with icons and a details pane, CPU, memory, disk, network and GPU graphs, session history, services, startup apps and network connections.

**Cleaner**: analyzes temporary files and caches, lists every file, and removes only what you tick.

![Dock](docs/screenshots/dock.png)
![Island](docs/screenshots/island.png)

<sub>Screenshots are from a Linux test build; on Windows some icons and fonts differ.</sub>

## Good to know

- By default the Dock **replaces the Windows taskbar**, so the Dock hosts the tray icons itself.
  If an icon is missing or misbehaves, turn off *Use the Dock instead of the Windows taskbar* in **Settings → Dock**.
- If the taskbar does not come back, run `FM.exe --show-taskbar`.
- Not included yet: FTP/SFTP, the full Windows right-click menu, replacing Open/Save dialogs.

## Build from source

Needs a recent stable [Rust](https://rustup.rs) and MinGW-w64 (its `windres` adds the icon and version info).

```sh
rustup target add x86_64-pc-windows-gnu
cargo build --release --target x86_64-pc-windows-gnu
```

To build the installer, copy `target/x86_64-pc-windows-gnu/release/fm.exe` to `installer/FM.exe` and run
[NSIS](https://nsis.sourceforge.io): `makensis installer/fm.nsi`.

## License

[MIT](LICENSE). See also [third-party components](THIRD-PARTY.md).
