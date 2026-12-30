use super::*;
pub(crate) fn dialog_rect(layout: &Layout, dialog: &Dialog) -> Rect {
    let w = 440.min(layout.width - 16).max(200);
    let wanted = match dialog.kind {
        DialogKind::Input { .. } => 168,
        DialogKind::Properties => 300,
        DialogKind::ConfirmUndo => 190,
        DialogKind::AppChooser { .. } => 460,
    };
    let h = wanted.min(layout.height - 16).max(120);
    Rect::new(
        (layout.width - w) / 2,
        (layout.height - h) / 2,
        w as u32,
        h as u32,
    )
}
pub(crate) fn dialog_buttons(layout: &Layout, dialog: &Dialog) -> (Rect, Rect) {
    let r = dialog_rect(layout, dialog);
    let ok = Rect::new(
        r.x + r.w as i32 - 12 - 96,
        r.y + r.h as i32 - 12 - 28,
        96,
        28,
    );
    let cancel = Rect::new(ok.x - 8 - 96, ok.y, 96, 28);
    (cancel, ok)
}
pub(crate) const APP_CHOOSER_ROW_H: i32 = 30;

pub(crate) fn app_chooser_list_rect(layout: &Layout, dialog: &Dialog) -> Rect {
    let r = dialog_rect(layout, dialog);
    Rect::new(
        r.x + 12,
        r.y + 58,
        (r.w as i32 - 30).max(0) as u32,
        (r.h as i32 - 58 - 52).max(0) as u32,
    )
}

pub(crate) fn app_chooser_max_scroll(layout: &Layout, dialog: &Dialog, count: usize) -> i32 {
    let list = app_chooser_list_rect(layout, dialog);
    (count as i32 * APP_CHOOSER_ROW_H - list.h as i32).max(0)
}

pub(crate) enum InputPurpose {
    MoveTo { paths: Vec<PathBuf> },
    CopyTo { paths: Vec<PathBuf> },
    Compress { dir: PathBuf, names: Vec<OsString> },
}
#[derive(Clone, Copy)]
pub(crate) struct HeldKey {
    pub(crate) code: u32,
    pub(crate) ctrl: bool,
    pub(crate) shift: bool,
    pub(crate) alt: bool,
    pub(crate) next_due: Instant,
}
#[derive(Clone)]
pub(crate) struct InlineEdit {
    pub(crate) path: PathBuf,
    pub(crate) text: String,
    /// Insertion caret as a character index in `text`.
    pub(crate) cursor: usize,
    /// Selection anchor as a character index; `None` means no selection.
    pub(crate) anchor: Option<usize>,
    /// True while the pointer is dragging a text selection inside the field.
    pub(crate) selecting: bool,
}
pub(crate) enum DialogKind {
    Input {
        purpose: InputPurpose,
        action: &'static str,
    },
    Properties,
    ConfirmUndo,
    AppChooser {
        paths: Vec<PathBuf>,
        apps: Vec<(String, String)>,
        scroll: i32,
    },
}
pub(crate) struct Dialog {
    pub(crate) kind: DialogKind,
    pub(crate) title: String,
    pub(crate) text: String,
    pub(crate) error: Option<String>,
    pub(crate) lines: Vec<String>,
}

#[derive(Clone, Copy)]
pub(crate) struct Fonts {
    pub(crate) small: Strike<'static>,
    pub(crate) body: Strike<'static>,
    pub(crate) title: Strike<'static>,
    pub(crate) status: Strike<'static>,
    pub(crate) mono: Strike<'static>,
}

#[derive(Clone, Copy)]
pub(crate) struct ScrollbarDrag {
    pub(crate) grab_offset: i32,
}
