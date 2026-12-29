use std::fmt::Write;

/// Small stack formatter for per-frame labels; avoids heap allocation.
pub struct StackString {
    bytes: [u8; 96],
    len: usize,
}
impl StackString {
    pub fn new() -> Self {
        Self {
            bytes: [0; 96],
            len: 0,
        }
    }
    pub fn as_str(&self) -> &str {
        std::str::from_utf8(&self.bytes[..self.len]).unwrap_or("")
    }
}
impl Default for StackString {
    fn default() -> Self {
        Self::new()
    }
}
impl Write for StackString {
    fn write_str(&mut self, s: &str) -> std::fmt::Result {
        let end = self.len + s.len();
        if end > self.bytes.len() {
            return Err(std::fmt::Error);
        }
        self.bytes[self.len..end].copy_from_slice(s.as_bytes());
        self.len = end;
        Ok(())
    }
}

pub fn size(bytes: u64) -> StackString {
    let mut out = StackString::new();
    let (value, unit) = if bytes < 1024 {
        (bytes, "B")
    } else if bytes < 1024 * 1024 {
        ((bytes + 512) / 1024, "KB")
    } else if bytes < 1024 * 1024 * 1024 {
        ((bytes + 524_288) / 1_048_576, "MB")
    } else {
        ((bytes + 536_870_912) / 1_073_741_824, "GB")
    };
    let _ = write!(&mut out, "{value} {unit}");
    out
}

/// Human-readable file type shown in the list Type column.
pub fn file_type(name: &str, is_dir: bool, is_symlink: bool, broken: bool) -> StackString {
    let mut out = StackString::new();
    if broken {
        let _ = out.write_str("Broken link");
        return out;
    }
    if is_symlink {
        let _ = out.write_str("Symbolic link");
        return out;
    }
    if is_dir {
        let _ = out.write_str("Folder");
        return out;
    }
    let label = match crate::file_icons::kind_for_name(name) {
        Some(crate::file_icons::FileIconKind::Archive) => Some("Archive"),
        Some(crate::file_icons::FileIconKind::Code) => Some("Source code"),
        Some(crate::file_icons::FileIconKind::Config) => Some("Config"),
        Some(crate::file_icons::FileIconKind::Doc) => Some("Document"),
        Some(crate::file_icons::FileIconKind::Docx) => Some("Word doc"),
        Some(crate::file_icons::FileIconKind::Pdf) => Some("PDF"),
        Some(crate::file_icons::FileIconKind::Ppt) => Some("Presentation"),
        Some(crate::file_icons::FileIconKind::Pptx) => Some("PowerPoint"),
        Some(crate::file_icons::FileIconKind::Txt) => Some("Text"),
        Some(crate::file_icons::FileIconKind::Xls) => Some("Spreadsheet"),
        Some(crate::file_icons::FileIconKind::Xlsx) => Some("Excel"),
        Some(crate::file_icons::FileIconKind::Image) => Some("Image"),
        Some(crate::file_icons::FileIconKind::Generic) | None => None,
    };
    if let Some(label) = label {
        let _ = out.write_str(label);
        return out;
    }
    let extension = name
        .rsplit_once('.')
        .filter(|(stem, ext)| !stem.is_empty() && !ext.is_empty())
        .map(|(_, ext)| ext);
    if let Some(extension) = extension {
        for ch in extension.chars().take(12) {
            let _ = write!(&mut out, "{}", ch.to_ascii_uppercase());
        }
        let _ = out.write_str(" file");
    } else {
        let _ = out.write_str("File");
    }
    out
}

/// UTC timestamp `YYYY-MM-DD HH:MM`, deterministic and dependency-free.
pub fn modified(seconds: u64) -> StackString {
    let mut out = StackString::new();
    let days = (seconds / 86_400) as i64;
    let time = seconds % 86_400;
    // Civil date from days since 1970-01-01 (Howard Hinnant's algorithm).
    let z = days + 719_468;
    let era = if z >= 0 { z } else { z - 146_096 } / 146_097;
    let doe = z - era * 146_097;
    let yoe = (doe - doe / 1460 + doe / 36_524 - doe / 146_096) / 365;
    let mut year = yoe + era * 400;
    let doy = doe - (365 * yoe + yoe / 4 - yoe / 100);
    let mp = (5 * doy + 2) / 153;
    let day = doy - (153 * mp + 2) / 5 + 1;
    let month = mp + if mp < 10 { 3 } else { -9 };
    year += i64::from(month <= 2);
    let _ = write!(
        &mut out,
        "{year:04}-{month:02}-{day:02} {:02}:{:02}",
        time / 3600,
        (time % 3600) / 60
    );
    out
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn size_and_date_formatting() {
        assert_eq!(size(0).as_str(), "0 B");
        assert_eq!(size(1024).as_str(), "1 KB");
        assert_eq!(size(1_048_576).as_str(), "1 MB");
        assert_eq!(modified(0).as_str(), "1970-01-01 00:00");
        assert_eq!(modified(1_609_459_200).as_str(), "2021-01-01 00:00");
    }

    #[test]
    fn file_type_labels_are_human_readable() {
        assert_eq!(file_type("Docs", true, false, false).as_str(), "Folder");
        assert_eq!(file_type("photo.png", false, false, false).as_str(), "Image");
        assert_eq!(file_type("src.rs", false, false, false).as_str(), "Source code");
        assert_eq!(file_type("notes.txt", false, false, false).as_str(), "Text");
        assert_eq!(file_type("archive.tar.gz", false, false, false).as_str(), "Archive");
        assert_eq!(file_type("firmware.bin", false, false, false).as_str(), "BIN file");
        assert_eq!(file_type("README", false, false, false).as_str(), "Text");
        assert_eq!(file_type("link", false, true, false).as_str(), "Symbolic link");
        assert_eq!(file_type("link", false, true, true).as_str(), "Broken link");
    }
}
