# rfiles

### Ultra-lightweight file management, without the overhead.

Built on the rGUI toolkit (CPU-only, no GPU or async runtime). Linux (Wayland and X11) and Windows (Win32).

![rfiles showing the filesystem in list view](assets/screenshot.png)

## Features

- List view with sortable name/size/modified columns, hidden files, sidebar
  places, path editing, context menus, move/copy dialogs, rename, compress,
  trash and properties.
- Native fuzzy recursive search powered by the independent
  [rsearch](https://github.com/luc444s/rsearch) crate in a responsive bar next
  to the path field (`Ctrl+F`): empty query lists the current directory, first
  typed character starts a cancellable recursive scan in one short-lived worker
  thread, with match highlighting and result count.
- Internal drag-and-drop with ghost icon, drop onto folders or sidebar places,
  `Ctrl` to copy, multi-selection support.
- Wayland drag-and-drop (`wl_data_device`) with `text/uri-list` both as source
  and destination; copy/move negotiation between windows and applications.
- Shared cross-window clipboard (`Ctrl+C/X/V`), sidebar keyboard focus (`Ctrl+N`),
  in-window folder tabs (`Ctrl+T`, `Ctrl+W`, `Ctrl+Tab`),
  undo/redo history (`Ctrl+Z`, `Ctrl+Y` / `Ctrl+Shift+Z`) and keyboard
  shortcuts documented in `docs/shortcuts.md`.
- Settings modal with instant Porcelain, Dark, Catppuccin and Nord themes,
  persisted default List/Grid view mode and optional native image thumbnails.
  Add your own using [build-time JSON themes](docs/themes-spec.md); no
  runtime theme parser. Your selection is restored on the next launch.
- Optional CPU-only image thumbnails in Grid view (JPEG, PNG, WebP, BMP and
  first-frame GIF) with four quality modes: Disabled by default, Economy
  (32×32 RGB565, 1 MiB RAM), Balanced (128×128 RGB565, 4 MiB RAM) and High
  Quality (256×256 RGBA8888, 16 MiB RAM). One on-demand worker, a bounded
  prioritized queue, generation-based cancellation, visible+prefetch lazy
  loading, EXIF orientation, byte-accounted LRU cache and an optional
  symlink-safe disk cache. See [thumbnails](docs/thumbnails.md) for
  architecture, decoder limits, benchmarks and dependency costs; no thumbnails
  are generated in List view or recursive search.
- [Vim hybrid mode](docs/vim-mode.md): modal hjkl navigation, visual selection, `:` commands and default terminal.
- [Touch input](docs/touch.md): tap controls, long-press for the context menu,
  scroll the file list, and drag selected files with a finger.
- Browser file picker integration: acts as the
  `org.freedesktop.impl.portal.FileChooser` backend, so Firefox/Chromium
  upload dialogs open a compact rfiles selection window. See
  [docs/portal.md](docs/portal.md).

## Benchmarks

Idle memory snapshots with the release binary (`2,636,576 bytes`, ~2.52 MiB),
measured about two seconds after opening each directory on Linux 6.6.118-4k
(AArch64) under Wayland, logical window 1584×1020 at 2× output scale, after
idle SHM buffers are released:

| Directory | RSS | PSS | PSS_Anon | PSS_File | PSS_Shmem |
|---|---:|---:|---:|---:|---:|
| `/tmp/opencode` | 1,856 KiB | 1,222 KiB | 280 KiB | 942 KiB | 0 KiB |
| `rfiles/src` | 1,788 KiB | 1,154 KiB | 224 KiB | 930 KiB | 0 KiB |
| rGUI repository root | 1,792 KiB | 1,158 KiB | 224 KiB | 934 KiB | 0 KiB |

All three runs used 1 thread, 8 open descriptors and 0 live SHM mappings;
`VmHWM` (active peak while painting the window before the idle release) was
26,564–26,880 KiB. Before the graphics memory audit, the same geometry held
four ARGB8888 SHM buffers: RSS ~27,056 KiB, PSS ~13,794 KiB and
`PSS_Shmem` ~12,628 KiB. The old ~14 MiB RSS / ~7 MiB PSS snapshot corresponded
to a half-width 788×1020 logical window with ~6,284 KiB of `PSS_Shmem`; window
area doubles all panel buffers, so compare only at equal logical geometry and
scale.

RSS counts shared memory in full; PSS apportions it across processes. These
are single process-only snapshots, not peak usage or compositor-inclusive
measurements. Results vary by system and workload. See the
[memory audit](docs/memory-audit.md) and
[measurement notes](https://github.com/luc444s/rGUI/blob/main/docs/measurements.md)
for methodology, buffer accounting, stress results, latency and limitations.

## Install

Requires Rust (edition 2021). The default build targets Linux with Wayland;
X11 and Win32 are optional backend features:

```sh
# Linux Wayland (default)
cargo install --path .

# Linux X11
cargo install --path . --no-default-features --features x11

# Windows (Win32)
cargo install --path . --no-default-features --features win32
```

From a Git checkout instead of a local one, use
`cargo install --git https://github.com/luc444s/rfiles` with the same feature
flags. On Linux, file actions use runtime helpers such as `xdg-open`, `tar`,
XDG user directories and a trash implementation at `$XDG_DATA_HOME/Trash`.

This installs `rfiles` into Cargo's bin directory (`~/.cargo/bin` normally).
The required rGUI library crates are vendored under `vendor/` so the repository
builds standalone. The search engine lives in the independent
[rsearch](https://github.com/luc444s/rsearch) repository and is linked as a Git
dependency.

## Run

```sh
rfiles [DIRECTORY] [--trace]
```

`--trace` prints directory loads and drag-and-drop diagnostics to stderr.

File picker and portal backend modes:

```sh
rfiles --picker --output FILE [--multiple] [--directory] [--title TEXT]
rfiles --portal
scripts/install-portal.sh /ruta/a/rfiles
```

`--picker` is the compact selection window; `--portal` serves
`org.freedesktop.impl.portal.FileChooser` over the session bus. See
[docs/portal.md](docs/portal.md).

See `docs/` for drag-and-drop, undo/redo, shortcuts, clipboard and context menu
specifications. Search engine documentation, benchmarks and examples live in
the [rsearch](https://github.com/luc444s/rsearch) repository.

## License

MIT. The bundled Quicksand font is under the SIL Open Font License; see
`assets/COPYRIGHT`.
