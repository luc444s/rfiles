//! Solid file-type icons based on filename extensions.
use crate::paint::Painter;
use crate::state::{ACCENT, PAPER};
use rgui_core::Color;

const IMAGE_COLOR: Color = Color::rgb(88, 166, 224);
const TEXT_COLOR: Color = Color::rgb(122, 148, 182);

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum FileIconKind {
    Image,
    Text,
}

pub(crate) fn kind_for_name(name: &str) -> Option<FileIconKind> {
    let lower = name.to_ascii_lowercase();
    let (stem, ext) = match lower.rsplit_once('.') {
        Some((stem, ext)) => (stem, Some(ext)),
        None => (lower.as_str(), None),
    };
    if let Some(ext) = ext {
        if matches!(
            ext,
            "png"
                | "jpg"
                | "jpeg"
                | "jfif"
                | "gif"
                | "webp"
                | "bmp"
                | "svg"
                | "ico"
                | "tif"
                | "tiff"
                | "avif"
                | "heic"
                | "heif"
                | "psd"
                | "raw"
        ) {
            return Some(FileIconKind::Image);
        }
        if matches!(
            ext,
            "txt"
                | "md"
                | "markdown"
                | "rst"
                | "log"
                | "ini"
                | "cfg"
                | "conf"
                | "toml"
                | "yaml"
                | "yml"
                | "json"
                | "jsonc"
                | "xml"
                | "html"
                | "htm"
                | "css"
                | "scss"
                | "sass"
                | "less"
                | "rs"
                | "py"
                | "js"
                | "mjs"
                | "cjs"
                | "ts"
                | "tsx"
                | "jsx"
                | "c"
                | "cc"
                | "cpp"
                | "cxx"
                | "h"
                | "hh"
                | "hpp"
                | "cs"
                | "java"
                | "kt"
                | "kts"
                | "go"
                | "rb"
                | "php"
                | "pl"
                | "lua"
                | "sh"
                | "bash"
                | "zsh"
                | "fish"
                | "sql"
                | "csv"
                | "tsv"
                | "tex"
                | "org"
                | "nfo"
                | "pdf"
                | "doc"
                | "docx"
                | "odt"
                | "rtf"
                | "xls"
                | "xlsx"
                | "ods"
                | "ppt"
                | "pptx"
                | "odp"
        ) {
            return Some(FileIconKind::Text);
        }
    } else if matches!(
        stem,
        "readme" | "license" | "licence" | "changelog" | "authors" | "notice" | "makefile"
    ) {
        return Some(FileIconKind::Text);
    }
    None
}

pub(crate) fn draw(
    p: &mut Painter<'_, '_>,
    x: i32,
    y: i32,
    size: i32,
    kind: FileIconKind,
    is_symlink: bool,
    broken: bool,
) {
    let size = size.max(12);
    match kind {
        FileIconKind::Text => {
            let left = x + size * 3 / 16;
            let top = y + size / 16;
            let width = (size * 10 / 16).max(6);
            let height = (size * 14 / 16).max(8);
            p.rounded(left, top, width, height, (size / 8).max(2) as u32, TEXT_COLOR);
            let line = (size / 16).max(1);
            let lx = left + width / 5;
            let lw = (width * 3 / 5).max(2);
            p.fill(lx, top + height / 4, lw, line, PAPER);
            p.fill(lx, top + height / 2, lw, line, PAPER);
            p.fill(lx, top + height * 3 / 4, (lw * 2 / 3).max(1), line, PAPER);
        }
        FileIconKind::Image => {
            let left = x + size / 8;
            let top = y + size / 8;
            let width = (size * 3 / 4).max(8);
            let height = width;
            p.rounded(left, top, width, height, (size / 10).max(2) as u32, IMAGE_COLOR);
            let sun = (size * 3 / 16).max(2);
            p.circle(
                left + width - sun - width / 10,
                top + width / 10,
                sun,
                PAPER,
            );
            p.rounded(
                left + width / 7,
                top + height / 2,
                width * 5 / 12,
                (height * 3 / 10).max(2),
                (size / 16).max(1) as u32,
                PAPER,
            );
            p.rounded(
                left + width / 2,
                top + height * 7 / 12,
                width * 5 / 12,
                (height / 4).max(2),
                (size / 16).max(1) as u32,
                PAPER,
            );
        }
    }
    if is_symlink {
        let badge = (size * 8 / 16).max(8);
        p.circle(
            x + size - badge,
            y + size - badge,
            badge,
            if broken {
                Color::rgb(210, 86, 86)
            } else {
                ACCENT
            },
        );
        p.fill(
            x + size - badge * 3 / 4,
            y + size - badge * 3 / 4,
            (badge / 2).max(1),
            (badge / 2).max(1),
            PAPER,
        );
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn classifies_images_documents_and_other_files() {
        assert_eq!(kind_for_name("photo.PNG"), Some(FileIconKind::Image));
        assert_eq!(kind_for_name("notes.md"), Some(FileIconKind::Text));
        assert_eq!(kind_for_name("README"), Some(FileIconKind::Text));
        assert_eq!(kind_for_name("archive.zip"), None);
    }
}
