use super::*;
pub(crate) struct PreviewWrappedLine {
    pub(crate) text: String,
    pub(crate) heading: bool,
    pub(crate) muted: bool,
    pub(crate) rule: bool,
}

pub(crate) fn preview_break_word(
    p: &Painter<'_, '_>,
    font: &Strike<'_>,
    word: &str,
    max_w: i32,
    out: &mut Vec<String>,
) -> String {
    let mut current = String::new();
    for ch in word.chars() {
        let mut trial = current.clone();
        trial.push(ch);
        if !current.is_empty() && p.text_width(font, &trial) > max_w {
            out.push(std::mem::take(&mut current));
            current.push(ch);
        } else {
            current.push(ch);
        }
    }
    current
}

pub(crate) fn preview_wrap_text(
    p: &Painter<'_, '_>,
    font: &Strike<'_>,
    line: &str,
    max_w: i32,
) -> Vec<String> {
    if line.is_empty() {
        return vec![String::new()];
    }
    if max_w <= 0 {
        return Vec::new();
    }
    let mut out = Vec::new();
    let mut current = String::new();
    for word in line.split_whitespace() {
        if current.is_empty() {
            if p.text_width(font, word) <= max_w {
                current.push_str(word);
            } else {
                let rest = preview_break_word(p, font, word, max_w, &mut out);
                current = rest;
            }
        } else {
            let mut trial = current.clone();
            trial.push(' ');
            trial.push_str(word);
            if p.text_width(font, &trial) <= max_w {
                current = trial;
            } else {
                out.push(std::mem::take(&mut current));
                if p.text_width(font, word) <= max_w {
                    current.push_str(word);
                } else {
                    let rest = preview_break_word(p, font, word, max_w, &mut out);
                    current = rest;
                }
            }
        }
    }
    if !current.is_empty() {
        out.push(current);
    }
    if out.is_empty() {
        out.push(String::new());
    }
    out
}

pub(crate) fn push_preview_wrapped(
    out: &mut Vec<PreviewWrappedLine>,
    p: &Painter<'_, '_>,
    font: &Strike<'_>,
    line: &str,
    max_w: i32,
    heading: bool,
    muted: bool,
) {
    let wrapped = preview_wrap_text(p, font, line, max_w);
    if wrapped.is_empty() {
        out.push(PreviewWrappedLine {
            text: String::new(),
            heading,
            muted,
            rule: false,
        });
    }
    for text in wrapped {
        out.push(PreviewWrappedLine {
            text,
            heading,
            muted,
            rule: false,
        });
    }
}

pub(crate) fn preview_markdown_heading(line: &str) -> Option<&str> {
    let hashes = line.chars().take_while(|&ch| ch == '#').count();
    if !(1..=6).contains(&hashes) {
        return None;
    }
    let rest = &line[hashes..];
    if rest.is_empty() || rest.starts_with(' ') || rest.starts_with('\t') {
        Some(rest.trim_start())
    } else {
        None
    }
}

pub(crate) fn preview_is_rule(line: &str) -> bool {
    let trimmed = line.trim();
    trimmed.len() >= 3
        && (trimmed.chars().all(|ch| ch == '-')
            || trimmed.chars().all(|ch| ch == '*')
            || trimmed.chars().all(|ch| ch == '_'))
}

pub(crate) fn build_preview_lines(
    p: &Painter<'_, '_>,
    fonts: &Fonts,
    text: &str,
    markdown: bool,
    binary: bool,
    max_w: i32,
) -> Vec<PreviewWrappedLine> {
    let mut lines = Vec::new();
    if binary {
        for raw in text.lines() {
            push_preview_wrapped(&mut lines, p, &fonts.mono, raw, max_w, false, true);
        }
        return lines;
    }
    let mut in_code = false;
    for raw in text.lines() {
        let expanded = raw.replace('\t', "    ");
        if markdown {
            let trimmed = expanded.trim_start();
            if trimmed.starts_with("```") || trimmed.starts_with("~~~") {
                in_code = !in_code;
                continue;
            }
            if in_code {
                push_preview_wrapped(&mut lines, p, &fonts.mono, &expanded, max_w, false, true);
                continue;
            }
            if preview_is_rule(trimmed) {
                lines.push(PreviewWrappedLine {
                    text: String::new(),
                    heading: false,
                    muted: true,
                    rule: true,
                });
                continue;
            }
            if let Some(heading) = preview_markdown_heading(trimmed) {
                push_preview_wrapped(&mut lines, p, &fonts.mono, heading, max_w, true, false);
                continue;
            }
        }
        push_preview_wrapped(&mut lines, p, &fonts.mono, &expanded, max_w, false, false);
    }
    if text.is_empty() {
        lines.push(PreviewWrappedLine {
            text: String::new(),
            heading: false,
            muted: true,
            rule: false,
        });
    }
    lines
}
