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

/// In hybrid mode plain horizontal arrows mirror h/l, without changing
/// Shift+arrow range selection or Alt+arrow directory history.
pub(crate) fn horizontal_arrow_motion(
    code: u32,
    ctrl: bool,
    shift: bool,
    alt: bool,
) -> Option<u32> {
    if ctrl || shift || alt {
        return None;
    }
    match code {
        105 => Some(35), // Left = h
        106 => Some(38), // Right = l
        _ => None,
    }
}

#[cfg(test)]
mod tests {
    use super::{conventional_key, horizontal_arrow_motion};

    #[test]
    fn arrows_and_enter_remain_available_in_hybrid_mode() {
        for code in [103, 108, 105, 106, 104, 109, 102, 107, 28, 96, 14] {
            assert!(conventional_key(code, false, false), "key {code}");
        }
        for code in [35, 36, 37, 38] {
            assert!(!conventional_key(code, false, false), "Vim key {code}");
        }
    }

    #[test]
    fn horizontal_arrows_mirror_hl_only_without_modifiers() {
        assert_eq!(horizontal_arrow_motion(105, false, false, false), Some(35));
        assert_eq!(horizontal_arrow_motion(106, false, false, false), Some(38));
        assert_eq!(horizontal_arrow_motion(105, false, true, false), None);
        assert_eq!(horizontal_arrow_motion(106, false, false, true), None);
        assert_eq!(horizontal_arrow_motion(106, true, false, false), None);
        assert_eq!(horizontal_arrow_motion(103, false, false, false), None);
    }
}
