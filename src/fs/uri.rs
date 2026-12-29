use std::path::PathBuf;

pub(super) fn percent_encode(bytes: &[u8]) -> String {
    let mut out = String::new();
    for &byte in bytes {
        if byte.is_ascii_alphanumeric() || matches!(byte, b'/' | b'-' | b'_' | b'.' | b'~') {
            out.push(byte as char);
        } else {
            out.push('%');
            out.push_str(&format!("{byte:02X}"));
        }
    }
    out
}

fn uri_path(bytes: &[u8]) -> Vec<u8> {
    const HEX: &[u8; 16] = b"0123456789ABCDEF";
    let mut out = Vec::with_capacity(bytes.len() + 8);
    out.extend_from_slice(b"file://");
    for &byte in bytes {
        if byte.is_ascii_alphanumeric() || matches!(byte, b'/' | b'-' | b'_' | b'.' | b'~') {
            out.push(byte);
        } else {
            out.push(b'%');
            out.push(HEX[(byte >> 4) as usize]);
            out.push(HEX[(byte & 0x0f) as usize]);
        }
    }
    out
}

/// Build a `text/uri-list` payload, keeping raw path bytes intact.
pub fn uri_list(paths: &[PathBuf]) -> Vec<u8> {
    let mut out = Vec::new();
    for path in paths {
        if !path.is_absolute() { continue; }
        out.extend_from_slice(&uri_path(crate::sys::os_bytes(path.as_os_str())));
        out.extend_from_slice(b"\r\n");
    }
    out
}

fn hex_value(byte: u8) -> Option<u8> {
    match byte {
        b'0'..=b'9' => Some(byte - b'0'),
        b'a'..=b'f' => Some(byte - b'a' + 10),
        b'A'..=b'F' => Some(byte - b'A' + 10),
        _ => None,
    }
}

pub(super) fn percent_decode(bytes: &[u8]) -> Option<Vec<u8>> {
    let mut out = Vec::with_capacity(bytes.len());
    let mut index = 0;
    while index < bytes.len() {
        if bytes[index] == b'%' {
            if index + 2 >= bytes.len() { return None; }
            let high = hex_value(bytes[index + 1])?;
            let low = hex_value(bytes[index + 2])?;
            out.push((high << 4) | low);
            index += 3;
        } else {
            out.push(bytes[index]);
            index += 1;
        }
    }
    (!out.contains(&0)).then_some(out)
}

fn parse_file_uri(line: &[u8]) -> Option<PathBuf> {
    let rest = line.strip_prefix(b"file://")?;
    let path = if let Some(tail) = rest.strip_prefix(b"/") {
        let mut path = Vec::with_capacity(rest.len() + 1);
        path.push(b'/');
        path.extend_from_slice(tail);
        path
    } else {
        let slash = rest.iter().position(|&byte| byte == b'/')?;
        if &rest[..slash] != b"localhost" { return None; }
        rest[slash..].to_vec()
    };
    let decoded = percent_decode(&path)?;
    if decoded.first() != Some(&b'/') { return None; }
    #[cfg(windows)]
    {
        let text = String::from_utf8_lossy(&decoded);
        let trimmed = text
            .strip_prefix('/')
            .filter(|rest| rest.as_bytes().get(1) == Some(&b':'))
            .unwrap_or(&text);
        return Some(PathBuf::from(trimmed.replace('/', "\\")));
    }
    #[cfg(not(windows))]
    {
        Some(PathBuf::from(crate::sys::os_from_bytes(decoded)))
    }
}

/// Parse `text/uri-list`, preserving original Unix path bytes.
pub fn parse_uri_list(bytes: &[u8]) -> Vec<PathBuf> {
    let mut out = Vec::new();
    for raw in bytes.split(|&byte| byte == b'\n') {
        let mut line = raw.strip_suffix(b"\r").unwrap_or(raw);
        while line.first().is_some_and(|byte| byte.is_ascii_whitespace()) {
            line = &line[1..];
        }
        while line.last().is_some_and(|byte| byte.is_ascii_whitespace()) {
            line = &line[..line.len() - 1];
        }
        if line.is_empty() || line.first() == Some(&b'#') { continue; }
        if let Some(path) = parse_file_uri(line) {
            if !out.contains(&path) { out.push(path); }
        }
    }
    out
}
