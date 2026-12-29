//! Minimal SVG stroke rasterizer for the built-in 24×24 Lucide icon set.
//! Supports path commands M/L/H/V/C/A/Z (absolute and relative), circles,
//! lines and rounded rectangles. No XML or SVG file parser at runtime.

pub struct SvgIcon {
    segments: Vec<(f32, f32, f32, f32)>,
}

impl SvgIcon {
    pub fn from_svg(src: &str) -> Self {
        let mut icon = Self {
            segments: Vec::new(),
        };
        let bytes = src.as_bytes();
        let mut index = 0;
        while let Some(offset) = src[index..].find('<') {
            let start = index + offset + 1;
            if start >= bytes.len() {
                break;
            }
            let Some(end_offset) = src[start..].find('>') else {
                break;
            };
            let end = start + end_offset;
            let tag = &src[start..end];
            index = end + 1;
            if let Some(rest) = tag.strip_prefix("path") {
                if let Some(d) = attr(rest, "d") {
                    parse_path(d, &mut icon.segments);
                }
            } else if let Some(rest) = tag.strip_prefix("circle") {
                let cx = attr_num(rest, "cx").unwrap_or(0.0);
                let cy = attr_num(rest, "cy").unwrap_or(0.0);
                let r = attr_num(rest, "r").unwrap_or(0.0);
                append_circle(&mut icon.segments, cx, cy, r);
            } else if let Some(rest) = tag.strip_prefix("line") {
                let x1 = attr_num(rest, "x1").unwrap_or(0.0);
                let y1 = attr_num(rest, "y1").unwrap_or(0.0);
                let x2 = attr_num(rest, "x2").unwrap_or(0.0);
                let y2 = attr_num(rest, "y2").unwrap_or(0.0);
                icon.segments.push((x1, y1, x2, y2));
            } else if let Some(rest) = tag.strip_prefix("rect") {
                let x = attr_num(rest, "x").unwrap_or(0.0);
                let y = attr_num(rest, "y").unwrap_or(0.0);
                let w = attr_num(rest, "width").unwrap_or(0.0);
                let h = attr_num(rest, "height").unwrap_or(0.0);
                let rx = attr_num(rest, "rx").unwrap_or(0.0);
                let ry = attr_num(rest, "ry").unwrap_or(rx);
                append_rect(&mut icon.segments, x, y, w, h, rx, ry);
            }
        }
        icon
    }

    pub fn distance(&self, x: f32, y: f32) -> f32 {
        let mut best = f32::MAX;
        for &(ax, ay, bx, by) in &self.segments {
            let dx = bx - ax;
            let dy = by - ay;
            let len2 = dx * dx + dy * dy;
            let t = if len2 > 0.0 {
                (((x - ax) * dx + (y - ay) * dy) / len2).clamp(0.0, 1.0)
            } else {
                0.0
            };
            let qx = x - (ax + dx * t);
            let qy = y - (ay + dy * t);
            best = best.min((qx * qx + qy * qy).sqrt());
        }
        best
    }
}

fn attr<'a>(tag: &'a str, name: &str) -> Option<&'a str> {
    let bytes = tag.as_bytes();
    let mut i = 0;
    while i < bytes.len() {
        while i < bytes.len() && bytes[i].is_ascii_whitespace() {
            i += 1;
        }
        let start = i;
        while i < bytes.len()
            && !bytes[i].is_ascii_whitespace()
            && bytes[i] != b'='
            && bytes[i] != b'>'
        {
            i += 1;
        }
        let key = &tag[start..i];
        while i < bytes.len() && bytes[i].is_ascii_whitespace() {
            i += 1;
        }
        if i >= bytes.len() || bytes[i] != b'=' {
            continue;
        }
        i += 1;
        while i < bytes.len() && bytes[i].is_ascii_whitespace() {
            i += 1;
        }
        if i >= bytes.len() || (bytes[i] != b'"' && bytes[i] != b'\'') {
            continue;
        }
        let quote = bytes[i];
        i += 1;
        let value_start = i;
        while i < bytes.len() && bytes[i] != quote {
            i += 1;
        }
        let value = &tag[value_start..i];
        i = (i + 1).min(bytes.len());
        if key == name {
            return Some(value);
        }
    }
    None
}

fn attr_num(tag: &str, name: &str) -> Option<f32> {
    attr(tag, name).and_then(|value| value.parse().ok())
}

fn append_circle(segments: &mut Vec<(f32, f32, f32, f32)>, cx: f32, cy: f32, r: f32) {
    if r <= 0.0 {
        return;
    }
    let steps = 28;
    let mut prev = (cx + r, cy);
    for i in 1..=steps {
        let angle = std::f32::consts::TAU * i as f32 / steps as f32;
        let point = (cx + r * angle.cos(), cy + r * angle.sin());
        segments.push((prev.0, prev.1, point.0, point.1));
        prev = point;
    }
}

fn append_rect(
    segments: &mut Vec<(f32, f32, f32, f32)>,
    x: f32,
    y: f32,
    w: f32,
    h: f32,
    rx: f32,
    ry: f32,
) {
    let rx = rx.min(w / 2.0).max(0.0);
    let ry = ry.min(h / 2.0).max(0.0);
    if rx <= 0.0 || ry <= 0.0 {
        segments.push((x, y, x + w, y));
        segments.push((x + w, y, x + w, y + h));
        segments.push((x + w, y + h, x, y + h));
        segments.push((x, y + h, x, y));
        return;
    }
    let left = x + rx;
    let right = x + w - rx;
    let top = y + ry;
    let bottom = y + h - ry;
    let mut current = (left, y);
    push_line(segments, &mut current, (right, y));
    push_arc(segments, &mut current, rx, ry, (x + w, top));
    push_line(segments, &mut current, (x + w, bottom));
    push_arc(segments, &mut current, rx, ry, (right, y + h));
    push_line(segments, &mut current, (left, y + h));
    push_arc(segments, &mut current, rx, ry, (x, bottom));
    push_line(segments, &mut current, (x, top));
    push_arc(segments, &mut current, rx, ry, (left, y));
}

fn push_line(segments: &mut Vec<(f32, f32, f32, f32)>, current: &mut (f32, f32), to: (f32, f32)) {
    segments.push((current.0, current.1, to.0, to.1));
    *current = to;
}

fn push_arc(
    segments: &mut Vec<(f32, f32, f32, f32)>,
    current: &mut (f32, f32),
    rx: f32,
    ry: f32,
    to: (f32, f32),
) {
    append_arc(
        segments, current.0, current.1, rx, ry, 0.0, false, true, to.0, to.1,
    );
    *current = to;
}

struct Reader<'a> {
    bytes: &'a [u8],
    index: usize,
}

impl Reader<'_> {
    fn skip_separators(&mut self) {
        while self.index < self.bytes.len() {
            let byte = self.bytes[self.index];
            if byte.is_ascii_whitespace() || byte == b',' {
                self.index += 1;
            } else {
                break;
            }
        }
    }

    fn peek(&mut self) -> Option<u8> {
        self.skip_separators();
        self.bytes.get(self.index).copied()
    }

    fn number(&mut self) -> Option<f32> {
        self.skip_separators();
        let start = self.index;
        if self.index < self.bytes.len()
            && (self.bytes[self.index] == b'+' || self.bytes[self.index] == b'-')
        {
            self.index += 1;
        }
        let mut digits = false;
        while self.index < self.bytes.len() && self.bytes[self.index].is_ascii_digit() {
            self.index += 1;
            digits = true;
        }
        if self.index < self.bytes.len() && self.bytes[self.index] == b'.' {
            self.index += 1;
            while self.index < self.bytes.len() && self.bytes[self.index].is_ascii_digit() {
                self.index += 1;
                digits = true;
            }
        }
        if !digits {
            self.index = start;
            return None;
        }
        if self.index < self.bytes.len()
            && (self.bytes[self.index] == b'e' || self.bytes[self.index] == b'E')
        {
            let exponent = self.index;
            self.index += 1;
            if self.index < self.bytes.len()
                && (self.bytes[self.index] == b'+' || self.bytes[self.index] == b'-')
            {
                self.index += 1;
            }
            let digits_start = self.index;
            while self.index < self.bytes.len() && self.bytes[self.index].is_ascii_digit() {
                self.index += 1;
            }
            if self.index == digits_start {
                self.index = exponent;
            }
        }
        std::str::from_utf8(&self.bytes[start..self.index])
            .ok()?
            .parse()
            .ok()
    }
}

pub fn parse_path(data: &str, segments: &mut Vec<(f32, f32, f32, f32)>) {
    let _ = parse_path_checked(data, segments);
}

/// Parse the supported path subset without silently accepting a partial path.
/// The legacy `parse_path` API retains its original best-effort behavior.
pub fn parse_path_checked(data: &str, segments: &mut Vec<(f32, f32, f32, f32)>) -> bool {
    let mut reader = Reader {
        bytes: data.as_bytes(),
        index: 0,
    };
    let mut command: Option<u8> = None;
    let mut current = (0.0f32, 0.0f32);
    let mut subpath = (0.0f32, 0.0f32);
    let mut last_cubic: Option<(f32, f32)> = None;
    let mut last_quadratic: Option<(f32, f32)> = None;
    while let Some(byte) = reader.peek() {
        if byte.is_ascii_alphabetic() {
            command = Some(byte);
            reader.index += 1;
        }
        let Some(cmd) = command else {
            return false;
        };
        if cmd == b'Z' || cmd == b'z' {
            segments.push((current.0, current.1, subpath.0, subpath.1));
            current = subpath;
            command = None;
            continue;
        }
        let relative = cmd.is_ascii_lowercase();
        let upper = cmd.to_ascii_uppercase();
        if upper != b'S' {
            last_cubic = None;
        }
        if upper != b'T' {
            last_quadratic = None;
        }
        let base = current;
        let read_point = |reader: &mut Reader<'_>| -> Option<(f32, f32)> {
            let x = reader.number()?;
            let y = reader.number()?;
            Some(if relative {
                (base.0 + x, base.1 + y)
            } else {
                (x, y)
            })
        };
        match upper {
            b'M' => {
                let Some(point) = read_point(&mut reader) else {
                    return false;
                };
                current = point;
                subpath = point;
                command = Some(if relative { b'l' } else { b'L' });
            }
            b'L' => {
                let Some(point) = read_point(&mut reader) else {
                    return false;
                };
                segments.push((current.0, current.1, point.0, point.1));
                current = point;
            }
            b'H' => {
                let Some(x) = reader.number() else {
                    return false;
                };
                let point = (if relative { current.0 + x } else { x }, current.1);
                segments.push((current.0, current.1, point.0, point.1));
                current = point;
            }
            b'V' => {
                let Some(y) = reader.number() else {
                    return false;
                };
                let point = (current.0, if relative { current.1 + y } else { y });
                segments.push((current.0, current.1, point.0, point.1));
                current = point;
            }
            b'C' => {
                let (Some(c1), Some(c2), Some(end)) = (
                    {
                        let x = reader.number();
                        x.and_then(|x| reader.number().map(|y| (x, y)))
                    },
                    {
                        let x = reader.number();
                        x.and_then(|x| reader.number().map(|y| (x, y)))
                    },
                    {
                        let x = reader.number();
                        x.and_then(|x| reader.number().map(|y| (x, y)))
                    },
                ) else {
                    return false;
                };
                let control = |p: (f32, f32)| {
                    if relative {
                        (base.0 + p.0, base.1 + p.1)
                    } else {
                        p
                    }
                };
                let (c1, c2, end) = (control(c1), control(c2), control(end));
                let start = current;
                let steps = 14;
                let mut prev = start;
                for step in 1..=steps {
                    let t = step as f32 / steps as f32;
                    let u = 1.0 - t;
                    let x = u * u * u * start.0
                        + 3.0 * u * u * t * c1.0
                        + 3.0 * u * t * t * c2.0
                        + t * t * t * end.0;
                    let y = u * u * u * start.1
                        + 3.0 * u * u * t * c1.1
                        + 3.0 * u * t * t * c2.1
                        + t * t * t * end.1;
                    segments.push((prev.0, prev.1, x, y));
                    prev = (x, y);
                }
                current = end;
                last_cubic = Some(c2);
            }
            b'S' => {
                let (Some(c2), Some(end)) = (read_point(&mut reader), read_point(&mut reader))
                else {
                    return false;
                };
                let c1 = last_cubic.map_or(current, |control| {
                    (2.0 * current.0 - control.0, 2.0 * current.1 - control.1)
                });
                let start = current;
                let mut prev = start;
                for step in 1..=14 {
                    let t = step as f32 / 14.0;
                    let u = 1.0 - t;
                    let point = (
                        u * u * u * start.0
                            + 3.0 * u * u * t * c1.0
                            + 3.0 * u * t * t * c2.0
                            + t * t * t * end.0,
                        u * u * u * start.1
                            + 3.0 * u * u * t * c1.1
                            + 3.0 * u * t * t * c2.1
                            + t * t * t * end.1,
                    );
                    segments.push((prev.0, prev.1, point.0, point.1));
                    prev = point;
                }
                current = end;
                last_cubic = Some(c2);
            }
            b'Q' => {
                let (Some(control), Some(end)) = (read_point(&mut reader), read_point(&mut reader))
                else {
                    return false;
                };
                let start = current;
                let mut prev = start;
                for step in 1..=12 {
                    let t = step as f32 / 12.0;
                    let u = 1.0 - t;
                    let point = (
                        u * u * start.0 + 2.0 * u * t * control.0 + t * t * end.0,
                        u * u * start.1 + 2.0 * u * t * control.1 + t * t * end.1,
                    );
                    segments.push((prev.0, prev.1, point.0, point.1));
                    prev = point;
                }
                current = end;
                last_quadratic = Some(control);
            }
            b'T' => {
                let Some(end) = read_point(&mut reader) else {
                    return false;
                };
                let control = last_quadratic.map_or(current, |control| {
                    (2.0 * current.0 - control.0, 2.0 * current.1 - control.1)
                });
                let start = current;
                let mut prev = start;
                for step in 1..=12 {
                    let t = step as f32 / 12.0;
                    let u = 1.0 - t;
                    let point = (
                        u * u * start.0 + 2.0 * u * t * control.0 + t * t * end.0,
                        u * u * start.1 + 2.0 * u * t * control.1 + t * t * end.1,
                    );
                    segments.push((prev.0, prev.1, point.0, point.1));
                    prev = point;
                }
                current = end;
                last_quadratic = Some(control);
            }
            b'A' => {
                let Some(rx) = reader.number() else {
                    return false;
                };
                let Some(ry) = reader.number() else {
                    return false;
                };
                let Some(rotation) = reader.number() else {
                    return false;
                };
                let Some(large_arc) = reader.number() else {
                    return false;
                };
                let Some(sweep) = reader.number() else {
                    return false;
                };
                let Some(x) = reader.number() else {
                    return false;
                };
                let Some(y) = reader.number() else {
                    return false;
                };
                let end = if relative {
                    (base.0 + x, base.1 + y)
                } else {
                    (x, y)
                };
                append_arc(
                    segments,
                    current.0,
                    current.1,
                    rx,
                    ry,
                    rotation,
                    large_arc != 0.0,
                    sweep != 0.0,
                    end.0,
                    end.1,
                );
                current = end;
            }
            _ => return false,
        }
    }
    true
}

#[allow(clippy::too_many_arguments)]
fn append_arc(
    segments: &mut Vec<(f32, f32, f32, f32)>,
    x1: f32,
    y1: f32,
    rx: f32,
    ry: f32,
    rotation: f32,
    large_arc: bool,
    sweep: bool,
    x2: f32,
    y2: f32,
) {
    if (x1 - x2).abs() < 1e-5 && (y1 - y2).abs() < 1e-5 {
        return;
    }
    let rx = rx.abs();
    let ry = ry.abs();
    if rx <= 1e-5 || ry <= 1e-5 {
        segments.push((x1, y1, x2, y2));
        return;
    }
    let phi = rotation.to_radians();
    let (sin_phi, cos_phi) = phi.sin_cos();
    let dx = (x1 - x2) / 2.0;
    let dy = (y1 - y2) / 2.0;
    let x1p = cos_phi * dx + sin_phi * dy;
    let y1p = -sin_phi * dx + cos_phi * dy;
    let mut rx = rx;
    let mut ry = ry;
    let lambda = x1p * x1p / (rx * rx) + y1p * y1p / (ry * ry);
    if lambda > 1.0 {
        let scale = lambda.sqrt();
        rx *= scale;
        ry *= scale;
    }
    let numerator = (rx * rx * ry * ry - rx * rx * y1p * y1p - ry * ry * x1p * x1p).max(0.0);
    let denominator = rx * rx * y1p * y1p + ry * ry * x1p * x1p;
    let factor = if denominator > 0.0 {
        (numerator / denominator).sqrt()
    } else {
        0.0
    } * if large_arc == sweep { -1.0 } else { 1.0 };
    let cxp = factor * rx * y1p / ry;
    let cyp = -factor * ry * x1p / rx;
    let cx = cos_phi * cxp - sin_phi * cyp + (x1 + x2) / 2.0;
    let cy = sin_phi * cxp + cos_phi * cyp + (y1 + y2) / 2.0;
    let vector_angle = |ux: f32, uy: f32, vx: f32, vy: f32| {
        let dot = ux * vx + uy * vy;
        let len = (ux * ux + uy * uy).sqrt() * (vx * vx + vy * vy).sqrt();
        let angle = (dot / len.max(1e-8)).clamp(-1.0, 1.0).acos();
        if ux * vy - uy * vx < 0.0 {
            -angle
        } else {
            angle
        }
    };
    let ux = (x1p - cxp) / rx;
    let uy = (y1p - cyp) / ry;
    let vx = (-x1p - cxp) / rx;
    let vy = (-y1p - cyp) / ry;
    let theta1 = vector_angle(1.0, 0.0, ux, uy);
    let mut delta = vector_angle(ux, uy, vx, vy);
    if !sweep && delta > 0.0 {
        delta -= std::f32::consts::TAU;
    } else if sweep && delta < 0.0 {
        delta += std::f32::consts::TAU;
    }
    let steps = ((delta.abs() / (std::f32::consts::PI / 12.0)).ceil() as usize).clamp(2, 36);
    let mut prev = (x1, y1);
    for step in 1..=steps {
        let angle = theta1 + delta * step as f32 / steps as f32;
        let (sin_a, cos_a) = angle.sin_cos();
        let px = rx * cos_a;
        let py = ry * sin_a;
        let point = (
            cx + cos_phi * px - sin_phi * py,
            cy + sin_phi * px + cos_phi * py,
        );
        segments.push((prev.0, prev.1, point.0, point.1));
        prev = point;
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn parses_paths_and_arcs_into_segments() {
        let icon = SvgIcon::from_svg(
            r#"<path d="M21 12a9 9 0 1 1-9-9c2.52 0 4.93 1 6.74 2.74L21 8" /><path d="M21 3v5h-5" />"#,
        );
        assert!(icon.segments.len() > 20);
        assert!(icon.distance(21.0, 12.0) < 0.01);
    }

    #[test]
    fn parses_circles_lines_and_rects() {
        let icon = SvgIcon::from_svg(
            r#"<circle cx="12" cy="12" r="3" /><line x1="2" y1="12" x2="22" y2="12" /><rect x="3" y="3" width="18" height="18" rx="2" />"#,
        );
        assert!(icon.segments.len() > 30);
        assert!(icon.distance(12.0, 12.0) < 3.01);
    }
}
