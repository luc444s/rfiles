use super::*;

pub(super) fn properties(path: &Path) -> (String, Vec<String>, Option<String>) {
    let title = path.file_name()
        .map(|n| n.to_string_lossy().into_owned())
        .unwrap_or_else(|| path.to_string_lossy().into_owned());
    let mut lines = Vec::new();
    match fs::symlink_metadata(path) {
        Err(error) => return (title, lines, Some(error.to_string())),
        Ok(link) => {
            let is_link = link.file_type().is_symlink();
            let meta_result = fs::metadata(path);
            let meta = meta_result.as_ref().unwrap_or(&link);
            let kind = if is_link {
                if meta_result.is_err() { "Broken Symbolic Link" }
                else { "Symbolic Link" }
            } else if meta.is_dir() { "Directory" } else { "File" };
            lines.push(format!(
                "Name: {}",
                path.file_name().map(|n| n.to_string_lossy().into_owned()).unwrap_or_default()
            ));
            lines.push(format!("Location: {}", path.parent().unwrap_or(Path::new("")).display()));
            lines.push(format!("Type: {kind}"));
            lines.push(format!("Size: {}", if meta.is_dir() {
                "—".to_string()
            } else {
                format!("{} bytes", meta.len())
            }));
            lines.push(format!(
                "Modified: {}",
                meta.modified().ok()
                    .and_then(|t| t.duration_since(UNIX_EPOCH).ok())
                    .map(|d| d.as_secs())
                    .map(|s| crate::format::modified(s).as_str().to_string())
                    .unwrap_or_else(|| "—".into())
            ));
            lines.push(format!("Permissions: {:o}", crate::sys::mode_bits(meta)));
            #[cfg(unix)]
            {
                use std::os::unix::fs::MetadataExt;
                lines.push(format!("Owner: {}:{}", meta.uid(), meta.gid()));
            }
            #[cfg(not(unix))]
            {
                lines.push("Owner: Windows".into());
            }
            if is_link {
                if let Ok(target) = fs::read_link(path) {
                    lines.push(format!("Link target: {}", target.to_string_lossy()));
                }
            }
            if meta.is_dir() {
                let count = fs::read_dir(path).map(|it| it.filter_map(Result::ok).count());
                lines.push(format!("Entries: {}",
                    count.map(|n| n.to_string()).unwrap_or_else(|_| "—".into())
                ));
            }
        }
    }
    (title, lines, None)
}
