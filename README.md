<p align="center">
  <img src="assets/mica.png" alt="Mica icon" width="96" height="96" />
</p>

# Mica

[![Rust](https://img.shields.io/badge/Rust-2024-DEA584?logo=rust&logoColor=white)](https://www.rust-lang.org/)
![Platform](https://img.shields.io/badge/Platform-Windows%2011-0078D4?logo=windows&logoColor=white)
![Interface](https://img.shields.io/badge/Interface-egui%200.38-5E5E5E)
![Renderer](https://img.shields.io/badge/Renderer-Direct3D%2011-2E7D32)
![License: GPL-3.0](https://img.shields.io/badge/License-GPL--3.0-blue)

**A native, frosted-glass file explorer for Windows 11 in Rust — the File Explorer you know, in a single small program.**

Mica looks and behaves like the Windows 11 File Explorer: the same tabs, command bar, layouts,
shortcuts and menus, on a window made of real Windows acrylic. The interface is drawn with
[egui](https://github.com/emilk/egui) through its own Direct3D 11 painter, while icons,
thumbnails, copying, the Recycle Bin and Quick access come straight from Windows. Everything
fits in one executable (~9 MB) with no Electron and no WebView.

> **Built with AI assistance.** This project was "vibecoded": designed, implemented and
> iterated through conversations with AI. It is a real, tested Windows app, but it is also an
> experiment in what can be built that way — so read the code with that in mind, and please
> open an issue if you find something odd.

## Features

- **Frosted glass.** Real Windows acrylic behind the whole window, with *Mica Alt*, *Mica* and
  *Solid* to choose from. Follows the light or dark theme and the accent colour of Windows.
- **Tabs like in Explorer.** Drag to reorder, middle-click to close, reopen closed ones, and
  hold files over a tab to open it. Every tab keeps its own history.
- **Eight layouts.** Extra large, large, medium and small icons, List, Details, Tiles and
  Content, with thumbnails. Details has columns you can resize, hide and sort by.
- **Sorted the way you left it.** Every folder remembers its own order. Downloads starts with
  the newest, everything else with the name.
- **The same copy engine as Explorer.** Copy, move, rename and delete go through
  `IFileOperation`, so you get Windows' own progress window, conflict dialogs and administrator
  prompts — plus undo and redo.
- **Recycle Bin built in.** Opens inside Mica with the original location and the date deleted.
  Restore, delete for good or empty it, and you are always asked before anything is gone.
- **Your real menus.** A clean Windows 11 style menu first, and *Show more options* for the
  classic one with every extension you have installed.
- **Drag and drop.** Works between folders, tabs, File Explorer and other programs.
- **Search in subfolders.** Results appear while you wait, closest folders first. Use several
  words, or `*` and `?`.
- **Details and preview panes.** Facts about the selection, or a look at pictures and text
  and a still of PDFs and videos, without opening them.
- **Never in the way.** Folders, icons, thumbnails and searches load on background threads, and
  Mica uses no processor time while nothing changes.
- **Quiet animations.** Short fades and glides of 0.1 to 0.16 seconds. They are off when
  *Animation effects* is turned off in Windows.

## What it shows

| Area | Details |
|---|---|
| Title bar | Tabs on the glass, with Windows' own snap layouts on the maximize button |
| Navigation bar | Back, forward, up and refresh, an address bar with clickable folders and suggestions while typing, and search |
| Command bar | New, cut, copy, paste, rename, share, delete, sort, view and more — or empty and restore in the Recycle Bin |
| Sidebar | Home, OneDrive and other cloud folders, Quick access (shared with File Explorer), This PC, Network and Recycle Bin, with folders that unfold |
| Home | Quick access as tiles and recently used files |
| This PC | Drives with their free space |
| File list | Any of the eight layouts, with the same names, types and sizes as in Explorer |
| Side pane | Details of the selection, or a preview of the file |
| Status bar | Number of items, the selection and its size, and two layout buttons |

## Requirements

- **Windows 11 (64-bit).** Version 22H2 or newer for the glass materials
- For building from source: **Rust 1.96 or newer** (edition 2024 — `cargo` + `rustc`) and the
  **Visual Studio C++ Build Tools**

## Install

Download **`mica.exe`** from the
[Releases](https://github.com/larpingpalma/Mica/releases/latest) page and run it. That one file
is the whole program: there is no installer and nothing else to download. Keep it wherever you
like and pin it to Start or the taskbar.

The file is not signed, so Windows SmartScreen may warn you on the first start. Choose
**More info → Run anyway** to open it, or build Mica yourself:

```bash
git clone https://github.com/larpingpalma/Mica.git
cd Mica
cargo build --release
```

The release binary is written to `target\release\mica.exe`.

## Usage

```bash
# Open Mica at Home
mica

# Open a folder directly
mica "C:\Some\Folder"
```

The **⋯** button in the command bar holds the theme, the window material and the undo and redo
commands. Settings are kept in `%APPDATA%\Mica\settings.json`.

## Controls

The shortcuts are the ones from File Explorer.

| Key | Action |
|---|---|
| `Ctrl+T` / `Ctrl+W` | New tab / close tab |
| `Ctrl+Shift+T` | Reopen the last closed tab |
| `Ctrl+Tab` / `Ctrl+Shift+Tab` | Next / previous tab |
| `Ctrl+1` – `Ctrl+8` / `Ctrl+9` | Go to that tab / to the last tab |
| `Ctrl+N` | New window |
| `Alt+←` / `Alt+→` / `Alt+↑` | Back / forward / up |
| `Ctrl+L` / `Alt+D` / `F4` | Edit the address |
| `Ctrl+F` / `Ctrl+E` / `F3` | Search |
| `Enter` / `Alt+Enter` | Open / show properties |
| `F2` | Rename, also several files at once |
| `Ctrl+C` / `Ctrl+X` / `Ctrl+V` | Copy / cut / paste |
| `Ctrl+Shift+C` | Copy as path |
| `Ctrl+Z` / `Ctrl+Y` | Undo / redo |
| `Del` / `Shift+Del` | Move to the Recycle Bin / delete permanently |
| `Ctrl+Shift+N` | New folder |
| `Ctrl+Shift+1` – `Ctrl+Shift+8` | Switch the layout |
| `Alt+P` / `Alt+Shift+P` | Preview pane / details pane |
| `Shift+F10` | Classic context menu |
| `F5` / `F11` | Refresh / full screen |

**Mouse:** `Ctrl` + scroll wheel changes the layout, the side buttons go back and forward, a
middle click opens a folder in a new tab, and a second click on a selected name renames it.

## Run the tests

```bash
cargo test
```

The test suite verifies sorting and names like in Explorer, breadcrumbs and typed addresses,
tab history, selection, search and wildcards, drop rules, saved settings and icon
transparency. It also copies, moves, renames, deletes, undoes and restores real temporary
files through Windows, including the Recycle Bin. Only files made by the tests are touched.

## Project layout

```text
.
├── Cargo.toml                  Dependencies and metadata
├── build.rs                    Icon and name of the program, as Windows shows them
├── .cargo/config.toml          Builds the C runtime into the program
├── LICENSE                     GNU General Public License v3.0
├── assets/                     Mica's icon (.ico and .png)
└── src/
    ├── main.rs                 Entry point and command line
    ├── app/                    Window and frame loop, tabs, actions, keyboard shortcuts
    ├── background/             Worker threads, file operations queue, icon and thumbnail cache
    ├── config/                 Settings and how they are saved
    ├── filesystem/             Folder listing, metadata, sorting, search, drives, folder watching
    ├── theme/                  Colours, fonts, sizes and motion
    ├── ui/                     Title bar, address bar, command bar, sidebar, layouts, panes, menus
    ├── windows/                Win32: painter, glass, file operations, Recycle Bin, menus, drag and drop
    └── tests.rs                Tests
```

## License

This project is licensed under the **GNU General Public License v3.0**. You may use, modify
and distribute it under the terms of that license; derivative works must also be released
under GPL-3.0. See [LICENSE](LICENSE) for the full text.

Mica is an independent open-source project and is not affiliated with, endorsed by, or
sponsored by Microsoft. Windows and File Explorer are trademarks of Microsoft.
