use super::*;

impl App {
    fn ensure_frame(&mut self, width: u32, height: u32) -> Result<bool> {
        let len = (width as usize)
            .checked_mul(height as usize)
            .and_then(|n| n.checked_mul(4))
            .ok_or("frame size overflow")?;
        if self.frame.as_ref().is_none_or(|f| f.len() != len) {
            self.frame = Some(vec![0u8; len]);
            self.frame_initialized = false;
        }
        Ok(true)
    }

    fn present_regions(&self, width: u32, height: u32, regions: &[Rect]) {
        if self.hwnd.is_null() {
            return;
        }
        let Some(data) = self.frame.as_ref() else {
            return;
        };
        let mut bmi: BITMAPINFO = unsafe { std::mem::zeroed() };
        bmi.bmiHeader.biSize = std::mem::size_of::<BITMAPINFOHEADER>() as u32;
        bmi.bmiHeader.biWidth = width as i32;
        // Top-down DIB: negative height matches the row-major canvas layout.
        bmi.bmiHeader.biHeight = -(height as i32);
        bmi.bmiHeader.biPlanes = 1;
        bmi.bmiHeader.biBitCount = 32;
        bmi.bmiHeader.biCompression = BI_RGB;
        let hdc = unsafe { GetDC(self.hwnd) };
        if hdc.is_null() {
            return;
        }
        for &region in regions {
            if region.w == 0 || region.h == 0 {
                continue;
            }
            // SAFETY: data is width*height*4 bytes; region is clipped to bounds.
            unsafe {
                StretchDIBits(
                    hdc,
                    region.x,
                    region.y,
                    region.w as i32,
                    region.h as i32,
                    region.x,
                    region.y,
                    region.w as i32,
                    region.h as i32,
                    data.as_ptr().cast(),
                    &bmi,
                    DIB_RGB_COLORS,
                    SRCCOPY,
                );
            }
        }
        unsafe {
            ReleaseDC(self.hwnd, hdc);
        }
    }

    pub(super) fn paint_region(
        canvas: &mut Canvas<'_>,
        region: Rect,
        bounds: Rect,
        background: Color,
        shapes: &[Shape],
        decorations: &[Decoration],
        texts: &[Text],
    ) {
        canvas.clip(region);
        canvas.fill(bounds, background);
        for shape in shapes {
            canvas.clip(region.intersect(shape.clip.unwrap_or(bounds)));
            canvas.fill(shape.rect, shape.color);
        }
        canvas.clip(region);
        for &shape in decorations {
            shape.paint(canvas, Rect::new(0, 0, 0, 0), 1);
        }
        for text in texts {
            canvas.clip(region);
            if let Some(font) = text.font {
                canvas.draw_text(&font, &text.value, text.x, text.y, text.color);
            } else {
                canvas.text(text.x, text.y, &text.value, text.color, 2);
            }
        }
    }

    pub(super) fn render(&mut self) -> Result<bool> {
        if self.dirty.is_empty() || self.width == 0 || self.height == 0 {
            return Ok(false);
        }
        let (width, height) = (self.width, self.height);
        self.ensure_frame(width, height)?;
        let bounds = self.bounds();
        let mut pending: Vec<Rect> = self.dirty.regions().to_vec();
        if !self.frame_initialized || pending.is_empty() {
            pending.clear();
            pending.push(bounds);
        }
        let painted = {
            let data = self.frame.as_mut().unwrap();
            match Canvas::new(data, width, height) {
                Some(mut canvas) => {
                    for &region in &pending {
                        Self::paint_region(
                            &mut canvas,
                            region,
                            bounds,
                            self.background,
                            &self.shapes,
                            &self.decorations,
                            &self.texts,
                        );
                    }
                    true
                }
                None => false,
            }
        };
        if !painted {
            return Err("invalid framebuffer canvas".into());
        }
        self.present_regions(width, height, &pending);
        self.frame_initialized = true;
        self.dirty.clear();
        self.note_frame();
        Ok(true)
    }

    pub(super) fn render_custom(&mut self, paint: &mut CustomPainter<'_>) -> Result<bool> {
        if self.dirty.is_empty() || self.width == 0 || self.height == 0 {
            return Ok(false);
        }
        let (width, height) = (self.width, self.height);
        self.ensure_frame(width, height)?;
        let bounds = self.bounds();
        let layout_invalid = self.dirty.layout_invalid();
        let mut pending: Vec<Rect> = self.dirty.regions().to_vec();
        if pending.is_empty() {
            pending.push(bounds);
        }
        self.dirty.clear();
        let background = self.background;
        let overlay = self.overlay_rect;
        let ghost = self.ghost_rect;
        let initialized = self.frame_initialized;
        let regions = std::mem::take(&mut self.paint_regions);
        let painted = {
            let data = self.frame.as_mut().unwrap();
            let mut ok = true;
            if regions.is_empty() {
                if let Some(mut canvas) = Canvas::new(&mut *data, width, height) {
                    canvas.fill(bounds, background);
                    paint(&mut canvas, bounds, 1);
                } else {
                    ok = false;
                }
            } else {
                if layout_invalid || !initialized {
                    if let Some(mut canvas) = Canvas::new(&mut *data, width, height) {
                        canvas.fill(bounds, background);
                    } else {
                        ok = false;
                    }
                }
                if ok {
                    for &region in &regions {
                        let dirty = layout_invalid
                            || !initialized
                            || pending.iter().any(|dirty| {
                                let intersection = dirty.intersect(region);
                                intersection.w > 0 && intersection.h > 0
                            });
                        if !dirty {
                            continue;
                        }
                        let Some(mut canvas) =
                            Canvas::new_subcanvas(&mut *data, width, height, region)
                        else {
                            ok = false;
                            break;
                        };
                        paint(&mut canvas, region, 1);
                    }
                }
            }
            if ok {
                if let Some(rect) = overlay {
                    if let Some(mut canvas) = Canvas::new_subcanvas(&mut *data, width, height, rect)
                    {
                        paint(&mut canvas, rect, 1);
                    } else {
                        ok = false;
                    }
                }
            }
            if ok {
                if let Some(rect) = ghost {
                    if let Some(mut canvas) = Canvas::new_subcanvas(&mut *data, width, height, rect)
                    {
                        paint(&mut canvas, rect, 1);
                    } else {
                        ok = false;
                    }
                }
            }
            ok
        };
        self.paint_regions = regions;
        if !painted {
            return Err("invalid framebuffer canvas".into());
        }
        self.present_regions(width, height, &pending);
        self.frame_initialized = true;
        self.note_frame();
        Ok(true)
    }

    pub fn benchmark_updates(
        &mut self,
        count: usize,
        update: impl FnMut(&mut Self, usize),
    ) -> Result<usize> {
        self.benchmark_updates_with_probe(count, update, |_| {})
    }

    pub fn benchmark_updates_with_probe(
        &mut self,
        count: usize,
        mut update: impl FnMut(&mut Self, usize),
        mut probe: impl FnMut(bool),
    ) -> Result<usize> {
        if self.close {
            return Err("window closed".into());
        }
        self.render()?;
        self.sync();
        self.pump_events()?;
        let mut commits = 0;
        for n in 0..count {
            self.pump_events()?;
            probe(true);
            update(self, n);
            let did_commit = self.render()?;
            probe(false);
            if did_commit {
                commits += 1;
            }
            self.sync();
            self.pump_events()?;
            if self.close {
                break;
            }
        }
        Ok(commits)
    }
}
