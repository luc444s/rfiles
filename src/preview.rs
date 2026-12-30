//! Quick Space+click preview for images, text files and Markdown.
//!
//! Image previews reuse the bounded rthumb decoder with a dedicated single-job
//! scheduler; text previews run on a short-lived worker and wake the UI through
//! the shared wake channel. No decoding or file reads happen on the UI thread.

use crate::gui::App;
use crate::rthumb::config::{ThumbSpec, ThumbnailQuality};
use crate::rthumb::decoder::DecodeError;
use crate::rthumb::worker::{Scheduler, ThumbOutcome};
use crate::rthumb::{ThumbKey, Thumbnail};
use crate::state::{Files, Layout};
use rgui_core::Rect;
use std::{
    ffi::OsStr,
    fmt::Write as _,
    io::{self, Read, Write as _},
    path::{Path, PathBuf},
    time::{Duration, Instant},
    sync::{
        atomic::{AtomicBool, Ordering},
        mpsc::{self, Receiver, Sender},
        Arc,
    },
};

pub(crate) const MAX_TEXT_BYTES: usize = 192 * 1024;
pub(crate) const MAX_TEXT_LINES: usize = 2000;
const PREVIEW_HEADER_H: i32 = 40;
const PREVIEW_FOOTER_H: i32 = 26;

pub(crate) struct QuickPreview {
    pub(crate) path: PathBuf,
    pub(crate) title: String,
    pub(crate) content: PreviewContent,
    pub(crate) scroll: usize,
    pub(crate) image_dim: u32,
}

pub(crate) enum PreviewContent {
    Loading,
    Image(Thumbnail),
    Text {
        text: String,
        truncated: bool,
        markdown: bool,
        binary: bool,
    },
    Error(String),
}

pub(crate) struct TextPreview {
    pub(crate) text: String,
    pub(crate) truncated: bool,
    pub(crate) binary: bool,
}

enum PreviewOutcome {
    Image {
        path: PathBuf,
        result: Result<Thumbnail, String>,
    },
    Text {
        path: PathBuf,
        result: Result<TextPreview, String>,
    },
}

struct TextJobResult {
    id: u64,
    path: PathBuf,
    result: Result<TextPreview, String>,
}

pub(crate) struct PreviewEngine {
    scheduler: Scheduler,
    wake: crate::wake::WakeWriter,
    generation: u64,
    active_key: Option<ThumbKey>,
    last_spec: ThumbSpec,
    text_sender: Sender<TextJobResult>,
    text_receiver: Receiver<TextJobResult>,
    text_seq: u64,
    active_text: Option<(u64, PathBuf)>,
    text_cancel: Option<Arc<AtomicBool>>,
}

impl PreviewEngine {
    pub(crate) fn new(wake: crate::wake::WakeWriter) -> io::Result<Self> {
        let scheduler = Scheduler::new(wake.try_clone()?)?;
        let (text_sender, text_receiver) = mpsc::channel();
        Ok(Self {
            scheduler,
            wake,
            generation: 1,
            active_key: None,
            last_spec: ThumbnailQuality::Disabled.spec(),
            text_sender,
            text_receiver,
            text_seq: 0,
            active_text: None,
            text_cancel: None,
        })
    }

    pub(crate) fn cancel(&mut self) {
        self.generation = self.generation.wrapping_add(1).max(1);
        self.active_key = None;
        let _ = self.scheduler.sync_desired(self.generation, &[], self.last_spec, false, 0);
        if let Some(cancel) = self.text_cancel.take() {
            cancel.store(true, Ordering::Relaxed);
        }
        self.active_text = None;
    }

    fn request_image(&mut self, path: &Path, spec: ThumbSpec) -> Result<ThumbKey, String> {
        self.cancel();
        let meta = std::fs::metadata(path).map_err(|_| "Could not read image".to_string())?;
        if !meta.is_file() {
            return Err("Not a regular file".into());
        }
        let (dev, ino, mtime, mtime_nsec) = crate::sys::metadata_identity(&meta);
        let key = ThumbKey::new(
            path.to_path_buf(),
            dev,
            ino,
            meta.len(),
            mtime,
            mtime_nsec,
            spec,
        );
        self.generation = self.generation.wrapping_add(1).max(1);
        self.last_spec = spec;
        self.active_key = Some(key.clone());
        self.scheduler
            .sync_desired(self.generation, &[(key.clone(), 0)], spec, false, 0)
            .map_err(|error| format!("Could not start preview: {error}"))?;
        Ok(key)
    }

    fn request_text(&mut self, path: &Path) -> Result<u64, String> {
        self.cancel();
        let cancel = Arc::new(AtomicBool::new(false));
        let wake = self
            .wake
            .try_clone()
            .map_err(|_| "Could not start preview".to_string())?;
        let sender = self.text_sender.clone();
        let worker_path = path.to_path_buf();
        let worker_cancel = cancel.clone();
        self.text_seq = self.text_seq.wrapping_add(1).max(1);
        let id = self.text_seq;
        std::thread::Builder::new()
            .name("rpreview".into())
            .stack_size(256 * 1024)
            .spawn(move || {
                let result = if worker_cancel.load(Ordering::Relaxed) {
                    Err("Preview cancelled".to_string())
                } else {
                    read_text_preview(&worker_path, &worker_cancel)
                };
                if !worker_cancel.load(Ordering::Relaxed) {
                    let _ = sender.send(TextJobResult {
                        id,
                        path: worker_path,
                        result,
                    });
                }
                let mut wake = &wake;
                let _ = wake.write(&[1]);
            })
            .map_err(|_| "Could not start preview".to_string())?;
        self.text_cancel = Some(cancel);
        self.active_text = Some((id, path.to_path_buf()));
        Ok(id)
    }

    fn poll(&mut self) -> Option<PreviewOutcome> {
        let results = self.scheduler.drain_results();
        self.scheduler.reap_finished();
        for result in results {
            if result.generation != self.generation {
                continue;
            }
            if self.active_key.as_ref() != Some(&result.key) {
                continue;
            }
            self.active_key = None;
            let path = result.key.path.clone();
            let decoded = match result.outcome {
                ThumbOutcome::Ready(thumbnail) => Ok(thumbnail),
                ThumbOutcome::Failed(error) => Err(decode_error_message(error)),
                ThumbOutcome::Unsupported => Err("Unsupported image format".to_string()),
                ThumbOutcome::Cancelled => continue,
            };
            return Some(PreviewOutcome::Image {
                path,
                result: decoded,
            });
        }
        let mut found = None;
        while let Ok(result) = self.text_receiver.try_recv() {
            let matches = self
                .active_text
                .as_ref()
                .is_some_and(|(id, path)| *id == result.id && *path == result.path);
            if matches {
                self.active_text = None;
                self.text_cancel = None;
                found = Some(PreviewOutcome::Text {
                    path: result.path,
                    result: result.result,
                });
            }
        }
        found
    }
}

fn decode_error_message(error: DecodeError) -> String {
    match error {
        DecodeError::Unsupported => "Unsupported image format".into(),
        DecodeError::Corrupt => "Image is corrupt or unreadable".into(),
        DecodeError::TooLarge => "Image is too large to preview".into(),
        DecodeError::MemoryLimit => "Image exceeds the preview memory budget".into(),
        DecodeError::Cancelled => "Preview cancelled".into(),
        DecodeError::Changed => "File changed while loading".into(),
        DecodeError::Io => "Could not read image".into(),
    }
}

pub(crate) fn is_markdown_name(name: &OsStr) -> bool {
    let Some(ext) = Path::new(name).extension().and_then(|ext| ext.to_str()) else {
        return false;
    };
    matches!(ext.to_ascii_lowercase().as_str(), "md" | "markdown")
}

pub(crate) fn preview_rect(layout: &Layout) -> Rect {
    let w = 1160.min((layout.width - 24).max(1));
    let h = 860.min((layout.height - 24).max(1));
    Rect::new((layout.width - w) / 2, (layout.height - h) / 2, w as u32, h as u32)
}

pub(crate) fn preview_content_rect(modal: Rect) -> Rect {
    Rect::new(
        modal.x + 1,
        modal.y + PREVIEW_HEADER_H,
        (modal.w as i32 - 2).max(0) as u32,
        (modal.h as i32 - PREVIEW_HEADER_H - PREVIEW_FOOTER_H - 1).max(0) as u32,
    )
}

pub(crate) fn preview_footer_rect(modal: Rect) -> Rect {
    Rect::new(
        modal.x + 1,
        modal.y + modal.h as i32 - PREVIEW_FOOTER_H,
        (modal.w as i32 - 2).max(0) as u32,
        (PREVIEW_FOOTER_H - 1).max(0) as u32,
    )
}

#[cfg(unix)]
fn open_text_file(path: &Path) -> io::Result<std::fs::File> {
    use std::os::unix::fs::OpenOptionsExt;
    std::fs::OpenOptions::new()
        .read(true)
        .custom_flags(libc::O_NONBLOCK | libc::O_CLOEXEC)
        .open(path)
}

#[cfg(not(unix))]
fn open_text_file(path: &Path) -> io::Result<std::fs::File> {
    std::fs::File::open(path)
}

const MAX_BINARY_HEX_BYTES: usize = 1024;

fn looks_binary(bytes: &[u8]) -> bool {
    if bytes.is_empty() {
        return false;
    }
    let sample = &bytes[..bytes.len().min(8192)];
    if sample.contains(&0) {
        return true;
    }
    let control = sample
        .iter()
        .filter(|&&byte| {
            (byte < 0x09 || (byte > 0x0d && byte < 0x20)) || byte == 0x7f
        })
        .count();
    control * 10 > sample.len()
}

fn format_binary_preview(bytes: &[u8], total_size: u64, input_truncated: bool) -> TextPreview {
    let shown = bytes.len().min(MAX_BINARY_HEX_BYTES);
    let truncated = input_truncated || total_size > shown as u64;
    let mut text = String::new();
    let _ = writeln!(&mut text, "Binary file · {total_size} bytes");
    if truncated {
        let _ = writeln!(&mut text, "Showing first {shown} bytes");
    }
    text.push('\n');
    for (row, chunk) in bytes[..shown].chunks(16).enumerate() {
        let offset = row * 16;
        let _ = write!(&mut text, "{offset:08x}  ");
        for index in 0..16 {
            if let Some(&byte) = chunk.get(index) {
                let _ = write!(&mut text, "{byte:02x} ");
            } else {
                text.push_str("   ");
            }
            if index == 7 {
                text.push(' ');
            }
        }
        text.push(' ');
        for &byte in chunk {
            let ch = if byte.is_ascii_graphic() || byte == b' ' {
                char::from(byte)
            } else {
                '.'
            };
            text.push(ch);
        }
        text.push('\n');
    }
    TextPreview {
        text,
        truncated,
        binary: true,
    }
}

fn read_text_preview(path: &Path, cancel: &Arc<AtomicBool>) -> Result<TextPreview, String> {
    if cancel.load(Ordering::Relaxed) {
        return Err("Preview cancelled".into());
    }
    let file = open_text_file(path).map_err(|_| "Could not read text file".to_string())?;
    let meta = file
        .metadata()
        .map_err(|_| "Could not read text file".to_string())?;
    if !meta.is_file() {
        return Err("Not a regular file".into());
    }
    let total_size = meta.len();
    let mut bytes = Vec::new();
    file.take((MAX_TEXT_BYTES + 1) as u64)
        .read_to_end(&mut bytes)
        .map_err(|_| "Could not read text file".to_string())?;
    if cancel.load(Ordering::Relaxed) {
        return Err("Preview cancelled".into());
    }
    let mut truncated = bytes.len() > MAX_TEXT_BYTES;
    if truncated {
        bytes.truncate(MAX_TEXT_BYTES);
    }
    if looks_binary(&bytes) {
        return Ok(format_binary_preview(&bytes, total_size, truncated));
    }
    let raw = String::from_utf8_lossy(&bytes);
    let mut text = String::new();
    for (index, line) in raw.lines().enumerate() {
        if index >= MAX_TEXT_LINES {
            truncated = true;
            break;
        }
        if index > 0 {
            text.push('\n');
        }
        text.push_str(line);
    }
    if raw.is_empty() {
        text.clear();
    }
    Ok(TextPreview {
        text,
        truncated,
        binary: false,
    })
}

impl Files {
    fn can_start_space_preview(&self) -> bool {
        self.settings.is_none()
            && self.dialog.is_none()
            && self.menu.is_none()
            && !self.search.open
            && !self.editing
            && self.inline_edit.is_none()
            && self.sidebar_focus.is_none()
            && self.vim.command.is_none()
            && self.picker.is_none()
    }

    pub(crate) fn handle_space_key_event(
        &mut self,
        app: &mut App,
        pressed: bool,
        ctrl: bool,
        shift: bool,
        alt: bool,
    ) -> bool {
        if ctrl || shift || alt {
            return false;
        }
        if pressed {
            // X11/Wayland auto-repeat emits release+press pairs while a key is
            // held. A press cancels the pending release grace window.
            self.space_release_due = None;
            if self.preview.is_some() {
                self.held_key = None;
                self.arm_key_wake(app);
                return true;
            }
            if !self.can_start_space_preview() {
                return false;
            }
            if !self.space_down {
                self.space_down = true;
                self.space_previewed = false;
            }
            self.held_key = None;
            self.arm_key_wake(app);
            return true;
        }
        if !self.space_down {
            return false;
        }
        if self.space_release_due.is_none() {
            self.space_release_due = Some(Instant::now() + Duration::from_millis(40));
        }
        self.arm_key_wake(app);
        true
    }

    pub(crate) fn handle_space_release_timeout(&mut self, app: &mut App) {
        let Some(due) = self.space_release_due else {
            return;
        };
        if Instant::now() < due {
            self.arm_key_wake(app);
            return;
        }
        self.space_release_due = None;
        if self.space_down {
            self.space_down = false;
            let previewed = std::mem::take(&mut self.space_previewed);
            if self.preview.is_some() {
                self.close_quick_preview(app);
            }
            if !previewed {
                self.handle_key(app, 57, false, false, false);
            }
        }
        self.arm_key_wake(app);
    }

    fn open_quick_preview_for_row(&mut self, app: &mut App, row: usize) -> bool {
        if self.view_is_dir(row) || self.view_broken(row) {
            return false;
        }
        let Some(path) = self.view_path(row) else {
            return false;
        };
        let Some(name) = path.file_name() else {
            return false;
        };
        if crate::rthumb::decoder::is_supported_image_name(name) {
            self.open_image_preview(app, path);
        } else {
            self.open_text_preview(app, path);
        }
        true
    }

    pub(crate) fn try_open_space_click_preview(&mut self, app: &mut App, row: usize) -> bool {
        if !self.space_down {
            return false;
        }
        if self.open_quick_preview_for_row(app, row) {
            if self.trace { eprintln!("rfiles preview space click row={row} opened={}", self.preview.is_some()); }
            self.space_previewed = true;
            self.last_click = None;
            true
        } else {
            false
        }
    }

    fn preview_title(path: &Path) -> String {
        path.file_name()
            .map(|name| name.to_string_lossy().into_owned())
            .unwrap_or_else(|| path.display().to_string())
    }

    fn open_image_preview(&mut self, app: &mut App, path: PathBuf) {
        if self.trace { eprintln!("rfiles preview open image {}", path.display()); }
        let quality = self.thumbnails.config().quality;
        let spec = quality.preview_spec();
        let title = Self::preview_title(&path);
        let content = match self.preview_engine.request_image(&path, spec) {
            Ok(_) => PreviewContent::Loading,
            Err(error) => PreviewContent::Error(error),
        };
        self.preview = Some(QuickPreview {
            path,
            title,
            content,
            scroll: 0,
            image_dim: spec.max_dim,
        });
        self.sync_overlay(app);
        app.request_overlay_repaint();
    }

    fn open_text_preview(&mut self, app: &mut App, path: PathBuf) {
        if self.trace { eprintln!("rfiles preview open text {}", path.display()); }
        let title = Self::preview_title(&path);
        let content = match self.preview_engine.request_text(&path) {
            Ok(_) => PreviewContent::Loading,
            Err(error) => PreviewContent::Error(error),
        };
        self.preview = Some(QuickPreview {
            path,
            title,
            content,
            scroll: 0,
            image_dim: 0,
        });
        self.sync_overlay(app);
        app.request_overlay_repaint();
    }

    pub(crate) fn close_quick_preview(&mut self, app: &mut App) {
        if self.preview.is_none() {
            return;
        }
        if self.trace { eprintln!("rfiles preview close"); }
        self.preview = None;
        self.preview_engine.cancel();
        self.sync_overlay(app);
        app.request_overlay_repaint();
    }

    pub(crate) fn handle_preview_results(&mut self, app: &mut App) {
        let Some(outcome) = self.preview_engine.poll() else {
            return;
        };
        if self.trace { eprintln!("rfiles preview result received"); }
        let Some(preview) = self.preview.as_mut() else {
            return;
        };
        match outcome {
            PreviewOutcome::Image { path, result } => {
                if preview.path != path {
                    return;
                }
                preview.content = match result {
                    Ok(thumbnail) => PreviewContent::Image(thumbnail),
                    Err(error) => PreviewContent::Error(error),
                };
            }
            PreviewOutcome::Text { path, result } => {
                if preview.path != path {
                    return;
                }
                let markdown = !result
                    .as_ref()
                    .is_ok_and(|preview| preview.binary)
                    && is_markdown_name(path.file_name().unwrap_or_else(|| OsStr::new("")));
                preview.content = match result {
                    Ok(text) => PreviewContent::Text {
                        text: text.text,
                        truncated: text.truncated,
                        markdown,
                        binary: text.binary,
                    },
                    Err(error) => PreviewContent::Error(error),
                };
            }
        }
        app.request_overlay_repaint();
    }

    pub(crate) fn handle_preview_key(&mut self, app: &mut App, code: u32) -> bool {
        if self.preview.is_none() {
            return false;
        }
        let delta: i32 = match code {
            1 => {
                self.close_quick_preview(app);
                return true;
            }
            103 => -1,
            108 => 1,
            104 => -15,
            109 => 15,
            102 => i32::MIN / 2,
            107 => i32::MAX / 2,
            _ => return true,
        };
        if let Some(preview) = self.preview.as_mut() {
            let next = if delta < 0 {
                preview.scroll.saturating_sub(delta.unsigned_abs() as usize)
            } else {
                preview.scroll.saturating_add(delta as usize)
            };
            preview.scroll = next;
        }
        app.request_overlay_repaint();
        true
    }

    pub(crate) fn scroll_preview(&mut self, app: &mut App, dy: f64) -> bool {
        if self.preview.is_none() {
            return false;
        }
        let delta = if dy > 0.0 {
            3usize
        } else if dy < 0.0 {
            3usize
        } else {
            0
        };
        if let Some(preview) = self.preview.as_mut() {
            if dy > 0.0 {
                preview.scroll = preview.scroll.saturating_add(delta);
            } else if dy < 0.0 {
                preview.scroll = preview.scroll.saturating_sub(delta);
            }
        }
        app.request_overlay_repaint();
        true
    }


}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn markdown_names_are_detected() {
        assert!(is_markdown_name(OsStr::new("notes.md")));
        assert!(is_markdown_name(OsStr::new("README.MARKDOWN")));
        assert!(!is_markdown_name(OsStr::new("notes.txt")));
        assert!(!is_markdown_name(OsStr::new("main.rs")));
    }

    #[test]
    fn binary_files_get_bounded_hex_preview() {
        assert!(looks_binary(b"\x7fELF\0\x02"));
        assert!(!looks_binary(b"fn main() {\n}\n"));
        let data: Vec<u8> = (0u8..=255).cycle().take(2000).collect();
        let preview = format_binary_preview(&data, 2000, false);
        assert!(preview.binary);
        assert!(preview.truncated);
        assert!(preview.text.contains("Binary file · 2000 bytes"));
        assert!(preview.text.contains("00000000"));
        assert!(preview.text.contains("000003f0"));
    }

    #[test]
    fn preview_geometry_fits_inside_small_and_large_windows() {
        for (w, h) in [(120, 80), (320, 200), (760, 500), (1920, 1080)] {
            let layout = Layout::new(w, h, 0);
            let modal = preview_rect(&layout);
            assert!(modal.x >= 0 && modal.y >= 0);
            assert!(modal.x + modal.w as i32 <= w as i32);
            assert!(modal.y + modal.h as i32 <= h as i32);
            let content = preview_content_rect(modal);
            let footer = preview_footer_rect(modal);
            assert!(content.x >= modal.x && content.x + content.w as i32 <= modal.x + modal.w as i32);
            assert!(content.y >= modal.y);
            assert!(footer.y >= content.y + content.h as i32 || content.h == 0);
            assert!(footer.y + footer.h as i32 <= modal.y + modal.h as i32);
        }
    }

    #[test]
    fn text_preview_is_bounded_and_reports_truncation() {
        let dir = std::env::temp_dir().join(format!(
            "rfiles-preview-text-{}-{}",
            std::process::id(),
            std::thread::current().name().unwrap_or("t").len()
        ));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        let small = dir.join("small.txt");
        std::fs::write(&small, "hello\nworld\n").unwrap();
        let cancel = Arc::new(AtomicBool::new(false));
        let preview = read_text_preview(&small, &cancel).unwrap();
        assert_eq!(preview.text, "hello\nworld");
        assert!(!preview.truncated);
        assert!(!preview.binary);

        let code = dir.join("main.rs");
        std::fs::write(&code, "fn main() {\n    println!(\"hi\");\n}\n").unwrap();
        let preview = read_text_preview(&code, &cancel).unwrap();
        assert!(preview.text.contains("fn main()"));
        assert!(!preview.binary);

        let binary = dir.join("data.bin");
        std::fs::write(&binary, [0u8, 1, 2, 3, 0xff, b'A']).unwrap();
        let preview = read_text_preview(&binary, &cancel).unwrap();
        assert!(preview.binary);
        assert!(preview.text.contains("00000000"));

        let big = dir.join("big.txt");
        let mut content = String::new();
        for i in 0..(MAX_TEXT_LINES + 5) {
            let _ = writeln!(&mut content, "line {i}");
        }
        std::fs::write(&big, content).unwrap();
        let preview = read_text_preview(&big, &cancel).unwrap();
        assert!(preview.truncated);
        assert_eq!(preview.text.lines().count(), MAX_TEXT_LINES);

        let bytes = dir.join("huge.txt");
        let content = vec![b'a'; MAX_TEXT_BYTES + 10];
        std::fs::write(&bytes, content).unwrap();
        let preview = read_text_preview(&bytes, &cancel).unwrap();
        assert!(preview.truncated);
        assert!(preview.text.len() <= MAX_TEXT_BYTES);
        let _ = std::fs::remove_dir_all(&dir);
    }
}
