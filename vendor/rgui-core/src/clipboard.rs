//! Shared plain-text clipboard helpers used by the window backends.
//!
//! Protocol plumbing lives in each backend, but text MIME preference and
//! decoding are shared so Wayland, X11, Win32 and downstream apps agree on
//! what counts as clipboard text.

/// Text MIME targets in preference order.
pub const TEXT_MIMES: [&str; 5] = [
    "text/plain;charset=utf-8",
    "text/plain;charset=UTF-8",
    "UTF8_STRING",
    "text/plain",
    "STRING",
];

/// Maximum text payload read from a clipboard pipe/selection (8 MiB).
pub const MAX_TEXT_BYTES: usize = 8 * 1024 * 1024;

/// Return the best plain-text MIME type offered by a peer, if any.
///
/// MIME matching is ASCII case-insensitive and tolerates a space after the
/// semicolon (`text/plain; charset=utf-8`). `STRING` is the last resort for
/// legacy X11 clients; the returned slice is the peer's original value.
pub fn preferred_text_mime<'a>(available: impl IntoIterator<Item = &'a str>) -> Option<&'a str> {
    let mut best: Option<(u8, &'a str)> = None;
    for mime in available {
        let lower = mime.to_ascii_lowercase();
        let rank = match lower.as_str() {
            "text/plain;charset=utf-8" | "text/plain; charset=utf-8" => 0,
            "utf8_string" => 1,
            "text/plain" => 2,
            "string" | "text" => 3,
            _ => continue,
        };
        if best.is_none_or(|(current, _)| rank < current) {
            best = Some((rank, mime));
        }
    }
    best.map(|(_, mime)| mime)
}

/// Decode clipboard text bytes as UTF-8, dropping trailing NUL padding that
/// some X11 applications include in `STRING`/`UTF8_STRING` properties.
pub fn decode_text(bytes: &[u8]) -> String {
    let mut end = bytes.len();
    while end > 0 && bytes[end - 1] == 0 {
        end -= 1;
    }
    String::from_utf8_lossy(&bytes[..end]).into_owned()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn prefers_utf8_plain_text_over_fallback_targets() {
        let offered = ["text/html", "text/plain", "UTF8_STRING"];
        assert_eq!(preferred_text_mime(offered), Some("UTF8_STRING"));
        assert_eq!(
            preferred_text_mime(["text/plain", "text/plain; charset=UTF-8"]),
            Some("text/plain; charset=UTF-8")
        );
        assert_eq!(preferred_text_mime(["image/png"]), None);
    }

    #[test]
    fn decodes_utf8_and_trims_trailing_nuls() {
        assert_eq!(decode_text(b"hola\0\0"), "hola");
        assert_eq!(decode_text("niño\n".as_bytes()), "niño\n");
        assert_eq!(decode_text(b"bad\xff"), "bad\u{fffd}");
    }
}
