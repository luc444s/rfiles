//! File-type icons compiled from assets/icons/files/*.svg to static geometry.
//! Directory icons and the image-specific fallback have no v2 equivalents.
use crate::paint::Painter;
use crate::state::{ACCENT, PAPER};
use rgui_core::Color;

#[path = "file_icon_data.rs"]
mod data;

#[derive(Clone, Copy)]
enum IconOp {
    Rect {
        x: f32,
        y: f32,
        w: f32,
        h: f32,
        r: f32,
        color: Color,
    },
    Circle {
        x: f32,
        y: f32,
        r: f32,
        color: Color,
    },
    Path {
        edges: &'static [(f32, f32, f32, f32)],
        fill: bool,
        width: f32,
        color: Color,
    },
}

const IMAGE_COLOR: Color = Color::rgb(88, 166, 224);

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum FileIconKind {
    Archive,
    Code,
    Config,
    Doc,
    Docx,
    Generic,
    Pdf,
    Ppt,
    Pptx,
    Txt,
    Xls,
    Xlsx,
    Image,
}

pub(crate) fn kind_for_name(name: &str) -> Option<FileIconKind> {
    let (stem, extension) = name.rsplit_once('.').unwrap_or((name, ""));
    let kind = if matches_ignore_case(
        extension,
        &["zip", "7z", "rar", "tar", "gz", "bz2", "xz", "zst", "tgz"],
    ) {
        FileIconKind::Archive
    } else if matches_ignore_case(
        extension,
        &[
            "rs", "py", "js", "mjs", "cjs", "ts", "tsx", "jsx", "c", "cc", "cpp", "cxx", "h", "hh",
            "hpp", "cs", "java", "kt", "kts", "go", "rb", "php", "pl", "lua", "sh", "bash", "zsh",
            "fish", "sql", "html", "htm", "css", "scss", "sass", "less",
        ],
    ) {
        FileIconKind::Code
    } else if matches_ignore_case(
        extension,
        &[
            "ini", "cfg", "conf", "toml", "yaml", "yml", "json", "jsonc", "xml",
        ],
    ) {
        FileIconKind::Config
    } else if matches_ignore_case(extension, &["doc", "odt", "rtf"]) {
        FileIconKind::Doc
    } else if extension.eq_ignore_ascii_case("docx") {
        FileIconKind::Docx
    } else if extension.eq_ignore_ascii_case("pdf") {
        FileIconKind::Pdf
    } else if matches_ignore_case(extension, &["ppt", "odp"]) {
        FileIconKind::Ppt
    } else if extension.eq_ignore_ascii_case("pptx") {
        FileIconKind::Pptx
    } else if matches_ignore_case(extension, &["xls", "ods"]) {
        FileIconKind::Xls
    } else if extension.eq_ignore_ascii_case("xlsx") {
        FileIconKind::Xlsx
    } else if matches_ignore_case(
        extension,
        &[
            "png", "jpg", "jpeg", "jfif", "gif", "webp", "bmp", "svg", "ico", "tif", "tiff",
            "avif", "heic", "heif", "psd", "raw",
        ],
    ) {
        FileIconKind::Image
    } else if matches_ignore_case(
        extension,
        &[
            "txt", "md", "markdown", "rst", "log", "csv", "tsv", "tex", "org", "nfo",
        ],
    ) || (extension.is_empty()
        && matches_ignore_case(
            stem,
            &[
                "readme",
                "license",
                "licence",
                "changelog",
                "authors",
                "notice",
                "makefile",
            ],
        ))
    {
        FileIconKind::Txt
    } else {
        FileIconKind::Generic
    };
    Some(kind)
}

fn matches_ignore_case(value: &str, options: &[&str]) -> bool {
    options
        .iter()
        .any(|option| value.eq_ignore_ascii_case(option))
}

fn geometry(kind: FileIconKind) -> Option<&'static [IconOp]> {
    Some(match kind {
        FileIconKind::Archive => data::ARCHIVE,
        FileIconKind::Code => data::CODE,
        FileIconKind::Config => data::CONFIG,
        FileIconKind::Doc => data::DOC,
        FileIconKind::Docx => data::DOCX,
        FileIconKind::Generic => data::GENERIC,
        FileIconKind::Pdf => data::PDF,
        FileIconKind::Ppt => data::PPT,
        FileIconKind::Pptx => data::PPTX,
        FileIconKind::Txt => data::TXT,
        FileIconKind::Xls => data::XLS,
        FileIconKind::Xlsx => data::XLSX,
        FileIconKind::Image => return None,
    })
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
    if let Some(ops) = geometry(kind) {
        let unit = size as f32 / 92.0;
        let left = x as f32 + (size as f32 - 80.0 * unit) / 2.0;
        for op in ops {
            match *op {
                IconOp::Rect {
                    x,
                    y: top,
                    w,
                    h,
                    r,
                    color,
                } => {
                    p.rounded(
                        (left + x * unit).round() as i32,
                        (y as f32 + top * unit).round() as i32,
                        (w * unit).round().max(1.0) as i32,
                        (h * unit).round().max(1.0) as i32,
                        (r * unit).round() as u32,
                        color,
                    );
                }
                IconOp::Circle { x, y: cy, r, color } => {
                    p.circle(
                        (left + (x - r) * unit).round() as i32,
                        (y as f32 + (cy - r) * unit).round() as i32,
                        (2.0 * r * unit).round().max(1.0) as i32,
                        color,
                    );
                }
                IconOp::Path {
                    edges,
                    fill,
                    width,
                    color,
                } => {
                    p.icon_path(left, y as f32, unit, edges, fill, width, color);
                }
            }
        }
    } else {
        // The supplied set has no image icon; retain its distinct thumbnail cue.
        let left = x + size / 8;
        let top = y + size / 8;
        let width = (size * 3 / 4).max(8);
        p.rounded(
            left,
            top,
            width,
            width,
            (size / 10).max(2) as u32,
            IMAGE_COLOR,
        );
        let sun = (size * 3 / 16).max(2);
        p.circle(
            left + width - sun - width / 10,
            top + width / 10,
            sun,
            PAPER,
        );
        p.rounded(
            left + width / 7,
            top + width / 2,
            width * 5 / 12,
            (width * 3 / 10).max(2),
            (size / 16).max(1) as u32,
            PAPER,
        );
        p.rounded(
            left + width / 2,
            top + width * 7 / 12,
            width * 5 / 12,
            (width / 4).max(2),
            (size / 16).max(1) as u32,
            PAPER,
        );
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
    fn classifies_v2_file_types() {
        for (name, expected) in [
            ("archive.zip", FileIconKind::Archive),
            ("source.rs", FileIconKind::Code),
            ("settings.toml", FileIconKind::Config),
            ("letter.doc", FileIconKind::Doc),
            ("letter.docx", FileIconKind::Docx),
            ("notes.pdf", FileIconKind::Pdf),
            ("deck.ppt", FileIconKind::Ppt),
            ("deck.pptx", FileIconKind::Pptx),
            ("README", FileIconKind::Txt),
            ("table.xls", FileIconKind::Xls),
            ("table.xlsx", FileIconKind::Xlsx),
            ("photo.PNG", FileIconKind::Image),
            ("other.bin", FileIconKind::Generic),
        ] {
            assert_eq!(kind_for_name(name), Some(expected), "{name}");
            if expected != FileIconKind::Image {
                assert!(!geometry(expected).unwrap().is_empty());
            }
        }
    }
}
