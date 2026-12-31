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
        "svg" => &[
            "xmlns", "viewBox", "width", "height", "version", "fill", "class", "style",
        ],
        "g" => &["fill", "class", "style"],
        "path" => &[
            "d",
            "fill",
            "fill-opacity",
            "fill-rule",
            "stroke",
            "stroke-width",
            "stroke-linecap",
            "stroke-linejoin",
            "opacity",
            "class",
            "transform",
            "stroke-opacity",
            "style",
        ],
        "rect" => &[
            "x",
            "y",
            "width",
            "height",
            "rx",
            "ry",
            "fill",
            "fill-opacity",
            "fill-rule",
            "opacity",
            "class",
            "transform",
            "style",
        ],
        "circle" => &[
            "cx",
            "cy",
            "r",
            "fill",
            "fill-opacity",
            "fill-rule",
            "stroke",
            "stroke-width",
            "stroke-dasharray",
            "opacity",
            "class",
            "transform",
            "stroke-opacity",
            "style",
        ],
        "line" => &["x1", "y1", "x2", "y2", "stroke", "stroke-opacity", "stroke-width", "stroke-linecap", "stroke-linejoin", "opacity", "transform", "style"],
        "polyline" | "polygon" => &["points", "fill", "fill-opacity", "stroke", "stroke-opacity", "stroke-width", "stroke-linecap", "stroke-linejoin", "opacity", "transform", "style"],
        "ellipse" => &["cx", "cy", "rx", "ry", "fill", "fill-opacity", "stroke", "stroke-opacity", "stroke-width", "opacity", "transform", "style"],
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
                | "ry"
                | "cx"
                | "cy"
                | "r"
                | "opacity"
                | "fill-opacity"
                 | "stroke-width"
                 | "x1" | "y1" | "x2" | "y2"
        ) && !value.parse::<f32>().is_ok_and(f32::is_finite)
        {
            return Err(format!("invalid SVG numeric attribute: {key}").into());
        }
        if key == "fill-rule" && !matches!(value, "evenodd" | "nonzero") {
            return Err("unsupported SVG fill-rule".into());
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
        if key == "style" {
            for declaration in value.split(';').filter(|part| !part.trim().is_empty()) {
                let (property, value) = declaration.split_once(':').ok_or("malformed SVG style")?;
                if !matches!(property.trim(), "fill" | "stroke" | "stroke-width" | "opacity" | "fill-opacity" | "stroke-opacity")
                    || value.contains('(') && !value.trim().starts_with("rgb(")
                {
                    return Err("unsupported SVG style".into());
                }
                if matches!(property.trim(), "stroke-width" | "opacity" | "fill-opacity" | "stroke-opacity")
                    && !value.trim().parse::<f32>().is_ok_and(f32::is_finite) {
                    return Err("invalid SVG style number".into());
                }
            }
        }
        rest = rest[end + 1..].trim_start();
    }
    Ok(())
}

fn attr<'a>(tag: &'a str, key: &str) -> Option<&'a str> {
    let mut from = 0;
    while let Some(offset) = tag[from..].find(key) {
        let start = from + offset;
        let boundary = start == 0
            || tag[..start]
                .chars()
                .next_back()
                .is_some_and(char::is_whitespace);
        from = start + key.len();
        if !boundary {
            continue;
        }
        let rest = tag[from..].trim_start();
        let Some(rest) = rest.strip_prefix('=') else {
            continue;
        };
        let rest = rest.trim_start();
        let Some(rest) = rest.strip_prefix('"') else {
            continue;
        };
        let end = rest.find('"')?;
        return Some(&rest[..end]);
    }
    None
}

fn number(tag: &str, name: &str, default: f32) -> f32 {
    property(tag, name)
        .and_then(|v| v.parse().ok())
        .unwrap_or(default)
}

fn property<'a>(tag: &'a str, name: &str) -> Option<&'a str> {
    attr(tag, "style")
        .and_then(|style| style.split(';').filter_map(|part| part.split_once(':'))
            .find(|(key, _)| key.trim() == name).map(|(_, value)| value.trim()))
        .or_else(|| attr(tag, name))
}

fn color(
    tag: &str,
    group: Option<&str>,
    name: &str,
    current_color: Color,
) -> Result<Option<Color>, Box<dyn Error>> {
    let Some(hex) = property(tag, name).or(group) else {
        return Ok(None);
    };
    if hex == "none" {
        return Ok(None);
    }
    let opacity = number(tag, &format!("{name}-opacity"), 1.0) * number(tag, "opacity", 1.0);
    let alpha = (opacity.clamp(0.0, 1.0) * 255.0).round() as u8;
    if hex.eq_ignore_ascii_case("currentColor") {
        return Ok(Some(Color::rgba(
            current_color.r,
            current_color.g,
            current_color.b,
            alpha,
        )));
    }
    let (r, g, b) = if let Some(hex) = hex.strip_prefix('#') {
        match hex.len() {
            3 if hex.bytes().all(|b| b.is_ascii_hexdigit()) => {
                let value = u16::from_str_radix(hex, 16)?;
                (((value >> 8) as u8 & 15) * 17, ((value >> 4) as u8 & 15) * 17, (value as u8 & 15) * 17)
            }
            6 if hex.bytes().all(|b| b.is_ascii_hexdigit()) => {
                let value = u32::from_str_radix(hex, 16)?;
                ((value >> 16) as u8, (value >> 8) as u8, value as u8)
            }
            _ => return Err("invalid SVG hex color".into()),
        }
    } else if let Some(rgb) = hex.strip_prefix("rgb(").and_then(|s| s.strip_suffix(')')) {
        let components = rgb.split(',').map(|s| s.trim().parse::<u8>()).collect::<Result<Vec<_>, _>>()?;
        if components.len() != 3 { return Err("invalid rgb() color".into()); }
        (components[0], components[1], components[2])
    } else {
        match hex.to_ascii_lowercase().as_str() {
            "black" => (0, 0, 0), "white" => (255, 255, 255),
            "red" => (255, 0, 0), "green" => (0, 128, 0), "blue" => (0, 0, 255),
            "yellow" => (255, 255, 0), "cyan" | "aqua" => (0, 255, 255),
            "magenta" | "fuchsia" => (255, 0, 255), "gray" | "grey" => (128, 128, 128),
            "silver" => (192, 192, 192), "maroon" => (128, 0, 0),
            "olive" => (128, 128, 0), "purple" => (128, 0, 128),
            "teal" => (0, 128, 128), "navy" => (0, 0, 128),
            "lime" => (0, 255, 0), _ => return Err("unsupported SVG color".into()),
        }
    };
    Ok(Some(Color::rgba(
        r, g, b,
        alpha,
    )))
}

#[derive(Clone, Copy)]
struct Affine {
    a: f32,
    b: f32,
    c: f32,
    d: f32,
    e: f32,
    f: f32,
}

impl Affine {
    fn identity() -> Self {
        Self {
            a: 1.0,
            b: 0.0,
            c: 0.0,
            d: 1.0,
            e: 0.0,
            f: 0.0,
        }
    }
    fn multiply(self, other: Self) -> Self {
        Self {
            a: self.a * other.a + self.c * other.b,
            b: self.b * other.a + self.d * other.b,
            c: self.a * other.c + self.c * other.d,
            d: self.b * other.c + self.d * other.d,
            e: self.a * other.e + self.c * other.f + self.e,
            f: self.b * other.e + self.d * other.f + self.f,
        }
    }
    fn point(self, x: f32, y: f32) -> (f32, f32) {
        (
            self.a * x + self.c * y + self.e,
            self.b * x + self.d * y + self.f,
        )
    }
    fn apply_edges(self, edges: &mut [(f32, f32, f32, f32)]) {
        for edge in edges {
            let (ax, ay) = self.point(edge.0, edge.1);
            let (bx, by) = self.point(edge.2, edge.3);
            *edge = (ax, ay, bx, by);
        }
    }
    fn axis_aligned(self) -> bool {
        const EPS: f32 = 1e-5;
        (self.b.abs() < EPS && self.c.abs() < EPS) || (self.a.abs() < EPS && self.d.abs() < EPS)
    }
}

fn parse_transform(tag: &str) -> Result<Option<Affine>, Box<dyn Error>> {
    let Some(text) = attr(tag, "transform") else {
        return Ok(None);
    };
    let mut transform = Affine::identity();
    let mut rest = text.trim();
    while !rest.is_empty() {
        let open = rest.find('(').ok_or("malformed SVG transform")?;
        let name = rest[..open].trim();
        let close = rest[open + 1..]
            .find(')')
            .ok_or("unterminated SVG transform")?;
        let values: Vec<f32> = rest[open + 1..open + 1 + close]
            .split(|c: char| c.is_whitespace() || c == ',')
            .filter(|part| !part.is_empty())
            .map(|part| part.parse::<f32>())
            .collect::<Result<_, _>>()?;
        if !values.iter().all(|value| value.is_finite()) {
            return Err("non-finite SVG transform".into());
        }
        let next = match (name, values.as_slice()) {
            ("matrix", &[a, b, c, d, e, f]) => Affine { a, b, c, d, e, f },
            ("translate", &[tx]) => Affine {
                a: 1.0,
                b: 0.0,
                c: 0.0,
                d: 1.0,
                e: tx,
                f: 0.0,
            },
            ("translate", &[tx, ty]) => Affine {
                a: 1.0,
                b: 0.0,
                c: 0.0,
                d: 1.0,
                e: tx,
                f: ty,
            },
            ("scale", &[sx]) => Affine {
                a: sx,
                b: 0.0,
                c: 0.0,
                d: sx,
                e: 0.0,
                f: 0.0,
            },
            ("scale", &[sx, sy]) => Affine {
                a: sx,
                b: 0.0,
                c: 0.0,
                d: sy,
                e: 0.0,
                f: 0.0,
            },
            ("rotate", &[degrees]) => {
                let (sin, cos) = degrees.to_radians().sin_cos();
                Affine {
                    a: cos,
                    b: sin,
                    c: -sin,
                    d: cos,
                    e: 0.0,
                    f: 0.0,
                }
            }
            ("rotate", &[degrees, cx, cy]) => {
                let (sin, cos) = degrees.to_radians().sin_cos();
                let rotation = Affine {
                    a: cos,
                    b: sin,
                    c: -sin,
                    d: cos,
                    e: 0.0,
                    f: 0.0,
                };
                let to_origin = Affine {
                    a: 1.0,
                    b: 0.0,
                    c: 0.0,
                    d: 1.0,
                    e: -cx,
                    f: -cy,
                };
                let back = Affine {
                    a: 1.0,
                    b: 0.0,
                    c: 0.0,
                    d: 1.0,
                    e: cx,
                    f: cy,
                };
                back.multiply(rotation).multiply(to_origin)
            }
            _ => return Err("unsupported SVG transform".into()),
        };
        transform = transform.multiply(next);
        rest = rest[open + 1 + close + 1..]
            .trim_start_matches(|c: char| c == ',' || c.is_whitespace());
    }
    Ok(Some(transform))
}

fn color_source(color: Color) -> String {
    format!(
        "Color::rgba({}, {}, {}, {})",
        color.r, color.g, color.b, color.a
    )
}

/// Compile once and borrow each native geometry operation for either output.
/// On error the callback may have received earlier operations: discard them.
pub fn compile_with(source: &str, emit: impl FnMut(IconOp<'_>)) -> Result<usize, Box<dyn Error>> {
    compile_with_color(source, Color::rgb(0, 0, 0), emit)
}

/// Compile with an explicit color for SVG `currentColor` fills/strokes.
pub fn compile_with_color(
    source: &str,
    current_color: Color,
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
        if tag.starts_with("svg ") {
            group_fill = property(tag, "fill");
        } else if tag.starts_with("/g") {
            group_fill = None;
        } else if tag.starts_with("g ") {
            group_fill = property(tag, "fill");
        } else if tag.starts_with("line ") || tag.starts_with("polyline ") || tag.starts_with("polygon ") {
            let mut edges = Vec::new();
            let is_line = tag.starts_with("line ");
            if is_line {
                edges.push((number(tag, "x1", 0.0), number(tag, "y1", 0.0), number(tag, "x2", 0.0), number(tag, "y2", 0.0)));
            } else {
                let points = attr(tag, "points").ok_or("polyline without points")?;
                let values = points.split(|c: char| c.is_ascii_whitespace() || c == ',')
                    .filter(|value| !value.is_empty())
                    .map(str::parse::<f32>).collect::<Result<Vec<_>, _>>()?;
                if values.len() < 4 || values.len() % 2 != 0 || values.len() > MAX_SEGMENTS * 2
                    || !values.iter().all(|value| value.is_finite()) {
                    return Err("invalid SVG points".into());
                }
                for pair in values.chunks_exact(2).collect::<Vec<_>>().windows(2) {
                    edges.push((pair[0][0], pair[0][1], pair[1][0], pair[1][1]));
                }
                if tag.starts_with("polygon ") {
                    edges.push((values[values.len()-2], values[values.len()-1], values[0], values[1]));
                }
            }
            if let Some(transform) = parse_transform(tag)? { transform.apply_edges(&mut edges); }
            if !is_line && tag.starts_with("polygon ") {
                if let Some(fill) = color(tag, group_fill, "fill", current_color)? {
                    emit(IconOp::Path { edges: &edges, fill: true, width: 0.0, color: fill });
                    count += 1;
                }
            }
            if let Some(stroke) = color(tag, None, "stroke", current_color)? {
                emit(IconOp::Path { edges: &edges, fill: false, width: number(tag, "stroke-width", 1.0), color: stroke });
                count += 1;
            }
        } else if tag.starts_with("ellipse ") {
            let (cx, cy, rx, ry) = (number(tag, "cx", 0.0), number(tag, "cy", 0.0), number(tag, "rx", 0.0), number(tag, "ry", 0.0));
            if rx <= 0.0 || ry <= 0.0 { return Err("invalid ellipse radius".into()); }
            let mut edges = Vec::with_capacity(48);
            for index in 0..48 {
                let a = index as f32 * std::f32::consts::TAU / 48.0;
                let b = (index + 1) as f32 * std::f32::consts::TAU / 48.0;
                edges.push((cx + rx * a.cos(), cy + ry * a.sin(), cx + rx * b.cos(), cy + ry * b.sin()));
            }
            if let Some(transform) = parse_transform(tag)? { transform.apply_edges(&mut edges); }
            if let Some(fill) = color(tag, group_fill, "fill", current_color)? {
                emit(IconOp::Path { edges: &edges, fill: true, width: 0.0, color: fill });
                count += 1;
            }
            if let Some(stroke) = color(tag, None, "stroke", current_color)? {
                emit(IconOp::Path { edges: &edges, fill: false, width: number(tag, "stroke-width", 1.0), color: stroke });
                count += 1;
            }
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
            let transform = parse_transform(tag)?;
            if let Some(transform) = transform {
                transform.apply_edges(&mut edges);
            }
            if let Some(fill) = color(tag, group_fill, "fill", current_color)? {
                emit(IconOp::Path {
                    edges: &edges,
                    fill: true,
                    width: 0.0,
                    color: fill,
                });
                count += 1;
            }
            if let Some(stroke) = color(tag, None, "stroke", current_color)? {
                emit(IconOp::Path {
                    edges: &edges,
                    fill: false,
                    width: number(tag, "stroke-width", 1.0),
                    color: stroke,
                });
                count += 1;
            }
        } else if tag.starts_with("rect ") {
            let transform = parse_transform(tag)?;
            if let Some(fill) = color(tag, group_fill, "fill", current_color)? {
                let x = number(tag, "x", 0.0);
                let y = number(tag, "y", 0.0);
                let w = number(tag, "width", 0.0);
                let h = number(tag, "height", 0.0);
                let r = number(tag, "rx", 0.0);
                match transform {
                    None => emit(IconOp::Rect {
                        x,
                        y,
                        w,
                        h,
                        r,
                        color: fill,
                    }),
                    Some(transform) if transform.axis_aligned() => {
                        let corners = [
                            transform.point(x, y),
                            transform.point(x + w, y),
                            transform.point(x + w, y + h),
                            transform.point(x, y + h),
                        ];
                        let min_x = corners.iter().map(|v| v.0).fold(f32::INFINITY, f32::min);
                        let max_x = corners
                            .iter()
                            .map(|v| v.0)
                            .fold(f32::NEG_INFINITY, f32::max);
                        let min_y = corners.iter().map(|v| v.1).fold(f32::INFINITY, f32::min);
                        let max_y = corners
                            .iter()
                            .map(|v| v.1)
                            .fold(f32::NEG_INFINITY, f32::max);
                        emit(IconOp::Rect {
                            x: min_x,
                            y: min_y,
                            w: max_x - min_x,
                            h: max_y - min_y,
                            r,
                            color: fill,
                        });
                    }
                    Some(transform) => {
                        let corners = [
                            transform.point(x, y),
                            transform.point(x + w, y),
                            transform.point(x + w, y + h),
                            transform.point(x, y + h),
                        ];
                        let edges = [
                            (corners[0].0, corners[0].1, corners[1].0, corners[1].1),
                            (corners[1].0, corners[1].1, corners[2].0, corners[2].1),
                            (corners[2].0, corners[2].1, corners[3].0, corners[3].1),
                            (corners[3].0, corners[3].1, corners[0].0, corners[0].1),
                        ];
                        emit(IconOp::Path {
                            edges: &edges,
                            fill: true,
                            width: 0.0,
                            color: fill,
                        });
                    }
                }
                count += 1;
            }
        } else if tag.starts_with("circle ") {
            let cx = number(tag, "cx", 0.0);
            let cy = number(tag, "cy", 0.0);
            let radius = number(tag, "r", 0.0);
            let transform = parse_transform(tag)?;
            if let Some(fill) = color(tag, group_fill, "fill", current_color)? {
                if let Some(transform) = transform {
                    let mut edges = Vec::new();
                    for i in 0..32 {
                        let a = i as f32 * std::f32::consts::TAU / 32.0;
                        let b = (i + 1) as f32 * std::f32::consts::TAU / 32.0;
                        let (ax, ay) =
                            transform.point(cx + radius * a.cos(), cy + radius * a.sin());
                        let (bx, by) =
                            transform.point(cx + radius * b.cos(), cy + radius * b.sin());
                        edges.push((ax, ay, bx, by));
                    }
                    emit(IconOp::Path {
                        edges: &edges,
                        fill: true,
                        width: 0.0,
                        color: fill,
                    });
                } else {
                    emit(IconOp::Circle {
                        x: cx,
                        y: cy,
                        r: radius,
                        color: fill,
                    });
                }
                count += 1;
            }
            if let Some(stroke) = color(tag, None, "stroke", current_color)? {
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
                if let Some(transform) = transform {
                    transform.apply_edges(&mut edges);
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
    fn compiles_current_color_class_fill_rule_and_rect_transform() {
        let source = r##"<svg xmlns="http://www.w3.org/2000/svg" width="16" height="16" fill="currentColor" class="bi bi-align-top" viewBox="0 0 16 16"><rect width="4" height="12" rx="1" transform="matrix(1 0 0 -1 6 15)"/><path fill-rule="evenodd" d="M0 0Q2 4 4 0T8 0Z"/></svg>"##;
        let mut count = 0;
        compile_with_color(source, Color::rgb(0x2e, 0x34, 0x36), |op| {
            count += 1;
            match op {
                IconOp::Rect {
                    x, y, w, h, color, ..
                } => {
                    assert_eq!((x, y, w, h), (6.0, 3.0, 4.0, 12.0));
                    assert_eq!(color, Color::rgb(0x2e, 0x34, 0x36));
                }
                IconOp::Path { color, .. } => {
                    assert_eq!(color, Color::rgb(0x2e, 0x34, 0x36));
                }
                _ => panic!("unexpected op"),
            }
        })
        .unwrap();
        assert_eq!(count, 2);
    }

    #[test]
    fn refuses_unsupported_or_external_svg_instead_of_dropping_it() {
        for source in [
            r#"<svg><script>alert(1)</script><rect width="2" height="2"/></svg>"#,
            r#"<svg><image href="https://example.org/a.png"/></svg>"#,
            r#"<svg><rect transform="translate(3)" width="2" height="2"/></svg>"#,
            r#"<svg><rect width="2" height="2" style="fill:url(http://bad)"/></svg>"#,
            r#"<svg><rect width="2" height="2" fill="&entity;"/></svg>"#,
            r##"<svg><path d="M0 0L1" fill="#ffffff"/></svg>"##,
        ] {
            assert!(compile_file(source).is_err(), "{source}");
        }
    }

    #[test]
    fn compiles_basic_svg_shapes_styles_and_colors() {
        let (_, count) = compile_file(
            r##"<svg viewBox="0 0 24 24">
            <line x1="1" y1="2" x2="3" y2="4" style="stroke:rgb(1, 2, 3);stroke-width:2"/>
            <polyline points="1,2 3,4 5,6" stroke="#abc"/>
            <polygon points="1,2 3,4 5,6" fill="red"/>
            <ellipse cx="5" cy="6" rx="2" ry="3" fill="navy"/>
            </svg>"##,
        ).unwrap();
        assert_eq!(count, 4);
    }
}
