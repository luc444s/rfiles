# Themes and settings — phase 1

## Scope

The Settings control is anchored to the bottom of the sidebar, below the
filesystem places. Clicking it opens a centered modal dialog with the theme
list and the default view mode (List or Grid). Clicking outside the dialog,
its close button, Done, or pressing Escape closes it. Selecting a theme or
view mode applies it immediately; the theme and view mode persist in
`$XDG_CONFIG_HOME/rfiles/theme` and `$XDG_CONFIG_HOME/rfiles/view`. The theme
list shows four rows; scroll over it to reach additional themes.

The built-in presets are Porcelain (default), Dark, Catppuccin (Mocha-inspired),
and Nord. Each lives in a separate Rust file under `src/theme/`. The palette
changes the toolbar, sidebar, file list, headers, status bar, selection, icons,
menus, dialogs, and the in-window drag preview. The external Wayland drag
icon is still drawn by the toolkit and retains its default colors.
Theme selection is window-local and is not
live-synchronized with other open windows in this phase. A newly opened
window reads the last saved theme.

## Custom themes: build-time JSON

Create a `*.json` file in `themes/`, using
[`example.json.example`](../themes/example.json.example) as a template.
Give it a unique, nonempty `name` (at most 32 bytes; no control characters)
and all 22 color roles shown in the example, using `#RRGGBB` values. The build rejects missing
roles, unknown keys, malformed colors, and duplicate names. Custom themes
are sorted by filename and shown after the four built-in presets.

Rebuild with `cargo build --release` from the standalone `rfiles` checkout.
`build.rs`
reads and validates the JSON **at build time** and generates Rust constants
embedded in the binary. There is no JSON parser, theme file lookup, or
theme interpreter in the running application. Modifying a JSON file requires
another build; simply dropping a file next to an installed binary does not
install a theme.

Colors are RGB (opaque). `text` and `muted` should contrast with `list`,
`side`, and `surface`; `on_accent` should contrast with `accent`. The build
validates syntax, not perceptual contrast.

## Geometry and behavior

Settings and theme rows use the same logical coordinates for drawing and
hit-testing. Places are hidden if they would intersect the reserved footer
or expanded selector. A window too short to fit the selector does not show
theme choices until resized; the Settings control is visible if it fits.
Selection repaints all four app regions and updates the background color,
without starting a timer or creating new UI surfaces. The chosen theme name
is atomically written to `$XDG_CONFIG_HOME/rfiles/theme`, or to
`$HOME/.config/rfiles/theme` if `XDG_CONFIG_HOME` is unset or relative. The
default view mode is written similarly to `rfiles/view` and restored on the
next launch.
On the next launch an unknown or unavailable custom theme falls back to
Porcelain. If saving fails, the current window still changes theme and the
status bar reports the error.

Runtime color overrides are supported through the fixed-format
`$XDG_CONFIG_HOME/rfiles/colors` file. `:colors set ROLE #RRGGBB`,
`:colors list`, and `:colors reset` edit them without a runtime JSON parser.
Theme changes retain these overrides. Settings → Themes → Colors offers the
22-role grid, live HSV/RGB preview, hex entry, Apply/Revert, reset and preset
copying. Preset copying cycles through the installed themes each click.
See [customization-spec.md](customization-spec.md) for design details.
OS theme detection and automatic switching remain out of scope.
