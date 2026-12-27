use crate::*;

impl App {
    /// Controlled updates for benchmarks. A roundtrip after each update
    /// ensures protocol processing, but also includes synchronization costs
    /// not incurred in the normal blocking event loop.
    pub fn benchmark_updates(
        &mut self,
        count: usize,
        update: impl FnMut(&mut Self, usize),
    ) -> Result<usize> {
        self.benchmark_updates_with_probe(count, update, |_| {})
    }
    /// The probe brackets the update and render/commit, excluding the
    /// synchronization roundtrip. Intended for allocation instrumentation.
    pub fn benchmark_updates_with_probe(
        &mut self,
        count: usize,
        mut update: impl FnMut(&mut Self, usize),
        mut probe: impl FnMut(bool),
    ) -> Result<usize> {
        if self.state.close {
            return Err("window closed".into());
        }
        self.render()?;
        self.queue.roundtrip(&mut self.state)?;
        let mut commits = 0;
        for n in 0..count {
            self.decoration_updated();
            let released = std::mem::take(&mut self.state.released);
            for &id in &released {
                self.release_slot(id);
            }
            self.state.released = released;
            self.state.released.clear();
            if let Some((w, h)) = self.state.size.take() {
                if (w, h) != (self.width, self.height) {
                    self.width = w;
                    self.height = h;
                    self.dirty.layout(self.bounds());
                    if let Some(hybrid) = &mut self.hybrid {
                        hybrid.title_dirty = true;
                        hybrid.text_dirty = true;
                    }
                }
            }
            probe(true);
            update(self, n);
            let did_commit = self.render()? || self.independent.is_some();
            probe(false);
            if did_commit {
                commits += 1;
            }
            self.queue.roundtrip(&mut self.state)?;
            if self.state.close {
                break;
            }
        }
        Ok(commits)
    }
}
