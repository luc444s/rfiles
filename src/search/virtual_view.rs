use super::*;

impl Files {
    // ----- Virtual view helpers shared by normal list and search results -----

    pub(crate) fn recursive_search_active(&self) -> bool {
        self.search.open && !self.search.universal && !self.search.query.is_empty()
    }

    pub(crate) fn view_len(&self) -> usize {
        if self.recursive_search_active() {
            self.search.recursive.ranked.len()
        } else {
            self.entries.len()
        }
    }

    pub(crate) fn view_entry(&self, row: usize) -> Option<&Entry> {
        if self.recursive_search_active() {
            None
        } else {
            self.entries.get(row)
        }
    }

    pub(crate) fn view_display(&self, row: usize) -> Option<&str> {
        if self.recursive_search_active() {
            let (corpus, source) = self.search.recursive.match_row(row)?;
            corpus.display(source)
        } else {
            self.entries.get(row).map(Entry::display)
        }
    }

    pub(crate) fn view_is_dir(&self, row: usize) -> bool {
        if self.recursive_search_active() {
            self.search
                .recursive
                .match_row(row)
                .is_some_and(|(corpus, source)| corpus.is_dir(source))
        } else {
            self.entries
                .get(row)
                .is_some_and(|entry| entry.is_dir && !entry.broken)
        }
    }

    pub(crate) fn view_broken(&self, row: usize) -> bool {
        self.view_entry(row).is_some_and(|entry| entry.broken)
    }

    pub(crate) fn view_path(&self, row: usize) -> Option<PathBuf> {
        if self.recursive_search_active() {
            let (corpus, source) = self.search.recursive.match_row(row)?;
            corpus.path(source)
        } else {
            let dir = self.current.as_ref()?;
            self.entries.get(row).map(|entry| entry.path(dir))
        }
    }

    pub(crate) fn view_executable(&self, row: usize) -> bool {
        if let Some(entry) = self.view_entry(row) {
            return entry.executable && !entry.is_dir && !entry.broken;
        }
        if self.recursive_search_active() {
            if let Some(path) = self.view_path(row) {
                if let Ok(meta) = std::fs::symlink_metadata(&path) {
                    return !meta.is_dir() && crate::sys::is_executable(&meta, &path);
                }
            }
        }
        false
    }
}
