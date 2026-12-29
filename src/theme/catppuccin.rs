use super::{rgb, Palette};

// Catppuccin Mocha-inspired palette, compiled into the binary.
pub(super) const PALETTE: Palette = Palette {
    top: rgb(24, 24, 37),
    side: rgb(30, 30, 46),
    list: rgb(17, 17, 27),
    status: rgb(24, 24, 37),
    border: rgb(69, 71, 90),
    text: rgb(205, 214, 244),
    muted: rgb(166, 173, 200),
    faint: rgb(127, 132, 156),
    accent: rgb(137, 180, 250),
    select: rgb(49, 54, 75),
    field: rgb(49, 50, 68),
    folder: rgb(249, 226, 175),
    folder_tab: rgb(245, 194, 231),
    paper: rgb(205, 214, 244),
    paper_edge: rgb(147, 153, 178),
    close_bg: rgb(49, 50, 68),
    close_ink: rgb(205, 214, 244),
    surface: rgb(30, 30, 46),
    modal: rgb(21, 21, 33),
    header: rgb(30, 30, 46),
    cursor: rgb(49, 50, 68),
    error: rgb(243, 139, 168),
    on_accent: rgb(24, 24, 37),
};
