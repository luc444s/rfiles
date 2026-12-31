<p align="center">
  <img src="assets/logo.svg" width="128" height="128" alt="rfiles logo">
</p>

# rfiles

### 2 MB RSS. Ultra-lightweight file management.

Built on the rGUI toolkit (CPU-only, no GPU or async runtime). Linux (Wayland and X11) and Windows (Win32).

![rfiles showing the filesystem in list view](assets/screenshots/list-dark.png)

## Screenshots

| Grid view (dark) | Grid view (light) |
|---|---|
| ![rfiles grid view in the dark theme](assets/screenshots/grid-dark.png) | ![rfiles grid view in the light theme](assets/screenshots/grid-light.png) |
| **Alternate icon pack (dark)** | **Path editing (dark)** |
| ![rfiles grid view with an alternate icon pack](assets/screenshots/grid-icon-pack.png) | ![rfiles with the path bar in edit mode](assets/screenshots/path-edit.png) |

## Features

- List view with sortable name/size/modified columns, hidden files, sidebar
  places, path editing, context menus, move/copy dialogs, rename, compress,
  trash and properties.
- Native fuzzy recursive search powered by the independent
  [rsearch](https://github.com/luc444s/rsearch) crate in a responsive bar next
  to the path field (`Ctrl+F`): empty query lists the current directory, first
  typed character starts a cancellable recursive scan in one short-lived worker
  thread, with match highlighting and result count. `Ctrl+P` opens a centered
  universal search modal across all drives with fuzzy matching, keyboard
  navigation and direct open inside rfiles on click/Enter. Results closest to
  the home directory rank first; toggle locally with
  `$XDG_CONFIG_HOME/rfiles/search_home_first` (`true` by default, `false`/`off`
  to disable).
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
   Settings → Update compares the installed build with the latest `main`
   commit and updates from source after user confirmation.
  Settings → Themes has Themes, Colors and Icons tabs: edit the 22 palette
  colors and import SVGs into editable icon packs without SVG rendering;
  `:colors set ROLE #RRGGBB` also saves individual color overrides.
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

Idle memory snapshot of the current release binary (`7,934,648 bytes`, ~7.57 MiB)
on Linux 6.6.118-4k (AArch64) under GNOME Wayland, taken from a running normal
window after idle SHM buffers are released:

| Metric | Value |
|---|---:|
| RSS | 2,836 KiB |
| PSS | 2,127 KiB |
| PSS_Anon | 524 KiB |
| PSS_File | 1,603 KiB |
| PSS_Shmem | 0 KiB |
| VmHWM (active peak) | 40,776 KiB |
| Threads | 1 |
| Open descriptors | 9 |

RSS counts shared memory in full; PSS apportions it across processes. These
are single process-only snapshots, not peak usage or compositor-inclusive
measurements. Results vary by system and workload. See the historical
[memory audit](docs/memory-audit.md) and
[measurement notes](https://github.com/luc444s/rGUI/blob/main/docs/measurements.md)
for methodology, buffer accounting, stress results, latency and limitations.

## Install

Requires Rust (edition 2021). Clone the repository and run the one-run Rust
installer from its root; it detects Linux Wayland/X11 or Windows and builds
the matching backend:

```sh
git clone https://github.com/luc444s/rfiles
cd rfiles

# Works on Linux and Windows; detects the platform/backend automatically.
# It also installs the bundled RFiles RPACK icon pack for the current user.
cargo install-rfiles

# Install only the bundled RFiles and Bootstrap RPACK icon packs
cargo install-rfiles-pack

# Same without the cargo alias
cargo run --release --manifest-path tools/installer/Cargo.toml
```

`cargo install-rfiles` is a repository-local Cargo alias, so run it from the
cloned repository root. On Linux the installer also registers the `rfiles.desktop` launcher entry,
installs the official `assets/logo.svg` as the user's `rfiles` hicolor icon,
and sets up the optional xdg-desktop-portal FileChooser backend for browsers
(Firefox/Chromium) via `scripts/install-portal.sh`.

Pass `--backend wayland|x11|win32` to override detection or `--dry-run` to
print the detected backend and cargo command without building:

```sh
cargo install-rfiles --backend x11 --dry-run
cargo run --release --manifest-path tools/installer/Cargo.toml -- --dry-run
```

Manual installs are also possible:

```sh
# Linux Wayland (default)
cargo install --locked --path .

# Linux X11
cargo install --locked --path . --no-default-features --features x11

# Windows (Win32)
cargo install --locked --path . --no-default-features --features win32
```

From a Git checkout instead of a local one, use
`cargo install --git https://github.com/luc444s/rfiles` with the same feature
flags. On Linux, file actions use runtime helpers such as `xdg-open`, `tar`,
XDG user directories and a trash implementation at `$XDG_DATA_HOME/Trash`.

This installs `rfiles` into Cargo's bin directory (`~/.cargo/bin` normally).
The required rGUI library crates are vendored under `vendor/` so the repository
builds standalone. To publish changes in both independent repositories, keep
`rfiles` and `rGUI` as siblings and run `./scripts/sync-rgui.sh "commit message"`.
The native SVG icon compiler is `vendor/rgui-iconc`; it originates in rGUI.
The bundled **RFiles** (24 icons, source in `themes/rfiles-icons/`,
compiled as `themes/rfiles.rpack`) and **Bootstrap** (2051 tintable icons,
`themes/bootstrap.rpack`) RPACK v2 icon packs are embedded in the binary and
installed automatically on first launch; `cargo install-rfiles` and
`cargo install-rfiles-pack` also preinstall both. Select them in Settings →
Appearance → Icon pack or with `:icons use RFiles` / `:icons use Bootstrap`. The opt-in beta RPACK v2
preview and archive import are documented in
[`docs/icon-themes.md`](docs/icon-themes.md); native icons remain the default.
It synchronizes source files, commits only the shared source in each repository,
and pushes both. If the same file was changed differently in both repositories,
it stops and asks you to resolve the conflict. Cargo manifests and test asset
paths remain specific to each repository. The search engine lives in the independent
[rsearch](https://github.com/luc444s/rsearch) repository and is linked as a Git
dependency.

## Run

```sh
rfiles [DIRECTORY] [--trace]
rfiles update --latest
```

`--trace` prints directory loads and drag-and-drop diagnostics to stderr.
`rfiles update --latest` pulls the latest source (or clones it when no local
checkout is available), rebuilds the matching Wayland/X11/Win32 backend with
Cargo, reinstalls the binary, and updates the bundled `RFiles` and `Bootstrap`
RPACK icon packs.
Add `--dry-run` to print the plan without changing anything.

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
