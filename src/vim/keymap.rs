//! Hybrid mode keeps conventional navigation available without remapping it.
pub(crate) fn conventional_key(code: u32, ctrl: bool, alt: bool) -> bool {
    (ctrl && !alt && matches!(code, 30 | 33 | 44 | 45 | 46 | 47 | 49 | 20 | 21))
        || (alt && matches!(code, 103 | 105 | 106))
        || matches!(
            code,
            1 | 14 | 28 | 96 | 60 | 63 | 111 | 139
                | 102..=109 // Home, arrows, End, PageUp and PageDown (evdev)
        )
}

#[cfg(test)]
mod tests {
    use super::conventional_key;

    #[test]
    fn arrows_and_enter_remain_available_in_hybrid_mode() {
        for code in [103, 108, 105, 106, 104, 109, 102, 107, 28, 96, 14] {
            assert!(conventional_key(code, false, false), "key {code}");
        }
        for code in [35, 36, 37, 38] {
            assert!(!conventional_key(code, false, false), "Vim key {code}");
        }
    }
}
