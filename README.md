# rfiles

### Ultra-lightweight file management, without the overhead.

Built on the rGUI toolkit (CPU-only, no GPU or async runtime). Linux + Wayland.

![rfiles showing the filesystem in list view](assets/screenshot.png)

## Features

- List view with sortable name/size/modified columns, hidden files, sidebar
  places, path editing, context menus, move/copy dialogs, rename, compress,
  trash and properties.
- Native fuzzy recursive search (`rsearch`) in a responsive bar next to the
  path field (`Ctrl+F`): empty query lists the current directory, first typed
  character starts a cancellable recursive scan in one short-lived worker
  thread, with match highlighting and result count. See
  [docs/search.md](docs/search.md).
- Internal drag-and-drop with ghost icon, drop onto folders or sidebar places,
  `Ctrl` to copy, multi-selection support.
- Wayland drag-and-drop (`wl_data_device`) with `text/uri-list` both as source
  and destination; copy/move negotiation between windows and applications.
- Shared cross-window clipboard (`Ctrl+C/X/V`), new window (`Ctrl+N`),
  undo/redo history (`Ctrl+Z`, `Ctrl+Y` / `Ctrl+Shift+Z`) and keyboard
  shortcuts documented in `docs/shortcuts.md`.
- Sidebar Settings with instant Light, Dark, Catppuccin and Nord themes.
  Add your own using [build-time JSON themes](docs/themes-spec.md); no
  runtime theme parser. Your selection is restored on the next launch.
- [Touch input](docs/touch.md): tap controls, long-press for the context menu,
  scroll the file list, and drag selected files with a finger.

## Benchmarks

Idle memory snapshots with the release binary (1,119,056 bytes), measured
about two seconds after opening each directory on Linux 6.6.118-4k (AArch64)
under Wayland:

| Directory | RSS | PSS |
|---|---:|---:|
| `/tmp/opencode` | 14,016 KiB | 7,100 KiB |
| `rfiles/src` | 13,932 KiB | 7,034 KiB |
| rGUI repository root | 13,972 KiB | 7,056 KiB |

RSS counts shared memory in full; PSS apportions it across processes. These
are single process-only snapshots, not peak usage or compositor-inclusive
measurements. Results vary by system and workload. See the
[measurement notes](https://github.com/luc444s/rGUI/blob/main/docs/measurements.md#rfiles-idle-rss-and-pss-2026-12-26)
for methodology and shared-memory figures.

Since the graphics memory audit, released SHM buffers are dropped after one
idle second and recreated on demand by the next repaint. On the same
1584×1020 logical window at 2× scale, idle PSS drops from ~13.8 MiB to
~1.2 MiB (`PSS_Shmem` 12.3 MiB → 0) while active peak memory is unchanged.
Windows that are maximized have twice the panel area of half-width windows;
compare memory only at the same logical geometry and scale. See
[docs/memory-audit.md](docs/memory-audit.md).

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

See `docs/` for the search engine and benchmarks, drag-and-drop, undo/redo,
shortcuts, clipboard and context menu specifications.

## License

MIT. The bundled Quicksand font is under the SIL Open Font License; see
`assets/COPYRIGHT`.
