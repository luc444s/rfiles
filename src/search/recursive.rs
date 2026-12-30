use super::*;

impl Files {
    fn search_roots(&self) -> Vec<PathBuf> {
        if !self.search.universal && !self.this_pc_view() {
            return self.current.clone().into_iter().collect();
        }
        let mut roots = Vec::new();
        for place in &self.partitions {
            if place.path.is_dir() && !roots.contains(&place.path) {
                roots.push(place.path.clone());
            }
        }
        roots
    }

    pub(super) fn rebuild_search_ranked(&mut self) {
        let mut merged = Vec::new();
        for ranked in &self.search.recursive.per_root {
            merged.extend_from_slice(ranked);
        }
        const TOP: usize = 512;
        if !self.search_home_first {
            let compare = |left: &rsearch::Ranked, right: &rsearch::Ranked| {
                right
                    .score
                    .cmp(&left.score)
                    .then_with(|| left.index.cmp(&right.index))
            };
            if merged.len() > TOP {
                merged.select_nth_unstable_by(TOP, compare);
                merged[..TOP].sort_unstable_by(compare);
            } else {
                merged.sort_unstable_by(compare);
            }
            self.search.recursive.ranked = Arc::new(merged);
            return;
        }
        let home = crate::sys::home_dir();
        let corpora = self.search.recursive.corpora.clone();
        let mut keyed: Vec<((u8, u32), rsearch::Ranked)> = merged
            .into_iter()
            .map(|entry| {
                let root_index = (entry.index >> 32) as usize;
                let local = (entry.index & 0xffff_ffff) as usize;
                let path = corpora
                    .get(root_index)
                    .and_then(|corpus| corpus.as_deref())
                    .and_then(|corpus| corpus.path(local));
                let closeness = path
                    .as_deref()
                    .map(|path| home_closeness(&home, path))
                    .unwrap_or((u8::MAX, u32::MAX));
                (closeness, entry)
            })
            .collect();
        let compare = |left: &((u8, u32), rsearch::Ranked),
                       right: &((u8, u32), rsearch::Ranked)| {
            left.0
                .cmp(&right.0)
                .then_with(|| right.1.score.cmp(&left.1.score))
                .then_with(|| left.1.index.cmp(&right.1.index))
        };
        if keyed.len() > TOP {
            keyed.select_nth_unstable_by(TOP, compare);
            keyed[..TOP].sort_unstable_by(compare);
        } else {
            keyed.sort_unstable_by(compare);
        }
        let ranked: Vec<rsearch::Ranked> = keyed.into_iter().map(|(_, entry)| entry).collect();
        self.search.recursive.ranked = Arc::new(ranked);
    }

    pub(super) fn schedule_recursive_search(&mut self, app: &mut App) {
        self.cancel_search_job();
        let roots = self.search_roots();
        if roots.is_empty() {
            self.search.searching = false;
            self.search.error = Some(if self.search.universal || self.this_pc_view() {
                "No partitions to search".into()
            } else {
                "No folder to search".into()
            });
            return;
        }
        let query = self.search.query.clone();
        let show_hidden = self.show_hidden;
        let same_corpora = self.search.recursive.roots == roots
            && self.search.recursive.show_hidden == show_hidden
            && self.search.recursive.corpora.len() == roots.len()
            && self.search.recursive.corpora.iter().all(Option::is_some);
        self.search_job_id = self.search_job_id.wrapping_add(1).max(1);
        let id = self.search_job_id;
        let cancelled = Arc::new(AtomicBool::new(false));
        self.search_cancel = Some(Arc::clone(&cancelled));
        self.search.searching = true;
        self.search.recursive.pending = roots.len();
        let mut spawn_error = None;
        if same_corpora {
            for (index, _) in roots.iter().enumerate() {
                let Ok(wake) = self.wake_writer.try_clone() else {
                    spawn_error = Some("Could not create search wake channel".to_string());
                    self.search.recursive.pending -= 1;
                    continue;
                };
                let corpus = Arc::clone(self.search.recursive.corpora[index].as_ref().unwrap());
                if let Err(error) = rsearch::spawn_recursive_filter(
                    self.search_sender.clone(),
                    wake,
                    id,
                    corpus,
                    query.clone(),
                    None,
                    Arc::clone(&cancelled),
                ) {
                    spawn_error = Some(error);
                    self.search.recursive.pending -= 1;
                }
            }
        } else {
            self.search.recursive = RecursiveSearch {
                roots: roots.clone(),
                corpora: vec![None; roots.len()],
                per_root: vec![Vec::new(); roots.len()],
                ranked: Arc::new(Vec::new()),
                query: String::new(),
                show_hidden,
                pending: roots.len(),
            };
            for root in roots {
                let Ok(wake) = self.wake_writer.try_clone() else {
                    spawn_error = Some("Could not create search wake channel".to_string());
                    self.search.recursive.pending -= 1;
                    continue;
                };
                if let Err(error) = rsearch::spawn_recursive_scan(
                    self.search_sender.clone(),
                    wake,
                    id,
                    root,
                    show_hidden,
                    query.clone(),
                    Arc::clone(&cancelled),
                ) {
                    spawn_error = Some(error);
                    self.search.recursive.pending -= 1;
                }
            }
        }
        if let Some(error) = spawn_error {
            self.search.error = Some(format!("Could not start search: {error}"));
        }
        if self.search.recursive.pending == 0 {
            self.search.searching = false;
            self.search_cancel = None;
        }
        self.repaint_search(app);
        app.request_repaint(view::viewport(&self.layout, self.active_view_mode()));
    }

    pub(crate) fn handle_search_result(&mut self, app: &mut App, result: rsearch::JobResult) {
        if result.id != self.search_job_id || !self.search.open {
            return;
        }
        if self.trace {
            eprintln!(
                "rfiles search root={} query={:?} scan_us={} score_us={} incremental={} cancelled={} matches={}",
                result.root.display(),
                result.query,
                result.scan_us,
                result.score_us,
                result.incremental,
                result.cancelled,
                result.ranked.as_ref().map_or(0, Vec::len),
            );
        }
        if result.cancelled {
            return;
        }
        let Some(root_index) = self.search.recursive.roots.iter().position(|root| root == &result.root)
        else {
            return;
        };
        if let Some(error) = result.error {
            self.search.error = Some(format!("Search failed: {error}"));
        }
        if let Some(corpus) = result.corpus {
            if let Some(slot) = self.search.recursive.corpora.get_mut(root_index) {
                *slot = Some(corpus);
            }
        }
        if let Some(ranked) = result.ranked {
            let global = ranked
                .into_iter()
                .map(|entry| rsearch::Ranked {
                    index: (root_index << 32) | entry.index,
                    score: entry.score,
                })
                .collect();
            if let Some(slot) = self.search.recursive.per_root.get_mut(root_index) {
                *slot = global;
            }
            self.rebuild_search_ranked();
        }
        self.search.recursive.pending = self.search.recursive.pending.saturating_sub(1);
        if self.search.recursive.pending == 0 {
            self.search_cancel = None;
            self.search.searching = false;
            self.search.recursive.query = result.query;
            self.search.recursive.show_hidden = self.show_hidden;
            if self.search.universal {
                self.search.universal_selected = 0;
                self.search.universal_scroll = 0;
            } else {
                self.clear_search_selection();
            }
        }
        self.repaint_search(app);
        app.request_repaint(view::viewport(&self.layout, self.active_view_mode()));
        if self.search.universal {
            app.request_overlay_repaint();
        }
    }
}
