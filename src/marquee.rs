//! Click-and-drag marquee selection for list, grid and This PC views.
use crate::paint::Painter;
use crate::state::Files;
use crate::view::{self, ViewMode};
use rgui_core::{Color, Rect};
use crate::gui::App;
use std::collections::BTreeSet;

#[derive(Clone)]
pub(crate) struct Marquee {
    start: (f64, f64),
    current: (f64, f64),
    base: BTreeSet<usize>,
    active: bool,
}

impl Files {
    pub(crate) fn begin_marquee(
        &mut self,
        app: &mut App,
        x: f64,
        y: f64,
        ctrl: bool,
        shift: bool,
    ) -> bool {
        let mode = self.active_view_mode();
        if !matches!(mode, ViewMode::List | ViewMode::Grid | ViewMode::ThisPc) {
            return false;
        }
        let viewport = view::viewport(&self.layout, mode);
        if !viewport.contains(x, y) || self.item_at(x, y).is_some() {
            return false;
        }
        let additive = ctrl || shift;
        if !additive {
            self.selected.clear();
            self.anchor = None;
            self.cursor = None;
            self.selection_changed(app);
        }
        self.marquee = Some(Marquee {
            start: (x, y),
            current: (x, y),
            base: if additive {
                self.selected.clone()
            } else {
                BTreeSet::new()
            },
            active: false,
        });
        true
    }

    pub(crate) fn update_marquee(&mut self, app: &mut App, x: f64, y: f64) -> bool {
        let Some(marquee) = self.marquee.as_ref() else {
            return false;
        };
        let mode = self.active_view_mode();
        let viewport = view::viewport(&self.layout, mode);
        let clamp_x = |value: f64| {
            value.clamp(
                viewport.x as f64,
                (viewport.x + viewport.w as i32) as f64,
            )
        };
        let clamp_y = |value: f64| {
            value.clamp(
                viewport.y as f64,
                (viewport.y + viewport.h as i32) as f64,
            )
        };
        let cx = clamp_x(x);
        let cy = clamp_y(y);
        let start = marquee.start;
        let base = marquee.base.clone();
        let active = marquee.active
            || (cx - start.0).powi(2) + (cy - start.1).powi(2) >= 16.0;
        let rect = Rect::new(
            start.0.min(cx).round() as i32,
            start.1.min(cy).round() as i32,
            (cx - start.0).abs().round() as u32,
            (cy - start.1).abs().round() as u32,
        );
        let mut selected = base;
        if active {
            let range = view::visible_range(
                &self.layout,
                mode,
                self.scroll,
                self.view_len(),
                self.grid_zoom,
            );
            for index in range {
                let cell = view::item_rect(
                    &self.layout,
                    mode,
                    index,
                    self.scroll,
                    self.grid_zoom,
                );
                let overlap = cell.intersect(rect);
                if overlap.w > 0 && overlap.h > 0 {
                    selected.insert(index);
                }
            }
        }
        if let Some(marquee) = self.marquee.as_mut() {
            marquee.current = (cx, cy);
            marquee.active = active;
        }
        if self.selected != selected {
            self.selected = selected;
            self.cursor = self.selected.iter().next().copied();
            self.anchor = self.cursor;
            self.selection_changed(app);
        }
        app.request_repaint(self.layout.list);
        true
    }

    pub(crate) fn finish_marquee(&mut self, app: &mut App, x: f64, y: f64) -> bool {
        if self.marquee.is_none() {
            return false;
        }
        self.update_marquee(app, x, y);
        self.marquee = None;
        self.last_click = None;
        app.request_repaint(self.layout.list);
        app.request_repaint(self.layout.status);
        true
    }

    pub(crate) fn cancel_marquee(&mut self, app: &mut App) {
        if self.marquee.take().is_some() {
            app.request_repaint(self.layout.list);
        }
    }

    pub(crate) fn marquee_rect(&self) -> Option<Rect> {
        let marquee = self.marquee.as_ref()?;
        if !marquee.active {
            return None;
        }
        let x = marquee.start.0.min(marquee.current.0).round() as i32;
        let y = marquee.start.1.min(marquee.current.1).round() as i32;
        let w = (marquee.current.0 - marquee.start.0).abs().round() as u32;
        let h = (marquee.current.1 - marquee.start.1).abs().round() as u32;
        (w > 0 && h > 0).then(|| Rect::new(x, y, w, h))
    }
}

pub(crate) fn paint_marquee(state: &Files, p: &mut Painter<'_, '_>) {
    let Some(rect) = state.marquee_rect() else {
        return;
    };
    p.fill(
        rect.x,
        rect.y,
        rect.w as i32,
        rect.h as i32,
        Color::rgba(53, 132, 228, 42),
    );
    p.border_rect(rect.x, rect.y, rect.w as i32, rect.h as i32, 1, crate::state::ACCENT);
}
