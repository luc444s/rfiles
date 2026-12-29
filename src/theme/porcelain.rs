use super::{rgb, Palette};

// Porcelain light palette.
pub(super) const PALETTE: Palette = Palette {
    top: rgb(241, 241, 239),
    side: rgb(239, 239, 236),
    list: rgb(250, 250, 249),
    status: rgb(241, 241, 239),
    border: rgb(214, 216, 220),
    text: rgb(37, 40, 46),
    muted: rgb(89, 97, 109),
    faint: rgb(139, 146, 156),
    accent: rgb(40, 93, 158),
    select: rgb(220, 232, 245),
    field: rgb(229, 229, 227),
    folder: rgb(242, 190, 98),
    folder_tab: rgb(226, 168, 80),
    paper: rgb(245, 246, 247),
    paper_edge: rgb(139, 149, 163),
    close_bg: rgb(228, 229, 230),
    close_ink: rgb(80, 88, 100),
    surface: rgb(246, 248, 251),
    modal: rgb(255, 255, 255),
    header: rgb(241, 241, 239),
    cursor: rgb(232, 237, 243),
    error: rgb(180, 35, 53),
    on_accent: rgb(255, 255, 255),
};
