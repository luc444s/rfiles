use super::*;
pub(crate) struct SavedView {
    pub(crate) selected: BTreeSet<usize>,
    pub(crate) anchor: Option<usize>,
    pub(crate) cursor: Option<usize>,
    pub(crate) scroll: i32,
}

pub(crate) struct RecursiveSearch {
    pub(crate) roots: Vec<PathBuf>,
    pub(crate) corpora: Vec<Option<Arc<RecursiveCorpus>>>,
    pub(crate) per_root: Vec<Vec<Ranked>>,
    pub(crate) ranked: Arc<Vec<Ranked>>,
    pub(crate) query: String,
    pub(crate) show_hidden: bool,
    pub(crate) pending: usize,
}
impl RecursiveSearch {
    pub(crate) fn match_row(&self, row: usize) -> Option<(&RecursiveCorpus, usize)> {
        let global = self.ranked.get(row)?.index;
        let root_index = global >> 32;
        let local = global & 0xffff_ffff;
        let corpus = self.corpora.get(root_index)?.as_deref()?;
        (local < corpus.len()).then_some((corpus, local))
    }
}
impl Default for RecursiveSearch {
    fn default() -> Self {
        Self {
            roots: Vec::new(),
            corpora: Vec::new(),
            per_root: Vec::new(),
            ranked: Arc::new(Vec::new()),
            query: String::new(),
            show_hidden: false,
            pending: 0,
        }
    }
}

pub(crate) struct SearchState {
    pub(crate) open: bool,
    pub(crate) universal: bool,
    pub(crate) universal_selected: usize,
    pub(crate) universal_scroll: usize,
    pub(crate) query: String,
    pub(crate) recursive: RecursiveSearch,
    pub(crate) matcher: FuzzyMatcher,
    pub(crate) saved: Option<SavedView>,
    pub(crate) searching: bool,
    pub(crate) error: Option<String>,
}
impl Default for SearchState {
    fn default() -> Self {
        Self {
            open: false,
            universal: false,
            universal_selected: 0,
            universal_scroll: 0,
            query: String::new(),
            recursive: RecursiveSearch::default(),
            matcher: FuzzyMatcher::new(),
            saved: None,
            searching: false,
            error: None,
        }
    }
}

#[derive(Clone, Copy, PartialEq, Eq)]
pub(crate) enum Action {
    Normal,
    Reload,
    Back,
    Forward,
}
#[derive(Clone, Copy, PartialEq, Eq)]
pub(crate) enum HistoryDirection {
    Undo,
    Redo,
}
