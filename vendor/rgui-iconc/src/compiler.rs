//! Compile the supported SVG subset into the existing static IconOp output.
use crate::svg;
use rgui_core::Color;
use rgui_draw::icon::IconOp;

use std::{env, error::Error, fmt::Write as _, fs, path::Path};

const MAX_SVG_BYTES: usize = 256 * 1024;
const MAX_SHAPES: usize = 4096;
const MAX_SEGMENTS: usize = 8192;

// Validate the existing compiler's subset before emitting *any* geometry.
// In particular, never silently drop unknown SVG elements or external refs.
fn validate_tag(tag: &str) -> Result<(), Box<dyn Error>> {
    let tag = tag.trim().trim_end_matches('/').trim();
    if matches!(tag, "/svg" | "/g") {
        return Ok(());
    }
    let name_end = tag.find(char::is_whitespace).unwrap_or(tag.len());
    let name = &tag[..name_end];
    let allowed: &[&str] = match name {
        "svg" => &["xmlns", "viewBox", "width", "height"],
        "g" => &["fill"],
        "path" => &[
            "d",
            "fill",
            "fill-opacity",
            "stroke",
            "stroke-width",
            "stroke-linecap",
            "stroke-linejoin",
            "opacity",
        ],
        "rect" => &[
            "x",
            "y",
            "width",
            "height",
            "rx",
            "fill",
            "fill-opacity",
            "opacity",
        ],
        "circle" => &[
            "cx",
            "cy",
            "r",
            "fill",
            "fill-opacity",
            "stroke",
            "stroke-width",
            "stroke-dasharray",
            "opacity",
        ],
        _ => return Err(format!("unsupported SVG element: {name}").into()),
    };
    let mut rest = tag[name_end..].trim();
    while !rest.is_empty() {
        let end = rest
            .find(|c: char| c.is_whitespace() || c == '=')
            .unwrap_or(rest.len());
        let key = &rest[..end];
        if !allowed.contains(&key) {
            return Err(format!("unsupported SVG attribute: {key}").into());
        }
        rest = rest[end..].trim_start();
        rest = rest
            .strip_prefix('=')
            .ok_or("SVG attribute without value")?
            .trim_start();
        rest = rest
            .strip_prefix('"')
            .ok_or("SVG attribute must use double quotes")?;
        let end = rest.find('"').ok_or("unterminated SVG attribute")?;
        let value = &rest[..end];
        if value.contains('<') || value.contains('&') {
            return Err("SVG entities and nested markup are not supported".into());
        }
        if matches!(
            key,
            "x" | "y"
                | "width"
                | "height"
                | "rx"
                | "cx"
                | "cy"
                | "r"
                | "opacity"
                | "fill-opacity"
                | "stroke-width"
        ) && !value.parse::<f32>().is_ok_and(f32::is_finite)
        {
            return Err(format!("invalid SVG numeric attribute: {key}").into());
        }
        if key == "viewBox" {
            let values: Vec<f32> = value
                .split(|c: char| c.is_whitespace() || c == ',')
                .filter(|part| !part.is_empty())
                .map(|part| part.parse::<f32>())
                .collect::<Result<_, _>>()?;
            if values.len() != 4
                || !values.iter().all(|v| v.is_finite())
                || values[2] <= 0.0
                || values[3] <= 0.0
            {
                return Err("invalid SVG viewBox".into());
            }
        }
        rest = rest[end + 1..].trim_start();
    }
    Ok(())
}

fn attr<'a>(tag: &'a str, key: &str) -> Option<&'a str> {
    let pattern = format!("{key}=\"");
    let from = tag.find(&pattern)? + pattern.len();
    let to = from + tag[from..].find('"')?;
    Some(&tag[from..to])
}

fn number(tag: &str, name: &str, default: f32) -> f32 {
    attr(tag, name)
        .and_then(|v| v.parse().ok())
        .unwrap_or(default)
}

fn color(tag: &str, group: Option<&str>, name: &str) -> Result<Option<Color>, Box<dyn Error>> {
    let Some(hex) = attr(tag, name).or(group) else {
        return Ok(None);
    };
    if hex == "none" {
        return Ok(None);
    }
    let hex = hex.strip_prefix('#').ok_or("unsupported color syntax")?;
    if hex.len() != 6 {
        return Err("only #rrggbb colors are supported".into());
    }
    let rgb = u32::from_str_radix(hex, 16)?;
    let opacity = number(tag, &format!("{name}-opacity"), 1.0) * number(tag, "opacity", 1.0);
    let alpha = (opacity.clamp(0.0, 1.0) * 255.0).round() as u8;
    Ok(Some(Color::rgba(
        (rgb >> 16) as u8,
        (rgb >> 8) as u8,
        rgb as u8,
        alpha,
    )))
}

fn color_source(color: Color) -> String {
    format!(
        "Color::rgba({}, {}, {}, {})",
        color.r, color.g, color.b, color.a
    )
}

/// Compile once and borrow each native geometry operation for either output.
/// On error the callback may have received earlier operations: discard them.
pub fn compile_with(
    source: &str,
    mut emit: impl FnMut(IconOp<'_>),
) -> Result<usize, Box<dyn Error>> {
    if source.len() > MAX_SVG_BYTES
        || !(source.trim_start().starts_with("<svg ") || source.trim_start().starts_with("<svg>"))
    {
        return Err("SVG is too large or lacks an svg root".into());
    }
    let mut count = 0;
    let mut group_fill: Option<&str> = None;
    for chunk in source.split('<').skip(1) {
        let tag = chunk.split_once('>').ok_or("unclosed tag")?.0;
        validate_tag(tag)?;
        if tag.starts_with("/g") {
            group_fill = None;
        } else if tag.starts_with("g ") {
            group_fill = attr(tag, "fill");
        } else if tag.starts_with("path ") {
            let mut edges = Vec::new();
            if !svg::parse_path_checked(attr(tag, "d").ok_or("path without d")?, &mut edges) {
                return Err("malformed or unsupported SVG path".into());
            }
            if edges.is_empty()
                || edges.len() > MAX_SEGMENTS
                || edges.iter().any(|(ax, ay, bx, by)| {
                    !ax.is_finite() || !ay.is_finite() || !bx.is_finite() || !by.is_finite()
                })
            {
                return Err("empty or unsupported SVG path".into());
            }
            if let Some(fill) = color(tag, group_fill, "fill")? {
                emit(IconOp::Path {
                    edges: &edges,
                    fill: true,
                    width: 0.0,
                    color: fill,
                });
                count += 1;
            }
            if let Some(stroke) = color(tag, None, "stroke")? {
                emit(IconOp::Path {
                    edges: &edges,
                    fill: false,
                    width: number(tag, "stroke-width", 1.0),
                    color: stroke,
                });
                count += 1;
            }
        } else if tag.starts_with("rect ") {
            if let Some(fill) = color(tag, group_fill, "fill")? {
                emit(IconOp::Rect {
                    x: number(tag, "x", 0.0),
                    y: number(tag, "y", 0.0),
                    w: number(tag, "width", 0.0),
                    h: number(tag, "height", 0.0),
                    r: number(tag, "rx", 0.0),
                    color: fill,
                });
                count += 1;
            }
        } else if tag.starts_with("circle ") {
            let cx = number(tag, "cx", 0.0);
            let cy = number(tag, "cy", 0.0);
            let radius = number(tag, "r", 0.0);
            if let Some(fill) = color(tag, group_fill, "fill")? {
                emit(IconOp::Circle {
                    x: cx,
                    y: cy,
                    r: radius,
                    color: fill,
                });
                count += 1;
            }
            if let Some(stroke) = color(tag, None, "stroke")? {
                let mut edges = Vec::new();
                for i in 0..48 {
                    let a = i as f32 * std::f32::consts::TAU / 48.0;
                    let b = (i + 1) as f32 * std::f32::consts::TAU / 48.0;
                    edges.push((
                        cx + radius * a.cos(),
                        cy + radius * a.sin(),
                        cx + radius * b.cos(),
                        cy + radius * b.sin(),
                    ));
                }
                // Dashed circular strokes are approximated with alternating
                // arc segments; no runtime SVG parsing or allocations.
                if attr(tag, "stroke-dasharray").is_some() {
                    edges.retain(|&(ax, ay, _, _)| {
                        let angle = (ay - cy).atan2(ax - cx).rem_euclid(std::f32::consts::TAU);
                        ((angle * radius) % 14.0) < 10.0
                    });
                }
                emit(IconOp::Path {
                    edges: &edges,
                    fill: false,
                    width: number(tag, "stroke-width", 1.0),
                    color: stroke,
                });
                count += 1;
            }
        }
        if count > MAX_SHAPES {
            return Err("too many SVG shapes".into());
        }
    }
    if count == 0 {
        return Err("SVG contains no supported geometry".into());
    }
    Ok(count)
}

/// Read the validated root viewport. Falls back to positive width/height.
pub fn svg_view_box(source: &str) -> Result<Option<[f32; 4]>, Box<dyn Error>> {
    if source.len() > MAX_SVG_BYTES
        || !(source.trim_start().starts_with("<svg ") || source.trim_start().starts_with("<svg>"))
    {
        return Err("SVG is too large or lacks an svg root".into());
    }
    let tag = source
        .trim_start()
        .split('<')
        .nth(1)
        .ok_or("missing svg root")?
        .split_once('>')
        .ok_or("unclosed svg root")?
        .0;
    validate_tag(tag)?;
    if let Some(view) = attr(tag, "viewBox") {
        let values: Vec<f32> = view
            .split(|c: char| c.is_whitespace() || c == ',')
            .filter(|part| !part.is_empty())
            .map(|part| part.parse::<f32>())
            .collect::<Result<_, _>>()?;
        return Ok(Some([values[0], values[1], values[2], values[3]]));
    }
    if let (Some(width), Some(height)) = (attr(tag, "width"), attr(tag, "height")) {
        let width: f32 = width.parse()?;
        let height: f32 = height.parse()?;
        if width > 0.0 && height > 0.0 {
            return Ok(Some([0.0, 0.0, width, height]));
        }
    }
    Ok(None)
}

/// Preserve the existing Rust source output byte-for-byte.
pub fn compile_file(source: &str) -> Result<(String, usize), Box<dyn Error>> {
    let mut ops = String::new();
    let count = compile_with(source, |op| match op {
        IconOp::Path {
            edges,
            fill,
            width,
            color,
        } => {
            let mut points = String::new();
            for &(ax, ay, bx, by) in edges {
                write!(points, "({ax:.4}, {ay:.4}, {bx:.4}, {by:.4}),").unwrap();
            }
            write!(ops, "IconOp::Path {{ edges: &[{points}], fill: {fill}, width: {width:.4}, color: {} }},\n", color_source(color)).unwrap();
        }
        IconOp::Rect {
            x,
            y,
            w,
            h,
            r,
            color,
        } => {
            writeln!(ops, "IconOp::Rect {{ x: {x:.4}, y: {y:.4}, w: {w:.4}, h: {h:.4}, r: {r:.4}, color: {} }},", color_source(color)).unwrap();
        }
        IconOp::Circle { x, y, r, color } => {
            writeln!(
                ops,
                "IconOp::Circle {{ x: {x:.4}, y: {y:.4}, r: {r:.4}, color: {} }},",
                color_source(color)
            )
            .unwrap();
        }
    })?;
    Ok((ops, count))
}

pub fn compile_directory() -> Result<(), Box<dyn Error>> {
    let mut args = env::args().skip(1);
    let directory = args.next().unwrap_or_else(|| "assets/icons/files".into());
    let output = args
        .next()
        .unwrap_or_else(|| "src/file_icon_data.rs".into());
    let expected: Option<usize> = args.next().and_then(|value| value.parse().ok());
    let mut files: Vec<_> = fs::read_dir(&directory)?
        .map(|entry| entry.map(|item| item.path()))
        .collect::<Result<_, _>>()?;
    if files.len() > MAX_SHAPES {
        return Err("too many SVG files in input directory".into());
    }
    files.sort();
    let mut generated = String::from(
        "// Generated by tools/compile_svg.rs; edit the SVG sources instead.\n\
         use crate::icon_geometry::IconOp;\n\
         use rgui_core::Color;\n",
    );
    let mut count = 0;
    for path in files {
        if path.extension().is_none_or(|ext| ext != "svg") {
            continue;
        }
        let stem = path.file_stem().unwrap().to_string_lossy();
        let name = stem.replace("file-", "").to_ascii_uppercase();
        if !name.bytes().all(|b| b.is_ascii_uppercase() || b == b'_') {
            return Err(format!("unsupported icon name: {stem}").into());
        }
        if fs::metadata(&path)?.len() > MAX_SVG_BYTES as u64 {
            return Err(format!("SVG file exceeds size limit: {}", path.display()).into());
        }
        let (ops, shapes) = compile_file(&fs::read_to_string(&path)?)?;
        writeln!(
            generated,
            "pub(super) static {name}: &[IconOp] = &[\n{ops}];"
        )?;
        println!("{stem}: {shapes} shapes");
        count += 1;
    }
    if let Some(expected) = expected {
        if count != expected {
            return Err(format!("expected {expected} icons in {directory}, got {count}").into());
        }
    }
    fs::write(Path::new(&output), generated)?;
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn compiles_grouped_shapes_curves_and_strokes() {
        let (generated, count) = compile_file(
            r##"<svg><g fill="#102030"><path d="M0 0Q2 4 4 0Z"/>
            <rect x="1" y="2" width="3" height="4"/></g>
            <path d="M0 0 L4 4" stroke="#ffffff" stroke-width="2" fill="none"/></svg>"##,
        )
        .unwrap();
        assert_eq!(count, 3);
        assert!(generated.contains("IconOp::Rect"));
        assert!(generated.contains("IconOp::Path"));
        assert!(generated.contains("Color::rgba(16, 32, 48, 255)"));
    }

    #[test]
    fn static_output_uses_the_same_native_operations() {
        let source = r##"<svg><rect x="1" y="2" width="3" height="4" fill="#102030"/>
            <path d="M0 0L4 4" fill="none" stroke="#ffffff" stroke-width="2"/></svg>"##;
        let mut kinds = Vec::new();
        let count = compile_with(source, |op| match op {
            IconOp::Rect { x, color, .. } => {
                assert_eq!(x, 1.0);
                assert_eq!(color, Color::rgb(16, 32, 48));
                kinds.push("rect");
            }
            IconOp::Path {
                edges, fill, width, ..
            } => {
                assert_eq!(edges, &[(0.0, 0.0, 4.0, 4.0)]);
                assert!(!fill);
                assert_eq!(width, 2.0);
                kinds.push("path");
            }
            _ => panic!("unexpected shape"),
        })
        .unwrap();
        let (static_source, static_count) = compile_file(source).unwrap();
        assert_eq!(count, static_count);
        assert_eq!(kinds, ["rect", "path"]);
        assert!(static_source.contains("IconOp::Rect"));
        assert!(static_source.contains("IconOp::Path"));
    }

    #[test]
    fn refuses_unsupported_or_external_svg_instead_of_dropping_it() {
        for source in [
            r#"<svg><script>alert(1)</script><rect width="2" height="2"/></svg>"#,
            r#"<svg><image href="https://example.org/a.png"/></svg>"#,
            r#"<svg><rect transform="translate(3)" width="2" height="2"/></svg>"#,
            r#"<svg><rect width="2" height="2" style="fill:red"/></svg>"#,
            r#"<svg><rect width="2" height="2" fill="&entity;"/></svg>"#,
            r##"<svg><path d="M0 0L1 1 T2 2" fill="#ffffff"/></svg>"##,
            r##"<svg><path d="M0 0L1" fill="#ffffff"/></svg>"##,
        ] {
            assert!(compile_file(source).is_err(), "{source}");
        }
    }
}
