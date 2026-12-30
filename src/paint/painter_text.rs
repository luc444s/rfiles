use super::*;
impl Painter<'_, '_> {
    pub(crate) fn text(
        &mut self,
        font: &Strike<'_>,
        x: i32,
        baseline: i32,
        text: &str,
        color: Color,
    ) {
        if text.is_empty() {
            return;
        }
        let sx = self.sx(x);
        let sy = self.sy(baseline);
        self.canvas.draw_text(
            &strike_copy(font),
            text,
            sx,
            sy,
            self.palette.resolve(color),
        );
    }
    pub(crate) fn text_on_accent(&mut self, font: &Strike<'_>, x: i32, baseline: i32, text: &str) {
        let sx = self.sx(x);
        let sy = self.sy(baseline);
        self.canvas
            .draw_text(&strike_copy(font), text, sx, sy, self.palette.on_accent);
    }
    pub(crate) fn text_width(&self, font: &Strike<'_>, text: &str) -> i32 {
        font.measure(text).0.div_ceil(self.scale) as i32
    }
    pub(crate) fn fit<'t>(&self, font: &Strike<'_>, text: &'t str, max_w: i32) -> (&'t str, bool) {
        if max_w <= 0 {
            return ("", text.chars().count() > 0);
        }
        if self.text_width(font, text) <= max_w {
            return (text, false);
        }
        let dots = self.text_width(font, "...").min(max_w);
        let budget = (max_w - dots).max(0);
        let mut end = 0;
        for (idx, ch) in text.char_indices() {
            let next = idx + ch.len_utf8();
            if self.text_width(font, &text[..next]) > budget {
                break;
            }
            end = next;
        }
        let prefix = &text[..end];
        (prefix, true)
    }
    pub(crate) fn text_fit(
        &mut self,
        font: &Strike<'_>,
        x: i32,
        baseline: i32,
        text: &str,
        max_w: i32,
        color: Color,
    ) {
        let (prefix, cut) = self.fit(font, text, max_w);
        self.text(font, x, baseline, prefix, color);
        if cut {
            let w = self.text_width(font, prefix);
            self.text(font, x + w, baseline, "...", color);
        }
    }
    pub(crate) fn text_fit_right(
        &mut self,
        font: &Strike<'_>,
        right: i32,
        baseline: i32,
        text: &str,
        max_w: i32,
        color: Color,
    ) {
        let (prefix, cut) = self.fit(font, text, max_w);
        let w = self.text_width(font, prefix);
        if cut {
            self.text(font, right - max_w, baseline, prefix, color);
            self.text(font, right - max_w + w, baseline, "...", color);
        } else {
            self.text(font, right - w, baseline, text, color);
        }
    }
    pub(crate) fn text_fit_highlighted(
        &mut self,
        font: &Strike<'_>,
        x: i32,
        baseline: i32,
        text: &str,
        max_w: i32,
        color: Color,
        highlight_color: Color,
        indices: &[usize],
    ) {
        if indices.is_empty() {
            self.text_fit(font, x, baseline, text, max_w, color);
            return;
        }
        let (prefix, cut) = self.fit(font, text, max_w);
        let mut cursor = x;
        let mut run_start = 0usize;
        let mut run_highlight = false;
        let mut hi = 0usize;
        for (char_pos, (byte_pos, _)) in prefix.char_indices().enumerate() {
            while hi < indices.len() && indices[hi] < char_pos {
                hi += 1;
            }
            let is_hi = indices.get(hi) == Some(&char_pos);
            if is_hi != run_highlight && byte_pos > run_start {
                let run = &prefix[run_start..byte_pos];
                let ink = if run_highlight {
                    highlight_color
                } else {
                    color
                };
                self.text(font, cursor, baseline, run, ink);
                cursor += self.text_width(font, run);
                run_start = byte_pos;
            }
            run_highlight = is_hi;
        }
        if run_start < prefix.len() {
            let run = &prefix[run_start..];
            let ink = if run_highlight {
                highlight_color
            } else {
                color
            };
            self.text(font, cursor, baseline, run, ink);
            cursor += self.text_width(font, run);
        }
        if cut {
            self.text(font, cursor, baseline, "...", color);
        }
    }
}

// `Strike` borrows immutable bytes but its lifetime parameter is tied to the
// static slice at the call site. Keeping this tiny helper avoids changing the
// renderer API just for a local borrow inside the painter.
fn strike_copy<'a>(font: &Strike<'a>) -> Strike<'a> {
    *font
}
