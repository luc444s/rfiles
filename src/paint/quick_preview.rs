use super::*;
pub(crate) fn draw_quick_preview(state: &mut Files, p: &mut Painter<'_, '_>, fonts: &Fonts) {
    let r = preview::preview_rect(&state.layout);
    p.rounded_border(
        r.x,
        r.y,
        r.w as i32,
        r.h as i32,
        0,
        1,
        BORDER,
        p.palette.surface,
    );
    let Some(preview) = state.preview.as_mut() else {
        return;
    };
    p.fill(r.x + 1, r.y + 39, (r.w as i32 - 2).max(0), 1, BORDER);
    p.text_fit(
        &fonts.title,
        r.x + 16,
        r.y + 27,
        &preview.title,
        (r.w as i32 - 32).max(0),
        TEXT,
    );
    let content = preview::preview_content_rect(r);
    let mut new_scroll = preview.scroll;
    let mut footer = String::from("Release Space or Esc to close");
    let content_color = Color::rgb(170, 52, 52);
    match &preview.content {
        PreviewContent::Loading => {
            let message = "Loading preview...";
            let width = p.text_width(&fonts.body, message);
            p.text(
                &fonts.body,
                content.x + ((content.w as i32 - width) / 2).max(8),
                content.y + (content.h as i32 / 2).max(24),
                message,
                MUTED,
            );
        }
        PreviewContent::Error(message) => {
            let width = p.text_width(&fonts.body, message);
            p.text(
                &fonts.body,
                content.x + ((content.w as i32 - width) / 2).max(8),
                content.y + (content.h as i32 / 2).max(24),
                message,
                content_color,
            );
        }
        PreviewContent::Image(thumb) => {
            let avail_w = (content.w as i32 - 24).max(1);
            let avail_h = (content.h as i32 - 24).max(1);
            let tw = thumb.width().max(1) as i64;
            let th = thumb.height().max(1) as i64;
            let (dw, dh) = if tw * avail_h as i64 > th * avail_w as i64 {
                let dw = avail_w;
                let dh = ((th * dw as i64 + tw / 2) / tw).max(1) as i32;
                (dw, dh)
            } else {
                let dh = avail_h;
                let dw = ((tw * dh as i64 + th / 2) / th).max(1) as i32;
                (dw, dh)
            };
            let dx = content.x + 12 + (avail_w - dw) / 2;
            let dy = content.y + 12 + (avail_h - dh) / 2;
            if let Some(view) = ImageView::new(
                thumb.pixels(),
                thumb.width(),
                thumb.height(),
                thumb.format(),
            ) {
                p.image(dx, dy, dw, dh, view, ScaleFilter::Bilinear);
            }
            footer = format!(
                "{} px quick preview  ·  Release Space or Esc to close",
                preview.image_dim
            );
        }
        PreviewContent::Text {
            text,
            truncated,
            markdown,
            binary,
        } => {
            let line_h = if *binary { 18 } else { 22 };
            let max_w = (content.w as i32 - 24).max(1);
            let lines = build_preview_lines(p, fonts, text, *markdown, *binary, max_w);
            let visible = ((content.h as i32 - 16) / line_h).max(1) as usize;
            let max_scroll = lines.len().saturating_sub(visible);
            if new_scroll > max_scroll {
                new_scroll = max_scroll;
            }
            let x = content.x + 12;
            let top = content.y + 8;
            for (offset, line) in lines.iter().skip(new_scroll).take(visible).enumerate() {
                let y = top + offset as i32 * line_h;
                if line.rule {
                    p.fill(x, y + line_h / 2, max_w, 1, BORDER);
                    continue;
                }
                let ink = if line.heading {
                    ACCENT
                } else if line.muted {
                    MUTED
                } else {
                    TEXT
                };
                let baseline = if *binary { y + 13 } else { y + 16 };
                p.text_fit(&fonts.mono, x, baseline, &line.text, max_w, ink);
            }
            footer = if *binary {
                if *truncated {
                    "Binary preview (truncated)  ·  Scroll with wheel or arrows  ·  Release Space or Esc to close".into()
                } else {
                    "Binary preview  ·  Scroll with wheel or arrows  ·  Release Space or Esc to close".into()
                }
            } else if *truncated {
                "Preview truncated  ·  Scroll with wheel or arrows  ·  Release Space or Esc to close".into()
            } else {
                "Scroll with wheel or arrows  ·  Release Space or Esc to close".into()
            };
        }
    }
    preview.scroll = new_scroll;
    let footer_rect = preview::preview_footer_rect(r);
    p.fill(
        r.x + 1,
        footer_rect.y,
        (r.w as i32 - 2).max(0),
        1,
        BORDER,
    );
    p.text_fit(
        &fonts.small,
        r.x + 16,
        footer_rect.y + 18,
        &footer,
        (r.w as i32 - 32).max(0),
        MUTED,
    );
}
