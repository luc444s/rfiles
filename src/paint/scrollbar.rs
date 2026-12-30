use super::*;
pub(crate) fn draw_file_scrollbar(state: &Files, p: &mut Painter<'_, '_>) {
    if state.scrollbar_visible_until.is_none() {
        return;
    }
    let Some(geo) = view::scrollbar(
        &state.layout,
        state.active_view_mode(),
        state.view_len(),
        state.grid_zoom,
    ) else {
        return;
    };
    if !p.intersects(
        geo.track.x,
        geo.track.y,
        geo.track.w as i32,
        geo.track.h as i32,
    ) {
        return;
    }
    p.rounded(
        geo.track.x,
        geo.track.y,
        geo.track.w as i32,
        geo.track.h as i32,
        0,
        FIELD,
    );
    let thumb = geo.thumb_rect(state.scroll);
    p.rounded(thumb.x, thumb.y, thumb.w as i32, thumb.h as i32, 0, ACCENT);
    let ink = p.palette.on_accent;
    let cx = thumb.x + thumb.w as i32 / 2;
    let cy = thumb.y + thumb.h as i32 / 2;
    if thumb.h >= 20 {
        for dy in [-4, 0, 4] {
            p.rounded(cx - 1, cy + dy, 2, 2, 0, ink);
        }
    }
}
