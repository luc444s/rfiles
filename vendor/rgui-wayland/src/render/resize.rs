use crate::*;

impl App {
    /// One extra slot only while resizing lets the old attached SHM buffer
    /// remain owned by the compositor until its fully painted replacement is
    /// committed. The normal single-buffer policy resumes afterward.
    pub(super) fn resize_slot_limit(&self) -> usize {
        if !self.single_buffer {
            4
        } else if self.dirty.layout_invalid() {
            2
        } else {
            1
        }
    }

    /// Change the logical paint regions without removing the displayed
    /// subsurfaces. Their contents remain visible while the next frame is
    /// rasterized; surplus panels are detached with that frame, not earlier.
    pub fn set_paint_regions(&mut self, regions: &[Rect]) -> bool {
        if self.hybrid.is_none() || !rgui_core::valid_regions(regions, self.bounds(), 12, false) {
            return false;
        }
        let hybrid = self.hybrid.as_mut().unwrap();
        if hybrid.regions == regions {
            return true;
        }
        hybrid.regions.clear();
        hybrid.regions.extend_from_slice(regions);
        if hybrid.panels.len() < regions.len() {
            hybrid.panels.resize_with(regions.len(), || None);
        }
        hybrid.text_dirty = true;
        self.dirty.layout(self.bounds());
        true
    }
}
