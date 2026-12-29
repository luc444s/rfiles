use super::*;

impl Dispatch<ZxdgToplevelDecorationV1, ()> for State {
    fn event(
        state: &mut Self,
        _: &ZxdgToplevelDecorationV1,
        event: zxdg_toplevel_decoration_v1::Event,
        _: &(),
        _: &Connection,
        _: &QueueHandle<Self>,
    ) {
        if let zxdg_toplevel_decoration_v1::Event::Configure { mode } = event {
            let server = matches!(
                mode,
                WEnum::Value(zxdg_toplevel_decoration_v1::Mode::ServerSide)
            );
            if state.server_decorated != server {
                state.server_decorated = server;
                state.decoration_changed = true;
            }
        }
    }
}
impl Dispatch<xdg_wm_base::XdgWmBase, ()> for State {
    fn event(
        _: &mut Self,
        proxy: &xdg_wm_base::XdgWmBase,
        event: xdg_wm_base::Event,
        _: &(),
        _: &Connection,
        _: &QueueHandle<Self>,
    ) {
        if let xdg_wm_base::Event::Ping { serial } = event {
            proxy.pong(serial);
        }
    }
}
impl Dispatch<xdg_surface::XdgSurface, ()> for State {
    fn event(
        state: &mut Self,
        proxy: &xdg_surface::XdgSurface,
        event: xdg_surface::Event,
        _: &(),
        _: &Connection,
        _: &QueueHandle<Self>,
    ) {
        if let xdg_surface::Event::Configure { serial } = event {
            proxy.ack_configure(serial);
            state.configured = true;
        }
    }
}
impl Dispatch<xdg_toplevel::XdgToplevel, ()> for State {
    fn event(
        state: &mut Self,
        _: &xdg_toplevel::XdgToplevel,
        event: xdg_toplevel::Event,
        _: &(),
        _: &Connection,
        _: &QueueHandle<Self>,
    ) {
        match event {
            xdg_toplevel::Event::Close => state.close = true,
            xdg_toplevel::Event::Configure { width, height, .. } if width > 0 && height > 0 => {
                state.size = Some((width as u32, height as u32))
            }
            _ => {}
        }
    }
}

impl App {
    pub(super) fn client_decorated(&self) -> bool {
        !self.borderless && !self.state.server_decorated
    }
    pub(super) fn decoration_updated(&mut self) {
        if !self.state.decoration_changed {
            return;
        }
        self.state.decoration_changed = false;
        if self.client_decorated() {
            if let Some(id) = self
                .independent
                .as_ref()
                .filter(|child| self.shapes[child.id].rect.y < Self::TITLE_HEIGHT as i32)
                .map(|child| child.id)
            {
                self.demote_independent(id);
            }
        }
        self.dirty.layout(self.bounds());
        if let Some(hybrid) = &mut self.hybrid {
            hybrid.title_dirty = true;
            hybrid.text_dirty = true;
        }
    }
    pub(super) fn handle_press(&mut self, serial: u32, x: f64, y: f64) -> bool {
        if self.borderless {
            if let Some(edge) = resize_edge(self.width, self.height, x, y) {
                if let Some(seat) = &self.state.globals.seat {
                    self.toplevel.resize(seat, serial, edge);
                }
                return true;
            }
            if self
                .borderless_move_zone
                .is_some_and(|zone| zone.contains(x, y))
            {
                if let Some(seat) = &self.state.globals.seat {
                    self.toplevel._move(seat, serial);
                }
                return true;
            }
            return false;
        }
        if !self.client_decorated() {
            return false;
        }
        match frame_action(self.width, self.height, x, y) {
            FrameAction::Content => false,
            FrameAction::Close => {
                self.state.close = true;
                true
            }
            FrameAction::Move => {
                if let Some(seat) = &self.state.globals.seat {
                    self.toplevel._move(seat, serial);
                }
                true
            }
            FrameAction::Resize(edge) => {
                if let Some(seat) = &self.state.globals.seat {
                    self.toplevel.resize(seat, serial, edge);
                }
                true
            }
        }
    }
    pub(super) fn draw_frame(
        canvas: &mut Canvas<'_>,
        width: u32,
        height: u32,
        title: &str,
        region: Rect,
    ) {
        let bounds = Rect::new(0, 0, width, height);
        canvas.fill(
            Rect::new(0, 0, width, Self::TITLE_HEIGHT.min(height)),
            Color::rgb(51, 54, 62),
        );
        canvas.fill(
            Rect::new(0, Self::TITLE_HEIGHT as i32 - 1, width, 1),
            Color::rgb(80, 84, 94),
        );
        canvas.clip(region.intersect(Rect::new(
            0,
            0,
            width.saturating_sub(40),
            Self::TITLE_HEIGHT,
        )));
        canvas.text(12, 9, title, Color::rgb(237, 238, 240), 2);
        canvas.clip(region);
        let close = Rect::new((width.saturating_sub(33)) as i32, 4, 29, 24);
        canvas.fill(close, Color::rgb(145, 58, 58));
        // A minimal X: no font, image decoder or rasterizer dependency.
        for i in 0..9 {
            canvas.fill(
                Rect::new(close.x + 9 + i, 11 + i, 2, 2),
                Color::rgb(255, 255, 255),
            );
            canvas.fill(
                Rect::new(close.x + 17 - i, 11 + i, 2, 2),
                Color::rgb(255, 255, 255),
            );
        }
        canvas.border(bounds, 1, Color::rgb(80, 84, 94));
    }
    pub(super) fn pixel_buffer(&self, color: Color) -> wl_buffer::WlBuffer {
        let q = self.queue.handle();
        self.state
            .globals
            .pixel
            .as_ref()
            .unwrap()
            .create_u32_rgba_buffer(
                u32::from(color.r) * 0x01010101,
                u32::from(color.g) * 0x01010101,
                u32::from(color.b) * 0x01010101,
                u32::MAX,
                &q,
                usize::MAX,
            )
    }
    pub fn new(title: &str, width: u32, height: u32) -> Result<Self> {
        Self::new_inner(title, width, height, false)
    }

    /// Fixed-size dialog window. Wayland compositors own placement.
    pub fn new_fixed_centered(title: &str, width: u32, height: u32) -> Result<Self> {
        Self::new_inner_with(title, width, height, false, true)
    }
    /// A frameless xdg_toplevel. The app must provide its own close control;
    /// edges remain resizable and an optional drag region can move the window.
    pub fn new_borderless(width: u32, height: u32) -> Result<Self> {
        Self::new_inner("", width, height, true)
    }

    /// Frameless window that already advertises its real title in the initial
    /// commit, before compositor window-created rules inspect it.
    pub fn new_borderless_titled(title: &str, width: u32, height: u32) -> Result<Self> {
        Self::new_inner(title, width, height, true)
    }
    /// Set compositor metadata without adding a visible titlebar.
    pub fn set_window_title(&mut self, title: &str) {
        self.title = title.to_owned();
        self.toplevel.set_title(title.to_owned());
    }
    pub fn set_app_id(&mut self, app_id: &str) {
        self.toplevel.set_app_id(app_id.to_owned());
    }
    /// Logical rectangle where a borderless window can be dragged. Edge
    /// resize grips are always active independent of this rectangle.
    pub fn set_borderless_move_zone(&mut self, zone: Option<Rect>) {
        self.borderless_move_zone =
            zone.filter(|rect| rect.w > 0 && rect.h > 0 && rect.intersect(self.bounds()) == *rect);
    }
    pub(super) fn new_inner(
        title: &str,
        width: u32,
        height: u32,
        borderless: bool,
    ) -> Result<Self> {
        Self::new_inner_with(title, width, height, borderless, false)
    }

    pub(super) fn new_inner_with(
        title: &str,
        width: u32,
        height: u32,
        borderless: bool,
        fixed_size: bool,
    ) -> Result<Self> {
        if width == 0 || height == 0 || width > i32::MAX as u32 || height > i32::MAX as u32 {
            return Err("window dimensions must fit positive Wayland coordinates".into());
        }
        let conn = Connection::connect_to_env()?;
        let mut queue = conn.new_event_queue::<State>();
        let q = queue.handle();
        let display = conn.display();
        let _registry = display.get_registry(&q, ());
        let mut state = State::default();
        queue.roundtrip(&mut state)?;
        let compositor = state
            .globals
            .compositor
            .as_ref()
            .ok_or("wl_compositor missing")?;
        let wm = state.globals.wm.as_ref().ok_or("xdg_wm_base missing")?;
        let surface = compositor.create_surface(&q, ());
        let xdg_surface = wm.get_xdg_surface(&surface, &q, ());
        let toplevel = xdg_surface.get_toplevel(&q, ());
        toplevel.set_title(title.to_owned());
        toplevel.set_app_id("rgui".to_owned());
        if fixed_size {
            toplevel.set_min_size(width as i32, height as i32);
            toplevel.set_max_size(width as i32, height as i32);
        }
        let decoration = state
            .globals
            .decoration_manager
            .as_ref()
            .map(|manager| {
                let decoration = manager.get_toplevel_decoration(&toplevel, &q, ());
                // Borderless windows still negotiate a decoration object in
                // ClientSide mode: compositors keep them frameless (rfiles
                // paints its own bar) while treating them as resizable.
                decoration.set_mode(if borderless {
                    zxdg_toplevel_decoration_v1::Mode::ClientSide
                } else {
                    zxdg_toplevel_decoration_v1::Mode::ServerSide
                });
                decoration
            });
        let viewport = state
            .globals
            .viewporter
            .as_ref()
            .map(|v| v.get_viewport(&surface, &q, ()));
        surface.commit();
        while !state.configured {
            queue.blocking_dispatch(&mut state)?;
        }
        queue.roundtrip(&mut state)?;
        if let (Some(manager), Some(seat)) = (
            state.globals.data_device_manager.as_ref(),
            state.globals.seat.as_ref(),
        ) {
            state.data_device = Some(manager.get_data_device(seat, &q, ()));
        }
        if let (Some(manager), Some(seat)) = (
            state.globals.primary_selection_manager.as_ref(),
            state.globals.seat.as_ref(),
        ) {
            state.primary_device = Some(manager.get_device(seat, &q, ()));
        }
        let (drop_reader, drop_writer) = UnixStream::pair()?;
        drop_reader.set_nonblocking(true)?;
        state.drop_wake = Some(drop_writer);
        state.drop_queue = Some(Arc::new(Mutex::new(Vec::new())));
        let mut dirty = Dirty::default();
        dirty.layout(Rect::new(0, 0, width, height));
        Ok(Self {
            conn,
            queue,
            state,
            surface,
            xdg_surface,
            toplevel,
            decoration,
            viewport,
            solid: None,
            slots: Vec::new(),
            width,
            height,
            background: Color::rgb(20, 20, 20),
            title: title.to_owned(),
            title_text_enabled: std::env::var_os("RGUI_DISABLE_TITLE_TEXT").is_none(),
            borderless,
            maximized: false,
            borderless_move_zone: None,
            shapes: Vec::new(),
            decorations: Vec::new(),
            texts: Vec::new(),
            text_scale: 1,
            single_buffer: false,
            dirty,
            independent: None,
            solid_cards: Vec::new(),
            hybrid: None,
            press_scratch: Vec::new(),
            key_scratch: Vec::new(),
            scroll_scratch: Vec::new(),
            right_scratch: Vec::new(),
            motion_scratch: Vec::new(),
            touch_scratch: Vec::new(),
            overlay_rect: None,
            overlay_dirty: false,
            ghost_rect: None,
            ghost_dirty: false,
            wake_deadline: None,
            resize: ResizeController::default(),
            idle_release_delay: None,
            idle_release_deadline: None,
            drop_reader: Some(drop_reader),
        })
    }
    /// Ask the compositor to minimize the xdg_toplevel.
    pub fn minimize(&mut self) {
        self.toplevel.set_minimized();
        let _ = self.conn.flush();
    }

    /// Toggle xdg_toplevel maximized state.
    pub fn toggle_maximize(&mut self) {
        self.maximized = !self.maximized;
        if self.maximized {
            self.toplevel.set_maximized();
        } else {
            self.toplevel.unset_maximized();
        }
        let _ = self.conn.flush();
    }

    pub fn is_maximized(&self) -> bool {
        self.maximized
    }

    /// Request termination from a click callback in a borderless app.
    pub fn close(&mut self) {
        self.state.close = true;
    }
    pub fn bounds(&self) -> Rect {
        Rect::new(0, 0, self.width, self.height)
    }
}

impl Drop for App {
    fn drop(&mut self) {
        cleanup_drag_source(&mut self.state);
        if let Some(ds) = self.state.clipboard_source.take() {
            ds.source.destroy();
        }
        if let Some(offer) = self.state.clipboard_offer.take() {
            offer.offer.destroy();
        }
        if let Some(ds) = self.state.primary_source.take() {
            ds.source.destroy();
        }
        if let Some(offer) = self.state.primary_pending.take() {
            offer.offer.destroy();
        }
        if let Some(offer) = self.state.primary_offer.take() {
            offer.offer.destroy();
        }
        if let Some(device) = self.state.primary_device.take() {
            device.destroy();
        }
        if let Some(offer) = self.state.dnd_offer.take() {
            offer.offer.destroy();
        }
        if let Some(offer) = self.state.dropped_offer.take() {
            offer.destroy();
        }
        if let Some(device) = self.state.data_device.take() {
            if device.version() >= 2 {
                device.release();
            }
        }
        if let Some(mut hybrid) = self.hybrid.take() {
            for plane in hybrid.panels.drain(..).flatten() {
                plane.destroy();
            }
            if let Some(plane) = hybrid.overlay.take() {
                plane.destroy();
            }
            if let Some(plane) = hybrid.ghost.take() {
                plane.destroy();
            }
            if let Some(plane) = hybrid.text.take() {
                plane.destroy();
            }
            if let Some(plane) = hybrid.title.take() {
                plane.destroy();
            }
        }
        if let Some(child) = self.independent.take() {
            for (_, buffer) in child.buffers {
                buffer.destroy();
            }
            child.viewport.destroy();
            child.subsurface.destroy();
            child.surface.destroy();
        }
        for card in self.solid_cards.drain(..) {
            card.destroy();
        }
        if let Some(keyboard) = self.state.keyboard_proxy.take() {
            keyboard.release();
        }
        if let Some(device) = self.state.cursor_shape_device.take() {
            device.destroy();
        }
        if let Some(pointer) = self.state.pointer_proxy.take() {
            pointer.release();
        }
        if let Some(manager) = &self.state.globals.cursor_shape_manager {
            manager.destroy();
        }
        if let Some(buffer) = self.solid.take() {
            buffer.destroy();
        }
        for slot in &self.slots {
            slot.buffer.destroy();
        }
        if let Some(decoration) = &self.decoration {
            decoration.destroy();
        }
        self.toplevel.destroy();
        self.xdg_surface.destroy();
        if let Some(viewport) = &self.viewport {
            viewport.destroy();
        }
        self.surface.destroy();
        if let Some(seat) = &self.state.globals.seat {
            seat.release();
        }
        if let Some(manager) = &self.state.globals.pixel {
            manager.destroy();
        }
        if let Some(viewporter) = &self.state.globals.viewporter {
            viewporter.destroy();
        }
        if let Some(subcompositor) = &self.state.globals.subcompositor {
            subcompositor.destroy();
        }
        if let Some(manager) = &self.state.globals.decoration_manager {
            manager.destroy();
        }
        if let Some(wm) = &self.state.globals.wm {
            wm.destroy();
        }
        let _ = self.conn.flush();
    }
}

#[cfg(test)]
mod decoration_tests {
    use super::*;
    #[test]
    fn borderless_edges_are_resizable_without_a_titlebar() {
        assert_eq!(
            resize_edge(788, 1020, 1.0, 1.0),
            Some(xdg_toplevel::ResizeEdge::TopLeft)
        );
        assert_eq!(
            resize_edge(788, 1020, 787.0, 1019.0),
            Some(xdg_toplevel::ResizeEdge::BottomRight)
        );
        assert_eq!(resize_edge(788, 1020, 200.0, 200.0), None);
    }
    #[test]
    fn hit_test_uses_real_window_controls() {
        assert!(matches!(
            frame_action(800, 600, 10.0, 12.0),
            FrameAction::Move
        ));
        assert!(matches!(
            frame_action(800, 600, 780.0, 12.0),
            FrameAction::Close
        ));
        assert!(matches!(
            frame_action(800, 600, 1.0, 1.0),
            FrameAction::Resize(xdg_toplevel::ResizeEdge::TopLeft)
        ));
        assert!(matches!(
            frame_action(800, 600, 798.0, 598.0),
            FrameAction::Resize(xdg_toplevel::ResizeEdge::BottomRight)
        ));
        assert!(matches!(
            frame_action(800, 600, 100.0, 100.0),
            FrameAction::Content
        ));
        assert!(matches!(
            frame_action(800, 600, -1.0, 12.0),
            FrameAction::Content
        ));
    }
}
