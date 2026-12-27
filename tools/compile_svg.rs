//! Compile the bundled SVG file icons to scale-independent geometry.
//!
//! rustc --edition 2021 -O tools/compile_svg.rs -o /tmp/opencode/compile_svg
//! /tmp/opencode/compile_svg assets/icons/files src/file_icon_data.rs
//! No system SVG libraries or runtime SVG parser are needed.
#[path = "../src/svg.rs"]
#[allow(dead_code)]
mod svg;

use std::{env, error::Error, fmt::Write as _, fs, path::Path};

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

fn color(tag: &str, group: Option<&str>, name: &str) -> Result<Option<String>, Box<dyn Error>> {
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
    Ok(Some(format!(
        "Color::rgba({}, {}, {}, {})",
        (rgb >> 16) as u8,
        (rgb >> 8) as u8,
        rgb as u8,
        alpha
    )))
}

fn path_op(edges: &[(f32, f32, f32, f32)], fill: bool, width: f32, color: &str) -> String {
    let mut points = String::new();
    for &(ax, ay, bx, by) in edges {
        write!(points, "({ax:.4}, {ay:.4}, {bx:.4}, {by:.4}),").unwrap();
    }
    format!(
        "IconOp::Path {{ edges: &[{points}], fill: {fill}, width: {width:.4}, color: {color} }},\n"
    )
}

fn compile_file(source: &str) -> Result<(String, usize), Box<dyn Error>> {
    let mut ops = String::new();
    let mut count = 0;
    let mut group_fill: Option<&str> = None;
    for chunk in source.split('<').skip(1) {
        let tag = chunk.split_once('>').ok_or("unclosed tag")?.0;
        if tag.starts_with("/g") {
            group_fill = None;
        } else if tag.starts_with("g ") {
            group_fill = attr(tag, "fill");
        } else if tag.starts_with("path ") {
            let mut edges = Vec::new();
            svg::parse_path(attr(tag, "d").ok_or("path without d")?, &mut edges);
            if edges.is_empty() {
                return Err("empty or unsupported SVG path".into());
            }
            if let Some(fill) = color(tag, group_fill, "fill")? {
                ops.push_str(&path_op(&edges, true, 0.0, &fill));
                count += 1;
            }
            if let Some(stroke) = color(tag, None, "stroke")? {
                ops.push_str(&path_op(
                    &edges,
                    false,
                    number(tag, "stroke-width", 1.0),
                    &stroke,
                ));
                count += 1;
            }
        } else if tag.starts_with("rect ") {
            if let Some(fill) = color(tag, group_fill, "fill")? {
                writeln!(
                    ops,
                    "IconOp::Rect {{ x: {:.4}, y: {:.4}, w: {:.4}, h: {:.4}, r: {:.4}, color: {fill} }},",
                    number(tag, "x", 0.0), number(tag, "y", 0.0),
                    number(tag, "width", 0.0), number(tag, "height", 0.0),
                    number(tag, "rx", 0.0),
                )?;
                count += 1;
            }
        } else if tag.starts_with("circle ") {
            let cx = number(tag, "cx", 0.0);
            let cy = number(tag, "cy", 0.0);
            let radius = number(tag, "r", 0.0);
            if let Some(fill) = color(tag, group_fill, "fill")? {
                writeln!(
                    ops,
                    "IconOp::Circle {{ x: {cx:.4}, y: {cy:.4}, r: {radius:.4}, color: {fill} }},"
                )?;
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
                ops.push_str(&path_op(
                    &edges,
                    false,
                    number(tag, "stroke-width", 1.0),
                    &stroke,
                ));
                count += 1;
            }
        }
    }
    if count == 0 {
        return Err("SVG contains no supported geometry".into());
    }
    Ok((ops, count))
}

fn main() -> Result<(), Box<dyn Error>> {
    let mut args = env::args().skip(1);
    let directory = args.next().unwrap_or_else(|| "assets/icons/files".into());
    let output = args
        .next()
        .unwrap_or_else(|| "src/file_icon_data.rs".into());
    let expected: Option<usize> = args.next().and_then(|value| value.parse().ok());
    let mut files: Vec<_> = fs::read_dir(&directory)?
        .map(|entry| entry.map(|item| item.path()))
        .collect::<Result<_, _>>()?;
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
}
