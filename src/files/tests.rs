use super::*;
use super::helpers::*;
#[test]
    fn evdev_text_mapping_supports_paths_and_shift() {
    assert_eq!(evdev_char(53, false, false), Some('/'));
    assert_eq!(evdev_char(53, true, false), Some('?'));
    assert_eq!(evdev_char(20, true, false), Some('T'));
    assert_eq!(evdev_char(20, false, true), Some('T'));
    assert_eq!(evdev_char(20, true, true), Some('t'));
    assert_eq!(evdev_char(53, false, true), Some('/'));
    assert_eq!(evdev_char(43, false, false), Some('\\'));
    assert_eq!(evdev_char(29, false, false), None);
}
#[test]
fn command_paths_are_normalized_from_current_directory() {
    assert_eq!(
        normalize_command_path(Path::new("/home/user/docs/../projects/./rfiles")),
        PathBuf::from("/home/user/projects/rfiles")
    );
    assert_eq!(
        normalize_command_path(Path::new("/../..")),
        PathBuf::from("/")
    );
}
