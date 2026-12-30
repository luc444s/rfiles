use super::*;

impl Files {
    pub(super) fn selected_paths(&self) -> Vec<PathBuf> {
        self.selected
            .iter()
            .filter_map(|index| self.view_path(*index))
            .collect()
    }
    pub(crate) fn set_notice(&mut self, notice: Option<String>) {
        self.notice_deadline = notice.as_ref().map(|_| {
            Instant::now()
                + Duration::from_secs(self.notice_timeout.clamp(
                    crate::view::MIN_NOTICE_TIMEOUT,
                    crate::view::MAX_NOTICE_TIMEOUT,
                ) as u64)
        });
        self.notice = notice;
    }
    pub(crate) fn status_notice(&mut self, app: &mut App, message: &str) {
        self.set_notice(Some(message.to_owned()));
        self.error = None;
        app.request_repaint(self.layout.status);
    }
    pub(crate) fn handle_notice_timeout(&mut self, app: &mut App) {
        if self.notice.is_none() {
            self.notice_deadline = None;
            return;
        }
        let Some(due) = self.notice_deadline else {
            return;
        };
        if Instant::now() >= due {
            self.set_notice(None);
            app.request_repaint(self.layout.status);
        } else {
            self.arm_key_wake(app);
        }
    }
    pub(super) fn set_clipboard(&mut self, app: &mut App, mode: ClipMode, paths: Vec<PathBuf>) {
        if paths.is_empty() {
            self.status_notice(app, "Nothing selected");
            return;
        }
        let clip = Clipboard { mode, paths };
        if let Err(error) = clipboard::save(&clip) {
            self.error = Some(format!("Clipboard: {error}"));
            self.set_notice(None);
            app.request_repaint(self.layout.status);
            return;
        }
        #[cfg(feature = "x11")]
        {
            let uris = fs::uri_list(&clip.paths);
            if !uris.is_empty() {
                app.set_clipboard_uri_list(&uris);
            }
        }
        self.clipboard = Some(clip);
        self.status_notice(
            app,
            match mode {
                ClipMode::Copy => "Copied selection",
                ClipMode::Cut => "Cut selection",
            },
        );
        app.request_repaint(self.layout.list);
    }
    pub(crate) fn clipboard_from_selection(&mut self, app: &mut App, mode: ClipMode) {
        if self.this_pc_view() {
            return;
        }
        let paths = self.selected_paths();
        self.set_clipboard(app, mode, paths);
    }
    pub(super) fn paste_clipboard_into(&mut self, app: &mut App, dir: PathBuf) {
        let clip = clipboard::load().or_else(|| {
            #[cfg(feature = "x11")]
            {
                return app
                    .clipboard_uri_list()
                    .and_then(|bytes| clipboard::from_uri_list(&bytes));
            }
            #[cfg(not(feature = "x11"))]
            {
                None
            }
        });
        let Some(clip) = clip else {
            self.clipboard = None;
            self.status_notice(app, "Clipboard is empty");
            app.request_repaint(self.layout.list);
            return;
        };
        if clip.paths.is_empty() {
            self.clipboard = None;
            self.status_notice(app, "Clipboard is empty");
            app.request_repaint(self.layout.list);
            return;
        }
        let cut = clip.mode == ClipMode::Cut;
        self.clipboard = Some(clip.clone());
        let id = self.queue_task(
            app,
            fs::Task::Transfer {
                paths: clip.paths,
                dest: dir,
                cut,
            },
        );
        if cut {
            self.paste_cut_id = id;
        }
        app.request_repaint(self.layout.list);
    }
    pub(crate) fn paste_clipboard(&mut self, app: &mut App) {
        if self.this_pc_view() {
            return;
        }
        if let Some(dir) = self.current.clone() {
            self.paste_clipboard_into(app, dir);
        }
    }
}
