//! Deterministic conversion of the compiler's bounded SVG subset into simple SVG.
use rgui_core::Color;
use rgui_draw::icon::IconOp;
use std::{error::Error, fmt::Write};

#[derive(Clone, Copy, Debug)]
pub struct GeometrizeOptions {
    pub threshold: f32,
    pub quantize: f32,
    pub max_nodes: usize,
    pub flat_colors: bool,
    pub tint: Option<Color>,
}

impl Default for GeometrizeOptions {
    fn default() -> Self {
        Self {
            threshold: 0.4,
            quantize: 0.5,
            max_nodes: 64,
            flat_colors: false,
            tint: None,
        }
    }
}

fn coord(value: f32, grid: f32) -> f32 {
    let value = (value / grid).round() * grid;
    if value == 0.0 {
        0.0
    } else {
        value
    }
}

fn style(output: &mut String, color: Color, fill: bool, width: f32) {
    if fill {
        write!(
            output,
            " fill=\"#{:02x}{:02x}{:02x}\"",
            color.r, color.g, color.b
        )
        .unwrap();
    } else {
        write!(
            output,
            " fill=\"none\" stroke=\"#{:02x}{:02x}{:02x}\" stroke-width=\"{width}\"",
            color.r, color.g, color.b
        )
        .unwrap();
    }
    if color.a != 255 {
        write!(
            output,
            " {}-opacity=\"{:.3}\"",
            if fill { "fill" } else { "stroke" },
            color.a as f32 / 255.0
        )
        .unwrap();
    }
}

fn rdp(points: &[(f32, f32)], threshold: f32, keep: &mut [bool]) {
    if points.len() < 3 {
        return;
    }
    let (ax, ay) = points[0];
    let (bx, by) = points[points.len() - 1];
    let length = ((bx - ax).powi(2) + (by - ay).powi(2)).sqrt();
    let mut max = 0.0f32;
    let mut at = 0;
    for (index, &(x, y)) in points.iter().enumerate().skip(1).take(points.len() - 2) {
        let distance = if length < 1e-6 {
            ((x - ax).powi(2) + (y - ay).powi(2)).sqrt()
        } else {
            ((bx - ax) * (ay - y) - (ax - x) * (by - ay)).abs() / length
        };
        if distance > max {
            max = distance;
            at = index;
        }
    }
    if max > threshold {
        keep[at] = true;
        rdp(&points[..=at], threshold, &mut keep[..=at]);
        rdp(&points[at..], threshold, &mut keep[at..]);
    }
}

/// Compile first, then emit only supported static geometry; never retain SVG in runtime state.
pub fn geometrize_svg(source: &str, options: GeometrizeOptions) -> Result<String, Box<dyn Error>> {
    if !options.threshold.is_finite()
        || options.threshold < 0.0
        || !options.quantize.is_finite()
        || options.quantize <= 0.0
        || !(3..=8192).contains(&options.max_nodes)
    {
        return Err("invalid geometrize options".into());
    }
    enum Shape {
        Rect(f32, f32, f32, f32, f32, Color),
        Circle(f32, f32, f32, Color),
        Path(Vec<(f32, f32, f32, f32)>, bool, f32, Color),
    }
    let mut shapes = Vec::new();
    super::compile_with(source, |op| match op {
        IconOp::Rect {
            x,
            y,
            w,
            h,
            r,
            color,
        } => shapes.push(Shape::Rect(x, y, w, h, r, color)),
        IconOp::Circle { x, y, r, color } => shapes.push(Shape::Circle(x, y, r, color)),
        IconOp::Path {
            edges,
            fill,
            width,
            color,
        } => shapes.push(Shape::Path(edges.to_vec(), fill, width, color)),
    })?;
    let box_ = super::svg_view_box(source)?.unwrap_or([0.0, 0.0, 48.0, 48.0]);
    let luma = |color: Color| {
        0.2126 * f32::from(color.r) + 0.7152 * f32::from(color.g) + 0.0722 * f32::from(color.b)
    };
    let (mut min_luma, mut max_luma) = (f32::MAX, f32::MIN);
    for shape in &shapes {
        let color = match shape {
            Shape::Rect(_, _, _, _, _, color)
            | Shape::Circle(_, _, _, color)
            | Shape::Path(_, _, _, color) => *color,
        };
        let value = luma(color);
        min_luma = min_luma.min(value);
        max_luma = max_luma.max(value);
    }
    let mut output = format!(
        "<svg xmlns=\"http://www.w3.org/2000/svg\" viewBox=\"{} {} {} {}\">",
        box_[0], box_[1], box_[2], box_[3]
    );
    for shape in shapes {
        let pick = |color: Color| {
            if let Some(tint) = options.tint {
                let factor = if max_luma - min_luma > 1e-4 {
                    let t = ((luma(color) - min_luma) / (max_luma - min_luma)).clamp(0.0, 1.0);
                    0.5 + 0.5 * t
                } else {
                    1.0
                };
                Color::rgba(
                    (f32::from(tint.r) * factor).round() as u8,
                    (f32::from(tint.g) * factor).round() as u8,
                    (f32::from(tint.b) * factor).round() as u8,
                    color.a,
                )
            } else if options.flat_colors {
                Color::rgba(0, 0, 0, color.a)
            } else {
                color
            }
        };
        match shape {
            Shape::Rect(x, y, w, h, r, color) => {
                write!(
                    output,
                    "<rect x=\"{}\" y=\"{}\" width=\"{}\" height=\"{}\" rx=\"{}\"",
                    coord(x, options.quantize),
                    coord(y, options.quantize),
                    coord(w, options.quantize),
                    coord(h, options.quantize),
                    coord(r, options.quantize)
                )?;
                style(&mut output, pick(color), true, 0.0);
                output.push_str("/>");
            }
            Shape::Circle(x, y, r, color) => {
                write!(
                    output,
                    "<circle cx=\"{}\" cy=\"{}\" r=\"{}\"",
                    coord(x, options.quantize),
                    coord(y, options.quantize),
                    coord(r, options.quantize)
                )?;
                style(&mut output, pick(color), true, 0.0);
                output.push_str("/>");
            }
            Shape::Path(edges, fill, width, color) => {
                let mut contours: Vec<Vec<(f32, f32)>> = Vec::new();
                for (ax, ay, bx, by) in edges {
                    let a = (coord(ax, options.quantize), coord(ay, options.quantize));
                    let b = (coord(bx, options.quantize), coord(by, options.quantize));
                    if contours.last().and_then(|points| points.last().copied()) != Some(a) {
                        contours.push(vec![a]);
                    }
                    let points = contours.last_mut().unwrap();
                    if points.last().copied() != Some(b) {
                        points.push(b);
                    }
                }
                output.push_str("<path d=\"");
                for mut points in contours {
                    if points.len() < 2 {
                        continue;
                    }
                    let closed = points.len() > 2 && points[0] == points[points.len() - 1];
                    let mut threshold = options.threshold;
                    loop {
                        let mut keep = vec![false; points.len()];
                        keep[0] = true;
                        keep[points.len() - 1] = true;
                        rdp(&points, threshold, &mut keep);
                        let reduced: Vec<_> = points
                            .iter()
                            .zip(keep)
                            .filter_map(|(point, keep)| keep.then_some(*point))
                            .collect();
                        if reduced.len() <= options.max_nodes {
                            points = reduced;
                            break;
                        }
                        if threshold > box_[2].max(box_[3]) * 2.0 {
                            return Err("too many nodes after simplification".into());
                        }
                        threshold = (threshold * 2.0).max(options.quantize);
                    }
                    write!(output, "M{} {}", points[0].0, points[0].1)?;
                    for &(x, y) in &points[1..] {
                        write!(output, " L{x} {y}")?;
                    }
                    if closed {
                        output.push_str(" Z");
                    }
                }
                output.push('"');
                style(&mut output, pick(color), fill, width);
                output.push_str("/>");
            }
        }
    }
    output.push_str("</svg>");
    super::compile_with(&output, |_| {})?;
    Ok(output)
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn deterministic_and_compilable() {
        let svg = r##"<svg viewBox="0 0 24 24"><rect x="1" y="2" width="5" height="7" fill="#abc"/><circle cx="10" cy="10" r="3" fill="red"/><polygon points="2,2 6,2 6,6 2,6" fill="blue"/></svg>"##;
        let a = geometrize_svg(svg, GeometrizeOptions::default()).unwrap();
        assert_eq!(
            a,
            geometrize_svg(svg, GeometrizeOptions::default()).unwrap()
        );
        assert!(a.contains("<rect "));
        assert!(a.contains("<circle "));
        assert!(super::super::compile_with(&a, |_| {}).is_ok());
    }
    #[test]
    fn single_color_tint_preserves_detail_shades() {
        let svg = r##"<svg viewBox="0 0 24 24"><rect width="20" height="20" fill="#202020"/><rect x="4" y="4" width="12" height="12" fill="#ffffff"/></svg>"##;
        let tinted = geometrize_svg(
            svg,
            GeometrizeOptions {
                tint: Some(Color::rgb(200, 100, 50)),
                ..Default::default()
            },
        )
        .unwrap();
        assert!(tinted.contains("fill=\"#643219\""));
        assert!(tinted.contains("fill=\"#c86432\""));
        assert!(super::super::compile_with(&tinted, |_| {}).is_ok());
    }

    #[test]
    fn rejects_unsupported_content_and_options() {
        assert!(geometrize_svg("<svg><script/></svg>", GeometrizeOptions::default()).is_err());
        assert!(geometrize_svg(
            "<svg/>",
            GeometrizeOptions {
                quantize: 0.0,
                ..Default::default()
            }
        )
        .is_err());
    }
}
