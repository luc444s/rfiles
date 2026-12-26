# rfiles

### Ultra-lightweight file management, built for Wayland.

Built on the rGUI toolkit (CPU-only, no GPU or async runtime). Linux + Wayland.

![rfiles showing the filesystem in list view](assets/screenshot.png)

## Features

- List view with sortable name/size/modified columns, hidden files, sidebar
  places, path editing, context menus, move/copy dialogs, rename, compress,
  trash and properties.
- Internal drag-and-drop with ghost icon, drop onto folders or sidebar places,
  `Ctrl` to copy, multi-selection support.
- Wayland drag-and-drop (`wl_data_device`) with `text/uri-list` both as source
  and destination; copy/move negotiation between windows and applications.
- Shared cross-window clipboard (`Ctrl+C/X/V`), new window (`Ctrl+N`),
  undo/redo history (`Ctrl+Z`, `Ctrl+Y` / `Ctrl+Shift+Z`) and keyboard
  shortcuts documented in `docs/shortcuts.md`.

## Install

Requires Rust (edition 2021), a Wayland compositor and Linux. Runtime helpers
used by file actions: `xdg-open`, `tar`, XDG user directories and a trash
implementation at `$XDG_DATA_HOME/Trash`.

```sh
cargo install --git https://github.com/luc444s/rfiles
```

Or from a local checkout:

```sh
git clone https://github.com/luc444s/rfiles
cd rfiles
cargo install --path .
```

This installs `rfiles` into Cargo's bin directory (`~/.cargo/bin` normally).
The required rGUI library crates are vendored under `vendor/` so the repository
builds and installs standalone.

## Run

```sh
rfiles [DIRECTORY] [--trace]
```

`--trace` prints directory loads and drag-and-drop diagnostics to stderr.

See `docs/` for the drag-and-drop, undo/redo, shortcuts, clipboard and context
menu specifications.

## License

MIT. The bundled Quicksand font is under the SIL Open Font License; see
`assets/COPYRIGHT`.
